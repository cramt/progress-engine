//! Batch 146's readings, each with the near miss its guard refuses.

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
fn damage_plus_an_amount_adds_the_measure() {
    // Fated Firepower ([damage-plus-amount]).
    let (a, ls) = trees(
        "Enchantment",
        "If a source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus an amount of damage equal to the number of fire counters on this enchantment instead.",
    );
    assert!(a.contains("n: Sum(ThatDamage, CountOf("), "{a}");
    round_trips(&ls);
    // Taii Wakeen: the cost's X.
    let (b, ls) = trees(
        "Legendary Creature — Human Mercenary",
        "{X}, {T}: If a source you control would deal noncombat damage to a permanent or player this turn, it deals that much damage plus X instead.",
    );
    assert!(b.contains("n: Sum(ThatDamage, X)"), "{b}");
    round_trips(&ls);
    // Near miss: a number after "plus" reaches the same arm and stays the
    // number (Torbran).
    let (c, ls) = trees(
        "Enchantment",
        "If a source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead.",
    );
    assert!(c.contains("n: Plus(ThatDamage, 2)"), "{c}");
    assert!(!c.contains("Sum("), "{c}");
    round_trips(&ls);
}

#[test]
fn a_leading_duration_makes_a_replacement_for_that_long() {
    // Kaya, Geist Hunter ([effect-replacement-for-a-while]).
    let (a, ls) = trees(
        "Legendary Planeswalker — Kaya",
        "−2: Until end of turn, if one or more tokens would be created under your control, twice that many of those tokens are created instead.",
    );
    assert!(
        a.contains("effect: [During { dur: UntilEndOfTurn, then: [Replacement { event: Creates { by: Passive"),
        "{a}"
    );
    assert!(
        a.contains("instead: [CreateThose { by: Passive, n: Twice(ThatMany)"),
        "{a}"
    );
    round_trips(&ls);
    // Mistcaller: "exile it" is the entering creature.
    let (b, ls) = trees(
        "Creature — Human Wizard",
        "Sacrifice this creature: Until end of turn, if a nontoken creature would enter and it wasn't cast, exile it instead.",
    );
    assert!(
        b.contains("cond: Not(WasCast(Objects { quant: Bound(0)"),
        "{b}"
    );
    assert!(
        b.contains("instead: [Exile(Objects { quant: Bound(0)"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: with no leading duration the same "If … would" on an
    // instant reaches the arm and is refused, so it stays the card's own
    // static (Nexus of Fate), which works from any zone.
    let (c, ls) = trees(
        "Instant",
        "If Some Card would be put into a graveyard from anywhere, reveal Some Card and shuffle it into its owner's library instead.",
    );
    assert!(c.contains("Static([Replacement"), "{c}");
    assert!(!c.contains("Spell("), "{c}");
    round_trips(&ls);
}

#[test]
fn a_redirect_with_a_leading_duration_says_it_first() {
    // Heroic Sacrifice ([redirect-this-turn]).
    let (a, ls) = trees(
        "Instant",
        "Choose target creature you control. Until end of turn, all damage that would be dealt to you and creatures you control is dealt to the chosen creature instead.",
    );
    assert!(
        a.contains("During { dur: UntilEndOfTurn, then: [Replacement { event: DealsDamageTo"),
        "{a}"
    );
    assert!(a.contains("instead: [RedirectDamage("), "{a}");
    round_trips(&ls);
}

#[test]
fn counters_of_any_kind_removed_from_among_is_its_own_cost() {
    // Tayam, Luminous Enigma ([remove-any-counters-among]).
    let (a, ls) = trees(
        "Legendary Creature — Nightmare Beast",
        "{3}, Remove three counters from among creatures you control: Mill three cards.",
    );
    assert!(
        a.contains("RemoveAnyCountersAmong { n: N(3), among: Objects { quant: Plural, filter: Filter { alts: [[Type(\"creature\")]]"),
        "{a}"
    );
    round_trips(&ls);
    // Quilled Greatwurm: the same cost said with a gerund.
    let (b, ls) = trees(
        "Creature — Wurm",
        "You may cast this card from your graveyard by removing six counters from among creatures you control in addition to paying its other costs.",
    );
    assert!(b.contains("CastPaying {"), "{b}");
    assert!(b.contains("cost: [RemoveAnyCountersAmong { n: N(6)"), "{b}");
    round_trips(&ls);
    // A named kind stays the kinded cost.
    let (c, ls) = trees(
        "Creature — Human",
        "{2}, Remove two +1/+1 counters from among creatures you control: Draw a card.",
    );
    assert!(
        c.contains("RemoveCountersAmong { n: N(2), kind: \"+1/+1\""),
        "{c}"
    );
    round_trips(&ls);
    // Near miss: a named kind from one object reaches the same arm and is
    // refused there, so it stays the kinded single-object cost.
    let (d, _) = trees(
        "Creature — Human",
        "{1}, Remove a +1/+1 counter from a creature you control: Draw a card.",
    );
    assert!(d.contains("Some(Activated"), "{d}");
    assert!(!d.contains("RemoveAnyCounters"), "{d}");
}

#[test]
fn an_activated_keyword_takes_its_lines_limit() {
    // Shredder's Armor ([keyword-limits]): a dash cost, then the limit.
    let (a, ls) = trees(
        "Artifact — Equipment",
        "Equip—Sacrifice another nonland permanent. Activate only once each turn.",
    );
    assert!(
        a.contains(
            "KeywordLimits { keyword: Keyword { name: \"equip\", param: Some(Cost([Sacrifice("
        ),
        "{a}"
    );
    assert!(a.contains("limits: [TimesPerTurn(1)]"), "{a}");
    round_trips(&ls);
    // Luxurious Locomotive: crew is an activated ability too.
    let (b, ls) = trees(
        "Artifact — Vehicle",
        "Crew 1. Activate only once each turn.",
    );
    assert!(
        b.contains("KeywordLimits { keyword: Keyword { name: \"crew\""),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: ward is a triggered keyword. Alone it parses; with the
    // limit it reaches the arm and is refused.
    let (c, _) = trees("Creature — Human", "Ward {2}.");
    assert!(c.contains("Keywords([Keyword { name: \"ward\""), "{c}");
    let (d, _) = trees(
        "Creature — Human",
        "Ward {2}. Activate only once each turn.",
    );
    assert_eq!(d, "[None]");
}

#[test]
fn youve_put_counters_this_turn_is_the_put_event_this_turn() {
    // Beast, Erudite Aerialist ([put-counters-this-turn]).
    let (a, ls) = trees(
        "Legendary Creature — Mutant Hero",
        "As long as you've put one or more +1/+1 counters on Some Card this turn, it has flying.",
    );
    assert!(
        a.contains("cond: DidThisTurn(CountersPut { by: Some(Player(You)), counters: Objects { quant: AtLeast(N(1)), filter: Filter { alts: [], kind: Some(Counter(Some(\"+1/+1\")))"),
        "{a}"
    );
    assert!(a.contains("on: Objects { quant: SelfRef"), "{a}");
    round_trips(&ls);
    // The simple past reads the same event.
    let (b, ls) = trees(
        "Creature — Human",
        "At the beginning of your end step, if you put a counter on a creature this turn, draw a card.",
    );
    assert!(
        b.contains("DidThisTurn(CountersPut { by: Some(Player(You))"),
        "{b}"
    );
    round_trips(&ls);
    // Near miss: with no "this turn" the perfect names no window, and the
    // arm refuses it.
    let (c, _) = trees(
        "Creature — Human",
        "As long as you've put a +1/+1 counter on a creature, this creature has trample.",
    );
    assert_eq!(c, "[None]");
}

#[test]
fn power_up_abilities_are_a_kind_of_ability() {
    // Hulk, Gamma Goliath ([power-up-abilities]).
    let (a, ls) = trees(
        "Legendary Creature — Gamma Hero",
        "Power-up abilities of other creatures you control cost {3} less to activate.",
    );
    assert!(a.contains("AbilityCostChange { kind: PowerUp"), "{a}");
    round_trips(&ls);
    // Near miss: the keyword's own line says "power-up" before a dash, not
    // before "ability", and stays its prefix.
    let (b, ls) = trees(
        "Creature — Hero",
        "Power-up — {1}{G}: Put a +1/+1 counter on this creature.",
    );
    assert!(b.contains("Some("), "{b}");
    assert!(!b.contains("PowerUp)"), "{b}");
    round_trips(&ls);
}
