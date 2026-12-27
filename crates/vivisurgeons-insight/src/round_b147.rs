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

#[test]
fn damage_of_at_least_n_triggers_on_that_much_at_once() {
    // Spinneret and Spiderling, Dragonborn Champion, Innocent Bystander
    // ([damage-at-least]).
    let (a, ls) = trees(
        "Legendary Creature — Spider Human Hero",
        "Whenever Some Card deals 4 or more damage, exile the top card of your library. Until the end of your next turn, you may play that card.",
    );
    assert!(
        a.contains("When(DamageAtLeast { n: 4, event: DealsDamage("),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Creature — Dragon Warrior",
        "Whenever a source you control deals 5 or more damage to a player, draw a card.",
    );
    assert!(
        b.contains("DamageAtLeast { n: 5, event: DealsDamageTo {"),
        "{b}"
    );
    round_trips(&ls);
    let (c, ls) = trees(
        "Creature — Human",
        "Whenever this creature is dealt 3 or more damage, investigate.",
    );
    assert!(
        c.contains("DamageAtLeast { n: 3, event: IsDealtDamage("),
        "{c}"
    );
    round_trips(&ls);
    // Near misses: the same verbs with no amount stay the plain events.
    let (d, ls) = trees(
        "Creature — Dragon Warrior",
        "Whenever a source you control deals damage to a player, draw a card.",
    );
    assert!(d.contains("When(DealsDamageTo {"), "{d}");
    assert!(!d.contains("DamageAtLeast"), "{d}");
    round_trips(&ls);
    let (e, ls) = trees(
        "Creature — Human",
        "Whenever this creature is dealt damage, investigate.",
    );
    assert!(e.contains("When(IsDealtDamage("), "{e}");
    assert!(!e.contains("DamageAtLeast"), "{e}");
    round_trips(&ls);
}

#[test]
fn a_damage_replacement_deals_its_damage_from_the_replaced_source() {
    // Divine Presence ([damage-at-least], [replacement-source]): "that
    // source" is the event's source (the outer binder), "that permanent or
    // player" its recipient.
    let (a, ls) = trees(
        "Enchantment",
        "If a source would deal 4 or more damage to a permanent or player, that source deals 3 damage to that permanent or player instead.",
    );
    assert!(
        a.contains("Replacement { event: DamageAtLeast { n: 4, event: DealsDamageTo {"),
        "{a}"
    );
    assert!(
        a.contains("Damage { source: Some(Objects { quant: Bound(1), filter: Filter { alts: [], kind: Some(Source)"),
        "{a}"
    );
    round_trips(&ls);
    // Gisela, Blade of Goldnight: "that source deals double that damage"
    // is the source too, not the opponent's permanent, the only other
    // binder.
    let (b, ls) = trees(
        "Legendary Creature — Angel",
        "If a source would deal damage to an opponent or a permanent an opponent controls, that source deals double that damage to that player or permanent instead.",
    );
    assert!(
        b.contains("ThatDamage { source: Objects { quant: Bound(1), filter: Filter { alts: [], kind: Some(Source)"),
        "{b}"
    );
    round_trips(&ls);
}

#[test]
fn you_may_have_it_take_a_keyword_action() {
    // Baron Strucker, HYDRA Overlord ([have-it-act]).
    let (a, ls) = trees(
        "Legendary Creature — Human Villain",
        "Whenever another Villain you control enters, you may have it connive. Do this only once each turn.",
    );
    assert!(
        a.contains("May { who: You, then: [Action { by: Some(Objects { quant: Bound(0)"),
        "{a}"
    );
    assert!(a.contains("name: \"connive\""), "{a}");
    round_trips(&ls);
    // Near miss: the action said without "you may have" keeps its subject
    // form, and renders without "have".
    let (b, ls) = trees(
        "Creature — Human Villain",
        "Whenever another Villain you control enters, it connives.",
    );
    assert!(
        b.contains("[Action { by: Some(Objects { quant: Bound(0)"),
        "{b}"
    );
    assert!(!b.contains("May {"), "{b}");
    round_trips(&ls);
}

#[test]
fn the_next_spell_can_be_cast_for_free() {
    // World War Hulk, Eye of Ojer Taq ([next-spell-flash]'s free-cast
    // sibling).
    let (a, ls) = trees(
        "Sorcery",
        "The next red or green creature spell you cast this turn can be cast without paying its mana cost.",
    );
    assert!(
        a.contains("May { who: You, then: [Cast { verb: Cast, what: Objects { quant: Next"),
        "{a}"
    );
    assert!(a.contains("payment: Free, dur: Permanent"), "{a}");
    round_trips(&ls);
    // Near miss: a subject that is not the next spell cast is refused (the
    // line stays unread, as [next-spell-flash]'s own near miss), and the
    // active form of the same words is an ordinary free cast, with no
    // `Next`.
    let (b, _) = trees(
        "Sorcery",
        "The creature card in your hand can be cast without paying its mana cost.",
    );
    assert_eq!(b, "[None]", "{b}");
    let (c, ls) = trees(
        "Sorcery",
        "You may cast a creature card from your hand without paying its mana cost.",
    );
    assert!(c.contains("payment: Free"), "{c}");
    assert!(!c.contains("quant: Next"), "{c}");
    round_trips(&ls);
}

#[test]
fn the_first_time_an_object_did_it_this_turn() {
    // Captain America, Living Legend; Stalwart Successor
    // ([first-time-this-turn]).
    let (a, ls) = trees(
        "Legendary Creature — Human Soldier Hero",
        "Whenever a creature you control becomes tapped during your turn, if it's the first time that creature has become tapped this turn, untap it.",
    );
    assert!(
        a.contains("FirstTimeThisTurn(BecomesTapped(Objects { quant: Bound(0)"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Creature — Human Soldier",
        "Whenever one or more counters are put on a creature you control, if it's the first time counters have been put on that creature this turn, put a +1/+1 counter on that creature.",
    );
    assert!(
        b.contains(
            "FirstTimeThisTurn(CountersPut { by: None, counters: Objects { quant: AtLeast(N(1))"
        ),
        "{b}"
    );
    assert!(b.contains("on: Objects { quant: Bound(0)"), "{b}");
    round_trips(&ls);
    // Near miss: "the first time this ability has resolved this turn" is
    // the resolution count, not an object's event.
    let (c, _) = trees(
        "Creature — Elf",
        "Whenever a land you control enters, if it's the first time this ability has resolved this turn, draw a card.",
    );
    assert!(c.contains("NthResolution(1)"), "{c}");
    assert!(!c.contains("FirstTimeThisTurn"), "{c}");
    // (`NthResolution` renders without "this ability has resolved", so
    // this line does not round-trip; not this rule's renderer.)
}

#[test]
fn getting_counters_is_a_cost() {
    // The Serpent Society ([cost-get-counters]).
    let (a, ls) = trees(
        "Legendary Creature — Snake Villain",
        "Ward—Get five poison counters.",
    );
    assert!(a.contains("Cost([GetCounters { n: N(5)"), "{a}");
    round_trips(&ls);
    // Near miss: the same words as an effect stay the effect a player gets
    // the counters by.
    let (b, ls) = trees("Sorcery", "Target player gets two poison counters.");
    assert!(b.contains("Spell([GetCounters { who:"), "{b}");
    assert!(!b.contains("Cost("), "{b}");
    round_trips(&ls);
}
