//! Batch 152's readings, each with the near miss its guard refuses.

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
fn werewolf_conditions_are_casts_last_turn() {
    // [did-last-turn]: the werewolves' "no spells were cast last turn" is
    // no player casting a spell, and "a player cast two or more spells last
    // turn" is one player who cast two.
    let spell = |q: &str| {
        format!("Casts {{ who: APlayer, what: Objects {{ quant: {q}, filter: Filter {{ alts: [], kind: Some(Spell), posts: [], or: None }} }} }}")
    };
    let (a, ls) = trees(
        "Creature — Human Werewolf",
        "At the beginning of each upkeep, if no spells were cast last turn, transform this creature.",
    );
    assert!(
        a.contains(&format!("Not(DidLastTurn({}))", spell("One"))),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Creature — Werewolf",
        "At the beginning of each upkeep, if a player cast two or more spells last turn, transform this creature.",
    );
    assert!(
        b.contains(&format!(
            "InterveningIf(At(Upkeep(EachTurns)), DidLastTurn({}))",
            spell("AtLeast(N(2))")
        )),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: the same words this turn are an opponent's casts this
    // turn, not last turn's.
    let (c, _) = trees(
        "Creature — Human",
        "At the beginning of your end step, if an opponent cast two or more spells this turn, draw a card.",
    );
    assert!(c.contains("DidThisTurn(Casts { who: AnOpponent"), "{c}");
    assert!(!c.contains("DidLastTurn"), "{c}");
}
