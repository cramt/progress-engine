//! Batch 155's readings, each with the near miss its guard refuses.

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
fn restriction_then_base_size_shares_its_subject() {
    // [restrict-then-base-pt]: Atomic Microsizer's rule, then a base size,
    // for the one chosen target.
    let (a, ls) = trees(
        "Artifact — Equipment",
        "Whenever equipped creature attacks, choose up to one target creature. That creature can't be blocked this turn and has base power and toughness 1/1 until end of turn.",
    );
    assert!(
        a.contains("Restrict { what: Objects { quant: Bound(0)"),
        "{a}"
    );
    assert!(
        a.contains(
            "rule: CantBeBlocked, dur: ThisTurn }, Becomes { what: Objects { quant: Bound(0)"
        ),
        "{a}"
    );
    assert!(
        a.contains("pt: Some(Pt { power: N(1), toughness: N(1), signed: false }), types: [], gains: [], keeps: OtherTypes, dur: UntilEndOfTurn }"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: a signed size after the rule is a bonus, not a base size,
    // and this arm refuses it.
    let (b, _) = trees(
        "Artifact — Equipment",
        "Whenever equipped creature attacks, choose up to one target creature. That creature can't be blocked this turn and has base power and toughness +1/+1 until end of turn.",
    );
    assert_eq!(b, "[None]");
}

#[test]
fn base_power_and_keywords_share_their_subject() {
    // [has-base-power]: Turtle-Duck's base power alone, then keywords for
    // the same creature, inside the leading duration.
    let (a, ls) = trees(
        "Creature — Turtle Bird",
        "{3}: Until end of turn, this creature has base power 4 and gains trample.",
    );
    assert!(
        a.contains(
            "During { dur: UntilEndOfTurn, then: [BaseBecomes { what: Objects { quant: SelfRef"
        ),
        "{a}"
    );
    assert!(
        a.contains("power: Some(N(4)), toughness: None, dur: Permanent }, Modify { what: Objects { quant: SelfRef"),
        "{a}"
    );
    assert!(
        a.contains("gains: [Keyword { name: \"trample\", param: None }], dur: Permanent }"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: a quoted ability after "and gains" is no keyword list,
    // and this arm refuses it.
    let (b, _) = trees(
        "Creature — Turtle Bird",
        "{3}: Until end of turn, this creature has base power 4 and gains \"Whenever this creature attacks, draw a card.\"",
    );
    assert!(!b.contains("BaseBecomes"), "{b}");
    assert_eq!(b, "[None]");
}

#[test]
fn has_no_abilities_after_what_it_is() {
    // [has-no-abilities]: Xu-Ifit's returned creature is a Skeleton too and
    // loses every ability, both on the one target.
    let (a, ls) = trees(
        "Legendary Creature — Skeleton Wizard",
        "{T}: Return target creature card from your graveyard to the battlefield. It's a Skeleton in addition to its other types and has no abilities. Activate only as a sorcery.",
    );
    assert!(a.contains("IsNow { what: Objects { quant: Bound(0)"), "{a}");
    assert!(
        a.contains("Loses { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [], or: None } }, lost: [All { other: false, of: Abilities }], dur: Permanent }"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: after a keyword grant rather than what it is, "and has no
    // abilities" is refused.
    let (b, _) = trees(
        "Legendary Creature — Skeleton Wizard",
        "{T}: Return target creature card from your graveyard to the battlefield. It gains haste and has no abilities.",
    );
    assert_eq!(b, "[None]");
}

#[test]
fn size_said_last_after_loses_and_becomes() {
    // [loses-and-becomes]: Curious Colossus's size said last is the one
    // sized becomes, and the target opponent is chosen once.
    let (a, ls) = trees(
        "Creature — Giant Warrior",
        "When this creature enters, each creature target opponent controls loses all abilities, becomes a Coward in addition to its other types, and has base power and toughness 1/1.",
    );
    assert!(
        a.contains("Loses { what: Objects { quant: Each, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(TargetOpponent)]"),
        "{a}"
    );
    assert!(
        a.contains("Becomes { what: Objects { quant: Each, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [Controller(That)], or: None } }, pt: Some(Pt { power: N(1), toughness: N(1), signed: false }), types: [Subtype(\"coward\")], gains: [], keeps: OtherTypes, dur: Permanent }"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: a becomes that already says its size leaves nothing for
    // "and has base power and toughness" to set, and is refused.
    let (b, _) = trees(
        "Creature — Giant Warrior",
        "When this creature enters, each creature target opponent controls loses all abilities, becomes a 2/2 Coward in addition to its other types, and has base power and toughness 1/1.",
    );
    assert_eq!(b, "[None]");
}
