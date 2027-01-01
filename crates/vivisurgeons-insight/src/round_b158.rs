//! Batch 158's readings, each with the near miss its guard refuses.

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
fn a_keyword_lost_and_keywords_gained_by_one_subject() {
    // [loses-and-gains]: Gargoyle Sentinel's "this creature loses defender
    // and gains flying", the loss then the gain under one duration.
    let (a, ls) = trees(
        "Artifact Creature — Gargoyle",
        "{3}: Until end of turn, this creature loses defender and gains flying.",
    );
    assert!(
        a.contains("then: [LoseKeywords { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, keywords: [Keyword { name: \"defender\", param: None }], dur: Permanent }, Modify { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: None, gains: [Keyword { name: \"flying\", param: None }], dur: Permanent }]"),
        "{a}"
    );
    round_trips(&ls);
    // Canopy Dragon says the gain first: the same two, in its order.
    let (b, ls) = trees(
        "Creature — Dragon",
        "{1}{G}: This creature gains flying and loses trample until end of turn.",
    );
    assert!(
        b.contains("effect: [Modify { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: None, gains: [Keyword { name: \"flying\", param: None }], dur: UntilEndOfTurn }, LoseKeywords {"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: "and" then another subject is two subjects, never one.
    let (c, ls) = trees(
        "Creature — Human",
        "{3}: Target creature loses flying and this creature gains flying until end of turn.",
    );
    assert!(
        c.contains("LoseKeywords { what: Objects { quant: Target"),
        "{c}"
    );
    assert!(c.contains("Modify { what: Objects { quant: SelfRef"), "{c}");
    round_trips(&ls);
}
