//! Batch 142's readings, each with the near miss its guard refuses.

use super::*;

fn trees(type_line: &str, text: &str) -> (String, Vec<Line>) {
    let face = Face {
        name: "Some Card",
        type_line,
        text,
    };
    let ls = read_face(&face, "Some Card");
    let t = format!(
        "{:?}",
        ls.iter()
            .map(|l| l.parsed.as_ref().ok())
            .collect::<Vec<_>>()
    );
    (t, ls)
}

fn round_trips(ls: &[Line]) {
    for l in ls {
        assert!(matches!(l.round_trip(), Some(Ok(()))), "{}", l.text);
    }
}

#[test]
fn youve_sacrificed_this_turn_is_a_sacrifice_this_turn() {
    // Count Nefaria, Suspicious Detonation, Furtive Courier
    // ([sacrificed-this-turn]).
    let (a, ls) = trees(
        "Instant",
        "This spell costs {3} less to cast if you've sacrificed an artifact this turn.",
    );
    assert!(a.contains("DidThisTurn(Sacrifices { who: You"), "{a}");
    round_trips(&ls);
    // Near miss: "this way" is the sacrifice the ability made, no action
    // of the turn.
    let (b, _) = trees(
        "Instant",
        "As an additional cost to cast this spell, you may sacrifice an artifact. This spell costs {3} less to cast if you've sacrificed an artifact this way.",
    );
    assert!(b.contains("ThisWay(Sacrifices { who: You"), "{b}");
    assert!(!b.contains("DidThisTurn"), "{b}");
}

#[test]
fn a_permanent_sacrificed_this_turn_is_any_players() {
    // The Balrog, Durin's Bane ([sacrificed-this-turn]).
    let (a, ls) = trees(
        "Legendary Creature — Avatar Demon",
        "This spell costs {1} less to cast for each permanent sacrificed this turn.",
    );
    assert!(
        a.contains("DoneThisTurn { who: APlayer, verbs: [Sacrificed] }"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "sacrificed this way" is this ability's own sacrifice.
    // An earlier post takes it, so this one guards the reading, not the arm.
    let (b, _) = trees(
        "Legendary Creature — Avatar Demon",
        "As an additional cost to cast this spell, you may sacrifice any number of creatures. This spell costs {1} less to cast for each creature sacrificed this way.",
    );
    assert!(b.contains("CostChange"), "{b}");
    assert!(!b.contains("DoneThisTurn"), "{b}");
    // Near miss for the arm: with no "this turn" there is no turn to count
    // over. It stays unread, and an arm widened to a bare "sacrificed"
    // reads it as `DoneThisTurn` (checked by widening).
    let (c, _) = trees(
        "Legendary Creature — Avatar Demon",
        "This spell costs {1} less to cast for each permanent sacrificed.",
    );
    assert!(!c.contains("DoneThisTurn"), "{c}");
}

#[test]
fn didnt_attack_this_turn_is_not_attacked() {
    // Air Nomad Student, Aggression, Angel's Trumpet ([didnt-attack]).
    let (a, ls) = trees(
        "Creature — Human Monk",
        "At the beginning of your end step, if this creature didn't attack this turn, put a +1/+1 counter on it.",
    );
    assert!(
        a.contains("Not(Attacked { what: Objects { quant: SelfRef"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Artifact",
        "At the beginning of each player's end step, tap all untapped creatures that player controls that didn't attack this turn.",
    );
    assert!(b.contains("Not(Attacked { this_combat: false })"), "{b}");
    round_trips(&ls);
    // Near miss: with no "this turn" or "this combat" there is no combat
    // the words name. It stays unread, and an arm widened to a bare
    // "didn't attack" reads it as `Not(Attacked ..)` (checked by widening).
    let (c, _) = trees(
        "Creature — Human Monk",
        "At the beginning of your end step, if this creature didn't attack, put a +1/+1 counter on it.",
    );
    assert!(!c.contains("Attacked"), "{c}");
}

#[test]
fn damage_to_the_player_is_that_player() {
    // Monsoon, Angel's Trumpet ([that-player]).
    let (a, ls) = trees(
        "Enchantment",
        "At the beginning of each player's end step, tap all untapped Islands that player controls and this enchantment deals X damage to the player, where X is the number of Islands tapped this way.",
    );
    assert!(a.contains("to: [Player(That)]"), "{a}");
    round_trips(&ls);
    // Near miss: "the player with …" describes a player, never names the
    // one before. An earlier arm reads it ([most-life]), so this guards
    // the reading; no corpus recipient says "the player who|with|of|to …".
    let (b, ls) = trees(
        "Enchantment",
        "At the beginning of your end step, this enchantment deals 2 damage to the player with the most life.",
    );
    assert!(ls[0].parsed.is_ok(), "{b}");
    assert!(!b.contains("to: [Player(That)]"), "{b}");
}

#[test]
fn those_counters_it_had_go_on_the_target() {
    // Scolding Administrator, Iron Apprentice ([put-those-counters]).
    let (a, ls) = trees(
        "Creature — Dwarf Cleric",
        "When this creature dies, if it had counters on it, put those counters on up to one target creature.",
    );
    assert!(
        a.contains("PutThoseCounters { those: Objects { quant: All, filter: Filter { alts: [], kind: Some(Counter(None)), posts: [On(Objects { quant: SelfRef"),
        "{a}"
    );
    assert!(a.contains("up_to: true"), "{a}");
    round_trips(&ls);
    // Near miss: no clause said whose counters those are. It stays
    // unread, and an arm widened past its "had counters on it" reads it
    // (checked by widening).
    let (b, _) = trees(
        "Creature — Dwarf Cleric",
        "When this creature dies, put those counters on up to one target creature.",
    );
    assert!(!b.contains("PutThoseCounters"), "{b}");
}

#[test]
fn each_of_up_to_two_is_up_to_two() {
    // SOLDIER Military Program ([each-of-chosen]).
    let (a, ls) = trees(
        "Enchantment",
        "At the beginning of combat on your turn, put a +1/+1 counter on each of up to two Soldiers you control.",
    );
    assert!(a.contains("on: Objects { quant: UpTo(N(2))"), "{a}");
    round_trips(&ls);
    // Near miss: "one or more" picks no number, as in round_b139_each_of.
    let (b, _) = trees(
        "Enchantment",
        "At the beginning of combat on your turn, put a +1/+1 counter on each of one or more Soldiers you control.",
    );
    assert!(!b.contains("PutCounters"), "{b}");
}
