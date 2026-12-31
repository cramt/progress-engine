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

#[test]
fn one_or_more_players_as_a_recipient_is_one_or_more() {
    // Ria Ivor ([players-dealt-damage]): "one or more players" in a
    // replacement's damage is the trigger's `OneOrMore`, one encoding.
    let (a, ls) = trees(
        "Legendary Creature — Phyrexian Knight",
        "At the beginning of combat on your turn, the next time target creature would deal combat damage to one or more players this combat, prevent that damage.",
    );
    assert!(
        a.contains(
            "to: Objects(Objects { quant: OneOrMore, filter: Filter { alts: [], kind: Some(Player)"
        ),
        "{a}"
    );
    assert!(!a.contains("AtLeast"), "{a}");
    round_trips(&ls);
    // Near miss: a mixed set after "one or more players" is not players
    // alone, so the arm leaves it to `objects`.
    let (b, _) = trees(
        "Creature",
        "Whenever a source you control deals noncombat damage to one or more players or planeswalkers, draw a card.",
    );
    assert_ne!(b, "[None]");
    assert!(!b.contains("quant: OneOrMore, filter: Filter { alts: [], kind: Some(Player), posts: [], or: None } }), draw"), "{b}");
}
