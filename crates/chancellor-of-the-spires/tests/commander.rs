//! Magic Online's Commander games replayed (`replay`, CR 903): a fixture
//! cut from a real three-player game with `chancellor-logs fixture`, its
//! players `P1` to `P3`, nothing else of who played kept, and the Scryfall
//! cards it names; and hand-written logs of alice, bob and carol for a
//! player leaving and the games the replay refuses to set up.

use std::collections::HashMap;
use std::path::PathBuf;

use chancellor_of_the_spires::deck::{self, CardText, Oracle};
use chancellor_of_the_spires::log::{self, Event};
use chancellor_of_the_spires::model::{pt, Color, PlayerId};
use chancellor_of_the_spires::replay::{replay, Checked, Divergence, End, Replay, SetupStop, Stop};
use chip_scryfall::bulk::BulkCard;
use chip_scryfall::index::Index;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/commander")
        .join(name)
}

fn three_player() -> log::Match {
    let text = std::fs::read_to_string(fixture("three-player.txt")).expect("the fixture");
    log::parse(&text).expect("it parses")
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

/// A fixture keeps no one's name: its players are their seats, its
/// comment, notes, start time and game id are placeholders, and no chat or
/// spectator's line is left. Every line reads as an event of those
/// players, which a real name in a player's place would not.
#[test]
fn the_fixture_keeps_no_names() {
    let m = three_player();
    assert_eq!(m.players, ["P1", "P2", "P3"]);
    assert_eq!(m.comment, "fixture");
    assert_eq!(m.games.len(), 1);
    let g = &m.games[0];
    assert_eq!(g.id, log::FIXTURE_GAME);
    assert_eq!(g.started, None);
    assert!(g.notes.is_empty());
    for e in &g.entries {
        assert!(
            !matches!(
                e.event,
                Event::Chat { .. } | Event::Watching { .. } | Event::Unrecognised(_)
            ),
            "{}",
            e.text
        );
    }
    let raw = std::fs::read_to_string(fixture("three-player.txt")).unwrap();
    assert!(!raw.contains("[CHAT]") && !raw.contains("watching"));
}

/// P1's commander, Magda, cast from the command zone on their second turn
/// (CR 903.8), attacks P2 on their third, and the log's 2 total damage
/// from it is the engine's count (CR 903.10a). P2 gained 1 from
/// Wind-Scarred Crag, so they end at 39 (CR 903.7's 40, less 2).
#[test]
fn the_three_player_fixture_replays_with_its_commander_damage_agreeing() {
    let m = three_player();
    let g = &m.games[0];
    let texts = texts("three-player");
    let r = replay(&m, g, &mut |n| texts.get(n).cloned(), &[]);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let line = g
        .entries
        .iter()
        .position(|e| matches!(e.event, Event::CommanderDamage { .. }))
        .expect("a commander-damage line");
    assert!(
        r.trace
            .iter()
            .any(|t| t.entry == line && t.did.contains("as the engine counts")),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    let magda = game.commanders_of(PlayerId(0))[0];
    assert_eq!(game.commander_damage(PlayerId(1), magda), 2);
    assert_eq!(game.player(PlayerId(1)).life(), 39);
}

fn bears() -> CardText {
    CardText {
        name: "Grizzly Bears".into(),
        type_line: "Creature — Bear".into(),
        mana_cost: "{1}{G}".into(),
        oracle: Oracle::OneFace(String::new()),
        mana_value: 2,
        colors: vec![Color::Green],
        pt: Some(pt(2, 2)),
        defense: None,
        loyalty: None,
        identity: vec![Color::Green],
    }
}

fn cards(name: &str) -> Option<CardText> {
    match name {
        "Grizzly Bears" => Some(bears()),
        "Forest" => Some(CardText::basic("Forest")),
        _ => None,
    }
}

/// A one-game match in a Commander room between these players.
fn run(players: &str, lines: &str) -> (log::Game, Replay) {
    let body: String = lines
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| format!("[12:00:00] {l}\n"))
        .collect();
    let text = format!("Commander\ntest\nTourney\n{players}\n== Game 1 (1) ==\n{body}");
    let m = log::parse(&text).unwrap();
    let g = m.games[0].clone();
    assert_eq!(g.unrecognised().count(), 0, "{:?}", g.entries);
    let r = replay(&m, &g, &mut cards, &[]);
    (g, r)
}

const SETUP: &str = "
    alice chooses to play first.
    alice chooses [Grizzly Bears] as their commander.
    bob chooses [Grizzly Bears] as their commander.
    carol chooses [Grizzly Bears] as their commander.
    alice begins the game with seven cards in hand.
    bob begins the game with seven cards in hand.
    carol begins the game with seven cards in hand.
";

/// CR 104.3a, 800.4a, 800.4k: carol concedes in her first turn and the
/// game goes on without her, alice's next turn after bob's; alice's
/// commander, cast from the command zone (CR 903.8), deals bob 2, as the
/// log counts it (CR 903.10a), and bob's concession leaves alice the
/// winner (CR 104.2a).
#[test]
fn a_player_concedes_and_the_rest_play_on() {
    let (_, r) = run(
        "alice,bob,carol",
        &format!(
            "{SETUP}
            Turn 1: alice
            alice plays [Forest].
            Turn 1: bob
            bob plays [Forest].
            Turn 1: carol
            carol plays [Forest].
            carol has conceded from the game.
            carol loses the game.
            carol is now a watcher.
            Turn 2: alice
            alice plays [Forest].
            alice casts [Grizzly Bears].
            Turn 2: bob
            bob plays [Forest].
            Turn 3: alice
            alice plays [Forest].
            bob is being attacked by [Grizzly Bears]
            bob has been dealt 2 total damage by alice's commander, [Grizzly Bears].
            bob has conceded from the game.
            bob loses the game.
            alice wins the game.
            "
        ),
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.player(PlayerId(2)).has_left());
    assert_eq!(game.player(PlayerId(1)).life(), 38);
}

/// The log's total is checked: 3 where the engine's commander dealt 2 is
/// a divergence (CR 903.10a).
#[test]
fn a_commander_damage_total_the_engine_disagrees_with_stops_the_replay() {
    let (g, r) = run(
        "alice,bob,carol",
        &format!(
            "{SETUP}
            Turn 1: alice
            alice plays [Forest].
            Turn 1: bob
            bob plays [Forest].
            Turn 1: carol
            carol plays [Forest].
            Turn 2: alice
            alice plays [Forest].
            alice casts [Grizzly Bears].
            Turn 2: bob
            bob plays [Forest].
            Turn 2: carol
            carol plays [Forest].
            Turn 3: alice
            alice plays [Forest].
            carol is being attacked by [Grizzly Bears]
            carol has been dealt 3 total damage by alice's commander, [Grizzly Bears].
            "
        ),
    );
    let at = g
        .entries
        .iter()
        .position(|e| matches!(e.event, Event::CommanderDamage { .. }))
        .unwrap();
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                entry,
                stop: Stop::Diverged(Divergence::Disagrees {
                    what: Checked::CommanderDamage,
                    ..
                }),
            } if *entry == at
        ),
        "{:?}",
        r.end
    );
}

/// CR 903.7 has a two-player Commander game start at 40 too, but Magic
/// Online's two-player rooms may not, and the log never says: the replay
/// refuses to guess.
#[test]
fn a_two_player_commander_room_is_not_set_up() {
    let (_, r) = run(
        "alice,bob",
        "
        alice chooses to play first.
        alice chooses [Grizzly Bears] as their commander.
        bob chooses [Grizzly Bears] as their commander.
        Turn 1: alice
        ",
    );
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Setup(SetupStop::TwoPlayerCommanderLife))
    );
}

/// A Commander game whose first round of turns misses a player leaves
/// their seat unknown.
#[test]
fn a_player_missing_from_the_first_round_leaves_turn_order_unknown() {
    let (_, r) = run(
        "alice,bob,carol",
        &format!(
            "{SETUP}
            carol has conceded from the game.
            Turn 1: alice
            Turn 1: bob
            Turn 2: alice
            "
        ),
    );
    assert_eq!(r.end.stop(), Some(&Stop::Setup(SetupStop::TurnOrder)));
}
