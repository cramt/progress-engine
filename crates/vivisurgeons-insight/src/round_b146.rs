//! Batch 146's readings, each with the near miss its guard refuses.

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
fn damage_plus_an_amount_adds_the_measure() {
    // Fated Firepower ([damage-plus-amount]).
    let (a, ls) = trees(
        "Enchantment",
        "If a source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus an amount of damage equal to the number of fire counters on this enchantment instead.",
    );
    assert!(a.contains("n: Sum(ThatDamage, CountOf("), "{a}");
    round_trips(&ls);
    // Taii Wakeen: the cost's X.
    let (b, ls) = trees(
        "Legendary Creature — Human Mercenary",
        "{X}, {T}: If a source you control would deal noncombat damage to a permanent or player this turn, it deals that much damage plus X instead.",
    );
    assert!(b.contains("n: Sum(ThatDamage, X)"), "{b}");
    round_trips(&ls);
    // Near miss: a number after "plus" reaches the same arm and stays the
    // number (Torbran).
    let (c, ls) = trees(
        "Enchantment",
        "If a source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead.",
    );
    assert!(c.contains("n: Plus(ThatDamage, 2)"), "{c}");
    assert!(!c.contains("Sum("), "{c}");
    round_trips(&ls);
}
