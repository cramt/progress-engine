//! Batch 159's readings, each with the near miss its guard refuses.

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
fn an_artifact_creature_keeps_its_other_types() {
    // [artifact-creature-keeps]: March of the Machines' artifact land is
    // still a land (CR 205.1b), so the types are added, not set.
    let (a, ls) = trees(
        "Enchantment",
        "Each noncreature artifact is an artifact creature with power and toughness each equal to its mana value.",
    );
    assert!(
        a.contains("AlsoIs { what: Objects { quant: Each, filter: Filter { alts: [[Non(\"creature\"), Type(\"artifact\")]], kind: None, posts: [], or: None } }, types: Listed([Type(\"artifact\"), Type(\"creature\")]) }, BasePtEqual"),
        "{a}"
    );
    assert!(!a.contains("[Is { what: Objects { quant: Each"), "{a}");
    round_trips(&ls);
    // War Balloon's "it's": the same, after a condition.
    let (b, ls) = trees(
        "Artifact — Vehicle",
        "As long as this Vehicle has three or more fire counters on it, it's an artifact creature.",
    );
    assert!(
        b.contains("then: [AlsoIs {")
            && b.contains("types: Listed([Type(\"artifact\"), Type(\"creature\")]) }]"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: another card type with "creature" replaces the old ones
    // (CR 205.1a); only "artifact creature" keeps them.
    let (c, ls) = trees(
        "Artifact — Vehicle",
        "As long as this Vehicle has three or more fire counters on it, it's an enchantment creature.",
    );
    assert!(
        c.contains("then: [Is {")
            && c.contains("types: Listed([Type(\"enchantment\"), Type(\"creature\")]) }]"),
        "{c}"
    );
    round_trips(&ls);
}

#[test]
fn what_the_counter_before_countered() {
    // [countered-this-way]: Swift Silence's "for each spell countered this
    // way" counts the spells the counter before countered.
    let (a, ls) = trees(
        "Instant",
        "Counter all other spells. Draw a card for each spell countered this way.",
    );
    assert!(
        a.contains("ForEach { order: Trailing, each: Objects { quant: Plural, filter: Filter { alts: [], kind: Some(Spell), posts: [Marked(Countered)], or: None } }, then: [Draw {"),
        "{a}"
    );
    round_trips(&ls);
    // "countered" before the noun is no mark of the effect before, as
    // "drawn" isn't ([drawn-this-way]): the line stays unread. Not a near
    // miss: it stays unread with "countered" in `marked` too, so it records
    // the behaviour and guards nothing.
    let (b, _) = trees(
        "Instant",
        "Counter all other spells. Draw a card for each countered spell.",
    );
    assert_eq!(b, "[None]");
}

#[test]
fn counter_all_of_two_kinds() {
    // [counter-both]: Glen Elendra's Answer counters each kind, then counts
    // both kinds it countered.
    let (a, ls) = trees(
        "Instant",
        "Counter all spells your opponents control and all abilities your opponents control. Create a 1/1 blue and black Faerie creature token with flying for each spell and ability countered this way.",
    );
    assert!(
        a.contains("Spell([Counter { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Spell), posts: [Controller(EachOpponent)], or: None } }, unless: None }, Counter { what: Objects { quant: All, filter: Filter { alts: [], kind: Some(Ability), posts: [Controller(EachOpponent)], or: None } }, unless: None }, Create { who: You, n: CountOf(Objects { quant: Plural, filter: Filter { alts: [], kind: Some(SpellOrAbility), posts: [Marked(Countered)]"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "and" then a verb is a second effect, not a second object.
    let (b, ls) = trees("Instant", "Counter target spell and draw a card.");
    assert_eq!(b.matches("Counter {").count(), 1, "{b}");
    assert!(b.contains("Draw {"), "{b}");
    round_trips(&ls);
}
