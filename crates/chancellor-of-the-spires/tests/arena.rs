//! MTG Arena's logs imported (`arena`) and replayed (`replay`), on two
//! fixtures cut from real matches with `chancellor-logs arena fixture`:
//! only the fields an import reads, the players as their seats `P1` and
//! `P2`, no account ids, and with each the Arena card names and the
//! Scryfall cards they need.
//!
//! - `ladder`: a Traditional Ladder (best-of-three constructed) game's
//!   first four turns each, watched by P2, which has every kind of line
//!   the import makes but blocks.
//! - `draft`: a Premier Draft game to the fourth turn's landfall trigger,
//!   just before the Station card the engine refuses, which the engine
//!   replays whole, checking Arena's state at each first main phase.
//! - `seatless` and `seat-conflict`: the draft game's first four lines,
//!   with no message sent to a seat, and with one sent to P1 among P2's.

use std::collections::HashMap;
use std::path::PathBuf;

use chancellor_of_the_spires::arena::{self, CardDb, MatchId};
use chancellor_of_the_spires::deck::{self, CardText};
use chancellor_of_the_spires::log::{
    self, Attackers, Card, Defender, Event, Hand, Object, Permanent, Player, Target,
};
use chancellor_of_the_spires::replay::{replay, Checked, Divergence, End, Stop};
use chip_scryfall::bulk::BulkCard;
use chip_scryfall::index::Index;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/arena")
        .join(name)
}

fn lines(name: &str) -> Vec<String> {
    std::fs::read_to_string(fixture(&format!("{name}.jsonl")))
        .expect("the fixture")
        .lines()
        .map(str::to_string)
        .collect()
}

fn import(name: &str) -> arena::Imported {
    import_lines(name, &lines(name)).expect("it imports")
}

/// `lines` imported with the card names of fixture `cards`.
fn import_lines(cards: &str, lines: &[String]) -> Result<arena::Imported, arena::Malformed> {
    let db = CardDb::from_tsv(
        &std::fs::read_to_string(fixture(&format!("{cards}.cards.tsv"))).expect("its cards"),
    );
    let id = MatchId::new("0").expect("an id");
    arena::import(&id, lines, &db)
}

/// The engine's text of each card the fixture names, by name and by each
/// face's.
fn texts(name: &str) -> HashMap<String, CardText> {
    let text = std::fs::read_to_string(fixture(&format!("{name}.oracle.jsonl"))).expect("oracle");
    let records = text
        .lines()
        .map(|l| facet_json::from_str::<BulkCard>(l).expect("a bulk card"));
    let (index, _) = Index::build(records, None);
    let mut out = HashMap::new();
    for c in index.cards.values() {
        out.insert(c.name.clone(), deck::text(c));
    }
    out
}

fn card(n: &str) -> Card {
    Card::new(n)
}

fn states(g: &log::Game) -> Vec<&log::State> {
    g.entries
        .iter()
        .filter_map(|e| match &e.event {
            Event::State(s) => Some(s),
            _ => None,
        })
        .collect()
}

