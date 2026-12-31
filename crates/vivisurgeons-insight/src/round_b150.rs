//! Batch 150's readings, each with the near miss its guard refuses.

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
fn possessive_activated_abilities_cant_be_activated() {
    // [possessive-activated-abilities]: the static said with the owner
    // first (Detainment Spell) …
    let (a, ls) = trees(
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature's activated abilities can't be activated.",
    );
    assert!(
        a.contains("Static([Restrict { what: Objects { quant: Enchanted, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [], or: None } }, rule: NoActivatedAbilities }]"),
        "{a}"
    );
    round_trips(&ls);
    // … the effect for a while (Deadlock Trap) …
    let (b, ls) = trees(
        "Artifact",
        "{T}: Tap target creature or planeswalker. Its activated abilities can't be activated this turn.",
    );
    assert!(
        b.contains("Restrict { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [], or: None } }, rule: NoActivatedAbilities, dur: ThisTurn }"),
        "{b}"
    );
    round_trips(&ls);
    // … and "their" for a plural under a leading duration (Mythos of
    // Vadrok), bound to the targets.
    let (c, ls) = trees(
        "Sorcery",
        "Some Card deals 5 damage divided as you choose among any number of target creatures and/or planeswalkers. Until your next turn, those permanents can't attack or block and their activated abilities can't be activated.",
    );
    assert!(
        c.contains("rule: NoActivatedAbilities, dur: Permanent }] }"),
        "{c}"
    );
    round_trips(&ls);
    // Near miss: "unless they're mana abilities" keeps the mana abilities,
    // another rule than the bare one.
    let (d, ls) = trees(
        "Enchantment — Aura",
        "Enchant permanent\nEnchanted permanent's activated abilities can't be activated unless they're mana abilities.",
    );
    assert!(d.contains("rule: NoNonManaActivatedAbilities"), "{d}");
    assert!(!d.contains("rule: NoActivatedAbilities"), "{d}");
    round_trips(&ls);
}
