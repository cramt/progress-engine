//! MTG Arena's own game logs, read into progress-engine's log format.
//!
//! With detailed logging on, Arena's `Player.log` carries every message
//! its rules engine (the GRE) sent the client: the game's state, whole or
//! as a diff of the one before, with typed annotations of what changed
//! (a zone transfer and why, an ability put on the stack, damage dealt, a
//! turn begun), and the match room's own events (who plays, the event,
//! the result). This module splits a `Player.log` into its matches
//! ([`split`]) and reads one match's messages into a [`log::Match`]
//! ([`import`]): the same events a Magic Online log gives where they mean
//! the same thing (a land played, a spell cast, an attack), so
//! `coverage` and `replay` read both alike, and, what Magic Online never
//! prints, a [`log::Event::State`] at the start of each turn's first main
//! phase: every player's life, their hand, library, graveyard and exile
//! counts, and the permanents they control, which the replay checks the
//! engine's game against.
//!
//! The log is the watcher's own client's, so it shows what that player
//! saw (CR 402.3): their hand card by card, the opponent's only as a
//! count, and an opponent's card by name once it is public (cast,
//! played, revealed, in a graveyard). The replay treats the opponent's
//! hidden cards as it treats every hidden card of a Magic Online log,
//! named as a line first shows them, and the watcher's the same way for
//! now: their [`log::Hand::Seen`] is kept in each state for a replay that
//! names them as they are drawn.
//!
//! Text in, events out, with no I/O, so it builds for wasm like `log`;
//! `chancellor-logs arena` copies the logs and Arena's card names.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use facet::Facet;

use crate::log::{
    self, Aim, Attackers, Card, Cast, Defender, Entry, Event, Hand, Object, Permanent, Player,
    Seen, State, Target, Turn,
};

// ---------------------------------------------------------------------
// Splitting Player.log into matches.

/// A match's id, Arena's UUID for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MatchId(String);

