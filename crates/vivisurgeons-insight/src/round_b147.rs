//! Batch 147's readings, each with the near miss its guard refuses.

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
fn a_redirect_deals_the_damage_to_another_object() {
    // Ascent of the Worthy ([redirect-not-replaced]): "that creature" is
    // the chosen one, bound by the choice, never the replaced event's own
    // recipient, which is the nearer creature.
    let (a, ls) = trees(
        "Sorcery",
        "Choose a creature you control. Until your next turn, all damage that would be dealt to creatures you control is dealt to that creature instead.",
    );
    assert!(a.contains("With { bind: [Objects { quant: One"), "{a}");
    assert!(
        a.contains("RedirectDamage([Objects(Objects { quant: Bound(2)"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "its controller" in the same redirect is the controller
    // of the event's own object (Treacherous Link), so the guard leaves a
    // reference inside the player alone.
    let (b, ls) = trees(
        "Enchantment — Aura",
        "Enchant creature\nAll damage that would be dealt to enchanted creature is dealt to its controller instead.",
    );
    assert!(
        b.contains("RedirectDamage([Player(ControllerOf(Objects { quant: Bound(0)"),
        "{b}"
    );
    round_trips(&ls);
}
