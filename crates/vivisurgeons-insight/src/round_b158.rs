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

#[test]
fn its_a_type_with_base_size_then_the_subjects_other_predicates() {
    // [base-size-said-after], static form: Futurist Operative's "it's a
    // Human Citizen with base power and toughness 1/1 and can't be
    // blocked" while tapped.
    let (a, ls) = trees(
        "Creature — Human Rogue",
        "As long as this creature is tapped, it's a Human Citizen with base power and toughness 1/1 and can't be blocked.",
    );
    assert!(
        a.contains("then: [Is { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, types: Subtypes([Subtype(\"human\"), Subtype(\"citizen\")]) }, BasePt { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: Pt { power: N(1), toughness: N(1), signed: false } }, Restrict {"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "it's" with no base size stays the bare `Is`.
    let (b, ls) = trees(
        "Creature — Human Rogue",
        "As long as this creature is tapped, it's a Human Citizen.",
    );
    assert!(b.contains("then: [Is {"), "{b}");
    assert!(!b.contains("BasePt"), "{b}");
    round_trips(&ls);
}

#[test]
fn what_the_new_object_has_listed_after_its_base_size() {
    // [is-a-with-list]: Goddric's "is a Dragon with base power and
    // toughness 4/4, flying, and "{R}: …"".
    let (a, ls) = trees(
        "Legendary Creature — Human Bard",
        "As long as two or more nonland permanents entered the battlefield under your control this turn, Some Card is a Dragon with base power and toughness 4/4, flying, and \"{R}: Dragons you control get +1/+0 until end of turn.\"",
    );
    assert!(a.contains("BasePt { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: Pt { power: N(4), toughness: N(4), signed: false } }, Modify { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [], or: None } }, pt: None, has: [Keyword { name: \"flying\", param: None }], per: None }, HasAbility {"), "{a}");
    round_trips(&ls);
    // Honest Work: a quoted ability, then the name.
    let (b, ls) = trees(
        "Enchantment — Aura",
        "Enchanted creature loses all abilities and is a Citizen with base power and toughness 1/1 and \"{T}: Add {C}\" named Humble Merchant.",
    );
    assert!(
        b.contains("HasAbility { what: Objects { quant: Enchanted"),
        "{b}"
    );
    assert!(
        b.contains("IsNamed { what: Objects { quant: Enchanted"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: "and can't be blocked" after the size is the subject's
    // own predicate, a `Restrict`, not something it has.
    let (c, ls) = trees(
        "Enchantment — Aura",
        "Enchanted creature is a Citizen with base power and toughness 1/1 and can't be blocked.",
    );
    assert!(
        c.contains("Restrict { what: Objects { quant: Enchanted"),
        "{c}"
    );
    assert!(!c.contains("HasAbility"), "{c}");
    round_trips(&ls);
}

#[test]
fn its_a_type_with_size_equal_to_an_amount() {
    // [base-size-said-after], static form: Animate Artifact's "it's an
    // artifact creature with power and toughness each equal to its mana
    // value", as March of the Machines' "is an artifact creature with …".
    let (a, ls) = trees(
        "Enchantment — Aura",
        "As long as enchanted artifact isn't a creature, it's an artifact creature with power and toughness each equal to its mana value.",
    );
    assert!(
        a.contains("then: [AlsoIs { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [], or: None } }, types: Listed([Type(\"artifact\"), Type(\"creature\")]) }, BasePtEqual { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [], or: None } }, each_equal_to: ManaValueOf(Objects { quant: Bound(0)"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "it's an artifact creature" with no size is the bare
    // `AlsoIs` (b159, [artifact-creature-keeps]).
    let (b, ls) = trees(
        "Enchantment — Aura",
        "As long as enchanted artifact isn't a creature, it's an artifact creature.",
    );
    assert!(b.contains("then: [AlsoIs {"), "{b}");
    assert!(!b.contains("BasePtEqual"), "{b}");
    round_trips(&ls);
}
