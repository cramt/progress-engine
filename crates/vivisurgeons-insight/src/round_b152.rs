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

#[test]
fn nonattacking_and_nonblocking_are_states() {
    // [nonattacking]: Alarum, Unlikely Alliance.
    let (a, ls) = trees(
        "Instant",
        "Untap target nonattacking creature. It gets +1/+3 until end of turn.",
    );
    assert!(
        a.contains("alts: [[State(Nonattacking), Type(\"creature\")]]"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Enchantment",
        "{1}{W}: Target nonattacking, nonblocking creature gets +0/+2 until end of turn.",
    );
    assert!(
        b.contains("alts: [[State(Nonattacking), State(Nonblocking), Type(\"creature\")]]"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: "attacking" is still the state it was.
    let (c, _) = trees("Instant", "Untap target attacking creature.");
    assert!(c.contains("State(Attacking)"), "{c}");
    assert!(!c.contains("Nonattacking"), "{c}");
}

#[test]
fn a_target_player_is_no_listed_object() {
    // [listed-objects], [nonattacking]: Domineering Will's "those
    // creatures" is the one plural target, not a list of it and the
    // player.
    let (a, ls) = trees(
        "Instant",
        "Target player gains control of up to three target nonattacking creatures until end of turn. Untap those creatures. They block this turn if able.",
    );
    assert!(
        a.contains(
            "Untap(Objects { quant: Bound(0), filter: Filter { alts: [[Type(\"creature\")]]"
        ),
        "{a}"
    );
    assert!(!a.contains("Unresolved"), "{a}");
    round_trips(&ls);
    // Near miss: two object targets after a target player are still a
    // list, and "those creatures" is both.
    let (b, _) = trees(
        "Sorcery",
        "Target player draws a card. Target creature gets +3/+3 until end of turn, and up to one other target creature gets +2/+2 until end of turn. Those creatures gain vigilance until end of turn.",
    );
    assert!(b.contains("Bounds(["), "{b}");
    assert!(!b.contains("Unresolved"), "{b}");
}
