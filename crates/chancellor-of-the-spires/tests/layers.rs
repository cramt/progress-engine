//! Rules questions with one right answer, each naming the rule it checks:
//! CR 613's own worked examples, whose cards and effects are hypothetical,
//! so they are built by hand. Real cards are read from their Oracle text in
//! tests/oracle.rs.

use std::collections::BTreeSet;

use chancellor_of_the_spires::characteristics;
use chancellor_of_the_spires::model::*;

const YOU: PlayerId = PlayerId(0);

fn chars(types: &[CardType], mana_value: u32, p: Option<Pt>) -> Chars {
    Chars {
        types: types.iter().copied().collect(),
        supertypes: BTreeSet::new(),
        subtypes: BTreeSet::new(),
        colors: BTreeSet::new(),
        abilities: BTreeSet::new(),
        pt: p,
        mana_value,
        controller: YOU,
    }
}

fn creature(p: Pt, mana_value: u32, color: Color) -> Chars {
    let mut c = chars(&[CardType::Creature], mana_value, Some(p));
    c.colors.insert(color);
    c
}

fn enchantment(mana_value: u32) -> Chars {
    chars(&[CardType::Enchantment], mana_value, None)
}

fn aura() -> Chars {
    let mut c = enchantment(1);
    c.subtypes.insert(Subtype::Other("Aura".into()));
    c
}

fn of(ops: Vec<Op>, filter: Vec<Pred>) -> StaticAbility {
    StaticAbility {
        filter: Filter(filter),
        ops,
        condition: None,
    }
}

fn creatures() -> Pred {
    Pred::Is(Prop::Type(CardType::Creature))
}

fn set<T: Ord>(items: impl IntoIterator<Item = T>) -> BTreeSet<T> {
    items.into_iter().collect()
}

fn pt_of(state: &State, o: ObjectId) -> Option<Pt> {
    characteristics(state)[&o].pt
}

// Cards, as far as the layers read them.

fn glorious_anthem(s: &mut State) -> ObjectId {
    s.enter(
        enchantment(3),
        vec![of(
            vec![Op::ModifyPt(pt(1, 1))],
            vec![creatures(), Pred::YouControl],
        )],
    )
}

fn has(state: &State, o: ObjectId, a: Ability) -> bool {
    characteristics(state)[&o].abilities.contains(&a)
}

// CR 613.4d's three examples: switching is layer 7d, after every 7c change.

#[test]
fn cr_613_4d_a_switch_applies_after_modifications_whenever_they_came() {
    let mut s = State::default();
    let c = s.enter(creature(pt(1, 3), 2, Color::Green), vec![]);
    s.resolve([c], vec![Op::ModifyPt(pt(0, 1))]);
    s.resolve([c], vec![Op::SwitchPt]);
    assert_eq!(pt_of(&s, c), Some(pt(4, 1)));
    s.resolve([c], vec![Op::ModifyPt(pt(5, 0))]);
    assert_eq!(pt_of(&s, c), Some(pt(4, 6)));
}

#[test]
fn cr_613_4d_when_the_modification_ends_the_switch_still_applies() {
    let mut s = State::default();
    let c = s.enter(creature(pt(1, 3), 2, Color::Green), vec![]);
    s.resolve([c], vec![Op::SwitchPt]);
    assert_eq!(pt_of(&s, c), Some(pt(3, 1)));
}

#[test]
fn cr_613_4d_two_switches_cancel() {
    let mut s = State::default();
    let c = s.enter(creature(pt(1, 3), 2, Color::Green), vec![]);
    s.resolve([c], vec![Op::ModifyPt(pt(0, 1))]);
    s.resolve([c], vec![Op::SwitchPt]);
    s.resolve([c], vec![Op::SwitchPt]);
    assert_eq!(pt_of(&s, c), Some(pt(1, 4)));
}

// CR 613.5's two examples: the layers are reapplied continuously.

