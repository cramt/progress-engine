//! Batch 157's readings, each with the near miss its guard refuses.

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
fn loss_said_right_after_the_return_applies_as_it_enters() {
    // [as-it-enters]: Retched Wretch's "return it to the battlefield … and
    // it loses all abilities" is lacked as it enters, an `IsNow`.
    let (a, ls) = trees(
        "Creature — Zombie",
        "When this creature dies, if it had a -1/-1 counter on it, return it to the battlefield under its owner's control and it loses all abilities.",
    );
    assert!(
        a.contains("IsNow { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, types: [], keeps: OtherTypes, pt: None, gains: [], abilities: [], loses: [All { other: false, of: Abilities }] }"),
        "{a}"
    );
    assert!(!a.contains("Loses {"), "{a}");
    round_trips(&ls);
    // Near miss: a loss of another object right after the return is lost
    // after it enters, its own `Loses`.
    let (b, ls) = trees(
        "Creature — Zombie",
        "When this creature dies, return it to the battlefield under its owner's control. Target creature an opponent controls loses all abilities.",
    );
    assert!(b.contains("Loses { what: Objects { quant: Target"), "{b}");
    assert!(!b.contains("IsNow {"), "{b}");
    round_trips(&ls);
}

#[test]
fn abilities_lost_then_keywords_gained_by_one_subject() {
    // [loses-and-gains]: Hellcat's "She loses all abilities and gains
    // haste" after her return: the loss as she enters, the haste after.
    let (a, ls) = trees(
        "Legendary Creature — Human Cat Hero",
        "When Some Card dies, return her to the battlefield under her owner's control with a +1/+1 counter on her. She loses all abilities and gains haste.",
    );
    assert!(
        a.contains("loses: [All { other: false, of: Abilities }] }, Modify { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: None, gains: [Keyword { name: \"haste\", param: None }], dur: Permanent }"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: the same words of an object that isn't entering are a
    // `Loses` and a `Modify` for as long, with no `IsNow`.
    let (b, ls) = trees(
        "Instant",
        "Target creature loses all abilities and gains haste until end of turn.",
    );
    assert!(b.contains("Loses {"), "{b}");
    assert!(
        b.contains("gains: [Keyword { name: \"haste\", param: None }], dur: UntilEndOfTurn"),
        "{b}"
    );
    assert!(!b.contains("IsNow {"), "{b}");
    round_trips(&ls);
}

#[test]
fn a_card_milled_this_turn_and_its_size_said_after_its_types() {
    // [milled-this-turn] and [base-size-said-after]: The Master's returned
    // card is one milled this turn, and it enters a 3/3 green Mutant.
    let (a, ls) = trees(
        "Legendary Creature — Time Lord Rogue",
        "{T}: Put target creature card in a graveyard that was milled this turn onto the battlefield under your control. It's a green Mutant with base power and toughness 3/3.",
    );
    assert!(a.contains("posts: [In(AGraveyard), MilledThisTurn]"), "{a}");
    assert!(
        a.contains("types: [Color(Green), Subtype(\"mutant\")], keeps: AllButSubtypesOfSet, pt: Some(Pt { power: N(3), toughness: N(3), signed: false })"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: a card put there from the battlefield this turn was not
    // milled.
    let (c, ls) = trees(
        "Creature — Human Peasant",
        "{T}: Put target land card in a graveyard that was put there from the battlefield this turn onto the battlefield tapped under your control.",
    );
    assert!(
        c.contains("PutThereThisTurn { from: Some(Battlefield) }"),
        "{c}"
    );
    assert!(!c.contains("MilledThisTurn"), "{c}");
    round_trips(&ls);
}
