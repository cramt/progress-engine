//! Batch 153's readings, each with the near miss its guard refuses.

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
fn cant_cast_this_spell_unless_is_cast_only_if() {
    // [cant-cast-unless]: Proft's "You can't cast this spell unless …" is
    // the spell's own cast restriction, "cast this spell only if …".
    let (a, ls) = trees(
        "Legendary Creature — Human Detective",
        "Threshold — You can't cast this spell unless there are seven or more cards in your graveyard.",
    );
    assert!(a.contains("Static([CastOnly([OnlyIf(AmountIs {"), "{a}");
    round_trips(&ls);
    let (b, ls) = trees(
        "Legendary Creature — Avatar",
        "You can't cast Some Card unless an opponent lost life this turn.",
    );
    assert_eq!(
        b,
        "[Some(Static([CastOnly([OnlyIf(DidThisTurn(LosesLife(AnOpponent)))])]))]"
    );
    round_trips(&ls);
    // Near miss: other spells than this one are a rule on a player, which
    // this arm never reads.
    let (c, _) = trees(
        "Enchantment",
        "You can't cast creature spells unless an opponent lost life this turn.",
    );
    assert_eq!(c, "[None]");
}

#[test]
fn additional_trigger_damage_causes() {
    // [additional-trigger]: Felix Five-Boots' "dealing combat damage to a
    // player" and Wayta's "being dealt damage" are the events their
    // triggers watch.
    let text = |cause: &str| {
        format!("If a creature you control {cause} causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.")
    };
    let (a, ls) = trees(
        "Legendary Creature — Cat Rogue",
        &text("dealing combat damage to a player"),
    );
    assert!(
        a.contains("cause: Some(DealsCombatDamageToPlayer(Objects { quant: One, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(You)]"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees("Legendary Creature — Human", &text("being dealt damage"));
    assert!(
        b.contains("cause: Some(IsDealtDamage(Objects { quant: One"),
        "{b}"
    );
    round_trips(&ls);
    // Near misses: the same verb with another recipient, or none, is
    // another event.
    for cause in [
        "dealing combat damage to a player or planeswalker",
        "dealing damage",
    ] {
        let (c, _) = trees("Legendary Creature — Human", &text(cause));
        assert_eq!(c, "[None]", "{cause}");
    }
}

#[test]
fn life_total_at_least_greater_than_starting() {
    // [starting-life]: Elenda's "your life total is at least 10 greater
    // than your starting life total" is "you have at least 10 life more".
    let (a, ls) = trees(
        "Legendary Creature — Vampire Knight",
        "As long as your life total is greater than your starting life total, Some Card gets +1/+1 and has menace. Some Card gets an additional +5/+5 as long as your life total is at least 10 greater than your starting life total.",
    );
    assert!(
        a.contains("AsLongAs { order: Trailing, cond: AmountIs { n: LifeTotal(You), op: Ge, value: Plus(StartingLifeTotal(You), 10) }"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: another player's starting life total is not this.
    let (b, _) = trees(
        "Creature — Angel",
        "As long as your life total is at least 7 greater than an opponent's starting life total, creatures you control get +2/+2.",
    );
    assert_eq!(b, "[None]");
}