#[test]
fn cr_613_5_honor_of_the_pure_applies_while_the_creature_is_white() {
    let mut s = State::default();
    s.enter(
        enchantment(2),
        vec![of(
            vec![Op::ModifyPt(pt(1, 1))],
            vec![
                creatures(),
                Pred::Is(Prop::Color(Color::White)),
                Pred::YouControl,
            ],
        )],
    );
    let c = s.enter(creature(pt(2, 2), 2, Color::Black), vec![]);
    assert_eq!(pt_of(&s, c), Some(pt(2, 2)));
    s.resolve([c], vec![Op::SetColors(set([Color::White]))]);
    assert_eq!(pt_of(&s, c), Some(pt(3, 3)));
    s.resolve([c], vec![Op::SetColors(set([Color::Red]))]);
    assert_eq!(pt_of(&s, c), Some(pt(2, 2)));
}

#[test]
fn cr_613_5_gray_ogre_sets_in_7b_under_everything_7c_adds() {
    let mut s = State::default();
    let ogre = s.enter(creature(pt(2, 2), 3, Color::Red), vec![]);
    s.put_counters(ogre, Counter::PlusOne, 1);
    assert_eq!(pt_of(&s, ogre), Some(pt(3, 3)));
    s.resolve([ogre], vec![Op::ModifyPt(pt(4, 4))]);
    assert_eq!(pt_of(&s, ogre), Some(pt(7, 7)));
    s.enter(
        enchantment(3),
        vec![of(
            vec![Op::ModifyPt(pt(0, 2))],
            vec![creatures(), Pred::YouControl],
        )],
    );
    assert_eq!(pt_of(&s, ogre), Some(pt(7, 9)));
    s.resolve([ogre], vec![Op::SetBasePt(PtValue::Fixed(pt(0, 1)))]);
    assert_eq!(pt_of(&s, ogre), Some(pt(5, 8)));
}

// CR 613.6: an effect's parts apply in their own layers, to one set.

#[test]
fn cr_613_6_a_color_and_a_pump_from_one_effect_apply_in_layers_5_and_7c() {
    let mut s = State::default();
    let c = s.enter(creature(pt(2, 2), 2, Color::Green), vec![]);
    s.resolve(
        [c],
        vec![Op::ModifyPt(pt(1, 1)), Op::SetColors(set([Color::Blue]))],
    );
    let now = &characteristics(&s)[&c];
    assert_eq!(now.colors, set([Color::Blue]));
    assert_eq!(now.pt, Some(pt(3, 3)));
}

#[test]
fn cr_613_6_noncreature_artifacts_that_became_creatures_still_get_the_7b_part() {
    // The example's spell. tests/oracle.rs has March of the Machines, the
    // static version, from its text.
    let mut s = State::default();
    let ring = s.enter(chars(&[CardType::Artifact], 1, None), vec![]);
    s.resolve(
        [ring],
        vec![
            Op::AddTypes(set([CardType::Creature])),
            Op::SetBasePt(PtValue::Fixed(pt(2, 2))),
        ],
    );
    assert_eq!(pt_of(&s, ring), Some(pt(2, 2)));
}

// CR 613.9's two examples.

#[test]
fn cr_613_9_has_flying_and_loses_flying_apply_in_timestamp_order() {
    let flying = Ability::Keyword(Keyword::Flying);
    for gains_last in [false, true] {
        let mut s = State::default();
        let c = s.enter(creature(pt(2, 2), 2, Color::Green), vec![]);
        let gain = s.enter(
            aura(),
            vec![of(vec![Op::Grant(flying)], vec![Pred::AttachedTo])],
        );
        let lose = s.enter(
            aura(),
            vec![of(vec![Op::Lose(flying)], vec![Pred::AttachedTo])],
        );
        let (first, last) = if gains_last {
            (lose, gain)
        } else {
            (gain, lose)
        };
        s.attach(first, c);
        s.attach(last, c);
        assert_eq!(has(&s, c, flying), gains_last);
    }
}

