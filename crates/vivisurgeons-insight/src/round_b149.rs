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
