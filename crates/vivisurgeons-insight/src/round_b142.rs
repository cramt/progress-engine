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
