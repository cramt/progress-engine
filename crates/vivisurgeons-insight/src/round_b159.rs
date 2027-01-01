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