#[test]
fn cr_613_9_white_creatures_get_the_bonus_whatever_color_the_creature_was() {
    let mut s = State::default();
    s.enter(
        enchantment(2),
        vec![of(
            vec![Op::ModifyPt(pt(1, 1))],
            vec![creatures(), Pred::Is(Prop::Color(Color::White))],
        )],
    );
    let c = s.enter(creature(pt(2, 2), 2, Color::Black), vec![]);
    let paint = s.enter(
        aura(),
        vec![of(
            vec![Op::SetColors(set([Color::White]))],
            vec![Pred::AttachedTo],
        )],
    );
    s.attach(paint, c);
    assert_eq!(pt_of(&s, c), Some(pt(3, 3)));
}

/// The research's game-scale board (docs/research/rules-engine.md,
/// *Incremental evaluation*): 300 objects and 30 effects, two in layer 4,
/// 14 targeted setters and 14 anthems. Run with
/// `cargo test --release -p chancellor-of-the-spires --test layers -- --ignored --nocapture`.
#[test]
#[ignore]
fn timing_on_the_research_board() {
    let mut s = State::default();
    let mut ids = Vec::new();
    for i in 0..300 {
        let c = if i % 2 == 0 {
            creature(pt(2, 2), 2, Color::Green)
        } else {
            chars(&[CardType::Artifact], 1, None)
        };
        ids.push(s.enter(c, vec![]));
    }
    s.enter(
        enchantment(4),
        vec![of(
            vec![
                Op::AddTypes(set([CardType::Creature])),
                Op::SetBasePt(PtValue::ManaValue),
            ],
            vec![
                Pred::Is(Prop::Type(CardType::Artifact)),
                Pred::IsNot(Prop::Type(CardType::Creature)),
            ],
        )],
    );
    s.enter(
        enchantment(3),
        vec![of(
            vec![Op::AddSubtypes(set([Subtype::Creature("Zombie".into())]))],
            vec![creatures()],
        )],
    );
    for k in 0..14 {
        s.resolve([ids[k * 7]], vec![Op::SetBasePt(PtValue::Fixed(pt(0, 1)))]);
        glorious_anthem(&mut s);
    }
    let runs = 50;
    let t = std::time::Instant::now();
    for _ in 0..runs {
        std::hint::black_box(characteristics(&s));
    }
    let each = t.elapsed() / runs;
    let now = characteristics(&s);
    let zombies = now
        .values()
        .filter(|c| c.subtypes.contains(&Subtype::Creature("Zombie".into())))
        .count();
    eprintln!("{} objects, one run {each:?}, {zombies} zombies", now.len());
}

/// CR 611.3a, 613.1d, 613.4c: a static "gets +1/+1 as long as you
/// control a Mountain" (Wild Nacatl's) exists only while the condition
/// holds, read as the layers apply: a nonbasic land Blood Moon makes a
/// Mountain in layer 4 counts by layer 7c.
#[test]
fn a_condition_is_read_after_the_layers_before_it() {
    let mountain = Pred::Is(Prop::Subtype(Subtype::BasicLand(BasicLandType::Mountain)));
    let nacatl = |s: &mut State| {
        s.enter(
            creature(pt(1, 1), 1, Color::Green),
            vec![StaticAbility {
                condition: Some(Condition::YouControl(YouControl {
                    any_of: vec![Filter(vec![mountain.clone()])],
                    count: Count::AtLeast(1),
                })),
                ..of(vec![Op::ModifyPt(pt(1, 1))], vec![Pred::Itself])
            }],
        )
    };
    let mut desert = chars(&[CardType::Land], 0, None);
    desert.subtypes.insert(Subtype::OtherLand("Desert".into()));
    let mut s = State::default();
    let cat = nacatl(&mut s);
    s.enter(desert, vec![]);
    assert_eq!(pt_of(&s, cat), Some(pt(1, 1)), "no Mountain");
    // Blood Moon: "Nonbasic lands are Mountains."
    s.enter(
        enchantment(3),
        vec![of(
            vec![Op::SetBasicLandType(BasicLandType::Mountain)],
            vec![
                Pred::Is(Prop::Type(CardType::Land)),
                Pred::IsNot(Prop::Supertype(Supertype::Basic)),
            ],
        )],
    );
    assert_eq!(
        pt_of(&s, cat),
        Some(pt(2, 2)),
        "the Desert is a Mountain now"
    );
}

