//! Batch 149's readings, each with the near miss its guard refuses.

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
fn a_redirect_may_deal_the_damage_back_to_its_source() {
    // [redirect-not-replaced]: CR 614.9 rules out only the event's
    // recipient, so "that creature" may be the source the event says.
    let (a, ls) = trees(
        "Enchantment",
        "All damage that would be dealt to you by a creature is dealt to that creature instead.",
    );
    assert!(
        a.contains("RedirectDamage([Objects(Objects { quant: Bound(0), filter: Filter { alts: [[Type(\"creature\")]]"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: a source said only as "a source" is named again only as
    // "that source", so Ascent of the Worthy's "that creature" passes over
    // it to the chosen creature.
    let (b, ls) = trees(
        "Sorcery",
        "Choose a creature you control. Until your next turn, all damage that would be dealt to creatures you control is dealt to that creature instead.",
    );
    assert!(b.contains("With { bind: [Objects { quant: One"), "{b}");
    assert!(
        b.contains("RedirectDamage([Objects(Objects { quant: Bound(2)"),
        "{b}"
    );
    round_trips(&ls);
}

#[test]
fn power_up_mana_is_spent_on_the_keyword_s_abilities() {
    // Quinjet Technician ([spend-special-uses]): power-up is a keyword on
    // the activated ability it marks (CR 702.193a), as equip is.
    for text in [
        "{T}: Add {R}{R}. Spend this mana only to activate power-up abilities.",
        "{T}: Add {R}. Spend this mana only to activate a power-up ability.",
    ] {
        let (a, ls) = trees("Artifact Creature — Robot", text);
        assert!(a.contains("uses: [ActivateKeyword(\"power-up\")]"), "{a}");
        round_trips(&ls);
    }
    // Near miss: "activate abilities" with no keyword is any ability.
    let (b, ls) = trees(
        "Artifact Creature — Robot",
        "{T}: Add {C}{C}. Spend this mana only to activate abilities.",
    );
    assert!(b.contains("uses: [ActivateAny]"), "{b}");
    round_trips(&ls);
}

#[test]
fn one_return_moves_each_object_to_the_place_said_once() {
    // Sandman, Shifting Scoundrel ([return-both]): "this card" is in the
    // graveyard said after the second object, as "Return this card from
    // your graveyard" reads.
    let (a, ls) = trees(
        "Legendary Creature — Human Villain",
        "{3}{G}{G}: Return this card and target land card from your graveyard to the battlefield tapped.",
    );
    assert!(
        a.contains("effect: [Move { what: Objects { quant: SelfRef, filter: Filter { alts: [], kind: None, posts: [In(Graveyard(You))], or: None } }, from: None, to: Battlefield, tapped: true"),
        "{a}"
    );
    assert_eq!(a.matches("to: Battlefield, tapped: true").count(), 2, "{a}");
    round_trips(&ls);
    // Relive the Past: three cards, the list's last joined by ", and".
    let (b, ls) = trees(
        "Sorcery",
        "Return up to one target artifact card, up to one target land card, and up to one target non-Aura enchantment card from your graveyard to the battlefield.",
    );
    assert_eq!(b.matches("posts: [In(Graveyard(You))]").count(), 3, "{b}");
    round_trips(&ls);
    // Near miss: a permanent said bare is on the battlefield, so the zone
    // said after the card beside it is not its own.
    let (c, ls) = trees(
        "Instant",
        "Return target creature and target land card from your graveyard to their owners' hands.",
    );
    assert!(
        c.contains("Move { what: Objects { quant: Target { n: N(1), up_to: false }, filter: Filter { alts: [[Type(\"creature\")]], kind: None, posts: [], or: None } }, from: None, to: OwnersHand"),
        "{c}"
    );
    assert_eq!(c.matches("In(Graveyard(You))").count(), 1, "{c}");
    round_trips(&ls);
    // Relive the Past whole: "They are 5/5 Elemental creatures" is every
    // returned card, and a reference binds one, so the list refuses it.
    // Another sentence after the list still reads.
    let (d, _) = trees(
        "Sorcery",
        "Return up to one target artifact card, up to one target land card, and up to one target non-Aura enchantment card from your graveyard to the battlefield. They are 5/5 Elemental creatures in addition to their other types.",
    );
    assert_eq!(d, "[None]");
    let (e, _) = trees(
        "Sorcery",
        "Return up to one target artifact card, up to one target land card, and up to one target non-Aura enchantment card from your graveyard to the battlefield. Draw a card.",
    );
    assert_eq!(e.matches("Move {").count(), 3, "{e}");
}
