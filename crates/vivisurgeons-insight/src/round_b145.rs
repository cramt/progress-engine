//! Batch 145's readings, each with the near miss its guard refuses.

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
fn during_combat_is_a_static_while_it_is_the_combat_phase() {
    // Yuriko, Blade of the Mighty ([during-combat-static]).
    let (a, ls) = trees(
        "Legendary Creature — Human Ninja",
        "During combat, players can't cast spells or activate abilities that aren't mana abilities.",
    );
    assert!(
        a.contains("AsLongAs { order: Leading, cond: DuringCombat, then: [PlayerRestrict { who: Each, rules: [CantCast("),
        "{a}"
    );
    assert!(a.contains("CantActivateAbilitiesExcept([Mana])"), "{a}");
    round_trips(&ls);
    // Basandra, Battle Seraph: the trailing form.
    let (b, ls) = trees(
        "Legendary Creature — Angel",
        "Players can't cast spells during combat.",
    );
    assert!(
        b.contains("AsLongAs { order: Trailing, cond: DuringCombat"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: "during your turn" reaches the same arms and stays the
    // turn, not the combat phase.
    let (c, ls) = trees(
        "Creature — Human",
        "Players can't cast spells during your turn.",
    );
    assert!(
        c.contains("AsLongAs { order: Trailing, cond: ItsYourTurn"),
        "{c}"
    );
    assert!(!c.contains("DuringCombat"), "{c}");
    round_trips(&ls);
}

#[test]
fn cant_activate_except_names_the_kinds_it_spares() {
    // Overwhelming Splendor ([cant-activate-except]).
    let (a, ls) = trees(
        "Enchantment — Aura Curse",
        "Enchanted player can't activate abilities that aren't mana abilities or loyalty abilities.",
    );
    assert!(
        a.contains("CantActivateAbilitiesExcept([Mana, Loyalty])"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "of" still names the objects whose abilities are barred.
    let (b, _) = trees(
        "Enchantment",
        "Players can't activate abilities of artifacts.",
    );
    assert!(b.contains("CantActivateAbilitiesOf("), "{b}");
    // Near miss: a kind the arm doesn't read is refused, not spared.
    let (_, ls) = trees(
        "Enchantment",
        "Players can't activate abilities that aren't cycling abilities.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}
