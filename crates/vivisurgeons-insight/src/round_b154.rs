//! Batch 154's readings, each with the near miss its guard refuses.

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
fn cant_cast_this_spell_if_is_cast_only_if_not() {
    // [cant-cast-unless]: Rock Jockey's "You can't cast ~ if c" is "cast
    // this spell only if not c", and Jace Reawakened's turn restriction is
    // the same tree with the turns as its condition.
    let (a, ls) = trees(
        "Creature — Goblin",
        "You can't cast Some Card if you've played a land this turn.",
    );
    assert!(a.contains("Static([CastOnly([OnlyIf(Not("), "{a}");
    round_trips(&ls);
    let (b, ls) = trees(
        "Legendary Planeswalker — Jace",
        "You can't cast Some Card during your first, second, or third turns of the game.",
    );
    assert_eq!(
        b,
        "[Some(Static([CastOnly([OnlyIf(Not(YourNthTurn([1, 2, 3])))])]))]"
    );
    round_trips(&ls);
    // Near miss: a turn restriction on other spells is a rule on a player,
    // never this spell's own restriction.
    let (c, _) = trees(
        "Enchantment",
        "You can't cast creature spells during your first, second, or third turns of the game.",
    );
    assert!(!c.contains("CastOnly"), "{c}");
}
