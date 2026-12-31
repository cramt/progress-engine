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

#[test]
fn one_or_another_subject_is_one_object_either_filter_holds_of() {
    // Long Feng, Grand Secretariat ([one-or-another-subject]): "another"
    // is the creature's alone.
    let (a, ls) = trees(
        "Legendary Creature — Human Advisor",
        "Whenever another creature you control or a land you control is put into a graveyard from the battlefield, put a +1/+1 counter on target creature you control.",
    );
    assert!(
        a.contains("PutInto { what: Objects { quant: One, filter: Filter { alts: [[State(Other), Type(\"creature\")]], kind: None, posts: [Controller(You)], or: Some(Filter { alts: [[Type(\"land\")]], kind: None, posts: [Controller(You)], or: None }) } }"),
        "{a}"
    );
    round_trips(&ls);
    // Surrak, Elusive Hunter: the second is a spell.
    let (b, ls) = trees(
        "Legendary Creature — Human Warrior",
        "Whenever a creature you control or a creature spell you control becomes the target of a spell or ability an opponent controls, draw a card.",
    );
    assert!(
        b.contains("or: Some(Filter { alts: [[Type(\"creature\")]], kind: Some(Spell), posts: [Controller(You)], or: None })"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: "or" before a second predicate is still one subject's
    // two events.
    let (c, ls) = trees(
        "Creature — Human",
        "Whenever a creature you control attacks or blocks, you gain 1 life.",
    );
    assert!(c.contains("Or(["), "{c}");
    assert!(!c.contains("or: Some("), "{c}");
    round_trips(&ls);
    // Near miss: a second object that says "another" of itself is refused.
    let (_, ls) = trees(
        "Creature — Human",
        "Whenever a creature you control or another land you control dies, you gain 1 life.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn one_or_more_opponents_dealt_damage_is_one_event() {
    // Fblthp, Impossibly Lost ([players-dealt-damage]).
    let (a, ls) = trees(
        "Legendary Creature — Homunculus",
        "When one or more of your opponents are dealt combat damage during your turn, draw two cards.",
    );
    assert!(
        a.contains("When(While { event: PlayersDealtDamage { who: AnOpponent, damage: Combat }, cond: ItsYourTurn })"),
        "{a}"
    );
    round_trips(&ls);
    // Master of Barbs: "of your" left out.
    let (b, ls) = trees(
        "Creature — Human Assassin",
        "Whenever one or more opponents are dealt noncombat damage, creatures you control get +1/+0 until end of turn.",
    );
    assert!(
        b.contains("PlayersDealtDamage { who: AnOpponent, damage: Noncombat }"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: "an opponent is dealt" is one event per opponent.
    let (c, ls) = trees(
        "Creature — Human",
        "Whenever an opponent is dealt noncombat damage, creatures you control get +1/+0 until end of turn.",
    );
    assert!(
        c.contains("PlayerDealtDamage { who: AnOpponent, damage: Noncombat }"),
        "{c}"
    );
    round_trips(&ls);
    // Near miss: "one or more of your opponents" with another verb is not
    // read as dealt damage.
    let (_, ls) = trees(
        "Creature — Human",
        "Whenever one or more of your opponents gain life, draw a card.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
    // Party Dude: attacked, once however many are.
    let (d, ls) = trees(
        "Enchantment — Class",
        "Whenever one or more of your opponents are attacked, draw a card.",
    );
    assert!(d.contains("When(PlayersAttacked(AnOpponent))"), "{d}");
    round_trips(&ls);
    // Molten Lavamancer: the recipient form.
    let (e, ls) = trees(
        "Creature — Elemental Shaman",
        "Whenever a source you control deals noncombat damage to one or more of your opponents during your turn, you create a 1/1 red Elemental creature token.",
    );
    assert!(
        e.contains("to: [Objects(Objects { quant: AtLeast(N(1)), filter: Filter { alts: [], kind: Some(Opponent)"),
        "{e}"
    );
    round_trips(&ls);
    // Jolene, the Plunder Queen: a player attacking them is the player's
    // event.
    let (f, ls) = trees(
        "Legendary Creature — Human Pirate",
        "Whenever a player attacks one or more of your opponents, that attacking player creates a Treasure token.",
    );
    assert!(
        f.contains(
            "When(PlayerAttacks { who: APlayer, at: [Objects(Objects { quant: AtLeast(N(1))"
        ),
        "{f}"
    );
    round_trips(&ls);
}

#[test]
fn did_last_turn_looks_at_the_whole_previous_turn() {
    // Feast on the Fallen ([did-last-turn]).
    let (a, ls) = trees(
        "Enchantment",
        "At the beginning of each upkeep, if an opponent lost life last turn, put a +1/+1 counter on target creature you control.",
    );
    assert!(a.contains("DidLastTurn(LosesLife(AnOpponent))"), "{a}");
    round_trips(&ls);
    // Command the Stage: damage dealt.
    let (b, ls) = trees(
        "Sorcery",
        "At the beginning of each upkeep, if an opponent was dealt noncombat damage last turn, draw a card.",
    );
    assert!(
        b.contains("DidLastTurn(PlayerDealtDamage { who: AnOpponent, damage: Noncombat })"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: "this turn" stays the current turn.
    let (c, ls) = trees(
        "Enchantment",
        "At the beginning of your end step, if an opponent lost life this turn, draw a card.",
    );
    assert!(c.contains("DidThisTurn(LosesLife(AnOpponent))"), "{c}");
    assert!(!c.contains("DidLastTurn"), "{c}");
    round_trips(&ls);
    // Near miss: another past event before "last turn" is refused.
    let (_, ls) = trees(
        "Enchantment",
        "At the beginning of each upkeep, if an opponent searched their library last turn, draw a card.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn activated_this_turn_is_the_activate_event() {
    // Kiora of Salt and Sand ([activated-this-turn]).
    let (a, ls) = trees(
        "Legendary Planeswalker — Kiora",
        "Whenever you attack, if you've activated a loyalty ability this turn, untap target attacking creature. It can't be blocked this turn.",
    );
    assert!(
        a.contains("DidThisTurn(Activates { who: You, what: Objects { quant: One, filter: Filter { alts: [[Ability(Loyalty)]], kind: Some(Ability)"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "activated" with an object that isn't an ability.
    let (_, ls) = trees(
        "Creature — Human",
        "Whenever you attack, if you've activated an artifact this turn, draw a card.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn gains_control_from_is_the_control_change() {
    // Zidane, Tantalus Thief ([gains-control-from]).
    let (a, ls) = trees(
        "Legendary Creature — Human Mutant",
        "Whenever an opponent gains control of a permanent from you, you create a Treasure token.",
    );
    assert!(
        a.contains("When(GainsControl { who: AnOpponent, what: Objects { quant: One, filter: Filter { alts: [], kind: Some(Permanent)"),
        "{a}"
    );
    assert!(a.contains("from: You })"), "{a}");
    round_trips(&ls);
    // Near miss: losing control stays `LosesControl`.
    let (b, ls) = trees(
        "Enchantment",
        "When you lose control of this enchantment, draw a card.",
    );
    assert!(b.contains("When(LosesControl { who: You"), "{b}");
    round_trips(&ls);
    // Near miss: "gains control of" with no "from" is no trigger.
    let (_, ls) = trees(
        "Creature — Human",
        "Whenever an opponent gains control of a permanent, you create a Treasure token.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn greater_power_or_toughness_is_either_comparison() {
    // Hulkling, Burgeoning Bruiser ([greater-power-or-toughness]).
    let (a, ls) = trees(
        "Legendary Creature — Skrull Kree Hero",
        "Whenever another creature you control enters, if it has greater power or toughness than this creature, put a +1/+1 counter on this creature.",
    );
    assert!(
        a.contains("Or([AmountIs { n: PowerOf(Objects { quant: Bound(0)"),
        "{a}"
    );
    assert!(
        a.contains("AmountIs { n: ToughnessOf(Objects { quant: Bound(0)"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: Sharp-Eyed Rookie's spelled-out form reads the same tree.
    let (b, ls) = trees(
        "Creature — Human Detective",
        "Whenever a creature you control enters, if its power is greater than this creature's power or its toughness is greater than this creature's toughness, put a +1/+1 counter on this creature.",
    );
    assert!(b.contains("Or([AmountIs { n: PowerOf("), "{b}");
    round_trips(&ls);
    // Near miss: "greater power" alone is not this arm's.
    let (_, ls) = trees(
        "Creature — Human",
        "Whenever another creature you control enters, if it has greater power or more toughness than this creature, draw a card.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}