impl MatchId {
    /// Only a UUID's characters, so an id is safe as a file name.
    pub fn new(id: &str) -> Option<MatchId> {
        let ok = !id.is_empty()
            && id.len() <= 64
            && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        ok.then(|| MatchId(id.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A game's id as `log::Game::id` has it: the match id's first 60
    /// bits and the game's number in the last four.
    fn game_id(&self, number: u32) -> u64 {
        let hex: String = self.0.chars().filter(|c| *c != '-').take(15).collect();
        // zero: an id of only dashes has no bits; its games still differ by number
        let high = u64::from_str_radix(&hex, 16).unwrap_or(0);
        (high << 4) | u64::from(number & 0xF)
    }
}

impl fmt::Display for MatchId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The JSON lines of `Player.log` that are a match's, by match, in the
/// order the log has them: the room's state changes and the GRE's
/// messages. Everything else Arena logs (the store, the inventory, the
/// client's own chatter) is dropped. A GRE message belongs to the match
/// whose room was the last to change state before it, or that its own
/// game info names, except a connection's answer naming no match: the
/// client connects before the match's first state, so it is the next
/// named match's.
pub fn split(text: &str) -> BTreeMap<MatchId, Vec<String>> {
    let mut out: BTreeMap<MatchId, Vec<String>> = BTreeMap::new();
    let mut current: Option<MatchId> = None;
    let mut connecting: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let room = line.contains("\"matchGameRoomStateChangedEvent\"");
        let gre = line.contains("\"greToClientEvent\"");
        if !room && !gre {
            continue;
        }
        let named = named_match(line);
        if named.is_none() && gre && line.contains(CONNECT_RESP) {
            connecting.push(line.to_string());
            continue;
        }
        if let Some(id) = named {
            current = Some(id);
        }
        if let Some(id) = &current {
            let lines = out.entry(id.clone()).or_default();
            lines.append(&mut connecting);
            lines.push(line.to_string());
        }
    }
    out
}

const CONNECT_RESP: &str = "GREMessageType_ConnectResp";

/// The match a line names: a room event's `"matchId"`, a GRE message's
/// game info `"matchID"`.
fn named_match(line: &str) -> Option<MatchId> {
    for key in ["\"matchId\": \"", "\"matchID\": \""] {
        if let Some(at) = line.find(key) {
            let rest = &line[at + key.len()..];
            let end = rest.find('"')?;
            return MatchId::new(&rest[..end]);
        }
    }
    None
}

/// The lines of one match from two pulls merged: those already kept, then
/// each new one not among them, in order. A line is a message with its
/// transaction id and timestamp, so a line seen twice is one message.
pub fn merge(kept: &[String], new: &[String]) -> Vec<String> {
    let seen: HashSet<&str> = kept.iter().map(String::as_str).collect();
    let mut out = kept.to_vec();
    out.extend(new.iter().filter(|l| !seen.contains(l.as_str())).cloned());
    out
}

// ---------------------------------------------------------------------
// Card names.

/// Arena's card database, as much of it as an import needs: each grpId's
/// name and whether it is a token, and each ability's text. Arena names
/// cards by grpId and never by name in its log; `chancellor-logs arena
/// pull` reads these out of the client's own SQLite file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardDb {
    cards: HashMap<u32, DbCard>,
    abilities: HashMap<u32, DbAbility>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DbAbility {
    text: String,
    /// Arena's category 1: an activated ability, which a player's action
    /// puts on the stack, never a trigger.
    activated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DbCard {
    name: String,
    token: bool,
}

impl CardDb {
    pub fn new() -> CardDb {
        CardDb::default()
    }

    /// A card by its grpId. `name` is Arena's, markup and all: tags are
    /// taken out, and a card rebalanced for Arena gets Scryfall's "A-".
    pub fn add_card(&mut self, grp: u32, name: &str, token: bool, rebalanced: bool) {
        let mut name = plain(name);
        if rebalanced && !token {
            name = format!("A-{name}");
        }
        self.cards.insert(grp, DbCard { name, token });
    }

    pub fn add_ability(&mut self, id: u32, text: &str, activated: bool) {
        self.abilities.insert(
            id,
            DbAbility {
                text: plain(text),
                activated,
            },
        );
    }

    /// The tab-separated form `chancellor-logs` caches: `c`, grpId,
    /// token, name for a card, `a`, id, activated, text for an ability.
    pub fn to_tsv(&self) -> String {
        let mut rows: Vec<String> = self
            .cards
            .iter()
            .map(|(g, c)| format!("c\t{g}\t{}\t{}", u8::from(c.token), c.name))
            .chain(self.abilities.iter().map(|(a, t)| {
                format!(
                    "a\t{a}\t{}\t{}",
                    u8::from(t.activated),
                    t.text.replace(['\t', '\n'], " ")
                )
            }))
            .collect();
        rows.sort();
        rows.join("\n") + "\n"
    }

    pub fn from_tsv(text: &str) -> CardDb {
        let mut db = CardDb::new();
        for row in text.lines() {
            let mut f = row.splitn(4, '\t');
            let (Some(kind), Some(id), Some(token), Some(rest)) =
                (f.next(), f.next(), f.next(), f.next())
            else {
                continue;
            };
            let Ok(id) = id.parse() else { continue };
            match kind {
                "c" => {
                    db.cards.insert(
                        id,
                        DbCard {
                            name: rest.to_string(),
                            token: token == "1",
                        },
                    );
                }
                "a" => {
                    db.abilities.insert(
                        id,
                        DbAbility {
                            text: rest.to_string(),
                            activated: token == "1",
                        },
                    );
                }
                _ => {}
            }
        }
        db
    }

    pub fn len(&self) -> usize {
        self.cards.len()
    }

    /// Only the cards and abilities with these ids.
    pub fn subset(&self, ids: &BTreeSet<u32>) -> CardDb {
        CardDb {
            cards: self
                .cards
                .iter()
                .filter(|(k, _)| ids.contains(k))
                .map(|(k, v)| (*k, v.clone()))
                .collect(),
            abilities: self
                .abilities
                .iter()
                .filter(|(k, _)| ids.contains(k))
                .map(|(k, v)| (*k, v.clone()))
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    fn name(&self, grp: u32) -> Option<&DbCard> {
        self.cards.get(&grp)
    }

    /// An ability's text with "CARDNAME" as the card's name and Arena's
    /// mana symbols (`{oT}`, `{o2}`) as Oracle text writes them.
    fn ability(&self, id: u32, card: &str) -> Option<String> {
        let t = self.abilities.get(&id)?;
        Some(oracle_symbols(&t.text.replace("CARDNAME", card)))
    }

    fn activated(&self, id: u32) -> bool {
        self.abilities.get(&id).is_some_and(|a| a.activated)
    }
}

/// Arena's text without its markup: `<nobr>`, `<i>` and the like.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            c => out.push(c),
        }
    }
    out
}

/// `{oT}` → `{T}`, `{o2}` → `{2}`, `{oWU}`-style hybrids → `{W/U}`.
fn oracle_symbols(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find("{o") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[at..]);
            return out;
        };
        let sym = &after[..end];
        // `{o1oR}`: several symbols in one brace, each after an `o`.
        for part in sym.split('o') {
            if part.chars().count() == 2 && part.chars().all(|c| "WUBRGCP".contains(c)) {
                let mut cs = part.chars();
                let (a, b) = (cs.next().unwrap_or('?'), cs.next().unwrap_or('?'));
                out.push_str(&format!("{{{a}/{b}}}"));
            } else {
                out.push_str(&format!("{{{part}}}"));
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------
// The messages, as Arena writes them. Only what an import reads; facet
// passes over every other field.

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawLine {
    #[facet(default, skip_serializing_if = Option::is_none)]
    timestamp: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    gre_to_client_event: Option<RawGre>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    match_game_room_state_changed_event: Option<RawRoomEvent>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawRoomEvent {
    #[facet(default, skip_serializing_if = Option::is_none)]
    game_room_info: Option<RawRoomInfo>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawRoomInfo {
    #[facet(default, skip_serializing_if = Option::is_none)]
    game_room_config: Option<RawRoomConfig>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    state_type: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    final_match_result: Option<RawFinalResult>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawRoomConfig {
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    reserved_players: Vec<RawReserved>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    match_id: Option<String>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawReserved {
    #[facet(default, skip_serializing_if = Option::is_none)]
    player_name: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    system_seat_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    team_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    event_id: Option<String>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawFinalResult {
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    result_list: Vec<RawResult>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawResult {
    #[facet(default, skip_serializing_if = Option::is_none)]
    scope: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    winning_team_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    reason: Option<String>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawGre {
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    gre_to_client_messages: Vec<RawMessage>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawMessage {
    #[facet(rename = "type")]
    kind: String,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    system_seat_ids: Vec<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    game_state_message: Option<RawState>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawState {
    #[facet(rename = "type", default, skip_serializing_if = Option::is_none)]
    kind: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    game_state_id: Option<u64>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    game_info: Option<RawGameInfo>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    players: Vec<RawPlayer>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    turn_info: Option<RawTurnInfo>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    zones: Vec<RawZone>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    game_objects: Vec<RawObject>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    annotations: Vec<RawAnnotation>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    persistent_annotations: Vec<RawAnnotation>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    diff_deleted_instance_ids: Vec<u32>,
}

#[derive(Facet, Debug, Default)]
#[facet(rename_all = "camelCase")]
struct RawGameInfo {
    #[facet(rename = "matchID", default, skip_serializing_if = Option::is_none)]
    match_id: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    game_number: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    stage: Option<String>,
    #[facet(rename = "type", default, skip_serializing_if = Option::is_none)]
    kind: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    variant: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    super_format: Option<String>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    results: Vec<RawResult>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawPlayer {
    #[facet(default, skip_serializing_if = Option::is_none)]
    life_total: Option<i32>,
    system_seat_number: u32,
    #[facet(default, skip_serializing_if = Option::is_none)]
    team_id: Option<u32>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawTurnInfo {
    #[facet(default, skip_serializing_if = Option::is_none)]
    phase: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    step: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    turn_number: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    active_player: Option<u32>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawZone {
    zone_id: u32,
    #[facet(rename = "type")]
    kind: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    owner_seat_id: Option<u32>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    object_instance_ids: Vec<u32>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawObject {
    instance_id: u32,
    #[facet(default)]
    grp_id: u32,
    #[facet(rename = "type", default, skip_serializing_if = Option::is_none)]
    kind: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    zone_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    owner_seat_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    controller_seat_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    parent_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    object_source_grp_id: Option<u32>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    attack_state: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    attack_info: Option<RawAttackInfo>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    block_state: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    block_info: Option<RawBlockInfo>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawAttackInfo {
    #[facet(default, skip_serializing_if = Option::is_none)]
    target_id: Option<u32>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawBlockInfo {
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    attacker_ids: Vec<u32>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawAnnotation {
    #[facet(default, skip_serializing_if = Option::is_none)]
    affector_id: Option<u64>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    affected_ids: Vec<u64>,
    #[facet(rename = "type", default, skip_serializing_if = Vec::is_empty)]
    kinds: Vec<String>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    details: Vec<RawDetail>,
}

#[derive(Facet, Debug, Default, Clone)]
#[facet(rename_all = "camelCase")]
struct RawDetail {
    key: String,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    value_int32: Vec<i64>,
    #[facet(default, skip_serializing_if = Vec::is_empty)]
    value_string: Vec<String>,
}

impl RawAnnotation {
    fn is(&self, kind: &str) -> bool {
        self.kinds
            .iter()
            .any(|k| k.strip_prefix("AnnotationType_") == Some(kind))
    }

    fn int(&self, key: &str) -> Option<i64> {
        self.details
            .iter()
            .find(|d| d.key == key)
            .and_then(|d| d.value_int32.first().copied())
    }

    fn ints(&self, key: &str) -> Vec<i64> {
        self.details
            .iter()
            .find(|d| d.key == key)
            .map(|d| d.value_int32.clone())
            // zero: Arena's JSON leaves an empty repeated field out, as proto3 does
            .unwrap_or_default()
    }

    fn string(&self, key: &str) -> Option<&str> {
        self.details
            .iter()
            .find(|d| d.key == key)
            .and_then(|d| d.value_string.first().map(String::as_str))
    }
}

// ---------------------------------------------------------------------
// The typed model: what the messages say, with the strings parsed.

/// A seat at the table, Arena's `systemSeatId`: 1 or 2 in a duel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Seat(u32);

impl Seat {
    /// Arena's seats are numbered from 1, the log's players from 0.
    fn player(self) -> Option<Player> {
        let i = self.0.checked_sub(1)?;
        u8::try_from(i).ok().map(Player)
    }
}

/// Arena's own ids: a game object's instance id, which a zone change
/// replaces with a new one (CR 400.7, its `ObjectIdChanged`), and the
/// players' seats, which are ids in the same space (1 and 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Id(u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZoneKind {
    Library,
    Hand,
    Battlefield,
    Graveyard,
    Exile,
    Stack,
    Command,
    /// Limbo, Revealed, Pending, Suppressed, Sideboard: Arena's own.
    Other,
}

impl ZoneKind {
    fn of(s: &str) -> ZoneKind {
        match s.strip_prefix("ZoneType_").unwrap_or(s) {
            "Library" => ZoneKind::Library,
            "Hand" => ZoneKind::Hand,
            "Battlefield" => ZoneKind::Battlefield,
            "Graveyard" => ZoneKind::Graveyard,
            "Exile" => ZoneKind::Exile,
            "Stack" => ZoneKind::Stack,
            "Command" => ZoneKind::Command,
            _ => ZoneKind::Other,
        }
    }
}

#[derive(Debug, Clone)]
struct Zone {
    kind: ZoneKind,
    owner: Option<Seat>,
    objects: Vec<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectKind {
    Card,
    Token,
    Ability,
    /// Arena's copies of a card shown as revealed, its adventure half and
    /// the like, which are no object of the rules.
    Other,
}

impl ObjectKind {
    fn of(s: Option<&str>) -> ObjectKind {
        match s.and_then(|s| s.strip_prefix("GameObjectType_")) {
            Some("Card") => ObjectKind::Card,
            Some("Token") => ObjectKind::Token,
            Some("Ability") => ObjectKind::Ability,
            _ => ObjectKind::Other,
        }
    }
}

/// Who an attacker attacks, as declared (CR 508.1b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attack {
    No,
    Declared(Id),
}

#[derive(Debug, Clone)]
struct Obj {
    grp: u32,
    kind: ObjectKind,
    zone: Option<u32>,
    owner: Option<Seat>,
    controller: Option<Seat>,
    parent: Option<Id>,
    source_grp: Option<u32>,
    attack: Attack,
    blocking: Vec<Id>,
}

impl Obj {
    fn of(o: &RawObject) -> Obj {
        // `_Declared` is an attacker or blocker the player has picked and
        // may still put back; `_Attacking` and `_Blocking`, declared (CR
        // 508.1, 509.1).
        let declared = |s: &Option<String>| s.as_deref().is_some_and(|s| s.ends_with("_Attacking"));
        let attack = match (&o.attack_info, declared(&o.attack_state)) {
            (Some(RawAttackInfo { target_id: Some(t) }), true) => Attack::Declared(Id(*t)),
            _ => Attack::No,
        };
        let blocking = match (&o.block_info, &o.block_state) {
            (Some(b), Some(s)) if s.ends_with("_Blocking") => {
                b.attacker_ids.iter().map(|a| Id(*a)).collect()
            }
            _ => Vec::new(),
        };
        Obj {
            grp: o.grp_id,
            kind: ObjectKind::of(o.kind.as_deref()),
            zone: o.zone_id,
            owner: o.owner_seat_id.map(Seat),
            controller: o.controller_seat_id.or(o.owner_seat_id).map(Seat),
            parent: o.parent_id.map(Id),
            source_grp: o.object_source_grp_id,
            attack,
            blocking,
        }
    }
}

/// Why a card moved, Arena's `category` of a `ZoneTransfer`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Transfer {
    PlayLand,
    CastSpell,
    Draw,
    Discard,
    Mill,
    Sacrifice,
    Countered,
    /// Resolve, SBA_Damage, Destroy, Exile, Put, Return and the rest:
    /// what the engine works out for itself from the lines it follows.
    Other(String),
}

impl Transfer {
    fn of(s: &str) -> Transfer {
        match s {
            "PlayLand" => Transfer::PlayLand,
            "CastSpell" => Transfer::CastSpell,
            "Draw" => Transfer::Draw,
            "Discard" => Transfer::Discard,
            "Mill" => Transfer::Mill,
            "Sacrifice" => Transfer::Sacrifice,
            "Countered" => Transfer::Countered,
            other => Transfer::Other(other.to_string()),
        }
    }
}

/// A player's action Arena records (`UserActionTaken`'s `actionType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Cast,
    Activate,
    PlayLand,
    ActivateMana,
    Other(i64),
}

impl Action {
    fn of(n: i64) -> Action {
        match n {
            1 => Action::Cast,
            2 => Action::Activate,
            3 => Action::PlayLand,
            4 => Action::ActivateMana,
            n => Action::Other(n),
        }
    }
}

/// What an annotation says happened, the ones an import reads.
#[derive(Debug, Clone)]
enum Happened {
    Moved {
        object: Id,
        from: u32,
        to: u32,
        why: Transfer,
        by: Option<Id>,
    },
    Acted {
        player: Seat,
        object: Id,
        action: Action,
        ability: Option<u32>,
    },
    AbilityCreated {
        source: Id,
        ability: Id,
    },
    Damage {
        source: Id,
        to: Id,
        amount: u32,
        combat: bool,
    },
    ManaPaid {
        source: Id,
        spell: Id,
    },
    Shuffled(Seat),
    /// A spell or ability begins to resolve: what moves cards until it
    /// is done is its doing.
    Resolving(Id),
    Resolved(Id),
    Scried {
        top: usize,
        bottom: usize,
    },
}

impl Happened {
    fn of(a: &RawAnnotation) -> Option<Happened> {
        let id = |x: u64| u32::try_from(x).ok().map(Id);
        let first = a.affected_ids.first().copied().and_then(id);
        if a.is("ZoneTransfer") {
            return Some(Happened::Moved {
                object: first?,
                from: u32::try_from(a.int("zone_src")?).ok()?,
                to: u32::try_from(a.int("zone_dest")?).ok()?,
                why: Transfer::of(a.string("category").unwrap_or("")),
                by: a.affector_id.and_then(id),
            });
        }
        if a.is("UserActionTaken") {
            return Some(Happened::Acted {
                player: Seat(u32::try_from(a.affector_id?).ok()?),
                object: first?,
                action: Action::of(a.int("actionType")?),
                ability: a
                    .int("abilityGrpId")
                    .and_then(|g| u32::try_from(g).ok())
                    .filter(|g| *g != 0),
            });
        }
        if a.is("AbilityInstanceCreated") {
            return Some(Happened::AbilityCreated {
                source: a.affector_id.and_then(id)?,
                ability: first?,
            });
        }
        if a.is("DamageDealt") {
            return Some(Happened::Damage {
                source: a.affector_id.and_then(id)?,
                to: first?,
                amount: u32::try_from(a.int("damage")?).ok()?,
                // `type` 1 is combat damage to a player, 3 to a creature;
                // 2 is a spell's or ability's (seen: Set Phasers to . . .).
                combat: matches!(a.int("type"), Some(1) | Some(3)),
            });
        }
        if a.is("ManaPaid") {
            return Some(Happened::ManaPaid {
                source: a.affector_id.and_then(id)?,
                spell: first?,
            });
        }
        if a.is("ResolutionStart") {
            return Some(Happened::Resolving(a.affector_id.and_then(id)?));
        }
        if a.is("ResolutionComplete") {
            return Some(Happened::Resolved(a.affector_id.and_then(id)?));
        }
        if a.is("Shuffle") {
            return Some(Happened::Shuffled(Seat(first?.0)));
        }
        if a.is("Scry") {
            return Some(Happened::Scried {
                top: a.ints("topIds").len(),
                bottom: a.ints("bottomIds").len(),
            });
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    Beginning,
    Main1,
    Combat,
    Main2,
    Ending,
}

impl Phase {
    fn of(s: &str) -> Option<Phase> {
        match s.strip_prefix("Phase_")? {
            "Beginning" => Some(Phase::Beginning),
            "Main1" => Some(Phase::Main1),
            "Combat" => Some(Phase::Combat),
            "Main2" => Some(Phase::Main2),
            "Ending" => Some(Phase::Ending),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------
// The import.

/// A match imported: the log's form of it and what only Arena says.
#[derive(Debug, Clone)]
pub struct Imported {
    pub id: MatchId,
    pub log: log::Match,
    /// The event it was played in: `PremierDraft_TRK_20261110`,
    /// `Traditional_Ladder`, …
    pub event: String,
    /// Arena's own format: `Limited`, `Constructed`, …
    pub format: String,
    /// Brawl and other Commander-like variants play from a command zone
    /// (CR 903.6), which a duel's replay doesn't set up.
    pub variant: String,
    /// The player whose client wrote the log.
    pub watcher: Player,
    /// Per game, what Arena says that no log line carries.
    pub games: Vec<GameDetail>,
}

/// What a game's messages say beyond its lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameDetail {
    /// How many states of the game the log carried.
    pub states: usize,
    /// Every time damage was dealt, in order.
    pub damage: Vec<Damage>,
    /// Each mana payment Arena showed, the source of the mana and what it
    /// paid for, which the replay solves for itself rather than reads.
    pub mana_paid: Vec<ManaPaid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaPaid {
    pub from: Card,
    pub paid_for: Card,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damage {
    pub source: Card,
    pub to: Target,
    pub amount: u32,
    pub combat: bool,
}

/// Why a match's lines didn't import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Malformed {
    /// No room event names the players.
    NoPlayers,
    /// The match had more seats than a log's players can number.
    Seats(usize),
    /// No GRE message went to one seat alone, so nothing says whose
    /// client wrote the log, and with it whose hand was seen.
    NoWatcher,
    /// The GRE messages went to more than one seat alone: these.
    WatcherSeats(Vec<u32>),
    /// The messages went to a seat no player of the room sits in.
    WatcherNotSeated(u32),
    /// A line isn't the JSON Arena writes; its index.
    Json(usize, String),
}

impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Malformed::NoPlayers => write!(f, "no room event names the players"),
            Malformed::Seats(n) => write!(f, "{n} seats"),
            Malformed::NoWatcher => write!(f, "no message says whose client wrote the log"),
            Malformed::WatcherSeats(seats) => {
                let seats: Vec<String> = seats.iter().map(u32::to_string).collect();
                write!(
                    f,
                    "the log's messages went to seats {}, so whose client wrote it is unknown",
                    seats.join(" and ")
                )
            }
            Malformed::WatcherNotSeated(seat) => {
                write!(
                    f,
                    "the log's messages went to seat {seat}, where no player sits"
                )
            }
            Malformed::Json(i, e) => write!(f, "line {i}: {e}"),
        }
    }
}

impl std::error::Error for Malformed {}

/// One game's messages, in order.
struct GameMessages {
    number: u32,
    states: Vec<RawState>,
    results: Vec<RawResult>,
}

/// Read one match's lines ([`split`]) into the log's form.
pub fn import(id: &MatchId, lines: &[String], db: &CardDb) -> Result<Imported, Malformed> {
    let mut players: BTreeMap<u32, (String, Option<u32>)> = BTreeMap::new();
    let mut event = String::new();
    let mut final_results: Vec<RawResult> = Vec::new();
    // Each message sent to one seat alone, in order: the seat, and
    // whether it was a connection's answer.
    let mut claims: Vec<(u32, bool)> = Vec::new();
    let mut games: Vec<GameMessages> = Vec::new();
    let mut format = String::new();
    let mut variant = String::new();
    let mut seen_states: HashSet<(u32, u64)> = HashSet::new();
    for (i, line) in lines.iter().enumerate() {
        let raw: RawLine = facet_json::from_str(line).map_err(|e| {
            let e = e.to_string();
            Malformed::Json(i, e.chars().take(200).collect())
        })?;
        let _ = &raw.timestamp;
        if let Some(info) = raw
            .match_game_room_state_changed_event
            .and_then(|e| e.game_room_info)
        {
            if let Some(config) = info.game_room_config {
                for p in config.reserved_players {
                    if let Some(seat) = p.system_seat_id {
                        players.entry(seat).or_insert((
                            p.player_name.unwrap_or_else(|| format!("P{seat}")),
                            p.team_id,
                        ));
                    }
                    if event.is_empty() {
                        // zero: an event Arena doesn't name is no comment, as a Magic Online match without one
                        event = p.event_id.unwrap_or_default();
                    }
                }
            }
            if let Some(result) = info.final_match_result {
                final_results = result.result_list;
            }
            let _ = info.state_type;
        }
        let Some(gre) = raw.gre_to_client_event else {
            continue;
        };
        for m in gre.gre_to_client_messages {
            if let [seat] = m.system_seat_ids[..] {
                claims.push((seat, m.kind == CONNECT_RESP));
            }
            let Some(state) = m.game_state_message else {
                continue;
            };
            let _ = &m.kind;
            if let Some(info) = &state.game_info {
                if format.is_empty() {
                    format = info
                        .super_format
                        .as_deref()
                        .map(|f| f.trim_start_matches("SuperFormat_").to_string())
                        // zero: only a label; deck sizes come from the states, never the format
                        .unwrap_or_default();
                    variant = info
                        .variant
                        .as_deref()
                        .map(|f| f.trim_start_matches("GameVariant_").to_string())
                        // zero: only a label, printed by `arena show`
                        .unwrap_or_default();
                }
                let _ = &info.kind;
                let _ = &info.match_id;
                if let Some(n) = info.game_number {
                    if games.last().is_none_or(|g| g.number != n) {
                        games.push(GameMessages {
                            number: n,
                            states: Vec::new(),
                            results: Vec::new(),
                        });
                    }
                }
            }
            let Some(game) = games.last_mut() else {
                continue;
            };
            // A queued state is sent again as itself: one state, once.
            if let Some(sid) = state.game_state_id {
                if !seen_states.insert((game.number, sid)) {
                    continue;
                }
            }
            if let Some(info) = &state.game_info {
                if info.stage.as_deref() == Some("GameStage_GameOver") && game.results.is_empty() {
                    game.results = info
                        .results
                        .iter()
                        .filter(|r| r.scope.as_deref() == Some("MatchScope_Game"))
                        .cloned()
                        .collect();
                    // Each game's results list every game so far: its own
                    // is the last.
                    if let Some(own) = game.results.last().cloned() {
                        game.results = vec![own];
                    }
                }
            }
            game.states.push(state);
        }
    }
    if players.is_empty() {
        return Err(Malformed::NoPlayers);
    }
    let seats: Vec<u32> = players.keys().copied().collect();
    // Seats numbered 1 up with none missing, so each player's index is
    // their seat's and every one has a name.
    if seats.len() > 2 || seats != (1..=seats.len() as u32).collect::<Vec<_>>() {
        return Err(Malformed::Seats(seats.len()));
    }
    let names: Vec<String> = players.values().map(|p| p.0.clone()).collect();
    let team_of = |team: u32| -> Option<Player> {
        players
            .iter()
            .find(|(_, (_, t))| *t == Some(team))
            .and_then(|(s, _)| Seat(*s).player())
    };
    let watcher = watcher(&claims, &seats)?;
    let mut m = log::Match {
        format: format!("Arena {format}"),
        comment: event.clone(),
        flags: Vec::new(),
        players: names,
        games: Vec::new(),
        winner: None,
        deck_sizes: None,
    };
    let mut details = Vec::new();
    for g in &games {
        let (game, detail, decks) = import_game(id, g, db, watcher, &team_of);
        if m.deck_sizes.is_none() {
            m.deck_sizes = decks;
        }
        m.games.push(game);
        details.push(detail);
    }
    if let Some(r) = final_results
        .iter()
        .find(|r| r.scope.as_deref() == Some("MatchScope_Match"))
    {
        if let Some(p) = r.winning_team_id.and_then(team_of) {
            let wins = m.games.iter().filter(|g| g.winner == Some(p)).count();
            let losses = m.games.iter().filter(|g| g.winner.is_some()).count() - wins;
            m.winner = Some((p, format!("{wins}-{losses}")));
        }
    }
    Ok(Imported {
        id: id.clone(),
        log: m,
        event,
        format,
        variant,
        watcher: watcher
            .player()
            .ok_or(Malformed::WatcherNotSeated(watcher.0))?,
        games: details,
    })
}

/// The seat whose client wrote the log: the one seat every message sent
/// to a seat alone went to. A connection's answer with no message after
/// it is the next match's, which a `split` before it knew that filed
/// under the match the client left.
fn watcher(claims: &[(u32, bool)], seated: &[u32]) -> Result<Seat, Malformed> {
    let this_match = match claims.iter().rposition(|(_, connect)| !connect) {
        Some(last) => &claims[..=last],
        None => &[],
    };
    let claimed: BTreeSet<u32> = this_match.iter().map(|(seat, _)| *seat).collect();
    match claimed.into_iter().collect::<Vec<_>>()[..] {
        [] => Err(Malformed::NoWatcher),
        [seat] if seated.contains(&seat) => Ok(Seat(seat)),
        [seat] => Err(Malformed::WatcherNotSeated(seat)),
        ref seats => Err(Malformed::WatcherSeats(seats.to_vec())),
    }
}

/// A game's board as the messages so far have built it.
#[derive(Default)]
struct Board {
    zones: HashMap<u32, Zone>,
    objects: HashMap<Id, Obj>,
    /// Objects a diff deleted, as they last were: an ability that has
    /// resolved still names its source for the lines it caused.
    gone: HashMap<Id, Obj>,
    life: BTreeMap<Seat, i32>,
    turn: RawTurnInfo,
}

impl Board {
    fn apply(&mut self, s: &RawState) {
        if s.kind.as_deref() == Some("GameStateType_Full") {
            self.zones.clear();
            self.objects.clear();
        }
        for z in &s.zones {
            self.zones.insert(
                z.zone_id,
                Zone {
                    kind: ZoneKind::of(&z.kind),
                    owner: z.owner_seat_id.map(Seat),
                    objects: z.object_instance_ids.iter().map(|o| Id(*o)).collect(),
                },
            );
        }
        for o in &s.game_objects {
            self.objects.insert(Id(o.instance_id), Obj::of(o));
        }
        for d in &s.diff_deleted_instance_ids {
            if let Some(o) = self.objects.remove(&Id(*d)) {
                self.gone.insert(Id(*d), o);
            }
        }
        for p in &s.players {
            if let Some(l) = p.life_total {
                self.life.insert(Seat(p.system_seat_number), l);
            }
        }
        // Combat's states end with its phase, and a diff resends only the
        // objects it changes: each combat starts with none attacking or
        // blocking (CR 506.4).
        let combat = |t: &RawTurnInfo| {
            t.phase.as_deref() == Some("Phase_Combat")
                && t.step.as_deref() != Some("Step_BeginCombat")
        };
        let was = combat(&self.turn);
        let is = s.turn_info.as_ref().map(combat);
        if was && is == Some(false) {
            for o in self.objects.values_mut() {
                o.attack = Attack::No;
                o.blocking.clear();
            }
            for o in &s.game_objects {
                if let Some(x) = self.objects.get_mut(&Id(o.instance_id)) {
                    *x = Obj::of(o);
                }
            }
        }
        if let Some(t) = &s.turn_info {
            let mut next = self.turn.clone();
            if t.phase.is_some() {
                next.phase = t.phase.clone();
                next.step = t.step.clone();
            }
            if t.turn_number.is_some() {
                next.turn_number = t.turn_number;
            }
            if t.active_player.is_some() {
                next.active_player = t.active_player;
            }
            self.turn = next;
        }
    }

    fn zone_kind(&self, z: u32) -> ZoneKind {
        self.zones.get(&z).map_or(ZoneKind::Other, |z| z.kind)
    }

    fn zone_of(&self, kind: ZoneKind, owner: Option<Seat>) -> Option<&Zone> {
        self.zones
            .values()
            .find(|z| z.kind == kind && (owner.is_none() || z.owner == owner))
    }

    fn object(&self, o: Id) -> Option<&Obj> {
        self.objects.get(&o).or_else(|| self.gone.get(&o))
    }

    fn name(&self, db: &CardDb, o: Id) -> Option<Card> {
        let obj = self.object(o)?;
        let grp = match obj.kind {
            ObjectKind::Ability => obj.source_grp?,
            _ => obj.grp,
        };
        let c = db.name(grp)?;
        Some(Card::new(&if c.token && !c.name.ends_with(" Token") {
            format!("{} Token", c.name)
        } else {
            c.name.clone()
        }))
    }

    /// The card an ability object is of: its parent's name, or the
    /// source grpId Arena gives it.
    fn ability_source(&self, db: &CardDb, ability: Id) -> Option<Card> {
        let obj = self.object(ability)?;
        obj.parent
            .and_then(|p| self.name(db, p))
            .or_else(|| self.name(db, ability))
    }

    fn seat_of(&self, o: Id) -> Option<Seat> {
        let obj = self.object(o)?;
        obj.controller.or(obj.owner)
    }

    fn target(&self, db: &CardDb, id: Id) -> Option<Target> {
        if id.0 == 1 || id.0 == 2 {
            return Seat(id.0).player().map(Target::Player);
        }
        let obj = self.objects.get(&id)?;
        match obj.kind {
            ObjectKind::Ability => Some(Target::Named(format!(
                "Triggered ability from {}",
                self.ability_source(db, id)?
            ))),
            _ => self.name(db, id).map(|c| Target::Object(Object::Card(c))),
        }
    }

    /// What is true now, or nothing if a zone or a life total hasn't
    /// been shown yet: a state checked against the engine has to be
    /// whole, or a missing zone reads as an empty one.
    fn state(&self, db: &CardDb, seats: usize, watcher: Seat) -> Option<State> {
        let players = (1..=seats as u32)
            .map(Seat)
            .map(|seat| {
                let hand_ids = self.zone_of(ZoneKind::Hand, Some(seat))?.objects.clone();
                let hand = if seat == watcher {
                    let named: Option<Vec<Card>> =
                        hand_ids.iter().map(|o| self.name(db, *o)).collect();
                    match named {
                        Some(cards) => Hand::Seen(cards),
                        None => Hand::Unseen(hand_ids.len()),
                    }
                } else {
                    Hand::Unseen(hand_ids.len())
                };
                let library = self.zone_of(ZoneKind::Library, Some(seat))?.objects.len();
                let graveyard = self
                    .zone_of(ZoneKind::Graveyard, Some(seat))?
                    .objects
                    .iter()
                    .filter_map(|o| self.name(db, *o))
                    .collect();
                let mut battlefield: Vec<Permanent> =
                    self.zone_of(ZoneKind::Battlefield, None).map(|z| {
                        z.objects
                            .iter()
                            .filter(|o| self.seat_of(**o) == Some(seat))
                            .map(|o| {
                                let kind = self.objects.get(o).map(|x| x.kind);
                                match (self.name(db, *o), kind) {
                                    (Some(c), Some(ObjectKind::Token)) => Permanent::Token(c),
                                    (Some(c), _) => Permanent::Card(c),
                                    (None, _) => Permanent::FaceDown,
                                }
                            })
                            .collect()
                    })?;
                battlefield.sort();
                let exile = self
                    .zones
                    .values()
                    .filter(|z| z.kind == ZoneKind::Exile)
                    .flat_map(|z| &z.objects)
                    .filter(|o| self.objects.get(o).and_then(|x| x.owner) == Some(seat))
                    .count();
                Some(Seen {
                    life: *self.life.get(&seat)?,
                    hand,
                    library,
                    graveyard,
                    battlefield,
                    exile,
                })
            })
            .collect::<Option<_>>()?;
        Some(State { players })
    }
}

/// The game's lines, its detail and the players' deck sizes.
fn import_game(
    id: &MatchId,
    g: &GameMessages,
    db: &CardDb,
    watcher: Seat,
    team_of: &dyn Fn(u32) -> Option<Player>,
) -> (log::Game, GameDetail, Option<Vec<usize>>) {
    // Each spell's and ability's targets, as Arena first shows them: a
    // `TargetSpec` persistent annotation from it to each target, which
    // comes in a state after the one that put it on the stack.
    let mut targets: HashMap<Id, Vec<Id>> = HashMap::new();
    for s in &g.states {
        for a in &s.persistent_annotations {
            if !a.is("TargetSpec") {
                continue;
            }
            let Some(from) = a.affector_id.and_then(|x| u32::try_from(x).ok()) else {
                continue;
            };
            let to = targets.entry(Id(from)).or_default();
            for t in &a.affected_ids {
                if let Ok(t) = u32::try_from(*t) {
                    if !to.contains(&Id(t)) {
                        to.push(Id(t));
                    }
                }
            }
        }
    }

    // Each ability instance a player activated: Arena's `UserActionTaken`
    // can come in a later state than the instance it names.
    let activated: HashSet<Id> = g
        .states
        .iter()
        .flat_map(|s| &s.annotations)
        .filter_map(Happened::of)
        .filter_map(|h| match h {
            Happened::Acted {
                object,
                action: Action::Activate,
                ..
            } => Some(object),
            _ => None,
        })
        .collect();
    let mut resolving: Option<Id> = None;
    let mut board = Board::default();
    let mut entries: Vec<Entry> = Vec::new();
    let mut detail = GameDetail::default();
    let mut decks: Option<Vec<usize>> = None;
    let mut turn: Option<Turn> = None;
    let mut turns_taken: BTreeMap<Seat, u32> = BTreeMap::new();
    let mut began = false;
    let mut main_checked: Option<u32> = None;
    let mut attacked: HashSet<Id> = HashSet::new();
    let mut blocked: HashSet<(Id, Id)> = HashSet::new();
    let mut seats = 2;
    let push = |entries: &mut Vec<Entry>, turn: Option<Turn>, event: Event| {
        let text = describe(&event);
        entries.push(Entry {
            time: None,
            turn,
            event,
            text,
        });
    };
    for s in &g.states {
        board.apply(s);
        detail.states += 1;
        if !s.players.is_empty() {
            seats = seats.max(s.players.len());
        }
        // Each library and hand before the first draw is the deck.
        if decks.is_none() && board.turn.turn_number.is_none() {
            let sizes: Option<Vec<usize>> = (1..=seats as u32)
                .map(|seat| {
                    [ZoneKind::Library, ZoneKind::Hand]
                        .iter()
                        .map(|k| board.zone_of(*k, Some(Seat(seat))).map(|z| z.objects.len()))
                        .sum::<Option<usize>>()
                })
                .collect();
            decks = sizes.filter(|s| s.iter().all(|n| *n > 0));
        }
        // A turn begun.
        // zero: Arena numbers turns from 1, so none yet is before the first, which the next line skips
        let number = board.turn.turn_number.unwrap_or(0);
        if number > 0 && number > t_global(&turns_taken) {
            let Some(active) = board.turn.active_player.map(Seat) else {
                continue;
            };
            if !began {
                began = true;
                pregame(&board, active, seats, &mut entries);
            }
            let n = turns_taken.entry(active).or_default();
            *n += 1;
            if let Some(p) = active.player() {
                turn = Some(Turn {
                    number: *n,
                    active: p,
                    extra: false,
                });
                push(&mut entries, turn, Event::TurnBegins(turn.expect("set")));
            }
            attacked.clear();
            blocked.clear();
        }
        // The first main phase's start: what is true.
        let phase = board.turn.phase.as_deref().and_then(Phase::of);
        if began && phase == Some(Phase::Main1) && main_checked != Some(number) {
            main_checked = Some(number);
            if let Some(state) = board.state(db, seats, watcher) {
                push(&mut entries, turn, Event::State(state));
            }
        }
        // Attacks and blocks, as each is declared, before what they
        // trigger.
        let mut by_defender: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        let mut objs: Vec<(&Id, &Obj)> = board.objects.iter().collect();
        objs.sort_by_key(|(id, _)| **id);
        // An attacker no longer attacking may attack again in a later
        // combat (an additional combat phase, CR 506.1).
        attacked.retain(|a| board.objects.get(a).is_some_and(|o| o.attack != Attack::No));
        blocked.retain(|(b, a)| board.objects.get(b).is_some_and(|o| o.blocking.contains(a)));
        for (oid, o) in &objs {
            if let Attack::Declared(t) = o.attack {
                let on_field = o
                    .zone
                    .is_some_and(|z| board.zone_kind(z) == ZoneKind::Battlefield);
                if on_field && attacked.insert(**oid) {
                    by_defender.entry(t).or_default().push(**oid);
                }
            }
        }
        for (defender, attackers) in by_defender {
            let defender = match board.target(db, defender) {
                Some(Target::Player(p)) => Defender::Player(p),
                Some(Target::Object(Object::Card(c))) => Defender::Permanent {
                    controller: board
                        .seat_of(defender)
                        .and_then(Seat::player)
                        .unwrap_or(Player(0)),
                    card: c,
                },
                _ => continue,
            };
            let seen: Vec<Object> = attackers
                .iter()
                .filter_map(|a| board.name(db, *a))
                .map(Object::Card)
                .collect();
            push(
                &mut entries,
                turn,
                Event::Attacked {
                    defender,
                    attackers: Attackers::Seen(seen),
                },
            );
        }
        for (oid, o) in &objs {
            for a in &o.blocking {
                if !blocked.insert((**oid, *a)) {
                    continue;
                }
                if let (Some(b), Some(at)) = (board.name(db, **oid), board.name(db, *a)) {
                    push(
                        &mut entries,
                        turn,
                        Event::Blocks {
                            blocker: Object::Card(b),
                            attacker: Object::Card(at),
                        },
                    );
                }
            }
        }
        let happened: Vec<Happened> = s.annotations.iter().filter_map(Happened::of).collect();
        let mut draws: Vec<(Seat, Option<Id>)> = Vec::new();
        for h in &happened {
            match h {
                Happened::Moved {
                    object,
                    from,
                    to,
                    why,
                    by,
                } => {
                    let seat = board
                        .zone_of_id(*from)
                        .and_then(|z| z.owner)
                        .or_else(|| board.seat_of(*object));
                    let player = seat.and_then(Seat::player);
                    let card = board.name(db, *object);
                    let by = by.or(resolving);
                    match (why, player, card) {
                        (Transfer::PlayLand, Some(p), Some(c)) => push(
                            &mut entries,
                            turn,
                            Event::PlaysLand {
                                player: board.seat_of(*object).and_then(Seat::player).unwrap_or(p),
                                card: Object::Card(c),
                            },
                        ),
                        (Transfer::CastSpell, Some(p), Some(c)) => {
                            let aims = targets
                                .get(object)
                                .map(|ts| {
                                    ts.iter()
                                        .filter_map(|t| board.target(db, *t))
                                        .map(|target| Aim { target, note: None })
                                        .collect()
                                })
                                // zero: no TargetSpec names it, so it targets nothing
                                .unwrap_or_default();
                            push(
                                &mut entries,
                                turn,
                                Event::Casts(Cast {
                                    player: board
                                        .seat_of(*object)
                                        .and_then(Seat::player)
                                        .unwrap_or(p),
                                    card: Object::Card(c),
                                    via: None,
                                    modes: Vec::new(),
                                    revealing: Vec::new(),
                                    targets: aims,
                                    x: None,
                                    gift: None,
                                    text: None,
                                }),
                            );
                        }
                        (Transfer::Draw, _, _) => {
                            if let Some(z) = board.zones.get(to).and_then(|z| z.owner) {
                                draws.push((z, by));
                            }
                        }
                        (Transfer::Discard, Some(p), c) => push(
                            &mut entries,
                            turn,
                            Event::Discards {
                                player: p,
                                cards: vec![c.map_or(Object::Unnamed(p), Object::Card)],
                            },
                        ),
                        (Transfer::Mill, Some(p), Some(c)) => push(
                            &mut entries,
                            turn,
                            Event::Mills {
                                player: p,
                                cards: log::Moved::Seen(vec![c]),
                            },
                        ),
                        (Transfer::Sacrifice, _, Some(c)) => {
                            if let Some(p) = board
                                .zone_of_id(*to)
                                .and_then(|z| z.owner)
                                .and_then(Seat::player)
                            {
                                push(&mut entries, turn, Event::Sacrifices { player: p, card: c })
                            }
                        }
                        (Transfer::Countered, _, Some(c)) => {
                            let with = by.and_then(|b| board.ability_source(db, b));
                            let who = by.and_then(|b| board.seat_of(b)).and_then(Seat::player);
                            if let (Some(with), Some(p)) = (with, who) {
                                push(
                                    &mut entries,
                                    turn,
                                    Event::Counters {
                                        player: p,
                                        spell: log::Source::Card(c),
                                        with: log::Source::Card(with),
                                    },
                                );
                            }
                        }
                        _ => {}
                    }
                    let _ = board.zone_kind(*to);
                }
                Happened::Acted {
                    player,
                    object,
                    action: Action::Activate,
                    ability,
                } => {
                    let Some(p) = player.player() else { continue };
                    let Some(source) = board.ability_source(db, *object) else {
                        continue;
                    };
                    let text = ability
                        .and_then(|a| db.ability(a, source.name()))
                        // zero: an ability Arena's database has no text for is named only by its card, as a Magic Online line cut off before its text
                        .unwrap_or_default();
                    let aims = targets
                        .get(object)
                        .map(|ts| {
                            ts.iter()
                                .filter_map(|t| board.target(db, *t))
                                .map(|target| Aim { target, note: None })
                                .collect()
                        })
                        // zero: no TargetSpec names it, so it targets nothing
                        .unwrap_or_default();
                    push(
                        &mut entries,
                        turn,
                        Event::Activates(log::Activation {
                            player: p,
                            card: Object::Card(source),
                            ability: text,
                            modes: Vec::new(),
                            targets: aims,
                            x: None,
                        }),
                    );
                }
                Happened::AbilityCreated { source, ability } => {
                    let grp = board.objects.get(ability).map(|o| o.grp);
                    if activated.contains(ability) || grp.is_some_and(|g| db.activated(g)) {
                        continue;
                    }
                    // Only an ability on the stack is a trigger's: a mana
                    // ability resolves where it is (CR 605.3b).
                    let on_stack = board
                        .objects
                        .get(ability)
                        .and_then(|o| o.zone)
                        .is_some_and(|z| board.zone_kind(z) == ZoneKind::Stack);
                    if !on_stack {
                        continue;
                    }
                    let Some(card) = board.name(db, *source).or_else(|| board.name(db, *ability))
                    else {
                        continue;
                    };
                    let Some(p) = board
                        .seat_of(*ability)
                        .or_else(|| board.seat_of(*source))
                        .and_then(Seat::player)
                    else {
                        continue;
                    };
                    let text = board
                        .objects
                        .get(ability)
                        .and_then(|o| db.ability(o.grp, card.name()));
                    let aims = targets
                        .get(ability)
                        .map(|ts| {
                            ts.iter()
                                .filter_map(|t| board.target(db, *t))
                                .map(|target| Aim { target, note: None })
                                .collect()
                        })
                        // zero: no TargetSpec names it, so it targets nothing
                        .unwrap_or_default();
                    push(
                        &mut entries,
                        turn,
                        Event::Trigger(log::Trigger {
                            player: p,
                            source: log::Source::Card(card),
                            ability: text,
                            modes: Vec::new(),
                            targets: aims,
                        }),
                    );
                }
                Happened::Damage {
                    source,
                    to,
                    amount,
                    combat,
                } => {
                    let source = board
                        .name(db, *source)
                        .or_else(|| board.ability_source(db, *source));
                    if let (Some(source), Some(to)) = (source, board.target(db, *to)) {
                        detail.damage.push(Damage {
                            source,
                            to,
                            amount: *amount,
                            combat: *combat,
                        });
                    }
                }
                Happened::ManaPaid { source, spell } => {
                    let from = board
                        .name(db, *source)
                        .or_else(|| board.ability_source(db, *source));
                    let paid_for = board
                        .name(db, *spell)
                        .or_else(|| board.ability_source(db, *spell));
                    if let (Some(from), Some(paid_for)) = (from, paid_for) {
                        detail.mana_paid.push(ManaPaid { from, paid_for });
                    }
                }
                Happened::Shuffled(seat) => {
                    if let Some(p) = seat.player() {
                        push(&mut entries, turn, Event::Shuffles(p));
                    }
                }
                Happened::Scried { top, bottom } => {
                    let p = turn.map(|t| t.active);
                    if let Some(p) = p {
                        push(
                            &mut entries,
                            turn,
                            Event::Scry {
                                player: p,
                                count: (top + bottom) as u32,
                                top: *top as u32,
                                bottom: *bottom as u32,
                            },
                        );
                    }
                }
                Happened::Resolving(o) => resolving = Some(*o),
                Happened::Resolved(o) => {
                    if resolving == Some(*o) {
                        resolving = None;
                    }
                }
                Happened::Acted { .. } => {}
            }
        }
        // Draws, one line per player and source, as Magic Online's.
        let mut grouped: Vec<((Seat, Option<Card>), u32)> = Vec::new();
        for (seat, by) in draws {
            let source = by.and_then(|b| board.ability_source(db, b));
            match grouped
                .iter_mut()
                .find(|(k, _)| k.0 == seat && k.1 == source)
            {
                Some((_, n)) => *n += 1,
                None => grouped.push(((seat, source), 1)),
            }
        }
        for ((seat, source), count) in grouped {
            let Some(p) = seat.player() else { continue };
            let in_draw_step = board.turn.step.as_deref() == Some("Step_Draw")
                && board.turn.active_player == Some(seat.0);
            let with = match (source, in_draw_step && count == 1) {
                (_, true) => None,
                (Some(c), false) => Some(log::Source::Card(c)),
                (None, false) => Some(log::Source::Named("an effect".into())),
            };
            push(
                &mut entries,
                turn,
                Event::Draws {
                    player: p,
                    count,
                    with,
                },
            );
        }
    }
    // How it ended.
    let mut winner = None;
    if let Some(r) = g.results.first() {
        winner = r.winning_team_id.and_then(team_of);
        let loser = winner.map(|w| Player(1 - w.0.min(1)));
        match (r.reason.as_deref(), loser, winner) {
            (Some("ResultReason_Concede"), Some(l), _) => {
                push(&mut entries, turn, Event::Concedes(l))
            }
            (_, _, Some(w)) => push(&mut entries, turn, Event::Wins(w)),
            _ => {}
        }
    }
    let game = log::Game {
        number: g.number,
        id: id.game_id(g.number),
        started: None,
        notes: Vec::new(),
        entries,
        winner,
        completed: winner.is_some(),
    };
    (game, detail, decks)
}

/// The turns begun so far, both players'.
fn t_global(taken: &BTreeMap<Seat, u32>) -> u32 {
    taken.values().sum()
}

/// The lines before the first turn: who plays first and each player's
/// mulligans, from the hand each begins with. Arena's London mulligan
/// always deals seven and has the player bottom one card per mulligan
/// (CR 103.5), so a hand of `7 - n` is `n` mulligans.
fn pregame(board: &Board, starter: Seat, seats: usize, entries: &mut Vec<Entry>) {
    let mut push = |event: Event| {
        let text = describe(&event);
        entries.push(Entry {
            time: None,
            turn: None,
            event,
            text,
        });
    };
    if let Some(p) = starter.player() {
        push(Event::PlaysFirst {
            player: p,
            first: true,
        });
    }
    for seat in (1..=seats as u32).map(Seat) {
        let Some(p) = seat.player() else { continue };
        // A hand not shown yet is no keep, never seven mulligans.
        let Some(hand) = board
            .zone_of(ZoneKind::Hand, Some(seat))
            .map(|z| z.objects.len())
        else {
            continue;
        };
        let hand = hand.min(crate::game::HAND_SIZE) as u32;
        let taken = crate::game::HAND_SIZE as u32 - hand;
        for k in 1..=taken {
            push(Event::Mulligan {
                player: p,
                to: crate::game::HAND_SIZE as u32 - k,
            });
        }
        push(Event::Keeps {
            player: p,
            hand,
            bottomed: taken,
        });
    }
}

impl Board {
    fn zone_of_id(&self, z: u32) -> Option<&Zone> {
        self.zones.get(&z)
    }
}

/// A line's text in Magic Online's words, near enough to read: `replay
/// --game` prints it beside what the engine did.
fn describe(e: &Event) -> String {
    use Event::*;
    let p = |p: &Player| format!("P{}", p.0 + 1);
    let obj = |o: &Object| match o {
        Object::Card(c) => format!("[{c}]"),
        other => format!("{other:?}"),
    };
    let aims = |a: &[Aim]| {
        if a.is_empty() {
            String::new()
        } else {
            let ts: Vec<String> = a
                .iter()
                .map(|a| match &a.target {
                    Target::Player(q) => p(q),
                    Target::Object(o) => obj(o),
                    Target::Named(n) => n.clone(),
                    Target::Nothing => "nothing".into(),
                })
                .collect();
            format!(" targeting {}", ts.join(", "))
        }
    };
    match e {
        PlaysFirst { player, .. } => format!("{} chooses to play first.", p(player)),
        Mulligan { player, to } => format!("{} mulligans to {to} cards.", p(player)),
        Keeps {
            player,
            hand,
            bottomed,
        } => format!(
            "{} puts {bottomed} cards on the bottom and begins the game with {hand} cards in hand.",
            p(player)
        ),
        TurnBegins(t) => format!("Turn {}: {}", t.number, p(&t.active)),
        PlaysLand { player, card } => format!("{} plays {}.", p(player), obj(card)),
        Casts(c) => format!(
            "{} casts {}{}.",
            p(&c.player),
            obj(&c.card),
            aims(&c.targets)
        ),
        Activates(a) => format!(
            "{} activates {}'s ability ({}){}.",
            p(&a.player),
            obj(&a.card),
            a.ability,
            aims(&a.targets)
        ),
        Trigger(t) => format!(
            "{} puts triggered ability from {:?} onto the stack ({}){}.",
            p(&t.player),
            t.source,
            t.ability.as_deref().unwrap_or(""),
            aims(&t.targets)
        ),
        Draws {
            player,
            count,
            with,
        } => match with {
            None => format!("{} draws a card.", p(player)),
            Some(s) => format!("{} draws {count} cards with {s:?}.", p(player)),
        },
        State(s) => {
            let each: Vec<String> = s
                .players
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    format!(
                        "P{}: {} life, {} in hand, {} in library, {} in graveyard, {} permanents",
                        i + 1,
                        x.life,
                        x.hand.len(),
                        x.library,
                        x.graveyard.len(),
                        x.battlefield.len()
                    )
                })
                .collect();
            format!("[state] {}", each.join("; "))
        }
        other => format!("{other:?}"),
    }
}

/// A match's lines as a test fixture: each read and written again with
/// only the fields an import reads, so account ids, settings and the
/// client's other chatter are gone, players' names replaced by their
/// seats (`P1`, `P2`), the match's id by [`FIXTURE_MATCH`], and of the games only game `game`'s first `states`
/// states. With the grpIds and ability ids those lines name, which is
/// the part of the card database the fixture needs
/// ([`CardDb::subset`]).
/// The match id every fixture has: Arena's own is the match's on Arena's
/// servers and in the players' histories, so it goes too.
pub const FIXTURE_MATCH: &str = "00000000-0000-4000-8000-000000000000";

pub fn fixture(
    lines: &[String],
    game: u32,
    states: usize,
) -> Result<(Vec<String>, BTreeSet<u32>), Malformed> {
    let mut out = Vec::new();
    let mut ids = BTreeSet::new();
    let mut number: Option<u32> = None;
    let mut kept = 0;
    for (i, line) in lines.iter().enumerate() {
        let mut raw: RawLine =
            facet_json::from_str(line).map_err(|e| Malformed::Json(i, e.to_string()))?;
        raw.timestamp = None;
        if let Some(info) = raw
            .match_game_room_state_changed_event
            .as_mut()
            .and_then(|e| e.game_room_info.as_mut())
        {
            if let Some(config) = info.game_room_config.as_mut() {
                if config.match_id.is_some() {
                    config.match_id = Some(FIXTURE_MATCH.to_string());
                }
                for p in &mut config.reserved_players {
                    p.player_name = p.system_seat_id.map(|s| format!("P{s}"));
                }
            }
        }
        if let Some(gre) = raw.gre_to_client_event.as_mut() {
            gre.gre_to_client_messages.retain_mut(|m| {
                let Some(state) = m.game_state_message.as_mut() else {
                    // Only the seat a message went to, which says whose
                    // log it is.
                    return m.kind == "GREMessageType_ConnectResp";
                };
                if let Some(info) = state.game_info.as_mut() {
                    if info.match_id.is_some() {
                        info.match_id = Some(FIXTURE_MATCH.to_string());
                    }
                    if let Some(n) = info.game_number {
                        number = Some(n);
                    }
                }
                // Persistent annotations an import reads are targets.
                state.persistent_annotations.retain(|a| a.is("TargetSpec"));
                state.annotations.retain(|a| Happened::of(a).is_some());
                let keep = number == Some(game) && kept < states;
                kept += keep as usize;
                keep
            });
            if gre.gre_to_client_messages.is_empty() {
                continue;
            }
            for m in &gre.gre_to_client_messages {
                let Some(state) = &m.game_state_message else {
                    continue;
                };
                for o in &state.game_objects {
                    ids.insert(o.grp_id);
                    ids.extend(o.object_source_grp_id);
                }
                for a in &state.annotations {
                    if let Some(Happened::Acted {
                        ability: Some(x), ..
                    }) = Happened::of(a)
                    {
                        ids.insert(x);
                    }
                }
            }
        }
        out.push(facet_json::to_string(&raw).map_err(|e| Malformed::Json(i, e.to_string()))?);
    }
    Ok((out, ids))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_read_as_oracle_text() {
        assert_eq!(
            oracle_symbols("{o2}, {oT}, Sacrifice X: Add {oG}{oWU}."),
            "{2}, {T}, Sacrifice X: Add {G}{W/U}."
        );
        assert_eq!(oracle_symbols("{o1oR}"), "{1}{R}");
        assert_eq!(
            plain("Worf, <nobr>Honor-Bound</nobr> Warrior"),
            "Worf, Honor-Bound Warrior"
        );
    }

    #[test]
    fn a_match_id_is_only_a_uuid() {
        assert!(MatchId::new("4b8638ee-0f0a-409a-a875-efa526c17979").is_some());
        assert!(MatchId::new("../etc/passwd").is_none());
        assert!(MatchId::new("").is_none());
    }

    #[test]
    fn merging_keeps_each_line_once_in_order() {
        let a = vec!["1".to_string(), "2".to_string()];
        let b = vec!["2".to_string(), "3".to_string()];
        assert_eq!(merge(&a, &b), vec!["1", "2", "3"]);
        assert_eq!(merge(&b, &b), b);
    }
}