/// CR 611.3a: "as long as it's your turn" reads whose turn it is.
#[test]
fn a_condition_on_whose_turn_it_is() {
    let mut s = State::default();
    let me = s.enter(
        creature(pt(1, 1), 1, Color::Red),
        vec![StaticAbility {
            condition: Some(Condition::YourTurn),
            ..of(vec![Op::ModifyPt(pt(2, 0))], vec![Pred::Itself])
        }],
    );
    s.active = Some(PlayerId(1));
    assert_eq!(pt_of(&s, me), Some(pt(1, 1)));
    s.active = Some(YOU);
    assert_eq!(pt_of(&s, me), Some(pt(3, 1)));
}

/// CR 400.7, 611.2c: Pyroclasm's set fixed as it resolves, or Giant
/// Growth's, holds an object that later leaves; the effect goes on for the
/// rest, and the gone object is no longer anything it affects.
#[test]
fn a_resolved_effect_skips_an_object_that_left() {
    let mut state = State::default();
    let a = state.enter(creature(pt(2, 2), 2, Color::Green), vec![]);
    let b = state.enter(creature(pt(1, 1), 1, Color::Green), vec![]);
    state.resolve([a, b], vec![Op::ModifyPt(pt(3, 3))]);
    state.leave(a);
    let now = characteristics(&state);
    assert!(!now.contains_key(&a));
    assert_eq!(now[&b].pt, Some(pt(4, 4)));
}

// CR 613.7c: a counter's timestamp is when it was put on, and a keyword
// counter applies in layer 6 in that order (CR 613.1f, 122.1b).

#[test]
fn cr_613_7c_a_double_strike_counter_after_losing_all_abilities_grants_double_strike() {
    let mut s = State::default();
    let c = s.enter(creature(pt(2, 2), 1, Color::Red), vec![]);
    s.resolve([c], vec![Op::LoseAll]);
    s.put_counters(c, Counter::Keyword(Keyword::DoubleStrike), 1);
    assert!(has(&s, c, Ability::Keyword(Keyword::DoubleStrike)));
}

#[test]
fn cr_613_7c_losing_all_abilities_after_a_double_strike_counter_removes_it() {
    let mut s = State::default();
    let c = s.enter(creature(pt(2, 2), 1, Color::Red), vec![]);
    s.put_counters(c, Counter::Keyword(Keyword::DoubleStrike), 1);
    assert!(has(&s, c, Ability::Keyword(Keyword::DoubleStrike)));
    s.resolve([c], vec![Op::LoseAll]);
    assert!(!has(&s, c, Ability::Keyword(Keyword::DoubleStrike)));
}

/// CR 113.6b, 613.7a, 613.7d: a static of a card in a graveyard has the
/// timestamp the card got entering it, so "loses all abilities" from
/// before that takes nothing it grants, and from after takes it.
#[test]
fn a_graveyard_static_applies_in_the_order_the_card_entered_the_graveyard() {
    let flying = Ability::Keyword(Keyword::Flying);
    let grants = of(vec![Op::Grant(flying)], vec![creatures(), Pred::YouControl]);
    for enters_last in [false, true] {
        let mut s = State::default();
        let c = s.enter(creature(pt(2, 2), 2, Color::Green), vec![]);
        let card = creature(pt(2, 2), 4, Color::Blue);
        if enters_last {
            s.resolve([c], vec![Op::LoseAll]);
            let stamp = s.stamp();
            s.in_graveyard(card, YOU, vec![grants.clone()], stamp);
        } else {
            let stamp = s.stamp();
            s.in_graveyard(card, YOU, vec![grants.clone()], stamp);
            s.resolve([c], vec![Op::LoseAll]);
        }
        assert_eq!(has(&s, c, flying), enters_last);
    }
}

