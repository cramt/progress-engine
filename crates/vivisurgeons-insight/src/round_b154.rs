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

#[test]
fn spell_both_colors_is_one_alternative_of_two() {
    // [both-colors]: Battlegate Mimic's "a spell that's both red and white"
    // asks for each colour.
    let (a, ls) = trees(
        "Creature — Elemental",
        "Whenever you cast a spell that's both red and white, this creature gets +1/+1 until end of turn.",
    );
    assert!(
        a.contains("ThatIs(Filter { alts: [[Color(Red), Color(White)]]"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "both … or …" is not both colours.
    let (b, _) = trees(
        "Creature — Elemental",
        "Whenever you cast a spell that's both red or white, this creature gets +1/+1 until end of turn.",
    );
    assert!(!b.contains("[[Color(Red), Color(White)]]"), "{b}");
}

#[test]
fn base_pt_duration_said_twice_is_one_duration() {
    // [twice-said-duration]: the Mimics say "until end of turn" after the
    // size and after the keywords; one Becomes holds both.
    let (a, ls) = trees(
        "Creature — Elemental",
        "Whenever you cast a spell that's both red and white, this creature has base power and toughness 4/2 until end of turn and gains first strike until end of turn.",
    );
    assert!(a.contains("pt: Some(Pt { power: N(4), toughness: N(2), signed: false }), types: [], gains: [Keyword { name: \"first strike\", param: None }], keeps: OtherTypes, dur: UntilEndOfTurn }]"), "{a}");
    round_trips(&ls);
    // Riverfall Mimic: a rule with its own duration after the size.
    let (b, ls) = trees(
        "Creature — Elemental",
        "Whenever you cast a spell that's both blue and red, this creature has base power and toughness 3/3 until end of turn and can't be blocked this turn.",
    );
    assert!(b.contains("rule: CantBeBlocked, dur: ThisTurn"), "{b}");
    round_trips(&ls);
    // Near miss: two different durations are two effects, which this arm
    // never folds into one.
    let (c, _) = trees(
        "Creature — Elemental",
        "Whenever you cast a spell that's both red and white, this creature has base power and toughness 4/2 until end of turn and gains first strike this turn.",
    );
    assert!(!c.contains("Becomes"), "{c}");
}

#[test]
fn has_base_power_alone_is_base_becomes() {
    // [has-base-power]: Island of Wak-Wak's "has base power 0" sets the base
    // power and leaves the toughness alone.
    let (a, ls) = trees(
        "Land",
        "{T}: Target creature with flying has base power 0 until end of turn.",
    );
    assert!(
        a.contains("power: Some(N(0)), toughness: None, dur: UntilEndOfTurn"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "base power 1 or base toughness 1" (Vhati il-Dal) is a
    // choice of stat, never the power alone.
    let (b, _) = trees(
        "Creature — Human",
        "{T}: Target creature has base power 1 or base toughness 1 until end of turn.",
    );
    assert!(!b.contains("BaseBecomes"), "{b}");
}