#[test]
fn a_player_log_splits_into_its_matches_by_room_and_game_info() {
    let log = r#"[UnityCrossThreadLogger]12/19/2026 11:43:56 AM: Match to X: GreToClientEvent
{ "timestamp": "1", "matchGameRoomStateChangedEvent": { "gameRoomInfo": { "gameRoomConfig": { "matchId": "aaaa-1" } } } }
noise the client prints
{ "timestamp": "2", "greToClientEvent": { "greToClientMessages": [] } }
{ "timestamp": "3", "InventoryInfo": {} }
{ "timestamp": "4", "greToClientEvent": { "greToClientMessages": [ { "type": "GREMessageType_GameStateMessage", "gameStateMessage": { "gameInfo": { "matchID": "bbbb-2" } } } ] } }
{ "timestamp": "5", "greToClientEvent": { "greToClientMessages": [] } }
"#;
    let split = arena::split(log);
    let ids: Vec<&str> = split.keys().map(|k| k.as_str()).collect();
    assert_eq!(ids, ["aaaa-1", "bbbb-2"]);
    assert_eq!(split.values().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
    // A pull again keeps each line once.
    let a = &split[&MatchId::new("aaaa-1").unwrap()];
    assert_eq!(arena::merge(a, a), *a);
}

#[test]
fn a_connection_naming_no_match_is_the_next_matchs() {
    let log = r#"{ "timestamp": "1", "greToClientEvent": { "greToClientMessages": [ { "type": "GREMessageType_GameStateMessage", "systemSeatIds": [2], "gameStateMessage": { "gameInfo": { "matchID": "aaaa-1" } } } ] } }
{ "timestamp": "2", "greToClientEvent": { "greToClientMessages": [ { "type": "GREMessageType_ConnectResp", "systemSeatIds": [1] } ] } }
{ "timestamp": "3", "matchGameRoomStateChangedEvent": { "gameRoomInfo": { "gameRoomConfig": { "matchId": "bbbb-2" } } } }
"#;
    let split = arena::split(log);
    let a = &split[&MatchId::new("aaaa-1").unwrap()];
    let b = &split[&MatchId::new("bbbb-2").unwrap()];
    assert_eq!(a.len(), 1);
    assert!(b[0].contains("ConnectResp"), "{b:?}");
}

#[test]
fn the_watcher_is_the_seat_arenas_messages_went_to() {
    // Every message of the draft fixture went to seat 2 alone.
    let m = import("draft");
    assert_eq!(m.watcher, Player(1));
    let s = states(&m.log.games[0]);
    assert!(matches!(s[0].players[0].hand, Hand::Unseen(_)));
    assert!(matches!(s[0].players[1].hand, Hand::Seen(_)));
    // The client connecting to its next match, filed under this one by a
    // split that didn't know better, says nothing about this one.
    let mut lines = lines("draft");
    lines.push(
        r#"{"greToClientEvent":{"greToClientMessages":[{"type":"GREMessageType_ConnectResp","systemSeatIds":[1]}]}}"#
            .to_string(),
    );
    assert_eq!(
        import_lines("draft", &lines).expect("it imports").watcher,
        Player(1)
    );
}

#[test]
fn a_log_that_never_says_whose_client_wrote_it_is_refused() {
    let refused = import_lines("draft", &lines("seatless")).expect_err("refused");
    assert_eq!(refused, arena::Malformed::NoWatcher);
    assert_eq!(
        refused.to_string(),
        "no message says whose client wrote the log"
    );
}

#[test]
fn a_log_whose_messages_went_to_both_seats_is_refused() {
    let refused = import_lines("draft", &lines("seat-conflict")).expect_err("refused");
    assert_eq!(refused, arena::Malformed::WatcherSeats(vec![1, 2]));
    assert_eq!(
        refused.to_string(),
        "the log's messages went to seats 1 and 2, so whose client wrote it is unknown"
    );
}

#[test]
fn a_fixture_keeps_no_names_or_account_ids() {
    for name in ["ladder", "draft", "seatless", "seat-conflict"] {
        for l in lines(name) {
            assert!(!l.contains("userId"), "{name}: {l}");
            assert!(!l.contains("sessionId"), "{name}: {l}");
            for key in ["\"matchId\":", "\"matchID\":"] {
                if let Some((_, rest)) = l.split_once(key) {
                    assert!(
                        rest.trim_start()
                            .starts_with(&format!("\"{}\"", arena::FIXTURE_MATCH)),
                        "{name}: {l}"
                    );
                }
            }
        }
        for l in lines(name).iter().filter(|l| l.contains("reservedPlayers")) {
            assert!(
                l.contains(r#""playerName":"P1""#) && l.contains(r#""playerName":"P2""#),
                "{name}: {l}"
            );
        }
    }
    for name in ["ladder", "draft"] {
        assert_eq!(import(name).log.players, ["P1", "P2"]);
    }
}

#[test]
fn arenas_match_reads_as_the_logs_header_and_setup() {
    let m = import("ladder");
    assert_eq!(m.log.format, "Arena Constructed");
    assert_eq!(m.log.comment, "Traditional_Ladder");
    assert_eq!(m.event, "Traditional_Ladder");
    assert_eq!(m.variant, "Normal");
    assert_eq!(m.watcher, Player(1));
    assert_eq!(m.log.deck_sizes, Some(vec![60, 60]));
    let g = &m.log.games[0];
    let first: Vec<&Event> = g.entries.iter().take(4).map(|e| &e.event).collect();
    assert_eq!(
        first,
        [
            &Event::PlaysFirst {
                player: Player(1),
                first: true
            },
            &Event::Keeps {
                player: Player(0),
                hand: 7,
                bottomed: 0
            },
            &Event::Keeps {
                player: Player(1),
                hand: 7,
                bottomed: 0
            },
            &Event::TurnBegins(log::Turn {
                number: 1,
                active: Player(1),
                extra: false
            }),
        ]
    );
    // Turns are each player's own count, as Magic Online numbers them.
    let turns: Vec<(u32, u8)> = g
        .entries
        .iter()
        .filter_map(|e| match e.event {
            Event::TurnBegins(t) => Some((t.number, t.active.0)),
            _ => None,
        })
        .collect();
    assert_eq!(
        turns,
        [
            (1, 1),
            (1, 0),
            (2, 1),
            (2, 0),
            (3, 1),
            (3, 0),
            (4, 1),
            (4, 0)
        ]
    );
}

#[test]
fn arenas_state_is_each_players_life_and_zones_with_only_the_watchers_hand_seen() {
    let m = import("ladder");
    let g = &m.log.games[0];
    let s = states(g);
    // One at each turn's first main phase.
    assert_eq!(s.len(), 8);
    let start = s[0];
    assert_eq!(start.players[0].life, 20);
    assert_eq!(start.players[0].hand, Hand::Unseen(7));
    assert_eq!(start.players[0].library, 53);
    let Hand::Seen(hand) = &start.players[1].hand else {
        panic!("the watcher's hand is seen");
    };
    assert_eq!(hand.len(), 7);
    assert!(hand.contains(&card("Patchwork Beastie")));
    // P1's third turn: both players at 18, as Arena says.
    let third = s[5];
    assert_eq!(
        [third.players[0].life, third.players[1].life],
        [18, 18],
        "{third:?}"
    );
    assert_eq!(third.players[1].graveyard.len(), 8);
    assert!(third.players[1]
        .battlefield
        .contains(&Permanent::Card(card("Hit It!"))));
    let fourth = s[7];
    assert_eq!(fourth.players[0].life, 6);
}

#[test]
fn arenas_annotations_read_as_magic_onlines_lines() {
    let m = import("ladder");
    let g = &m.log.games[0];
    let has = |want: &Event| g.entries.iter().any(|e| &e.event == want);
    let beastie = || Object::Card(card("Patchwork Beastie"));
    assert!(has(&Event::PlaysLand {
        player: Player(1),
        card: Object::Card(card("Starting Town")),
    }));
    assert!(has(&Event::Mills {
        player: Player(1),
        cards: log::Moved::Seen(vec![card("Thornspire Verge")]),
    }));
    assert!(has(&Event::Discards {
        player: Player(1),
        cards: vec![Object::Card(card("Balustrade Wurm"))],
    }));
    assert!(has(&Event::Attacked {
        defender: Defender::Player(Player(0)),
        attackers: Attackers::Seen(vec![beastie(), Object::Card(card("Fear of Missing Out"))]),
    }));
    assert!(has(&Event::Scry {
        player: Player(0),
        count: 1,
        top: 0,
        bottom: 1,
    }));
    assert!(has(&Event::Draws {
        player: Player(0),
        count: 1,
        with: Some(log::Source::Card(card("Opt"))),
    }));
    // A spell's target, which Arena shows in a later state than the cast.
    let charm = g
        .entries
        .iter()
        .find_map(|e| match &e.event {
            Event::Casts(c) if c.card == Object::Card(card("Prismari Charm")) => Some(c),
            _ => None,
        })
        .expect("Prismari Charm cast");
    assert_eq!(charm.player, Player(0));
    assert_eq!(
        charm.targets.iter().map(|a| &a.target).collect::<Vec<_>>(),
        [&Target::Object(beastie())]
    );
    // A trigger, after the attack that triggered it, with its text and
    // target.
    let at = |want: &dyn Fn(&Event) -> bool| g.entries.iter().position(|e| want(&e.event));
    let attack = at(&|e| matches!(e, Event::Attacked { .. })).expect("an attack");
    let trigger = at(&|e| {
        matches!(e, Event::Trigger(t) if t.source == log::Source::Card(card("Fear of Missing Out"))
            && !t.targets.is_empty())
    })
    .expect("its trigger");
    assert!(attack < trigger);
    let Event::Trigger(t) = &g.entries[trigger].event else {
        unreachable!()
    };
    assert!(t
        .ability
        .as_deref()
        .is_some_and(|a| a.starts_with("Delirium — Whenever Fear of Missing Out attacks")));
    // An activated ability is the player's, never a trigger as well.
    let wurm = |e: &Event| match e {
        Event::Activates(a) => a.card == Object::Card(card("Balustrade Wurm")),
        Event::Trigger(t) => t.source == log::Source::Card(card("Balustrade Wurm")),
        _ => false,
    };
    assert_eq!(g.entries.iter().filter(|e| wurm(&e.event)).count(), 1);
    assert!(g.unrecognised().next().is_none());
    // What no line carries: damage and mana payments.
    let d = &m.games[0];
    // Fear of Missing Out's extra combat on turn 7 is a second hit from
    // the Wurm, not a repeat.
    let hits = |name: &str, amount: u32| {
        d.damage
            .iter()
            .filter(|x| {
                x.combat
                    && x.source == card(name)
                    && x.to == Target::Player(Player(0))
                    && x.amount == amount
            })
            .count()
    };
    assert_eq!(d.damage.len(), 4, "{:?}", d.damage);
    assert_eq!(hits("Fear of Missing Out", 2), 2);
    assert_eq!(hits("Balustrade Wurm", 5), 2);
    assert!(!d.mana_paid.is_empty());
}

#[test]
fn a_draft_game_replays_with_every_state_arena_shows_the_engines() {
    let m = import("draft");
    assert_eq!(m.log.format, "Arena Limited");
    assert_eq!(m.log.deck_sizes, Some(vec![40, 40]));
    let g = &m.log.games[0];
    let texts = texts("draft");
    let mut cards = |n: &str| texts.get(n).cloned();
    let r = replay(&m.log, g, &mut cards, &[]);
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let checked = r
        .trace
        .iter()
        .filter(|t| t.did.starts_with("the game's state is the log's"))
        .count();
    assert_eq!(checked, states(g).len());
    assert_eq!(checked, 7);
    let game = r.game.expect("a game");
    use chancellor_of_the_spires::model::PlayerId;
    // 40 cards, seven in hand, a draw on each of four turns but the
    // first player's first.
    assert_eq!(game.player(PlayerId(0)).library().len(), 30);
}

/// The fixture's last state, changed by `f`, replayed: where it stops.
fn replay_changed(f: impl Fn(&mut log::State)) -> End {
    let mut m = import("draft");
    let g = &mut m.log.games[0];
    let last = g
        .entries
        .iter_mut()
        .rev()
        .find_map(|e| match &mut e.event {
            Event::State(s) => Some(s),
            _ => None,
        })
        .expect("a state");
    f(last);
    let texts = texts("draft");
    let mut cards = |n: &str| texts.get(n).cloned();
    replay(&m.log, &m.log.games[0], &mut cards, &[]).end
}

#[test]
fn a_state_the_engine_disagrees_with_stops_the_replay_by_what() {
    let stopped = |end: End| match end {
        End::Stopped {
            stop: Stop::Diverged(Divergence::Disagrees { what, .. }),
            ..
        } => Some(what),
        _ => None,
    };
    assert_eq!(
        stopped(replay_changed(|s| s.players[1].life -= 3)),
        Some(Checked::Life)
    );
    assert_eq!(
        stopped(replay_changed(|s| s.players[0].library += 1)),
        Some(Checked::Library)
    );
    assert_eq!(
        stopped(replay_changed(|s| {
            s.players[0]
                .battlefield
                .retain(|p| p != &Permanent::Card(card("Xindi Surveyors")))
        })),
        Some(Checked::Permanents)
    );
}