/// CR 109.3: a card outside the battlefield "with flying" or "without
/// flying" is matched by its own abilities.
#[test]
fn a_card_is_matched_with_or_without_a_keyword_by_its_own_abilities() {
    let pt = Pt {
        power: 1,
        toughness: 1,
    };
    let mut flier = creature(pt, 1, Color::White);
    flier.abilities.insert(Ability::Keyword(Keyword::Flying));
    let walker = creature(pt, 1, Color::White);
    let with = Filter(vec![Pred::HasKeyword(Keyword::Flying)]);
    let without = Filter(vec![Pred::LacksKeyword(Keyword::Flying)]);
    assert!(with.matches_card(&flier) && !with.matches_card(&walker));
    assert!(without.matches_card(&walker) && !without.matches_card(&flier));
}

/// CR 205.1a, 205.4b: "becomes a 4/4 Ape creature" sets the card types
/// and the creature types; a legendary Forest Elf land creature is a
/// legendary Ape creature, its land type gone with the land type, and an
/// instant keeps its card type. Set as a land creature, the Forest stays;
/// as an Island land, the Island replaces it and the Elf goes.
#[test]
fn cr_205_1a_set_types_replace_the_old_and_their_subtypes_go_with_them() {
    let ape = || Op::SetTypes {
        types: set([CardType::Creature]),
        subtypes: set([Subtype::Creature("Ape".into())]),
    };
    let dryad = || {
        let mut c = chars(&[CardType::Land, CardType::Creature], 1, Some(pt(1, 1)));
        c.supertypes.insert(Supertype::Legendary);
        c.subtypes = set([
            Subtype::BasicLand(BasicLandType::Forest),
            Subtype::Creature("Elf".into()),
        ]);
        c
    };
    let mut c = dryad();
    ape().apply(&mut c, &dryad(), None);
    assert_eq!(c.types, set([CardType::Creature]));
    assert_eq!(c.supertypes, set([Supertype::Legendary]));
    assert_eq!(c.subtypes, set([Subtype::Creature("Ape".into())]));
    let mut c = dryad();
    Op::SetTypes {
        types: set([CardType::Land, CardType::Creature]),
        subtypes: set([Subtype::Creature("Ape".into())]),
    }
    .apply(&mut c, &dryad(), None);
    assert_eq!(
        c.subtypes,
        set([
            Subtype::BasicLand(BasicLandType::Forest),
            Subtype::Creature("Ape".into())
        ])
    );
    let mut c = dryad();
    Op::SetTypes {
        types: set([CardType::Land]),
        subtypes: set([Subtype::BasicLand(BasicLandType::Island)]),
    }
    .apply(&mut c, &dryad(), None);
    assert_eq!(c.subtypes, set([Subtype::BasicLand(BasicLandType::Island)]));
    let mut c = chars(&[CardType::Instant], 1, None);
    let printed = c.clone();
    ape().apply(&mut c, &printed, None);
    assert_eq!(c.types, set([CardType::Instant, CardType::Creature]));
    assert_eq!(ape().layer(), Layer::Type);
}

/// CR 109.3: Puppet Crafting's "Enchant artifact or non-Aura
/// enchantment", read off a card's own characteristics: each alternative
/// whole, so an enchantment that is an Aura matches neither, and a white
/// creature neither the artifact nor the enchantment.
#[test]
fn a_card_matches_any_of_several_whole_filters_or_none() {
    let pt = Pt {
        power: 1,
        toughness: 1,
    };
    let filter = Filter(vec![Pred::AnyOf(vec![
        Filter(vec![Pred::Is(Prop::Type(CardType::Artifact))]),
        Filter(vec![
            Pred::IsNot(Prop::Subtype(Subtype::Other("Aura".into()))),
            Pred::Is(Prop::Type(CardType::Enchantment)),
        ]),
    ])]);
    let artifact = chars(&[CardType::Artifact], 1, None);
    assert!(filter.matches_card(&artifact));
    assert!(filter.matches_card(&enchantment(2)));
    assert!(!filter.matches_card(&aura()));
    assert!(!filter.matches_card(&creature(pt, 1, Color::White)));
}
