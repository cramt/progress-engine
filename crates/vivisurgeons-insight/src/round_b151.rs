//! Batch 151's readings, each with the near miss its guard refuses.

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
fn with_no_abilities_is_not_with_abilities() {
    // [with-no-abilities]: "with no abilities" (Ruxa, Patient Professor)
    // and "with abilities" (Jasmine Boreal of the Seven) …
    let (a, ls) = trees(
        "Legendary Creature — Human Druid",
        "Creatures you control with no abilities can't be blocked by creatures with abilities.",
    );
    assert!(
        a.contains("posts: [Controller(You), Not(WithAbilities)]"),
        "{a}"
    );
    assert!(
        a.contains("CantBeBlockedBy(Filter { alts: [[Type(\"creature\")]], kind: None, posts: [WithAbilities]"),
        "{a}"
    );
    round_trips(&ls);
    // … inside a return list's last object (Rise from the Wreck).
    let (b, ls) = trees(
        "Sorcery",
        "Return up to one target creature card, up to one target Mount card, up to one target Vehicle card, and up to one target creature card with no abilities from your graveyard to your hand.",
    );
    assert!(
        b.contains("posts: [Not(WithAbilities), In(Graveyard(You))]"),
        "{b}"
    );
    assert_eq!(b.matches("Move {").count(), 4, "{b}");
    round_trips(&ls);
    // Near miss: "with no activated abilities" names a kind, so it is not
    // "no abilities" at all.
    let (c, _) = trees(
        "Creature",
        "Creatures you control with no abilities get +1/+1.\nCreatures you control with no activated abilities get +1/+1.",
    );
    assert!(c.starts_with("[Some(Static([Modify"), "{c}");
    assert_eq!(c.matches("WithAbilities").count(), 1, "{c}");
}
