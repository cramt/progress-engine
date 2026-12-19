//! A game of Magic, Commander or constructed, as a state machine that
//! stops at every decision (ADR-0043). The engine runs the turn-based and state-based actions
//! itself and stops when a player has to choose, returning a [`Decision`]
//! with the legal answers; [`Game::step`] takes one of them and runs on to
//! the next. A game replays from its seed and its answers.
//!
//! So far: mulligans, the turn's steps with priority, playing lands,
//! casting spells and paying their mana, mana abilities, activated
//! abilities on the stack (so far the fetchlands' search), the stack and
//! resolving permanent spells, commander tax, drawing, discarding to hand
//! size, and the state-based actions for life, an empty library, toughness
//! and a commander's return. No spell's effect runs yet, no trigger, and no
//! creature attacks.
//!
//! # Hidden cards
//!
//! A card can be hidden: the game holds it, in a library or a hand, but
//! no one has said what it is. A replayed log (`crate::replay`) is where
//! this comes from: the log shows a player's draw only when the card is
//! played, cast, discarded or revealed, so a library is that many hidden
//! cards. A hidden card is a [`CardEntry`] whose [`Face`] is `Hidden`, and
//! its text, its cost and what the engine runs of it live only in the
//! `Known` face, so a hidden card can't be played, cast, discarded or have
//! a characteristic read: there is nothing to read. It can be cast face
//! down, since a face-down spell is the same 2/2 whatever its card (CR
//! 708.2a), and it is then a card with morph whenever it is named. [`Game::reveal`] names
//! it, once, which is sound because nothing in the game could have told
//! the difference before; the cards a deck file builds are known from the
//! start, so a goldfish never has one.
//!
//! A hidden card can reach a graveyard too, where everyone would have seen
//! it but the log never says what it was: Fact or Fiction's five are
//! revealed and never printed, and a blind reveal (`Answer::Unsaid`) keeps
//! them hidden through the piles. While one is in a graveyard the game
//! refuses to go on (`refused_in_graveyard`): it could be a card whose
//! ability works there, and whatever reads a graveyard by what its cards
//! are would read it.
//!
//! Unless its caller presumes otherwise ([`Game::presume_graveyard_inert`]):
//! a replay may say a card no one named in a graveyard has no ability that
//! works there (CR 113.6), since the log would show one that did, and the
//! game goes on. The game keeps each card it took on that presumption
//! ([`Game::presumed`]), and naming one later as a card with such an
//! ability, or as one the engine can't run, is refused
//! ([`Unnameable::WorksInGraveyard`]). What reads a graveyard's cards by
//! what they are refuses while one is hidden: a count of them by name or
//! type, and a target there when no card it can see is one. A cost
//! exiling them counts a hidden one as one it may take, as a cost
//! discarding counts a hidden card in a hand.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use imbl::{OrdMap, OrdSet, Vector};
use vivisurgeons_insight::ast as i;

use crate::deck::{CardText, DeckCards, Oracle, Side, TwoFaced};
use crate::layers::characteristics;
use crate::lower::{
    self, Activated, CardFilter, Cards, DamageTo, Effect, End, Lowered, Obj, Program, Refusal,
    Slot, TargetSpec, TriggerEvent, Triggered, TurnStep, Who,
};
use crate::mana::{self as m, short};
pub use crate::mana::{Mana, ManaCost, ManaPool, Shard};
use crate::model::{
    self, Ability, CardType, Chars, Cmp, Color, Counter, Filter, Keyword, ObjectId, PlayerId, Pred,
    Prop, Seen, State, Subtype, Supertype, Timestamp, WardCost, YouControl,
};
use crate::vector::Keep;

/// CR 103.4.
pub const STARTING_LIFE: i32 = 20;
/// CR 103.4c, 903.7.
pub const COMMANDER_LIFE: i32 = 40;
/// CR 103.5, 402.2.
pub const HAND_SIZE: usize = 7;
/// CR 903.8.
pub const COMMANDER_TAX: u32 = 2;

/// A physical card, for the whole game: its text and its owner (CR 108.3).
/// The zones other than the battlefield hold cards; on the battlefield a
/// card is an object of `model::State`, a new one each time it arrives
/// (CR 400.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardId(pub u32);

#[derive(Clone)]
struct CardEntry {
    owner: PlayerId,
    /// A commander (CR 903.3): a designation of the card, not of an object.
    commander: bool,
    made: Made,
    face: Face,
    /// The copiable values a copy effect gave its permanent (CR 707.2),
    /// which are what it is in place of its face; set only while it is on
    /// the battlefield, or entering it as a copy (CR 707.5).
    copy: Option<CopyId>,
}

/// What an object of `Game::cards` is: a card, a token or a copy of a
/// card (CR 109.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Made {
    Card,
    /// A token, which exists only on the battlefield (CR 111.6, 111.7).
    Token,
    /// A copy of a card, which exists only on the stack and the
    /// battlefield (CR 704.5e), or in exile as a prepared permanent's copy
    /// of its prepare spell (CR 722.3c).
    CardCopy,
}

/// Copiable values a copy effect made, by their place in `Game::copies`:
/// kept for the whole game, so an ability of them on the stack is still
/// read after its permanent has left or copied something else (CR 113.7a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyId(u32);

/// The text an ability is printed on: a face of its card, which stays the
/// ability's when its permanent transforms (CR 701.27f), or the copiable
/// values a copy effect gave its permanent (CR 707.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Printed {
    Face(Side),
    Copy(CopyId),
}

/// What the game knows a card to be (the module's "Hidden cards"), and of
/// a card with two faces which is up.
#[derive(Clone)]
enum Face {
    Hidden,
    One(Arc<Known>),
    /// A card with two faces the engine plays (CR 709, 712, 715), each
    /// read as a card of its own, and which characteristics it has.
    Two(Arc<TwoFaces>, Up),
}

/// Which characteristics a card with two faces has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Up {
    /// The card's, in every zone but the stack and the battlefield: a
    /// double-faced or adventurer card's front's (CR 712.8a, 715.4), a
    /// split card's halves' together (CR 709.4).
    Card,
    /// The face cast or played (CR 709.3b, 712.8f, 715.3b), or turned up
    /// by transforming (CR 701.27a).
    Face(Side),
}

impl Face {
    /// What the game knows of a card's text.
    fn of(text: CardText) -> Face {
        match (text.face(Side::Front), text.face(Side::Back)) {
            (Some(front), Some(back)) => {
                let layout = text.layout().expect("two faces");
                let back = known(back);
                let front = match (&back.runs, layout) {
                    // A transforming card has only its front face's
                    // characteristics until its back is up (CR 712.8a,
                    // 712.8d). The engine turns the back up only by
                    // transforming it: it never casts one transformed
                    // (CR 712.11a: disturb is dormant, a Siege's "cast
                    // transformed" refused) nor puts one onto the
                    // battlefield transformed (CR 712.14a: no lowering of
                    // `Effect::Move` reads it). So a back the engine can't
                    // run is refused as it would transform (`transform`),
                    // not before.
                    // The loyalty a planeswalker face turned up has is
                    // read only from the face that enters (CR 306.5b),
                    // which no transforming card's path is tested for.
                    (Ok(runs), TwoFaced::Transforming)
                        if runs.lowered.chars.is(CardType::Planeswalker) =>
                    {
                        Arc::new(Known::refused(
                            front,
                            Unrunnable::new(
                                "its back face: Planeswalker",
                                "it transforms into a planeswalker, whose loyalty the \
                                 engine doesn't give a face turned up yet",
                            ),
                        ))
                    }
                    _ => known(front),
                };
                // A split card's halves together are no card the engine
                // casts: only a half is (CR 709.3).
                let card = match layout {
                    TwoFaced::Split => known(text.clone()),
                    _ => Arc::clone(&front),
                };
                Face::Two(
                    Arc::new(TwoFaces {
                        layout,
                        text,
                        card,
                        front,
                        back,
                    }),
                    Up::Card,
                )
            }
            _ => Face::One(known(text)),
        }
    }

    /// The face up, as what the engine makes of it; `None` while hidden.
    fn up(&self) -> Option<&Arc<Known>> {
        match self {
            Face::Hidden => None,
            Face::One(k) => Some(k),
            Face::Two(two, Up::Card) => Some(&two.card),
            Face::Two(two, Up::Face(side)) => Some(two.face(*side)),
        }
    }
}

/// A card with two faces: the card's text, and what the engine makes of
/// each face.
struct TwoFaces {
    layout: TwoFaced,
    text: CardText,
    /// What it is off the stack and the battlefield (`Up::Card`).
    card: Arc<Known>,
    front: Arc<Known>,
    back: Arc<Known>,
}

impl TwoFaces {
    fn face(&self, side: Side) -> &Arc<Known> {
        match side {
            Side::Front => &self.front,
            Side::Back => &self.back,
        }
    }
}

/// A card whose identity is known: its text, and what the engine makes of
/// it.
struct Known {
    text: CardText,
    /// Its printed characteristics, if the layers can read them, whether or
    /// not the game runs the rest of it: what a search matches.
    printed: Option<Chars>,
    runs: Result<Runnable, Unrunnable>,
    /// Its mana cost but the {X}s, which `x` counts.
    cost: Result<Option<ManaCost>, Unrunnable>,
    /// How many {X} its mana cost has, each the X announced as it is cast
    /// for that cost (CR 107.3a).
    x: u32,
    /// Its morph ability, read whether or not the game runs the rest: a
    /// face-down spell is the same 2/2 whatever its card (CR 702.37c).
    morph: Option<Morph>,
    /// An ability of it works from a graveyard (`lower::works_in_graveyard`).
    in_graveyard: bool,
    /// An ability of it says its card is exiled (`lower::works_in_exile`).
    in_exile: bool,
    /// An ability of it adds mana and isn't a mana ability the engine
    /// reads (`lower::adds_mana_otherwise`).
    adds_mana_otherwise: bool,
}

impl Known {
    /// Whether the text of a card the engine can't run says an ability of
    /// it triggers on or replaces its going to a graveyard (CR 113.6k,
    /// 614.1a). A text Insight can't take as a card may say anything.
    fn says_goes_to_graveyard(&self) -> bool {
        match self.text.as_card() {
            Ok(c) => lower::triggers_on_own_graveyard(&c),
            Err(_) => lower::says_goes_to_own_graveyard(&self.text.rules_text()),
        }
    }

    /// Whether an ability of it may work while it is in a graveyard
    /// without anyone casting or activating it (CR 113.6b, 113.6m): a
    /// static or triggered ability there, or any of a card the engine
    /// can't run, whose abilities it can't tell apart.
    fn may_work_in_graveyard(&self) -> bool {
        match &self.runs {
            Err(_) => true,
            Ok(r) => self.in_graveyard || r.triggered.iter().any(|(_, t)| t.from_graveyard()),
        }
    }
}

/// A card's morph ability (CR 702.37a).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Morph {
    /// Turned face up for this mana.
    Mana(ManaCost),
    /// A cost other than mana, which the engine never pays.
    Other,
}

/// What the engine makes of a card's text, read once per text: a game
/// learns the same cards over and over, and Insight's parse is the cost.
#[comemo::memoize]
fn known(text: CardText) -> Arc<Known> {
    Arc::new(Known::read(text))
}

impl Known {
    fn read(text: CardText) -> Known {
        let lowered = text
            .as_card()
            .map_err(|why| match &text.oracle {
                Oracle::Faces { layout, .. } => {
                    Unrunnable::new(format!("a multi-faced card ({layout})"), why)
                }
                _ => Unrunnable::new("a multi-faced card", why),
            })
            .and_then(|c| lower::card(&c).map_err(unlowered));
        // A card the engine can't run still has a type line, mana value and
        // colours, which is all a card outside the battlefield is matched
        // by: a multi-faced card of a layout not played yet by its front
        // face (CR 712.8a).
        let printed = match &lowered {
            Ok(l) => Some(l.chars.clone()),
            Err(_) => lower::printed(&text).ok(),
        };
        let morph = lowered.as_ref().ok().and_then(|l| {
            l.unread.iter().find_map(|a| match a {
                i::Ability::Keywords(ks) => ks.iter().find_map(morph_cost),
                _ => None,
            })
        });
        let morph = morph.map(|cost| cost.map_or(Morph::Other, Morph::Mana));
        let runs = lowered.and_then(runnable).and_then(|r| {
            // A token it creates must run too, or it couldn't enter.
            let refused = r
                .tokens()
                .find_map(|t| known(t.clone()).runs.as_ref().err().cloned());
            match refused {
                Some(why) => Err(Unrunnable::new(
                    format!("a token: {}", why.node),
                    format!("a token it creates: {why}"),
                )),
                None => Ok(r),
            }
        });
        let (cost, x) = match ManaCost::parse_x(&text.mana_cost) {
            Ok((cost, x)) => (Ok(cost), x),
            Err(why) => (Err(Unrunnable::new(why.clone(), why)), 0),
        };
        // CR 107.3a: an additional cost's X is announced with the rest,
        // which the engine does only for an {X} in the mana cost
        // (`x_or_targets`), so Harvest Pyre's isn't read.
        let runs = runs.and_then(|r| {
            let x_cards = r.additional.as_ref().is_some_and(|more| {
                more.cards
                    .as_ref()
                    .is_some_and(|c| c.count == lower::CardCount::X)
            });
            if x_cards && x == 0 {
                return Err(Unrunnable::new(
                    "an additional cost of X cards with no X in the mana cost",
                    "its additional cost moves X cards, and the game announces an X only for \
                     one in the mana cost",
                ));
            }
            Ok(r)
        });
        // A text that isn't a card's Insight can read is judged by its
        // words, never taken to work nowhere.
        let in_graveyard = match text.as_card() {
            Ok(c) => lower::works_in_graveyard(&c),
            Err(_) => lower::says_graveyard_zone(&text.rules_text()),
        };
        let in_exile = match text.as_card() {
            Ok(c) => lower::works_in_exile(&c),
            Err(_) => lower::says_exile_zone(&text.rules_text()),
        };
        let adds_mana_otherwise = match text.as_card() {
            Ok(c) => lower::adds_mana_otherwise(&c),
            Err(_) => lower::says_adds_mana(&text.rules_text()),
        };
        Known {
            text,
            printed,
            runs,
            cost,
            x,
            morph,
            in_graveyard,
            in_exile,
            adds_mana_otherwise,
        }
    }

    /// A card the engine refuses for a reason beyond its own text, its
    /// printed characteristics still read.
    fn refused(text: CardText, why: Unrunnable) -> Known {
        let read = known(text);
        Known {
            text: read.text.clone(),
            printed: read.printed.clone(),
            runs: Err(why.clone()),
            cost: read.cost.clone(),
            x: read.x,
            morph: read.morph.clone(),
            in_graveyard: read.in_graveyard,
            in_exile: read.in_exile,
            adds_mana_otherwise: read.adds_mana_otherwise,
        }
    }

    /// Whether a search for `filter` finds this card: Ok if it matches and,
    /// when it `enters` the battlefield, the engine can put it there; the
    /// refusal if it matches and the engine can't, and `Ok(false)` if it
    /// doesn't match. A card whose characteristics the layers can't read
    /// may match or not, so it is refused, never taken for one that
    /// doesn't.
    fn found_by(&self, filter: &CardFilter, enters: bool) -> Result<bool, Unrunnable> {
        let Some(printed) = &self.printed else {
            // `read` keeps the characteristics of every card it lowers.
            return Err(self
                .runs
                .as_ref()
                .err()
                .cloned()
                .expect("characteristics unread only for a card that doesn't run"));
        };
        if !filter.matches(printed) {
            return Ok(false);
        }
        if !enters {
            return Ok(true);
        }
        self.runs.as_ref().map(|_| true).map_err(Clone::clone)
    }
}

/// A static ability of a permanent's that says something of its
/// controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ForYou {
    /// "You have hexproof" (CR 702.11c).
    Hexproof,
    /// "You have shroud" (CR 702.18a).
    Shroud,
    /// "Skip your draw step" (CR 614.1b, 614.10).
    SkipDrawStep,
    /// "Prevent all damage that would be dealt to you" (CR 615.1a).
    PreventAllDamage,
    /// "You may spend mana as though it were mana of any color to cast
    /// planeswalker spells" (Oath of Nissa): how its controller may pay for
    /// a spell of this card type, not what the spell costs (CR 609.4b).
    SpendAsAnyColorToCast(CardType),
    /// Leyline of Hope's "If you would gain life, you gain that much life
    /// plus 1 instead" (CR 614.1a), never applied to a gain of 0 (CR
    /// 119.10).
    GainLifePlus(u32),
}

impl ForYou {
    fn read(parts: &[i::Static]) -> Option<ForYou> {
        let you = |r: &i::Recipient| matches!(r, i::Recipient::Player(i::Player::You));
        match parts {
            [i::Static::YouHave(ks)] => match ks.as_slice() {
                [k] if k.param.is_none() && k.name.eq_ignore_ascii_case("hexproof") => {
                    Some(ForYou::Hexproof)
                }
                [k] if k.param.is_none() && k.name.eq_ignore_ascii_case("shroud") => {
                    Some(ForYou::Shroud)
                }
                _ => None,
            },
            [i::Static::SkipStep(i::Step::DrawStep(i::Whose::Yours))] => Some(ForYou::SkipDrawStep),
            [i::Static::Replacement { event, instead }]
                if **event == i::Event::GainsLife(i::Player::You) =>
            {
                match instead.as_slice() {
                    [i::Effect::GainLife {
                        who: i::Player::You,
                        n: i::Amount::Plus(that, k),
                    }] if **that == i::Amount::ThatMany => Some(ForYou::GainLifePlus(*k)),
                    _ => None,
                }
            }
            [i::Static::PreventDamage {
                combat_only: false,
                to: Some(to),
                by: None,
            }] if matches!(to.as_slice(), [r] if you(r)) => Some(ForYou::PreventAllDamage),
            [i::Static::SpendAsAnyColor { mana: None, uses }] => match uses.as_slice() {
                [i::SpendUse::Cast(o)]
                    if o.quant == i::Quant::Plural
                        && o.filter.kind == Some(i::Noun::Spell)
                        && o.filter.posts.is_empty()
                        && o.filter.or.is_none() =>
                {
                    match o.filter.alts.as_slice() {
                        [alt] => match alt.as_slice() {
                            [i::Adj::Type(t)] => {
                                lower::card_type(t).map(ForYou::SpendAsAnyColorToCast)
                            }
                            _ => None,
                        },
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }
}

/// An action a card in an opening hand allows (CR 103.6).
#[derive(Clone, Debug)]
enum Opening {
    /// "If this card is in your opening hand, you may begin the game with
    /// it on the battlefield" (CR 103.6a).
    Begins,
    /// "You may reveal this card from your opening hand. If you do, at the
    /// beginning of the first upkeep, …": the delayed trigger's
    /// instructions (CR 103.6b).
    Reveals(Program),
}

/// What the game can run of a card: its lowered characteristics and, of
/// the abilities the layers carry unread, the ones this engine runs, by
/// their index (`model::Ability::Unread`).
struct Runnable {
    lowered: Lowered,
    mana: BTreeMap<u16, m::ManaAbility>,
    /// The mana abilities its statics grant other objects, by
    /// `Ability::Granted`'s index: every one it grants is one, or the card
    /// is refused.
    granted_mana: BTreeMap<u16, m::ManaAbility>,
    /// Its other activated abilities (CR 602): the ones the engine runs,
    /// and why it can't run the rest, which are never offered.
    activated: BTreeMap<u16, Result<Activated, Unrunnable>>,
    enters: BTreeMap<u16, Enters>,
    /// Its triggered abilities (CR 603), all of which the engine runs: a
    /// card with one it can't is refused.
    triggered: BTreeMap<u16, Triggered>,
    /// An instant's or sorcery's instructions (CR 113.3a).
    spell: Option<SpellText>,
    flash: bool,
    /// "This spell can't be countered", which works on the stack (CR
    /// 113.6g).
    uncounterable: bool,
    /// What it lets its owner do from their opening hand (CR 103.6).
    opening: Option<Opening>,
    /// Cycling (CR 702.29a), by its index, and its cost and instruction.
    cycling: Option<(u16, Activated)>,
    /// Embalm or eternalize (CR 702.128a, 702.129a), by its index: its
    /// mana cost and its token copy, activated from its owner's graveyard
    /// as a sorcery with the card exiled as part of the cost.
    graveyard_copy: Option<(u16, Activated)>,
    /// Activated abilities that function only in its owner's graveyard
    /// (CR 113.6m), by index: offered there, never on the battlefield.
    graveyard_abilities: BTreeMap<u16, Activated>,
    /// Suspend (CR 702.62a): its time counters, cost and triggered
    /// abilities.
    suspend: Option<lower::Suspend>,
    /// Plot's cost, exiling the card from hand as a plotted card (CR
    /// 702.170a).
    plot: Option<ManaCost>,
    /// What its statics say of its controller ("you have hexproof", "skip
    /// your draw step"), by the ability's index, so each works only while
    /// the permanent has it.
    for_you: BTreeMap<u16, ForYou>,
    /// Statics that change what spells cost (CR 601.2f), by index, so
    /// each works only while the permanent has it.
    cost_changes: BTreeMap<u16, lower::CostChange>,
    /// Its changes to its own cost as a spell (CR 113.6d).
    own_cost_changes: BTreeMap<u16, lower::OwnCostChange>,
    /// Statics that restrict attacking its controller or make it cost
    /// (CR 508.1c, 508.1h), by index, so each works only while the
    /// permanent has it.
    attack_rules: BTreeMap<u16, lower::AttackRule>,
    /// Statics that keep the permanent itself from attacking or blocking
    /// (CR 508.1c, 509.1b), by index.
    combat_rules: BTreeMap<u16, lower::CombatRule>,
    /// Statics restricting how the permanent itself may be blocked (CR
    /// 509.1b), by index.
    evasions: BTreeMap<u16, lower::Evasion>,
    /// Statics saying what the permanent itself may block (CR 509.1b):
    /// only attackers the filter matches, by index.
    blocks_only: BTreeMap<u16, Filter>,
    /// The indices of its "attacks each combat if able" (CR 508.1d).
    must_attack: BTreeSet<u16>,
    /// The indices of its "doesn't untap during your untap step" (CR
    /// 502.3).
    doesnt_untap: BTreeSet<u16>,
    /// The indices of its "Activated abilities of sources with the chosen
    /// name can't be activated unless they're mana abilities" (CR 602.5).
    bans_named: BTreeSet<u16>,
    /// "Creatures your opponents control enter tapped" (CR 614.1d): what
    /// enters tapped while the permanent has it, by index.
    taps_entering: BTreeMap<u16, Filter>,
    /// The indices of its "You may exert this creature as it attacks"
    /// (CR 701.43d), whose "When you do" is in `triggered` by the same
    /// index.
    exerts: BTreeSet<u16>,
    /// The costs it may be cast for rather than its mana cost, and from
    /// where (CR 118.9): flashback, Fireblast's sacrifice. By the index of
    /// the ability that allows it.
    alternatives: BTreeMap<u16, lower::Alternative>,
    /// Its own permission to be cast from its owner's graveyard for its
    /// mana cost (CR 601.3, 113.6f), by index.
    from_graveyard: BTreeMap<u16, lower::FromGraveyard>,
    /// Kicker's cost, the additional cost it may be cast with (CR 702.33a).
    kicker: Option<ManaCost>,
    /// Buyback's cost, mana and the rest, the additional cost it may be
    /// cast with to return to its owner's hand as it resolves (CR
    /// 702.27a).
    buyback: Option<(ManaCost, lower::OtherCosts)>,
    /// Gift's additional cost, an opponent its caster may choose (CR
    /// 702.174a): only "gift a card", on an instant or sorcery.
    gift: bool,
    /// Ascend on a permanent (CR 702.131b): its controller gets the city's
    /// blessing once they control ten or more permanents. Its place among
    /// the unread abilities, which an effect may remove (CR 613.1f).
    ascend: Option<u16>,
    /// "As an additional cost to cast this spell, sacrifice a land": paid
    /// whichever way it is cast (CR 601.2f, 118.9d), but face down, when
    /// it has no text (CR 702.37c).
    additional: Option<lower::OtherCosts>,
    /// An Aura's enchant ability: what it targets as a spell and may
    /// enchant (CR 303.4a, 702.5a), read from its controller.
    enchant: Option<Filter>,
    /// Its triggered mana abilities (CR 605.1b), by index.
    mana_triggers: BTreeMap<u16, lower::ManaTrigger>,
    /// "You may play an additional land on each of your turns" (CR
    /// 305.2a), by index: how many more.
    extra_lands: BTreeMap<u16, u32>,
    /// "Once during each of your turns, you may cast a permanent spell …
    /// from your graveyard" (CR 601.3), by index.
    graveyard_casts: BTreeMap<u16, lower::GraveyardCasts>,
    /// Its grants of escape to cards in its controller's graveyard (CR
    /// 613.1f, 702.138a: Underworld Breach), by index.
    grants_escape: BTreeMap<u16, lower::GrantsEscape>,
    /// "Creature cards in graveyards can't enter the battlefield",
    /// "Players can't cast spells from graveyards" (CR 101.2), by index.
    graveyard_locks: BTreeMap<u16, lower::GraveyardLock>,
    /// The abilities it carries that nothing offers to activate yet.
    dormant: Vec<String>,
}

impl Runnable {
    /// The tokens its instructions create, as their text.
    fn tokens(&self) -> impl Iterator<Item = &CardText> {
        fn walk<'a>(effects: &'a [Effect], out: &mut Vec<&'a CardText>) {
            for e in effects {
                if let Effect::Create { token, .. } = e {
                    out.push(token);
                }
                if let Some(inner) = e.inner() {
                    walk(inner, out);
                }
            }
        }
        let mut out = Vec::new();
        for p in self.spell.iter().flat_map(SpellText::programs) {
            walk(&p.effects, &mut out);
        }
        for p in self.triggered.values().flat_map(lower::Triggered::programs) {
            walk(&p.effects, &mut out);
        }
        for p in self
            .activated
            .values()
            .flatten()
            .flat_map(lower::Activated::programs)
        {
            walk(&p.effects, &mut out);
        }
        for a in self.graveyard_abilities.values() {
            walk(&a.program.effects, &mut out);
        }
        out.into_iter()
    }
}

/// The modes chosen for a modal spell (CR 700.2a), by their indexes in
/// its text, each at most once (CR 700.2d); none for a spell that isn't
/// modal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Modes(u16);

impl Modes {
    /// The modes of these indexes; `None` past the 16th or for one given
    /// twice.
    pub fn of(modes: impl IntoIterator<Item = u8>) -> Option<Modes> {
        modes
            .into_iter()
            .try_fold(0u16, |bits, k| {
                let bit = 1u16.checked_shl(u32::from(k))?;
                (bits & bit == 0).then_some(bits | bit)
            })
            .map(Modes)
    }

    /// Their indexes, in the order written.
    pub fn iter(self) -> impl Iterator<Item = u8> {
        (0..16u8).filter(move |k| self.0 & (1 << k) != 0)
    }
}

impl fmt::Display for Modes {
    /// "mode 2", "modes 1 and 3", counted from 1 as the text's bullets.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let all: Vec<String> = self.iter().map(|k| (k + 1).to_string()).collect();
        match all.as_slice() {
            [one] => write!(f, "mode {one}"),
            [init @ .., last] => write!(f, "modes {} and {last}", init.join(", ")),
            [] => f.write_str("no mode"),
        }
    }
}

/// An instant's or sorcery's instructions (CR 113.3a).
#[derive(Clone, Debug)]
enum SpellText {
    /// Its paragraphs in order.
    One(Program),
    /// "Choose one —", "Choose two —" (CR 700.2): each choice of modes and
    /// their instructions, or why the engine can't run them, refused if it
    /// is chosen.
    Modes(Vec<(Modes, Result<Program, Unrunnable>)>),
}

impl SpellText {
    /// The instructions the modes chosen follow; a spell that isn't modal
    /// has the one.
    fn program(&self, modes: Modes) -> Option<&Program> {
        match self {
            SpellText::One(p) => Some(p),
            SpellText::Modes(m) => m.iter().find(|(k, _)| *k == modes)?.1.as_ref().ok(),
        }
    }

    /// Every instruction list it could follow.
    fn programs(&self) -> impl Iterator<Item = &Program> {
        let (one, modes) = match self {
            SpellText::One(p) => (Some(p), &[][..]),
            SpellText::Modes(m) => (None, m.as_slice()),
        };
        one.into_iter()
            .chain(modes.iter().filter_map(|(_, p)| p.as_ref().ok()))
    }
}

/// What a permanent's controller chose for it as it entered (CR 614.12a).
enum Chosen {
    Type(Subtype),
    Name(Box<str>),
}

/// A replacement effect on how its own permanent enters (CR 614.1c–d).
#[derive(PartialEq)]
enum Enters {
    /// "This land enters tapped."
    Tapped,
    /// "This land enters tapped unless you control a legendary green
    /// creature", "… two or fewer other lands", "… a Mountain or a Plains".
    TappedUnless(YouControl),
    /// "If you control two or more other lands, this land enters tapped."
    TappedIf(YouControl),
    /// "As this land enters, you may pay 2 life. If you don't, it enters
    /// tapped."
    TappedUnlessPaysLife(u32),
    /// Fortified Village's "As this land enters, you may reveal a Forest
    /// or Plains card from your hand. If you don't, this land enters
    /// tapped": the cards it may reveal.
    TappedUnlessReveals(CardFilter),
    /// Mox Diamond's "If this artifact would enter, you may discard a
    /// land card instead. If you do, put this artifact onto the
    /// battlefield. If you don't, put it into its owner's graveyard."
    DiscardOrGraveyard(CardFilter),
    /// "This land enters with three mining counters on it" (CR 614.1c,
    /// 122.6).
    WithCounters(Counter, u32),
    /// Diregraf Colossus's "This creature enters with a +1/+1 counter on
    /// it for each Zombie card in your graveyard": one for each card in
    /// its controller's graveyard of that name, if one is given, that the
    /// filter matches, counted as it enters (CR 614.1c, 122.6).
    WithCountersPerCard {
        counter: Counter,
        named: Option<String>,
        filter: CardFilter,
    },
    /// "As this enchantment enters, choose a creature type" (CR 614.12a).
    ChooseCreatureType,
    /// Pithing Needle's "As this artifact enters, choose a card name" (CR
    /// 614.12a, 201.4).
    ChooseName,
    /// Vesuva's "You may have this land enter tapped as a copy of any land
    /// on the battlefield" (CR 614.1c, 707.5).
    AsCopy(AsCopy),
    /// "This creature enters prepared." (CR 722.3a).
    Prepared,
}

/// "You may have this land enter tapped as a copy of any land on the
/// battlefield": what it may copy and how it enters if it does.
#[derive(PartialEq)]
struct AsCopy {
    /// "You may have": whether its controller may have it not copy.
    may: bool,
    /// "Enter tapped as a copy": tapped only if it copies.
    tapped: bool,
    of: Filter,
    except: Vec<lower::Except>,
}

/// How a card would enter, by its own replacement effects (CR 614.12):
/// whether one has it enter tapped, and the choices one asks of its
/// controller before it enters (CR 614.12a).
#[derive(Default)]
struct HowEnters {
    tapped: bool,
    /// "You may pay 2 life. If you don't, it enters tapped."
    pays: Option<u32>,
    /// "You may discard a land card instead."
    discard: Option<CardFilter>,
    /// "You may reveal a Forest or Plains card from your hand. If you
    /// don't, this land enters tapped."
    reveals: Option<CardFilter>,
}

impl HowEnters {
    /// Whether entering asks its controller a choice.
    fn chooses(&self) -> bool {
        self.pays.is_some() || self.discard.is_some() || self.reveals.is_some()
    }
}

/// Why the engine refuses a card: the node of Insight's tree (or the rule)
/// it can't run yet, and the whole reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unrunnable {
    pub node: String,
    pub why: String,
}

impl fmt::Display for Unrunnable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl Unrunnable {
    fn new(node: impl Into<String>, why: impl Into<String>) -> Unrunnable {
        Unrunnable {
            node: node.into(),
            why: why.into(),
        }
    }
}

/// A turn's steps, and the main phases, which have none (CR 500.1). With
/// no attackers the declare blockers and combat damage steps are skipped
/// (CR 508.8), and the first-strike damage step happens only when an
/// attacking or blocking creature has first strike or double strike (CR
/// 510.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    Untap,
    Upkeep,
    Draw,
    PrecombatMain,
    BeginningOfCombat,
    DeclareAttackers,
    DeclareBlockers,
    FirstStrikeDamage,
    CombatDamage,
    EndOfCombat,
    PostcombatMain,
    End,
    Cleanup,
}

impl Step {
    pub fn is_main(self) -> bool {
        matches!(self, Step::PrecombatMain | Step::PostcombatMain)
    }

    /// The step after this one in the turn, or `None` after cleanup.
    fn next(self) -> Option<Step> {
        Some(match self {
            Step::Untap => Step::Upkeep,
            Step::Upkeep => Step::Draw,
            Step::Draw => Step::PrecombatMain,
            Step::PrecombatMain => Step::BeginningOfCombat,
            Step::BeginningOfCombat => Step::DeclareAttackers,
            Step::DeclareAttackers => Step::DeclareBlockers,
            Step::DeclareBlockers => Step::FirstStrikeDamage,
            Step::FirstStrikeDamage => Step::CombatDamage,
            Step::CombatDamage => Step::EndOfCombat,
            Step::EndOfCombat => Step::PostcombatMain,
            Step::PostcombatMain => Step::End,
            Step::End => Step::Cleanup,
            Step::Cleanup => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Player {
    life: i32,
    /// The life they began the game with (CR 103.4, 103.4c).
    starting_life: i32,
    /// The top is the front.
    library: Vector<CardId>,
    hand: Vector<CardId>,
    graveyard: Vector<CardId>,
    /// The mana in their pool that may pay for anything.
    pool: ManaPool,
    /// The mana in their pool that may be spent only as the ability that
    /// made it says, by what it may pay for (CR 106.6).
    held: BTreeMap<SpendKey, ManaPool>,
    lands_played: u32,
    /// CR 704.5b: drew from an empty library since state-based actions
    /// were last checked.
    drew_from_empty: bool,
    /// The turn number their most recent turn began on (CR 302.6).
    turn_began: Option<u32>,
    /// The turn number the turn before it began on: their last upkeep's,
    /// for echo (CR 702.30a).
    last_turn: Option<u32>,
    /// Whether they have lost life this turn (CR 119.3).
    lost_life: bool,
    /// Their poison counters (CR 122.1f).
    poison: u32,
    /// The life they have gained this turn, each gain as much as it was
    /// after what replaced it (CR 119.3, 614.1a).
    gained_life: u32,
    /// The city's blessing (CR 702.131c), kept for the rest of the game.
    citys_blessing: bool,
    /// The cards they drew this turn (CR 121.1), wherever they are now.
    drawn: Vector<CardId>,
    /// Their commanders' colour identity (CR 903.4), or `None` with no
    /// commander (CR 903.4f).
    identity: Option<Vec<Color>>,
    /// Mulligans taken (CR 103.5).
    mulligans: u32,
    /// Declared they keep, so takes no more mulligans (CR 103.5).
    kept: bool,
    left: bool,
    /// Their companion while it is still outside the game: put into their
    /// hand, it is no longer one, and the special action is taken once a
    /// game (CR 116.2g, 702.139c).
    companion: Option<CardId>,
}

impl Player {
    pub fn life(&self) -> i32 {
        self.life
    }
    pub fn poison(&self) -> u32 {
        self.poison
    }
    pub fn library(&self) -> &Vector<CardId> {
        &self.library
    }
    pub fn hand(&self) -> &Vector<CardId> {
        &self.hand
    }
    /// Their companion, outside the game until they put it into their
    /// hand (CR 702.139a).
    pub fn companion(&self) -> Option<CardId> {
        self.companion
    }
    pub fn graveyard(&self) -> &Vector<CardId> {
        &self.graveyard
    }
    pub fn pool(&self) -> &ManaPool {
        &self.pool
    }
    /// The mana in their pool that may be spent only on some things (CR
    /// 106.6), of every kind together.
    pub fn held(&self) -> ManaPool {
        let mut out = ManaPool::default();
        for pool in self.held.values() {
            out.add_all(pool);
        }
        out
    }
    pub fn lands_played(&self) -> u32 {
        self.lands_played
    }
    pub fn mulligans(&self) -> u32 {
        self.mulligans
    }
    /// Lost, and so left the game (CR 104.3, 800.4a).
    pub fn has_left(&self) -> bool {
        self.left
    }
}

/// A permanent's status (CR 110.5) and since when it has been there; what
/// it is comes from the layers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permanent {
    pub card: CardId,
    pub tapped: bool,
    /// The turn it came under its controller's control (CR 302.6).
    pub since: u32,
    /// The turn it entered the battlefield, which a change of control
    /// leaves alone: it is the same object (CR 400.7).
    pub entered: u32,
    /// Damage marked on it this turn (CR 120.3e), and whether a source
    /// with deathtouch dealt any (CR 704.5h).
    pub damage: u32,
    pub deathtouched: bool,
    /// Face down (CR 708.2): its card may be hidden, and nothing of it but
    /// a 2/2 creature with no name is seen until it is turned face up.
    pub face_down: bool,
    /// A battle's protector (CR 310.9), chosen as it entered.
    pub protector: Option<PlayerId>,
    /// The card name chosen as it entered (CR 614.12a, 201.4), which its
    /// abilities' "the chosen name" means.
    pub named: Option<Box<str>>,
}

/// What a target is (CR 115.1): a player, or a permanent, which is a new
/// object each time it enters (CR 400.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    Player(PlayerId),
    Object(ObjectId),
    /// A spell on the stack, by its card.
    Spell(CardId),
    /// An activated or triggered ability on the stack (CR 113.1b-c), by
    /// its `seq`: an object of its own, not its source (CR 113.7a).
    Ability(u32),
    /// A card in a graveyard.
    Card(CardId),
    /// No target, for a slot of "up to one" (CR 115.6).
    Nothing,
}

/// What can be on the stack (CR 405.1): spells, activated abilities other
/// than mana abilities, and triggered abilities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StackObject {
    /// A card on the stack (CR 112.1), controlled by who cast it (CR
    /// 601.2a), with the targets chosen as it was cast (CR 601.2c), by
    /// slot.
    Spell {
        card: CardId,
        controller: PlayerId,
        targets: Vec<Target>,
        /// How it was cast: for its mana cost, or an alternative cost
        /// (CR 601.2b).
        via: Via,
        /// Its kicker was paid (CR 702.33d).
        kicked: bool,
        /// The opponent its gift was promised to (CR 702.174k).
        gift: Option<PlayerId>,
        /// Mana of any type may be spent to cast it (CR 118.14).
        any_type: bool,
        /// It was put on the stack from a graveyard (CR 601.2a).
        from_graveyard: bool,
        /// The modes chosen of a modal spell (CR 700.2a); none for one
        /// that isn't.
        mode: Modes,
        /// Its X, set as it was cast (CR 107.3a): Blazing Shoal's, the
        /// mana value of the card it exiled. `None` with no X set.
        x: Option<u32>,
    },
    /// A triggered ability (CR 603.3): the card whose ability it is, by
    /// its index among that card's unread abilities, the permanent it
    /// triggered from (CR 113.7a), and the targets chosen as it was put on
    /// the stack (CR 603.3d). `seq` counts the abilities put on the stack
    /// this game, so each is told apart.
    Trigger {
        source: CardId,
        /// The permanent it triggered from; none for a delayed trigger.
        object: Option<ObjectId>,
        ability: TriggerOf,
        controller: PlayerId,
        targets: Vec<Target>,
        /// The object its event names, exalted's attacking creature.
        triggering: Option<ObjectId>,
        /// The amount its event names.
        amount: Option<u32>,
        /// The player its event names: a spell's caster.
        player: Option<EventPlayer>,
        /// As `Pending::exiled`.
        exiled: Option<Timestamp>,
        seq: u32,
    },
    /// An activated ability (CR 602.2a): the card whose ability it is, by
    /// its index among that card's unread abilities, and who activated
    /// it. It exists independently of its source (CR 113.7a), so a source
    /// sacrificed to pay for it changes nothing.
    Ability {
        source: CardId,
        /// The permanent it was activated from, "this artifact", or none
        /// for one activated from a hand (cycling, CR 702.29a).
        object: Option<ObjectId>,
        /// The text the ability is printed on (CR 701.27f, 113.7a).
        printed: Printed,
        ability: u16,
        controller: PlayerId,
        /// Chosen as it was activated (CR 602.2b, 601.2c), by slot.
        targets: Vec<Target>,
        /// The X announced for an {X} in its activation cost, its own
        /// whatever X another activation of it had (CR 107.3a, 107.3k);
        /// `None` with no {X} in its cost.
        x: Option<u32>,
        /// A modal one's mode, by its index among its bullets, announced
        /// as it was activated (CR 602.2b, 601.2b, 700.2a); `None` for one
        /// that isn't modal, or before its mode is announced.
        mode: Option<u8>,
        /// As a trigger's: which ability on the stack this is.
        seq: u32,
    },
}

/// How a spell was cast (CR 601.2b, 601.2f): for its mana cost, from a
/// hand or the command zone, or for one of its card's alternative costs
/// (CR 118.9), by the index of the ability that allows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Via {
    ManaCost,
    Alternative(u16),
    /// Without paying its mana cost, as its suspend's last time counter
    /// was removed (CR 702.62a).
    Suspend,
    /// Without paying its mana cost, from exile as a plotted card (CR
    /// 702.170d).
    Plotted,
    /// Without paying its mana cost, from a hand, as an instruction
    /// resolves (CR 608.2g, 118.9: Electrodominance).
    WithoutPaying,
    /// Face down for {3} by its morph ability, a 2/2 with no text, name,
    /// subtypes or mana cost (CR 702.37c, 708.4).
    FaceDown,
    /// From a graveyard by the escape a permanent's ability grants it, the
    /// card that permanent is and the ability's index: its own mana cost
    /// and the grant's other costs (CR 702.138a).
    Escape(CardId, u16),
}

/// A permission to play a card from exile (CR 611.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MayPlay {
    player: PlayerId,
    /// The turn it was given in.
    given: u32,
    /// Whether a land among them may be played (CR 305.2a), or the
    /// permission is only to cast (CR 116.2a, 601.3).
    lands: bool,
    until: lower::ExiledFor,
    /// "Mana of any type can be spent to cast it" (CR 118.14, 609.4b).
    any_type: bool,
}

/// Whose instructions are resolving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Instructions {
    Spell {
        card: CardId,
        via: Via,
        kicked: bool,
        gift: Option<PlayerId>,
        from_graveyard: bool,
        mode: Modes,
        x: Option<u32>,
    },
    /// An activated ability, of the text it is printed on, the X
    /// announced for an {X} in its cost (CR 107.3a), and a modal one's
    /// mode (CR 700.2a).
    Activated(CardId, Printed, u16, Option<u32>, Option<u8>),
    Triggered(CardId, TriggerOf),
}

/// Which triggered ability: one a card prints, by the face it is printed
/// on and its index among that face's unread abilities, or a delayed one
/// a resolving spell or ability created (CR 603.7a), by its place in
/// `Game::delayed`. The face stays the one it triggered from when the
/// permanent transforms (CR 701.27f).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TriggerOf {
    Printed(Printed, u16),
    /// A modal one a card prints, as `Printed`, with the mode its
    /// controller chose as it was put on the stack, by its index among
    /// the bullets (CR 603.3c, 700.2b). A modal ability is `Printed` only
    /// while it waits to go on the stack.
    Moded(Printed, u16, u8),
    Delayed(u32),
    /// A suspended card's in exile (CR 702.62a): `false` its upkeep's
    /// "remove a time counter", `true` "when the last is removed".
    Suspend(bool),
    /// Ward's (CR 702.21a), its instructions `Game::wards`' at this
    /// place: the permanent's, made as it became a target.
    Ward(u32),
}

impl TriggerOf {
    /// The face it is printed on and its index among that face's unread
    /// abilities, whatever mode it has; `None` for one no card prints.
    fn printed(self) -> Option<(Printed, u16)> {
        match self {
            TriggerOf::Printed(p, n) | TriggerOf::Moded(p, n, _) => Some((p, n)),
            TriggerOf::Delayed(_) | TriggerOf::Suspend(_) | TriggerOf::Ward(_) => None,
        }
    }
}

/// A delayed triggered ability (CR 603.7a): whose, and what it waits for,
/// its instructions those of the effect that created it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Delayed {
    source: CardId,
    controller: PlayerId,
    step: TurnStep,
    /// The turn it was created in: it waits for a later one's step,
    /// unless `next`.
    created: u32,
    /// It waits for the next such step to begin, this turn's if it hasn't
    /// yet (CR 513.2).
    next: bool,
    program: Program,
    /// The objects the instruction that created it had made, which its
    /// own name (CR 603.7c).
    objects: OrdMap<Slot, Vec<ObjectId>>,
    /// The permanent whose ability created it, "this creature": that
    /// object, which does nothing once it has left (CR 603.7c, 400.7).
    object: Option<ObjectId>,
    /// It triggers once (CR 603.7c).
    fired: bool,
}

impl Instructions {
    /// The card whose spell or ability it is.
    fn card(self) -> CardId {
        match self {
            Instructions::Spell { card: c, .. }
            | Instructions::Activated(c, ..)
            | Instructions::Triggered(c, _) => c,
        }
    }

    /// The X a cost set for it (CR 107.3a); a triggered ability has none.
    fn x(self) -> TargetX {
        match self {
            Instructions::Spell { x, .. } | Instructions::Activated(.., x, _) => TargetX::Set(x),
            Instructions::Triggered(..) => TargetX::Set(None),
        }
    }
}

/// Where a spell's or ability's resolution stands when it stops for a
/// choice: whose instructions, its targets, and the instruction after the
/// one being followed (CR 608.2c).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Resuming {
    what: Instructions,
    controller: PlayerId,
    /// The permanent whose ability it is, "this creature".
    object: Option<ObjectId>,
    /// Each target slot's target, or `None` if it is illegal now: an
    /// instruction won't act on an illegal target (CR 608.2b).
    targets: Vec<Option<Target>>,
    /// The object the trigger event named.
    triggering: Option<ObjectId>,
    /// The amount the trigger event named, "that much".
    amount: Option<u32>,
    /// The player the trigger event named, "that player".
    player: Option<PlayerId>,
    /// The instruction to follow next: its index in the program's list,
    /// then in the list of each "may" being followed inside it.
    next: Vec<usize>,
    /// The cards its instructions have found, by the slot each binds
    /// (`lower::Slot`).
    found: OrdMap<Slot, Vec<CardId>>,
    /// The permanents its instructions have made, by the slot each binds,
    /// or a delayed trigger's, those of the instruction that created it.
    objects: OrdMap<Slot, Vec<ObjectId>>,
    /// What each "if" of a card answered, by its place (`next`), which
    /// the "Otherwise" after it reads.
    held: OrdMap<Vec<usize>, bool>,
    /// The card name an instruction chose (CR 201.4), "that name". Boxed
    /// to keep `Resuming`, carried in several enums, small.
    name: Option<Box<str>>,
    /// What was paid that its instructions read, boxed to keep
    /// `Resuming` small.
    paid: Option<Box<Paid>>,
    /// A spell's own "Exile ~" was followed: it goes to exile as it
    /// finishes resolving, not to its owner's graveyard.
    exiles_itself: bool,
}

/// What a resolving spell or ability was paid with that its instructions
/// read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Paid {
    /// The X chosen and paid for a "you may pay {X}. If you do" (CR
    /// 107.3f), which the instructions after it read.
    x: Option<u32>,
    /// The one permanent an activated ability's cost sacrificed, "the
    /// sacrificed creature" (CR 602.2b, 601.2h), read as it last existed
    /// (CR 608.2h).
    sacrificed: Option<ObjectId>,
}

/// What tapping permanents for a cost is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterTap {
    /// A spell's cost, its sacrifices, cards and returns still to pay (CR
    /// 601.2h).
    Spell,
    /// An activated ability's cost, its sacrifices and returns still to
    /// pay (CR 602.2b).
    Ability,
}

/// What paying a sacrifice is part of.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AfterSacrifice {
    /// A spell's cost, its cards and returns still to pay (CR 601.2h).
    SpellRest,
    /// An activated ability's cost, the last of it (CR 602.2b).
    Ability,
    /// An instruction the spell or ability is following, which goes on
    /// after it (CR 608.2c, 701.21a).
    Resolving(Resuming),
}

/// What a return to hand is part of.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AfterReturn {
    /// A spell's cost, the last of it, so the spell becomes cast (CR
    /// 601.2h–i).
    Spell,
    /// An activated ability's cost, the last of it (CR 602.2b).
    Ability,
    /// An instruction the spell or ability is following, which goes on
    /// after it (CR 608.2c, 608.2d).
    Resolving(Resuming),
}

/// What comes after the cards a cost names are paid.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AfterCards {
    /// An activated ability's mana, `owed`.
    AbilityMana(Option<ManaCost>),
    /// The rest of a spell's cost, the mana already paid (CR 601.2h).
    SpellRest,
}

/// The player a trigger event names, "that player".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventPlayer {
    /// This player: a spell's caster, the player dealt damage, or the
    /// controller of a source no longer on the battlefield, as it last
    /// existed (CR 608.2h).
    Is(PlayerId),
    /// Whoever controls this permanent as the ability resolves, or
    /// controlled it as it last existed if it has left (CR 608.2h): "that
    /// source's controller".
    ControllerOf(ObjectId),
}

/// A triggered ability that has triggered and waits to be put on the stack
/// the next time a player would receive priority (CR 603.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub source: CardId,
    pub object: Option<ObjectId>,
    pub ability: TriggerOf,
    pub controller: PlayerId,
    /// The object its event names, exalted's attacking creature.
    pub triggering: Option<ObjectId>,
    /// The amount its event names: the damage dealt, or the mana value
    /// of the spell cast.
    pub amount: Option<u32>,
    /// The player its event names, the caster of a spell.
    pub player: Option<EventPlayer>,
    /// Its controller has put it in order among their others (CR 603.3b).
    ordered: bool,
    /// The card in exile it triggered from, by the timestamp it got
    /// entering exile: once it has left, the card is a new object there
    /// (CR 400.7), and "if this card is exiled" no longer holds.
    exiled: Option<Timestamp>,
}

/// What a mana cost being paid is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paying {
    /// A spell, from the command zone or not (CR 601.2g–h).
    Spell { from_command: bool },
    /// An activated ability of the card's (CR 602.2b).
    Ability,
    /// The morph cost of this face-down permanent, turning it face up, a
    /// special action (CR 702.37e, 116.2b).
    FaceUp(ObjectId),
    /// Suspend's cost, exiling the card with its time counters, a special
    /// action (CR 702.62a, 116.2f).
    Suspend,
    /// Plot's cost, exiling the card as a plotted card, a special action
    /// (CR 702.170a–b, 116.2k).
    Plot,
    /// {3}, putting the companion from outside the game into its owner's
    /// hand, a special action (CR 116.2g).
    Companion,
}

/// What happened that a triggered ability may be waiting for (CR 603.2).
enum Event {
    /// A permanent entered the battlefield (CR 603.6a).
    Entered(ObjectId),
    /// These creatures were declared as attackers (CR 508.3a).
    Attacked(Vec<ObjectId>),
    /// These attackers were exerted as they attacked (CR 701.43d).
    Exerted(Vec<ObjectId>),
    /// A player cast this spell (CR 601.2i).
    Cast { card: CardId, controller: PlayerId },
    /// These permanents were dealt this much damage, at once.
    Damaged(BTreeMap<ObjectId, u32>),
    /// One source, whose controller `by` names, dealt this permanent this
    /// much damage (CR 120.2).
    DamagedBy {
        object: ObjectId,
        by: EventPlayer,
        amount: u32,
    },
    /// This permanent dealt damage to this player, combat damage or not.
    DamagedPlayer {
        source: ObjectId,
        player: PlayerId,
        combat: bool,
    },
    /// This permanent dealt this much damage, to anything, at once.
    DealtBy { source: ObjectId, amount: u32 },
    /// This permanent was turned face up (CR 702.37e).
    TurnedFaceUp(ObjectId),
    /// A permanent transformed (CR 701.27a).
    Transformed(ObjectId),
    /// A player lost life, `amount` of it at once (CR 119.3).
    LostLife { player: PlayerId, amount: u32 },
    /// A source this player controls dealt damage to that player, a spell
    /// or a permanent (CR 120.3).
    PlayerDamaged {
        player: PlayerId,
        controller: PlayerId,
    },
    /// A step of the active player's turn began.
    Begins(TurnStep),
    /// This creature died: it is gone, as it last existed (CR 700.4).
    Died(ObjectId),
    /// This player drew a card (CR 121.2).
    Drew(PlayerId),
    /// This player discarded this card, to pay a cycling cost if `cycled`
    /// (CR 701.9a, 702.29a).
    Discarded {
        player: PlayerId,
        card: CardId,
        cycled: bool,
    },
    /// This permanent became tapped (CR 701.26a).
    BecameTapped(ObjectId),
    /// This permanent was tapped for mana, and the ability made mana (CR
    /// 106.12a).
    TappedForMana(ObjectId),
    /// This permanent became a target of a spell or ability (CR 115.1),
    /// a spell or not, whose controller this player is.
    BecameTarget {
        object: ObjectId,
        spell: bool,
        controller: PlayerId,
    },
    /// These creatures were declared as blockers, and these attackers
    /// became blocked (CR 509.1h, 509.1i).
    Blocked {
        blockers: Vec<ObjectId>,
        blocked: Vec<ObjectId>,
    },
    /// Every defending player has declared blockers, and these attacking
    /// creatures had none declared for them (CR 509.1h, 509.3g).
    Unblocked(Vec<ObjectId>),
}

/// "Prevent all combat damage that would be dealt to and dealt by this
/// creature this turn" (CR 615.1): the object, and which way; heroic's
/// "prevent all damage that would be dealt to it this turn", all damage
/// dealt to it, combat or not, when not `combat_only`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shield {
    of: ObjectId,
    to: bool,
    by: bool,
    combat_only: bool,
}

/// "The next time a red source of your choice would deal damage to you
/// this turn, prevent that damage" (CR 609.7a): the player it shields, the
/// source chosen, and what that source must still be when it would deal
/// the damage (CR 609.7b, 615.9). Used up by the damage it prevents.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NextShield {
    to: PlayerId,
    source: ObjectId,
    of: Filter,
}

/// Who would deal damage (CR 120.2, 120.2b): the permanent, as it is or
/// last existed, with no object for a spell; and its card, if one is
/// known.
#[derive(Clone, Copy, Debug)]
struct DealtFrom {
    object: Option<ObjectId>,
    card: Option<CardId>,
}

/// Damage a prevention effect stopped (CR 615.6): the card of the source
/// that would have dealt it, if one is known, what it would have been dealt
/// to, and how much.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prevented {
    pub source: Option<CardId>,
    pub to: Target,
    pub amount: u32,
}

/// The combat phase's state (CR 506): who attacks whom, who blocks what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Combat {
    /// Each attacking creature and the player it attacks (CR 508.1b).
    attackers: OrdMap<ObjectId, PlayerId>,
    /// Each blocking creature and the attacker it blocks (CR 509.1a).
    blockers: OrdMap<ObjectId, ObjectId>,
    /// The attackers blocked, which stay blocked when their blockers go
    /// (CR 509.1h).
    blocked: OrdSet<ObjectId>,
    /// The creatures that dealt first-strike damage (CR 510.4).
    struck: OrdSet<ObjectId>,
    /// Each creature declared as an attacker and the player it attacked,
    /// kept after it is removed from combat or leaves (CR 508.5).
    defended: OrdMap<ObjectId, PlayerId>,
    /// Requirements on blocking this combat (CR 509.1c): each blocker,
    /// and the attacker it blocks if able (provoke's, CR 702.39a).
    must_block: Vector<(ObjectId, ObjectId)>,
}

/// Combat damage assigned before it is dealt (CR 510.1–510.2): the source,
/// what it is dealt to, and how much.
type Assigned = Vec<(ObjectId, Target, u32)>;

/// The X a target "with mana value X" compares with (CR 107.3a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetX {
    /// Not announced yet: whether the spell or ability can be cast or
    /// activated at all, for any X (CR 601.2b comes before 601.2c).
    Unannounced,
    /// The one announced, or none, where no cost set one.
    Set(Option<u32>),
}

/// What targets are being chosen for (CR 601.2c, 603.3d).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Choosing {
    /// The spell on top of the stack, then its cost is paid.
    Spell { owed: ManaCost, from_command: bool },
    /// The activated ability on top of the stack, from `object`, then its
    /// mana cost, if it has one, is paid (CR 602.2b).
    Ability {
        object: ObjectId,
        cards: Option<lower::CardsPaid>,
        owed: Option<ManaCost>,
    },
    /// A triggered ability being put on the stack, then `then` gets
    /// priority.
    Trigger { pending: Pending, then: PlayerId },
}

/// What happens once a permanent has entered.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Then {
    /// This player gets priority (CR 117.3b, 117.3c).
    Priority(PlayerId),
    /// The resolving ability goes on.
    Resume(Resuming),
}

/// What a search found (CR 701.23).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// Nothing: a search for a card with a stated quality needn't find one
    /// (CR 701.23b).
    Nothing,
    /// A card of the library whose name is known.
    Card(CardId),
    /// A hidden card of the library, named as it is found: it was some
    /// card all along, and nothing in the game could tell which until now
    /// (`game`'s "Hidden cards"). It must match what was searched for.
    Hidden(CardId, Box<CardText>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// CR 104.2a.
    Won(PlayerId),
    /// CR 104.4a.
    Draw,
}

/// What the game is waiting on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Waiting {
    /// CR 103.5: `player` declares whether they take a mulligan; `taking`
    /// are those who declared one earlier this round.
    Mulligan {
        player: PlayerId,
        taking: Vec<PlayerId>,
    },
    /// CR 103.5: `player` took a mulligan and puts `count` cards of their
    /// new hand on the bottom; `then` are the others who took one this
    /// round, still to do so.
    Bottom {
        player: PlayerId,
        count: usize,
        then: Vec<PlayerId>,
    },
    /// CR 103.6: `player` takes the actions their opening hand's cards
    /// allow, the starting player first.
    OpeningHand {
        player: PlayerId,
    },
    /// `passes` players have passed in succession before this one (CR 117.4).
    Priority {
        player: PlayerId,
        passes: usize,
    },
    /// Casting `spell`, which is on the stack, with `owed` left to pay (CR
    /// 601.2g–h).
    Paying {
        player: PlayerId,
        spell: CardId,
        owed: ManaCost,
        paying: Paying,
    },
    /// CR 601.2b, 700.2a: `player` casting modal `card`, whose cost so far
    /// is `base`, chooses its mode.
    Mode {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 602.2b, 601.2b, 700.2a: `player` activating modal ability on
    /// top of the stack, of `card` from `object`, announces its mode, then
    /// its X and targets, then pays `cost`.
    AbilityMode {
        player: PlayerId,
        card: CardId,
        object: ObjectId,
        cost: lower::ActivationCost,
    },
    /// CR 603.3c, 700.2b: the controller of modal triggered ability
    /// `pending` announces its mode as it is put on the stack, then
    /// priority goes to `then`.
    TriggerMode {
        pending: Pending,
        then: PlayerId,
    },
    /// CR 601.2b, 107.3a: `player` casting `card` for its mana cost, so
    /// far `base`, announces the X for the `symbols` {X} in it; or for an
    /// alternative cost whose X counts only cards, `symbols` 0.
    SpellX {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
        symbols: u32,
    },
    /// CR 601.2b, 702.174a: `player` casting `card`, whose cost so far is
    /// `base`, announces whether they promise its gift, and to whom.
    Gift {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 601.2b: `player` casting `card`, whose cost so far is `base`,
    /// announces whether they pay its kicker.
    Kicker {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 601.2b, 702.27a: as `Kicker`, for its buyback.
    Buyback {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 601.2d: `player` casting `card` divides `n` damage among the
    /// targets chosen in `slots`, then pays `owed`.
    Divide {
        player: PlayerId,
        card: CardId,
        slots: Vec<usize>,
        n: u32,
        owed: ManaCost,
        from_command: bool,
    },
    /// CR 602.2b, 601.2b, 107.3a: `player` activating `card`'s ability
    /// from `object` announces the X for the `symbols` {X} in its cost,
    /// before its targets are chosen and `cards` and `owed` paid; for a
    /// "−X" loyalty cost, at most `at_most` (CR 606.6).
    AnnounceX {
        player: PlayerId,
        card: CardId,
        object: ObjectId,
        symbols: u32,
        at_most: Option<u32>,
        slots: Vec<TargetSpec>,
        cards: Option<lower::CardsPaid>,
        owed: Option<ManaCost>,
    },
    /// CR 702.29a, 602.2b, 107.3a: `player` cycling `card`, whose cycling
    /// cost has `symbols` {X}, announces X before `owed` is paid. The
    /// card is in the graveyard already and no permanent is the source, so
    /// there are no targets to choose (`AnnounceX`'s).
    CyclingX {
        player: PlayerId,
        card: CardId,
        symbols: u32,
        owed: Option<ManaCost>,
    },
    /// CR 514.1, or an instruction (CR 701.9a), which `then` goes on with,
    /// the cards discarded bound to its slot.
    Discard {
        player: PlayerId,
        count: usize,
        random: bool,
        then: Option<(Resuming, Slot)>,
    },
    /// `player` chooses targets for each of `slots` (CR 601.2c, 603.3d).
    Targets {
        player: PlayerId,
        card: CardId,
        slots: Vec<TargetSpec>,
        choosing: Choosing,
    },
    /// CR 603.3b: `player` puts these triggered abilities on the stack in
    /// the order they choose, then `then` gets priority.
    Order {
        player: PlayerId,
        pending: Vec<Pending>,
        then: PlayerId,
    },
    /// A resolving instruction has `chooser` choose a card `filter`
    /// matches from `whose` revealed hand, to be discarded or exiled.
    ChooseFromHand {
        chooser: PlayerId,
        whose: PlayerId,
        filter: CardFilter,
        may: bool,
        then: lower::HandChoice,
        resume: Resuming,
    },
    /// CR 701.22a.
    Scry {
        player: PlayerId,
        cards: Vec<CardId>,
        resume: Resuming,
    },
    /// Electrodominance's "you may cast a spell with mana value X or
    /// less from your hand without paying its mana cost": `player` chooses
    /// a card of their hand to cast, or none (CR 608.2g).
    CastFromHand {
        player: PlayerId,
        max: u32,
        resume: Resuming,
    },
    /// CR 608.2d, 603.5: `player` chooses whether to follow the "may"
    /// instruction `at` points to.
    May {
        player: PlayerId,
        at: Resuming,
    },
    /// Cards revealed from a library that no one had named: the game
    /// names them now (the module's "Hidden cards").
    Reveal {
        player: PlayerId,
        cards: Vec<CardId>,
        /// Looked at before, and revealed by an instruction of its own
        /// ("You may reveal that card").
        looked: bool,
        /// Nothing the instruction goes on to do reads what they are
        /// (`lower::Effect::RevealTop`'s `blind`).
        blind: bool,
        resume: Resuming,
    },
    /// CR 700.3: `player` separates `cards` into two piles, the first
    /// bound to `into`.
    SeparatePiles {
        player: PlayerId,
        cards: Vec<CardId>,
        into: Slot,
        resume: Resuming,
    },
    /// `player` chooses one of two piles of the cards bound to `from`,
    /// the first bound to `first`; the one chosen is bound to `into`.
    ChoosePile {
        player: PlayerId,
        piles: [Vec<CardId>; 2],
        into: Slot,
        resume: Resuming,
    },
    /// `player` chooses `n` of `cards`, bound to `into`.
    ChooseAmong {
        player: PlayerId,
        cards: Vec<CardId>,
        n: usize,
        into: Slot,
        resume: Resuming,
    },
    /// `player` chooses up to `up_to` of `cards` that `filter` matches,
    /// their mana values adding up to no more than `total_mana_value`,
    /// bound to `into`; `enters` if an instruction after puts them onto
    /// the battlefield. `hands` are the players who choose from their own
    /// hand after `player`, in APNAP order, their cards bound beside
    /// `player`'s (CR 101.4: Tempting Wurm's each opponent), each up to
    /// `hands_up_to` of them, or any number.
    ChooseMatching {
        player: PlayerId,
        cards: Vec<CardId>,
        up_to: u32,
        filter: CardFilter,
        total_mana_value: Option<u32>,
        enters: bool,
        reveals: bool,
        into: Slot,
        hands: Vec<PlayerId>,
        hands_up_to: Option<u32>,
        resume: Resuming,
    },
    /// `player` orders `cards` to put on top or bottom of a library.
    Arrange {
        player: PlayerId,
        cards: Vec<CardId>,
        top: bool,
        resume: Resuming,
    },
    /// `player` chooses a card of their hand `filter` matches to put onto
    /// the battlefield.
    PutFromHand {
        player: PlayerId,
        filter: CardFilter,
        tapped: bool,
        resume: Resuming,
    },
    /// "Each opponent exiles a card from their hand": the first of
    /// `choosers` chooses a card of their hand, the rest after them in
    /// APNAP order, and then the `chosen` are exiled at once (CR 101.4).
    ExileFromHand {
        choosers: Vec<PlayerId>,
        chosen: Vec<CardId>,
        resume: Resuming,
    },
    /// "Untap up to three lands": `player` chooses up to `n` of the tapped
    /// permanents `on` matches (CR 608.2d, 701.26b).
    UntapUpTo {
        player: PlayerId,
        n: u32,
        on: lower::On,
        resume: Resuming,
    },
    /// CR 508.1: the active player declares attackers.
    Attackers {
        player: PlayerId,
    },
    /// CR 509.1: `player` declares blockers; `rest` are the other
    /// defending players, still to.
    Blockers {
        player: PlayerId,
        rest: Vec<PlayerId>,
    },
    /// CR 510.1c, 702.19b: `source`'s controller divides its combat damage
    /// among `to`; `left` are the creatures still to assign theirs, and
    /// `assigned` what is assigned so far, in the first-strike step or not.
    Assign {
        player: PlayerId,
        source: ObjectId,
        to: Vec<Target>,
        left: Vec<ObjectId>,
        assigned: Assigned,
        first: bool,
    },
    /// CR 704.5j, before `then` gets priority.
    LegendRule {
        player: PlayerId,
        among: Vec<ObjectId>,
        then: PlayerId,
        passes: usize,
    },
    /// CR 903.9a, before `then` gets priority.
    ReturnCommander {
        owner: PlayerId,
        card: CardId,
        then: PlayerId,
        passes: usize,
    },
    /// CR 614.12a: `card` is about to enter under `player`'s control, who
    /// chooses a creature type for it first; then `then`.
    ChooseCreatureType {
        player: PlayerId,
        card: CardId,
        tapped: bool,
        then: Then,
    },
    /// CR 614.12a, 201.4: `card` is about to enter under `player`'s
    /// control, who chooses a card name for it first; then `then`.
    ChooseNameEntering {
        player: PlayerId,
        card: CardId,
        tapped: bool,
        then: Then,
    },
    /// CR 614.12a, 707.5: `card` is about to enter under `player`'s
    /// control, who chooses which of `of` it enters as a copy of, if any,
    /// before anything else of how it enters is read; then `then`.
    EnterAsCopy {
        player: PlayerId,
        card: CardId,
        of: Vec<ObjectId>,
        /// Whether it may enter as itself.
        may: bool,
        /// Whether it enters tapped whatever is chosen.
        tapped: bool,
        /// Whether it enters tapped if it copies.
        copy_tapped: bool,
        except: Vec<lower::Except>,
        then: Then,
    },
    /// CR 614.1c, 614.12a: `card` is about to enter under `player`'s
    /// control, who may pay `life` or have it enter tapped; then `then`.
    PayOrEnterTapped {
        player: PlayerId,
        card: CardId,
        life: u32,
        /// Whether it enters tapped all the same.
        tapped: bool,
        then: Then,
    },
    /// CR 614.1c, 614.12a: as `card` enters under `player`'s control,
    /// they may reveal a card of their hand `filter` matches; if they
    /// don't, it enters tapped. Then `then`.
    RevealOrEnterTapped {
        player: PlayerId,
        card: CardId,
        filter: CardFilter,
        /// Whether it enters tapped all the same.
        tapped: bool,
        then: Then,
    },
    /// CR 614.1a, 614.12: `card` would enter under `player`'s control,
    /// who may discard a card `filter` matches instead; it enters if they
    /// do and goes to its owner's graveyard if not.
    DiscardToEnter {
        player: PlayerId,
        card: CardId,
        filter: CardFilter,
        tapped: bool,
        then: Then,
    },
    /// A resolving ability has `player` search their library (CR 701.23a)
    /// for a card `filter` matches, bound to `into`.
    Search {
        player: PlayerId,
        filter: CardFilter,
        /// Whether what it finds is put onto the battlefield, so must be
        /// a card the engine runs.
        enters: bool,
        reveals: bool,
        into: Slot,
        resume: Resuming,
    },
    /// CR 601.2h: `player` sacrifices `count` permanents `filter`
    /// matches to pay for `spell`, the rest of its cost paid, or for the
    /// activated ability of `spell` on top of the stack, its mana paid
    /// (CR 602.2b).
    Sacrifice {
        player: PlayerId,
        spell: CardId,
        count: u32,
        filter: Filter,
        then: AfterSacrifice,
    },
    /// CR 601.2h, 602.2b: `player` taps `count` untapped permanents
    /// `filter` matches to pay for `spell`, the mana paid, or for the
    /// activated ability of `spell` on top of the stack.
    TapForCost {
        player: PlayerId,
        spell: CardId,
        count: u32,
        filter: Filter,
        then: AfterTap,
    },
    /// CR 601.2h: `player` returns the permanents `returned` says to
    /// their owner's hand to pay for `spell`: Gush's cost, or sneak's. Or,
    /// with `then` resolving, as `spell`'s instruction says (CR 608.2d).
    ReturnToHand {
        player: PlayerId,
        spell: CardId,
        returned: lower::Returned,
        then: AfterReturn,
    },
    /// CR 602.2b, 601.2h: `player` pays the cards `source` costs: the
    /// activated ability of it on top of the stack, then its mana, or the
    /// spell it is (Blazing Shoal's exiled card).
    PayCards {
        player: PlayerId,
        source: CardId,
        cards: lower::CardsPaid,
        then: AfterCards,
    },
    /// CR 119.4: `player` may pay `life` for the "pay life or" instruction
    /// `at` points to.
    PayLifeOr {
        player: PlayerId,
        life: u32,
        at: Resuming,
    },
    /// CR 118.12a: `player` may pay `owed` for the "unless" instruction
    /// `at` points to, or, `pays_for`, for the "you may pay. If you do"
    /// one, whose instructions are followed only if they pay (CR 118.12).
    PayUnless {
        player: PlayerId,
        owed: ManaCost,
        pays_for: bool,
        at: Resuming,
    },
    /// CR 107.3f, 118.12: `player` chooses the X for the "you may pay
    /// {X}" instruction `at` points to, `symbols` {X} and `base` besides,
    /// or declines it.
    MayPayX {
        player: PlayerId,
        symbols: u32,
        base: ManaCost,
        at: Resuming,
    },
    /// CR 118.12: `player` pays `owed`, the X chosen being `x`, for the
    /// "you may pay {X}" instruction `at` points to, or declines it.
    PayX {
        player: PlayerId,
        owed: ManaCost,
        x: u32,
        at: Resuming,
    },
    /// CR 508.1g: `player` chooses which of `declared` to exert, then
    /// pays `owed`.
    Exert {
        player: PlayerId,
        declared: Vec<(ObjectId, PlayerId)>,
        owed: ManaCost,
    },
    /// CR 508.1h–j: `player` pays `owed` to attack as `declared`, having
    /// chosen to exert `exerted`.
    PayAttack {
        player: PlayerId,
        declared: Vec<(ObjectId, PlayerId)>,
        exerted: Vec<ObjectId>,
        owed: ManaCost,
    },
    /// CR 118.12a: `player` may discard a card `filter` matches for the
    /// "unless" instruction `at` points to.
    DiscardUnless {
        player: PlayerId,
        filter: CardFilter,
        at: Resuming,
    },
    /// CR 118.12a: `player` may sacrifice permanents `filter` matches
    /// whose powers add up to at least `power` for the "unless"
    /// instruction `at` points to.
    SacrificeUnless {
        player: PlayerId,
        filter: Filter,
        power: u32,
        at: Resuming,
    },
    /// CR 118.12a: `player` may return the permanents `returned` says to
    /// their owner's hand for the "unless" instruction `at` points to.
    ReturnUnless {
        player: PlayerId,
        returned: lower::Returned,
        at: Resuming,
    },
    /// CR 106.3: `player` chooses which of `options` the resolving
    /// instruction adds to their pool.
    ChooseMana {
        player: PlayerId,
        options: Vec<ManaPool>,
        resume: Resuming,
    },
    /// CR 201.4: `player` names a card `filter` matches for the resolving
    /// instruction.
    ChooseName {
        player: PlayerId,
        filter: CardFilter,
        resume: Resuming,
    },
    /// CR 400.11b: `player` brings a card `filter` matches from outside
    /// the game into their hand, or none.
    FromOutside {
        player: PlayerId,
        filter: CardFilter,
        resume: Resuming,
    },
    /// CR 105.4, 608.2d: `player` chooses the colour the objects `on`
    /// gain protection from.
    ChooseColor {
        player: PlayerId,
        on: lower::On,
        resume: Resuming,
    },
    /// CR 115.7a: `player` chooses which of `options` becomes the one
    /// target of the spell `spell`.
    ChangeTarget {
        player: PlayerId,
        spell: CardId,
        options: Vec<Target>,
        resume: Resuming,
    },
    /// CR 609.7a: `player` chooses the source `of` matches whose next
    /// damage to them this turn is prevented.
    ChooseDamageSource {
        player: PlayerId,
        of: Filter,
        resume: Resuming,
    },
    /// CR 701.59a: `player` collects evidence `n`.
    CollectEvidence {
        player: PlayerId,
        n: u32,
        resume: Resuming,
    },
    /// CR 701.23a–b: `player` finds up to `up_to` cards named `name` in
    /// `whose` graveyard, hand and library, to be exiled, and `whose`
    /// draws one for each of their hand's.
    SearchNamed {
        player: PlayerId,
        whose: PlayerId,
        name: Box<str>,
        up_to: u32,
        resume: Resuming,
    },
    Over(Outcome),
}

/// Who has to choose, and the legal answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// CR 103.5: take a mulligan (`Answer::Mulligan(true)`) or keep.
    Mulligan {
        player: PlayerId,
    },
    /// CR 103.5: put exactly `count` distinct cards of `hand` on the bottom
    /// of the library, in the order given (`Answer::Bottom`).
    Bottom {
        player: PlayerId,
        count: usize,
        hand: Vec<CardId>,
    },
    /// CR 103.6, 103.6a–b: take the action any of `cards`, of `player`'s
    /// opening hand, allows, answered `Answer::Begin`: put onto the
    /// battlefield, or revealed for a delayed trigger at the first upkeep.
    /// Asked only of a player with such a card: a hidden one has to be
    /// named first, as the hand is kept.
    OpeningHand {
        player: PlayerId,
        cards: Vec<CardId>,
    },
    Priority {
        player: PlayerId,
        actions: Vec<Action>,
    },
    /// CR 601.2g–h: `spell` is on the stack and its total cost is
    /// determined; activate mana abilities, then pay `owed` from the pool,
    /// or cancel the cast (CR 733.1). `owed` is as it may be paid: by mana
    /// of any type where an effect says so (CR 609.4b).
    Pay {
        player: PlayerId,
        spell: CardId,
        owed: ManaCost,
        actions: Vec<Payment>,
    },
    /// Discard exactly `count` distinct cards of `hand` (CR 514.1). The
    /// legal answers are every such set, given by their rule rather than
    /// listed. If `random`, the cards are chance's and not the player's
    /// (CR 701.9b): whoever answers stands in for chance, a replay with
    /// what its log says was discarded.
    Discard {
        player: PlayerId,
        count: usize,
        random: bool,
        hand: Vec<CardId>,
    },
    /// CR 903.9a: the commander went to a graveyard or exile, and its
    /// owner may put it into the command zone. Answered with
    /// `Answer::CommandZone`.
    ReturnCommander {
        player: PlayerId,
        card: CardId,
    },
    /// CR 704.5j: `player` controls these legendary permanents with the
    /// same name, and keeps one, answered with `Answer::Keep`; the rest go
    /// to their owners' graveyards.
    LegendRule {
        player: PlayerId,
        among: Vec<ObjectId>,
    },
    /// CR 601.2b, 700.2a: `player` casting modal `card` chooses one of
    /// its choices of `modes`, answered `Answer::Mode`: those whose
    /// targets can all be chosen.
    Mode {
        player: PlayerId,
        card: CardId,
        modes: Vec<Modes>,
    },
    /// CR 602.2b, 601.2b, 700.2a: `player` activating `card`'s modal
    /// ability, on top of the stack, announces one of `modes`, by their
    /// indexes among its bullets, answered `Answer::AbilityMode`: those
    /// whose targets can all be chosen.
    AbilityMode {
        player: PlayerId,
        card: CardId,
        modes: Vec<u8>,
    },
    /// CR 603.3c, 700.2b: `player` puts `card`'s modal triggered ability
    /// `ability` on the stack and chooses one of `modes`, by their indexes
    /// among its bullets, answered `Answer::TriggerMode`: those whose
    /// targets can all be chosen, and those the engine can't run, refused
    /// as they are chosen.
    TriggerMode {
        player: PlayerId,
        card: CardId,
        ability: TriggerOf,
        modes: Vec<u8>,
    },
    /// CR 601.2b, 702.174a: `player` casting `card` announces whether
    /// they promise its gift, and to which of `opponents`, answered
    /// `Answer::Gift`.
    Gift {
        player: PlayerId,
        card: CardId,
        opponents: Vec<PlayerId>,
    },
    /// CR 601.2b, 702.33a: `player` casting `card` announces whether they
    /// pay its kicker, `cost` more, answered `Answer::Kick`.
    Kicker {
        player: PlayerId,
        card: CardId,
        cost: ManaCost,
    },
    /// CR 601.2d: `player` casting `card` divides `n` damage among
    /// `among`, its targets in slot order, answered `Answer::Divide`: one
    /// amount for each, each at least 1, summing to `n`.
    Divide {
        player: PlayerId,
        card: CardId,
        n: u32,
        among: Vec<Target>,
    },
    /// CR 601.2b, 702.27a: `player` casting `card` announces whether they
    /// pay its buyback, `cost` more and what `other` asks, answered
    /// `Answer::Buyback`.
    Buyback {
        player: PlayerId,
        card: CardId,
        cost: ManaCost,
        other: lower::OtherCosts,
    },
    /// CR 602.2b, 107.3a: `player` activating an ability of `card` with
    /// {X} in its cost announces X, answered `Answer::X`: any number,
    /// each {X} then costing that much generic mana (CR 107.4b).
    AnnounceX {
        player: PlayerId,
        card: CardId,
    },
    /// CR 614.12a, 205.3m: as `card` enters, `player` chooses a creature
    /// type, answered `Answer::CreatureType`.
    ChooseCreatureType {
        player: PlayerId,
        card: CardId,
    },
    /// CR 614.1c, 707.5: `card` may enter as a copy of a permanent of
    /// `of`, answered `Answer::Copy`: `None` has it enter as itself, which
    /// only `may` allows.
    EnterAsCopy {
        player: PlayerId,
        card: CardId,
        of: Vec<ObjectId>,
        may: bool,
    },
    /// CR 614.1c, 614.12a: as `card` enters, `player` may pay `life`
    /// (`Answer::PayLife(true)`); if they don't, it enters tapped. A shock
    /// land's "As this land enters, you may pay 2 life".
    PayOrEnterTapped {
        player: PlayerId,
        card: CardId,
        life: u32,
    },
    /// CR 614.1c, 614.12a: as `card` enters, `player` may reveal a card
    /// of `legal` from their hand, answered `Pick`; `None` has it enter
    /// tapped. `unsure` counts the hidden cards in hand, which may be one
    /// they could reveal once named.
    RevealOrEnterTapped {
        player: PlayerId,
        card: CardId,
        legal: Vec<CardId>,
        unsure: usize,
    },
    /// CR 614.1a: `card` enters only if `player` discards a card of
    /// `legal` instead, answered `Pick`, `None` to put it into its
    /// owner's graveyard; `unsure` counts the hidden cards in hand.
    DiscardToEnter {
        player: PlayerId,
        card: CardId,
        legal: Vec<CardId>,
        unsure: usize,
    },
    /// CR 601.2c, 603.3d: choose a target for each slot, among its legal
    /// ones, answered with `Answer::Targets`. `word` is, for each slot,
    /// the first slot of the word "target" it is of: slots of one word
    /// ("up to three target cards") are alike, and never hold one object
    /// twice (CR 601.2c). `theirs` is, for a slot of a card "from their
    /// graveyard", the slot of the player whose graveyard: its legal list
    /// holds every graveyard's cards, and the answer takes that one's.
    Targets {
        player: PlayerId,
        card: CardId,
        slots: Vec<Vec<Target>>,
        word: Vec<usize>,
        theirs: Vec<Option<usize>>,
    },
    /// CR 603.3b: put these triggered abilities, of these cards, on the
    /// stack in an order, answered with `Answer::Order`: a permutation of
    /// their indices, the first put on the stack first.
    Order {
        player: PlayerId,
        triggers: Vec<CardId>,
    },
    /// CR 701.20a: `whose` hand is revealed, and `player` chooses a card of
    /// it `legal` lists, answered with `Answer::Pick`; `None` is legal
    /// only when no card can match: none listed, none hidden and none the
    /// engine can't read, or when the choice is a "may" (CR 608.2d). A
    /// card to be exiled may also be one the engine can't read, which the
    /// answer vouches for.
    ChooseFromHand {
        player: PlayerId,
        whose: PlayerId,
        hand: Vec<CardId>,
        legal: Vec<CardId>,
        unsure: usize,
        may: bool,
        /// Whether the card chosen is discarded or exiled.
        then: lower::HandChoice,
    },
    /// Electrodominance's "You may cast a spell with mana value X or less
    /// from your hand without paying its mana cost.": `player` chooses a
    /// card of their `hand` to cast as the instruction resolves, or none,
    /// answered with `Answer::Pick` (CR 608.2g). `legal` are the nonland
    /// cards the engine reads of mana value `max` or less; `unsure` counts
    /// those it can't read, which can't be cast until named.
    CastFromHand {
        player: PlayerId,
        /// The card whose spell or ability the instruction is.
        source: CardId,
        hand: Vec<CardId>,
        legal: Vec<CardId>,
        unsure: usize,
        max: u32,
    },
    /// "Each opponent exiles a card from their hand": `player` chooses
    /// one card of their `hand`, answered with `Answer::Pick` (CR 101.4).
    ExileFromHand {
        player: PlayerId,
        hand: Vec<CardId>,
    },
    /// "Untap up to three lands": `player` chooses up to `n` of `legal`,
    /// the tapped permanents the instruction matches, answered with
    /// `Answer::Untap` (CR 608.2d, 701.26b).
    UntapUpTo {
        player: PlayerId,
        n: u32,
        legal: Vec<ObjectId>,
    },
    /// CR 608.2d, 603.5: follow an instruction of `card`'s that says "you
    /// may", or not, answered with `Answer::May`.
    May {
        player: PlayerId,
        card: CardId,
    },
    /// Hidden cards of `player`'s library are revealed (CR 701.20a), and
    /// what each is has to be said now, answered `Answer::Reveal` with a
    /// card for each, in order. A deck file's cards are all known, so
    /// only a replay is asked this (the module's "Hidden cards").
    Reveal {
        player: PlayerId,
        cards: Vec<CardId>,
        /// Whether `Answer::Unsaid` is legal: nothing the instruction
        /// goes on to do reads what the cards are (Fact or Fiction's), so
        /// one who can't say may leave them hidden.
        blind: bool,
    },
    /// CR 700.3a, 700.3d: `player` separates `cards` into two piles,
    /// answered `Answer::Piles` with the first; the second is the rest,
    /// and either may be empty.
    SeparatePiles {
        player: PlayerId,
        cards: Vec<CardId>,
    },
    /// "Put one pile into your hand": `player` chooses one of `piles`,
    /// answered `Answer::Pile` with its index.
    ChoosePile {
        player: PlayerId,
        piles: [Vec<CardId>; 2],
    },
    /// "Put one of them into your hand": choose exactly `n` of `cards`,
    /// answered `Answer::Choose`.
    ChooseAmong {
        player: PlayerId,
        cards: Vec<CardId>,
        n: usize,
    },
    /// "Put up to two creature cards with total mana value 6 or less from
    /// among them": choose up to `up_to` of `cards` that `filter` matches,
    /// their mana values (CR 202.3) adding up to no more than
    /// `total_mana_value` if it is said, answered `Answer::Finds`. A
    /// hidden card chosen is named as it is (`Found::Hidden`).
    ChooseMatching {
        player: PlayerId,
        cards: Vec<CardId>,
        up_to: u32,
        filter: CardFilter,
        total_mana_value: Option<u32>,
        /// The cards chosen are then revealed, so a line names them.
        reveals: bool,
    },
    /// "Put them back in any order" (CR 401.4): `cards` go on top of
    /// their library, or the bottom, in the order `Answer::Arrange` gives,
    /// the first topmost.
    Arrange {
        player: PlayerId,
        cards: Vec<CardId>,
        top: bool,
    },
    /// "Put a Goblin permanent card from your hand onto the battlefield":
    /// `player` chooses a card of their `hand` that `legal` lists,
    /// answered with `Answer::Pick`; `None` is legal only when no card can
    /// match: none listed, none hidden and none the engine can't read.
    PutFromHand {
        player: PlayerId,
        hand: Vec<CardId>,
        legal: Vec<CardId>,
        unsure: usize,
    },
    /// CR 701.22a: look at `cards`, the top of the library, and put any
    /// number on the bottom and the rest on top in any order, answered
    /// with `Answer::Scry`.
    Scry {
        player: PlayerId,
        cards: Vec<CardId>,
    },
    /// CR 508.1a: the creatures `player` may attack with, and whom.
    /// Answered with `Answer::Attack`, none for no attack. `must`, of
    /// `can`, are those a requirement of their own makes attack (CR
    /// 508.1d): a declaration leaving one out is illegal.
    Attackers {
        player: PlayerId,
        can: Vec<ObjectId>,
        defenders: Vec<PlayerId>,
        must: Vec<ObjectId>,
    },
    /// CR 509.1a: the creatures `player` may block with, and the attackers
    /// attacking them. Answered with `Answer::Block`, legal when flying
    /// and menace are obeyed (CR 702.9b, 702.111b).
    Blockers {
        player: PlayerId,
        can: Vec<ObjectId>,
        attackers: Vec<ObjectId>,
    },
    /// CR 510.1c, 702.19b: `source` assigns `power` combat damage among
    /// `to`, answered with `Answer::Assign`, an amount for each. With
    /// trample `to` ends with the player it attacks, who gets damage only
    /// once each blocker is assigned `lethal` (CR 702.19b).
    Assign {
        player: PlayerId,
        source: ObjectId,
        power: u32,
        to: Vec<Target>,
        lethal: Vec<u32>,
    },
    /// CR 701.23a–b: search your library for a card `filter` matches,
    /// answered with `Answer::Find`. `known` are the library's cards whose
    /// names are known that match; any of its `hidden` cards might too.
    /// `reveals` if an instruction after reveals what it finds.
    Search {
        player: PlayerId,
        filter: CardFilter,
        reveals: bool,
        /// Whether what it finds is put onto the battlefield.
        enters: bool,
        known: Vec<CardId>,
        hidden: usize,
    },
    /// CR 601.2h, 701.21a: sacrifice exactly `count` of `legal`, the
    /// permanents `player` controls that the cost names, to pay for
    /// `spell`, answered `Answer::Sacrifice`. Not `cost`, an instruction
    /// of `spell`'s, or of its ability's, has them sacrifice as it
    /// resolves.
    Sacrifice {
        player: PlayerId,
        spell: CardId,
        count: u32,
        legal: Vec<ObjectId>,
        cost: bool,
    },
    /// CR 601.2h, 602.2b, 701.26a: tap exactly `count` of `legal`, the
    /// untapped permanents `player` controls that the cost names, to pay
    /// for `spell` or its ability, answered `Answer::Tap`.
    TapForCost {
        player: PlayerId,
        spell: CardId,
        count: u32,
        legal: Vec<ObjectId>,
    },
    /// CR 602.2b, 601.2h: discard (or exile from the graveyard, as `how`
    /// says) exactly `count` of `legal`, the cards of `player`'s the cost
    /// of `source`'s ability names, answered `Answer::Choose`; `unsure`
    /// counts the hidden cards in a hand.
    PayCards {
        player: PlayerId,
        source: CardId,
        how: lower::PaidWith,
        count: u32,
        legal: Vec<CardId>,
        unsure: usize,
    },
    /// CR 601.2h: return exactly `count` of `legal`, the permanents
    /// `player` controls that the cost names, to their owner's hand to pay
    /// for `spell`, answered `Answer::ReturnToHand`. Or, as `spell`'s
    /// instruction resolves, those it names (CR 608.2d): Wayward
    /// Guide-Beast's "return a land you control".
    ReturnToHand {
        player: PlayerId,
        spell: CardId,
        count: u32,
        legal: Vec<ObjectId>,
    },
    /// CR 119.4: `card`'s resolving instruction says "pay `life` life or
    /// …", answered `Answer::PayLife`: `true` pays it, `false` has the rest
    /// followed. Asked only of a player with that much life.
    PayLifeOr {
        player: PlayerId,
        card: CardId,
        life: u32,
        /// Whether it is a ward's "counter it unless that player pays"
        /// (CR 702.21a), `card` the warded permanent's.
        ward: bool,
    },
    /// CR 118.12a: pay `owed` for `card`'s "unless", activating mana
    /// abilities first, or not: answered `Answer::Pay`, `Payment::Cancel`
    /// declining, so what follows the "unless" happens. With `pays_for`,
    /// it is a "you may pay {2}{G}. If you do" (CR 118.12), and what
    /// follows happens only if it is paid.
    PayUnless {
        player: PlayerId,
        card: CardId,
        owed: ManaCost,
        pays_for: bool,
        actions: Vec<Payment>,
    },
    /// CR 107.3f, 118.12: choose the X for `card`'s "you may pay {X}" as
    /// it resolves, answered `Answer::X`, or decline it, `Answer::May`
    /// false.
    MayPayX {
        player: PlayerId,
        card: CardId,
    },
    /// CR 118.12: pay `owed` for `card`'s "you may pay {X}", activating
    /// mana abilities first, answered `Answer::Pay`, `Payment::Cancel`
    /// declining, so what follows "if you do" isn't followed.
    PayX {
        player: PlayerId,
        card: CardId,
        owed: ManaCost,
        actions: Vec<Payment>,
    },
    /// CR 508.1g, 701.43d: which of `can`, creatures declared as
    /// attackers with "You may exert this creature as it attacks", to
    /// exert, answered `Answer::Exert`, none for none.
    Exert {
        player: PlayerId,
        can: Vec<ObjectId>,
    },
    /// CR 508.1h–j: pay `owed`, the total cost of the attack declared,
    /// activating mana abilities first, answered `Answer::Pay`;
    /// `Payment::Cancel` takes the declaration back, to declare again.
    PayAttack {
        player: PlayerId,
        owed: ManaCost,
        actions: Vec<Payment>,
    },
    /// CR 118.12a, 701.9a: discard a card of `legal` for `card`'s
    /// "unless", answered `Pick`, `None` declining, so what follows the
    /// "unless" happens; `unsure` counts the hidden cards in hand.
    DiscardUnless {
        player: PlayerId,
        card: CardId,
        legal: Vec<CardId>,
        unsure: usize,
    },
    /// CR 118.12a, 701.21a: sacrifice any number of `legal` whose powers
    /// add up to at least `power` for `card`'s "unless", answered
    /// `Answer::Sacrifice`, none declining.
    SacrificeUnless {
        player: PlayerId,
        card: CardId,
        legal: Vec<ObjectId>,
        power: u32,
    },
    /// CR 118.12a: return exactly `count` of `legal` to their owner's
    /// hand for `card`'s "unless", answered `Answer::ReturnToHand`, none
    /// declining.
    ReturnUnless {
        player: PlayerId,
        card: CardId,
        count: u32,
        legal: Vec<ObjectId>,
    },
    /// CR 106.3: choose the mana `card`'s instruction adds, one of
    /// `options`, answered `Answer::Mana`.
    ChooseMana {
        player: PlayerId,
        card: CardId,
        options: Vec<ManaPool>,
    },
    /// CR 201.4, 201.4a: name a card of the Oracle card reference that
    /// `filter` matches, for `card`'s instruction, answered
    /// `Answer::Name`.
    ChooseName {
        player: PlayerId,
        card: CardId,
        filter: CardFilter,
    },
    /// CR 400.11b, 108.3: for `card`'s instruction, a card `filter`
    /// matches that `player` owns from outside the game, put into their
    /// hand, answered `Answer::FromOutside`. Which cards a player has
    /// outside the game is theirs to know, as a library's order is.
    FromOutside {
        player: PlayerId,
        card: CardId,
        filter: CardFilter,
    },
    /// CR 105.4: choose one of the five colours for `card`'s instruction,
    /// answered `Answer::Color`.
    ChooseColor {
        player: PlayerId,
        card: CardId,
    },
    /// CR 115.7a: for `card`'s instruction, choose the new target of the
    /// spell `spell`, one of `options`, answered `Answer::NewTarget`.
    ChangeTarget {
        player: PlayerId,
        card: CardId,
        spell: CardId,
        options: Vec<Target>,
    },
    /// CR 609.7a: choose a source for `card`'s instruction, a permanent
    /// of `sources` answered `Answer::DamageSource`. The other legal
    /// choices listed, a spell on the stack, an ability's source off the
    /// battlefield, or a face-up object in the command zone, are
    /// `elsewhere`, and the engine refuses each by name
    /// (`Answer::DamageSourceElsewhere`).
    ChooseDamageSource {
        player: PlayerId,
        card: CardId,
        sources: Vec<ObjectId>,
        elsewhere: Vec<CardId>,
    },
    /// CR 701.59a: for `card`'s instruction, `player` exiles cards of
    /// their graveyard with total mana value `n` or greater, answered
    /// `Answer::Choose`: any number of the cards of `known`, each with its
    /// mana value. `hidden` counts the cards there no one named, whose
    /// mana values are unknown, which no answer can choose.
    CollectEvidence {
        player: PlayerId,
        card: CardId,
        n: u32,
        known: Vec<(CardId, u32)>,
        hidden: usize,
    },
    /// CR 701.23a–b: for `card`'s instruction, find up to `up_to` cards
    /// named `name` among `whose` graveyard, hand and library, answered
    /// `Answer::Finds`: a card named so already (`graveyard`, `hand`,
    /// `library`), or a hidden card of their hand or library named as it
    /// is found (`Found::Hidden`). Each is exiled.
    SearchNamed {
        player: PlayerId,
        card: CardId,
        whose: PlayerId,
        name: Box<str>,
        up_to: u32,
        graveyard: Vec<CardId>,
        hand: Vec<CardId>,
        library: Vec<CardId>,
        hidden_hand: Vec<CardId>,
        hidden_library: Vec<CardId>,
    },
    Over(Outcome),
}

/// Activating an activated ability that isn't a mana ability (CR 602):
/// `source`'s `ability`, among those the layers say it has now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Activation {
    pub source: ObjectId,
    pub ability: Ability,
}

/// Activating a mana ability, and the mana it adds of the ways its text
/// allows (CR 605.3b). Its source's ability is `ability`, among those the
/// layers say it has now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaActivation {
    pub source: ObjectId,
    pub ability: Ability,
    pub adds: ManaPool,
    /// The mana spent from the pool for its mana cost, the way chosen to
    /// pay a hybrid or generic symbol (CR 605.3a, 601.2h); none for one
    /// without.
    pub pays: ManaPool,
    /// The permanent its cost sacrifices, if it sacrifices one (CR
    /// 701.21a).
    pub sacrifices: Option<ObjectId>,
    /// Whether its cost has {T}, tapping its source (CR 107.5).
    pub taps_source: bool,
    /// The permanents its cost taps besides its source's {T} (Birchlore
    /// Rangers's two Elves), none for most.
    pub taps: Taps,
}

/// What mana a restricted mana ability made may pay for (CR 106.6): to
/// cast a spell of this card type or supertype, or perhaps activate an
/// ability of a source of it, of this creature type too where the ability
/// says "of the chosen type", the one its source chose as it entered, kept
/// with the mana.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpendKey {
    of: m::SpendOf,
    chosen: Option<Subtype>,
    uses: m::SpendUses,
}

impl SpendKey {
    /// Whether it may pay for a spell, or an ability of a source, with
    /// these characteristics.
    fn admits(&self, chars: &Chars, paying: Paying) -> bool {
        let use_ok = match (self.uses, paying) {
            (m::SpendUses::SpellsAndAbilities, _) => true,
            (m::SpendUses::UncounterableSpells, Paying::Spell { .. }) => true,
            (m::SpendUses::UncounterableSpells, _) => false,
        };
        let of = match self.of {
            m::SpendOf::Type(t) => chars.is(t),
            m::SpendOf::Supertype(t) => chars.supertypes.contains(&t),
        };
        use_ok
            && of
            && self
                .chosen
                .as_ref()
                .is_none_or(|t| chars.subtypes.contains(t))
    }
}

/// The permanents a mana ability's cost taps besides its source's {T},
/// in id order, at most `m::MOST_TAPPED` of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Taps {
    len: u8,
    ids: [ObjectId; m::MOST_TAPPED],
}

impl Default for Taps {
    fn default() -> Taps {
        Taps::of(&[])
    }
}

impl Taps {
    pub(crate) fn of(ids: &[ObjectId]) -> Taps {
        assert!(ids.len() <= m::MOST_TAPPED, "lowering refuses more");
        let mut t = Taps {
            len: ids.len() as u8,
            ids: [ObjectId(0); m::MOST_TAPPED],
        };
        t.ids[..ids.len()].copy_from_slice(ids);
        t
    }

    pub fn ids(&self) -> &[ObjectId] {
        &self.ids[..self.len as usize]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// What a player with priority can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// CR 117.3d.
    Pass,
    /// A special action (CR 116.2a, 305.1).
    PlayLand(CardId),
    /// Begin casting a spell from hand, or a commander from the command
    /// zone (CR 601.2, 903.8). Listed when its timing allows (CR 117.1a).
    /// A two-faced card is cast by its front (CR 712.11).
    Cast(CardId),
    /// Play a modal double-faced card by its back face, a land (CR
    /// 712.12, 305.1).
    PlayBack(CardId),
    /// Cast a modal double-faced card by its back face (CR 712.11b), or
    /// an adventurer card as its Adventure (CR 715.3).
    CastBack(CardId),
    /// Begin casting a spell for its card's alternative cost `n` (the
    /// index of the ability that allows it), from the zone that cost
    /// allows: flashback from a graveyard (CR 118.9a, 601.2b, 702.34a).
    CastAlternative(CardId, u16),
    /// A mana ability, which doesn't use the stack (CR 605.3b).
    Mana(ManaActivation),
    /// Any other activated ability, which goes on the stack (CR 602.2,
    /// 117.1b).
    Activate(Activation),
    /// A card's cycling from its owner's hand: "[Cost], Discard this card:
    /// Draw a card" (CR 702.29a).
    Cycle(CardId),
    /// A card's embalm or eternalize from its owner's graveyard, as a
    /// sorcery: "[Cost], Exile this card from your graveyard: Create a
    /// token that's a copy of this card, except …" (CR 702.128a,
    /// 702.129a, 602.5d).
    CopyFromGraveyard(CardId),
    /// An activated ability of a card in its owner's graveyard that
    /// functions only there, by its index (CR 113.6m, 602.2).
    ActivateFromGraveyard(CardId, u16),
    /// Begin casting a card from hand face down by its morph ability, at
    /// a creature's timing (CR 702.37c, 708.4). A hidden card is offered
    /// too: nothing in the game can tell which card is cast face down.
    CastFaceDown(CardId),
    /// Turn a face-down permanent face up by paying its morph cost, a
    /// special action (CR 702.37e, 116.2b).
    TurnFaceUp(ObjectId),
    /// Pay a card's suspend cost and exile it from hand with its time
    /// counters, a special action when it could begin to be cast (CR
    /// 702.62a, 116.2f).
    Suspend(CardId),
    /// Pay a card's plot cost and exile it from hand as a plotted card, a
    /// special action in its owner's main phase with the stack empty (CR
    /// 702.170a–b, 116.2k).
    Plot(CardId),
    /// Cast a plotted card from exile without paying its mana cost, in
    /// its owner's main phase with the stack empty on a later turn than
    /// it became plotted (CR 702.170d).
    CastPlotted(CardId),
    /// Pay {3} and put their companion from outside the game into their
    /// hand, a special action in their main phase with the stack empty,
    /// once a game (CR 116.2g, 702.139a).
    Companion(CardId),
    /// Cast a card from its owner's graveyard by a permanent's permission,
    /// the permanent and the permission's index among its abilities, used
    /// once a turn (CR 601.3: Lurrus of the Dream-Den).
    CastPermitted(CardId, ObjectId, u16),
    /// Cast a card from its owner's graveyard for the escape a permanent
    /// grants it, the permanent and the grant's index among its abilities:
    /// the card's mana cost and the grant's other costs, an alternative
    /// cost (CR 702.138a, 118.9).
    CastEscape(CardId, ObjectId, u16),
}

/// What a player paying a spell's cost can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Payment {
    /// CR 601.2g.
    Mana(ManaActivation),
    /// Spend exactly this mana from the pool on the whole cost (CR 601.2h,
    /// 118.3a). Every amount that pays it is offered.
    Spend(ManaPool),
    /// Spend exactly this mana on what is left of the cost once its
    /// Phyrexian symbols paid with life are gone from it, and pay that
    /// life, 2 for each (CR 107.4f, 601.2h). Offered only while the player
    /// has that much life (CR 119.4).
    SpendPayingLife(ManaPool, u32),
    /// Stop casting: the spell returns where it was, and the mana abilities
    /// activated while casting it are reversed (CR 733.1–733.2).
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// CR 103.5: `true` takes a mulligan, `false` keeps.
    Mulligan(bool),
    /// CR 103.5: these cards go on the bottom, the first one first.
    Bottom(Vec<CardId>),
    Act(Action),
    Pay(Payment),
    Discard(Vec<CardId>),
    /// CR 903.9a: put the commander into the command zone, or leave it.
    CommandZone(bool),
    /// CR 704.5j: the legendary permanent kept.
    Keep(ObjectId),
    /// CR 701.23: what the search found.
    Find(Found),
    /// To `Decision::ChooseMatching`: the cards chosen, none
    /// `Found::Nothing`.
    Finds(Vec<Found>),
    /// CR 614.12a, 119.4: pay the life a permanent's replacement effect
    /// offers as it enters, or not.
    PayLife(bool),
    /// CR 601.2b: `true` pays the spell's kicker.
    Kick(bool),
    /// CR 601.2b, 702.27a: `true` pays the spell's buyback.
    Buyback(bool),
    /// CR 601.2d: the damage each target gets, in `Decision::Divide`'s
    /// order.
    Divide(Vec<u32>),
    /// CR 702.174a, 702.174k: the opponent the spell's gift is promised
    /// to, `None` not promising it.
    Gift(Option<PlayerId>),
    /// CR 107.3a: the X announced.
    X(u32),
    /// CR 700.2a: the modes chosen.
    Mode(Modes),
    /// CR 603.3c: the mode of a modal triggered ability, by its index
    /// among its bullets.
    TriggerMode(u8),
    /// CR 602.2b, 601.2b: the mode of a modal activated ability, by its
    /// index among its bullets.
    AbilityMode(u8),
    /// CR 601.2c: one target per slot.
    Targets(Vec<Target>),
    /// CR 603.3b.
    Order(Vec<usize>),
    /// CR 701.20a: the card chosen from a revealed hand, if any can be;
    /// or from a hand to put onto the battlefield.
    Pick(Option<CardId>),
    /// CR 608.2d: follow the "may" instruction, or not.
    May(bool),
    /// CR 103.6a–b: the cards of the opening hand whose action is taken,
    /// put onto the battlefield or revealed.
    Begin(Vec<CardId>),
    /// What each hidden card revealed is, in the decision's order.
    Reveal(Vec<CardText>),
    /// To a blind `Decision::Reveal`: the cards revealed aren't said, and
    /// stay hidden. Only a replay whose log never prints them answers it.
    Unsaid,
    /// To `Decision::SeparatePiles`: the cards of the first pile.
    Piles(Vec<CardId>),
    /// To `Decision::ChoosePile`: the index of the pile chosen.
    Pile(usize),
    /// The cards chosen.
    Choose(Vec<CardId>),
    /// The cards in the order they go, the first topmost.
    Arrange(Vec<CardId>),
    /// CR 701.22a: the cards put back on top, the first on top, and those
    /// put on the bottom, the first nearest the top.
    Scry {
        top: Vec<CardId>,
        bottom: Vec<CardId>,
    },
    /// CR 508.1a–b: each attacker and the player it attacks.
    Attack(Vec<(ObjectId, PlayerId)>),
    /// CR 508.1g: the attackers exerted as they attack.
    Exert(Vec<ObjectId>),
    /// CR 509.1a: each blocker and the attacker it blocks.
    Block(Vec<(ObjectId, ObjectId)>),
    /// CR 510.1c: the damage assigned to each of the decision's `to`.
    Assign(Vec<u32>),
    /// CR 701.21a: the permanents sacrificed.
    Sacrifice(Vec<ObjectId>),
    /// The permanents returned to their owner's hand to pay a cost.
    ReturnToHand(Vec<ObjectId>),
    /// The permanents tapped to pay a cost (CR 701.26a).
    Tap(Vec<ObjectId>),
    /// The permanents chosen to untap (CR 701.26b).
    Untap(Vec<ObjectId>),
    /// A creature type, as the Oracle text names it: "Beast" (CR 205.3m).
    CreatureType(String),
    /// Which permanent a card entering as a copy copies, if any.
    Copy(Option<ObjectId>),
    /// CR 201.4: the card named, as the Oracle card reference has it.
    Name(Box<CardText>),
    /// To `Decision::FromOutside`: the card brought into the game, as the
    /// Oracle card reference has it, `None` if they own no such card
    /// outside it.
    FromOutside(Option<Box<CardText>>),
    /// CR 106.3: the mana added.
    Mana(ManaPool),
    /// CR 105.4: the colour chosen.
    Color(Color),
    /// CR 115.7a: the new target chosen.
    NewTarget(Target),
    /// CR 609.7a: the permanent chosen as a source of damage.
    DamageSource(ObjectId),
    /// CR 609.7a: a source chosen that isn't a permanent, which the
    /// engine refuses.
    DamageSourceElsewhere(CardId),
}

#[derive(Clone, Debug)]
pub enum Rejected {
    /// Not among the legal answers to the decision.
    Illegal(Answer),
    /// Legal, but the card's text has no lowering yet, so the engine
    /// refuses rather than play it wrong. The game is unchanged.
    Refused { card: String, refusal: Unrunnable },
}

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rejected::Illegal(a) => write!(f, "{a:?} is not a legal answer"),
            Rejected::Refused { card, refusal } => write!(f, "can't play {card}: {}", refusal.why),
        }
    }
}

/// splitmix64: small, seeded, and the same on every target, so a game
/// replays from its seed.
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Below `n`, by rejection so every value is equally likely.
    fn below(&mut self, n: u64) -> u64 {
        let zone = u64::MAX - u64::MAX % n;
        loop {
            let x = self.next();
            if x < zone {
                return x % n;
            }
        }
    }

    /// Fisher–Yates.
    fn shuffle(&mut self, cards: &mut Vector<CardId>) {
        for i in (1..cards.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            cards.swap(i, j);
        }
    }
}

/// A replacement effect applied once to one event (CR 614.1a, 614.5): the
/// card whose ability it is, and the player the event affected, who
/// chooses among several (CR 616.1). Only `gain_life`'s are recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub source: CardId,
    pub player: PlayerId,
}

/// The whole state of a game (ADR-0043). Cloning is cheap: the zones and
/// the battlefield are persistent, and the cards' text is shared.
#[derive(Clone)]
pub struct Game {
    cards: Vector<CardEntry>,
    players: Vec<Player>,
    /// The battlefield as the layers read it (ADR-0037).
    battlefield: State,
    permanents: OrdMap<ObjectId, Permanent>,
    /// The top is the back (CR 405.2).
    stack: Vector<StackObject>,
    /// Triggered abilities waiting to be put on the stack (CR 603.3).
    pending: Vector<Pending>,
    /// How many activated and triggered abilities have been put on the
    /// stack, each one's `seq`.
    abilities: u32,
    /// The one permanent each activated ability's cost sacrificed, by the
    /// ability's `seq`.
    cost_sacrificed: OrdMap<u32, ObjectId>,
    /// Every delayed triggered ability created this game (CR 603.7a).
    delayed: Vector<Delayed>,
    /// The instructions of every ward trigger this game (CR 702.21a):
    /// "counter that spell or ability unless that player pays", the
    /// spell or ability in its one slot, the player its event's.
    wards: Vector<(Program, Target)>,
    /// Every spell countered this game (CR 701.6a), with the card whose
    /// spell or ability countered it, which the replay checks a log's
    /// "counters [X] with [Y]" against.
    countered: Vector<(CardId, CardId)>,
    /// The card whose spell or ability most recently finished resolving.
    last_resolved: Option<CardId>,
    /// Every card whose spell or ability left the stack this game with
    /// every target illegal, not resolving (CR 608.2b, 608.3b), which the
    /// replay checks a log's "removed from the stack because it has no
    /// legal targets" against.
    fizzled: Vector<CardId>,
    /// The cards of the permanents a stun counter came off this turn
    /// instead of untapping (CR 122.1d), with their controllers, in order,
    /// which the replay checks a log's "removes a stun counter" against.
    unstunned: Vector<(PlayerId, CardId)>,
    /// The permanents exerted, each with the player who exerted it: it
    /// doesn't untap during that player's next untap step (CR 701.43a),
    /// when the effect ends whether it was tapped or not, and once
    /// however often it was exerted (CR 701.43b).
    exerted: Vector<(ObjectId, PlayerId)>,
    /// The permanents one instruction has put onto the battlefield so far,
    /// while it puts more: each enters before any looks (CR 603.6a).
    entering: Option<Vec<ObjectId>>,
    /// The combat this turn, from the declaration of attackers to the end
    /// of combat (CR 506, 511.3).
    combat: Option<Combat>,
    /// The "until end of turn" effects to end in cleanup (CR 514.2).
    until_end_of_turn: Vec<Timestamp>,
    /// "If any source you control would deal damage … this turn, it deals
    /// double that damage … instead": for each, the player whose sources
    /// it watches and the multiplier, ending in cleanup (CR 514.2).
    damage_multipliers: Vec<(PlayerId, u32)>,
    /// "Damage can't be prevented this turn": the prevention effects apply
    /// and prevent nothing (CR 615.12), until cleanup (CR 514.2).
    unpreventable: bool,
    /// "Defending player can't cast spells this turn": the players who
    /// cast nothing until cleanup, whatever lets them (CR 101.2, 514.2).
    cant_cast: OrdSet<PlayerId>,
    /// Prevention shields until the turn ends (CR 615.1a, 514.2): the
    /// combat damage dealt to an object, or by it, or all damage dealt to
    /// it.
    shields: Vec<Shield>,
    /// "The next time a … source of your choice would deal damage to you
    /// this turn" shields, until used or the turn ends (CR 514.2).
    next_shields: Vec<NextShield>,
    /// Every amount of damage prevented this game, in order, which a log's
    /// "2 damage caused by [Jackal Pup] to bob is prevented." is read
    /// against.
    prevented: Vector<Prevented>,
    /// "If that creature would die this turn, exile it instead": the
    /// permanents put into exile where they would be put into a graveyard
    /// from the battlefield (CR 614.1a, 700.4), until cleanup (CR 514.2).
    exile_if_dies: Vec<ObjectId>,
    /// "It can't be blocked this turn": the attackers no block may
    /// include (CR 509.1b), until cleanup (CR 514.2).
    cant_be_blocked: Vec<ObjectId>,
    /// Cards an instruction put on the bottom of a library this turn.
    bottomed: u32,
    /// The permanents that left the battlefield this turn, as they last
    /// existed there (CR 608.2h), for void's "if a nonland permanent left
    /// the battlefield this turn".
    left_this_turn: Vector<Chars>,
    /// The permanents that have left the battlefield so far in the one
    /// event leaving now, a destruction of several or a round of
    /// state-based actions (CR 704.3), or `None` outside one: a dies
    /// trigger of each looks back at the others (CR 603.10a).
    together: Option<Vec<ObjectId>>,
    /// Those of `together` put into a graveyard, which died (CR 700.4),
    /// in the order they did: a trigger on "one or more" dying fires on
    /// the first its filter matches.
    died_together: Vec<ObjectId>,
    /// The life each player has lost so far in combat damage being dealt,
    /// or `None` outside it: one event of all of it (CR 510.2, 119.3).
    lost_together: Option<BTreeMap<PlayerId, u32>>,
    /// Each spell cast this turn, by its caster, with its characteristics
    /// as it became cast (CR 601.2i).
    cast_this_turn: Vector<(PlayerId, Chars)>,
    /// What a resolving instruction ran into that the game can't know or
    /// do, set as `step` answers: the answer is refused with it and the
    /// game put back as it was, rather than going on wrong.
    halted: Option<Rejected>,
    /// What reading the game's state ran into that it can't know, where
    /// the reading can't stop the answer itself (a count of a graveyard's
    /// cards holding a hidden one): `step` refuses with it as with
    /// `halted`. Taken at every `step`; only one thread plays a game.
    unknowable: std::cell::RefCell<Option<Rejected>>,
    /// Whether a hidden card in a graveyard is presumed to have no ability
    /// that works there (`presume_graveyard_inert`), and each card that
    /// has been.
    presume_inert: bool,
    presumed: OrdSet<CardId>,
    /// The timestamp each card got as it was last put into a graveyard
    /// (CR 613.7d), which a static of it that functions there has (CR
    /// 613.7a). Every card in a graveyard has one.
    graveyard_stamps: OrdMap<CardId, model::Timestamp>,
    /// The graveyard timestamp of the card each ability on the stack that
    /// functions only in its graveyard was activated from, by the ability's
    /// `seq`: "this card" is that object and no later one (CR 400.7).
    graveyard_activated: OrdMap<u32, model::Timestamp>,
    /// The graveyard timestamp of the card each permanent that died
    /// became there, so an ability of the permanent finds that object and
    /// no later one (CR 400.7e).
    died_as: OrdMap<ObjectId, model::Timestamp>,
    /// Libraries an instruction shuffled this turn.
    shuffled: u32,
    /// Cards returned to a hand this turn: permanents, by a cost or an
    /// instruction, and a card in a graveyard an instruction targeted.
    returned: u32,
    /// Permanents transformed this turn.
    transformed: u32,
    /// The cards milled this turn, in order (CR 701.17a).
    milled: Vector<CardId>,
    /// The cards milled in the step being taken, which `reveal_milled`
    /// may name out of the presumption they were taken on.
    milled_now: Vector<CardId>,
    /// Every set of copiable values a copy effect made this game, which
    /// `Printed::Copy` and `CardEntry::copy` name.
    copies: Vector<Arc<Known>>,
    /// Tokens created this turn.
    created: u32,
    /// Cards discarded this turn by an instruction that chose none of
    /// them ("discards all cards with that name").
    discarded: u32,
    /// The abilities limited to once each turn activated this turn, by
    /// their permanent and index (CR 602.5b).
    used: OrdSet<(ObjectId, u16)>,
    /// The spells on the stack that mana was spent on that makes them
    /// uncounterable (CR 106.6, Cavern of Souls). A card put on the stack
    /// is a new object (CR 400.7) and leaves it.
    spent_uncounterable: OrdSet<CardId>,
    /// The permanents a loyalty ability of was activated this turn (CR
    /// 606.3), each of its object (CR 400.7).
    loyal: OrdSet<ObjectId>,
    /// The power-up abilities activated this game, each of its object (CR
    /// 702.193a), which a permanent that enters again is a new one of
    /// (CR 400.7).
    powered_up: OrdSet<(ObjectId, u16)>,
    /// The counters each permanent that left had as it last existed, for
    /// an ability of its that counts them (CR 608.2h, 113.7a).
    last_known: OrdMap<ObjectId, LastKnown>,
    exile: Vector<CardId>,
    /// The timestamp each card in exile got entering it, a new object
    /// each time (CR 400.7).
    exile_stamps: OrdMap<CardId, Timestamp>,
    /// The cards in exile an object's own abilities put there, each with
    /// that object, for the abilities linked to them (CR 607.2a). A card
    /// exiled again loses its link, so one counts only while it is in
    /// `exile` from that exile.
    exiled_with: OrdMap<CardId, ObjectId>,
    /// The cards exiled face down, which no player may look at and which
    /// have no characteristics there (CR 406.3, 406.3a). One exiled again
    /// is a new object, face up unless that exile says otherwise.
    exiled_face_down: OrdSet<CardId>,
    /// Each card exiled "until" this permanent leaves the battlefield,
    /// which returns it then to the zone it was exiled from (CR 610.3).
    exiled_until: OrdMap<CardId, (ObjectId, ExiledFrom)>,
    /// Adventurer cards exiled as their Adventure resolved, each with the
    /// player who may cast it from exile while it stays there (CR 715.3d).
    adventuring: OrdMap<CardId, PlayerId>,
    /// Each prepared permanent's copy of its prepare spell, in exile,
    /// with that permanent (CR 722.3a, 722.3c).
    prepared: OrdMap<CardId, ObjectId>,
    /// Suspended cards, in exile, and the time counters on each (CR
    /// 702.62b).
    suspended: OrdMap<CardId, u32>,
    /// Plotted cards, in exile, and the turn each became plotted (CR
    /// 702.170a, 702.170d).
    plotted: OrdMap<CardId, u32>,
    /// Cards in exile a player may play (Escape to the Wilds) or cast
    /// (Cruelclaw's Heist), CR 611.2a. It ends with its duration, or once
    /// the card leaves exile (CR 400.7).
    may_play: OrdMap<CardId, MayPlay>,
    /// The additional lands each player may play this turn, from a spell
    /// or ability, not a static's (CR 305.2), ending in cleanup (CR
    /// 514.2).
    extra_lands_this_turn: OrdMap<PlayerId, u32>,
    /// Creature spells cast by suspend, which have haste as permanents
    /// (CR 702.62a).
    hasty: OrdSet<CardId>,
    /// Spells cast for their evoke cost, and the permanents they became,
    /// which evoke's trigger sacrifices (CR 702.74a).
    evoked: OrdSet<CardId>,
    /// Permanents that were kicked spells, as their abilities can read
    /// (CR 400.7d, 702.33d).
    kicked: OrdSet<CardId>,
    /// Spells on the stack whose buyback was paid (CR 702.27a), which go
    /// to their owner's hand as they resolve.
    bought_back: OrdSet<CardId>,
    /// The division of damage announced for each spell on the stack that
    /// divides it (CR 601.2d), by target slot, 0 for a slot left empty.
    divided: OrdMap<CardId, Vector<u32>>,
    /// Each replacement of a life gain applied this game, in order (CR
    /// 614.1a): not the other replacements the engine applies (a skipped
    /// draw step, prevented damage), which the replay never matches.
    replaced: Vector<Replaced>,
    /// Cards madness exiled as they were discarded (CR 702.35a), read only
    /// while the trigger it gave each is waiting, on the stack or
    /// resolving.
    madness: OrdSet<CardId>,
    /// The card whose madness trigger is casting it, the trigger done once
    /// the cast is (CR 608.2g).
    cast_resolving: Option<CardId>,
    /// The spell or ability resolving as a card is cast from a hand by
    /// its instruction, which goes on resolving once the cast is done (CR
    /// 608.2g: Electrodominance).
    cast_then: Option<Box<Resuming>>,
    command: Vector<CardId>,
    /// How many times each commander has been cast from the command zone
    /// (CR 903.8).
    commander_casts: OrdMap<CardId, u32>,
    /// Commanders put into a graveyard or exile since state-based actions
    /// were last checked (CR 903.9a).
    commanders_moved: Vector<CardId>,
    /// The game as it was before the spell being cast was proposed, to
    /// return to if the cast is cancelled (CR 733.1).
    before_cast: Option<Box<Game>>,
    turn: u32,
    active: PlayerId,
    step: Step,
    waiting: Waiting,
    /// Where the setup's shuffles left it, for mulligans and, later,
    /// searches.
    rng: Rng,
}

/// Which rules set up the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// CR 903: commanders in the command zone, 40 life.
    Commander,
    /// A two-player constructed game: 20 life (CR 103.4), no command zone.
    Constructed,
}

/// How a game starts.
#[derive(Clone, Debug)]
pub struct Setup {
    pub format: Format,
    /// In turn order, the starting player first (who starts is agreed
    /// outside the game, CR 103.1).
    pub decks: Vec<DeckCards>,
    /// Whether players are asked to mulligan (CR 103.5). Without, everyone
    /// keeps their seven, as a scripted test wants.
    pub mulligans: bool,
    /// The shuffles' seed: a game replays from its seed and its answers.
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupError {
    NoPlayers,
    /// Only Commander has commanders (CR 903.3).
    CommanderOutsideCommander,
    /// A companion revealed is a card with a companion ability (CR
    /// 702.139a).
    NotACompanion(String),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SetupError::NoPlayers => f.write_str("a game has at least one player"),
            SetupError::CommanderOutsideCommander => {
                f.write_str("a deck has a commander outside a Commander game")
            }
            SetupError::NotACompanion(name) => {
                write!(
                    f,
                    "{name} is revealed as a companion without a companion ability"
                )
            }
        }
    }
}

/// Why a card can't be named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unnameable {
    /// It isn't hidden: it is this card.
    AlreadyKnown(String),
    /// It was cast face down, so it is a card with a morph ability the
    /// engine runs, and this card isn't (CR 702.37c).
    NotMorph(String),
    /// It was in a graveyard hidden, presumed to have no ability that works
    /// there (`Game::presume_graveyard_inert`), and this card may have one
    /// (`Known::may_work_in_graveyard`).
    WorksInGraveyard(String),
}

impl Game {
    /// A game of Commander between these decks, the first starting, every
    /// player keeping their seven.
    pub fn new(decks: Vec<DeckCards>, seed: u64) -> Game {
        Game::start(Setup {
            format: Format::Commander,
            decks,
            mulligans: false,
            seed,
        })
        .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Each player puts their commander in the command zone (CR 903.6),
    /// shuffles the rest into their library (CR 103.3), sets their life (CR
    /// 103.4, 903.7) and draws seven (CR 103.5). Then the mulligans, if
    /// asked, and the first turn begins.
    pub fn start(setup: Setup) -> Result<Game, SetupError> {
        if setup.decks.is_empty() {
            return Err(SetupError::NoPlayers);
        }
        let commander = setup.format == Format::Commander;
        if !commander && setup.decks.iter().any(|d| !d.commander.is_empty()) {
            return Err(SetupError::CommanderOutsideCommander);
        }
        let mut cards = Vector::new();
        let mut players = Vec::new();
        let mut command = Vector::new();
        let mut rng = Rng(setup.seed);
        for (p, deck) in setup.decks.into_iter().enumerate() {
            let owner = PlayerId(p as u8);
            let identity = (!deck.commander.is_empty()).then(|| {
                let colors: BTreeSet<Color> = deck
                    .commander
                    .iter()
                    .flat_map(|c| c.identity.iter().copied())
                    .collect();
                colors.into_iter().collect()
            });
            let mut add = |face: Face, commander: bool| {
                cards.push_back(CardEntry {
                    owner,
                    commander,
                    made: Made::Card,
                    face,
                    copy: None,
                });
                CardId(cards.len() as u32 - 1)
            };
            let known = Face::of;
            for c in deck.commander {
                command.push_back(add(known(c), true));
            }
            let mut library: Vector<CardId> = deck
                .library
                .into_iter()
                .map(|c| add(known(c), false))
                .collect();
            for _ in 0..deck.hidden {
                library.push_back(add(Face::Hidden, false));
            }
            rng.shuffle(&mut library);
            let companion = match deck.companion {
                Some(c) if is_companion(&c) => Some(add(known(c), false)),
                Some(c) => return Err(SetupError::NotACompanion(c.name)),
                None => None,
            };
            let starting_life = if commander {
                COMMANDER_LIFE
            } else {
                STARTING_LIFE
            };
            players.push(Player {
                life: starting_life,
                starting_life,
                library,
                hand: Vector::new(),
                graveyard: Vector::new(),
                pool: ManaPool::default(),
                held: BTreeMap::new(),
                lands_played: 0,
                drew_from_empty: false,
                turn_began: None,
                last_turn: None,
                lost_life: false,
                poison: 0,
                gained_life: 0,
                citys_blessing: false,
                drawn: Vector::new(),
                identity,
                mulligans: 0,
                kept: !setup.mulligans,
                left: false,
                companion,
            });
        }
        let mut game = Game {
            cards,
            players,
            battlefield: State::default(),
            permanents: OrdMap::new(),
            stack: Vector::new(),
            pending: Vector::new(),
            abilities: 0,
            last_resolved: None,
            fizzled: Vector::new(),
            unstunned: Vector::new(),
            exerted: Vector::new(),
            entering: None,
            combat: None,
            until_end_of_turn: Vec::new(),
            damage_multipliers: Vec::new(),
            unpreventable: false,
            cant_cast: OrdSet::new(),
            shields: Vec::new(),
            next_shields: Vec::new(),
            prevented: Vector::new(),
            exile_if_dies: Vec::new(),
            cant_be_blocked: Vec::new(),
            delayed: Vector::new(),
            wards: Vector::new(),
            countered: Vector::new(),
            last_known: OrdMap::new(),
            cost_sacrificed: OrdMap::new(),
            bottomed: 0,
            left_this_turn: Vector::new(),
            together: None,
            died_together: Vec::new(),
            lost_together: None,
            cast_this_turn: Vector::new(),
            halted: None,
            unknowable: Default::default(),
            presume_inert: false,
            presumed: OrdSet::new(),
            graveyard_stamps: OrdMap::new(),
            graveyard_activated: OrdMap::new(),
            died_as: OrdMap::new(),
            returned: 0,
            transformed: 0,
            milled: Vector::new(),
            milled_now: Vector::new(),
            copies: Vector::new(),
            shuffled: 0,
            created: 0,
            discarded: 0,
            used: OrdSet::new(),
            spent_uncounterable: OrdSet::new(),
            loyal: OrdSet::new(),
            powered_up: OrdSet::new(),
            exile: Vector::new(),
            exile_stamps: OrdMap::new(),
            exiled_with: OrdMap::new(),
            exiled_face_down: OrdSet::new(),
            exiled_until: OrdMap::new(),
            adventuring: OrdMap::new(),
            prepared: OrdMap::new(),
            suspended: OrdMap::new(),
            plotted: OrdMap::new(),
            may_play: OrdMap::new(),
            extra_lands_this_turn: OrdMap::new(),
            hasty: OrdSet::new(),
            evoked: OrdSet::new(),
            bought_back: OrdSet::new(),
            divided: OrdMap::new(),
            replaced: Vector::new(),
            kicked: OrdSet::new(),
            madness: OrdSet::new(),
            cast_resolving: None,
            cast_then: None,
            command,
            commander_casts: OrdMap::new(),
            commanders_moved: Vector::new(),
            before_cast: None,
            turn: 0,
            active: PlayerId(0),
            step: Step::Untap,
            waiting: Waiting::Over(Outcome::Draw),
            rng,
        };
        for p in 0..game.players.len() {
            for _ in 0..HAND_SIZE {
                game.draw(PlayerId(p as u8));
            }
        }
        game.declare_from(0, Vec::new());
        Ok(game)
    }

    /// CR 103.5: the next player from `from` in turn order who hasn't kept
    /// declares; once all have, those taking a mulligan take it at once,
    /// and with no one taking one the first turn begins.
    fn declare_from(&mut self, from: usize, taking: Vec<PlayerId>) {
        if let Some(p) = (from..self.players.len()).find(|p| !self.players[*p].kept) {
            self.waiting = Waiting::Mulligan {
                player: PlayerId(p as u8),
                taking,
            };
            return;
        }
        if taking.is_empty() {
            return self.opening_hand_from(0);
        }
        for p in &taking {
            let player = &mut self.players[p.0 as usize];
            let hand = std::mem::take(&mut player.hand);
            player.library.append(hand);
            player.mulligans += 1;
            let mut library = std::mem::take(&mut player.library);
            self.rng.shuffle(&mut library);
            self.players[p.0 as usize].library = library;
            for _ in 0..HAND_SIZE {
                self.draw(*p);
            }
        }
        self.bottom_next(taking);
    }

    /// CR 103.6: once the mulligans are done, each player from `from` in
    /// turn order, the starting player first, who may take an action
    /// with a card of their opening hand is asked; then the first turn
    /// begins.
    fn opening_hand_from(&mut self, from: usize) {
        for p in from..self.players.len() {
            let Decision::OpeningHand { cards, .. } = ({
                self.waiting = Waiting::OpeningHand {
                    player: PlayerId(p as u8),
                };
                self.decision()
            }) else {
                unreachable!("asking for the opening hand")
            };
            if !cards.is_empty() {
                return;
            }
        }
        self.begin_turn(PlayerId(0))
    }

    /// What a card lets its owner do from their opening hand (CR 103.6),
    /// if it is known and the engine runs it.
    fn opening(&self, c: CardId) -> Option<&Opening> {
        self.known(c)
            .and_then(|k| k.runs.as_ref().ok())
            .and_then(|r| r.opening.as_ref())
    }

    /// Whether a permanent `q` controls says `what` of them and has that
    /// ability now: hexproof (CR 702.11c), shroud (CR 702.18a), a draw
    /// step skipped (CR 614.10), all damage to them prevented (CR 615.1a).
    fn you_have(&self, q: PlayerId, what: ForYou) -> bool {
        self.characteristics().iter().any(|(id, c)| {
            c.controller == q
                && self
                    .known(self.permanents[id].card)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|r| {
                        r.for_you
                            .iter()
                            .any(|(n, w)| *w == what && c.abilities.contains(&Ability::Unread(*n)))
                    })
        })
    }

    /// `q` gains `n` life (CR 119.3), each "gain that much life plus 1
    /// instead" of a permanent of theirs applied (CR 614.1a), none to a
    /// gain of 0 (CR 119.10). Adding to it is the only such replacement
    /// the engine reads, so the order they apply in, the affected
    /// player's choice (CR 616.1), can't change the total.
    fn gain_life(&mut self, q: PlayerId, n: u32) {
        if n == 0 {
            return;
        }
        let mut more = 0;
        let mut applied = Vec::new();
        for (id, c) in self.characteristics().iter() {
            if c.controller != q {
                continue;
            }
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for (k, w) in &runs.for_you {
                if let ForYou::GainLifePlus(plus) = w {
                    if c.abilities.contains(&Ability::Unread(*k)) {
                        more += plus;
                        applied.push(Replaced {
                            source: self.permanents[id].card,
                            player: q,
                        });
                    }
                }
            }
        }
        self.replaced.extend(applied);
        let player = &mut self.players[q.0 as usize];
        player.life += (n + more) as i32;
        player.gained_life += n + more;
    }

    /// Whether `card`'s text has a replacement effect the engine records
    /// in `replaced` as it applies it: a life gain's.
    pub fn reads_replacement(&self, card: CardId) -> bool {
        self.known(card)
            .and_then(|k| k.runs.as_ref().ok())
            .is_some_and(|runs| {
                runs.for_you
                    .iter()
                    .any(|(_, w)| matches!(w, ForYou::GainLifePlus(_)))
            })
    }

    /// Each replacement of a life gain applied this game, in the order
    /// they applied.
    pub fn replaced(&self) -> &Vector<Replaced> {
        &self.replaced
    }

    /// Every amount of damage prevented this game, in order (CR 615.6).
    pub fn prevented(&self) -> &Vector<Prevented> {
        &self.prevented
    }

    /// Whether `p`'s next draw step is skipped (CR 614.10), as a
    /// permanent of theirs says now.
    pub fn skips_draw_step(&self, p: PlayerId) -> bool {
        self.you_have(p, ForYou::SkipDrawStep)
    }

    /// CR 103.5, 103.5c: each player who took a mulligan puts one card on
    /// the bottom for each they have taken, the first free in a
    /// multiplayer game. A player whose opening hand would be no cards
    /// takes no more.
    fn bottom_next(&mut self, mut rest: Vec<PlayerId>) {
        while !rest.is_empty() {
            let p = rest.remove(0);
            let free = u32::from(self.players.len() > 2);
            let player = &mut self.players[p.0 as usize];
            let count = player.mulligans.saturating_sub(free) as usize;
            if count >= HAND_SIZE {
                player.kept = true;
            }
            let count = count.min(player.hand.len());
            if count > 0 {
                self.waiting = Waiting::Bottom {
                    player: p,
                    count,
                    then: rest,
                };
                return;
            }
        }
        self.declare_from(0, Vec::new());
    }

    pub fn turn(&self) -> u32 {
        self.turn
    }
    pub fn active(&self) -> PlayerId {
        self.active
    }
    pub fn step_now(&self) -> Step {
        self.step
    }
    pub fn players(&self) -> &[Player] {
        &self.players
    }
    pub fn player(&self, p: PlayerId) -> &Player {
        &self.players[p.0 as usize]
    }
    /// The card's text, or `None` while it is hidden; of a permanent that
    /// is a copy, the copiable values it has (CR 707.2), whose name is
    /// what it is called.
    pub fn card(&self, c: CardId) -> Option<&CardText> {
        let entry = &self.cards[c.0 as usize];
        if let Some(k) = entry.copy {
            return Some(&self.copies[k.0 as usize].text);
        }
        match &entry.face {
            Face::Two(two, _) => Some(&two.text),
            face => face.up().map(|k| &k.text),
        }
    }
    /// What the card is now: the copiable values a copy effect gave its
    /// permanent, or else the face of the card that is up (CR 707.2,
    /// 712.8).
    fn known(&self, c: CardId) -> Option<&Known> {
        self.known_arc(c).map(|k| &**k)
    }
    fn known_arc(&self, c: CardId) -> Option<&Arc<Known>> {
        let entry = &self.cards[c.0 as usize];
        match entry.copy {
            Some(k) => Some(&self.copies[k.0 as usize]),
            None => entry.face.up(),
        }
    }
    /// Whether the engine knows the card's text: not a hidden card.
    fn seen(&self, c: CardId) -> bool {
        self.cards[c.0 as usize].face.up().is_some()
    }

    /// The text the card's abilities are printed on now.
    pub fn printed_up(&self, c: CardId) -> Printed {
        match self.cards[c.0 as usize].copy {
            Some(k) => Printed::Copy(k),
            None => Printed::Face(self.side_up(c)),
        }
    }
    /// What a cast of `c` by its front, as `known`, evaluates: a split
    /// card's left half, not its halves together, which no cast is (CR
    /// 709.3a); a back half, or any other card, as it is.
    fn evaluated<'a>(&'a self, c: CardId, known: &'a Known) -> &'a Known {
        match self.two_faces(c) {
            Some(two) if two.layout == TwoFaced::Split && std::ptr::eq(known, &*two.card) => {
                &two.front
            }
            _ => known,
        }
    }
    /// A two-faced card's faces.
    fn two_faces(&self, c: CardId) -> Option<&TwoFaces> {
        match &self.cards[c.0 as usize].face {
            Face::Two(two, _) => Some(two),
            _ => None,
        }
    }
    /// Which side of a two-faced card is up; a card with one face's is
    /// its front.
    pub fn side_up(&self, c: CardId) -> Side {
        match &self.cards[c.0 as usize].face {
            Face::Two(_, Up::Face(side)) => *side,
            _ => Side::Front,
        }
    }
    /// Turn a two-faced card's `side` up, as it is cast or played (CR
    /// 709.3, 712.11b, 712.12) or transforms. A card with one face has
    /// only its front.
    fn turn_up(&mut self, c: CardId, side: Side) {
        if let Face::Two(_, up) = &mut self.cards[c.0 as usize].face {
            *up = Up::Face(side);
        }
    }
    /// A two-faced card leaving the stack or the battlefield has its
    /// card's characteristics again (CR 709.4, 712.8a, 715.4).
    fn turn_to_card(&mut self, c: CardId) {
        if let Face::Two(_, up) = &mut self.cards[c.0 as usize].face {
            *up = Up::Card;
        }
    }
    /// Name a hidden card (the module's "Hidden cards"). A card already
    /// known keeps what it is, and one cast face down is a card with
    /// morph.
    pub fn reveal(&mut self, c: CardId, text: CardText) -> Result<(), Unnameable> {
        if let Some(k) = self.known(c) {
            return Err(Unnameable::AlreadyKnown(k.text.name.clone()));
        }
        let face_down = self.permanents.values().any(|p| p.card == c && p.face_down)
            || self.stack.iter().any(
                |o| matches!(o, StackObject::Spell { card, via: Via::FaceDown, .. } if *card == c),
            );
        let face = Face::of(text);
        let k = face.up().expect("named");
        if face_down && k.morph.is_none() {
            return Err(Unnameable::NotMorph(k.text.name.clone()));
        }
        if self.presumed.contains(&c) && k.may_work_in_graveyard() {
            return Err(Unnameable::WorksInGraveyard(k.text.name.clone()));
        }
        self.cards[c.0 as usize].face = face;
        Ok(())
    }
    /// Name `c`, milled hidden in the step just taken (CR 701.17a), as
    /// `text`. Hidden, it was presumed to have no ability in the graveyard
    /// for the rest of that step only. One whose ability may have worked
    /// there in that time, or would have triggered on its going there
    /// (CR 113.6k), breaks the presumption, as `reveal` says. Any other
    /// leaves it: its graveyard ability is the engine's from here, and the
    /// game relied on the presumption in nothing. A card the engine can't
    /// run is refused there as a known one is (`refused_in_graveyard`).
    pub fn reveal_milled(&mut self, c: CardId, text: CardText) -> Result<(), Unnameable> {
        if !self.milled_now.contains(&c) {
            return self.reveal(c, text);
        }
        if let Some(k) = self.known(c) {
            return Err(Unnameable::AlreadyKnown(k.text.name.clone()));
        }
        let face = Face::of(text);
        let k = face.up().expect("named");
        let worked = match &k.runs {
            Err(_) => k.says_goes_to_graveyard(),
            Ok(_) => k.may_work_in_graveyard(),
        };
        if worked {
            return Err(Unnameable::WorksInGraveyard(k.text.name.clone()));
        }
        self.presumed.remove(&c);
        self.cards[c.0 as usize].face = face;
        Ok(())
    }

    /// Presume each card no one has named in a graveyard, now and later,
    /// has no ability that works there (CR 113.6), rather than refuse to
    /// go on with one (the module's "Hidden cards"). The caller's
    /// presumption, which the game records (`presumed`).
    pub fn presume_graveyard_inert(&mut self) {
        self.presume_inert = true;
        self.presume();
    }
    /// The cards taken on that presumption, while they were hidden in a
    /// graveyard: named since or not.
    pub fn presumed(&self) -> &OrdSet<CardId> {
        &self.presumed
    }
    /// Naming `c` as `k` breaks the presumption it was taken on: the
    /// refusal, as `reveal`'s `Unnameable::WorksInGraveyard`.
    fn breaks_presumption(&self, c: CardId, k: &Known) -> Option<Rejected> {
        (self.presumed.contains(&c) && k.may_work_in_graveyard()).then(|| Rejected::Refused {
            card: k.text.name.clone(),
            refusal: Unrunnable::new(
                "a card presumed to have no ability in a graveyard",
                "it was in a graveyard no one named, presumed to have no ability that works \
                 there, and it may have one",
            ),
        })
    }
    /// Whether `owner` has shown a card with an ability that says it works
    /// while the card is in a graveyard (CR 113.6b: Anger's haste, Wonder's
    /// flying). Such a static changes what a creature can do without the
    /// log ever printing it, so a missing flying or trample never conflicts
    /// with a later line, and a hidden card of that player's in a graveyard
    /// may be another copy: the presumption that it has no such ability
    /// doesn't hold.
    fn shows_graveyard_static(&self, owner: PlayerId) -> bool {
        (0..self.cards.len()).any(|i| {
            let c = CardId(i as u32);
            self.owner(c) == owner && self.known(c).is_some_and(|k| k.in_graveyard)
        })
    }
    fn presume(&mut self) {
        if !self.presume_inert {
            return;
        }
        let hidden: Vec<CardId> = self
            .players
            .iter()
            .flat_map(|p| &p.graveyard)
            .copied()
            .filter(|c| self.known(*c).is_none())
            .collect();
        self.presumed.extend(hidden);
    }
    /// Whether one of these cards is hidden: then what reads them by what
    /// they are can't, and `unknowable` says so for `step` to refuse.
    fn unread(&self, cards: impl IntoIterator<Item = CardId>, card: &str, node: &str) -> bool {
        if !cards.into_iter().any(|c| self.known(c).is_none()) {
            return false;
        }
        self.unknowable
            .borrow_mut()
            .get_or_insert_with(|| Rejected::Refused {
                card: card.to_string(),
                refusal: Unrunnable::new(
                    node,
                    "reads the cards in a graveyard by what they are, and one of them is hidden",
                ),
            });
        true
    }
    /// How many cards the game has, every `CardId` below it.
    pub fn card_count(&self) -> usize {
        self.cards.len()
    }
    pub fn owner(&self, c: CardId) -> PlayerId {
        self.cards[c.0 as usize].owner
    }
    pub fn command(&self) -> &Vector<CardId> {
        &self.command
    }
    pub fn exile(&self) -> &Vector<CardId> {
        &self.exile
    }
    /// The suspended cards in exile and the time counters on each (CR
    /// 702.62b).
    pub fn suspended(&self) -> &OrdMap<CardId, u32> {
        &self.suspended
    }
    /// The plotted cards in exile and the turn each became plotted (CR
    /// 702.170a). One that left exile is no longer plotted.
    pub fn plotted(&self) -> impl Iterator<Item = (CardId, u32)> + '_ {
        self.plotted
            .iter()
            .filter(|(c, _)| self.exile.contains(c))
            .map(|(c, t)| (*c, *t))
    }
    /// The cards in exile `p` may play until the end of their next turn
    /// (CR 611.2a). One that left exile is no longer one (CR 400.7).
    pub fn may_play(&self, p: PlayerId) -> impl Iterator<Item = CardId> + '_ {
        self.may_play
            .iter()
            .filter(move |(c, m)| m.player == p && self.exile.contains(c))
            .map(|(c, _)| *c)
    }

    /// The cards in exile `p` may play as lands (CR 305.2a): those whose
    /// permission is to play, not only to cast (CR 116.2a, 601.3).
    pub fn may_play_lands(&self, p: PlayerId) -> impl Iterator<Item = CardId> + '_ {
        self.may_play(p).filter(|c| self.may_play[c].lands)
    }
    /// Whether the card has suspend (CR 702.62a).
    pub fn has_suspend(&self, c: CardId) -> bool {
        self.known(c)
            .and_then(|k| k.runs.as_ref().ok())
            .is_some_and(|r| r.suspend.is_some())
    }
    /// Whether the "may" waiting is a suspended card's, cast as its last
    /// time counter was removed (CR 702.62a).
    pub fn may_cast_suspended(&self) -> bool {
        matches!(&self.waiting, Waiting::May { at, .. }
            if matches!(at.what, Instructions::Triggered(_, TriggerOf::Suspend(true))))
    }
    /// The cards madness exiled as they were discarded, whose triggers
    /// haven't resolved (CR 702.35a).
    pub fn madness_exiled(&self) -> impl Iterator<Item = CardId> + '_ {
        // One whose trigger was countered (Stifle) or left with its
        // controller stays exiled, with no trigger to come.
        let live = |c: CardId| {
            let Some(n) = self.madness_trigger(c) else {
                return false;
            };
            let ability = TriggerOf::Printed(Printed::Face(Side::Front), n);
            self.pending
                .iter()
                .any(|p| p.source == c && p.ability == ability)
                || self.stack.iter().any(|o| {
                    matches!(o, StackObject::Trigger { source, ability: a, .. }
                        if *source == c && *a == ability)
                })
                || matches!(&self.waiting, Waiting::May { at, .. }
                    if at.what == Instructions::Triggered(c, ability))
        };
        self.madness.iter().copied().filter(move |c| live(*c))
    }
    /// What the "may" waiting would have its player do, as lowered.
    pub fn waiting_may(&self) -> Option<&[Effect]> {
        let Waiting::May { at, .. } = &self.waiting else {
            return None;
        };
        let (k, outer) = at.next.split_last()?;
        let mut list: &[Effect] = &self.program(at.what).effects;
        for j in outer {
            list = list.get(*j)?.inner()?;
        }
        match list.get(*k)? {
            Effect::May(_, then) => Some(then),
            _ => None,
        }
    }
    /// Whether the "may" waiting is madness's, to cast the card it exiled
    /// for its madness cost (CR 702.35a).
    pub fn may_cast_madness(&self) -> bool {
        matches!(&self.waiting, Waiting::May { at, .. }
            if matches!(at.what, Instructions::Triggered(c, TriggerOf::Printed(_, n))
                if self.madness_trigger(c) == Some(n)))
    }
    /// The adventurer cards in exile `p` may cast, their Adventure having
    /// resolved (CR 715.3d).
    pub fn adventuring(&self, p: PlayerId) -> impl Iterator<Item = CardId> + '_ {
        self.adventuring
            .iter()
            .filter(move |(c, q)| **q == p && self.exile.contains(c))
            .map(|(c, _)| *c)
    }
    /// The copies of prepare spells in exile `p` may cast: each of a
    /// prepared permanent `p` controls (CR 722.3c).
    pub fn prepared(&self, p: PlayerId) -> Vec<CardId> {
        let chars = self.characteristics();
        self.prepared
            .iter()
            .filter(|(c, o)| {
                self.exile.contains(c) && chars.get(o).is_some_and(|ch| ch.controller == p)
            })
            .map(|(c, _)| *c)
            .collect()
    }

    pub fn stack(&self) -> &Vector<StackObject> {
        &self.stack
    }

    /// Whether the top of the stack may draw a card as it resolves: a
    /// spell, an ability whose instructions say "draw" (a delayed one's
    /// counted too) or one with no instructions the engine runs. Outcaster
    /// Trailblazer's "add one mana of any color" can't.
    pub fn top_may_draw(&self) -> bool {
        fn draws(effects: &[Effect]) -> bool {
            effects.iter().any(|e| match e {
                Effect::Draw { .. } => true,
                Effect::Delayed { effects, .. }
                | Effect::May(_, effects)
                | Effect::MayPayX { then: effects, .. }
                | Effect::MayPayMana { then: effects, .. }
                | Effect::IfCard { then: effects, .. }
                | Effect::IfChosen { then: effects, .. }
                | Effect::IfTarget { then: effects, .. }
                | Effect::IfThisTurn { then: effects, .. }
                | Effect::IfCheck { then: effects, .. }
                | Effect::Kicked { then: effects, .. }
                | Effect::Gifted { then: effects }
                | Effect::IfControl { then: effects, .. }
                | Effect::IfAmount { then: effects, .. }
                | Effect::Unless {
                    otherwise: effects, ..
                }
                | Effect::UnlessLife {
                    otherwise: effects, ..
                } => draws(effects),
                _ => false,
            })
        }
        let what = match self.stack.back() {
            Some(StackObject::Ability {
                source,
                printed,
                ability,
                x,
                mode,
                ..
            }) => Instructions::Activated(*source, *printed, *ability, *x, *mode),
            Some(StackObject::Trigger {
                source, ability, ..
            }) => Instructions::Triggered(*source, *ability),
            _ => return true,
        };
        let effects = &self.program(what).effects;
        effects.is_empty() || draws(effects)
    }
    /// What an Aura or Equipment on the battlefield is attached to.
    pub fn attached_to(&self, id: ObjectId) -> Option<ObjectId> {
        self.battlefield.objects.get(&id)?.attached_to
    }

    pub fn permanents(&self) -> &OrdMap<ObjectId, Permanent> {
        &self.permanents
    }
    /// Whether the card is a face-down spell on the stack (CR 708.4).
    pub fn face_down_on_stack(&self, c: CardId) -> bool {
        self.stack
            .iter()
            .any(|o| matches!(o, StackObject::Spell { card, via: Via::FaceDown, .. } if *card == c))
    }
    /// How many times this commander has been cast from the command zone.
    pub fn commander_casts(&self, c: CardId) -> u32 {
        self.commander_casts.get(&c).copied().unwrap_or(0)
    }
    /// Whether a known card's spell has a target slot a spell or an
    /// ability on the stack fills: in `mode` if it is modal and one is
    /// given, else in any.
    pub fn targets_the_stack(&self, c: CardId, mode: Option<Modes>) -> bool {
        let fills = |p: &Program| p.targets.iter().any(on_the_stack);
        self.known(c)
            .and_then(|k| k.runs.as_ref().ok())
            .and_then(|r| r.spell.as_ref())
            .is_some_and(|s| match mode {
                Some(k) => s.program(k).is_some_and(fills),
                None => s.programs().any(fills),
            })
    }

    /// Whether an activated ability of a known card has a target slot a
    /// spell or an ability on the stack fills.
    pub fn activation_targets_the_stack(&self, c: CardId) -> bool {
        self.known(c)
            .and_then(|k| k.runs.as_ref().ok())
            .is_some_and(|r| {
                r.activated
                    .values()
                    .flatten()
                    .flat_map(lower::Activated::programs)
                    .any(|p| p.targets.iter().any(on_the_stack))
            })
    }

    /// Whether the card is in exile face down (CR 406.3).
    pub fn exiled_face_down(&self, c: CardId) -> bool {
        self.exile.contains(&c) && self.exiled_face_down.contains(&c)
    }

    /// Whether the activation's cost discards its activator's hand (Bomat
    /// Courier's "Discard your hand").
    pub fn discards_hand(&self, a: &Activation) -> bool {
        let Ability::Unread(n) = a.ability else {
            return false;
        };
        self.permanents
            .get(&a.source)
            .and_then(|perm| self.known(perm.card))
            .and_then(|k| k.runs.as_ref().ok())
            .and_then(|r| r.activated.get(&n))
            .is_some_and(|d| d.as_ref().is_ok_and(|d| d.cost.discard_hand))
    }

    /// Whether the activation's effect is to untap its one target, and
    /// nothing else: Quirion Ranger's "Untap target creature."
    pub fn only_untaps_its_target(&self, a: &Activation) -> bool {
        let Ability::Unread(n) = a.ability else {
            return false;
        };
        self.permanents
            .get(&a.source)
            .and_then(|perm| self.known(perm.card))
            .and_then(|k| k.runs.as_ref().ok())
            .and_then(|r| r.activated.get(&n))
            .is_some_and(|d| {
                d.as_ref().is_ok_and(|d| {
                    d.program.targets.len() == 1
                        && matches!(
                            d.program.effects.as_slice(),
                            [Effect::Untap(lower::On::One(Obj::Target(0)))]
                        )
                })
            })
    }

    /// Whether the permanent has an activated ability that adds mana and
    /// draws and would be a mana ability but for the draw, which CR 605.1a
    /// makes none (Chromatic Sphere's "Add one mana of any color. Draw a
    /// card."): no target and no loyalty cost.
    pub fn adds_mana_and_draws(&self, o: ObjectId) -> bool {
        self.permanents
            .get(&o)
            .and_then(|perm| self.known(perm.card))
            .and_then(|k| k.runs.as_ref().ok())
            .is_some_and(|r| {
                r.activated.values().any(|d| {
                    d.as_ref().is_ok_and(|d| {
                        let e = &d.program.effects;
                        d.program.targets.is_empty()
                            && d.cost.loyalty.is_none()
                            && e.iter()
                                .any(|e| matches!(e, Effect::AddMana(_) | Effect::AddManaOf(_)))
                            && e.iter().any(|e| matches!(e, Effect::Draw { .. }))
                    })
                })
            })
    }

    /// Whether a mana activation costs only its source's {T}: no mana,
    /// life, damage, counter, sacrifice or other permanent tapped. An
    /// intrinsic one, a basic land's (CR 305.6), is only that.
    pub fn costs_only_its_tap(&self, m: &ManaActivation) -> bool {
        if !m.taps_source
            || m.sacrifices.is_some()
            || !m.taps.is_empty()
            || m.pays != ManaPool::default()
        {
            return false;
        }
        match self.mana_def(m.source, m.ability) {
            Some(d) => {
                d.tap
                    && d.life == 0
                    && d.mana.is_none()
                    && d.damage_to_you == 0
                    && d.counter.is_none()
                    && d.remove_counter.is_none()
                    && d.sacrifice.is_none()
                    && d.tap_others.is_none()
                    && !d.sacrificed_when_none
            }
            None => matches!(m.ability, Ability::Intrinsic(_)),
        }
    }

    /// The permanent whose ability is on top of the stack, if its
    /// instructions remove counters of this kind from it: Thing in the
    /// Ice's "remove an ice counter from this creature". Gone if it left.
    pub fn top_removes_its_own_counters(&self, kind: &Counter) -> Option<ObjectId> {
        fn removes(effects: &[Effect], kind: &Counter) -> bool {
            effects.iter().any(|e| {
                matches!(e, Effect::RemoveCounters { on: lower::On::One(lower::Obj::Itself), counter, .. }
                    if counter == kind)
                    || e.inner().is_some_and(|then| removes(then, kind))
            })
        }
        let (what, object) = match self.stack.back()? {
            StackObject::Ability {
                source,
                printed,
                ability,
                x,
                mode,
                object,
                ..
            } => (
                Instructions::Activated(*source, *printed, *ability, *x, *mode),
                (*object)?,
            ),
            StackObject::Trigger {
                source,
                ability,
                object,
                ..
            } => (Instructions::Triggered(*source, *ability), (*object)?),
            StackObject::Spell { .. } => return None,
        };
        removes(&self.program(what).effects, kind).then_some(object)
    }

    /// The permanent the triggered ability on top of the stack sacrifices
    /// of itself as it resolves, Sanctum of Ugin's "you may sacrifice this
    /// land": the object it triggered from, gone if it left (CR 400.7).
    pub fn top_sacrifices_its_permanent(&self) -> Option<ObjectId> {
        let Some(StackObject::Trigger {
            source,
            object: Some(o),
            ability,
            ..
        }) = self.stack.back()
        else {
            return None;
        };
        ability.printed()?;
        let program = self.program(Instructions::Triggered(*source, *ability));
        sacrifices_itself(&program.effects).then_some(*o)
    }

    /// Whether the triggered ability on top of the stack asks, as it
    /// resolves, for permanents returned to hand to pay an "unless" (Rith's
    /// Grove's "sacrifice it unless you return a non-Lair land you control
    /// to its owner's hand"), and of which player (CR 118.12a).
    pub fn top_returns_unless(&self) -> Option<PlayerId> {
        let Some(StackObject::Trigger {
            source,
            controller,
            ability,
            ..
        }) = self.stack.back()
        else {
            return None;
        };
        ability.printed()?;
        let program = self.program(Instructions::Triggered(*source, *ability));
        let returns = program.effects.iter().any(|e| {
            matches!(
                e,
                Effect::Unless {
                    who: Who::You,
                    cost: lower::UnlessCost::Return(_),
                    ..
                }
            )
        });
        returns.then_some(*controller)
    }

    /// The loyalty costs of the loyalty abilities of a card of this text
    /// the engine runs (CR 606.2, 606.4).
    pub fn loyalty_costs(text: &CardText) -> Vec<lower::LoyaltyCost> {
        match &known(text.clone()).runs {
            Ok(runs) => runs
                .activated
                .values()
                .filter_map(|a| a.as_ref().ok()?.cost.loyalty)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// The loyalty cost of the ability an activation activates, if it is
    /// a loyalty ability (CR 606.2, 606.4).
    pub fn loyalty_cost(&self, a: &Activation) -> Option<lower::LoyaltyCost> {
        let Ability::Unread(n) = a.ability else {
            return None;
        };
        let perm = self.permanents.get(&a.source)?;
        let runs = self.known(perm.card)?.runs.as_ref().ok()?;
        runs.activated.get(&n)?.as_ref().ok()?.cost.loyalty
    }

    /// How many cards an instruction that chose none of them discarded
    /// this turn ("discards all cards with that name").
    pub fn discarded(&self) -> u32 {
        self.discarded
    }

    /// How many tokens have been created this turn.
    pub fn created(&self) -> u32 {
        self.created
    }

    /// How many cards an instruction has put on the bottom of a library
    /// this turn.
    pub fn bottomed(&self) -> u32 {
        self.bottomed
    }

    /// How many permanents have been returned to a hand this turn.
    pub fn returned(&self) -> u32 {
        self.returned
    }

    /// Whether the cards the game asks to be named were looked at and are
    /// revealed by an instruction of their own (Delver of Secrets's).
    pub fn looked_at_revealed(&self) -> bool {
        matches!(self.waiting, Waiting::Reveal { looked: true, .. })
    }

    /// Whether a triggered ability of the card's face up reveals cards it
    /// looked at ("You may reveal that card", Delver of Secrets's).
    pub fn reveals_looked_at(&self, c: CardId) -> bool {
        fn reveals(effects: &[Effect]) -> bool {
            effects
                .iter()
                .any(|e| matches!(e, Effect::Reveal { .. }) || e.inner().is_some_and(reveals))
        }
        self.known(c)
            .and_then(|k| k.runs.as_ref().ok())
            .is_some_and(|r| {
                r.triggered
                    .values()
                    .flat_map(lower::Triggered::programs)
                    .any(|p| reveals(&p.effects))
            })
    }

    /// Whether a triggered ability of the card may search for a card it
    /// reveals: Goblin Matron's "you may search your library for a Goblin
    /// card, reveal that card", whose "may" the line revealing it shows
    /// taken.
    pub fn may_search_revealing(&self, c: CardId) -> bool {
        fn reveals(effects: &[Effect]) -> bool {
            effects.iter().any(|e| {
                matches!(e, Effect::Search { reveals: true, .. }) || e.inner().is_some_and(reveals)
            })
        }
        self.known(c)
            .and_then(|k| k.runs.as_ref().ok())
            .is_some_and(|r| {
                r.triggered
                    .values()
                    .flat_map(lower::Triggered::programs)
                    .any(|p| {
                        p.effects.iter().any(|e| match e {
                            Effect::May(_, then) => reveals(then),
                            _ => false,
                        })
                    })
            })
    }

    /// How many permanents have transformed this turn.
    pub fn transformed(&self) -> u32 {
        self.transformed
    }

    /// The cards milled this turn, in the order they were milled (CR
    /// 701.17a), which a log's "mills" lines name.
    pub fn milled(&self) -> &Vector<CardId> {
        &self.milled
    }

    /// The name of the face a permanent's card has up: a two-faced
    /// card's face's, any other card's own.
    pub fn face_name(&self, c: CardId) -> Option<&str> {
        self.known(c).map(|k| k.text.name.as_str())
    }

    /// Every spell countered this game, oldest first, each with the card
    /// whose spell or ability countered it (CR 701.6a).
    pub fn countered(&self) -> &Vector<(CardId, CardId)> {
        &self.countered
    }

    /// How many libraries an instruction has shuffled this turn.
    pub fn shuffled(&self) -> u32 {
        self.shuffled
    }

    /// Whether the permanent has, or lacks, the counter `c` asks about
    /// (CR 122.1).
    fn has_counter(&self, id: ObjectId, c: &model::HasCounter) -> bool {
        let has = self
            .battlefield
            .objects
            .get(&id)
            .is_some_and(|o| match &c.kind {
                Some(k) => o.counters.get(k).is_some_and(|n| *n > 0),
                None => o.counters.values().any(|n| *n > 0),
            });
        has == c.with
    }

    /// How many counters of this kind are on the permanent, or were as it
    /// last existed (CR 608.2h).
    pub fn counters_on(&self, id: ObjectId, kind: &Counter) -> u32 {
        self.battlefield
            .objects
            .get(&id)
            .map(|o| &o.counters)
            .or_else(|| self.last_known.get(&id).map(|l| &l.counters))
            .and_then(|c| c.get(kind).copied())
            .unwrap_or(0)
    }

    /// What each permanent is now, through the layers (CR 613).
    pub fn characteristics(&self) -> BTreeMap<ObjectId, Chars> {
        characteristics(&self.layer_state())
    }

    /// The cards each chooser chose of their hand, exiled at once (CR
    /// 101.4, 701.13a), linked, as `ExileGraveyard`'s are, to the
    /// permanent whose ability exiled them, which only an ability of its
    /// own that counts them reads (CR 607.2a).
    fn exile_from_hands(&mut self, at: &Resuming, chosen: Vec<CardId>) {
        let linked = (!matches!(at.what, Instructions::Spell { .. }))
            .then_some(at.object)
            .flatten();
        for c in chosen {
            let owner = self.owner(c);
            self.players[owner.0 as usize].hand.keep(|x| *x != c);
            self.put_in_exile(c);
            if let Some(source) = linked {
                self.exiled_with.insert(c, source);
            }
        }
    }

    /// Put a card on top of its owner's graveyard (CR 404.1), a new object
    /// with a new timestamp (CR 400.7, 613.7d).
    /// Its "when this card is put into a graveyard from anywhere" triggers
    /// there, never looking back at where it was (CR 113.6k, 603.6c), controlled by
    /// its owner, a card in a graveyard having no controller (CR 108.4a, 603.3a).
    /// Its "from your library" triggers only from its owner's library.
    fn put_into_graveyard(&mut self, owner: PlayerId, card: CardId, from: Left) {
        self.players[owner.0 as usize].graveyard.push_back(card);
        // CR 903.9a: from anywhere, a countered spell's card too.
        self.commander_moved(card);
        let stamp = self.battlefield.stamp();
        self.graveyard_stamps.insert(card, stamp);
        // A hidden card is presumed or refused in the graveyard between
        // steps (`refused_in_graveyard`). One that leaves again within the
        // step goes by unchecked, its trigger here unseen.
        let Some(k) = self.known(card) else { return };
        let runs = match &k.runs {
            Ok(r) => r,
            Err(_) => {
                if k.says_goes_to_graveyard() {
                    self.halted.get_or_insert(Rejected::Refused {
                        card: k.text.name.clone(),
                        refusal: Unrunnable::new(
                            "an ability on its going to a graveyard, of a card the engine \
                             can't run",
                            "was put into a graveyard, which an ability of it triggers on \
                             or replaces (CR 113.6k, 614.1a), and the engine can't run the \
                             card",
                        ),
                    });
                }
                return;
            }
        };
        let went: Vec<u16> = runs
            .triggered
            .iter()
            .filter(|(_, t)| {
                t.event.parts().iter().any(|e| match e {
                    TriggerEvent::PutIntoGraveyardItself(lower::GoneFrom::Anywhere) => true,
                    TriggerEvent::PutIntoGraveyardItself(lower::GoneFrom::Library) => {
                        from == Left::Library
                    }
                    _ => false,
                })
            })
            .map(|(n, _)| *n)
            .collect();
        let printed = self.printed_up(card);
        for n in went {
            self.pending.push_back(Pending {
                source: card,
                object: None,
                ability: TriggerOf::Printed(printed, n),
                controller: owner,
                triggering: None,
                amount: None,
                player: None,
                ordered: false,
                exiled: None,
            });
        }
    }

    /// CR 903.9a: a commander put into a graveyard or exile, which its
    /// owner may put into the command zone the next time state-based
    /// actions are checked.
    fn commander_moved(&mut self, card: CardId) {
        if self.cards[card.0 as usize].commander {
            self.commanders_moved.push_back(card);
        }
    }

    /// Put a card into exile, a new object linked to none and plotted by
    /// nothing earlier (CR 400.7).
    fn put_in_exile(&mut self, card: CardId) {
        self.commander_moved(card);
        let stamp = self.battlefield.stamp();
        self.exile_stamps.insert(card, stamp);
        self.exiled_with.remove(&card);
        self.exiled_face_down.remove(&card);
        self.plotted.remove(&card);
        self.exiled_until.remove(&card);
        self.exile.push_back(card);
    }

    /// The battlefield with what else of the game a static's condition
    /// reads: the size of each graveyard and the cards exiled with each
    /// permanent. Cloning it is cheap, its maps
    /// being persistent.
    fn layer_state(&self) -> State {
        let mut state = self.battlefield.clone();
        state.graveyards = self
            .players
            .iter()
            .enumerate()
            .map(|(q, p)| (PlayerId(q as u8), p.graveyard.len() as u32))
            .collect();
        // Always, not only while a static reads it: a permanent that
        // would enter (`entering`) adds its own static after this state
        // is built, and may count a hand (Psychosis Crawler).
        state.hands = self
            .players
            .iter()
            .enumerate()
            .map(|(q, p)| (PlayerId(q as u8), p.hand.len() as u32))
            .collect();
        state.life_above_start = self
            .players
            .iter()
            .enumerate()
            .map(|(q, p)| {
                (
                    PlayerId(q as u8),
                    i64::from(p.life) - i64::from(p.starting_life),
                )
            })
            .collect();
        for (card, object) in self.exiled_with.iter() {
            if self.exile.contains(card) {
                *state.exiled_with.entry(*object).or_insert(0) += 1;
            }
        }
        state.entered_this_turn = self
            .permanents
            .iter()
            .filter(|(_, p)| p.entered == self.turn)
            .map(|(o, _)| *o)
            .collect();
        // CR 113.6b: Wonder's flying from its owner's graveyard. A hidden
        // card there has none the game runs; `refused_in_graveyard` says
        // when that can't be presumed.
        for (q, p) in self.players.iter().enumerate() {
            for c in &p.graveyard {
                let Some(Ok(runs)) = self.known(*c).map(|k| &k.runs) else {
                    continue;
                };
                if runs.lowered.graveyard_statics.is_empty() {
                    continue;
                }
                state.in_graveyard(
                    runs.lowered.chars.clone(),
                    PlayerId(q as u8),
                    runs.lowered.graveyard_statics.clone(),
                    self.graveyard_stamps[c],
                );
            }
        }
        // Only while something counts them: they are read every time the
        // layers are, and the layers are memoized on the whole state.
        let counts_graveyards = state
            .statics
            .values()
            .flat_map(|s| &s.ops)
            .any(|op| op.reads_graveyards());
        // A hidden card is left out here, and `uncounted_graveyard`
        // refuses the game while one is there.
        if counts_graveyards {
            state.graveyard_cards = self
                .players
                .iter()
                .enumerate()
                .flat_map(|(q, p)| p.graveyard.iter().map(move |c| (PlayerId(q as u8), *c)))
                .filter_map(|(q, c)| Some((q, self.known(c)?.printed.clone()?)))
                .collect();
        }
        state
    }

    /// A static on the battlefield that counts cards in graveyards
    /// (Tarmogoyf, Wight of the Reliquary) while one of them is a card the
    /// engine can't see: its power and toughness can't be known, and every
    /// answer would act on them (state-based actions, combat), so the game
    /// refuses to go on rather than count it low.
    fn uncounted_graveyard(&self) -> Option<Rejected> {
        let reads = |s: &model::StaticAbility| s.ops.iter().any(|op| op.reads_graveyards());
        if !self.battlefield.statics.values().any(reads) {
            return None;
        }
        let hidden = self
            .players
            .iter()
            .flat_map(|p| &p.graveyard)
            .any(|c| self.known(*c).and_then(|k| k.printed.as_ref()).is_none());
        if !hidden {
            return None;
        }
        let card = self
            .permanents
            .iter()
            .find(|(id, _)| {
                self.battlefield.objects[*id]
                    .printed
                    .abilities
                    .iter()
                    .any(|a| {
                        matches!(a, Ability::Static(s)
                        if self.battlefield.statics.get(s).is_some_and(reads))
                    })
            })
            .and_then(|(_, p)| self.face_name(p.card))
            .unwrap_or("a permanent")
            .to_string();
        Some(Rejected::Refused {
            card,
            refusal: Unrunnable::new(
                "DefinedCount::Graveyard",
                "counts the cards in graveyards, and one of them is hidden",
            ),
        })
    }

    /// A card in a graveyard with an ability that works there (CR 113.6b:
    /// Anger's haste), which the engine can't run: every answer would be
    /// given without it, so the game refuses to go on. A hidden card there
    /// may be one (Fact or Fiction's pile), and anything reading the
    /// graveyard by what its cards are would read it, so the game refuses
    /// alike.
    fn refused_in_graveyard(&self) -> Option<Rejected> {
        self.players
            .iter()
            .flat_map(|p| &p.graveyard)
            .find_map(|c| {
                let Some(k) = self.known(*c) else {
                    if self.presume_inert {
                        if !self.shows_graveyard_static(self.owner(*c)) {
                            return None;
                        }
                        return Some(Rejected::Refused {
                            card: "a hidden card".into(),
                            refusal: Unrunnable::new(
                                "a hidden card in a graveyard beside a graveyard static",
                                "a card no one has named is in a graveyard, and its owner has \
                                 shown a card whose ability works there unseen by the log \
                                 (CR 113.6b), so it isn't presumed to have none",
                            ),
                        });
                    }
                    return Some(Rejected::Refused {
                        card: "a hidden card".into(),
                        refusal: Unrunnable::new(
                            "a hidden card in a graveyard",
                            "a card no one has named is in a graveyard, where an ability \
                             of it could work and what it is could be read",
                        ),
                    });
                };
                match &k.runs {
                    Err(why) if k.in_graveyard => Some(Rejected::Refused {
                        card: k.text.name.clone(),
                        refusal: why.clone(),
                    }),
                    _ => None,
                }
            })
    }

    /// Whether the engine can run this card: why it refuses it if not. A
    /// land is checked as it would be played, any other card as it would
    /// be cast.
    pub fn refusal(&self, c: CardId) -> Option<Unrunnable> {
        self.refusal_of(c, self.side_up(c))
    }

    /// As `refusal`, of one side of a card: a two-faced card's face (CR
    /// 712.11c, 715.3a), a card with one face's only one.
    pub fn refusal_of(&self, c: CardId, side: Side) -> Option<Unrunnable> {
        let face = match &self.cards[c.0 as usize].face {
            Face::Two(two, _) => Some(&**two.face(side)),
            _ => self.known(c),
        };
        let Some(known) = face else {
            return Some(Unrunnable::new(
                "a hidden card",
                "no one has said what it is",
            ));
        };
        Game::face_refusal(known)
    }

    fn face_refusal(known: &Known) -> Option<Unrunnable> {
        match &known.runs {
            Err(r) => Some(r.clone()),
            Ok(_) if is_land(&known.text.type_line) => None,
            Ok(runs) => Game::spell_refusal_any(known, runs),
        }
    }

    /// Why a card can be cast no way at all: for its mana cost, or for an
    /// alternative cost or by suspend when it has one.
    fn spell_refusal_any(known: &Known, runs: &Runnable) -> Option<Unrunnable> {
        let refused = Game::cast_refusal(known, runs).err()?;
        if runs.alternatives.is_empty() && runs.suspend.is_none() {
            return Some(refused);
        }
        Game::spell_refusal(runs).err()
    }

    /// What the engine makes of a card before any game: why it refuses
    /// it, as `refusal` would once it is known, and the abilities it
    /// carries that nothing offers (`dormant`).
    /// A card with two faces is refused if either face is, its front's
    /// refusal first, but a transforming card's back face, refused only
    /// as it would transform.
    pub fn reads(text: &CardText) -> (Option<Unrunnable>, Vec<String>) {
        let (faces, cast_back) = match Face::of(text.clone()) {
            Face::Two(two, _) => (
                vec![Arc::clone(&two.front), Arc::clone(&two.back)],
                two.layout != TwoFaced::Transforming,
            ),
            face => (vec![Arc::clone(face.up().expect("known"))], true),
        };
        // The engine turns a transforming card's back face up only by
        // transforming it (CR 701.27a, `Face::of`), and one it can't run
        // is refused as it would (`transform`): carried, like an ability
        // nothing offers.
        let refused = faces.iter().enumerate().find_map(|(k, known)| match k {
            0 => Game::face_refusal(known),
            _ if cast_back => Game::face_refusal(known),
            _ => None,
        });
        let mut dormant: Vec<String> = faces
            .iter()
            .filter_map(|k| k.runs.as_ref().ok())
            .flat_map(|r| r.dormant.iter().cloned())
            .collect();
        if !cast_back {
            if let Some(Err(why)) = faces.get(1).map(|k| &k.runs) {
                dormant.push(format!("its back face, refused as it transforms: {why}"));
            }
        }
        (refused, dormant)
    }

    /// The abilities a card the engine runs carries that nothing offers
    /// to activate yet: its non-mana activated abilities and those that
    /// work from a hand.
    pub fn dormant(&self, c: CardId) -> &[String] {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(r)) => &r.dormant,
            _ => &[],
        }
    }

    /// The Oracle line a triggered ability was read from, and the lines of
    /// every triggered ability of the same printed object, its copy's if
    /// it is a copy's (CR 707.2): what tells one of a card's triggered
    /// abilities from another. None for one no line prints (a delayed
    /// trigger's, suspend's, ward's).
    pub fn trigger_texts(&self, c: CardId, ability: TriggerOf) -> Option<(&str, Vec<&str>)> {
        let (printed, n) = ability.printed()?;
        let runs = self.printed(c, printed).runs.as_ref().ok()?;
        let text = &runs.lowered.unread_text;
        let all = runs
            .triggered
            .keys()
            .map(|k| text.get(*k as usize).map(String::as_str))
            .collect::<Option<Vec<_>>>()?;
        Some((text.get(n as usize)?.as_str(), all))
    }

    /// Whether every activated ability of a card that functions only in its
    /// owner's graveyard is limited to its owner's upkeep (CR 602.5,
    /// 503.1): Eternal Dragon's.
    pub fn graveyard_abilities_upkeep_only(&self, c: CardId) -> bool {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(r)) => {
                !r.graveyard_abilities.is_empty()
                    && r.graveyard_abilities.values().all(|a| a.limits.your_upkeep)
            }
            _ => false,
        }
    }

    /// The Oracle text of each activated ability of a card that functions
    /// only in its owner's graveyard and that the engine offers there (CR
    /// 113.6m), wherever the card is now.
    pub fn graveyard_ability_texts(&self, c: CardId) -> Vec<&str> {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(r)) => r
                .graveyard_abilities
                .keys()
                .filter_map(|n| r.lowered.unread_text.get(*n as usize))
                .map(String::as_str)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The Oracle text of each of a card's activated abilities that
    /// function elsewhere than its graveyard, but its mana abilities,
    /// whether the engine runs them or not.
    pub fn elsewhere_ability_texts(&self, c: CardId) -> Vec<&str> {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(r)) => r
                .activated
                .keys()
                .filter_map(|n| r.lowered.unread_text.get(*n as usize))
                .map(String::as_str)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The Oracle line a card's unread ability `n` was read from.
    pub fn ability_text(&self, c: CardId, n: u16) -> Option<&str> {
        match &self.known(c)?.runs {
            Ok(r) => r.lowered.unread_text.get(n as usize).map(String::as_str),
            Err(_) => None,
        }
    }

    /// What the game is waiting on, with the legal answers.
    pub fn decision(&self) -> Decision {
        match &self.waiting {
            Waiting::Over(o) => Decision::Over(*o),
            Waiting::Mulligan { player, .. } => Decision::Mulligan { player: *player },
            Waiting::OpeningHand { player } => {
                let hand = &self.player(*player).hand;
                Decision::OpeningHand {
                    player: *player,
                    cards: hand
                        .iter()
                        .copied()
                        .filter(|c| self.opening(*c).is_some())
                        .collect(),
                }
            }
            Waiting::Bottom { player, count, .. } => Decision::Bottom {
                player: *player,
                count: *count,
                hand: self.player(*player).hand.iter().copied().collect(),
            },
            Waiting::Discard {
                player,
                count,
                random,
                ..
            } => Decision::Discard {
                player: *player,
                count: *count,
                random: *random,
                hand: self.player(*player).hand.iter().copied().collect(),
            },
            Waiting::Targets {
                player,
                card,
                slots,
                choosing,
            } => {
                let (controller, object) = match choosing {
                    Choosing::Spell { .. } => (*player, None),
                    Choosing::Ability { object, .. } => (*player, Some(*object)),
                    Choosing::Trigger { pending, .. } => (pending.controller, pending.object),
                };
                let source = self.source_chars(*card, object);
                Decision::Targets {
                    player: *player,
                    card: *card,
                    word: slots
                        .iter()
                        .enumerate()
                        .map(|(k, s)| s.word().unwrap_or(k))
                        .collect(),
                    theirs: slots.iter().map(TargetSpec::theirs).collect(),
                    slots: slots
                        .iter()
                        .map(|s| {
                            self.legal_targets(
                                s,
                                controller,
                                source.as_ref(),
                                object,
                                self.choosing_x(choosing),
                            )
                        })
                        .collect(),
                }
            }
            Waiting::Order {
                player, pending, ..
            } => Decision::Order {
                player: *player,
                triggers: pending.iter().map(|p| p.source).collect(),
            },
            Waiting::ChooseFromHand {
                chooser,
                whose,
                filter,
                may,
                then,
                ..
            } => {
                let hand: Vec<CardId> = self.player(*whose).hand.iter().copied().collect();
                let read = |c: &CardId| self.known(*c).and_then(|k| k.printed.as_ref());
                Decision::ChooseFromHand {
                    player: *chooser,
                    whose: *whose,
                    then: *then,
                    legal: hand
                        .iter()
                        .copied()
                        .filter(|c| read(c).is_some_and(|ch| filter.matches(ch)))
                        .collect(),
                    unsure: hand.iter().filter(|c| read(c).is_none()).count(),
                    may: *may,
                    hand,
                }
            }
            Waiting::UntapUpTo {
                player,
                n,
                on,
                resume,
            } => Decision::UntapUpTo {
                player: *player,
                n: *n,
                legal: self.untappable(resume, on),
            },
            Waiting::CastFromHand {
                player,
                max,
                resume,
            } => {
                let hand: Vec<CardId> = self.player(*player).hand.iter().copied().collect();
                // CR 709.3a: a split card as the half cast, its front.
                let known = |c: &CardId| self.known(*c).map(|k| self.evaluated(*c, k));
                let read = |c: &CardId| known(c).and_then(|k| k.printed.as_ref());
                // CR 305.9, 202.3: a spell, so not a land, whose mana
                // value is at most the instruction's.
                let filter = CardFilter(vec![Filter(vec![
                    Pred::IsNot(Prop::Type(CardType::Land)),
                    Pred::ManaValue(Cmp::AtMost, *max),
                ])]);
                // CR 601.2c, 601.2h: one that can begin to be cast, with
                // a legal target for each it needs and what its
                // additional cost moves; a card the engine can't run is
                // offered, and refused by name as it is cast.
                let castable = |c: &CardId| match known(c).map(|k| (k, &k.runs)) {
                    Some((k, Ok(runs))) => {
                        self.spell_targetable(runs, *player, k.printed.as_ref())
                            && runs
                                .additional
                                .as_ref()
                                .is_none_or(|more| self.other_payable(*player, *c, more))
                    }
                    Some((_, Err(_))) => true,
                    None => false,
                };
                Decision::CastFromHand {
                    player: *player,
                    source: resume.what.card(),
                    legal: hand
                        .iter()
                        .copied()
                        .filter(|c| read(c).is_some_and(|ch| filter.matches(ch)) && castable(c))
                        .collect(),
                    unsure: hand.iter().filter(|c| read(c).is_none()).count(),
                    max: *max,
                    hand,
                }
            }
            Waiting::ExileFromHand { choosers, .. } => Decision::ExileFromHand {
                player: choosers[0],
                hand: self.player(choosers[0]).hand.iter().copied().collect(),
            },
            Waiting::Scry { player, cards, .. } => Decision::Scry {
                player: *player,
                cards: cards.clone(),
            },
            Waiting::Reveal {
                player,
                cards,
                blind,
                ..
            } => Decision::Reveal {
                player: *player,
                cards: cards.clone(),
                blind: *blind,
            },
            Waiting::SeparatePiles { player, cards, .. } => Decision::SeparatePiles {
                player: *player,
                cards: cards.clone(),
            },
            Waiting::ChoosePile { player, piles, .. } => Decision::ChoosePile {
                player: *player,
                piles: piles.clone(),
            },
            Waiting::ChooseMatching {
                player,
                cards,
                up_to,
                filter,
                total_mana_value,
                reveals,
                ..
            } => Decision::ChooseMatching {
                player: *player,
                cards: cards.clone(),
                up_to: *up_to,
                filter: filter.clone(),
                total_mana_value: *total_mana_value,
                reveals: *reveals,
            },
            Waiting::ChooseAmong {
                player, cards, n, ..
            } => Decision::ChooseAmong {
                player: *player,
                cards: cards.clone(),
                n: *n,
            },
            Waiting::Arrange {
                player, cards, top, ..
            } => Decision::Arrange {
                player: *player,
                cards: cards.clone(),
                top: *top,
            },
            Waiting::May { player, at } => Decision::May {
                player: *player,
                card: at.what.card(),
            },
            Waiting::PutFromHand { player, filter, .. } => {
                let hand: Vec<CardId> = self.player(*player).hand.iter().copied().collect();
                Decision::PutFromHand {
                    player: *player,
                    legal: hand
                        .iter()
                        .copied()
                        .filter(|c| self.finds(*c, filter))
                        .collect(),
                    unsure: hand
                        .iter()
                        .filter(|c| match self.known(**c) {
                            None => true,
                            Some(k) => k.found_by(filter, true).is_err(),
                        })
                        .count(),
                    hand,
                }
            }
            Waiting::Attackers { player } => {
                let can = self.can_attack(*player);
                let defenders: Vec<PlayerId> = (0..self.players.len())
                    .map(|q| PlayerId(q as u8))
                    .filter(|q| q != player && !self.player(*q).left)
                    .collect();
                let must = self.must_attack_now(&can, &defenders);
                Decision::Attackers {
                    player: *player,
                    can,
                    defenders,
                    must,
                }
            }
            Waiting::Blockers { player, .. } => Decision::Blockers {
                player: *player,
                can: self.can_block(*player),
                attackers: self
                    .combat
                    .as_ref()
                    .map(|c| {
                        c.attackers
                            .iter()
                            .filter(|(a, d)| *d == player && self.permanents.contains_key(*a))
                            .map(|(a, _)| *a)
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            Waiting::Assign {
                player, source, to, ..
            } => Decision::Assign {
                player: *player,
                source: *source,
                power: self.power(*source),
                to: to.clone(),
                lethal: to.iter().map(|t| self.lethal(*source, *t)).collect(),
            },
            Waiting::Priority { player, .. } => Decision::Priority {
                player: *player,
                actions: self.actions(*player),
            },
            Waiting::Paying {
                player,
                spell,
                owed,
                paying,
            } => Decision::Pay {
                player: *player,
                spell: *spell,
                owed: self.payable_as(*player, *spell, *paying, owed),
                actions: self.payments_toward(*player, *spell, *paying, owed),
            },
            Waiting::ReturnCommander { owner, card, .. } => Decision::ReturnCommander {
                player: *owner,
                card: *card,
            },
            Waiting::LegendRule { player, among, .. } => Decision::LegendRule {
                player: *player,
                among: among.clone(),
            },
            Waiting::DiscardToEnter {
                player,
                card,
                filter,
                ..
            } => {
                let (legal, unsure) = self.in_hand_matching(*player, filter);
                Decision::DiscardToEnter {
                    player: *player,
                    card: *card,
                    legal,
                    unsure,
                }
            }
            Waiting::RevealOrEnterTapped {
                player,
                card,
                filter,
                ..
            } => {
                let (legal, unsure) = self.in_hand_matching(*player, filter);
                Decision::RevealOrEnterTapped {
                    player: *player,
                    card: *card,
                    legal,
                    unsure,
                }
            }
            Waiting::Mode { player, card, .. } => Decision::Mode {
                player: *player,
                card: *card,
                modes: self.choosable_modes(*player, *card),
            },
            Waiting::AbilityMode {
                player,
                card,
                object,
                ..
            } => Decision::AbilityMode {
                player: *player,
                card: *card,
                modes: self.choosable_ability_modes(*player, *object),
            },
            Waiting::TriggerMode { pending, .. } => Decision::TriggerMode {
                player: pending.controller,
                card: pending.source,
                ability: pending.ability,
                modes: self.choosable_trigger_modes(pending),
            },
            Waiting::AnnounceX { player, card, .. }
            | Waiting::SpellX { player, card, .. }
            | Waiting::CyclingX { player, card, .. } => Decision::AnnounceX {
                player: *player,
                card: *card,
            },
            Waiting::Gift { player, card, .. } => Decision::Gift {
                player: *player,
                card: *card,
                opponents: self.gift_opponents(*player),
            },
            Waiting::Kicker { player, card, .. } => Decision::Kicker {
                player: *player,
                card: *card,
                cost: self.runs_of(*card).kicker.clone().expect("a kicker"),
            },
            Waiting::Divide {
                player,
                card,
                slots,
                n,
                ..
            } => Decision::Divide {
                player: *player,
                card: *card,
                n: *n,
                among: self.divided_among(slots),
            },
            Waiting::Buyback { player, card, .. } => {
                let (cost, other) = self.runs_of(*card).buyback.clone().expect("a buyback");
                Decision::Buyback {
                    player: *player,
                    card: *card,
                    cost,
                    other,
                }
            }
            Waiting::ChooseCreatureType { player, card, .. } => Decision::ChooseCreatureType {
                player: *player,
                card: *card,
            },
            // CR 201.4: the name of any card.
            Waiting::ChooseNameEntering { player, card, .. } => Decision::ChooseName {
                player: *player,
                card: *card,
                filter: CardFilter(vec![Filter(Vec::new())]),
            },
            Waiting::EnterAsCopy {
                player,
                card,
                of,
                may,
                ..
            } => Decision::EnterAsCopy {
                player: *player,
                card: *card,
                of: of.clone(),
                may: *may,
            },
            Waiting::PayOrEnterTapped {
                player, card, life, ..
            } => Decision::PayOrEnterTapped {
                player: *player,
                card: *card,
                life: *life,
            },
            Waiting::Sacrifice {
                player,
                spell,
                count,
                filter,
                then,
            } => Decision::Sacrifice {
                player: *player,
                spell: *spell,
                count: *count,
                legal: self.sacrificable(*player, filter),
                cost: !matches!(then, AfterSacrifice::Resolving(_)),
            },
            Waiting::TapForCost {
                player,
                spell,
                count,
                filter,
                ..
            } => Decision::TapForCost {
                player: *player,
                spell: *spell,
                count: *count,
                legal: self.tappable(*player, filter),
            },
            Waiting::ReturnToHand {
                player,
                spell,
                returned,
                ..
            } => {
                let (count, legal) = self.returnable(*player, returned);
                Decision::ReturnToHand {
                    player: *player,
                    spell: *spell,
                    count,
                    legal,
                }
            }
            Waiting::PayCards {
                player,
                source,
                cards,
                ..
            } => {
                let (legal, unsure) = self.payable_cards(*player, cards);
                Decision::PayCards {
                    player: *player,
                    source: *source,
                    how: cards.how,
                    count: cards.count,
                    legal,
                    unsure,
                }
            }
            Waiting::PayLifeOr { player, life, at } => Decision::PayLifeOr {
                player: *player,
                card: at.what.card(),
                life: *life,
                ward: matches!(at.what, Instructions::Triggered(_, TriggerOf::Ward(_))),
            },
            Waiting::PayUnless {
                player,
                owed,
                pays_for,
                at,
            } => Decision::PayUnless {
                player: *player,
                card: at.what.card(),
                owed: owed.clone(),
                pays_for: *pays_for,
                actions: self.payments(*player, owed),
            },
            Waiting::MayPayX { player, at, .. } => Decision::MayPayX {
                player: *player,
                card: at.what.card(),
            },
            Waiting::PayX {
                player, owed, at, ..
            } => Decision::PayX {
                player: *player,
                card: at.what.card(),
                owed: owed.clone(),
                actions: self.payments(*player, owed),
            },
            Waiting::Exert {
                player, declared, ..
            } => Decision::Exert {
                player: *player,
                can: self.exertable(declared),
            },
            Waiting::PayAttack { player, owed, .. } => Decision::PayAttack {
                player: *player,
                owed: owed.clone(),
                actions: self.payments(*player, owed),
            },
            Waiting::DiscardUnless { player, filter, at } => {
                let (legal, unsure) = self.discardable(*player, filter);
                Decision::DiscardUnless {
                    player: *player,
                    card: at.what.card(),
                    legal,
                    unsure,
                }
            }
            Waiting::SacrificeUnless {
                player,
                filter,
                power,
                at,
            } => Decision::SacrificeUnless {
                player: *player,
                card: at.what.card(),
                legal: self.sacrificable(*player, filter),
                power: *power,
            },
            Waiting::ReturnUnless {
                player,
                returned,
                at,
            } => {
                let (count, legal) = self.returnable(*player, returned);
                Decision::ReturnUnless {
                    player: *player,
                    card: at.what.card(),
                    count,
                    legal,
                }
            }
            Waiting::ChooseMana {
                player,
                options,
                resume,
            } => Decision::ChooseMana {
                player: *player,
                card: resume.what.card(),
                options: options.clone(),
            },
            Waiting::ChooseName {
                player,
                filter,
                resume,
            } => Decision::ChooseName {
                player: *player,
                card: resume.what.card(),
                filter: filter.clone(),
            },
            Waiting::FromOutside {
                player,
                filter,
                resume,
            } => Decision::FromOutside {
                player: *player,
                card: resume.what.card(),
                filter: filter.clone(),
            },
            Waiting::ChooseColor { player, resume, .. } => Decision::ChooseColor {
                player: *player,
                card: resume.what.card(),
            },
            Waiting::ChangeTarget {
                player,
                spell,
                options,
                resume,
            } => Decision::ChangeTarget {
                player: *player,
                card: resume.what.card(),
                spell: *spell,
                options: options.clone(),
            },
            Waiting::ChooseDamageSource { player, of, resume } => {
                let (sources, elsewhere) = self.damage_sources(of);
                Decision::ChooseDamageSource {
                    player: *player,
                    card: resume.what.card(),
                    sources,
                    elsewhere,
                }
            }
            Waiting::CollectEvidence { player, n, resume } => {
                let (known, hidden) = self.evidence(*player, None);
                Decision::CollectEvidence {
                    player: *player,
                    card: resume.what.card(),
                    n: *n,
                    known,
                    hidden,
                }
            }
            Waiting::SearchNamed {
                player,
                whose,
                name,
                up_to,
                resume,
                ..
            } => {
                let q = self.player(*whose);
                let named = |zone: &Vector<CardId>| -> Vec<CardId> {
                    zone.iter()
                        .copied()
                        .filter(|c| self.card(*c).is_some_and(|t| t.has_name(name)))
                        .collect()
                };
                let hidden = |zone: &Vector<CardId>| -> Vec<CardId> {
                    zone.iter()
                        .copied()
                        .filter(|c| self.known(*c).is_none())
                        .collect()
                };
                Decision::SearchNamed {
                    player: *player,
                    card: resume.what.card(),
                    whose: *whose,
                    name: name.clone(),
                    up_to: *up_to,
                    graveyard: named(&q.graveyard),
                    hand: named(&q.hand),
                    library: named(&q.library),
                    hidden_hand: hidden(&q.hand),
                    hidden_library: hidden(&q.library),
                }
            }
            Waiting::Search {
                player,
                filter,
                enters,
                reveals,
                resume,
                ..
            } => {
                let library = &self.player(*player).library;
                let found = Self::found_already(resume);
                Decision::Search {
                    player: *player,
                    filter: filter.clone(),
                    reveals: *reveals,
                    enters: *enters,
                    known: library
                        .iter()
                        .copied()
                        .filter(|c| {
                            !found.contains(c)
                                && self
                                    .known(*c)
                                    .is_some_and(|k| k.found_by(filter, *enters) == Ok(true))
                        })
                        .collect(),
                    hidden: library.iter().filter(|c| self.known(**c).is_none()).count(),
                }
            }
        }
    }

    /// The cards of `p`'s hand `filter` matches, which they may discard
    /// (CR 701.9a), and how many cards of it are hidden.
    /// The cards of `p`'s a cost may take, and the hidden cards of a hand
    /// or graveyard that might be among them.
    fn payable_cards<C>(&self, p: PlayerId, cards: &lower::CardsPaid<C>) -> (Vec<CardId>, usize) {
        match cards.how {
            lower::PaidWith::Discard | lower::PaidWith::ExileFromHand => {
                self.discardable(p, &cards.filter)
            }
            // A hidden card there (`presume_graveyard_inert`) may be one,
            // as a hidden card in a hand may be one to discard.
            lower::PaidWith::ExileFromGraveyard => {
                let graveyard = &self.player(p).graveyard;
                (
                    graveyard
                        .iter()
                        .copied()
                        .filter(|c| {
                            self.known(*c)
                                .and_then(|k| k.printed.as_ref())
                                .is_some_and(|ch| cards.filter.matches(ch))
                        })
                        .collect(),
                    graveyard
                        .iter()
                        .filter(|c| self.known(**c).is_none())
                        .count(),
                )
            }
        }
    }

    /// The cards of `p`'s graveyard, but `except`, that collecting evidence
    /// may exile, each with its mana value (CR 701.59a), and how many
    /// there are no one named, whose mana values are unknown.
    fn evidence(&self, p: PlayerId, except: Option<CardId>) -> (Vec<(CardId, u32)>, usize) {
        let mut known = Vec::new();
        let mut hidden = 0;
        for c in self
            .player(p)
            .graveyard
            .iter()
            .filter(|c| Some(**c) != except)
        {
            match self.known(*c).and_then(|k| k.printed.as_ref()) {
                Some(ch) => known.push((*c, ch.mana_value)),
                None => hidden += 1,
            }
        }
        (known, hidden)
    }

    /// Whether the card a dies trigger's source became is still in its
    /// owner's graveyard, the same object (CR 400.7e), not one that left
    /// and came back.
    fn died_card_still(&self, at: &Resuming) -> bool {
        let card = at.what.card();
        let became = at.object.and_then(|o| self.died_as.get(&o));
        self.player(self.owner(card)).graveyard.contains(&card)
            && became.is_some()
            && self.graveyard_stamps.get(&card) == became
    }

    fn discardable(&self, p: PlayerId, filter: &CardFilter) -> (Vec<CardId>, usize) {
        let hand = &self.player(p).hand;
        let legal = hand
            .iter()
            .copied()
            .filter(|c| {
                self.known(*c)
                    .and_then(|k| k.printed.as_ref())
                    .is_some_and(|ch| filter.matches(ch))
            })
            .collect();
        (
            legal,
            hand.iter().filter(|c| self.known(**c).is_none()).count(),
        )
    }

    /// The permanents `p` controls that `filter` matches, which they may
    /// sacrifice (CR 701.21a).
    fn sacrificable(&self, p: PlayerId, filter: &Filter) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(o, c)| {
                c.controller == p
                    && filter.matches(&Seen {
                        id: **o,
                        chars: c,
                        source: ObjectId(u32::MAX),
                        source_chars: c,
                        source_attached_to: None,
                        source_chosen: None,
                        token: self.battlefield.objects[*o].token,
                        attacking: self.battlefield.attacking.contains(*o),
                        blocking: self.battlefield.blocking.contains(*o),
                        source_defending: None,
                    })
            })
            .map(|(o, _)| *o)
            .collect()
    }

    /// Whether `filter` matches this card, which must be known and one the
    /// engine can put onto the battlefield.
    fn finds(&self, c: CardId, filter: &CardFilter) -> bool {
        self.known(c)
            .is_some_and(|k| k.found_by(filter, true) == Ok(true))
    }

    /// Answer the decision and run on to the next one. An answer that isn't
    /// legal leaves the game as it was, as does one that runs into what
    /// the game can't know (`halted`), refused.
    pub fn step(&mut self, answer: Answer) -> Result<Decision, Rejected> {
        if let Some(refused) = self
            .uncounted_graveyard()
            .or_else(|| self.refused_in_graveyard())
        {
            return Err(refused);
        }
        self.unknowable.take();
        let before = self.clone();
        self.milled_now.clear();
        let next = self.answer(answer);
        if let Some(halted) = self.halted.take().or_else(|| self.unknowable.take()) {
            *self = before;
            return Err(halted);
        }
        self.presume();
        next
    }

    fn answer(&mut self, answer: Answer) -> Result<Decision, Rejected> {
        match (self.waiting.clone(), &answer) {
            (Waiting::OpeningHand { player }, Answer::Begin(cards)) => {
                let distinct: BTreeSet<&CardId> = cards.iter().collect();
                if distinct.len() != cards.len()
                    || !cards
                        .iter()
                        .all(|c| self.opening(*c).is_some() && self.player(player).hand.contains(c))
                {
                    return Err(Rejected::Illegal(answer));
                }
                for c in cards {
                    match self.opening(*c).cloned() {
                        Some(Opening::Begins) => {
                            self.players[player.0 as usize].hand.keep(|x| x != c);
                            self.arrive(*c, player, false);
                        }
                        // CR 103.6b, 603.7: revealed, it stays in the hand,
                        // and the first upkeep, of turn 1, is of a later
                        // turn than this.
                        Some(Opening::Reveals(program)) => self.delayed.push_back(Delayed {
                            source: *c,
                            controller: player,
                            step: TurnStep::Upkeep,
                            created: self.turn,
                            next: false,
                            program,
                            objects: OrdMap::new(),
                            object: None,
                            fired: false,
                        }),
                        None => unreachable!("checked above"),
                    }
                }
                self.opening_hand_from(player.0 as usize + 1);
            }
            (Waiting::Mulligan { player, mut taking }, Answer::Mulligan(take)) => {
                if *take {
                    taking.push(player);
                } else {
                    self.players[player.0 as usize].kept = true;
                }
                self.declare_from(player.0 as usize + 1, taking);
            }
            (
                Waiting::Bottom {
                    player,
                    count,
                    then,
                },
                Answer::Bottom(cards),
            ) if self.chosen_from_hand(player, count, cards) => {
                let p = &mut self.players[player.0 as usize];
                p.hand.keep(|c| !cards.contains(c));
                p.library.extend(cards.iter().copied());
                self.bottom_next(then);
            }
            (Waiting::Priority { player, passes }, Answer::Act(action))
                if self.actions(player).contains(action) =>
            {
                self.act(player, passes, *action)?
            }
            (
                Waiting::Paying {
                    player,
                    spell,
                    owed,
                    paying,
                },
                Answer::Pay(pay),
            ) if self
                .payments_toward(player, spell, paying, &owed)
                .contains(pay) =>
            {
                match (self.pay_life(player, *pay), paying) {
                    (Payment::Mana(a), _) => self.activate(player, a),
                    // CR 602.2b: an ability activated, its activator gets
                    // priority again (CR 117.3c).
                    (Payment::Spend(spent), Paying::Ability) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.tap_for_ability(player, spell);
                    }
                    // CR 702.37e, 116.3: turned face up without the stack, and
                    // its controller gets priority again.
                    (Payment::Spend(spent), Paying::FaceUp(id)) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.before_cast = None;
                        self.turn_face_up(id);
                        self.give_priority(player, 0);
                    }
                    // CR 702.62a, 116.3: exiled with its time counters
                    // without the stack, and its owner gets priority again.
                    (Payment::Spend(spent), Paying::Suspend) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.before_cast = None;
                        let counters = self
                            .runs_of(spell)
                            .suspend
                            .as_ref()
                            .expect("only a card with suspend is offered")
                            .counters;
                        self.players[player.0 as usize].hand.keep(|c| *c != spell);
                        self.put_in_exile(spell);
                        self.suspended.insert(spell, counters);
                        self.give_priority(player, 0);
                    }
                    // CR 702.170a–b, 116.3: exiled as a plotted card without
                    // the stack, and its owner gets priority again.
                    (Payment::Spend(spent), Paying::Plot) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.before_cast = None;
                        self.players[player.0 as usize].hand.keep(|c| *c != spell);
                        self.put_in_exile(spell);
                        self.plotted.insert(spell, self.turn);
                        self.give_priority(player, 0);
                    }
                    // CR 116.2g, 116.3: into its owner's hand without the
                    // stack, no longer outside the game (CR 702.139c), and
                    // they get priority again.
                    (Payment::Spend(spent), Paying::Companion) => {
                        self.spend_toward(player, spell, paying, spent);
                        let owner = &mut self.players[player.0 as usize];
                        owner.companion = None;
                        owner.hand.push_back(spell);
                        self.before_cast = None;
                        self.give_priority(player, 0);
                    }
                    (Payment::Spend(spent), Paying::Spell { from_command }) => {
                        self.spend_toward(player, spell, paying, spent);
                        if from_command {
                            *self.commander_casts.entry(spell).or_insert(0) += 1;
                        }
                        // CR 601.2h: the rest of its total cost, paid with the
                        // mana in any order.
                        let other = self.other_costs(spell);
                        self.lose_life(player, other.life);
                        match other.tapped {
                            Some((count, filter))
                                if self.tap_short(player, spell, count, &filter) => {}
                            Some((count, filter)) => {
                                self.waiting = Waiting::TapForCost {
                                    player,
                                    spell,
                                    count,
                                    filter,
                                    then: AfterTap::Spell,
                                }
                            }
                            None => self.sacrifice_or_rest(player, spell),
                        }
                    }
                    (Payment::Cancel, _) => {
                        let before = self.before_cast.take().expect("a cast to cancel");
                        *self = *before;
                    }
                    (Payment::SpendPayingLife(..), _) => unreachable!("its life paid"),
                }
            }
            (
                Waiting::Discard {
                    player,
                    count,
                    then,
                    ..
                },
                Answer::Discard(cards),
            ) if self.can_discard(player, count, cards) => {
                self.discard(player, cards);
                match then {
                    // Bound for "discarded this way".
                    Some((mut at, into)) => {
                        at.found.insert(into, cards.clone());
                        self.follow(at)
                    }
                    // The excess is gone, so beginning cleanup again
                    // discards nothing and runs the rest of it (CR
                    // 514.2–514.3).
                    None => self.run_from(Step::Cleanup),
                }
            }
            (
                Waiting::Targets {
                    player,
                    card,
                    slots,
                    choosing,
                },
                Answer::Targets(chosen),
            ) => {
                let (controller, object) = match &choosing {
                    Choosing::Spell { .. } => (player, None),
                    Choosing::Ability { object, .. } => (player, Some(*object)),
                    Choosing::Trigger { pending, .. } => (pending.controller, pending.object),
                };
                let source = self.source_chars(card, object);
                let legal = chosen.len() == slots.len()
                    && self.coheres(&slots, chosen)
                    && slots.iter().zip(chosen).all(|(s, t)| {
                        self.legal_targets(
                            s,
                            controller,
                            source.as_ref(),
                            object,
                            self.choosing_x(&choosing),
                        )
                        .contains(t)
                    });
                if !legal {
                    return Err(Rejected::Illegal(answer));
                }
                match choosing {
                    Choosing::Ability { cards, owed, .. } => {
                        if let Some(StackObject::Ability {
                            targets, source, ..
                        }) = self.stack.back_mut()
                        {
                            *targets = chosen.clone();
                            let spell = *source;
                            self.pay_ability(player, spell, cards, owed);
                        }
                    }
                    Choosing::Spell { owed, from_command } => {
                        if let Some(StackObject::Spell { targets, .. }) = self.stack.back_mut() {
                            *targets = chosen.clone();
                        }
                        let spell = match self.stack.back() {
                            Some(StackObject::Spell { card, .. }) => *card,
                            _ => unreachable!("the spell is on top"),
                        };
                        // CR 601.2d: the division announced, then the
                        // cost determined and paid (CR 601.2f–h); one
                        // target takes it all, no choice.
                        let divides = self.divides(spell);
                        match divides {
                            Some((slots, n)) if self.divided_among(&slots).len() > 1 => {
                                self.waiting = Waiting::Divide {
                                    player,
                                    card: spell,
                                    slots,
                                    n,
                                    owed,
                                    from_command,
                                };
                            }
                            _ => {
                                if let Some((slots, n)) = divides {
                                    self.divide(spell, &slots, &[n]);
                                }
                                self.waiting = Waiting::Paying {
                                    player,
                                    spell,
                                    owed,
                                    paying: Paying::Spell { from_command },
                                };
                            }
                        }
                    }
                    Choosing::Trigger { pending, then } => {
                        self.push_trigger(pending, chosen.clone());
                        self.give_priority(then, 0);
                    }
                }
            }
            (Waiting::Order { pending, then, .. }, Answer::Order(order)) => {
                let mut sorted = order.clone();
                sorted.sort_unstable();
                if sorted != (0..pending.len()).collect::<Vec<_>>() {
                    return Err(Rejected::Illegal(answer));
                }
                // Back in front of the others, in the order chosen, to be
                // put on the stack one by one.
                for k in order.iter().rev() {
                    self.pending.push_front(Pending {
                        ordered: true,
                        ..pending[*k]
                    });
                }
                self.give_priority(then, 0);
            }
            (
                Waiting::ChooseFromHand {
                    whose,
                    then,
                    mut resume,
                    ..
                },
                Answer::Pick(pick),
            ) => {
                let Decision::ChooseFromHand {
                    legal, unsure, may, ..
                } = self.decision()
                else {
                    unreachable!("waiting on a choice from a hand")
                };
                // A card the engine can't read, exiled: one the caller
                // knows matched, as the replay knows from the log's list
                // of the rest of the revealed hand (CR 701.20a).
                let hidden = |c: &CardId| {
                    matches!(
                        then,
                        lower::HandChoice::Exile(_) | lower::HandChoice::ExileUntilLeaves
                    ) && self.player(whose).hand.contains(c)
                        && self.known(*c).and_then(|k| k.printed.as_ref()).is_none()
                };
                match pick {
                    Some(c) if legal.contains(c) || hidden(c) => match then {
                        lower::HandChoice::Discard => self.discard(whose, &[*c]),
                        // CR 701.13a, 400.7: from the hand to exile, the
                        // card in exile the one "that card" names.
                        lower::HandChoice::Exile(into) => {
                            self.players[whose.0 as usize].hand.keep(|h| h != c);
                            self.put_in_exile(*c);
                            resume.found.insert(into, vec![*c]);
                        }
                        // CR 610.3, 610.3b: exiled until the ability's
                        // source leaves, and not at all if it has left
                        // since the ability triggered.
                        lower::HandChoice::ExileUntilLeaves => {
                            let Some(source) = resume.object else {
                                return Err(Rejected::Refused {
                                    card: self
                                        .face_name(resume.what.card())
                                        .unwrap_or("an ability")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "ExileUntilLeaves from a hand with no source",
                                        "exiles a card until its source leaves the \
                                         battlefield, and the instruction has no source there",
                                    ),
                                });
                            };
                            if self.permanents.contains_key(&source) {
                                self.players[whose.0 as usize].hand.keep(|h| h != c);
                                self.put_in_exile(*c);
                                self.exiled_with.insert(*c, source);
                                self.exiled_until.insert(*c, (source, ExiledFrom::Hand));
                            }
                        }
                        // Left where it is, for what follows to read.
                        lower::HandChoice::Chosen(into) => {
                            resume.found.insert(into, vec![*c]);
                        }
                    },
                    None if may || (legal.is_empty() && unsure == 0) => {}
                    _ => return Err(Rejected::Illegal(answer)),
                }
                self.follow(resume);
            }
            (Waiting::CastFromHand { player, resume, .. }, Answer::Pick(pick)) => {
                let Decision::CastFromHand { legal, .. } = self.decision() else {
                    unreachable!("waiting on a cast from a hand")
                };
                match pick {
                    None => {
                        self.cast_then = None;
                        self.follow(resume);
                    }
                    // CR 608.2g: cast now, by 601.2a–i, and the
                    // instruction's spell or ability goes on resolving
                    // once it is (`cast_done`). A cast taken back
                    // (`Payment::Cancel`) is back at this choice.
                    Some(c) if legal.contains(c) => {
                        self.cast_then = Some(Box::new(resume));
                        if let Err(r) = self.cast(player, *c, Via::WithoutPaying, Side::Front) {
                            self.cast_then = None;
                            self.halted = Some(r);
                        }
                    }
                    Some(_) => return Err(Rejected::Illegal(answer)),
                }
            }
            (
                Waiting::ExileFromHand {
                    mut choosers,
                    mut chosen,
                    resume,
                },
                Answer::Pick(Some(c)),
            ) if self.player(choosers[0]).hand.contains(c) => {
                chosen.push(*c);
                choosers.remove(0);
                if choosers.is_empty() {
                    self.exile_from_hands(&resume, chosen);
                    self.follow(resume);
                } else {
                    self.waiting = Waiting::ExileFromHand {
                        choosers,
                        chosen,
                        resume,
                    };
                }
            }
            (
                Waiting::UntapUpTo {
                    n, ref on, resume, ..
                },
                Answer::Untap(chosen),
            ) => {
                let legal = self.untappable(&resume, on);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if distinct.len() != chosen.len()
                    || chosen.len() > n as usize
                    || !chosen.iter().all(|o| legal.contains(o))
                {
                    return Err(Rejected::Illegal(answer));
                }
                for o in chosen {
                    self.untap(*o);
                }
                self.follow(resume);
            }
            (Waiting::Reveal { cards, resume, .. }, Answer::Reveal(named))
                if named.len() == cards.len() =>
            {
                for (c, text) in cards.iter().zip(named.iter()) {
                    if let Some(refused) = self.breaks_presumption(*c, &known(text.clone())) {
                        return Err(refused);
                    }
                }
                for (c, text) in cards.iter().zip(named) {
                    self.cards[c.0 as usize].face = Face::of(text.clone());
                }
                self.follow(resume);
            }
            (
                Waiting::Reveal {
                    blind: true,
                    resume,
                    ..
                },
                Answer::Unsaid,
            ) => self.follow(resume),
            (
                Waiting::SeparatePiles {
                    cards,
                    into,
                    mut resume,
                    ..
                },
                Answer::Piles(first),
            ) => {
                // CR 700.3a: each card in exactly one pile.
                let distinct: BTreeSet<&CardId> = first.iter().collect();
                if distinct.len() != first.len() || !first.iter().all(|c| cards.contains(c)) {
                    return Err(Rejected::Illegal(answer));
                }
                resume.found.insert(into, first.clone());
                self.follow(resume);
            }
            (
                Waiting::ChoosePile {
                    piles,
                    into,
                    mut resume,
                    ..
                },
                Answer::Pile(k),
            ) if *k < 2 => {
                resume.found.insert(into, piles[*k].clone());
                self.follow(resume);
            }
            (
                Waiting::ChooseAmong {
                    cards,
                    n,
                    into,
                    mut resume,
                    ..
                },
                Answer::Choose(chosen),
            ) => {
                let distinct: BTreeSet<&CardId> = chosen.iter().collect();
                if chosen.len() != n
                    || distinct.len() != n
                    || !chosen.iter().all(|c| cards.contains(c))
                {
                    return Err(Rejected::Illegal(answer));
                }
                resume.found.insert(into, chosen.clone());
                self.follow(resume);
            }
            (
                Waiting::ChooseMatching {
                    cards,
                    up_to,
                    filter,
                    total_mana_value,
                    enters,
                    reveals,
                    into,
                    hands,
                    hands_up_to,
                    mut resume,
                    ..
                },
                Answer::Finds(found),
            ) => {
                if found.len() > up_to as usize {
                    return Err(Rejected::Illegal(answer));
                }
                // Each chosen once, one of the cards, its name known or
                // given now for a hidden one.
                let mut chosen: Vec<(CardId, Option<Face>)> = Vec::new();
                for f in found {
                    let (c, named) = match f {
                        Found::Card(c) if self.known(*c).is_some() => (*c, None),
                        Found::Hidden(c, text) if self.known(*c).is_none() => {
                            (*c, Some(Face::of((**text).clone())))
                        }
                        _ => return Err(Rejected::Illegal(answer)),
                    };
                    if !cards.contains(&c) || chosen.iter().any(|(d, _)| *d == c) {
                        return Err(Rejected::Illegal(answer));
                    }
                    chosen.push((c, named));
                }
                let mut total = 0;
                for (c, named) in &chosen {
                    let face = named
                        .clone()
                        .unwrap_or_else(|| self.cards[c.0 as usize].face.clone());
                    let known = Arc::clone(face.up().expect("checked known"));
                    if let Some(refused) = self.breaks_presumption(*c, &known) {
                        return Err(refused);
                    }
                    match known.found_by(&filter, enters) {
                        Ok(true) => {}
                        Ok(false) => return Err(Rejected::Illegal(answer)),
                        Err(refusal) => {
                            return Err(Rejected::Refused {
                                card: known.text.name.clone(),
                                refusal,
                            })
                        }
                    }
                    // CR 202.3: a card's mana value, from its mana cost.
                    total += known
                        .printed
                        .as_ref()
                        .expect("a card the filter matched has characteristics")
                        .mana_value;
                }
                if total_mana_value.is_some_and(|most| total > most) {
                    return Err(Rejected::Illegal(answer));
                }
                for (c, named) in &chosen {
                    if let Some(named) = named {
                        self.cards[c.0 as usize].face = named.clone();
                    }
                }
                resume
                    .found
                    .entry(into)
                    .or_default()
                    .extend(chosen.into_iter().map(|(c, _)| c));
                match hands.split_first() {
                    Some((q, rest)) => {
                        let hand = self.player(*q).hand.len() as u32;
                        self.waiting = Waiting::ChooseMatching {
                            player: *q,
                            cards: self.player(*q).hand.iter().copied().collect(),
                            up_to: hands_up_to.map_or(hand, |n| n.min(hand)),
                            filter,
                            total_mana_value,
                            enters,
                            reveals,
                            into,
                            hands: rest.to_vec(),
                            hands_up_to,
                            resume,
                        }
                    }
                    None => self.follow(resume),
                }
            }
            (
                Waiting::Arrange {
                    cards, top, resume, ..
                },
                Answer::Arrange(order),
            ) => {
                let mut given = order.clone();
                given.sort_unstable();
                let mut looked = cards.clone();
                looked.sort_unstable();
                if given != looked {
                    return Err(Rejected::Illegal(answer));
                }
                self.put_in_library(order, top);
                self.follow(resume);
            }
            (Waiting::May { at, .. }, Answer::May(yes)) => {
                let mut at = at;
                if *yes {
                    at.next.push(0);
                } else {
                    *at.next.last_mut().expect("a cursor") += 1;
                }
                self.follow(at);
            }
            (
                Waiting::PutFromHand {
                    player,
                    tapped,
                    resume,
                    ..
                },
                Answer::Pick(pick),
            ) => {
                let Decision::PutFromHand { legal, unsure, .. } = self.decision() else {
                    unreachable!("waiting on a card from a hand")
                };
                match pick {
                    Some(c) if legal.contains(c) => {
                        self.players[player.0 as usize].hand.keep(|x| x != c);
                        self.enter(*c, player, tapped, Then::Resume(resume));
                    }
                    None if legal.is_empty() && unsure == 0 => self.follow(resume),
                    _ => return Err(Rejected::Illegal(answer)),
                }
            }
            (Waiting::Attackers { player }, Answer::Attack(declared)) => {
                let Decision::Attackers {
                    can,
                    defenders,
                    must,
                    ..
                } = self.decision()
                else {
                    unreachable!("declaring attackers")
                };
                let mut seen = BTreeSet::new();
                if !declared
                    .iter()
                    .all(|(a, d)| can.contains(a) && defenders.contains(d) && seen.insert(*a))
                {
                    return Err(Rejected::Illegal(answer));
                }
                let Some(owed) = self.attack_cost(declared) else {
                    return Err(Rejected::Illegal(answer));
                };
                if !must.iter().all(|m| declared.iter().any(|(a, _)| a == m)) {
                    return Err(Rejected::Illegal(answer));
                }
                if !self.exertable(declared).is_empty() {
                    self.waiting = Waiting::Exert {
                        player,
                        declared: declared.to_vec(),
                        owed,
                    };
                } else {
                    self.pay_attack(player, declared.to_vec(), Vec::new(), owed);
                }
            }
            (
                Waiting::Exert {
                    player,
                    declared,
                    owed,
                },
                Answer::Exert(exerted),
            ) => {
                let can = self.exertable(&declared);
                let mut seen = BTreeSet::new();
                if !exerted.iter().all(|e| can.contains(e) && seen.insert(*e)) {
                    return Err(Rejected::Illegal(answer));
                }
                self.pay_attack(player, declared, exerted.clone(), owed);
            }
            (
                Waiting::PayAttack {
                    player,
                    declared,
                    exerted,
                    owed,
                },
                Answer::Pay(pay),
            ) if self.payments(player, &owed).contains(pay) => match self.pay_life(player, *pay) {
                Payment::Mana(a) => self.activate(player, a),
                Payment::Spend(spent) => {
                    let pool = &mut self.players[player.0 as usize].pool;
                    *pool = pool.minus(&spent);
                    self.declare_attackers(player, &declared, &exerted);
                }
                Payment::Cancel => self.waiting = Waiting::Attackers { player },
                Payment::SpendPayingLife(..) => unreachable!("its life paid"),
            },
            (Waiting::Blockers { player, rest }, Answer::Block(declared)) => {
                if !self.legal_blocks(player, declared)? {
                    return Err(Rejected::Illegal(answer));
                }
                let combat = self.combat.get_or_insert_with(Combat::default);
                let mut blocked = Vec::new();
                for (b, a) in declared {
                    combat.blockers.insert(*b, *a);
                    self.battlefield.blocking.insert(*b);
                    if combat.blocked.insert(*a).is_none() {
                        blocked.push(*a);
                    }
                }
                if !declared.is_empty() {
                    self.trigger_on(Event::Blocked {
                        blockers: declared.iter().map(|(b, _)| *b).collect(),
                        blocked,
                    });
                }
                self.declare_blockers(rest);
            }
            (
                Waiting::Assign {
                    source,
                    to,
                    left,
                    mut assigned,
                    first,
                    ..
                },
                Answer::Assign(amounts),
            ) => {
                let Decision::Assign { power, lethal, .. } = self.decision() else {
                    unreachable!("assigning damage")
                };
                let to_player = to.iter().position(|t| matches!(t, Target::Player(_)));
                let blockers_lethal = to
                    .iter()
                    .zip(amounts)
                    .zip(&lethal)
                    .all(|((t, n), l)| matches!(t, Target::Player(_)) || n >= l);
                let legal = amounts.len() == to.len()
                    && amounts.iter().sum::<u32>() == power
                    && to_player.is_none_or(|k| amounts[k] == 0 || blockers_lethal);
                if !legal {
                    return Err(Rejected::Illegal(answer));
                }
                for (t, n) in to.iter().zip(amounts) {
                    if *n > 0 {
                        assigned.push((source, *t, *n));
                    }
                }
                self.assign_from(left, assigned, first);
            }
            (
                Waiting::Scry {
                    player,
                    cards,
                    resume,
                },
                Answer::Scry { top, bottom },
            ) => {
                let mut given: Vec<CardId> = top.iter().chain(bottom).copied().collect();
                given.sort_unstable();
                let mut looked = cards.clone();
                looked.sort_unstable();
                if given != looked {
                    return Err(Rejected::Illegal(answer));
                }
                let library = &mut self.players[player.0 as usize].library;
                library.keep(|c| !cards.contains(c));
                for c in top.iter().rev() {
                    library.push_front(*c);
                }
                library.extend(bottom.iter().copied());
                self.follow(resume);
            }
            (
                Waiting::ReturnCommander {
                    owner,
                    card,
                    then,
                    passes,
                },
                Answer::CommandZone(to_command),
            ) => {
                self.commanders_moved.keep(|c| *c != card);
                if *to_command {
                    self.players[owner.0 as usize]
                        .graveyard
                        .keep(|c| *c != card);
                    self.exile.keep(|c| *c != card);
                    self.command.push_back(card);
                }
                self.give_priority(then, passes);
            }
            (
                Waiting::LegendRule {
                    among,
                    then,
                    passes,
                    ..
                },
                Answer::Keep(kept),
            ) if among.contains(kept) => {
                // CR 704.3: the rest go at once, one event.
                let began = self.begin_together();
                for id in among.iter().filter(|id| *id != kept) {
                    self.put_in_graveyard(*id);
                }
                self.end_together(began);
                self.give_priority(then, passes);
            }
            (
                Waiting::RevealOrEnterTapped {
                    player,
                    card,
                    filter,
                    tapped,
                    then,
                },
                Answer::Pick(pick),
            ) => {
                let reveals = match pick {
                    None => false,
                    // CR 701.20b: revealing it moves nothing.
                    Some(c) if self.in_hand_matching(player, &filter).0.contains(c) => true,
                    Some(_) => return Err(Rejected::Illegal(answer)),
                };
                self.place(card, player, tapped || !reveals, then);
            }
            (
                Waiting::DiscardToEnter {
                    player,
                    card,
                    tapped,
                    then,
                    ..
                },
                Answer::Pick(pick),
            ) => {
                let Decision::DiscardToEnter { legal, .. } = self.decision() else {
                    unreachable!("waiting on a discard to enter")
                };
                match pick {
                    Some(c) if legal.contains(c) => {
                        self.discard(player, &[*c]);
                        self.place(card, player, tapped, then);
                    }
                    None => {
                        let owner = self.owner(card);
                        // It never entered, so it is no copy (CR 707.5).
                        self.cards[card.0 as usize].copy = None;
                        self.put_into_graveyard(owner, card, Left::Elsewhere);
                        self.proceed(then);
                    }
                    _ => return Err(Rejected::Illegal(answer)),
                }
            }
            (
                Waiting::AbilityMode {
                    player,
                    card,
                    object,
                    cost,
                },
                Answer::AbilityMode(k),
            ) => {
                if !self.choosable_ability_modes(player, object).contains(k) {
                    return Err(Rejected::Illegal(answer));
                }
                let Some(StackObject::Ability {
                    source,
                    printed,
                    ability,
                    mode,
                    ..
                }) = self.stack.back_mut()
                else {
                    unreachable!("an ability being activated is on top of the stack")
                };
                *mode = Some(*k);
                let (source, printed, ability) = (*source, *printed, *ability);
                let Some(Ok(def)) = self.face_runs(source, printed).activated.get(&ability) else {
                    unreachable!("only an ability that runs is activated")
                };
                let slots = def
                    .mode(*k)
                    .expect("an offered mode is one of its modes")
                    .targets
                    .clone();
                self.ability_announced(player, card, object, cost, slots);
            }
            (Waiting::TriggerMode { pending, then }, Answer::TriggerMode(k)) => {
                if !self.choosable_trigger_modes(&pending).contains(k) {
                    return Err(Rejected::Illegal(answer));
                }
                let TriggerOf::Printed(side, n) = pending.ability else {
                    unreachable!("only a printed trigger waits on its mode")
                };
                // Back in front of the others, to be put on the stack with
                // its mode's targets.
                self.pending.push_front(Pending {
                    ability: TriggerOf::Moded(side, n, *k),
                    ordered: true,
                    ..pending
                });
                self.give_priority(then, 0);
            }
            (
                Waiting::Mode {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Mode(mode),
            ) => {
                if !self.choosable_modes(player, card).contains(mode) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(SpellText::Modes(modes)) = &self.runs_of(card).spell {
                    if let Some((_, Err(refusal))) = modes.iter().find(|(k, _)| k == mode) {
                        return Err(Rejected::Refused {
                            card: self
                                .known(card)
                                .map(|k| k.text.name.clone())
                                .unwrap_or_default(),
                            refusal: refusal.clone(),
                        });
                    }
                }
                if let Some(StackObject::Spell { mode: m, .. }) = self.stack.back_mut() {
                    *m = *mode;
                }
                self.gift_or_kicker(player, card, base, from_command);
            }
            (
                Waiting::AnnounceX {
                    player,
                    card,
                    object,
                    symbols,
                    at_most,
                    slots,
                    cards,
                    owed,
                },
                Answer::X(x),
            ) => {
                let Some(more) = x.checked_mul(symbols) else {
                    return Err(Rejected::Illegal(answer));
                };
                if at_most.is_some_and(|most| *x > most) {
                    return Err(Rejected::Illegal(answer));
                }
                let source = self.source_chars(card, Some(object));
                if !self.x_leaves_targets(&slots, player, source.as_ref(), Some(object), *x) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(StackObject::Ability { x: announced, .. }) = self.stack.back_mut() {
                    *announced = Some(*x);
                }
                let owed = owed.unwrap_or_default().plus_generic(more);
                let owed = (owed != ManaCost::default()).then_some(owed);
                self.ability_targets(player, card, object, slots, cards, owed);
            }
            (
                Waiting::CyclingX {
                    player,
                    card,
                    symbols,
                    owed,
                },
                Answer::X(x),
            ) => {
                let Some(more) = x.checked_mul(symbols) else {
                    return Err(Rejected::Illegal(answer));
                };
                if let Some(StackObject::Ability { x: announced, .. }) = self.stack.back_mut() {
                    *announced = Some(*x);
                }
                let owed = owed.unwrap_or_default().plus_generic(more);
                let owed = (owed != ManaCost::default()).then_some(owed);
                self.cycled(player, card, Some(*x));
                self.pay_ability(player, card, None, owed);
            }
            (
                Waiting::Gift {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Gift(to),
            ) => {
                if to.is_some_and(|q| !self.gift_opponents(player).contains(&q)) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(StackObject::Spell { gift, .. }) = self.stack.back_mut() {
                    *gift = *to;
                }
                self.kicker_or_targets(player, card, base, from_command);
            }
            (
                Waiting::Kicker {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Kick(kick),
            ) => {
                let base = if *kick {
                    if let Some(StackObject::Spell { kicked, .. }) = self.stack.back_mut() {
                        *kicked = true;
                    }
                    base.plus(self.runs_of(card).kicker.as_ref().expect("a kicker"))
                } else {
                    base
                };
                self.buyback_or_x(player, card, base, from_command);
            }
            (
                Waiting::Divide {
                    player,
                    card,
                    slots,
                    n,
                    owed,
                    from_command,
                },
                Answer::Divide(amounts),
            ) => {
                let among = self.divided_among(&slots);
                if amounts.len() != among.len()
                    || amounts.contains(&0)
                    || amounts.iter().try_fold(0u32, |a, k| a.checked_add(*k)) != Some(n)
                {
                    return Err(Rejected::Illegal(answer));
                }
                self.divide(card, &slots, amounts);
                self.waiting = Waiting::Paying {
                    player,
                    spell: card,
                    owed,
                    paying: Paying::Spell { from_command },
                };
            }
            (
                Waiting::Buyback {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Buyback(buy),
            ) => {
                // CR 601.2f, 702.27a: Forbid's "Buyback—Discard two cards"
                // beside the "exile three other cards from your graveyard"
                // of an escape Underworld Breach grants.
                if *buy && self.other_costs_bought(card, true).is_none() {
                    return Err(Rejected::Refused {
                        card: self.card(card).expect("a card cast is known").name.clone(),
                        refusal: Unrunnable::new(
                            "a buyback beside a cost of its kind",
                            "pays a buyback that moves the same kind of thing as the rest \
                             of its cost, which the game can't pay together yet",
                        ),
                    });
                }
                let base = if *buy {
                    let (mana, _) = self.runs_of(card).buyback.clone().expect("a buyback");
                    self.bought_back.insert(card);
                    base.plus(&mana)
                } else {
                    base
                };
                self.x_or_targets(player, card, base, from_command);
            }
            // CR 107.4b: each {X} costs X generic mana.
            (
                Waiting::SpellX {
                    player,
                    card,
                    base,
                    from_command,
                    symbols,
                },
                Answer::X(x),
            ) => {
                let Some(owed) = x
                    .checked_mul(symbols)
                    .and_then(|more| base.checked_plus_generic(more))
                else {
                    return Err(Rejected::Illegal(answer));
                };
                let slots = self.spell_targets(card).unwrap_or_default(); // zero: a spell with no instructions targets nothing
                let source = self.spell_chars(card);
                if !self.x_leaves_targets(&slots, player, source.as_ref(), None, *x) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(StackObject::Spell { x: announced, .. }) = self.stack.back_mut() {
                    *announced = Some(*x);
                }
                self.choose_targets(player, card, owed, from_command);
            }
            (
                Waiting::ChooseCreatureType {
                    player,
                    card,
                    tapped,
                    then,
                },
                Answer::CreatureType(t),
            ) if vivisurgeons_insight::vocab::vocab()
                .creature_types
                .contains(&t.to_lowercase()) =>
            {
                let chosen = Subtype::Creature(lower::capitalised(t));
                self.arrive_chosen(card, player, tapped, Chosen::Type(chosen));
                self.proceed(then);
            }
            (
                Waiting::ChooseNameEntering {
                    player,
                    card,
                    tapped,
                    then,
                },
                Answer::Name(text),
            ) => {
                // CR 201.4: a card's name, not a token's.
                if lower::printed(text).is_err() {
                    return Err(Rejected::Illegal(answer));
                }
                // CR 201.4b, 201.4d: one face's or half's name, which the
                // answer, the whole card's text, doesn't say.
                if text.name.contains(" // ") {
                    return Err(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a card").to_string(),
                        refusal: Unrunnable::new(
                            "a card name of a card with two faces or halves",
                            "chooses the name of a card with two faces or halves, which is \
                             one face's name, as it enters (CR 201.4b, 201.4d)",
                        ),
                    });
                }
                let chosen = Chosen::Name(text.name.as_str().into());
                self.arrive_chosen(card, player, tapped, chosen);
                self.proceed(then);
            }
            (
                Waiting::EnterAsCopy {
                    player,
                    card,
                    of,
                    may,
                    tapped,
                    copy_tapped,
                    except,
                    then,
                },
                Answer::Copy(choice),
            ) => match choice {
                Some(o) if of.contains(o) => {
                    let copied = self.copiable(*o).expect("offered");
                    let name = copied.text.name.clone();
                    self.make_copy(card, &copied, &except, None)
                        .map_err(|refusal| Rejected::Refused {
                            card: name,
                            refusal,
                        })?;
                    self.enter_as_itself(card, player, tapped || copy_tapped, then);
                }
                None if may || of.is_empty() => {
                    self.enter_as_itself(card, player, tapped, then);
                }
                _ => return Err(Rejected::Illegal(answer)),
            },
            (
                Waiting::PayOrEnterTapped {
                    player,
                    card,
                    life,
                    tapped,
                    then,
                },
                Answer::PayLife(pay),
            ) => {
                if *pay {
                    // CR 119.4.
                    self.lose_life(player, life);
                }
                self.place(card, player, tapped || !pay, then);
            }
            (
                Waiting::Search {
                    player,
                    filter,
                    enters,
                    into,
                    mut resume,
                    ..
                },
                Answer::Find(found),
            ) => {
                let library = &self.player(player).library;
                // What it is, if it is in the library and its name known
                // or given now for a hidden card, and no search of this
                // instruction found it already.
                let read = match found {
                    Found::Card(c) | Found::Hidden(c, _)
                        if Self::found_already(&resume).contains(c) =>
                    {
                        return Err(Rejected::Illegal(answer))
                    }
                    Found::Nothing => None,
                    Found::Card(c) if library.contains(c) => match self.known(*c) {
                        Some(_) => Some((*c, None)),
                        None => return Err(Rejected::Illegal(answer)),
                    },
                    Found::Hidden(c, text) if library.contains(c) && self.known(*c).is_none() => {
                        Some((*c, Some(Face::of((**text).clone()))))
                    }
                    _ => return Err(Rejected::Illegal(answer)),
                };
                let card = match read {
                    None => None,
                    Some((c, named)) => {
                        let face = named
                            .clone()
                            .unwrap_or_else(|| self.cards[c.0 as usize].face.clone());
                        let known = Arc::clone(face.up().expect("checked known"));
                        if let Some(refused) = self.breaks_presumption(c, &known) {
                            return Err(refused);
                        }
                        match known.found_by(&filter, enters) {
                            Ok(true) => {}
                            Ok(false) => return Err(Rejected::Illegal(answer)),
                            Err(refusal) => {
                                return Err(Rejected::Refused {
                                    card: known.text.name.clone(),
                                    refusal,
                                })
                            }
                        }
                        if let Some(named) = named {
                            self.cards[c.0 as usize].face = named;
                        }
                        Some(c)
                    }
                };
                // Found, it stays where it is until an instruction moves it.
                resume.found.insert(into, card.into_iter().collect());
                self.follow(resume);
            }
            (
                Waiting::Sacrifice {
                    player,
                    spell,
                    count,
                    filter,
                    then,
                },
                Answer::Sacrifice(chosen),
            ) => {
                let legal = self.sacrificable(player, &filter);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if chosen.len() != count as usize
                    || distinct.len() != chosen.len()
                    || !chosen.iter().all(|o| legal.contains(o))
                {
                    return Err(Rejected::Illegal(answer));
                }
                // CR 601.2h: which it was, for an instruction that reads
                // "the sacrificed creature".
                if let (AfterSacrifice::Ability, [o]) = (&then, chosen.as_slice()) {
                    if let Some(StackObject::Ability { seq, .. }) = self.stack.back() {
                        self.cost_sacrificed.insert(*seq, *o);
                    }
                }
                // Sacrificed together, one event (CR 603.2c).
                let began = self.begin_together();
                for o in chosen {
                    self.put_in_graveyard(*o);
                }
                self.end_together(began);
                match then {
                    AfterSacrifice::SpellRest => self.cards_or_return(player, spell),
                    AfterSacrifice::Ability => self.return_for_ability(player, spell),
                    AfterSacrifice::Resolving(resume) => self.follow(resume),
                }
            }
            (
                Waiting::TapForCost {
                    player,
                    spell,
                    count,
                    filter,
                    then,
                },
                Answer::Tap(chosen),
            ) => {
                let legal = self.tappable(player, &filter);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if chosen.len() != count as usize
                    || distinct.len() != chosen.len()
                    || !chosen.iter().all(|o| legal.contains(o))
                {
                    return Err(Rejected::Illegal(answer));
                }
                for o in chosen {
                    self.tap(*o);
                }
                match then {
                    AfterTap::Spell => self.sacrifice_or_rest(player, spell),
                    AfterTap::Ability => self.sacrifice_for_ability(player, spell),
                }
            }
            (
                Waiting::ReturnToHand {
                    player,
                    spell,
                    returned,
                    then,
                },
                Answer::ReturnToHand(chosen),
            ) => {
                let (count, legal) = self.returnable(player, &returned);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if chosen.len() != count as usize
                    || distinct.len() != chosen.len()
                    || !chosen.iter().all(|o| legal.contains(o))
                {
                    return Err(Rejected::Illegal(answer));
                }
                for o in chosen {
                    self.leave_battlefield(*o, Zone::Hand);
                }
                match then {
                    AfterReturn::Spell => self.cast_done(player, spell),
                    AfterReturn::Ability => self.ability_activated(player),
                    AfterReturn::Resolving(resume) => self.follow(resume),
                }
            }
            (
                Waiting::PayCards {
                    player,
                    source,
                    cards,
                    then,
                },
                Answer::Choose(chosen),
            ) => {
                let (legal, _) = self.payable_cards(player, &cards);
                let distinct: BTreeSet<&CardId> = chosen.iter().collect();
                if chosen.len() != cards.count as usize
                    || distinct.len() != chosen.len()
                    || !chosen.iter().all(|c| legal.contains(c))
                {
                    return Err(Rejected::Illegal(answer));
                }
                match cards.how {
                    // CR 701.9a.
                    lower::PaidWith::Discard => self.discard(player, chosen),
                    lower::PaidWith::ExileFromGraveyard => {
                        let p = &mut self.players[player.0 as usize];
                        p.graveyard.keep(|c| !chosen.contains(c));
                        for c in chosen {
                            self.put_in_exile(*c);
                        }
                    }
                    lower::PaidWith::ExileFromHand => {
                        let p = &mut self.players[player.0 as usize];
                        p.hand.keep(|c| !chosen.contains(c));
                        for c in chosen {
                            self.put_in_exile(*c);
                        }
                    }
                }
                match then {
                    AfterCards::AbilityMana(owed) => {
                        self.pay_mana_for_ability(player, source, owed)
                    }
                    AfterCards::SpellRest => {
                        // CR 107.3a: the X is the exiled card's mana value,
                        // fixed here as the card is paid rather than
                        // announced first (CR 601.2b), which allows the
                        // same casts. Only a card the engine reads is
                        // legal.
                        if cards.x_is_mana_value() {
                            let x = match chosen.as_slice() {
                                [c] => self
                                    .known(*c)
                                    .and_then(|k| k.printed.as_ref())
                                    .map(|ch| ch.mana_value),
                                _ => None,
                            }
                            .expect("one legal card, read");
                            for o in self.stack.iter_mut() {
                                if let StackObject::Spell {
                                    card, x: spell_x, ..
                                } = o
                                {
                                    if *card == source {
                                        *spell_x = Some(x);
                                    }
                                }
                            }
                        }
                        self.return_or_cast(player, source);
                    }
                }
            }
            (Waiting::PayLifeOr { player, life, at }, Answer::PayLife(pay)) => {
                let mut at = at;
                if *pay {
                    self.lose_life(player, life);
                    *at.next.last_mut().expect("a cursor") += 1;
                } else {
                    at.next.push(0);
                }
                self.follow(at);
            }
            (
                Waiting::PayUnless {
                    player,
                    owed,
                    pays_for,
                    at,
                },
                Answer::Pay(pay),
            ) if self.payments(player, &owed).contains(pay) => {
                let mut at = at;
                // Into the instructions it holds, or past them.
                let follow = |at: &mut Resuming, inside: bool| {
                    if inside {
                        at.next.push(0);
                    } else {
                        *at.next.last_mut().expect("a cursor") += 1;
                    }
                };
                match self.pay_life(player, *pay) {
                    Payment::Mana(a) => self.activate(player, a),
                    Payment::Spend(spent) => {
                        let pool = &mut self.players[player.0 as usize].pool;
                        *pool = pool.minus(&spent);
                        follow(&mut at, pays_for);
                        self.follow(at);
                    }
                    Payment::Cancel => {
                        follow(&mut at, !pays_for);
                        self.follow(at);
                    }
                    Payment::SpendPayingLife(..) => unreachable!("its life paid"),
                }
            }
            (Waiting::MayPayX { at, .. }, Answer::May(false)) => {
                let mut at = at;
                *at.next.last_mut().expect("a cursor") += 1;
                self.follow(at);
            }
            (
                Waiting::MayPayX {
                    player,
                    symbols,
                    base,
                    at,
                },
                Answer::X(x),
            ) => {
                let Some(owed) = x
                    .checked_mul(symbols)
                    .and_then(|more| base.checked_plus_generic(more))
                else {
                    return Err(Rejected::Illegal(answer));
                };
                self.waiting = Waiting::PayX {
                    player,
                    owed,
                    x: *x,
                    at,
                };
            }
            (
                Waiting::PayX {
                    player,
                    owed,
                    x,
                    at,
                },
                Answer::Pay(pay),
            ) if self.payments(player, &owed).contains(pay) => {
                let mut at = at;
                match self.pay_life(player, *pay) {
                    Payment::Mana(a) => self.activate(player, a),
                    Payment::Spend(spent) => {
                        let pool = &mut self.players[player.0 as usize].pool;
                        *pool = pool.minus(&spent);
                        at.paid.get_or_insert_with(Default::default).x = Some(x);
                        at.next.push(0);
                        self.follow(at);
                    }
                    Payment::Cancel => {
                        *at.next.last_mut().expect("a cursor") += 1;
                        self.follow(at);
                    }
                    Payment::SpendPayingLife(..) => unreachable!("its life paid"),
                }
            }
            (Waiting::DiscardUnless { player, at, .. }, Answer::Pick(pick)) => {
                let Decision::DiscardUnless { legal, .. } = self.decision() else {
                    unreachable!("waiting on a discard")
                };
                let mut at = at;
                match pick {
                    Some(c) if legal.contains(c) => {
                        self.discard(player, &[*c]);
                        *at.next.last_mut().expect("a cursor") += 1;
                    }
                    None => at.next.push(0),
                    Some(_) => return Err(Rejected::Illegal(answer)),
                }
                self.follow(at);
            }
            (
                Waiting::SacrificeUnless {
                    player,
                    filter,
                    power,
                    at,
                },
                Answer::Sacrifice(chosen),
            ) => {
                let legal = self.sacrificable(player, &filter);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                let total: u32 = chosen.iter().map(|o| self.power(*o)).sum();
                if distinct.len() != chosen.len()
                    || !chosen.iter().all(|o| legal.contains(o))
                    || (!chosen.is_empty() && total < power)
                {
                    return Err(Rejected::Illegal(answer));
                }
                let mut at = at;
                if chosen.is_empty() {
                    at.next.push(0);
                } else {
                    let began = self.begin_together();
                    for o in chosen {
                        self.put_in_graveyard(*o);
                    }
                    self.end_together(began);
                    *at.next.last_mut().expect("a cursor") += 1;
                }
                self.follow(at);
            }
            (
                Waiting::ReturnUnless {
                    player,
                    returned,
                    at,
                },
                Answer::ReturnToHand(chosen),
            ) => {
                let (count, legal) = self.returnable(player, &returned);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if !chosen.is_empty()
                    && (chosen.len() != count as usize
                        || distinct.len() != chosen.len()
                        || !chosen.iter().all(|o| legal.contains(o)))
                {
                    return Err(Rejected::Illegal(answer));
                }
                let mut at = at;
                if chosen.is_empty() {
                    at.next.push(0);
                } else {
                    for o in chosen {
                        self.leave_battlefield(*o, Zone::Hand);
                    }
                    *at.next.last_mut().expect("a cursor") += 1;
                }
                self.follow(at);
            }
            (
                Waiting::ChooseMana {
                    player,
                    options,
                    resume,
                },
                Answer::Mana(mana),
            ) if options.contains(mana) => {
                self.players[player.0 as usize].pool.add_all(mana);
                self.follow(resume);
            }
            (
                Waiting::FromOutside {
                    player,
                    filter,
                    resume,
                },
                Answer::FromOutside(text),
            ) => {
                if let Some(text) = text {
                    // CR 903.11a: in a Commander game, not a card of a
                    // name their starting deck had or they own in the
                    // game, which a deck of hidden cards doesn't say.
                    if self.players[player.0 as usize].identity.is_some() {
                        return Err(Rejected::Refused {
                            card: text.name.clone(),
                            refusal: Unrunnable::new(
                                "a card from outside a Commander game",
                                "a card brought into a Commander game can't share a name with \
                                 one its player's starting deck had or one they own in the \
                                 game (CR 903.11a), which the engine doesn't know of every card",
                            ),
                        });
                    }
                    // CR 108.5, 309.2d: a nontraditional card, a plane's
                    // or a scheme's, stays outside the game.
                    const NONTRADITIONAL: [&str; 6] = [
                        "Plane",
                        "Phenomenon",
                        "Scheme",
                        "Vanguard",
                        "Conspiracy",
                        "Dungeon",
                    ];
                    if text
                        .type_line
                        .split(|c: char| !c.is_alphabetic())
                        .any(|w| NONTRADITIONAL.contains(&w))
                    {
                        return Err(Rejected::Refused {
                            card: text.name.clone(),
                            refusal: Unrunnable::new(
                                "a nontraditional card from outside the game",
                                "a nontraditional card isn't brought into the game from \
                                 outside it (CR 108.5)",
                            ),
                        });
                    }
                    // A card in a hand has its front's characteristics, or
                    // its halves' together (CR 712.8a, 709.4).
                    if !lower::printed(text).is_ok_and(|c| filter.matches(&c)) {
                        return Err(Rejected::Illegal(answer));
                    }
                    // Their companion is outside the game until it is put
                    // into their hand (CR 702.139c), so a wish for it
                    // brings that card.
                    let companion = self.players[player.0 as usize]
                        .companion
                        .filter(|c| self.face_name(*c) == Some(text.name.as_str()));
                    let card = match companion {
                        Some(c) => {
                            self.players[player.0 as usize].companion = None;
                            c
                        }
                        None => {
                            self.cards.push_back(CardEntry {
                                owner: player,
                                commander: false,
                                made: Made::Card,
                                face: Face::of((**text).clone()),
                                copy: None,
                            });
                            CardId(self.cards.len() as u32 - 1)
                        }
                    };
                    self.players[player.0 as usize].hand.push_back(card);
                }
                self.follow(resume);
            }
            (Waiting::ChooseName { filter, resume, .. }, Answer::Name(text)) => {
                // CR 201.4b: a split card's name is one half's, which the
                // answer, the whole card's text, doesn't say.
                if text.layout() == Some(TwoFaced::Split) {
                    return Err(Rejected::Refused {
                        card: text.name.clone(),
                        refusal: Unrunnable::new(
                            "a card name of a split card's halves together",
                            "a name chosen is one half's, not both (CR 201.4b)",
                        ),
                    });
                }
                // CR 201.4a: a card whose Oracle text has the
                // characteristics, not a token; of a split card's half,
                // that half's (CR 201.4b).
                if !lower::printed(text).is_ok_and(|c| filter.matches(&c)) {
                    return Err(Rejected::Illegal(answer));
                }
                let mut resume = resume;
                resume.name = Some(text.name.as_str().into());
                self.follow(resume);
            }
            (
                Waiting::SearchNamed {
                    whose,
                    name,
                    up_to,
                    resume,
                    ..
                },
                Answer::Finds(found),
            ) => {
                let q = self.player(whose);
                let distinct: BTreeSet<CardId> = found
                    .iter()
                    .filter_map(|f| match f {
                        Found::Card(c) | Found::Hidden(c, _) => Some(*c),
                        Found::Nothing => None,
                    })
                    .collect();
                if found.len() > up_to as usize || distinct.len() != found.len() {
                    return Err(Rejected::Illegal(answer));
                }
                // Where each was found, and its face if named now.
                enum In {
                    Graveyard,
                    Hand,
                    Library,
                }
                let mut taken: Vec<(CardId, In, Option<Face>)> = Vec::new();
                for f in found {
                    let (c, face) = match f {
                        Found::Card(c) if self.card(*c).is_some_and(|t| t.has_name(&name)) => {
                            (*c, None)
                        }
                        Found::Hidden(c, text)
                            if text.name.as_str() == &*name && self.known(*c).is_none() =>
                        {
                            let face = Face::of((**text).clone());
                            let known = Arc::clone(face.up().expect("named"));
                            if let Some(refused) = self.breaks_presumption(*c, &known) {
                                return Err(refused);
                            }
                            (*c, Some(face))
                        }
                        _ => return Err(Rejected::Illegal(answer)),
                    };
                    let zone = if q.graveyard.contains(&c) && face.is_none() {
                        In::Graveyard
                    } else if q.hand.contains(&c) {
                        In::Hand
                    } else if q.library.contains(&c) {
                        In::Library
                    } else {
                        return Err(Rejected::Illegal(answer));
                    };
                    taken.push((c, zone, face));
                }
                let linked = (!matches!(resume.what, Instructions::Spell { .. }))
                    .then_some(resume.object)
                    .flatten();
                let mut from_hand = 0;
                for (c, zone, face) in taken {
                    if let Some(face) = face {
                        self.cards[c.0 as usize].face = face;
                    }
                    let player = &mut self.players[whose.0 as usize];
                    match zone {
                        In::Graveyard => player.graveyard.keep(|x| *x != c),
                        In::Hand => {
                            player.hand.keep(|x| *x != c);
                            from_hand += 1;
                        }
                        In::Library => player.library.keep(|x| *x != c),
                    }
                    self.put_in_exile(c);
                    if let Some(source) = linked {
                        self.exiled_with.insert(c, source);
                    }
                }
                // CR 701.24a.
                let mut library = std::mem::take(&mut self.players[whose.0 as usize].library);
                self.rng.shuffle(&mut library);
                self.players[whose.0 as usize].library = library;
                self.shuffled += 1;
                for _ in 0..from_hand {
                    self.draw(whose);
                }
                self.follow(resume);
            }
            (
                Waiting::ChangeTarget {
                    spell,
                    options,
                    resume,
                    ..
                },
                Answer::NewTarget(t),
            ) => {
                if !options.contains(t) {
                    return Err(Rejected::Illegal(answer));
                }
                let k = self
                    .stack
                    .iter()
                    .position(|o| matches!(o, StackObject::Spell { card, .. } if *card == spell))
                    .expect("the spell whose target changes is on the stack");
                if let Some(StackObject::Spell { targets, .. }) = self.stack.get_mut(k) {
                    *targets = vec![*t];
                }
                // Its new target becomes its target (CR 115.7a), as the
                // rulings on Misdirection say: what triggers on becoming a
                // target triggers, ward too. Heroic, a trigger on casting,
                // doesn't.
                self.became_targets_of(k);
                self.follow(resume);
            }
            (Waiting::ChooseDamageSource { player, of, resume }, Answer::DamageSource(o)) => {
                if !self.damage_sources(&of).0.contains(o) {
                    return Err(Rejected::Illegal(answer));
                }
                self.next_shields.push(NextShield {
                    to: player,
                    source: *o,
                    of,
                });
                self.follow(resume);
            }
            // CR 701.59a: cards of their graveyard, each once, whose mana
            // values total `n` or more.
            (Waiting::CollectEvidence { player, n, resume }, Answer::Choose(cards)) => {
                let (known, _) = self.evidence(player, None);
                let mut total = 0u32;
                for (k, c) in cards.iter().enumerate() {
                    let Some((_, mv)) = known.iter().find(|(x, _)| x == c) else {
                        return Err(Rejected::Illegal(answer));
                    };
                    if cards[..k].contains(c) {
                        return Err(Rejected::Illegal(answer));
                    }
                    total += mv;
                }
                if total < n {
                    return Err(Rejected::Illegal(answer));
                }
                for c in cards {
                    self.players[player.0 as usize].graveyard.keep(|g| g != c);
                    self.put_in_exile(*c);
                }
                self.follow(resume);
            }
            (Waiting::ChooseDamageSource { of, resume, .. }, Answer::DamageSourceElsewhere(c)) => {
                if !self.damage_sources(&of).1.contains(c) {
                    return Err(Rejected::Illegal(answer));
                }
                let card = self
                    .face_name(resume.what.card())
                    .unwrap_or("an instruction")
                    .to_string();
                return Err(Rejected::Refused {
                    card,
                    refusal: Unrunnable::new(
                        "a damage source off the battlefield",
                        "chooses a source of damage that isn't a permanent: a spell, an \
                         ability's source off the battlefield, or an object in the command zone",
                    ),
                });
            }
            (Waiting::ChooseColor { on, resume, .. }, Answer::Color(c)) => {
                // CR 611.2c: the set it affects fixed as it resolves.
                let set = self.objects_on(&resume, &on);
                if !set.is_empty() {
                    let grant = model::Op::Grant(model::Ability::Keyword(
                        model::Keyword::Protection(model::Quality::Color(*c)),
                    ));
                    let t = self.battlefield.resolve(set, vec![grant]);
                    self.until_end_of_turn.push(t);
                }
                self.follow(resume);
            }
            _ => return Err(Rejected::Illegal(answer)),
        }
        Ok(self.decision())
    }

    fn actions(&self, p: PlayerId) -> Vec<Action> {
        let mut actions = vec![Action::Pass];
        let player = self.player(p);
        // CR 117.1a: a noninstant spell, and a land, only in your main
        // phase with the stack empty.
        let sorcery_speed = p == self.active && self.step.is_main() && self.stack.is_empty();
        // One land a turn, more for each static that lets its controller
        // play an additional one (CR 305.2, 305.2a).
        if sorcery_speed && player.lands_played < 1 + self.extra_lands(p) {
            actions.extend(
                player
                    .hand
                    .iter()
                    .copied()
                    .chain(self.may_play_lands(p))
                    .filter(|c| self.card(*c).is_some_and(|t| is_land(&t.type_line)))
                    .map(Action::PlayLand),
            );
            // CR 712.12: a modal double-faced card played by its land face.
            actions.extend(
                player
                    .hand
                    .iter()
                    .filter(|c| {
                        self.two_faces(**c).is_some_and(|two| {
                            two.layout == TwoFaced::Modal && is_land(&two.back.text.type_line)
                        })
                    })
                    .map(|c| Action::PlayBack(*c)),
            );
        }
        // CR 702.29a: cycling any time its owner has priority, but of a
        // card whose name is banned (CR 602.5).
        let cycles: Vec<CardId> = player
            .hand
            .iter()
            .filter(|c| {
                self.known(**c)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|r| r.cycling.is_some())
            })
            .copied()
            .collect();
        if !cycles.is_empty() {
            let banned = self.banned_names(&self.characteristics());
            actions.extend(
                cycles
                    .into_iter()
                    .filter(|c| self.face_name(*c).is_some_and(|n| !banned.contains(n)))
                    .map(Action::Cycle),
            );
        }
        // CR 702.128a, 702.129a, 602.5d: embalm and eternalize from the
        // graveyard as a sorcery, but of a card whose name is banned (CR
        // 602.5).
        if sorcery_speed {
            let banned = self.banned_names(&self.characteristics());
            actions.extend(
                player
                    .graveyard
                    .iter()
                    .filter(|c| {
                        self.known(**c)
                            .and_then(|k| k.runs.as_ref().ok())
                            .is_some_and(|r| r.graveyard_copy.is_some())
                            && self.face_name(**c).is_some_and(|n| !banned.contains(n))
                    })
                    .map(|c| Action::CopyFromGraveyard(*c)),
            );
        }
        // CR 113.6m, 602.5, 602.5d: an ability that functions only in its
        // owner's graveyard, at its timing, but of a card whose name is
        // banned (CR 602.5). With no limit it may be activated any time
        // its owner has priority (CR 602.2, 117.1b).
        let upkeep = p == self.active && self.step == Step::Upkeep;
        let banned = self.banned_names(&self.characteristics());
        for c in &player.graveyard {
            let Some(runs) = self.known(*c).and_then(|k| k.runs.as_ref().ok()) else {
                continue;
            };
            if runs.graveyard_abilities.is_empty()
                || self.face_name(*c).is_none_or(|n| banned.contains(n))
            {
                continue;
            }
            for (n, def) in &runs.graveyard_abilities {
                let limits = &def.limits;
                if limits.sorcery_speed && !sorcery_speed || limits.your_upkeep && !upkeep {
                    continue;
                }
                actions.push(Action::ActivateFromGraveyard(*c, *n));
            }
        }
        let from_command = self
            .command
            .iter()
            .filter(|c| self.owner(**c) == p && self.cards[c.0 as usize].commander);
        let castable = |c: CardId, known: &Known| {
            let known = self.evaluated(c, known);
            // CR 305.9; a card with no mana cost can't be paid for, and
            // alternative costs aren't modelled (CR 118.6).
            if is_land(&known.text.type_line) || matches!(known.cost, Ok(None)) {
                return false;
            }
            // CR 601.2c: a spell with a target slot nothing can fill can't
            // be cast; CR 601.2h: nor one whose additional cost can't be
            // paid.
            let (targetable, payable) = match &known.runs {
                Ok(runs) => (
                    self.spell_targetable(runs, p, known.printed.as_ref()),
                    runs.additional
                        .as_ref()
                        .is_none_or(|more| self.other_payable(p, c, more)),
                ),
                _ => (true, true),
            };
            (sorcery_speed || self.instant_speed(known)) && targetable && payable
        };
        for c in player.hand.iter().chain(from_command) {
            // A hidden card can't be cast: nothing says what it is.
            let Some(known) = self.known(*c) else {
                continue;
            };
            if castable(*c, known) {
                actions.push(Action::Cast(*c));
            }
            // CR 712.11b: a modal double-faced card cast by its back face,
            // only that face evaluated (CR 712.11c); CR 715.3: an
            // adventurer card as an Adventure, only its alternative
            // characteristics (CR 715.3a).
            if self
                .two_faces(*c)
                .is_some_and(|two| two.layout.casts_back() && castable(*c, &two.back))
            {
                actions.push(Action::CastBack(*c));
            }
        }
        // CR 702.62a, 116.2f: suspend, when the card could begin to be
        // cast from hand, whatever its mana cost (Lotus Bloom has none).
        for c in player.hand.iter() {
            let Some(known) = self.known(*c) else {
                continue;
            };
            if let Ok(runs) = &known.runs {
                if runs.suspend.is_some() && (sorcery_speed || self.instant_speed(known)) {
                    actions.push(Action::Suspend(*c));
                }
            }
        }
        // CR 702.170a, 116.2k: plot, in its owner's main phase with the
        // stack empty, whatever the card's type.
        if sorcery_speed {
            for c in player.hand.iter() {
                let Some(known) = self.known(*c) else {
                    continue;
                };
                if known.runs.as_ref().is_ok_and(|r| r.plot.is_some()) {
                    actions.push(Action::Plot(*c));
                }
            }
        }
        // CR 601.3: a card a permanent's permission lets its controller
        // cast from their graveyard, once a turn for each permanent and
        // permission, as its type allows (CR 117.1a).
        let graveyards_closed = self.graveyards_cant_be_cast_from();
        for (id, n, spells) in self.graveyard_permissions(p) {
            if graveyards_closed {
                break;
            }
            for c in player.graveyard.iter() {
                // A hidden card can't be cast: nothing says what it is.
                let Some(known) = self.known(*c) else {
                    continue;
                };
                // One whose characteristics the layers can't read is
                // offered, and its cast refuses it by name.
                let fits = known.printed.as_ref().is_none_or(|ch| spells.matches(ch));
                if fits && castable(*c, known) {
                    actions.push(Action::CastPermitted(*c, id, n));
                }
            }
        }
        // CR 702.138a, 613.1f: a card a permanent of theirs grants escape,
        // cast from their graveyard for its mana cost and the grant's other
        // costs, as its type allows (CR 117.1a), as often as they can pay.
        for (id, n, grant) in self.escape_grants(p) {
            if graveyards_closed {
                break;
            }
            for c in player.graveyard.iter() {
                // A hidden card can't be cast: nothing says what it is.
                let Some(known) = self.known(*c) else {
                    continue;
                };
                // One whose characteristics the layers can't read is
                // offered, and its cast refuses it by name.
                let fits = known
                    .printed
                    .as_ref()
                    .is_none_or(|ch| grant.cards.matches(ch));
                // One whose additional cost clashes with the grant's is
                // offered, and its cast refuses it by name.
                let payable = match known.runs.as_ref().map(|r| &r.additional) {
                    Ok(Some(more)) => grant
                        .other
                        .and(more)
                        .is_none_or(|total| self.other_payable(p, *c, &total)),
                    _ => self.other_payable(p, *c, &grant.other),
                };
                if fits && payable && castable(*c, known) {
                    actions.push(Action::CastEscape(*c, id, n));
                }
            }
        }
        // CR 116.2g: the companion, in its owner's main phase with the
        // stack empty, once a game.
        if let (true, Some(c)) = (sorcery_speed, player.companion) {
            actions.push(Action::Companion(c));
        }
        // CR 702.170d: a plotted card cast on a later turn, in its owner's
        // main phase with the stack empty, whatever its type; its targets
        // still have to be choosable (CR 601.2c).
        if sorcery_speed {
            for (c, became) in self.plotted() {
                let Some(known) = self.known(c) else {
                    continue;
                };
                let targetable = match &known.runs {
                    Ok(runs) => self.spell_targetable(runs, p, known.printed.as_ref()),
                    _ => true,
                };
                if self.owner(c) == p
                    && became < self.turn
                    && !is_land(&known.text.type_line)
                    && targetable
                {
                    actions.push(Action::CastPlotted(c));
                }
            }
        }
        // CR 601.3, 113.6f: a card its own ability lets its owner cast
        // from their graveyard, as its type allows (CR 117.1a).
        for c in player.graveyard.iter() {
            let Some(known) = self.known(*c) else {
                continue;
            };
            let Ok(runs) = &known.runs else { continue };
            if !graveyards_closed
                && runs
                    .from_graveyard
                    .values()
                    .any(|g| self.permits_from_graveyard(p, g))
                && castable(*c, known)
            {
                actions.push(Action::Cast(*c));
            }
        }
        // CR 601.3: a card exiled with an effect allowing it to be
        // played, cast as its type allows (CR 117.1a).
        for c in self.may_play(p) {
            if self.known(c).is_some_and(|k| castable(c, k)) {
                actions.push(Action::Cast(c));
            }
        }
        // CR 715.3d: an adventurer card cast from exile, though not as an
        // Adventure.
        for c in self.adventuring(p) {
            if self.known(c).is_some_and(|k| castable(c, k)) {
                actions.push(Action::Cast(c));
            }
        }
        // CR 722.3c: a prepared permanent's copy of its prepare spell.
        for c in self.prepared(p) {
            if self.known(c).is_some_and(|k| castable(c, k)) {
                actions.push(Action::Cast(c));
            }
        }
        // CR 118.9, 601.2b: a card cast for an alternative cost, from the
        // zone that cost allows, with the timing its type has (CR
        // 117.1a), sneak's (CR 702.190a), or its type's while another
        // player is active (CR 102.1); one whose other costs can't be
        // paid isn't (CR 601.2h).
        let zones = [
            (lower::CastFrom::Hand, &player.hand),
            (lower::CastFrom::Graveyard, &player.graveyard),
        ];
        for (from, cards) in zones {
            for c in cards.iter() {
                let Some(known) = self.known(*c) else {
                    continue;
                };
                let Ok(runs) = &known.runs else { continue };
                if is_land(&known.text.type_line) || Game::spell_refusal(runs).is_err() {
                    continue;
                }
                let as_its_type = sorcery_speed || self.instant_speed(known);
                let targetable = self.spell_targetable(runs, p, known.printed.as_ref());
                let instant_or_sorcery = runs.lowered.chars.is(CardType::Instant)
                    || runs.lowered.chars.is(CardType::Sorcery);
                for (n, alt) in &runs.alternatives {
                    // CR 702.190a: sneak's, "any time you could cast an
                    // instant during your declare blockers step".
                    let timing = match alt.when {
                        lower::CastWhen::AsItsType => as_its_type,
                        lower::CastWhen::YourDeclareBlockers => {
                            p == self.active && self.step == Step::DeclareBlockers
                        }
                        lower::CastWhen::NotYourTurn => as_its_type && p != self.active,
                    };
                    let total = match &runs.additional {
                        Some(more) => alt
                            .other
                            .and(more)
                            .expect("an alternative its additional cost clashes with is dormant"),
                        None => alt.other.clone(),
                    };
                    let payable = self.other_payable(p, *c, &total);
                    // CR 101.2: Kunoros's "Players can't cast spells from
                    // graveyards".
                    let closed = from == lower::CastFrom::Graveyard && graveyards_closed;
                    // CR 118.9, 601.2b: Snuff Out's "If you control a
                    // Swamp", as the spell is proposed.
                    let allowed = alt.only_if.as_ref().is_none_or(|c| self.controls(p, c));
                    if alt.from == from
                        && !closed
                        && allowed
                        && timing
                        && (instant_or_sorcery || !alt.instant_or_sorcery)
                        && targetable
                        && payable
                    {
                        actions.push(Action::CastAlternative(*c, *n));
                    }
                }
            }
        }
        // CR 702.37c, 708.4: a face-down spell is a creature spell, cast
        // at sorcery speed; a hidden card may be one with morph.
        if sorcery_speed {
            actions.extend(
                player
                    .hand
                    .iter()
                    .filter(|c| match self.known(**c) {
                        None => true,
                        Some(k) => k.morph.is_some(),
                    })
                    .map(|c| Action::CastFaceDown(*c)),
            );
        }
        // CR 702.37e, 116.2b: any time its controller has priority, if it
        // would have a morph cost face up.
        if self.permanents.values().any(|perm| perm.face_down) {
            let all = self.characteristics();
            actions.extend(
                self.permanents
                    .iter()
                    .filter(|(id, perm)| {
                        perm.face_down
                            && all.get(*id).is_some_and(|c| c.controller == p)
                            && self.face_up_cost(perm.card).is_some()
                    })
                    .map(|(id, _)| Action::TurnFaceUp(*id)),
            );
        }
        actions.extend(self.mana_activations(p).into_iter().map(Action::Mana));
        actions.extend(self.activations(p).into_iter().map(Action::Activate));
        // CR 101.2: "can't cast spells" beats every permission to, and
        // suspending a card asks that it could be cast (CR 116.2f).
        if self.cant_cast.contains(&p) {
            actions.retain(|a| {
                !matches!(
                    a,
                    Action::Suspend(_)
                        | Action::Cast(_)
                        | Action::CastBack(_)
                        | Action::CastAlternative(..)
                        | Action::CastFaceDown(_)
                        | Action::CastPlotted(_)
                        | Action::CastPermitted(..)
                        | Action::CastEscape(..)
                )
            });
        }
        actions
    }

    /// The morph cost turning a card face up costs, if the engine runs
    /// the card and the cost.
    fn face_up_cost(&self, card: CardId) -> Option<ManaCost> {
        let k = self.known(card)?;
        match (&k.morph, &k.runs) {
            (Some(Morph::Mana(cost)), Ok(_)) => Some(cost.clone()),
            _ => None,
        }
    }

    /// Whether the card chosen from a hand now, to be exiled until the
    /// ability's source leaves, won't move because the source has left
    /// already (CR 610.3b).
    pub fn exile_until_source_left(&self) -> bool {
        match &self.waiting {
            Waiting::ChooseFromHand {
                then: lower::HandChoice::ExileUntilLeaves,
                resume,
                ..
            } => resume
                .object
                .is_some_and(|o| !self.permanents.contains_key(&o)),
            _ => false,
        }
    }

    /// The graveyard locks of the permanents on the battlefield now, by
    /// the abilities the layers leave them (CR 613.1f).
    fn graveyard_locks(&self) -> Vec<lower::GraveyardLock> {
        let mut out = Vec::new();
        for (id, c) in self.characteristics().iter() {
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &c.abilities {
                let Ability::Unread(n) = a else { continue };
                if let Some(lock) = runs.graveyard_locks.get(n) {
                    out.push(lock.clone());
                }
            }
        }
        out
    }

    /// Kunoros's "Players can't cast spells from graveyards" (CR 101.2).
    fn graveyards_cant_be_cast_from(&self) -> bool {
        self.graveyard_locks()
            .contains(&lower::GraveyardLock::CantCast)
    }

    /// Whether card `c`, in a graveyard, can't enter the battlefield (CR
    /// 101.2): a lock's filter matches it there. `Err` names a card a lock
    /// asks about whose characteristics aren't read.
    fn cant_enter_from_graveyard(&self, c: CardId) -> Result<bool, Rejected> {
        let filters: Vec<lower::CardFilter> = self
            .graveyard_locks()
            .into_iter()
            .filter_map(|l| match l {
                lower::GraveyardLock::CantEnter(f) => Some(f),
                lower::GraveyardLock::CantCast => None,
            })
            .collect();
        if filters.is_empty() {
            return Ok(false);
        }
        let Some(printed) = self.known(c).and_then(|k| k.printed.as_ref()) else {
            return Err(Rejected::Refused {
                card: self.face_name(c).unwrap_or("a hidden card").to_string(),
                refusal: Unrunnable::new(
                    "a card no one can read entering past a graveyard lock",
                    "a card leaves a graveyard for the battlefield past a \"can't enter\" \
                     the engine can't check it against",
                ),
            });
        };
        Ok(filters.iter().any(|f| f.matches(printed)))
    }

    /// The permissions `p`'s permanents give them now to cast a spell from
    /// their graveyard, each unused this turn (CR 601.3), with the spells
    /// each allows.
    fn graveyard_permissions(&self, p: PlayerId) -> Vec<(ObjectId, u16, lower::CardFilter)> {
        let mut out = Vec::new();
        for (id, c) in self.characteristics().iter() {
            if c.controller != p {
                continue;
            }
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &c.abilities {
                let Ability::Unread(n) = a else { continue };
                let Some(g) = runs.graveyard_casts.get(n) else {
                    continue;
                };
                if (!g.yours || self.active == p) && !self.used.contains(&(*id, *n)) {
                    out.push((*id, *n, g.spells.clone()));
                }
            }
        }
        out
    }

    /// The grants of escape `p`'s permanents give the cards in their
    /// graveyard now (CR 702.138a), by the abilities the layers leave them
    /// (CR 613.1f).
    fn escape_grants(&self, p: PlayerId) -> Vec<(ObjectId, u16, lower::GrantsEscape)> {
        let mut out = Vec::new();
        for (id, c) in self.characteristics().iter() {
            if c.controller != p {
                continue;
            }
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &c.abilities {
                let Ability::Unread(n) = a else { continue };
                if let Some(g) = runs.grants_escape.get(n) {
                    out.push((*id, *n, g.clone()));
                }
            }
        }
        out
    }

    /// Whether a permission to cast spells from `p`'s graveyard (CR 601.3)
    /// allows a card of this text by its printed characteristics, used
    /// this turn or not: one of a permanent `p` controls, or of a spell
    /// of theirs on the stack, which resolves before they cast again.
    pub fn permission_fits(&self, p: PlayerId, text: &CardText) -> bool {
        let Some(printed) = known(text.clone()).printed.clone() else {
            return false;
        };
        let fits = |runs: &Runnable, n: &u16| {
            runs.graveyard_casts
                .get(n)
                .is_some_and(|g| g.spells.matches(&printed))
        };
        let runs_of = |card: CardId| self.known(card).and_then(|k| k.runs.as_ref().ok());
        let on_battlefield = self.characteristics().iter().any(|(id, c)| {
            c.controller == p
                && runs_of(self.permanents[id].card).is_some_and(|runs| {
                    c.abilities
                        .iter()
                        .any(|a| matches!(a, Ability::Unread(n) if fits(runs, n)))
                })
        });
        let on_stack = self.stack.iter().any(|o| match o {
            StackObject::Spell {
                card, controller, ..
            } if *controller == p => runs_of(*card)
                .is_some_and(|runs| runs.graveyard_casts.keys().any(|n| fits(runs, n))),
            _ => false,
        });
        on_battlefield || on_stack
    }

    /// How many more lands than one `p` may play this turn (CR 305.2a).
    fn extra_lands(&self, p: PlayerId) -> u32 {
        // zero: no spell or ability gave `p` another land this turn.
        let this_turn = self.extra_lands_this_turn.get(&p).copied().unwrap_or(0);
        this_turn
            + self
                .characteristics()
                .iter()
                .filter(|(_, c)| c.controller == p)
                .map(|(id, c)| {
                    let Some(runs) = self
                        .known(self.permanents[id].card)
                        .and_then(|k| k.runs.as_ref().ok())
                    else {
                        return 0;
                    };
                    c.abilities
                        .iter()
                        .filter_map(|a| match a {
                            Ability::Unread(n) => runs.extra_lands.get(n).copied(),
                            _ => None,
                        })
                        .sum::<u32>()
                })
                .sum::<u32>()
    }

    /// Every activated ability other than a mana ability `p` can activate
    /// now (CR 117.1b), costs they can pay (CR 118.3, 119.4) and all.
    fn activations(&self, p: PlayerId) -> Vec<Activation> {
        let player = self.player(p);
        let mut out = Vec::new();
        let all = self.characteristics();
        let banned = self.banned_names(&all);
        for (id, chars) in all {
            if chars.controller != p {
                continue;
            }
            let perm = &self.permanents[&id];
            // CR 602.5.
            if self
                .face_name(perm.card)
                .is_some_and(|name| banned.contains(name))
            {
                continue;
            }
            let Some(runs) = self.known(perm.card).and_then(|k| k.runs.as_ref().ok()) else {
                continue;
            };
            for ability in &chars.abilities {
                let Ability::Unread(n) = ability else {
                    continue;
                };
                let Some(Ok(def)) = runs.activated.get(n) else {
                    continue;
                };
                // CR 602.5a.
                let sick = chars.is(CardType::Creature)
                    && !chars.abilities.contains(&Ability::Keyword(Keyword::Haste))
                    && !self.hasty.contains(&perm.card)
                    && player.turn_began.is_none_or(|t| perm.since >= t);
                // CR 602.5, 602.5b.
                let Ability::Unread(k) = ability else {
                    continue;
                };
                let cards_short = def.cost.cards.as_ref().is_some_and(|c| {
                    let (legal, unsure) = self.payable_cards(p, c);
                    legal.len() + unsure < c.count as usize
                });
                let counters_short = def
                    .cost
                    .remove_counters
                    .as_ref()
                    .is_some_and(|(kind, n)| self.counters_on(id, kind) < *n);
                // CR 606.3: in a main phase of its controller's turn with
                // the stack empty, once each turn of all its loyalty
                // abilities; CR 606.6: a negative cost only with as many
                // loyalty counters on it.
                let disloyal = match def.cost.loyalty {
                    None => false,
                    Some(cost) => {
                        !(p == self.active && self.step.is_main() && self.stack.is_empty())
                            || self.loyal.contains(&id)
                            || matches!(cost, lower::LoyaltyCost::Remove(n)
                                if self.counters_on(id, &Counter::loyalty()) < n)
                    }
                };
                // CR 118.3: the source sacrificed for itself is still here,
                // and one returned to its owner's hand as a cost first
                // (Recurring Nightmare under Opalescence) isn't.
                let return_short = def
                    .cost
                    .return_others
                    .as_ref()
                    .is_some_and(|(n, f)| self.sacrificable(p, f).len() < *n as usize);
                // CR 118.3: a tapped permanent can't be tapped to pay.
                let tap_short = def
                    .cost
                    .tap_others
                    .as_ref()
                    .is_some_and(|(n, f)| self.tappable(p, f).len() < *n as usize);
                let sacrifice_short = def.cost.sacrifice_others.as_ref().is_some_and(|(n, f)| {
                    let legal = self.sacrificable(p, &f.other_than(id));
                    let legal = legal
                        .iter()
                        .filter(|o| {
                            !((def.cost.return_itself || def.cost.exile_itself) && **o == id)
                        })
                        .count();
                    legal < *n as usize
                });
                if def.cost.tap && (perm.tapped || sick)
                    || cards_short
                    || counters_short
                    || disloyal
                    || sacrifice_short
                    || return_short
                    || tap_short
                    || def.cost.life > 0 && player.life < def.cost.life as i32
                    || def.limits.once_per_turn && self.used.contains(&(id, *k))
                    || def.limits.power_up && self.powered_up.contains(&(id, *k))
                    || !def
                        .limits
                        .only_if
                        .iter()
                        .all(|c| self.only_if_holds(c, p, id, &chars))
                    || def.limits.sorcery_speed
                        && !(p == self.active && self.step.is_main() && self.stack.is_empty())
                    // CR 602.5, 503.1.
                    || def.limits.your_upkeep && !(p == self.active && self.step == Step::Upkeep)
                {
                    continue;
                }
                // CR 602.2b, 601.2c: a target slot nothing can fill, in
                // its one program or in every mode of a modal one (CR
                // 700.2a).
                let source = Some(&chars);
                let fillable = |program: &lower::Program| {
                    program.targets.iter().all(|t| {
                        !self
                            .legal_targets(t, p, source, Some(id), TargetX::Unannounced)
                            .is_empty()
                    })
                };
                let offered = match &def.modes {
                    Some(modes) => modes.iter().any(|(_, m)| fillable(m)),
                    None => fillable(&def.program),
                };
                if !offered {
                    continue;
                }
                out.push(Activation {
                    source: id,
                    ability: *ability,
                });
            }
        }
        out
    }

    /// The names whose sources' activated abilities other than mana
    /// abilities can't be activated (CR 602.5, 605.1a): each chosen as it
    /// entered by a permanent that has Pithing Needle's restriction now.
    fn banned_names(&self, all: &BTreeMap<ObjectId, Chars>) -> BTreeSet<Box<str>> {
        let mut out = BTreeSet::new();
        for (id, chars) in all {
            let perm = &self.permanents[id];
            let Some(Ok(runs)) = self.known(perm.card).map(|k| &k.runs) else {
                continue;
            };
            let restricts = runs
                .bans_named
                .iter()
                .any(|n| chars.abilities.contains(&Ability::Unread(*n)));
            // One that became a copy where it was, entering never, chose
            // no name, and its "the chosen name" names none (CR 614.12a).
            if let (true, Some(name)) = (restricts, &perm.named) {
                out.insert(name.clone());
            }
        }
        out
    }

    /// The triggered abilities of a permanent with a mana ability whose
    /// cost sacrifices it that trigger on its own going to a graveyard
    /// from the battlefield (Terrarion's "{2}, {T}, Sacrifice this
    /// artifact: Add two mana in any combination of colors." and "When
    /// this artifact is put into a graveyard from the battlefield, draw a
    /// card."): those a log can show with the mana ability that put it
    /// there unlogged, as no mana ability goes on the stack (CR 605.3b).
    /// None for one with no such mana ability.
    pub fn sacrificed_for_mana_triggers(&self, id: ObjectId) -> Vec<TriggerOf> {
        let Some(perm) = self.permanents.get(&id) else {
            return Vec::new();
        };
        let Some(Ok(r)) = self.known(perm.card).map(|k| &k.runs) else {
            return Vec::new();
        };
        if !r
            .mana
            .values()
            .any(|m| m.sacrifice == Some(m::Sacrifice::Itself))
        {
            return Vec::new();
        }
        let printed = self.printed_up(perm.card);
        r.triggered
            .iter()
            .filter(|(_, t)| {
                t.event
                    .parts()
                    .iter()
                    .any(|e| matches!(e, TriggerEvent::Dies(f) if f.0.as_slice() == [Pred::Itself]))
            })
            .map(|(n, _)| TriggerOf::Printed(printed, *n))
            .collect()
    }

    /// Whether a permanent has a triggered ability that triggers on its
    /// becoming tapped (City of Brass) or being tapped for mana (Forbidden
    /// Orchard).
    pub fn triggers_on_tapping(&self, id: ObjectId) -> bool {
        let Some(perm) = self.permanents.get(&id) else {
            return false;
        };
        match self.known(perm.card).map(|k| &k.runs) {
            Some(Ok(r)) => r.triggered.values().any(|t| {
                t.event.parts().iter().any(|e| {
                    matches!(
                        e,
                        TriggerEvent::BecomesTapped(_) | TriggerEvent::TappedForMana(_)
                    )
                })
            }),
            _ => false,
        }
    }

    /// Whether this mana activation's ability adds mana for each permanent
    /// a filter matches and `other` is one of them (Gaea's Cradle and a
    /// creature): mana counted as it is activated (CR 608.2h, 605.3b), so
    /// `other` leaving would add less. Only that ability: an intrinsic {G}
    /// the same land has (CR 305.6) counts nothing.
    pub fn mana_counts(&self, a: &ManaActivation, other: ObjectId) -> bool {
        let Some(def) = self.mana_def(a.source, a.ability) else {
            // zero: an intrinsic mana ability adds one mana, whatever leaves.
            return false;
        };
        let all = self.characteristics();
        let (Some(chars), Some(seen)) = (all.get(&a.source), all.get(&other)) else {
            return false;
        };
        let mut one = BTreeMap::new();
        one.insert(other, seen.clone());
        match &def.adds {
            m::Adds::ForEach { filter, .. } => self.count(filter, a.source, chars, &one) > 0,
            // zero: any other mana ability adds what it adds, whatever leaves.
            _ => false,
        }
    }

    /// Whether a mana activation's ability adds mana for each permanent a
    /// filter matches (Gaea's Cradle), so that what it adds changes with
    /// the battlefield (CR 608.2h, 605.3b).
    pub fn mana_counts_any(&self, a: &ManaActivation) -> bool {
        // zero: an intrinsic land's mana ability counts nothing (CR 305.6).
        self.mana_def(a.source, a.ability)
            .is_some_and(|m| matches!(m.adds, m::Adds::ForEach { .. }))
    }

    /// The mana in `p`'s pool that may pay what they are paying now: all
    /// of it that may pay for anything, and the held mana that may pay for
    /// the spell or ability, if that is what they pay for (CR 106.6).
    pub fn spendable(&self, p: PlayerId) -> ManaPool {
        let mut out = self.player(p).pool;
        if let Waiting::Paying {
            player,
            spell,
            paying,
            ..
        } = &self.waiting
        {
            if *player == p {
                out.add_all(&self.held_toward(p, *spell, *paying));
            }
        }
        out
    }

    /// Whether the mana this activation makes may pay what its activator
    /// is paying now: any mana not made to be spent only on some things,
    /// and mana that is, only toward a spell or ability it may pay for
    /// (CR 106.6).
    pub fn mana_spends_here(&self, a: &ManaActivation) -> bool {
        let Some(only) = self
            .mana_def(a.source, a.ability)
            .and_then(|d| d.spend_only)
        else {
            return true;
        };
        let Waiting::Paying { spell, paying, .. } = &self.waiting else {
            return false;
        };
        let Some(chars) = self.paying_chars(*spell, *paying) else {
            return false;
        };
        let chosen = match only.of_chosen {
            false => None,
            true => match self
                .battlefield
                .objects
                .get(&a.source)
                .and_then(|o| o.chosen_type.clone())
            {
                Some(t) => Some(t),
                // Activated, it refuses by name.
                None => return true,
            },
        };
        SpendKey {
            of: only.of,
            chosen,
            uses: only.uses,
        }
        .admits(&chars, *paying)
    }

    /// The counter a mana ability takes off its source as its cost.
    pub fn mana_removes(&self, a: &ManaActivation) -> Option<Counter> {
        self.mana_def(a.source, a.ability)?.remove_counter.clone()
    }

    /// The counter a mana ability puts on its source as its cost.
    pub fn mana_counter(&self, a: &ManaActivation) -> Option<Counter> {
        self.mana_def(a.source, a.ability)?.counter.clone()
    }

    /// The definition of `holder`'s mana ability `ability`: its own text's,
    /// or the text of the static that grants it (`Ability::Granted`).
    /// `None` for an intrinsic one (CR 305.6), which has none.
    fn mana_def(&self, holder: ObjectId, ability: Ability) -> Option<&m::ManaAbility> {
        match ability {
            Ability::Unread(n) => {
                let card = self.permanents.get(&holder)?.card;
                self.known(card)?.runs.as_ref().ok()?.mana.get(&n)
            }
            Ability::Granted { from, n } => self.granted_mana(from, n),
            Ability::Intrinsic(_) | Ability::Keyword(_) | Ability::Static(_) => None,
        }
    }

    /// Whether one of a card's alternative costs from a hand pays life
    /// (CR 118.9, 119.4: Snuff Out's 4), before any game.
    pub fn alternative_pays_life(text: &CardText) -> bool {
        known(text.clone()).runs.as_ref().is_ok_and(|r| {
            r.alternatives
                .values()
                .any(|a| a.from == lower::CastFrom::Hand && a.other.life > 0)
        })
    }

    /// The zones a card may be cast from by its alternative costs (CR
    /// 118.9), when, and whether the cost is evoke's (CR 702.74a), before
    /// any game.
    pub fn alternatives_of(text: &CardText) -> Vec<(lower::CastFrom, lower::CastWhen, bool)> {
        match &known(text.clone()).runs {
            Ok(r) => r
                .alternatives
                .values()
                .map(|a| (a.from, a.when, a.evoked))
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Whether a cast of a card from its owner's graveyard exiles cards
    /// from that graveyard as its cost (CR 601.2h), before any game: Flash
    /// of Insight's flashback "Exile X blue cards from your graveyard", or
    /// an additional cost that does beside the card's own permission.
    /// Coffin Purge's flashback, {B} alone, doesn't.
    pub fn graveyard_cast_exiles(text: &CardText) -> bool {
        let exiles = |o: &lower::OtherCosts| {
            o.cards
                .as_ref()
                .is_some_and(|c| c.how == lower::PaidWith::ExileFromGraveyard)
        };
        known(text.clone()).runs.as_ref().is_ok_and(|r| {
            r.alternatives
                .values()
                .any(|a| a.from == lower::CastFrom::Graveyard && exiles(&a.other))
                || (!r.from_graveyard.is_empty() && r.additional.as_ref().is_some_and(exiles))
        })
    }

    /// Whether the engine runs a card, before any game: the refusal if
    /// not.
    pub fn runs(text: &CardText) -> Result<(), Unrunnable> {
        known(text.clone())
            .runs
            .as_ref()
            .map(|_| ())
            .map_err(Clone::clone)
    }

    /// The abilities a card carries that nothing offers, before any game
    /// (`Game::dormant`).
    pub fn dormant_of(text: &CardText) -> Vec<String> {
        match &known(text.clone()).runs {
            Ok(r) => r.dormant.clone(),
            Err(_) => Vec::new(),
        }
    }

    /// Whether the engine offers a card's embalm or eternalize from its
    /// owner's graveyard (CR 702.128a, 702.129a), before any game.
    pub fn copies_from_graveyard(text: &CardText) -> bool {
        known(text.clone())
            .runs
            .as_ref()
            .is_ok_and(|r| r.graveyard_copy.is_some())
    }

    /// Whether the engine offers an activated ability of a card from its
    /// owner's graveyard (CR 113.6m), its only one, with no activated
    /// ability of it elsewhere but a mana ability, before any game: a line
    /// activating such a card's ability can be only that one.
    pub fn activates_only_from_graveyard(text: &CardText) -> bool {
        known(text.clone())
            .runs
            .as_ref()
            .is_ok_and(|r| r.graveyard_abilities.len() == 1 && r.activated.is_empty())
    }

    /// How many cards a card's buyback discards (CR 702.27a), before any
    /// game: `None` with no buyback, or one discarding none.
    pub fn buyback_discards(text: &CardText) -> Option<u32> {
        let known = known(text.clone());
        let (_, other) = known.runs.as_ref().ok()?.buyback.as_ref()?;
        other
            .cards
            .as_ref()
            .filter(|c| c.how == lower::PaidWith::Discard)
            .map(|c| match c.count {
                lower::CardCount::N(n) => n,
                lower::CardCount::X => {
                    unreachable!("buyback's discards are a number (`lower::buyback`)")
                }
            })
    }

    /// Whether a card's additional cost exiles cards (CR 601.2h), as
    /// Skeletal Scrying's "exile X cards from your graveyard", before any
    /// game, or why the engine can't run the card.
    pub fn additional_exiles(text: &CardText) -> Result<bool, Unrunnable> {
        let known = known(text.clone());
        let runs = known.runs.as_ref().map_err(Clone::clone)?;
        Ok(runs.additional.as_ref().is_some_and(|more| {
            more.cards.as_ref().is_some_and(|c| {
                matches!(
                    c.how,
                    lower::PaidWith::ExileFromGraveyard | lower::PaidWith::ExileFromHand
                )
            })
        }))
    }

    /// Whether a card's own ability lets it be cast from its graveyard,
    /// before any game (CR 601.3, 113.6f), or why the engine can't run
    /// the card.
    pub fn casts_from_graveyard(text: &CardText) -> Result<bool, Unrunnable> {
        known(text.clone())
            .runs
            .as_ref()
            .map(|r| !r.from_graveyard.is_empty())
            .map_err(Clone::clone)
    }

    /// Whether `p` may begin to cast a card of theirs from their graveyard
    /// by this permission now: Gravecrawler's Zombie counted among the
    /// permanents `p` controls by what each is (CR 601.3).
    fn permits_from_graveyard(&self, p: PlayerId, g: &lower::FromGraveyard) -> bool {
        match g {
            lower::FromGraveyard::Always => true,
            lower::FromGraveyard::WhileYouControl(c) => self.controls(p, c),
        }
    }

    /// Whether `p` controls as many permanents as `c` counts, each by what
    /// it is: a condition of a card's own, read with no permanent its
    /// source (Gravecrawler's Zombie, Snuff Out's Swamp).
    fn controls(&self, p: PlayerId, c: &model::YouControl) -> bool {
        let n = self
            .characteristics()
            .values()
            .filter(|ch| ch.controller == p && c.any_of.iter().any(|f| f.matches_card(ch)))
            .count();
        c.count.holds(n as u32)
    }

    /// The zones a known card may be cast from by its alternative costs
    /// (CR 118.9).
    pub fn alternatives(&self, c: CardId) -> Vec<lower::CastFrom> {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(r)) => r.alternatives.values().map(|a| a.from).collect(),
            _ => Vec::new(),
        }
    }

    /// Why the engine never offers any of this card's activated abilities
    /// other than mana abilities: the first it can't run, or `None` if it
    /// runs one of them (or has none).
    pub fn activation_refusal(&self, c: CardId) -> Option<Unrunnable> {
        match &self.known(c)?.runs {
            Err(r) => Some(r.clone()),
            Ok(runs) if runs.activated.values().any(Result::is_ok) => None,
            Ok(runs) => runs.activated.values().find_map(|a| a.clone().err()),
        }
    }

    /// This card's activated abilities the engine can't run, by their
    /// index among its unread abilities, each with why.
    pub fn refused_activations(&self, c: CardId) -> Vec<(u16, Unrunnable)> {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(runs)) => runs
                .activated
                .iter()
                .filter_map(|(n, a)| Some((*n, a.clone().err()?)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// CR 117.1a, 304.1, 702.8a: an instant, or a card with flash.
    fn instant_speed(&self, entry: &Known) -> bool {
        match &entry.runs {
            Ok(r) => r.flash || r.lowered.chars.is(CardType::Instant),
            Err(_) => type_words(&entry.text.type_line).any(|w| w == "Instant"),
        }
    }

    /// Every mana ability `p` can activate now, once for each choice of
    /// mana it gives and each way to pay its mana cost from the pool.
    fn mana_activations(&self, p: PlayerId) -> Vec<ManaActivation> {
        let pool = self.player(p).pool;
        self.mana_options(p)
            .into_iter()
            .filter(|a| pool.contains(&a.pays))
            .collect()
    }

    /// The mana abilities `p` could activate with enough mana in their
    /// pool: every way to pay each one's mana cost from any mana, so a
    /// payment can be planned before the mana it spends is made.
    pub fn mana_options(&self, p: PlayerId) -> Vec<ManaActivation> {
        let player = self.player(p);
        let began = player.turn_began;
        let mut out = Vec::new();
        let all = self.characteristics();
        for (id, chars) in &all {
            let id = *id;
            if chars.controller != p {
                continue;
            }
            let perm = &self.permanents[&id];
            // CR 302.6, 702.10c: a creature's {T} ability needs it
            // controlled since its controller's most recent turn began.
            let sick = chars.is(CardType::Creature)
                && !chars.abilities.contains(&Ability::Keyword(Keyword::Haste))
                && !self.hasty.contains(&perm.card)
                && began.is_none_or(|t| perm.since >= t);
            let runs = self.known(perm.card).and_then(|k| k.runs.as_ref().ok());
            for ability in &chars.abilities {
                let (tap, life, mana, options, sacrifice, tap_others) = match ability {
                    // CR 305.6.
                    Ability::Intrinsic(t) => (
                        true,
                        0,
                        None,
                        vec![ManaPool::of([Mana::of(*t)])],
                        None,
                        None,
                    ),
                    Ability::Unread(_) | Ability::Granted { .. } => {
                        let a = match ability {
                            Ability::Unread(n) => match runs.and_then(|r| r.mana.get(n)) {
                                // CR 602.5b.
                                Some(a) if a.once_per_turn && self.used.contains(&(id, *n)) => {
                                    continue
                                }
                                Some(a) => a,
                                None => continue,
                            },
                            // CR 113.10, 113.7: granted, it is the land's
                            // ability and the land its source; its text is
                            // read from the static's source.
                            Ability::Granted { from, n } => self
                                .granted_mana(*from, *n)
                                .expect("every ability a static grants is a mana ability"),
                            _ => unreachable!("matched above"),
                        };
                        // CR 602.5; CR 118.3: a counter it hasn't can't be
                        // removed.
                        if !a
                            .only_if
                            .iter()
                            .all(|c| self.only_if_holds(c, p, id, chars))
                            || a.remove_counter
                                .as_ref()
                                .is_some_and(|c| self.counters_on(id, c) == 0)
                        {
                            continue;
                        }
                        (
                            a.tap,
                            a.life,
                            a.mana.as_ref(),
                            a.options(
                                player.identity.as_deref(),
                                player.lands_played > 0,
                                |f| self.count(f, id, chars, &all),
                                |f| {
                                    // Refused only as it is activated (`activate`).
                                    self.could_produce(
                                        f,
                                        id,
                                        chars,
                                        &all,
                                        &[(id, *ability)],
                                        &std::cell::RefCell::default(),
                                    )
                                },
                            ),
                            a.sacrifice.as_ref(),
                            a.tap_others.as_ref(),
                        )
                    }
                    Ability::Keyword(_) | Ability::Static(_) => continue,
                };
                // CR 118.3, 119.4.
                if tap && (perm.tapped || sick) || life > 0 && player.life < life as i32 {
                    continue;
                }
                // Each exact way any mana pays its cost.
                let ways = match mana {
                    None => vec![ManaPool::default()],
                    Some(cost) => {
                        let n = cost.generic + 2 * cost.shards.len() as u32;
                        cost.payments(&ManaPool::of(
                            Mana::ALL
                                .iter()
                                .flat_map(|m| std::iter::repeat_n(*m, n as usize)),
                        ))
                    }
                };
                // CR 701.21a: each permanent it could sacrifice.
                let sacrificed: Vec<Option<ObjectId>> = match sacrifice {
                    None => vec![None],
                    Some(m::Sacrifice::Itself) => vec![Some(id)],
                    Some(m::Sacrifice::One(f)) => {
                        self.sacrificable(p, f).into_iter().map(Some).collect()
                    }
                };
                // CR 605.1b, 605.4a: the triggered mana abilities a
                // permanent tapped for mana triggers add theirs with it.
                let extra = if tap {
                    self.tapped_for_mana(id, &all)
                } else {
                    ManaPool::default()
                };
                // CR 601.2h, 701.26a: each set of untapped permanents it
                // could tap, none if there are too few to pay it.
                let tapped: Vec<Taps> = match tap_others {
                    None => vec![Taps::default()],
                    Some(t) => {
                        let can: Vec<ObjectId> = self
                            .untapped_matching(p, id, chars, &t.filter, &all)
                            .into_iter()
                            .filter(|o| !(tap && *o == id))
                            .collect();
                        subsets(&can, t.n as usize)
                            .iter()
                            .map(|s| Taps::of(s))
                            .collect()
                    }
                };
                let mut seen = BTreeSet::new();
                for mut adds in options {
                    adds.add_all(&extra);
                    for pays in &ways {
                        for sacrifices in &sacrificed {
                            for taps in &tapped {
                                if seen.insert((adds, *pays, *sacrifices, *taps)) {
                                    out.push(ManaActivation {
                                        source: id,
                                        ability: *ability,
                                        adds,
                                        pays: *pays,
                                        sacrifices: *sacrifices,
                                        taps_source: tap,
                                        taps: *taps,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// The types of mana the permanents `filter` matches, read from
    /// `source`, could produce now (CR 106.7): what each of their mana
    /// abilities would add if it resolved, its costs and the limits on
    /// activating it not looked at, and with its own replacement (River
    /// of Tears's "instead") applied. `asking` holds the abilities whose
    /// answer this is part of: one already asking adds nothing by being
    /// asked again, so two Reflecting Pools alone produce none (CR 106.7:
    /// "no type of mana can be defined this way"). A permanent that adds
    /// mana by an ability the engine doesn't read as a mana ability puts
    /// its refusal in `unread`, for an activation to refuse with.
    fn could_produce(
        &self,
        filter: &Filter,
        source: ObjectId,
        source_chars: &Chars,
        all: &BTreeMap<ObjectId, Chars>,
        asking: &[(ObjectId, Ability)],
        unread: &std::cell::RefCell<Option<Rejected>>,
    ) -> BTreeSet<Mana> {
        let mut out = BTreeSet::new();
        for (o, c) in all {
            let seen = Seen {
                id: *o,
                chars: c,
                source,
                source_chars,
                source_attached_to: self.battlefield.objects[&source].attached_to,
                source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
                token: self.battlefield.objects[o].token,
                attacking: self.battlefield.attacking.contains(o),
                blocking: self.battlefield.blocking.contains(o),
                source_defending: self.defending(source),
            };
            if !filter.matches(&seen) {
                continue;
            }
            // Its triggered or other abilities that add mana count too
            // (CR 106.7: "an ability of that permanent"), and the engine
            // reads only its mana abilities' mana: what it adds is refused
            // by name, should the answer read it.
            let card = self.permanents[o].card;
            if let Some(k) = self.known(card).filter(|k| k.adds_mana_otherwise) {
                unread
                    .borrow_mut()
                    .get_or_insert_with(|| Rejected::Refused {
                        card: k.text.name.clone(),
                        refusal: Unrunnable::new(
                            "could produce mana by an ability not a mana ability",
                            "adds mana by an ability the engine doesn't read as a mana \
                         ability, and another reads the types of mana it could \
                         produce (CR 106.7)",
                        ),
                    });
            }
            let controller = self.player(c.controller);
            for ability in &c.abilities {
                if let Ability::Intrinsic(t) = ability {
                    out.insert(Mana::of(*t));
                    continue;
                }
                if asking.contains(&(*o, *ability)) {
                    continue;
                }
                let Some(a) = self.mana_def(*o, *ability) else {
                    continue;
                };
                let mut deeper = asking.to_vec();
                deeper.push((*o, *ability));
                let options = a.options(
                    controller.identity.as_deref(),
                    controller.lands_played > 0,
                    |f| self.count(f, *o, c, all),
                    |f| self.could_produce(f, *o, c, all, &deeper, unread),
                );
                out.extend(
                    options
                        .iter()
                        .flat_map(|pool| Mana::ALL.into_iter().filter(|m| pool.get(*m) > 0)),
                );
            }
        }
        out
    }

    /// The `n`th mana ability `from`'s rules text grants (`Ability::Granted`).
    fn granted_mana(&self, from: ObjectId, n: u16) -> Option<&m::ManaAbility> {
        let card = self.permanents.get(&from)?.card;
        self.known(card)?.runs.as_ref().ok()?.granted_mana.get(&n)
    }

    /// The untapped permanents `p` controls that `filter` matches, read
    /// from `source`.
    fn untapped_matching(
        &self,
        p: PlayerId,
        source: ObjectId,
        source_chars: &Chars,
        filter: &Filter,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> Vec<ObjectId> {
        all.iter()
            .filter(|(o, c)| {
                c.controller == p
                    && !self.permanents[*o].tapped
                    && filter.matches(&Seen {
                        id: **o,
                        chars: c,
                        source,
                        source_chars,
                        source_attached_to: self.battlefield.objects[&source].attached_to,
                        source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
                        token: self.battlefield.objects[*o].token,
                        attacking: self.battlefield.attacking.contains(*o),
                        blocking: self.battlefield.blocking.contains(*o),
                        source_defending: self.defending(source),
                    })
            })
            .map(|(o, _)| *o)
            .collect()
    }

    /// The mana the triggered mana abilities on the battlefield add when
    /// `id` is tapped for mana (CR 106.12a, 605.1b), each read from its
    /// own source: Wild Growth's {G} for the land it enchants.
    fn tapped_for_mana(&self, id: ObjectId, all: &BTreeMap<ObjectId, Chars>) -> ManaPool {
        let mut extra = ManaPool::default();
        for (src, chars) in all {
            let Some(runs) = self
                .known(self.permanents[src].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for (n, t) in &runs.mana_triggers {
                let seen = Seen {
                    id,
                    chars: &all[&id],
                    source: *src,
                    source_chars: chars,
                    source_attached_to: self.battlefield.objects[src].attached_to,
                    source_chosen: self.battlefield.objects[src].chosen_type.as_ref(),
                    token: self.battlefield.objects[&id].token,
                    attacking: self.battlefield.attacking.contains(&id),
                    blocking: self.battlefield.blocking.contains(&id),
                    source_defending: self.defending(*src),
                };
                if chars.abilities.contains(&Ability::Unread(*n)) && t.tapped.matches(&seen) {
                    extra.add_all(&t.adds);
                }
            }
        }
        extra
    }

    /// Whether the source's controller controls as many permanents as the
    /// condition counts, read from the source.
    fn you_control(
        &self,
        c: &model::YouControl,
        source: ObjectId,
        source_chars: &Chars,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> bool {
        let n = all
            .iter()
            .filter(|(o, ch)| {
                ch.controller == source_chars.controller
                    && c.any_of.iter().any(|f| {
                        f.matches(&Seen {
                            id: **o,
                            chars: ch,
                            source,
                            source_chars,
                            source_attached_to: self.battlefield.objects[&source].attached_to,
                            source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
                            token: self.battlefield.objects[*o].token,
                            attacking: self.battlefield.attacking.contains(*o),
                            blocking: self.battlefield.blocking.contains(*o),
                            source_defending: self.defending(source),
                        })
                    })
            })
            .count();
        c.count.holds(n as u32)
    }

    /// Whether an "Activate only if" lets `p` begin to activate the
    /// ability of `source` now (CR 602.5).
    fn only_if_holds(
        &self,
        c: &lower::OnlyIf,
        p: PlayerId,
        source: ObjectId,
        source_chars: &Chars,
    ) -> bool {
        match c {
            lower::OnlyIf::CitysBlessing => self.player(p).citys_blessing,
            lower::OnlyIf::OpponentLostLife => self
                .players
                .iter()
                .enumerate()
                .any(|(q, pl)| q != p.0 as usize && pl.lost_life),
            // A hidden card in a graveyard is still a card there.
            lower::OnlyIf::CardsInYourGraveyard(count) => {
                count.holds(self.player(p).graveyard.len() as u32)
            }
            lower::OnlyIf::OpponentControlsMore(filter) => {
                let all = self.characteristics();
                let controls = |q: PlayerId| {
                    let theirs = all
                        .iter()
                        .filter(|(_, ch)| ch.controller == q)
                        .map(|(o, ch)| (*o, ch.clone()))
                        .collect();
                    self.count(filter, source, source_chars, &theirs)
                };
                let mine = controls(p);
                (0..self.players.len())
                    .map(|q| PlayerId(q as u8))
                    .filter(|q| *q != p)
                    .any(|q| controls(q) > mine)
            }
            lower::OnlyIf::YouControl(c) => {
                self.you_control(c, source, source_chars, &self.characteristics())
            }
            lower::OnlyIf::EnteredThisTurn => self.permanents[&source].entered == self.turn,
        }
    }

    /// How many permanents `filter` matches, read from `source` (CR 608.2h).
    fn count(
        &self,
        filter: &Filter,
        source: ObjectId,
        source_chars: &Chars,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> u32 {
        all.iter()
            .filter(|(o, c)| {
                filter.matches(&Seen {
                    id: **o,
                    chars: c,
                    source,
                    source_chars,
                    source_attached_to: self.battlefield.objects[&source].attached_to,
                    source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
                    token: self.battlefield.objects[*o].token,
                    attacking: self.battlefield.attacking.contains(*o),
                    blocking: self.battlefield.blocking.contains(*o),
                    source_defending: self.defending(source),
                })
            })
            .count() as u32
    }

    /// The payments toward a spell's or ability's mana, less a mana
    /// ability that would sacrifice a permanent the rest of its cost needs:
    /// that cost could then not be paid, and the whole activation or cast
    /// would be reversed (CR 601.2h, 733.1), so it is never begun.
    fn payments_toward(
        &self,
        p: PlayerId,
        spell: CardId,
        paying: Paying,
        owed: &ManaCost,
    ) -> Vec<Payment> {
        let held = self.held_toward(p, spell, paying);
        let mut out = self.payments_from(p, &self.payable_as(p, spell, paying, owed), held);
        if let Some((count, filter)) = self.sacrifice_owed(spell, paying) {
            let legal = self.sacrificable(p, &filter);
            if legal.len() <= count as usize {
                out.retain(|pay| {
                    !matches!(pay, Payment::Mana(m)
                        if m.sacrifices.is_some_and(|o| legal.contains(&o)))
                });
            }
        }
        // CR 601.2g, 118.3: mana is made before the rest is paid, so a
        // mana ability may not tap what the cost then must: Volrath's
        // Gardens's creature, its {2} paid by the Birds of Paradise.
        if let Some((count, filter)) = self.taps_owed(spell, paying) {
            let legal = self.tappable(p, &filter);
            out.retain(|pay| {
                let Payment::Mana(m) = pay else { return true };
                let used = legal
                    .iter()
                    .filter(|o| (m.taps_source && **o == m.source) || m.taps.ids().contains(o))
                    .count();
                legal.len() - used >= count as usize
            });
        }
        out
    }

    /// The permanents the rest of a spell's or ability's cost taps, once
    /// its mana is paid.
    fn taps_owed(&self, spell: CardId, paying: Paying) -> Option<(u32, Filter)> {
        match paying {
            Paying::Spell { .. } => self.other_costs(spell).tapped,
            Paying::Ability => self.ability_taps(),
            Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion => None,
        }
    }

    /// The mana that may pay what is owed: with "mana of any type can be
    /// spent", its symbols by mana of any type, and with a permanent's "you
    /// may spend mana as though it were mana of any color to cast" spells
    /// of the spell's type, its coloured symbols by mana of any type. That
    /// changes how the cost may be paid, not the cost (CR 118.14, 609.4b).
    fn payable_as(&self, p: PlayerId, spell: CardId, paying: Paying, owed: &ManaCost) -> ManaCost {
        let any_type = matches!(paying, Paying::Spell { .. })
            && matches!(self.stack.back(),
                Some(StackObject::Spell { card, any_type: true, .. }) if *card == spell);
        if any_type {
            owed.spent_as_any_type()
        } else if matches!(paying, Paying::Spell { .. }) && self.spends_as_any_color(p, spell) {
            owed.spent_as_any_color()
        } else {
            owed.clone()
        }
    }

    /// Whether a permanent of `p`'s lets them spend mana as though it were
    /// mana of any color to cast `spell` (CR 609.4b). A spell whose
    /// characteristics are unknown is paid for as printed: that can only
    /// find fewer payments, never a wrong one.
    fn spends_as_any_color(&self, p: PlayerId, spell: CardId) -> bool {
        self.spell_chars(spell).is_some_and(|c| {
            c.types
                .iter()
                .any(|t| self.you_have(p, ForYou::SpendAsAnyColorToCast(*t)))
        })
    }

    /// The permanents the rest of a spell's or ability's cost sacrifices,
    /// once its mana is paid.
    fn sacrifice_owed(&self, spell: CardId, paying: Paying) -> Option<(u32, Filter)> {
        match paying {
            Paying::Spell { .. } => self.other_costs(spell).sacrifice,
            Paying::Ability => self.ability_sacrifice(),
            Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion => None,
        }
    }

    /// What the activated ability on top of the stack, being activated,
    /// sacrifices besides its source (CR 602.2b).
    fn ability_sacrifice(&self) -> Option<(u32, Filter)> {
        let Some(StackObject::Ability {
            source,
            object,
            printed,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        let runs = self.face_runs(*source, *printed);
        match runs.activated.get(ability) {
            Some(Ok(def)) => def.cost.sacrifice_others.as_ref().map(|(n, f)| {
                let Some(object) = object else {
                    unreachable!("only a permanent's ability sacrifices others")
                };
                (*n, f.other_than(*object))
            }),
            // Cycling's cost discards, and sacrifices nothing (CR 702.29a);
            // embalm's and eternalize's exile the card (CR 702.128a, 702.129a).
            None if runs.cycling.as_ref().is_some_and(|(k, _)| k == ability) => None,
            None if runs
                .graveyard_copy
                .as_ref()
                .is_some_and(|(k, _)| k == ability) =>
            {
                None
            }
            // One from a graveyard costs mana alone (`lower::activated`).
            None if runs.graveyard_abilities.contains_key(ability) => None,
            _ => unreachable!("only an ability that runs is activated"),
        }
    }

    /// What the activated ability on top of the stack, being activated,
    /// taps besides its source (CR 602.2b).
    fn ability_taps(&self) -> Option<(u32, Filter)> {
        let Some(StackObject::Ability {
            source,
            printed,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        let runs = self.face_runs(*source, *printed);
        match runs.activated.get(ability) {
            Some(Ok(def)) => def.cost.tap_others.clone(),
            // Cycling's, embalm's, eternalize's and a graveyard ability's
            // costs tap nothing (`lower::activated`).
            None if runs.cycling.as_ref().is_some_and(|(k, _)| k == ability) => None,
            None if runs
                .graveyard_copy
                .as_ref()
                .is_some_and(|(k, _)| k == ability) =>
            {
                None
            }
            None if runs.graveyard_abilities.contains_key(ability) => None,
            _ => unreachable!("only an ability that runs is activated"),
        }
    }

    /// What the activated ability on top of the stack, being activated,
    /// returns to its owner's hand (CR 602.2b).
    fn ability_return(&self) -> Option<(u32, Filter)> {
        let Some(StackObject::Ability {
            source,
            printed,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        let runs = self.face_runs(*source, *printed);
        match runs.activated.get(ability) {
            Some(Ok(def)) => def.cost.return_others.clone(),
            // Cycling's cost discards, and returns nothing (CR 702.29a);
            // embalm's and eternalize's exile the card (CR 702.128a, 702.129a).
            None if runs.cycling.as_ref().is_some_and(|(k, _)| k == ability) => None,
            None if runs
                .graveyard_copy
                .as_ref()
                .is_some_and(|(k, _)| k == ability) =>
            {
                None
            }
            // One from a graveyard costs mana alone (`lower::activated`).
            None if runs.graveyard_abilities.contains_key(ability) => None,
            _ => unreachable!("only an ability that runs is activated"),
        }
    }

    /// The payments of what a spell or ability doesn't pay for: a cost
    /// "unless", an X paid as an instruction resolves, an attack's. Mana
    /// made to be spent only on a spell or an ability can't pay them (CR
    /// 106.6).
    fn payments(&self, p: PlayerId, owed: &ManaCost) -> Vec<Payment> {
        self.payments_from(p, owed, ManaPool::default())
    }

    /// The payments from `p`'s pool and `held`, the mana in it that may be
    /// spent only on some things, and may on this (CR 106.6).
    fn payments_from(&self, p: PlayerId, owed: &ManaCost, held: ManaPool) -> Vec<Payment> {
        let mut out: Vec<Payment> = self
            .mana_activations(p)
            .into_iter()
            .map(Payment::Mana)
            .collect();
        let player = self.player(p);
        for (cost, life) in owed.life_options() {
            // CR 119.4.
            if life > 0 && player.life < life as i32 {
                continue;
            }
            let mut pool = player.pool;
            pool.add_all(&held);
            for spent in cost.payments(&pool) {
                let pay = match life {
                    0 => Payment::Spend(spent),
                    _ => Payment::SpendPayingLife(spent, life),
                };
                if !out.contains(&pay) {
                    out.push(pay);
                }
            }
        }
        out.push(Payment::Cancel);
        out
    }

    /// What a spell being cast, or the source of an ability being
    /// activated, is to the mana that may be spent only on some (CR 106.6,
    /// 113.7a); `None` for a special action's cost, which neither is, and
    /// for a hidden card.
    fn paying_chars(&self, spell: CardId, paying: Paying) -> Option<Chars> {
        match paying {
            Paying::Spell { .. } => self.spell_chars(spell),
            Paying::Ability => match self.stack.back() {
                Some(StackObject::Ability { source, object, .. }) => {
                    self.source_chars(*source, *object)
                }
                _ => unreachable!("an ability being activated is on top of the stack"),
            },
            Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion => None,
        }
    }

    /// The kinds of `p`'s held mana that may pay toward this spell or
    /// ability, those with any left (CR 106.6).
    /// `None` when it is a spell or ability whose characteristics are
    /// unknown, a hidden card, which the held mana may or may not pay for.
    fn held_kinds(&self, p: PlayerId, spell: CardId, paying: Paying) -> Option<Vec<SpendKey>> {
        let player = self.player(p);
        if player.held.is_empty() {
            return Some(Vec::new());
        }
        let chars = match (self.paying_chars(spell, paying), paying) {
            (Some(chars), _) => chars,
            // A special action's cost isn't a spell's or an ability's
            // (CR 116.2): held mana pays none.
            (None, Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion) => {
                return Some(Vec::new())
            }
            (None, Paying::Spell { .. } | Paying::Ability) => return None,
        };
        Some(
            player
                .held
                .iter()
                .filter(|(k, pool)| !pool.is_empty() && k.admits(&chars, paying))
                .map(|(k, _)| k.clone())
                .collect(),
        )
    }

    /// All of `p`'s held mana that may pay toward this spell or ability.
    fn held_toward(&self, p: PlayerId, spell: CardId, paying: Paying) -> ManaPool {
        let mut out = ManaPool::default();
        // Toward a hidden card, `spend_toward` refuses as it is spent.
        // zero: until then, no held mana is offered that may not pay.
        for k in self.held_kinds(p, spell, paying).unwrap_or_default() {
            out.add_all(&self.player(p).held[&k]);
        }
        out
    }

    /// `spent` taken from `p`'s pool toward a spell or ability: the held
    /// mana that may pay for it first, as much of each type as it can, for
    /// that mana could pay for nothing the rest couldn't. Held mana of two
    /// kinds that both may is a choice of which to keep, which the engine
    /// refuses.
    fn spend_toward(&mut self, p: PlayerId, spell: CardId, paying: Paying, spent: ManaPool) {
        let Some(kinds) = self.held_kinds(p, spell, paying) else {
            self.halted = Some(Rejected::Refused {
                card: "a hidden card".into(),
                refusal: Unrunnable::new(
                    "SpendOnly toward a hidden card",
                    "is paid for while mana held for some spells is in the pool, and what the \
                     card is is unknown (CR 106.6)",
                ),
            });
            return;
        };
        if kinds.len() > 1 {
            self.halted = Some(Rejected::Refused {
                card: self.face_name(spell).unwrap_or("a spell").to_string(),
                refusal: Unrunnable::new(
                    "SpendOnly of two kinds",
                    "is paid for with mana held for two kinds of spell, a choice of which to \
                     keep (CR 106.6)",
                ),
            });
        }
        let player = &mut self.players[p.0 as usize];
        let mut left = spent;
        let mut uncounterable = false;
        for k in kinds {
            let held = player.held.get_mut(&k).expect("listed");
            let take = held.common(&left);
            // CR 106.6: Cavern of Souls's "and that spell can't be
            // countered" affects the spell its mana is spent on, only once
            // some is.
            uncounterable |= k.uses == m::SpendUses::UncounterableSpells && !take.is_empty();
            *held = held.minus(&take);
            left = left.minus(&take);
            if held.is_empty() {
                player.held.remove(&k);
            }
        }
        player.pool = player.pool.minus(&left);
        if uncounterable {
            self.spent_uncounterable.insert(spell);
        }
    }

    /// A spell put on the stack, a new object (CR 400.7): no mana spent
    /// on it yet makes it uncounterable, whatever was spent on its card
    /// before.
    fn push_spell(&mut self, spell: StackObject) {
        let StackObject::Spell { card, .. } = &spell else {
            unreachable!("only spells are pushed so")
        };
        self.spent_uncounterable.remove(card);
        self.stack.push_back(spell);
    }

    /// A payment's life paid (CR 119.4), and the mana it spends as the
    /// payment left to make.
    fn pay_life(&mut self, p: PlayerId, pay: Payment) -> Payment {
        match pay {
            Payment::SpendPayingLife(spent, life) => {
                self.lose_life(p, life);
                Payment::Spend(spent)
            }
            other => other,
        }
    }

    fn act(&mut self, p: PlayerId, passes: usize, action: Action) -> Result<(), Rejected> {
        match action {
            Action::Pass => {
                let passes = passes + 1;
                if passes < self.in_game() {
                    let next = self.next_in_game(p);
                    self.give_priority(next, passes);
                } else if self.stack.is_empty() {
                    // CR 117.4, 500.2.
                    self.end_step();
                } else {
                    // CR 405.5, 608.1.
                    self.resolve_top();
                }
            }
            Action::PlayLand(card) => self.play_land(p, card, Side::Front)?,
            Action::PlayBack(card) => self.play_land(p, card, Side::Back)?,
            Action::Cast(card) => self.cast(p, card, Via::ManaCost, Side::Front)?,
            Action::CastBack(card) => self.cast(p, card, Via::ManaCost, Side::Back)?,
            Action::CastAlternative(card, n) => {
                self.cast(p, card, Via::Alternative(n), Side::Front)?
            }
            // CR 702.37c: turned face down, put on the stack, and {3} paid
            // rather than its mana cost, with the cost changes that apply
            // to a face-down spell (CR 708.4, 601.2f).
            Action::CastFaceDown(card) => {
                self.before_cast = Some(Box::new(self.clone()));
                self.players[p.0 as usize].hand.keep(|c| *c != card);
                self.push_spell(StackObject::Spell {
                    card,
                    controller: p,
                    targets: Vec::new(),
                    via: Via::FaceDown,
                    kicked: false,
                    gift: None,
                    any_type: false,
                    from_graveyard: false,
                    mode: Modes::default(),
                    x: None,
                });
                let owed = self.total_cost(p, card, ManaCost::default().plus_generic(3));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Spell {
                        from_command: false,
                    },
                };
            }
            Action::Suspend(card) => {
                let owed = self
                    .runs_of(card)
                    .suspend
                    .as_ref()
                    .expect("only a card with suspend is offered")
                    .cost
                    .clone();
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Suspend,
                };
            }
            Action::Plot(card) => {
                let owed = self
                    .runs_of(card)
                    .plot
                    .clone()
                    .expect("only a card with plot is offered");
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Plot,
                };
            }
            Action::CastPlotted(card) => self.cast(p, card, Via::Plotted, Side::Front)?,
            Action::CastPermitted(card, id, n) => {
                // CR 202.3e: X is 0 in the graveyard, where the permission
                // reads the card, and the number chosen on the stack, which
                // the permission would bound (CR 601.2e).
                if self.known(card).is_some_and(|k| k.x > 0) {
                    return Err(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a card").to_string(),
                        refusal: Unrunnable::new(
                            "a permitted spell with {X}",
                            "casts a spell with {X} by a permission that limits its mana value, which bounds the X chosen (CR 202.3e, 601.2e)",
                        ),
                    });
                }
                self.cast(p, card, Via::ManaCost, Side::Front)?;
                // Used as it is cast; a cast taken back restores it with
                // the rest (`before_cast`).
                self.used.insert((id, n));
            }
            Action::CastEscape(card, id, n) => {
                let by = self.permanents[&id].card;
                self.cast(p, card, Via::Escape(by, n), Side::Front)?
            }
            Action::Companion(card) => {
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed: ManaCost {
                        generic: 3,
                        shards: Vec::new(),
                    },
                    paying: Paying::Companion,
                };
            }
            // CR 702.37e: show the morph cost, pay it, then turn it face up.
            Action::TurnFaceUp(id) => {
                let card = self.permanents[&id].card;
                let owed = self
                    .face_up_cost(card)
                    .expect("only one with a morph cost is offered");
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::FaceUp(id),
                };
            }
            Action::Mana(a) => {
                self.activate(p, a);
                // CR 117.3c.
                self.give_priority(p, 0);
            }
            // CR 702.29a, 602.2: discarding it is part of the cost, paid
            // as the ability goes on the stack.
            Action::Cycle(card) => {
                let Some((n, def)) = self.runs_of(card).cycling.clone() else {
                    unreachable!("only a card with cycling is offered")
                };
                self.before_cast = Some(Box::new(self.clone()));
                self.discard_as(p, &[card], true);
                self.abilities += 1;
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: None,
                    printed: Printed::Face(Side::Front),
                    ability: n,
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                if def.cost.x > 0 {
                    self.waiting = Waiting::CyclingX {
                        player: p,
                        card,
                        symbols: def.cost.x,
                        owed: def.cost.mana,
                    };
                } else {
                    self.cycled(p, card, None);
                    self.pay_ability(p, card, None, def.cost.mana);
                }
            }
            // CR 702.128a, 702.129a, 602.2a–b: on the stack, then its cost
            // paid, the card exiled from its owner's graveyard first.
            Action::CopyFromGraveyard(card) => {
                let Some((n, def)) = self.runs_of(card).graveyard_copy.clone() else {
                    unreachable!("only a card with embalm or eternalize is offered")
                };
                self.before_cast = Some(Box::new(self.clone()));
                self.abilities += 1;
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: None,
                    printed: Printed::Face(Side::Front),
                    ability: n,
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                self.players[p.0 as usize].graveyard.keep(|c| *c != card);
                self.put_in_exile(card);
                self.pay_ability(p, card, None, def.cost.mana);
            }
            // CR 602.2a–b: on the stack from the graveyard, where its card
            // stays, then its cost paid.
            Action::ActivateFromGraveyard(card, n) => {
                let Some(def) = self.runs_of(card).graveyard_abilities.get(&n).cloned() else {
                    unreachable!("only an ability from a graveyard that runs is offered")
                };
                self.before_cast = Some(Box::new(self.clone()));
                self.abilities += 1;
                let stamp = *self
                    .graveyard_stamps
                    .get(&card)
                    .expect("every card in a graveyard has a timestamp");
                self.graveyard_activated.insert(self.abilities, stamp);
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: None,
                    printed: Printed::Face(Side::Front),
                    ability: n,
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                self.pay_ability(p, card, None, def.cost.mana);
            }
            Action::Activate(a) => {
                let card = self.permanents[&a.source].card;
                let Ability::Unread(n) = a.ability else {
                    unreachable!("only an unread ability is offered to activate")
                };
                let Some(Ok(def)) = self
                    .known(card)
                    .and_then(|k| k.runs.as_ref().ok())
                    .and_then(|r| r.activated.get(&n))
                else {
                    unreachable!("only an ability that runs is offered")
                };
                let mut cost = def.cost.clone();
                // CR 702.193a, 702.193b: power-up costs its permanent's mana cost
                // less the turn it entered.
                let entered = self.permanents[&a.source].since == self.turn;
                if let (true, true, Some(Ok(Some(printed))), Some(mana)) = (
                    def.limits.power_up,
                    entered,
                    self.known(card).map(|k| k.cost.as_ref()),
                    cost.mana.as_ref(),
                ) {
                    cost.mana = Some(mana.reduced_by(printed));
                }
                let slots = def.program.targets.clone();
                let limits = def.limits.clone();
                let modal = def.modes.is_some();
                if limits.once_per_turn {
                    self.used.insert((a.source, n));
                }
                if limits.power_up {
                    self.powered_up.insert((a.source, n));
                }
                self.before_cast = Some(Box::new(self.clone()));
                if cost.loyalty.is_some() {
                    self.loyal.insert(a.source);
                }
                // CR 602.2a: on the stack first, then its targets chosen
                // and its costs paid (CR 602.2b, 601.2c, 601.2h).
                let printed = self.printed_up(card);
                self.abilities += 1;
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: Some(a.source),
                    printed,
                    ability: n,
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                // CR 602.2b, 601.2b: a modal one's mode is announced
                // first, and its targets are that mode's.
                if modal {
                    self.waiting = Waiting::AbilityMode {
                        player: p,
                        card,
                        object: a.source,
                        cost,
                    };
                } else {
                    self.ability_announced(p, card, a.source, cost, slots);
                }
            }
        }
        Ok(())
    }

    /// The activated ability on top of the stack, its mode announced if
    /// it has one, announces its X if its cost has one, then its targets
    /// are chosen (CR 602.2b, 601.2b–c).
    fn ability_announced(
        &mut self,
        p: PlayerId,
        card: CardId,
        object: ObjectId,
        cost: lower::ActivationCost,
        slots: Vec<TargetSpec>,
    ) {
        // CR 606.6: "−X" removes at most what is on it.
        let at_most = (cost.loyalty == Some(lower::LoyaltyCost::RemoveX))
            .then(|| self.counters_on(object, &Counter::loyalty()));
        if cost.x > 0 || at_most.is_some() {
            self.waiting = Waiting::AnnounceX {
                player: p,
                card,
                object,
                symbols: cost.x,
                at_most,
                slots,
                cards: cost.cards,
                owed: cost.mana,
            };
        } else {
            self.ability_targets(p, card, object, slots, cost.cards, cost.mana);
        }
    }

    /// CR 602.2b, 601.2b, 700.2a: the modes of the modal activated ability
    /// on top of the stack, being activated from `object`, its controller
    /// can announce: those whose every target slot has a legal choice.
    fn choosable_ability_modes(&self, p: PlayerId, object: ObjectId) -> Vec<u8> {
        let Some(StackObject::Ability {
            source,
            printed,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        let Some(Ok(def)) = self.face_runs(*source, *printed).activated.get(ability) else {
            unreachable!("only an ability that runs is activated")
        };
        let Some(modes) = &def.modes else {
            unreachable!("only a modal ability announces a mode")
        };
        let chars = self.characteristics();
        let source = chars.get(&object);
        modes
            .iter()
            .filter(|(_, program)| {
                program.targets.iter().all(|t| {
                    !self
                        .legal_targets(t, p, source, Some(object), TargetX::Unannounced)
                        .is_empty()
                })
            })
            .map(|(k, _)| *k)
            .collect()
    }

    /// An activated ability's targets chosen, if it has any (CR 602.2b,
    /// 601.2c), then its cost paid.
    fn ability_targets(
        &mut self,
        p: PlayerId,
        card: CardId,
        object: ObjectId,
        slots: Vec<TargetSpec>,
        cards: Option<lower::CardsPaid>,
        owed: Option<ManaCost>,
    ) {
        if slots.is_empty() {
            self.pay_ability(p, card, cards, owed);
        } else {
            self.waiting = Waiting::Targets {
                player: p,
                card,
                slots,
                choosing: Choosing::Ability {
                    object,
                    cards,
                    owed,
                },
            };
        }
    }

    /// "When you cycle this card": its triggers from the graveyard it went
    /// to, put on the stack the next time a player would get priority (CR
    /// 603.3), each carrying the X announced for an {X} in the cycling
    /// cost, which "an X/X Shark" reads (CR 107.3e).
    fn cycled(&mut self, p: PlayerId, card: CardId, x: Option<u32>) {
        let cycled: Vec<u16> = self
            .runs_of(card)
            .triggered
            .iter()
            .filter(|(_, t)| t.event.parts().contains(&&TriggerEvent::CyclesItself))
            .map(|(n, _)| *n)
            .collect();
        for k in cycled {
            self.pending.push_back(Pending {
                source: card,
                object: None,
                ability: TriggerOf::Printed(Printed::Face(Side::Front), k),
                controller: p,
                triggering: None,
                amount: x,
                player: None,
                ordered: false,
                exiled: None,
            });
        }
    }

    /// An activated ability's cards paid, if its cost names any (CR
    /// 602.2b, 601.2h), then its mana.
    fn pay_ability(
        &mut self,
        p: PlayerId,
        card: CardId,
        cards: Option<lower::CardsPaid>,
        owed: Option<ManaCost>,
    ) {
        self.pay_own_costs(p);
        match cards {
            Some(cards) => {
                self.waiting = Waiting::PayCards {
                    player: p,
                    source: card,
                    cards,
                    then: AfterCards::AbilityMana(owed),
                }
            }
            None => self.pay_mana_for_ability(p, card, owed),
        }
    }

    /// The parts of the activated ability on top of the stack's cost that
    /// its permanent and its activator pay without a choice: tapping,
    /// life, counters, the permanent itself, the hand. Paid only once its
    /// targets are chosen (CR 602.2b, 601.2c, 601.2h), so a permanent that
    /// sacrifices itself can be its own ability's target. Cycling's discard
    /// was paid as it went on the stack (`Action::Cycle`).
    fn pay_own_costs(&mut self, p: PlayerId) {
        let Some(StackObject::Ability {
            source,
            object,
            printed,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        let (source, object, printed, ability) = (*source, *object, *printed, *ability);
        let runs = self.face_runs(source, printed);
        let cost = match runs.activated.get(&ability) {
            Some(Ok(def)) => def.cost.clone(),
            None if runs.cycling.as_ref().is_some_and(|(k, _)| *k == ability) => return,
            None if runs
                .graveyard_copy
                .as_ref()
                .is_some_and(|(k, _)| *k == ability) =>
            {
                return
            }
            // One from a graveyard costs mana alone (`lower::activated`).
            None if runs.graveyard_abilities.contains_key(&ability) => return,
            _ => unreachable!("only an ability that runs is activated"),
        };
        let Some(object) = object else {
            unreachable!("only a permanent's abilities are activated")
        };
        if cost.tap {
            self.tap(object);
        }
        // CR 119.4.
        self.lose_life(p, cost.life);
        if let Some((kind, n)) = &cost.remove_counters {
            self.battlefield.remove_counters(object, kind, *n);
        }
        // CR 606.4.
        match cost.loyalty {
            Some(lower::LoyaltyCost::Put(n)) => {
                self.battlefield.put_counters(object, Counter::loyalty(), n)
            }
            Some(lower::LoyaltyCost::Remove(n)) => {
                self.battlefield
                    .remove_counters(object, &Counter::loyalty(), n)
            }
            Some(lower::LoyaltyCost::RemoveX) => {
                let Some(StackObject::Ability { x: Some(x), .. }) = self.stack.back() else {
                    unreachable!("a −X cost is paid once its X is announced")
                };
                let x = *x;
                self.battlefield
                    .remove_counters(object, &Counter::loyalty(), x)
            }
            None => {}
        }
        if cost.sacrifice {
            // CR 701.21a.
            self.put_in_graveyard(object);
        }
        if cost.return_itself {
            self.leave_battlefield(object, Zone::Hand);
        }
        if cost.exile_itself {
            self.leave_battlefield(object, Zone::Exile);
        }
        if cost.discard_hand {
            let hand: Vec<CardId> = self.player(p).hand.iter().copied().collect();
            self.discard(p, &hand);
        }
    }

    /// An activated ability's mana cost paid, if it has one (CR 602.2b,
    /// 601.2g–h), or the ability is activated and its activator gets
    /// priority (CR 117.3c).
    fn pay_mana_for_ability(&mut self, p: PlayerId, card: CardId, owed: Option<ManaCost>) {
        match owed {
            Some(owed) => {
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Ability,
                }
            }
            None => self.tap_for_ability(p, card),
        }
    }

    /// The permanents an activated ability's cost taps, once its mana is
    /// paid, so a creature tapped for that mana can't be one of them (CR
    /// 601.2g–h, 602.2b, 118.3).
    fn tap_for_ability(&mut self, p: PlayerId, card: CardId) {
        match self.ability_taps() {
            Some((count, filter)) if self.tap_short(p, card, count, &filter) => {}
            Some((count, filter)) => {
                self.waiting = Waiting::TapForCost {
                    player: p,
                    spell: card,
                    count,
                    filter,
                    then: AfterTap::Ability,
                }
            }
            None => self.sacrifice_for_ability(p, card),
        }
    }

    /// A spell's sacrifices, once its mana is paid and what it taps
    /// tapped, then its cards and returns (CR 601.2h).
    fn sacrifice_or_rest(&mut self, player: PlayerId, spell: CardId) {
        match self.other_costs(spell).sacrifice {
            Some((count, filter)) => {
                self.waiting = Waiting::Sacrifice {
                    player,
                    spell,
                    count,
                    filter,
                    then: AfterSacrifice::SpellRest,
                }
            }
            None => self.cards_or_return(player, spell),
        }
    }

    /// Whether `p` has fewer untapped permanents than a cost of `spell`'s
    /// taps, refused by name if so: CR 601.2h's unpayable cost would undo
    /// the cast (CR 733.1), which the engine doesn't do. `payments_toward`
    /// keeps the mana from tapping them, so only a change between the
    /// offer and the payment reaches this.
    fn tap_short(&mut self, p: PlayerId, spell: CardId, count: u32, filter: &Filter) -> bool {
        if self.tappable(p, filter).len() >= count as usize {
            return false;
        }
        let card = self.face_name(spell).unwrap_or("a spell").to_string();
        self.halted.get_or_insert(Rejected::Refused {
            card,
            refusal: Unrunnable::new(
                "a cost tapping more permanents than are untapped",
                "a cost taps more untapped permanents than its payer has once its mana is \
                 made, and the game doesn't undo a cast or an activation",
            ),
        });
        true
    }

    /// The untapped permanents `p` controls that `filter` matches, read
    /// without a source: those a cost could tap (CR 118.3, 701.26a).
    fn tappable(&self, p: PlayerId, filter: &Filter) -> Vec<ObjectId> {
        self.sacrificable(p, filter)
            .into_iter()
            .filter(|o| !self.permanents[o].tapped)
            .collect()
    }

    /// The permanents an activated ability's cost sacrifices, last, so a
    /// creature tapped for its mana can be one of them (CR 601.2g–h,
    /// 602.2b).
    fn sacrifice_for_ability(&mut self, p: PlayerId, card: CardId) {
        match self.ability_sacrifice() {
            Some((count, filter)) => {
                self.waiting = Waiting::Sacrifice {
                    player: p,
                    spell: card,
                    count,
                    filter,
                    then: AfterSacrifice::Ability,
                }
            }
            None => self.return_for_ability(p, card),
        }
    }

    /// The permanents an activated ability's cost returns to their
    /// owner's hand, after its sacrifices: one cost can't do both
    /// (`lower::activation_cost`).
    fn return_for_ability(&mut self, p: PlayerId, card: CardId) {
        match self.ability_return() {
            Some((count, filter)) => {
                self.waiting = Waiting::ReturnToHand {
                    player: p,
                    spell: card,
                    returned: lower::Returned::Permanents(count, filter),
                    then: AfterReturn::Ability,
                }
            }
            None => self.ability_activated(p),
        }
    }

    /// CR 602.2b, 601.2i: the ability is activated, and its activator gets
    /// priority again (CR 117.3c).
    fn ability_activated(&mut self, p: PlayerId) {
        self.before_cast = None;
        self.became_targets();
        self.give_priority(p, 0);
    }

    /// CR 305.1: a land played by `side`, which is up as it enters (CR
    /// 712.12).
    fn play_land(&mut self, p: PlayerId, card: CardId, side: Side) -> Result<(), Rejected> {
        let known = self.face(card, side);
        known.runs.as_ref().map_err(|r| Rejected::Refused {
            card: known.text.name.clone(),
            refusal: r.clone(),
        })?;
        self.turn_up(card, side);
        if self.may_play.remove(&card).is_some() {
            self.exile.keep(|c| *c != card);
        }
        let player = &mut self.players[p.0 as usize];
        player.hand.keep(|c| *c != card);
        player.lands_played += 1;
        // CR 117.3c.
        self.enter(card, p, false, Then::Priority(p));
        Ok(())
    }

    /// One side of a known card: a two-faced card's face, a card with one
    /// face's only one.
    fn face(&self, card: CardId, side: Side) -> &Known {
        match &self.cards[card.0 as usize].face {
            Face::Two(two, _) => two.face(side),
            face => face.up().expect("only a known card is offered"),
        }
    }

    /// The text an ability of the card is printed on: one of its faces,
    /// or copiable values a copy effect gave its permanent.
    fn printed(&self, card: CardId, printed: Printed) -> &Known {
        match printed {
            Printed::Face(side) => self.face(card, side),
            Printed::Copy(k) => &self.copies[k.0 as usize],
        }
    }

    /// What this engine can't cast yet for its mana cost, beyond the
    /// card's abilities.
    fn cast_refusal(entry: &Known, runs: &Runnable) -> Result<ManaCost, Unrunnable> {
        Game::spell_refusal(runs)?;
        entry
            .cost
            .clone()?
            .ok_or_else(|| Unrunnable::new("no mana cost", "it has no mana cost to pay (CR 118.6)"))
    }

    /// What this engine can't cast yet however it is cast, beyond the
    /// card's abilities.
    fn spell_refusal(runs: &Runnable) -> Result<(), Unrunnable> {
        let chars = &runs.lowered.chars;
        // CR 310.9a: any other battle's protector is chosen by rules no
        // battle the engine runs needs yet.
        if chars.is(CardType::Battle) && !is_siege(chars) {
            return Err(Unrunnable::new(
                "Battle",
                "a battle that isn't a Siege chooses its protector",
            ));
        }
        // CR 303.4a: an Aura spell targets what its enchant ability says.
        if chars.subtypes.contains(&Subtype::Other("Aura".into())) && runs.enchant.is_none() {
            return Err(Unrunnable::new(
                "Aura",
                "an Aura spell targets what its enchant ability says",
            ));
        }
        Ok(())
    }

    /// CR 601.2a–f: move the card to the stack, announce its mode, kicker
    /// and X, choose its targets, then determine its total cost and wait
    /// for it to be paid; a mandatory additional cost is paid with the
    /// rest (`other_costs`).
    /// A two-faced card is cast by `side`, only that face evaluated and
    /// put on the stack (CR 712.11b–c).
    fn cast(&mut self, p: PlayerId, card: CardId, via: Via, side: Side) -> Result<(), Rejected> {
        let entry = self.face(card, side);
        let refused = |refusal| Rejected::Refused {
            card: entry.text.name.clone(),
            refusal,
        };
        // An instruction that casts a spell of a player who can't (CR
        // 101.2) would leave it where it is, which the engine doesn't do
        // for every such instruction yet.
        if self.cant_cast.contains(&p) {
            return Err(refused(Unrunnable::new(
                "a spell cast by a player who can't cast spells",
                "an instruction casts a spell of a player who can't cast spells this turn",
            )));
        }
        let runs = entry.runs.as_ref().map_err(|r| refused(r.clone()))?;
        // CR 107.1b: a total power read of a creature with no power the
        // layers give (an animated land without one) is no number.
        let powerless = runs
            .own_cost_changes
            .values()
            .any(|change| match &change.by {
                lower::OwnCostBy::TotalPower(f) => self
                    .characteristics()
                    .values()
                    .any(|c| c.controller == p && f.matches_card(c) && c.pt.is_none()),
                lower::OwnCostBy::N(_) => false,
            });
        if powerless {
            return Err(refused(Unrunnable::new(
                "power",
                "its cost reads the total power of creatures one of which has no power",
            )));
        }
        let cost = match via {
            Via::ManaCost => Game::cast_refusal(entry, runs).map_err(refused)?,
            Via::Alternative(n) => {
                Game::spell_refusal(runs).map_err(refused)?;
                runs.alternatives[&n].mana.clone()
            }
            // CR 702.138a: the card's mana cost, which the grant's other
            // costs are paid with; one with none can't be paid (CR 118.6).
            Via::Escape(by, n) => {
                let cost = Game::cast_refusal(entry, runs).map_err(refused)?;
                let grant = &self.runs_of(by).grants_escape[&n];
                if let Some(more) = &runs.additional {
                    if grant.other.and(more).is_none() {
                        return Err(refused(Unrunnable::new(
                            "an escape cost beside an additional cost of its kind",
                            "is cast for an escape cost that moves the same kind of thing \
                             as its additional cost, which the game can't pay together yet",
                        )));
                    }
                }
                cost
            }
            // CR 702.62d, 702.170d, 118.9: an alternative cost of none.
            Via::Suspend | Via::Plotted | Via::WithoutPaying => {
                Game::spell_refusal(runs).map_err(refused)?;
                ManaCost::default()
            }
            Via::FaceDown => unreachable!("cast face down by its own action"),
        };
        let from_command = via == Via::ManaCost && self.command.contains(&card);
        let creature = runs.lowered.chars.is(CardType::Creature);
        // CR 702.74a: cast for its evoke cost.
        let evoked = matches!(via, Via::Alternative(n) if runs.alternatives[&n].evoked);
        // CR 702.35a: from the exile madness put it in.
        let madness = matches!(via, Via::Alternative(n)
            if runs.alternatives[&n].from == lower::CastFrom::Madness);
        // CR 118.14: a permission's "mana of any type can be spent" holds
        // for a cast that permission allows, and the card is in exile.
        let any_type = self.exile.contains(&card)
            && self
                .may_play
                .get(&card)
                .is_some_and(|m| m.player == p && m.any_type);
        if any_type && cost.shards.iter().any(|s| matches!(s, Shard::Phyrexian(_))) {
            return Err(refused(Unrunnable::new(
                "mana of any type for a Phyrexian symbol",
                "the game can't pay a Phyrexian symbol with mana of any type yet",
            )));
        }
        let any_color = runs
            .lowered
            .chars
            .types
            .iter()
            .any(|t| self.you_have(p, ForYou::SpendAsAnyColorToCast(*t)));
        if any_color && cost.shards.iter().any(|s| matches!(s, Shard::Phyrexian(_))) {
            return Err(refused(Unrunnable::new(
                "mana of any color for a Phyrexian symbol",
                "the game can't pay a Phyrexian symbol with mana spent as though it were any \
                 color yet",
            )));
        }
        let before = self.clone();
        self.bought_back.remove(&card);
        self.turn_up(card, side);
        // CR 601.2a: from wherever it is.
        self.command.keep(|c| *c != card);
        if self.adventuring.remove(&card).is_some()
            || via == Via::Suspend
            || madness
            || self.plotted.remove(&card).is_some()
            || self.may_play.remove(&card).is_some()
            // CR 722.3c: its permanent unprepared by the cast, here as it
            // begins rather than as it becomes cast (CR 601.2i), which
            // nothing between reads; `before` undoes it for a cast taken
            // back.
            || self.prepared.remove(&card).is_some()
        {
            self.exile.keep(|c| *c != card);
        }
        if via == Via::Suspend && creature {
            self.hasty.insert(card);
        }
        if evoked {
            self.evoked.insert(card);
        }
        let from_graveyard = self.players.iter().any(|q| q.graveyard.contains(&card));
        let player = &mut self.players[p.0 as usize];
        player.hand.keep(|c| *c != card);
        player.graveyard.keep(|c| *c != card);
        self.push_spell(StackObject::Spell {
            card,
            controller: p,
            targets: Vec::new(),
            via,
            kicked: false,
            gift: None,
            any_type,
            from_graveyard,
            mode: Modes::default(),
            x: None,
        });
        // CR 903.8: commander tax is on a cast from the command zone.
        let owed = if from_command {
            cost.plus_generic(COMMANDER_TAX * self.commander_casts(card))
        } else {
            cost
        };
        self.before_cast = Some(Box::new(before));
        // CR 601.2b: the mode is announced first.
        if matches!(self.runs_of(card).spell, Some(SpellText::Modes(_))) {
            self.waiting = Waiting::Mode {
                player: p,
                card,
                base: owed,
                from_command,
            };
            return Ok(());
        }
        self.gift_or_kicker(p, card, owed, from_command);
        Ok(())
    }

    /// CR 601.2b: an optional additional cost is announced, then the
    /// value of an X, then the targets chosen.
    fn gift_or_kicker(&mut self, p: PlayerId, card: CardId, base: ManaCost, from_command: bool) {
        if self.runs_of(card).gift {
            self.waiting = Waiting::Gift {
                player: p,
                card,
                base,
                from_command,
            };
            return;
        }
        self.kicker_or_targets(p, card, base, from_command);
    }

    /// CR 702.174a: the opponents a gift may be promised to, those still
    /// in the game (CR 800.4a).
    fn gift_opponents(&self, p: PlayerId) -> Vec<PlayerId> {
        (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| *q != p && !self.player(*q).left)
            .collect()
    }

    fn kicker_or_targets(&mut self, p: PlayerId, card: CardId, base: ManaCost, from_command: bool) {
        if self.runs_of(card).kicker.is_some() {
            self.waiting = Waiting::Kicker {
                player: p,
                card,
                base,
                from_command,
            };
            return;
        }
        self.buyback_or_x(p, card, base, from_command);
    }

    /// CR 601.2b, 702.27a: whether its buyback is paid is announced with
    /// its other additional costs, before its X.
    fn buyback_or_x(&mut self, p: PlayerId, card: CardId, base: ManaCost, from_command: bool) {
        if self.runs_of(card).buyback.is_some() {
            self.waiting = Waiting::Buyback {
                player: p,
                card,
                base,
                from_command,
            };
            return;
        }
        self.x_or_targets(p, card, base, from_command);
    }

    /// CR 601.2b, 107.3a: the X of a spell cast for a mana cost with {X}
    /// in it is announced, then its targets chosen, and so is the X of an
    /// alternative cost that moves X cards, which adds no mana. Cast any
    /// other way, the engine sets no X, and what reads one refuses.
    fn x_or_targets(&mut self, p: PlayerId, card: CardId, base: ManaCost, from_command: bool) {
        let symbols = self.known(card).expect("a card cast is known").x;
        // CR 107.3a: escape's cost is the card's mana cost, its {X} too
        // (CR 702.138a).
        let (for_mana_cost, alternative_x) = match self.stack.back() {
            Some(StackObject::Spell { card: c, via, .. }) if *c == card => match via {
                Via::ManaCost | Via::Escape(..) => (true, false),
                // Flash of Insight's flashback, "{1}{U}, Exile X blue
                // cards from your graveyard": its mana has no {X}
                // (`ManaCost::from_symbols` refuses one).
                Via::Alternative(n) => (
                    false,
                    self.runs_of(card).alternatives[n]
                        .other
                        .cards
                        .as_ref()
                        .is_some_and(|c| c.count == lower::CardCount::X),
                ),
                _ => (false, false),
            },
            _ => (false, false),
        };
        if alternative_x {
            self.waiting = Waiting::SpellX {
                player: p,
                card,
                base,
                from_command,
                symbols: 0,
            };
            return;
        }
        if symbols > 0 && for_mana_cost {
            self.waiting = Waiting::SpellX {
                player: p,
                card,
                base,
                from_command,
                symbols,
            };
            return;
        }
        self.choose_targets(p, card, base, from_command);
    }

    /// CR 601.2c, 700.2a: whether `p` can cast the spell for its targets:
    /// every slot has a legal choice, of some mode of a modal one; a mode
    /// the engine refuses counts, to be refused as it is chosen.
    fn spell_targetable(&self, runs: &Runnable, p: PlayerId, source: Option<&Chars>) -> bool {
        let has_targets = |program: &Program| {
            program.targets.iter().all(|t| {
                !self
                    .legal_targets(t, p, source, None, TargetX::Unannounced)
                    .is_empty()
            })
        };
        match &runs.spell {
            None => true,
            Some(SpellText::One(program)) => has_targets(program),
            Some(SpellText::Modes(modes)) => modes
                .iter()
                .any(|(_, m)| m.as_ref().map_or(true, has_targets)),
        }
    }

    /// CR 700.2a: the choices of modes of a modal spell `p` casts that can
    /// be chosen, those whose every target slot has a legal choice; one the
    /// engine can't run is listed, to be refused as it is chosen.
    fn choosable_modes(&self, p: PlayerId, card: CardId) -> Vec<Modes> {
        let Some(SpellText::Modes(modes)) = &self.runs_of(card).spell else {
            return Vec::new();
        };
        let source = self.spell_chars(card);
        modes
            .iter()
            .filter(|(_, m)| {
                m.as_ref().map_or(true, |program| {
                    program.targets.iter().all(|t| {
                        !self
                            .legal_targets(t, p, source.as_ref(), None, TargetX::Unannounced)
                            .is_empty()
                    })
                })
            })
            .map(|(k, _)| *k)
            .collect()
    }

    /// CR 603.3c, 700.2b: the modes of modal triggered ability `t` its
    /// controller can choose as it goes on the stack, those whose every
    /// target slot has a legal choice.
    fn choosable_trigger_modes(&self, t: &Pending) -> Vec<u8> {
        let TriggerOf::Printed(side, n) = t.ability else {
            return Vec::new();
        };
        let Some(modes) = &self.face_runs(t.source, side).triggered[&n].modes else {
            return Vec::new();
        };
        let source = self.source_chars(t.source, t.object);
        modes
            .iter()
            .filter(|(_, program)| {
                program.targets.iter().all(|s| {
                    !self
                        .legal_targets(
                            s,
                            t.controller,
                            source.as_ref(),
                            t.object,
                            TargetX::Set(None),
                        )
                        .is_empty()
                })
            })
            .map(|(k, _)| *k)
            .collect()
    }

    /// CR 601.2c–f: the spell on top of the stack, whose cost before cost
    /// changes is `base`, has its targets chosen, then its total cost paid.
    fn choose_targets(&mut self, p: PlayerId, card: CardId, base: ManaCost, from_command: bool) {
        let slots = self.spell_targets(card);
        let owed = self.total_cost(p, card, base);
        self.waiting = match slots.filter(|s| !s.is_empty()) {
            // CR 601.2c: targets are chosen before the cost is determined
            // and paid.
            Some(slots) => Waiting::Targets {
                player: p,
                card,
                slots,
                choosing: Choosing::Spell { owed, from_command },
            },
            None => Waiting::Paying {
                player: p,
                spell: card,
                owed,
                paying: Paying::Spell { from_command },
            },
        };
    }

    /// The target slots of `card` cast as a spell: its instructions', or
    /// an Aura's one, what it can enchant (CR 303.4a).
    fn spell_targets(&self, card: CardId) -> Option<Vec<TargetSpec>> {
        let runs = self.runs_of(card);
        let mode = self
            .stack
            .iter()
            .rev()
            .find_map(|o| match o {
                StackObject::Spell { card: c, mode, .. } if *c == card => Some(*mode),
                _ => None,
            })
            .expect("a spell being cast is on the stack");
        match &runs.enchant {
            Some(f) => Some(vec![TargetSpec::Permanent(f.clone())]),
            None => runs
                .spell
                .as_ref()
                .and_then(|s| s.program(mode))
                .map(|p| p.targets.clone()),
        }
    }

    /// CR 601.2f: the spell's cost with every cost change on the
    /// battlefield that applies to it, increases added and reductions
    /// taken from the generic component, never below {0} (CR 118.7a).
    fn total_cost(&self, p: PlayerId, card: CardId, cost: ManaCost) -> ManaCost {
        let Some(spell) = self.spell_chars(card) else {
            return cost;
        };
        let spell = &spell;
        let (mut more, mut less) = (0, 0);
        let all = self.characteristics();
        for (id, chars) in all.clone() {
            let Some(runs) = self
                .known(self.permanents[&id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &chars.abilities {
                let Ability::Unread(n) = a else { continue };
                let Some(change) = runs.cost_changes.get(n) else {
                    continue;
                };
                let caster = match change.cast_by {
                    lower::CastBy::Anyone => true,
                    lower::CastBy::You => p == chars.controller,
                    lower::CastBy::Opponents => p != chars.controller,
                };
                let now = !change.your_turn || chars.controller == self.active;
                if caster && now && self.changes(change, card, spell) {
                    let times = match &change.per {
                        None => 1,
                        Some(f) => self.count(f, id, &chars, &all),
                    };
                    if change.less {
                        less += change.generic * times;
                    } else {
                        more += change.generic * times;
                    }
                }
            }
        }
        // CR 113.6d: its own, on the stack, but a face-down spell's, which
        // has no text (CR 708.2).
        let face_down = self.stack.iter().any(
            |o| matches!(o, StackObject::Spell { card: c, via: Via::FaceDown, .. } if *c == card),
        );
        let own = self
            .known(card)
            .and_then(|k| k.runs.as_ref().ok())
            .filter(|_| !face_down);
        for change in own.iter().flat_map(|r| r.own_cost_changes.values()) {
            if change
                .when
                .as_ref()
                .is_none_or(|w| self.own_cost_holds(w, p, &all))
            {
                less += match &change.by {
                    lower::OwnCostBy::N(n) => *n,
                    // CR 107.1b: a negative power counts, and a negative
                    // total is no reduction. One with no power is refused
                    // as the spell is cast (`cast`).
                    lower::OwnCostBy::TotalPower(f) => all
                        .values()
                        .filter(|c| c.controller == p && f.matches_card(c))
                        .filter_map(|c| c.pt.map(|pt| pt.power))
                        .sum::<i32>()
                        .max(0) as u32,
                };
            }
        }
        ManaCost {
            generic: (cost.generic + more).saturating_sub(less),
            shards: cost.shards,
        }
    }

    /// Whether a spell's own cost change's condition holds for its caster
    /// `p` as its total cost is determined (CR 601.2f).
    fn own_cost_holds(
        &self,
        when: &lower::OwnCostIf,
        p: PlayerId,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> bool {
        match when {
            lower::OwnCostIf::OpponentControlsNone(f) => (0..self.players.len())
                .map(|q| PlayerId(q as u8))
                .filter(|q| *q != p && !self.player(*q).left)
                .any(|q| !all.values().any(|c| c.controller == q && f.matches_card(c))),
        }
    }

    /// Whether a cost change's spells include this one: its card's
    /// characteristics, and its flash for "spells with flash" (CR 702.8a).
    fn changes(&self, change: &lower::CostChange, card: CardId, spell: &Chars) -> bool {
        change.spells.matches(spell)
            && (!change.with_flash
                || self
                    .known(card)
                    .is_some_and(|k| k.runs.as_ref().is_ok_and(|r| r.flash)))
    }

    /// CR 101.2: a spell that says it can't be countered, as Abrupt
    /// Decay's "This spell can't be countered." (CR 113.6g), or that a
    /// static on the battlefield says can't be, as Cunning Nightbonder's
    /// "spells with flash you cast … can't be countered".
    fn uncounterable(&self, card: CardId, caster: PlayerId) -> bool {
        if self.spent_uncounterable.contains(&card) {
            return true;
        }
        // CR 708.2: a face-down spell has no text of its own to say it.
        let face_down = self.stack.iter().any(
            |o| matches!(o, StackObject::Spell { card: c, via: Via::FaceDown, .. } if *c == card),
        );
        if !face_down
            && self
                .known(card)
                .and_then(|k| k.runs.as_ref().ok())
                .is_some_and(|r| r.uncounterable)
        {
            return true;
        }
        let Some(spell) = self.spell_chars(card) else {
            return false;
        };
        self.characteristics().into_iter().any(|(id, chars)| {
            let Some(runs) = self
                .known(self.permanents[&id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                return false;
            };
            chars.abilities.iter().any(|a| {
                let Ability::Unread(n) = a else { return false };
                runs.cost_changes.get(n).is_some_and(|change| {
                    change.uncounterable
                        && match change.cast_by {
                            lower::CastBy::Anyone => true,
                            lower::CastBy::You => caster == chars.controller,
                            lower::CastBy::Opponents => caster != chars.controller,
                        }
                        && (!change.your_turn || chars.controller == self.active)
                        && self.changes(change, card, &spell)
                })
            })
        })
    }

    /// What a spell on the stack, or a card about to be one, is to what
    /// looks at spells: a face-down spell's characteristics (CR 708.4), or
    /// its card's printed ones; `None` for a hidden card.
    fn spell_chars(&self, card: CardId) -> Option<Chars> {
        let face_down = self.stack.iter().find_map(|o| match o {
            StackObject::Spell {
                card: c,
                controller,
                via: Via::FaceDown,
                ..
            } if *c == card => Some(*controller),
            _ => None,
        });
        match face_down {
            Some(controller) => Some(face_down_chars(controller)),
            None => {
                let known = self.known(card)?;
                let mut chars = known.printed.clone()?;
                // CR 202.3e: on the stack, its X is the number chosen.
                let x = self.stack.iter().find_map(|o| match o {
                    StackObject::Spell { card: c, x, .. } if *c == card => *x,
                    _ => None,
                });
                if let Some(x) = x {
                    chars.mana_value = chars.mana_value.saturating_add(x.saturating_mul(known.x));
                }
                Some(chars)
            }
        }
    }

    /// The cards its cost exiles from the hand, once any permanents it
    /// sacrifices are gone (CR 601.2h), then those it returns.
    fn cards_or_return(&mut self, player: PlayerId, spell: CardId) {
        let Some(cards) = self.other_costs(spell).cards else {
            return self.return_or_cast(player, spell);
        };
        let count = match cards.count {
            lower::CardCount::N(n) => n,
            lower::CardCount::X => match self.spell_x(spell) {
                Some(x) => x,
                // Cast for other than its mana cost, the engine sets no
                // X (`x_or_targets`), so it can't say how many. CR 107.3b
                // would make it 0 cast without paying its mana cost.
                None => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self.face_name(spell).unwrap_or("a spell").to_string(),
                            refusal: Unrunnable::new(
                                "a cost of X cards with no X announced",
                                "a spell's cost moves X cards, and it was cast other than for its \
                                 mana cost, which announces no X here",
                            ),
                        });
                    return;
                }
            },
        };
        // CR 601.2h: unpayable costs can't be paid, and the cast would be
        // undone (CR 733.1), which the engine doesn't do here; the X was
        // announced before mana abilities could change the graveyard
        // (CR 601.2b, 601.2g), so it couldn't be refused then.
        let (legal, unsure) = self.payable_cards(player, &cards);
        if legal.len() + unsure < count as usize {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: self.face_name(spell).unwrap_or("a spell").to_string(),
                    refusal: Unrunnable::new(
                        "a cost of more cards than there are",
                        "a spell's cost moves more cards than its caster has where it takes \
                         them from, and the game doesn't undo a cast",
                    ),
                });
            return;
        }
        self.waiting = Waiting::PayCards {
            player,
            source: spell,
            cards: cards.counted(count),
            then: AfterCards::SpellRest,
        }
    }

    /// The X announced for the spell `spell` on the stack (CR 601.2b).
    fn spell_x(&self, spell: CardId) -> Option<u32> {
        self.stack.iter().find_map(|o| match o {
            StackObject::Spell { card, x, .. } if *card == spell => *x,
            _ => None,
        })
    }

    /// The permanents its cost returns to hand, once any it sacrifices are
    /// gone, then the spell becomes cast.
    fn return_or_cast(&mut self, player: PlayerId, spell: CardId) {
        match self.other_costs(spell).returned {
            Some(returned) => {
                self.waiting = Waiting::ReturnToHand {
                    player,
                    spell,
                    returned,
                    then: AfterReturn::Spell,
                }
            }
            None => self.cast_done(player, spell),
        }
    }

    /// How many permanents a cost returns to hand, and those of `p`'s it
    /// may return.
    fn returnable(&self, p: PlayerId, returned: &lower::Returned) -> (u32, Vec<ObjectId>) {
        match returned {
            lower::Returned::Permanents(count, filter) => (*count, self.sacrificable(p, filter)),
            // CR 509.1h: an attacking creature no creature was declared
            // blocking is unblocked once blockers are declared, which is
            // only so from the declare blockers step on, and stays so
            // until it is removed from combat or the combat ends.
            lower::Returned::UnblockedCreature => {
                let declared = matches!(
                    self.step,
                    Step::DeclareBlockers
                        | Step::FirstStrikeDamage
                        | Step::CombatDamage
                        | Step::EndOfCombat
                );
                let legal = match &self.combat {
                    Some(combat) if declared => {
                        let all = self.characteristics();
                        combat
                            .attackers
                            .keys()
                            .filter(|o| {
                                !combat.blocked.contains(*o)
                                    && all.get(*o).is_some_and(|c| {
                                        c.controller == p && c.is(CardType::Creature)
                                    })
                            })
                            .copied()
                            .collect()
                    }
                    _ => Vec::new(),
                };
                (1, legal)
            }
        }
    }

    /// What the spell on the stack costs beyond mana: its alternative
    /// cost's, if it was cast for one, and its additional cost, unless it
    /// was cast face down (CR 601.2f, 118.9d, 702.37c).
    fn other_costs(&self, spell: CardId) -> lower::OtherCosts {
        self.other_costs_bought(spell, self.bought_back.contains(&spell))
            .expect("a buyback clashing with another cost is refused")
    }

    /// `other_costs` with its buyback paid or not: `None` if the buyback
    /// moves the same kind of thing as the rest, which the game can't pay
    /// together (an escape a permanent grants, which `runnable`'s check of
    /// the card's own costs never sees).
    fn other_costs_bought(&self, spell: CardId, bought_back: bool) -> Option<lower::OtherCosts> {
        let via = self.stack.iter().find_map(|o| match o {
            StackObject::Spell { card, via, .. } if *card == spell => Some(*via),
            _ => None,
        });
        // A face-down spell may be a hidden card, with no runs to read.
        let via = match via {
            None | Some(Via::FaceDown) => return Some(lower::OtherCosts::default()),
            Some(v) => v,
        };
        let runs = self.runs_of(spell);
        let base = match via {
            Via::Alternative(n) => runs.alternatives[&n].other.clone(),
            Via::Escape(by, n) => self.runs_of(by).grants_escape[&n].other.clone(),
            _ => lower::OtherCosts::default(),
        };
        let base = match &runs.additional {
            Some(more) => base
                .and(more)
                .expect("an alternative its additional cost clashes with is dormant"),
            None => base,
        };
        // CR 601.2f, 702.27a.
        match &runs.buyback {
            Some((_, bought)) if bought_back => base.and(bought),
            _ => Some(base),
        }
    }

    /// Whether `p` can pay a spell's costs beyond mana (CR 601.2h): its
    /// life, and as many permanents and cards as they move, a hidden card
    /// in the hand maybe one, the card cast `c` not (CR 601.2a).
    fn other_payable(&self, p: PlayerId, c: CardId, other: &lower::OtherCosts) -> bool {
        self.player(p).life >= other.life as i32
            && other
                .tapped
                .as_ref()
                .is_none_or(|(k, f)| self.tappable(p, f).len() >= *k as usize)
            && other
                .sacrifice
                .as_ref()
                .is_none_or(|(k, f)| self.sacrificable(p, f).len() >= *k as usize)
            && other.returned.as_ref().is_none_or(|r| {
                let (k, legal) = self.returnable(p, r);
                legal.len() >= k as usize
            })
            && other.cards.as_ref().is_none_or(|k| {
                let (legal, unsure) = self.payable_cards(p, k);
                let legal = legal.iter().filter(|x| **x != c).count();
                // An X of 0 moves none (CR 107.3a); a greater one is
                // checked as the cards are paid (`cards_or_return`).
                let least = match k.count {
                    lower::CardCount::N(n) => n,
                    lower::CardCount::X => 0,
                };
                legal + unsure >= least as usize
            })
    }

    /// The permanents `player` could sacrifice for the spell on the stack
    /// that is `spell`, or the ability of it being activated, its mana
    /// being paid, and how many its cost sacrifices (Fireblast's two
    /// Mountains, Siege-Gang Commander's Goblin), if it sacrifices any.
    pub fn sacrificed_for(&self, player: PlayerId, spell: CardId) -> Option<(u32, Vec<ObjectId>)> {
        let Waiting::Paying { paying, .. } = &self.waiting else {
            return None;
        };
        let (count, filter) = self.sacrifice_owed(spell, *paying)?;
        Some((count, self.sacrificable(player, &filter)))
    }

    /// CR 601.2i: the spell becomes cast, what waits for a spell cast
    /// triggers, and its caster had priority, so gets it again.
    fn cast_done(&mut self, player: PlayerId, spell: CardId) {
        self.before_cast = None;
        match self.spell_chars(spell) {
            Some(chars) => self.cast_this_turn.push_back((player, chars)),
            None => {
                self.unknowable
                    .borrow_mut()
                    .get_or_insert_with(|| Rejected::Refused {
                        card: self.face_name(spell).unwrap_or("a spell").to_string(),
                        refusal: Unrunnable::new(
                            "a spell cast whose characteristics aren't read",
                            "a spell was cast whose characteristics the game can't read, and the spells \
                             cast this turn are recorded by them",
                        ),
                    });
            }
        }
        self.became_targets();
        self.trigger_on(Event::Cast {
            card: spell,
            controller: player,
        });
        // CR 608.2g: cast as an instruction resolved, no player gets
        // priority, and its spell or ability goes on resolving.
        if let Some(at) = self.cast_then.take() {
            return self.follow(*at);
        }
        // CR 608.2g, 117.3b: cast as an ability resolved, which is then
        // done, the active player getting priority.
        if let Some(source) = self.cast_resolving.take() {
            self.last_resolved = Some(source);
            return self.give_priority(self.active, 0);
        }
        self.give_priority(player, 0);
    }

    /// A spell leaves the stack for its owner's graveyard, or exile if it
    /// was cast for flashback (CR 702.34a), or, `resolved` with its
    /// controller, as an Adventure: exiled, and that player may cast it
    /// from there (CR 715.3d).
    /// CR 608.2m, 608.2n: a spell whose own instruction exiled it goes on
    /// resolving, and is in exile at the end of it rather than put into
    /// its owner's graveyard, its card's characteristics again (CR
    /// 709.4, 712.8a). Neither buyback's return nor an adventure's exile
    /// applies, since it has already left the stack.
    fn off_the_stack_exiled(&mut self, card: CardId) {
        self.turn_to_card(card);
        self.hasty.remove(&card);
        self.evoked.remove(&card);
        self.kicked.remove(&card);
        self.divided.remove(&card);
        self.bought_back.remove(&card);
        self.put_in_exile(card);
    }

    /// The spell of `c` removed from the stack by `by`'s counter, unless it
    /// can't be countered (CR 701.6a, 101.2): how it was cast, for where
    /// its card goes next.
    fn counter_spell(&mut self, c: CardId, by: CardId) -> Option<Via> {
        let k = self.stack.iter().position(|x| {
            matches!(x, StackObject::Spell { card, controller, .. }
                if *card == c && !self.uncounterable(c, *controller))
        })?;
        let StackObject::Spell { via, .. } = self.stack.remove(k) else {
            unreachable!("found a spell")
        };
        self.countered.push_back((c, by));
        Some(via)
    }

    fn off_the_stack(&mut self, card: CardId, via: Via, resolved: Option<PlayerId>) {
        self.off_the_stack_to(card, via, resolved, None)
    }

    /// As `off_the_stack`, a countered card put `instead` where the
    /// counter's own words say rather than its owner's graveyard (CR
    /// 614.1a).
    fn off_the_stack_to(
        &mut self,
        card: CardId,
        via: Via,
        resolved: Option<PlayerId>,
        instead: Option<lower::Countered>,
    ) {
        let adventure = self.side_up(card) == Side::Back
            && self
                .two_faces(card)
                .is_some_and(|t| t.layout == TwoFaced::Adventure);
        // CR 709.4, 712.8a, 715.4: its card's characteristics, in any
        // other zone.
        self.turn_to_card(card);
        if let (true, Some(controller)) = (adventure, resolved) {
            self.put_in_exile(card);
            self.adventuring.insert(card, controller);
            return;
        }
        self.hasty.remove(&card);
        self.evoked.remove(&card);
        self.kicked.remove(&card);
        self.divided.remove(&card);
        // CR 702.27a: as it resolves, not as it is countered or doesn't
        // resolve (CR 608.2b).
        let bought = self.bought_back.remove(&card).is_some();
        let exiled = match via {
            Via::Alternative(n) => self.runs_of(card).alternatives[&n].exiled,
            // CR 708.9: revealed as it leaves the stack. CR 702.138a:
            // escape, unlike flashback, says nothing of where it goes.
            Via::ManaCost
            | Via::FaceDown
            | Via::Suspend
            | Via::Plotted
            | Via::WithoutPaying
            | Via::Escape(..) => false,
        };
        // CR 702.34a: flashback's exile applies wherever else it would
        // go, its hand too. A counter's library or hand is a
        // self-replacement, applied first (CR 614.15), and flashback's
        // then applies to that event: the card ends in exile.
        let owner = self.owner(card);
        if exiled || instead == Some(lower::Countered::Exile) {
            self.put_in_exile(card);
        } else if bought && resolved.is_some() || instead == Some(lower::Countered::OwnersHand) {
            self.players[owner.0 as usize].hand.push_back(card);
        } else if instead == Some(lower::Countered::LibraryTop) {
            // The top, which a draw takes first (CR 121.1).
            self.players[owner.0 as usize].library.push_front(card);
        } else {
            self.put_into_graveyard(owner, card, Left::Elsewhere);
        }
    }

    /// Pay a mana ability's cost and resolve it at once (CR 605.3b).
    fn activate(&mut self, p: PlayerId, a: ManaActivation) {
        let chars = self.characteristics();
        // The types it was offered are asked again as it is activated, so
        // that one the engine can't read refuses this answer by name
        // (`could_produce`).
        if let Some(m::Adds::CouldProduce { filter, .. }) =
            self.mana_def(a.source, a.ability).map(|d| &d.adds)
        {
            let unread = std::cell::RefCell::default();
            self.could_produce(
                filter,
                a.source,
                &chars[&a.source],
                &chars,
                &[(a.source, a.ability)],
                &unread,
            );
            if let Some(r) = unread.into_inner() {
                self.halted.get_or_insert(r);
            }
        }
        let perm = &self.permanents[&a.source];
        let spend_only = self
            .mana_def(a.source, a.ability)
            .and_then(|d| d.spend_only);
        let (tap, life, damage, counter, once, removes) = match a.ability {
            Ability::Intrinsic(_) => (true, 0, 0, None, None, None),
            Ability::Granted { from, n } => {
                let def = self
                    .granted_mana(from, n)
                    .expect("a listed granted ability runs");
                (
                    def.tap,
                    def.life,
                    def.damage_to_you,
                    def.counter.clone(),
                    None,
                    def.remove_counter
                        .clone()
                        .map(|c| (c, def.sacrificed_when_none)),
                )
            }
            Ability::Unread(n) => {
                let runs = self.known(perm.card).and_then(|k| k.runs.as_ref().ok());
                let def = &runs.expect("a listed ability runs").mana[&n];
                let once = def.once_per_turn.then_some(n);
                let removes = def
                    .remove_counter
                    .clone()
                    .map(|c| (c, def.sacrificed_when_none));
                (
                    def.tap,
                    def.life,
                    def.damage_to_you,
                    def.counter.clone(),
                    once,
                    removes,
                )
            }
            _ => unreachable!("only mana abilities are listed"),
        };
        if let Some((c, _)) = &removes {
            self.battlefield.remove_counters(a.source, c, 1);
        }
        if let Some(n) = once {
            self.used.insert((a.source, n));
        }
        // CR 602.2b: a counter put on it is part of the cost.
        if let Some(c) = counter {
            self.battlefield.put_counters(a.source, c, 1);
        }
        if tap {
            self.tap(a.source);
        }
        // Not tapped for mana, which only its source's {T} is (CR
        // 106.12): Wild Growth adds nothing for them.
        for o in a.taps.ids() {
            self.tap(*o);
        }
        // CR 119.4.
        self.lose_life(p, life);
        // CR 106.6: the mana a restricted ability makes is held apart;
        // the mana the triggered mana abilities its tapping triggers add
        // (CR 605.1b) is theirs, and pays for anything.
        let held = match spend_only {
            None => None,
            Some(only) => {
                let extra = if a.taps_source {
                    self.tapped_for_mana(a.source, &chars)
                } else {
                    ManaPool::default()
                };
                let chosen = match only.of_chosen {
                    false => None,
                    true => match self.battlefield.objects[&a.source].chosen_type.clone() {
                        Some(t) => Some(t),
                        None => {
                            let card = self.permanents[&a.source].card;
                            self.halted = Some(Rejected::Refused {
                                card: self.face_name(card).unwrap_or("a permanent").to_string(),
                                refusal: Unrunnable::new(
                                    "SpendOnly of no chosen type",
                                    "makes mana spent only on the chosen type, and no type was \
                                     chosen",
                                ),
                            });
                            None
                        }
                    },
                };
                Some((
                    SpendKey {
                        of: only.of,
                        chosen,
                        uses: only.uses,
                    },
                    a.adds.minus(&extra),
                    extra,
                ))
            }
        };
        let player = &mut self.players[p.0 as usize];
        player.pool = player.pool.minus(&a.pays);
        match held {
            None => player.pool.add_all(&a.adds),
            Some((key, made, extra)) => {
                player.held.entry(key).or_default().add_all(&made);
                player.pool.add_all(&extra);
            }
        }
        // CR 106.12a: as it resolves, if it made mana of its own; what
        // Wild Growth adds on top is another ability's (CR 605.1b). A
        // permanent the cost sacrificed (CR 602.2b, 601.2h) is still on
        // the battlefield here, and is read as it last was there.
        if tap
            && !a
                .adds
                .minus(&self.tapped_for_mana(a.source, &chars))
                .is_empty()
        {
            self.trigger_on(Event::TappedForMana(a.source));
        }
        // CR 120.3a, 120.3f: its damage to its controller is life lost,
        // and gained back if it has lifelink; CR 615.6: none, prevented,
        // by what prevents other damage to them (`deal`).
        let source = chars[&a.source].clone();
        let from = self.object_dealt_from(Some(a.source));
        self.deal(Some(&source), from, p, &[(Target::Player(p), damage)]);
        if let Some(o) = a.sacrifices {
            self.put_in_graveyard(o);
        }
        // "If there are no mining counters on this land, sacrifice it."
        if let Some((c, true)) = removes {
            if self.counters_on(a.source, &c) == 0 {
                self.put_in_graveyard(a.source);
            }
        }
    }

    /// The top of the stack resolves (CR 608), and the active player gets
    /// priority (CR 117.3b).
    fn resolve_top(&mut self) {
        let then = Then::Priority(self.active);
        match self.stack.pop_back() {
            // CR 702.37c: it enters with the face-down spell's
            // characteristics.
            Some(StackObject::Spell {
                card,
                controller,
                via: Via::FaceDown,
                ..
            }) => {
                self.arrive_face_down(card, controller);
                self.proceed(then);
            }
            Some(StackObject::Spell {
                card,
                controller,
                targets,
                via,
                kicked,
                gift,
                from_graveyard,
                mode,
                x,
                ..
            }) => {
                let permanent = self
                    .known(card)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|r| is_permanent(&r.lowered.chars));
                if permanent && kicked {
                    self.kicked.insert(card);
                }
                let enchant = self.runs_of(card).enchant.clone();
                if let (true, Some(filter), [to]) = (permanent, enchant, targets.as_slice()) {
                    // CR 608.3b: an Aura whose target is illegal doesn't
                    // resolve; CR 608.3c: one whose target is legal enters
                    // attached to it.
                    let source = self.source_chars(card, None);
                    let spec = TargetSpec::Permanent(filter);
                    match to {
                        Target::Object(o)
                            if self
                                .legal_targets(
                                    &spec,
                                    controller,
                                    source.as_ref(),
                                    None,
                                    TargetX::Set(x),
                                )
                                .contains(to) =>
                        {
                            let tapped = self.entering(card, controller).tapped;
                            self.arrive_attached(card, controller, tapped, Some(*o));
                            self.proceed(then);
                        }
                        _ => {
                            self.fizzled.push_back(card);
                            self.off_the_stack(card, via, None);
                            self.give_priority(self.active, 0);
                        }
                    }
                } else if permanent {
                    // CR 608.3a.
                    self.enter(card, controller, false, then);
                } else {
                    self.begin_resolving(
                        Instructions::Spell {
                            card,
                            via,
                            kicked,
                            gift,
                            from_graveyard,
                            mode,
                            x,
                        },
                        controller,
                        (None, None, None, None),
                        targets,
                        None,
                    );
                }
            }
            Some(StackObject::Ability {
                source,
                object,
                printed,
                ability,
                controller,
                targets,
                x,
                mode,
                seq,
            }) => {
                // CR 400.7: the card it was activated from left its
                // graveyard since, so "this card" is no object there,
                // however it came back, and its one instruction, moving
                // the card (`lower::activated_with`), does nothing.
                if let Some(t) = self.graveyard_activated.remove(&seq) {
                    if self.graveyard_stamps.get(&source) != Some(&t)
                        || !self.player(self.owner(source)).graveyard.contains(&source)
                    {
                        self.last_resolved = Some(source);
                        return self.give_priority(self.active, 0);
                    }
                }
                let sacrificed = self.cost_sacrificed.get(&seq).copied();
                self.begin_resolving(
                    Instructions::Activated(source, printed, ability, x, mode),
                    controller,
                    (object, None, None, None),
                    targets,
                    sacrificed,
                )
            }
            Some(StackObject::Trigger {
                source,
                object,
                ability,
                controller,
                targets,
                triggering,
                amount,
                player,
                exiled,
                ..
            }) => {
                // CR 603.4, 400.7: the card it triggered from left exile
                // since, so it isn't exiled, however it came back.
                if exiled.is_some_and(|t| self.exile_stamps.get(&source) != Some(&t)) {
                    self.last_resolved = Some(source);
                    return self.give_priority(self.active, 0);
                }
                let player = player.and_then(|e| self.event_player(e));
                self.begin_resolving(
                    Instructions::Triggered(source, ability),
                    controller,
                    (object, triggering, amount, player),
                    targets,
                    None,
                )
            }
            None => self.proceed(then),
        }
    }

    /// CR 608.2b: each target is checked again as the spell or ability
    /// resolves; one with targets, all of them illegal now, doesn't
    /// resolve, and otherwise an illegal one is left alone.
    fn begin_resolving(
        &mut self,
        what: Instructions,
        controller: PlayerId,
        (object, triggering, amount, player): (
            Option<ObjectId>,
            Option<ObjectId>,
            Option<u32>,
            Option<PlayerId>,
        ),
        targets: Vec<Target>,
        sacrificed: Option<ObjectId>,
    ) {
        let slots = self.program(what).targets.clone();
        let source = self.source_chars(what.card(), object);
        let checked: Vec<Option<Target>> = match what {
            // Ward's slot is no target, so nothing checks it.
            Instructions::Triggered(_, TriggerOf::Ward(_)) => {
                targets.iter().copied().map(Some).collect()
            }
            _ => targets
                .iter()
                .zip(&slots)
                .map(|(t, s)| {
                    self.legal_targets(s, controller, source.as_ref(), object, what.x())
                        .contains(t)
                        .then_some(*t)
                })
                .collect(),
        };
        let at = Resuming {
            what,
            controller,
            object,
            targets: checked,
            triggering,
            amount,
            player,
            next: vec![0],
            found: OrdMap::new(),
            objects: match what {
                Instructions::Triggered(_, TriggerOf::Delayed(k)) => {
                    self.delayed[k as usize].objects.clone()
                }
                _ => OrdMap::new(),
            },
            held: OrdMap::new(),
            name: None,
            paid: sacrificed.map(|o| {
                Box::new(Paid {
                    x: None,
                    sacrificed: Some(o),
                })
            }),
            exiles_itself: false,
        };
        // CR 115.6: a slot of "up to one" left empty is no target, so
        // one with no target chosen in any slot isn't targeted.
        let chosen = targets.iter().any(|t| *t != Target::Nothing);
        if chosen
            && targets
                .iter()
                .zip(&at.targets)
                .all(|(t, c)| *t == Target::Nothing || c.is_none())
        {
            return self.done(&at);
        }
        // CR 603.4: an intervening "if" checked again as it resolves, from
        // its source as it is now or last existed.
        if let Some((card, (side, n))) = match what {
            Instructions::Triggered(card, t) => t.printed().map(|p| (card, p)),
            _ => None,
        } {
            if let Some(c) = self.face_runs(card, side).triggered[&n].condition.clone() {
                let all = self.characteristics();
                // CR 113.6b: read of the card in exile, where it functions.
                let holds = if c == lower::Intervening::Exiled {
                    self.exile.contains(&card)
                } else if c == lower::Intervening::InGraveyard {
                    // CR 113.6b: of the card in its owner's graveyard.
                    self.players[self.owner(card).0 as usize]
                        .graveyard
                        .contains(&card)
                } else if let lower::Intervening::LifeGained(cmp, n) = c {
                    // CR 109.5: "you" is the ability's controller, whoever
                    // controls its source now.
                    cmp.holds(self.player(controller).gained_life, n)
                } else {
                    source.as_ref().is_some_and(|sc| {
                        self.intervening(
                            &c,
                            object.unwrap_or(ObjectId(u32::MAX)),
                            sc,
                            at.triggering,
                            &all,
                        )
                    })
                };
                if !holds {
                    return self.done(&at);
                }
            }
        }
        self.follow(at)
    }

    /// The instructions a spell or ability on the stack follows.
    fn program(&self, what: Instructions) -> &Program {
        static NONE: Program = Program {
            targets: Vec::new(),
            effects: Vec::new(),
        };
        match what {
            Instructions::Spell { card: c, mode, .. } => self
                .runs_of(c)
                .spell
                .as_ref()
                .and_then(|s| s.program(mode))
                .unwrap_or(&NONE),
            Instructions::Triggered(c, TriggerOf::Printed(side, n)) => {
                &self.face_runs(c, side).triggered[&n].program
            }
            Instructions::Triggered(c, TriggerOf::Moded(side, n, k)) => {
                self.face_runs(c, side).triggered[&n]
                    .mode(k)
                    .expect("a mode put on the stack is one of its modes")
            }
            Instructions::Triggered(_, TriggerOf::Delayed(k)) => &self.delayed[k as usize].program,
            Instructions::Triggered(_, TriggerOf::Ward(k)) => &self.wards[k as usize].0,
            Instructions::Triggered(c, TriggerOf::Suspend(last)) => {
                match &self.runs_of(c).suspend {
                    Some(s) if last => &s.last,
                    Some(s) => &s.upkeep,
                    None => &NONE,
                }
            }
            Instructions::Activated(c, side, n, _, mode) => {
                match self.face_runs(c, side).activated.get(&n) {
                    Some(Ok(def)) => match mode {
                        Some(k) => def.mode(k).expect("a mode announced is one of its modes"),
                        None if def.modes.is_some() => {
                            unreachable!("a modal ability's mode is announced as it is activated")
                        }
                        None => &def.program,
                    },
                    _ if self.face_runs(c, side).graveyard_abilities.contains_key(&n) => {
                        &self.face_runs(c, side).graveyard_abilities[&n].program
                    }
                    _ => match (
                        &self.face_runs(c, side).cycling,
                        &self.face_runs(c, side).graveyard_copy,
                    ) {
                        (Some((k, def)), _) | (_, Some((k, def))) if *k == n => &def.program,
                        _ => &NONE,
                    },
                }
            }
        }
    }

    /// The spell or ability is done: a spell goes to its owner's graveyard
    /// (CR 608.2n), and the active player gets priority (CR 117.3b).
    fn done(&mut self, at: &Resuming) {
        // CR 608.2b: one whose targets are all illegal doesn't resolve;
        // CR 115.6: an "up to one" slot left empty is no target, so it
        // takes none of them.
        let fizzled = at.targets.iter().any(Option::is_none)
            && at
                .targets
                .iter()
                .all(|t| matches!(t, None | Some(Target::Nothing)));
        self.last_resolved = Some(at.what.card());
        if fizzled {
            self.fizzled.push_back(at.what.card());
        }
        let resolved = !fizzled;
        if let Instructions::Spell { card, via, .. } = at.what {
            if at.exiles_itself {
                self.off_the_stack_exiled(card);
            } else {
                self.off_the_stack(card, via, resolved.then_some(at.controller));
            }
        }
        self.give_priority(self.active, 0);
    }

    /// Follow a resolving spell's or ability's instructions in order from
    /// `at.next` (CR 608.2c), stopping at one that asks for a choice.
    fn follow(&mut self, mut at: Resuming) {
        let program = self.program(at.what).effects.clone();
        let p = at.controller;
        loop {
            // The list the cursor is in: the program's, or a "may"'s
            // inside it.
            let (k, outer) = at.next.split_last().expect("a cursor");
            let mut list: &[Effect] = &program;
            for j in outer {
                list = list[*j]
                    .inner()
                    .expect("a cursor enters only what holds instructions");
            }
            let Some(e) = list.get(*k).cloned() else {
                // The end of a "may" goes on after it; of the program,
                // the spell or ability is done.
                if at.next.len() == 1 {
                    break;
                }
                at.next.pop();
                *at.next.last_mut().expect("a cursor") += 1;
                continue;
            };
            let here = at.clone();
            *at.next.last_mut().expect("a cursor") += 1;
            let resume = at.clone();
            // CR 608.2b: an instruction naming an illegal target does
            // nothing to it.
            let defending = at
                .object
                .and_then(|o| self.combat.as_ref()?.attackers.get(&o).copied());
            let who = |w: Who| match w {
                Who::You => Some(p),
                Who::Target(s) => match at.targets[s] {
                    Some(Target::Player(q)) => Some(q),
                    _ => None,
                },
                Who::Defending => defending,
                Who::ControllerOf(o) => self.now_or_last(&at, o).map(|c| c.controller),
                Who::OwnerOfSource => Some(self.owner(at.what.card())),
                Who::EventPlayer => at.player,
                // CR 702.174e: one who left the game draws nothing (CR
                // 800.4a).
                Who::Gifted => match at.what {
                    Instructions::Spell { gift, .. } => gift.filter(|q| !self.player(*q).left),
                    _ => None,
                },
                Who::SpellController(s) => match at.targets[s] {
                    Some(Target::Spell(c)) => self.stack.iter().find_map(|o| match o {
                        StackObject::Spell {
                            card, controller, ..
                        } if *card == c => Some(*controller),
                        _ => None,
                    }),
                    _ => None,
                },
            };
            match e {
                // CR 702.62a: "if this card is suspended"; the last
                // counter removed triggers its other ability.
                Effect::RemoveTimeCounter => {
                    let card = at.what.card();
                    if let Some(k) = self.suspended.get(&card).copied() {
                        if k <= 1 {
                            self.suspended.remove(&card);
                            self.pending.push_back(Pending {
                                source: card,
                                object: None,
                                ability: TriggerOf::Suspend(true),
                                controller: p,
                                triggering: None,
                                amount: None,
                                player: None,
                                ordered: false,
                                exiled: None,
                            });
                        } else {
                            self.suspended.insert(card, k - 1);
                        }
                    }
                }
                // CR 608.2g: a spell cast while another resolves, which
                // this engine doesn't do yet.
                Effect::CastWithoutPaying(_) => {
                    self.halted = Some(Rejected::Refused {
                        card: self
                            .face_name(at.what.card())
                            .unwrap_or("a spell")
                            .to_string(),
                        refusal: Unrunnable::new(
                            "CastWithoutPaying",
                            "casts a card while its instruction resolves (CR 608.2g)",
                        ),
                    });
                    return;
                }
                // CR 702.40a: a copy for each spell cast before it this
                // turn; with none, nothing.
                Effect::Storm => match at.amount {
                    Some(0) => {}
                    copies => {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a spell")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "Storm",
                                match copies {
                                    Some(_) => "copies the spell for each spell cast before it this turn (CR 707.10)",
                                    None => "copies the spell for each spell cast before it this turn, which weren't counted",
                                },
                            ),
                        });
                        return;
                    }
                },
                // CR 707.10: a copy of a spell on the stack, which this
                // engine doesn't make yet.
                Effect::CopySelf => {
                    self.halted = Some(Rejected::Refused {
                        card: self
                            .face_name(at.what.card())
                            .unwrap_or("a spell")
                            .to_string(),
                        refusal: Unrunnable::new(
                            "CopySelf",
                            "copies the spell as it resolves (CR 707.10)",
                        ),
                    });
                    return;
                }
                // CR 702.35a, 608.2g: cast by its madness cost, from
                // exile, as the trigger resolves; the ability is done.
                Effect::CastMadness => {
                    let card = at.what.card();
                    // CR 601.2c: one with no legal target can't be cast,
                    // and goes to the graveyard.
                    let targetable = self.known(card).is_some_and(|k| {
                        k.runs
                            .as_ref()
                            .is_ok_and(|r| self.spell_targetable(r, p, k.printed.as_ref()))
                    });
                    // CR 601.2h, 118.9d: nor one whose total cost beyond
                    // mana, its additional cost added, can't be paid.
                    let payable = self
                        .known(card)
                        .and_then(|k| k.runs.as_ref().ok())
                        .is_some_and(|r| {
                            r.alternatives
                                .values()
                                .filter(|a| a.from == lower::CastFrom::Madness)
                                .all(|a| {
                                    let total = match &r.additional {
                                        Some(more) => a.other.and(more).expect(
                                            "an alternative its additional cost clashes with \
                                             is dormant",
                                        ),
                                        None => a.other.clone(),
                                    };
                                    self.other_payable(p, card, &total)
                                })
                        });
                    if self.madness.contains(&card)
                        && self.exile.contains(&card)
                        && targetable
                        && payable
                    {
                        let Some((n, _)) = self
                            .runs_of(card)
                            .alternatives
                            .iter()
                            .find(|(_, a)| a.from == lower::CastFrom::Madness)
                        else {
                            unreachable!("only a card with madness has its trigger")
                        };
                        let n = *n;
                        // Left in `madness`, which only a live trigger
                        // reads, so a cast taken back (`Payment::Cancel`)
                        // finds the card madness's still.
                        match self.cast(p, card, Via::Alternative(n), Side::Front) {
                            Ok(()) => self.cast_resolving = Some(card),
                            Err(r) => self.halted = Some(r),
                        }
                        return;
                    }
                }
                // CR 702.35a: not cast, the card still in exile goes to its
                // owner's graveyard.
                Effect::MadnessToGraveyard => {
                    let card = at.what.card();
                    if self.madness.remove(&card).is_some() && self.exile.contains(&card) {
                        self.exile.keep(|c| *c != card);
                        let owner = self.owner(card);
                        self.put_into_graveyard(owner, card, Left::Elsewhere);
                    }
                }
                // CR 608.2g: a card of the hand cast as it resolves, asked
                // with an empty hand too, so a line casting one there is
                // the hand's divergence.
                Effect::CastFromHand { max } => {
                    let max = self.amount(&at, max);
                    self.waiting = Waiting::CastFromHand {
                        player: p,
                        max,
                        resume,
                    };
                    return;
                }
                // CR 702.62a, 702.62d: "if it's exiled", cast from exile
                // without paying its mana cost; the ability is done.
                Effect::CastSuspended => {
                    let card = at.what.card();
                    if self.exile.contains(&card)
                        && self.cast(p, card, Via::Suspend, Side::Front).is_ok()
                    {
                        return;
                    }
                }
                Effect::Search {
                    who: w,
                    filter,
                    into,
                    enters,
                    reveals,
                } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::Search {
                        player: q,
                        filter,
                        enters,
                        reveals,
                        into,
                        resume,
                    };
                    return;
                }
                // CR 110.2a: under the control of the player putting it
                // there. Followed again once it has entered, when it is no
                // longer in the graveyard.
                Effect::FromGraveyardToBattlefield { slot, tapped } => {
                    if let Some(Target::Card(c)) = at.targets[slot] {
                        // CR 101.2: a card still in its graveyard that a
                        // lock says can't enter stays there, whatever else
                        // its entering would ask; the rest of the
                        // instructions are still followed.
                        let in_graveyard = self.player(self.owner(c)).graveyard.contains(&c);
                        if in_graveyard {
                            match self.cant_enter_from_graveyard(c) {
                                Ok(false) => {}
                                Ok(true) => {
                                    self.entered();
                                    continue;
                                }
                                Err(r) => {
                                    self.halted = Some(r);
                                    return;
                                }
                            }
                        }
                        // CR 303.4f: an Aura put onto the battlefield is
                        // attached to what its controller chooses, which
                        // isn't asked here.
                        if self
                            .runs_of(c)
                            .lowered
                            .chars
                            .subtypes
                            .contains(&Subtype::Other("Aura".into()))
                        {
                            self.halted = Some(Rejected::Refused {
                                card: self.card(c).expect("a target is known").name.clone(),
                                refusal: Unrunnable::new(
                                    "FromGraveyardToBattlefield of an Aura",
                                    "an Aura put onto the battlefield from a graveyard is \
                                     attached as it enters, which the game can't ask yet",
                                ),
                            });
                            return;
                        }
                        let owner = self.owner(c);
                        // Diregraf Colossus's count is of the zones as they
                        // were just before it moved (CR 614.1c), itself
                        // among them when it leaves the graveyard it counts,
                        // and that graveyard has lost it by the time it is
                        // counted.
                        if owner == p
                            && self
                                .runs_of(c)
                                .enters
                                .values()
                                .any(|e| matches!(e, Enters::WithCountersPerCard { .. }))
                        {
                            self.halted = Some(Rejected::Refused {
                                card: self.card(c).expect("a target is known").name.clone(),
                                refusal: Unrunnable::new(
                                    "FromGraveyardToBattlefield of a card counting its own graveyard",
                                    "it enters with counters for each card in the graveyard it \
                                     leaves, itself among them, which the game counts only after \
                                     it has left",
                                ),
                            });
                            return;
                        }
                        let graveyard = &mut self.players[owner.0 as usize].graveyard;
                        if graveyard.contains(&c) {
                            graveyard.keep(|x| *x != c);
                            self.entering.get_or_insert_with(Vec::new);
                            self.enter(c, p, tapped, Then::Resume(here));
                            return;
                        }
                    }
                    self.entered();
                }
                // One card at a time, each entering as it would alone;
                // what has moved is no longer in the library.
                Effect::ToBattlefield {
                    cards,
                    tapped,
                    who: w,
                    counters,
                } => {
                    let Some(q) = who(w) else { continue };
                    if let Some(c) = self.still_in_library(&at, cards).first().copied() {
                        // CR 303.4f: an Aura found ("a Rebel permanent
                        // card") is attached as it enters, to what its
                        // controller chooses, which isn't asked here.
                        if self
                            .runs_of(c)
                            .lowered
                            .chars
                            .subtypes
                            .contains(&Subtype::Other("Aura".into()))
                        {
                            self.halted = Some(Rejected::Refused {
                                card: self.card(c).expect("a card found is known").name.clone(),
                                refusal: Unrunnable::new(
                                    "ToBattlefield of an Aura",
                                    "an Aura put onto the battlefield from a library is \
                                     attached as it enters, which the game can't ask yet",
                                ),
                            });
                            return;
                        }
                        let owner = self.owner(c);
                        // CR 122.6: entering with counters, put on as it
                        // arrives. A choice as it enters would be asked
                        // without them, so one is refused.
                        if let Some(extra) = counters {
                            let how = self.entering(c, q);
                            let copies = self.as_copy(c, q).is_some_and(|(_, of)| !of.is_empty());
                            // CR 119.4: life it can't pay is no choice.
                            let pays = how
                                .pays
                                .is_some_and(|life| self.player(q).life >= life as i32);
                            if copies
                                || self.chooses_as_enters(c, q)
                                || pays
                                || how.discard.is_some()
                                || how.reveals.is_some()
                            {
                                self.halted = Some(Rejected::Refused {
                                    card: self.card(c).expect("a card found is known").name.clone(),
                                    refusal: Unrunnable::new(
                                        "ToBattlefield with counters of a card choosing as it enters",
                                        "puts a card onto the battlefield with counters that asks \
                                         a choice as it enters, which the game can't ask with them yet",
                                    ),
                                });
                                return;
                            }
                            self.players[owner.0 as usize].library.keep(|x| *x != c);
                            self.entering.get_or_insert_with(Vec::new);
                            // An unaffordable life payment enters it tapped
                            // (CR 119.4), as `enter_as_itself` does.
                            let tapped = tapped || how.tapped || how.pays.is_some();
                            self.arrive_with(c, q, tapped, None, None, Some(extra));
                            self.proceed(Then::Resume(here));
                            return;
                        }
                        self.players[owner.0 as usize].library.keep(|x| *x != c);
                        self.entering.get_or_insert_with(Vec::new);
                        self.enter(c, q, tapped, Then::Resume(here));
                        return;
                    }
                    self.entered();
                }
                // CR 110.2a: under the control of the player who put it,
                // its owner, whose hand it was in.
                Effect::HandsToBattlefield { cards, tapped } => {
                    if let Some(c) = self
                        .still_found(&at, cards, lower::FoundIn::Hand)
                        .first()
                        .copied()
                    {
                        let owner = self.owner(c);
                        self.players[owner.0 as usize].hand.keep(|x| *x != c);
                        self.entering.get_or_insert_with(Vec::new);
                        self.enter(c, owner, tapped, Then::Resume(here));
                        return;
                    }
                    self.entered();
                }
                // CR 701.24a, 701.24d: the graveyard's cards put into the library
                // and the library shuffled, the cards new objects there
                // (CR 400.7).
                Effect::ShuffleGraveyardIntoLibrary(w) => {
                    let Some(q) = who(w) else { continue };
                    // CR 903.9b: its owner may put a commander there into
                    // the command zone instead, a choice the engine doesn't
                    // offer.
                    if self.players[q.0 as usize]
                        .graveyard
                        .iter()
                        .any(|c| self.cards[c.0 as usize].commander)
                    {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a commander put into a library",
                                    "puts a commander into a library, which its owner may replace",
                                ),
                            });
                        continue;
                    }
                    let gone = std::mem::take(&mut self.players[q.0 as usize].graveyard);
                    for c in &gone {
                        self.graveyard_stamps.remove(c);
                    }
                    let mut library = std::mem::take(&mut self.players[q.0 as usize].library);
                    library.append(gone);
                    self.rng.shuffle(&mut library);
                    self.players[q.0 as usize].library = library;
                    self.shuffled += 1;
                }
                // CR 701.24a, 701.24c: shuffled even if none of the cards
                // is still there; CR 608.2b: one gone is left alone.
                Effect::ShuffleTargetsIntoLibrary { who: w, slots } => {
                    let Some(q) = who(w) else { continue };
                    let cards: Vec<CardId> = slots
                        .iter()
                        .filter_map(|s| match at.targets[*s] {
                            Some(Target::Card(c)) => Some(c),
                            // An empty "up to" slot, or a target illegal
                            // now, is no card to move (CR 608.2b).
                            _ => None,
                        })
                        .filter(|c| self.player(q).graveyard.contains(c))
                        .collect();
                    // CR 903.9b: its owner may put a commander there into
                    // the command zone instead, a choice the engine doesn't
                    // offer.
                    if cards.iter().any(|c| self.cards[c.0 as usize].commander) {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a commander put into a library",
                                    "puts a commander into a library, which its owner may replace",
                                ),
                            });
                        continue;
                    }
                    let player = &mut self.players[q.0 as usize];
                    player.graveyard.keep(|c| !cards.contains(c));
                    for c in &cards {
                        self.graveyard_stamps.remove(c);
                    }
                    let mut library = std::mem::take(&mut self.players[q.0 as usize].library);
                    library.append(cards.into_iter().collect());
                    self.rng.shuffle(&mut library);
                    self.players[q.0 as usize].library = library;
                    self.shuffled += 1;
                }
                // CR 701.24a.
                Effect::Shuffle(w) => {
                    let Some(q) = who(w) else { continue };
                    let mut library = std::mem::take(&mut self.players[q.0 as usize].library);
                    self.rng.shuffle(&mut library);
                    self.players[q.0 as usize].library = library;
                    self.shuffled += 1;
                }
                Effect::Draw { who: w, n } => {
                    if let Some(q) = who(w) {
                        for _ in 0..self.amount(&at, n) {
                            self.draw(q);
                        }
                    }
                }
                // CR 701.17a, 701.17b: from the top, as many as there are.
                // A card the engine doesn't know stays hidden in the
                // graveyard until a line names it.
                Effect::Mill { who: w, n } => {
                    let Some(q) = who(w) else { continue };
                    let n = self.amount(&at, n) as usize;
                    let cards: Vec<CardId> =
                        self.player(q).library.iter().take(n).copied().collect();
                    for c in cards {
                        self.players[q.0 as usize].library.keep(|x| *x != c);
                        // CR 400.3: its owner's graveyard.
                        let owner = self.owner(c);
                        self.put_into_graveyard(owner, c, Left::Library);
                        self.milled.push_back(c);
                        self.milled_now.push_back(c);
                    }
                }
                Effect::Discard {
                    who: w,
                    n,
                    into,
                    random,
                } => {
                    let Some(q) = who(w) else { continue };
                    let count = (n as usize).min(self.player(q).hand.len());
                    if count > 0 {
                        self.waiting = Waiting::Discard {
                            player: q,
                            count,
                            random,
                            then: Some((resume, into)),
                        };
                        return;
                    }
                }
                Effect::ExileGraveyard { who: w, into } => {
                    let Some(q) = who(w) else { continue };
                    let cards = std::mem::take(&mut self.players[q.0 as usize].graveyard);
                    at.found.insert(into, cards.iter().copied().collect());
                    let linked = (!matches!(at.what, Instructions::Spell { .. }))
                        .then_some(at.object)
                        .flatten();
                    for c in cards {
                        self.put_in_exile(c);
                        // CR 607.2a: linked to the permanent whose ability
                        // exiled it.
                        if let Some(source) = linked {
                            self.exiled_with.insert(c, source);
                        }
                    }
                }
                Effect::ExileFromHand(whose) => {
                    // CR 101.4: in APNAP order; one with no card in hand
                    // has nothing to choose (CR 101.3).
                    let n = self.players.len();
                    let choosers: Vec<PlayerId> = (0..n)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % n) as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left && !self.player(*q).hand.is_empty())
                        .collect();
                    if !choosers.is_empty() {
                        self.waiting = Waiting::ExileFromHand {
                            choosers,
                            chosen: Vec::new(),
                            resume,
                        };
                        return;
                    }
                }
                // CR 608.2d, 609.3: with nothing tapped to untap, no choice.
                Effect::UntapUpTo { n, on } => {
                    if n > 0 && !self.untappable(&at, &on).is_empty() {
                        self.waiting = Waiting::UntapUpTo {
                            player: p,
                            n,
                            on,
                            resume,
                        };
                        return;
                    }
                }
                Effect::RevealChoose {
                    who: w,
                    filter,
                    may,
                    then,
                } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::ChooseFromHand {
                        chooser: p,
                        whose: q,
                        filter,
                        may,
                        then,
                        resume,
                    };
                    return;
                }
                // CR 119.3.
                Effect::LoseLife { who: w, n } => {
                    let n = self.amount(&at, n);
                    if let Some(q) = who(w) {
                        self.lose_life(q, n);
                    }
                }
                Effect::EachLosesLife { whose, n } => {
                    let n = self.amount(&at, n);
                    let losing: Vec<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left)
                        .collect();
                    for q in losing {
                        self.lose_life(q, n);
                    }
                }
                Effect::GainLife { who: w, n } => {
                    let n = self.amount(&at, n);
                    if let Some(q) = who(w) {
                        self.gain_life(q, n);
                    }
                }
                // CR 119.5: the difference gained or lost, so what
                // replaces a gain applies (CR 614.1a).
                Effect::LifeTotalBecomes { who: w, n } => {
                    if let Some(q) = who(w) {
                        let now = i64::from(self.player(q).life);
                        let to = i64::from(n);
                        if to > now {
                            self.gain_life(q, (to - now) as u32);
                        } else {
                            self.lose_life(q, (now - to) as u32);
                        }
                    }
                }
                // CR 119.5, 608.2h: each counted once, first, then each
                // the difference gained or lost.
                Effect::EachLifeTotalBecomes(n) => {
                    let totals: Vec<(PlayerId, u32)> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| !self.player(*q).left)
                        .map(|q| {
                            let them = Resuming {
                                player: Some(q),
                                ..at.clone()
                            };
                            (q, self.amount(&them, n.clone()))
                        })
                        .collect();
                    for (q, to) in totals {
                        let now = i64::from(self.player(q).life);
                        let to = i64::from(to);
                        if to > now {
                            self.gain_life(q, (to - now) as u32);
                        } else {
                            self.lose_life(q, (now - to) as u32);
                        }
                    }
                }
                // CR 702.12b.
                Effect::Destroy(on) => {
                    let os = self.objects_on(&at, &on);
                    self.destroy(&os);
                }
                Effect::Exile { on, into } => {
                    let mut exiled = Vec::new();
                    // A card in a graveyard, which isn't an object the
                    // battlefield knows.
                    if let lower::On::One(Obj::Target(s)) = on {
                        if let Some(Target::Card(c)) = at.targets[s] {
                            for player in &mut self.players {
                                player.graveyard.keep(|g| *g != c);
                            }
                            self.put_in_exile(c);
                            exiled.push(c);
                        }
                    }
                    if let Some(into) = into {
                        at.found.insert(
                            into,
                            exiled
                                .iter()
                                .copied()
                                .filter(|c| self.exile.contains(c))
                                .collect(),
                        );
                    }
                    for o in self.objects_on(&at, &on) {
                        if let Some(perm) = self.permanents.get(&o) {
                            let card = perm.card;
                            self.leave_battlefield(o, Zone::Exile);
                            exiled.push(card);
                        }
                    }
                    // CR 607.2a: what an ability of a permanent's exiles
                    // is linked to that permanent, for an ability of its
                    // that reads "exiled with".
                    if let (Some(source), false) =
                        (at.object, matches!(at.what, Instructions::Spell { .. }))
                    {
                        for c in exiled {
                            if self.exile.contains(&c) {
                                self.exiled_with.insert(c, source);
                            }
                        }
                    }
                }
                // CR 610.3a–b: once its source has left, the event it
                // waits for has happened, and nothing moves.
                Effect::ExileUntilLeaves(on) => {
                    let Some(source) = at.object else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a spell")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "ExileUntilLeaves with no source",
                                "exiles until its source leaves the battlefield, and the \
                                 instruction has no source there",
                            ),
                        });
                        return;
                    };
                    if !self.permanents.contains_key(&source) {
                        continue;
                    }
                    for o in self.objects_on(&at, &on) {
                        if let Some(perm) = self.permanents.get(&o) {
                            let card = perm.card;
                            self.leave_battlefield(o, Zone::Exile);
                            if self.exile.contains(&card) {
                                self.exiled_with.insert(card, source);
                                self.exiled_until
                                    .insert(card, (source, ExiledFrom::Battlefield));
                            }
                        }
                    }
                }
                // CR 701.3a–b: an Equipment moves onto a creature it could
                // equip, never itself or as a creature (CR 301.5c), nor
                // onto one with protection from it (CR 702.16d); onto
                // anything else, or what it is already on, it doesn't move.
                Effect::Attach { what, to } => {
                    let (Some(what), Some(to)) = (self.named(&at, what), self.named(&at, to))
                    else {
                        continue;
                    };
                    let all = self.characteristics();
                    let (Some(w), Some(t)) = (all.get(&what), all.get(&to)) else {
                        continue;
                    };
                    let equips = w.subtypes.contains(&Subtype::Other("Equipment".into()))
                        && !w.is(CardType::Creature)
                        && t.is(CardType::Creature)
                        && !t.protected_from(w);
                    if equips
                        && what != to
                        && self.battlefield.objects[&what].attached_to != Some(to)
                    {
                        self.battlefield.attach(what, to);
                    }
                }
                Effect::Tap(ref on) | Effect::Untap(ref on) => {
                    let tapped = matches!(e, Effect::Tap(_));
                    for o in self.objects_on(&at, on) {
                        if tapped {
                            self.tap(o);
                        } else {
                            self.untap(o);
                        }
                    }
                }
                // CR 608.2b: a target that has left the graveyard is
                // illegal, and the card isn't moved.
                Effect::FromGraveyardToHand(slot) => {
                    if let Some(Target::Card(c)) = at.targets[slot] {
                        let owner = self.owner(c);
                        let player = &mut self.players[owner.0 as usize];
                        if player.graveyard.contains(&c) {
                            player.graveyard.keep(|x| *x != c);
                            player.hand.push_back(c);
                            self.returned += 1;
                        }
                    }
                }
                // CR 400.7: a source that has left the battlefield is
                // no longer the permanent that would have become prepared.
                Effect::BecomesPrepared => {
                    let Some(o) = at.object else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a card")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "BecomesPrepared of no permanent",
                                "says its source becomes prepared where it has no permanent \
                                 as its source",
                            ),
                        });
                        return;
                    };
                    if self.permanents.contains_key(&o) {
                        self.prepare(o);
                    }
                }
                Effect::SelfFromGraveyardToHand => {
                    let card = at.what.card();
                    let owner = self.owner(card);
                    let player = &mut self.players[owner.0 as usize];
                    if player.graveyard.contains(&card) {
                        player.graveyard.keep(|c| *c != card);
                        player.hand.push_back(card);
                    }
                }
                // CR 508.4, 508.4d, 802.2: its owner puts it onto the
                // battlefield attacking a defending player, each of the
                // attacking player's opponents still in the game, and it
                // is unblocked. Which of several it attacks is its
                // owner's choice, which the game doesn't ask yet.
                Effect::SelfFromExileAttacking => {
                    let card = at.what.card();
                    if !self.exile.contains(&card) {
                        continue;
                    }
                    let owner = self.owner(card);
                    let defending: BTreeSet<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| *q != self.active && !self.player(*q).left)
                        .collect();
                    let how = self.entering(card, owner);
                    let tapped = how.tapped;
                    let chooses = defending.len() > 1
                        || how.chooses()
                        || self.chooses_as_enters(card, owner)
                        || self.as_copy(card, owner).is_some();
                    if chooses {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .card(card)
                                .expect("a card in exile is known")
                                .name
                                .clone(),
                            refusal: Unrunnable::new(
                                "SelfFromExileAttacking with a choice as it enters",
                                "puts a card from exile onto the battlefield attacking, and \
                                 which defending player it attacks or how it enters is a \
                                 choice the game can't stop for there",
                            ),
                        });
                        return;
                    }
                    self.exile.keep(|c| *c != card);
                    self.exiled_with.remove(&card);
                    self.entering.get_or_insert_with(Vec::new);
                    self.arrive(card, owner, tapped);
                    if let Some(q) = defending.first() {
                        let id = *self
                            .entering
                            .as_ref()
                            .and_then(|b| b.last())
                            .expect("it just entered");
                        self.enter_attacking(id, owner, *q);
                    }
                    self.entered();
                }
                // CR 400.7e: the trigger finds the card its source became
                // in the graveyard, and none it became later. It enters
                // under its owner's control (CR 702.93a) with the counter
                // on it as it enters (CR 122.6), and what it is now applying
                // as it enters too, before anything looks at it entering
                // (CR 611.2e).
                Effect::ReturnDied { counter, ops } => {
                    let card = at.what.card();
                    let owner = self.owner(card);
                    let still = self.died_card_still(&at);
                    // CR 101.2: a card a lock says can't enter stays.
                    let locked = match still.then(|| self.cant_enter_from_graveyard(card)) {
                        Some(Err(r)) => {
                            self.halted = Some(r);
                            return;
                        }
                        Some(Ok(locked)) => locked,
                        None => false,
                    };
                    if still && !locked {
                        let how = self.entering(card, owner);
                        let tapped = how.tapped;
                        let copies = self
                            .as_copy(card, owner)
                            .is_some_and(|(_, of)| !of.is_empty());
                        let refuse = |node: &str, why: &str| Rejected::Refused {
                            card: self
                                .card(card)
                                .expect("a card in a graveyard is known")
                                .name
                                .clone(),
                            refusal: Unrunnable::new(node.to_string(), why.to_string()),
                        };
                        if copies || how.chooses() || self.chooses_as_enters(card, owner) {
                            self.halted = Some(refuse(
                                "ReturnDied of a card with a choice as it enters",
                                "returns a card that has a choice to make as it enters, which \
                                 the game can't carry what it returns with through yet",
                            ));
                            return;
                        }
                        // CR 205.1a: a subtype of no set the engine knows may
                        // be of a card type the return sets it to lose, and an
                        // Aura's is a choice of what it enchants (CR 303.4f).
                        if self
                            .runs_of(card)
                            .lowered
                            .chars
                            .subtypes
                            .iter()
                            .any(|s| matches!(s, Subtype::Other(_)))
                        {
                            self.halted = Some(refuse(
                                "ReturnDied of a card with a subtype of no set",
                                "returns a card with a subtype the game knows no set of, which \
                                 may be an Aura's or go with a card type it loses",
                            ));
                            return;
                        }
                        self.players[owner.0 as usize]
                            .graveyard
                            .keep(|c| *c != card);
                        let outer = self.entering.is_some();
                        let before = self.entering.get_or_insert_with(Vec::new).len();
                        self.arrive_with(card, owner, tapped, None, None, counter.map(|c| (c, 1)));
                        let arrived = self.entering.as_ref().and_then(|b| b.get(before)).copied();
                        if let (Some(id), false) = (arrived, ops.is_empty()) {
                            self.battlefield.resolve([id], ops);
                        }
                        if !outer {
                            self.entered();
                        }
                    }
                }
                // A commander may go to the command zone instead (CR
                // 903.9b), a choice the engine doesn't ask: refused, as
                // for a library.
                Effect::ToOwnersHand(on) => {
                    for o in self.objects_on(&at, &on) {
                        let Some(perm) = self.permanents.get(&o) else {
                            continue;
                        };
                        if self.cards[perm.card.0 as usize].commander {
                            self.unknowable.borrow_mut().get_or_insert_with(|| {
                                Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a commander put into a hand",
                                        "puts a commander into its owner's hand, which its owner may replace",
                                    ),
                                }
                            });
                            continue;
                        }
                        self.leave_battlefield(o, Zone::Hand);
                    }
                }
                // CR 400.3: its owner's library, whoever controls it. A
                // commander may go to the command zone instead (CR
                // 903.9b), a choice the engine doesn't ask: refused.
                Effect::ToOwnersLibrary(on, end) => {
                    for o in self.objects_on(&at, &on) {
                        let Some(perm) = self.permanents.get(&o) else {
                            continue;
                        };
                        if self.cards[perm.card.0 as usize].commander {
                            self.unknowable.borrow_mut().get_or_insert_with(|| {
                                Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a commander put into a library",
                                        "puts a commander into a library, which its owner may replace",
                                    ),
                                }
                            });
                            continue;
                        }
                        self.leave_battlefield(o, Zone::Library(end));
                    }
                }
                // CR 701.21a: only a permanent its controller controls.
                // One instruction's sacrifices are one event (CR 603.2c):
                // "sacrifice them" of the tokens one instruction made.
                Effect::Sacrifice(on) => {
                    let chars = self.characteristics();
                    let began = self.begin_together();
                    for o in self.objects_on(&at, &on) {
                        if chars[&o].controller == p {
                            self.put_in_graveyard(o);
                        }
                    }
                    self.end_together(began);
                }
                // CR 701.21a: the player sacrifices their own.
                Effect::SacrificeChosen { who: w, n, filter } => {
                    let Some(q) = who(w) else {
                        // CR 508.5: the player it attacked, even once
                        // removed from combat, which the engine doesn't
                        // remember.
                        self.unknowable.borrow_mut().get_or_insert_with(|| {
                            Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a sacrifice by no player",
                                "names a player to sacrifice the engine can't find: a target gone, \
                                 or the defending player of a creature no longer attacking",
                            ),
                        }
                        });
                        continue;
                    };
                    // Asked even when every one of them goes, as many
                    // as they can (CR 101.3), so who chose is the player's.
                    let legal = self.sacrificable(q, &filter);
                    let count = self.amount(&at, n).min(legal.len() as u32);
                    if count == 0 {
                        continue;
                    }
                    self.waiting = Waiting::Sacrifice {
                        player: q,
                        spell: at.what.card(),
                        count,
                        filter,
                        then: AfterSacrifice::Resolving(resume),
                    };
                    return;
                }
                // CR 608.2d: its controller chooses as it resolves, as
                // many as they control (CR 609.3).
                Effect::ReturnChosen { n, filter } => {
                    let legal = self.sacrificable(p, &filter);
                    let count = self.amount(&at, n).min(legal.len() as u32);
                    if count == 0 {
                        continue;
                    }
                    self.waiting = Waiting::ReturnToHand {
                        player: p,
                        spell: at.what.card(),
                        returned: lower::Returned::Permanents(count, filter),
                        then: AfterReturn::Resolving(resume),
                    };
                    return;
                }
                // CR 111.2: its creator owns and controls it.
                Effect::Create {
                    who: w,
                    n,
                    token,
                    size,
                    tapped,
                    attacking,
                } => {
                    // CR 608.2b: a target player who is no longer a legal
                    // target creates nothing.
                    let Some(p) = who(w) else {
                        continue;
                    };
                    self.entering.get_or_insert_with(Vec::new);
                    let n = self.amount(&at, n);
                    let mut token = token;
                    if let Some(size) = size {
                        let k = i32::try_from(self.amount(&at, size))
                            .expect("a token's size within i32");
                        token.pt = Some(model::pt(k, k));
                    }
                    let defenders: Vec<Option<PlayerId>> = if attacking {
                        (0..self.players.len())
                            .map(|q| PlayerId(q as u8))
                            .filter(|q| *q != p && !self.player(*q).left)
                            .map(Some)
                            .collect()
                    } else {
                        vec![None]
                    };
                    for defender in defenders {
                        for _ in 0..n {
                            self.cards.push_back(CardEntry {
                                owner: p,
                                commander: false,
                                made: Made::Token,
                                face: Face::of((*token).clone()),
                                copy: None,
                            });
                            let card = CardId(self.cards.len() as u32 - 1);
                            self.arrive(card, p, tapped);
                            self.created += 1;
                            if let Some(q) = defender {
                                let id = *self
                                    .entering
                                    .as_ref()
                                    .and_then(|b| b.last())
                                    .expect("it just entered");
                                self.enter_attacking(id, p, q);
                            }
                        }
                    }
                    self.entered();
                }
                Effect::CreateCopyOfCard(except) => {
                    self.create_copy_of_card(&at, &except);
                    if self.halted.is_some() {
                        return;
                    }
                }
                // CR 111.1, 707.2: each token has the copiable values of
                // the object as it is now; one gone is no copy (CR 111.12).
                Effect::CreateCopy {
                    n,
                    of,
                    tapped,
                    into,
                } => {
                    let n = self.amount(&at, n);
                    let Some(of) = self.object(&at, of).filter(|_| n > 0) else {
                        continue;
                    };
                    let card = self.permanents[&of].card;
                    // CR 707.2, 708.2a: a face-down permanent's copiable
                    // values are the face-down 2/2's, which no token here
                    // is made of.
                    let Some(copied) = self.copiable(of) else {
                        self.halted = Some(Rejected::Refused {
                            card: self.face_name(at.what.card()).unwrap_or("a spell").to_string(),
                            refusal: Unrunnable::new(
                                "a token copy of a face-down permanent",
                                "the game can't make a token of a face-down permanent's values (CR 708.2a)",
                            ),
                        });
                        return;
                    };
                    // CR 707.8a: a token copy of a double-faced permanent
                    // has both faces, which a token here can't; CR 722.2b:
                    // nor a preparation card's prepare spell.
                    let entry = &self.cards[card.0 as usize];
                    if entry.copy.is_none() {
                        let refusal = match &entry.face {
                            Face::Two(two, _) if two.layout == TwoFaced::Prepare => {
                                Some(Unrunnable::new(
                                    "a token copy of a preparation card",
                                    "the game can't make a token with a prepare spell (CR 722.2b)",
                                ))
                            }
                            Face::Two(..) => Some(Unrunnable::new(
                                "a token copy of a double-faced permanent",
                                "the game can't make a double-faced token (CR 707.8a)",
                            )),
                            _ => None,
                        };
                        if let Some(refusal) = refusal {
                            self.halted = Some(Rejected::Refused {
                                card: copied.text.name.clone(),
                                refusal,
                            });
                            return;
                        }
                    }
                    self.entering.get_or_insert_with(Vec::new);
                    let mut made = Vec::new();
                    for _ in 0..n {
                        self.cards.push_back(CardEntry {
                            owner: p,
                            commander: false,
                            made: Made::Token,
                            face: Face::One(Arc::clone(&copied)),
                            copy: None,
                        });
                        let card = CardId(self.cards.len() as u32 - 1);
                        self.arrive(card, p, tapped);
                        self.created += 1;
                        made.push(
                            *self
                                .entering
                                .as_ref()
                                .and_then(|b| b.last())
                                .expect("it just entered"),
                        );
                    }
                    self.entered();
                    at.objects.insert(into, made);
                }
                // CR 701.6a: a countered spell goes to its owner's
                // graveyard; an ability only leaves the stack.
                // CR 701.6a, 614.1a: Memory Lapse's card put elsewhere
                // than the graveyard it would go to.
                Effect::CounterInstead { slot, to } => {
                    if let Some(Target::Spell(c)) = at.targets[slot] {
                        // CR 903.9b: a commander put into a hand or library
                        // its owner may put into the command zone instead,
                        // a choice the game doesn't ask.
                        let into_hand_or_library = matches!(
                            to,
                            lower::Countered::LibraryTop | lower::Countered::OwnersHand
                        );
                        if into_hand_or_library && self.cards[c.0 as usize].commander {
                            self.unknowable
                                .borrow_mut()
                                .get_or_insert_with(|| Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a commander countered into a hand or library",
                                        "puts a countered commander into its owner's hand or \
                                         library, which its owner may replace",
                                    ),
                                });
                            continue;
                        }
                        if let Some(via) = self.counter_spell(c, at.what.card()) {
                            self.off_the_stack_to(c, via, None, Some(to));
                        }
                    }
                }
                Effect::Counter(slot) => match at.targets[slot] {
                    Some(Target::Spell(c)) => {
                        if let Some(via) = self.counter_spell(c, at.what.card()) {
                            self.off_the_stack(c, via, None);
                        }
                    }
                    Some(Target::Ability(n)) => {
                        let on_stack = self.stack.iter().position(|x| {
                            matches!(x, StackObject::Ability { seq, .. }
                                | StackObject::Trigger { seq, .. } if *seq == n)
                        });
                        if let Some(k) = on_stack {
                            self.stack.remove(k);
                        }
                    }
                    _ => {}
                },
                // CR 601.2d, 120.3: each target dealt its share at once, a
                // target illegal now none (CR 608.2b).
                Effect::DamageDivided { slots, .. } => {
                    let shares = match at.what {
                        Instructions::Spell { card, .. } => self.divided.get(&card).cloned(),
                        _ => None,
                    };
                    let Some(shares) = shares else {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "damage divided with no division announced",
                                    "divides damage as it wasn't cast, or inside another \
                                     instruction, where the game announces no division",
                                ),
                            });
                        continue;
                    };
                    let hits: Vec<(Target, u32)> = slots
                        .iter()
                        .zip(shares)
                        .filter_map(|(s, k)| match at.targets[*s] {
                            Some(t @ (Target::Object(_) | Target::Player(_))) => Some((t, k)),
                            // zero: a target illegal now, or none chosen, is dealt none (CR 608.2b).
                            None | Some(Target::Nothing) => None,
                            // Its slots are permanents' or any target's (`lower`, CR
                            // 115.4), never these.
                            Some(t @ (Target::Spell(_) | Target::Ability(_) | Target::Card(_))) => {
                                unreachable!(
                                    "damage divided among permanents and players, not {t:?}"
                                )
                            }
                        })
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damage_triggers(hit, by, false, at.controller);
                }
                Effect::Damage {
                    to: DamageTo::Each(f),
                    n,
                } => {
                    let n = self.amount(&at, n);
                    let hits: Vec<(Target, u32)> = self
                        .objects_on(&at, &lower::On::Each(f))
                        .into_iter()
                        .map(|o| (Target::Object(o), n))
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // Volcanic Salvo's "to each of up to two target creatures
                // and/or planeswalkers": each legal target dealt it at once
                // (CR 608.2f), an illegal one none (CR 608.2b) and an
                // empty slot none (CR 115.6).
                Effect::Damage {
                    to: DamageTo::Targets(slots),
                    n,
                } => {
                    let n = self.amount(&at, n);
                    let hits: Vec<(Target, u32)> = slots
                        .iter()
                        .filter_map(|s| match at.targets[*s] {
                            Some(t @ Target::Object(_)) => Some((t, n)),
                            // zero: a target illegal now, or none chosen, is dealt none (CR 608.2b).
                            None | Some(Target::Nothing) => None,
                            // Its slots are permanents' (`lower`'s `several_targets`).
                            Some(
                                t @ (Target::Player(_)
                                | Target::Spell(_)
                                | Target::Ability(_)
                                | Target::Card(_)),
                            ) => unreachable!("damage to target permanents, not {t:?}"),
                        })
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // Earthquake's "to each creature without flying and each
                // player": all dealt by one instruction at once (CR 120.2b,
                // 608.2f).
                Effect::Damage {
                    to:
                        DamageTo::EachAnd {
                            permanents,
                            players,
                        },
                    n,
                } => {
                    let n = self.amount(&at, n);
                    let mut hits: Vec<(Target, u32)> = self
                        .objects_on(&at, &lower::On::Each(permanents))
                        .into_iter()
                        .map(|o| (Target::Object(o), n))
                        .collect();
                    hits.extend(
                        (0..self.players.len())
                            .map(|q| PlayerId(q as u8))
                            .filter(|q| !self.player(*q).left)
                            // CR 102.2, 806.1: every other player, as the engine
                            // plays no teams.
                            .filter(|q| players == lower::Players::Every || *q != at.controller)
                            .map(|q| (Target::Player(q), n)),
                    );
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // "Deals damage to each player equal to twice the number
                // of nonbasic lands that player controls": each counted
                // for themselves, all dealt by one instruction at once
                // (CR 120.2b, 120.3a).
                Effect::Damage {
                    to: to @ (DamageTo::EachPlayer | DamageTo::EachOpponent),
                    n,
                } => {
                    let hits: Vec<(Target, u32)> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| !self.player(*q).left)
                        // CR 102.2, 806.1: its controller's opponents, every
                        // other player, as the engine plays no teams.
                        .filter(|q| to == DamageTo::EachPlayer || *q != at.controller)
                        .map(|q| {
                            let them = Resuming {
                                player: Some(q),
                                ..at.clone()
                            };
                            (Target::Player(q), self.amount(&them, n.clone()))
                        })
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // CR 120.2b, 608.2h: dealt by the object it names, as it is
                // now or last existed, and controlled by its controller then.
                // A target illegal now deals nothing (CR 608.2b).
                Effect::DamageFrom { from, to, n } => {
                    if let lower::Obj::Target(s) = from {
                        if matches!(at.targets[s], None | Some(Target::Nothing)) {
                            continue;
                        }
                    }
                    let Some(source) = self.now_or_last(&at, from) else {
                        self.refuse_reading(&at, "damage source");
                        continue;
                    };
                    let to = self.dealt_to(&at, p, to);
                    let n = self.amount(&at, n);
                    if let Some(to) = to {
                        let dealer = self.object_dealt_from(self.named(&at, from));
                        let hit = self.deal(Some(&source), dealer, source.controller, &[(to, n)]);
                        let by = self
                            .named(&at, from)
                            .filter(|o| self.permanents.contains_key(o));
                        self.damage_triggers(hit, by, false, source.controller);
                    }
                }
                Effect::Damage { to, n } => {
                    let to = match to {
                        DamageTo::Each(_)
                        | DamageTo::EachPlayer
                        | DamageTo::EachOpponent
                        | DamageTo::EachAnd { .. }
                        | DamageTo::Targets(_) => {
                            unreachable!("dealt above")
                        }
                        to => self.dealt_to(&at, p, to),
                    };
                    let n = self.amount(&at, n);
                    if let Some(to) = to {
                        let source = self.source_of(&at);
                        let hit = self.deal(
                            source.as_ref(),
                            self.dealt_from(&at),
                            at.controller,
                            &[(to, n)],
                        );
                        let by = at.object.filter(|o| self.permanents.contains_key(o));
                        self.damage_triggers(hit, by, false, at.controller);
                    }
                }
                // CR 106.3.
                Effect::AddMana(mana) => self.players[p.0 as usize].pool.add_all(&mana),
                Effect::AddManaOf(options) => {
                    self.waiting = Waiting::ChooseMana {
                        player: p,
                        options,
                        resume,
                    };
                    return;
                }
                // CR 603.7a.
                Effect::Delayed {
                    step,
                    next,
                    effects,
                } => self.delayed.push_back(Delayed {
                    source: at.what.card(),
                    controller: p,
                    step,
                    created: self.turn,
                    next,
                    program: Program {
                        targets: Vec::new(),
                        effects,
                    },
                    objects: at.objects.clone(),
                    object: at.object,
                    fired: false,
                }),
                Effect::MultiplyDamageThisTurn { by } => self.damage_multipliers.push((p, by)),
                Effect::DamageCantBePreventedThisTurn => self.unpreventable = true,
                // CR 608.2b: a target player who is an illegal target is
                // spared. CR 508.5: the defending player is the one the
                // source attacks, or attacked before it left combat; a
                // source that attacked no one names none the engine knows.
                Effect::CantCastThisTurn(w) => match match w {
                    Who::Defending => at.object.and_then(|o| self.defending(o)),
                    w => who(w),
                } {
                    Some(q) => {
                        self.cant_cast.insert(q);
                    }
                    None if w == Who::Defending => {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a defending player of a source not attacking",
                                "names the defending player of a source that attacked no \
                                 one this combat (CR 508.5)",
                            ),
                        });
                        return;
                    }
                    None => {}
                },
                // CR 608.2b: a target gone is left alone; the object, as it
                // is now, is the one the effect watches (CR 400.7).
                Effect::ExileIfDiesThisTurn(of) => {
                    if let Some(of) = self.object(&at, of) {
                        self.exile_if_dies.push(of);
                    }
                }
                // CR 400.7: the object as it is now, none if it has left
                // (a target gone, CR 608.2b), as `ExileIfDiesThisTurn`.
                Effect::CantBeBlockedThisTurn(of) => {
                    if let Some(of) = self.object(&at, of) {
                        self.cant_be_blocked.push(of);
                    }
                }
                // CR 702.39a: "this combat", so with the combat.
                Effect::MustBlock { blocker, attacker } => {
                    if let (Some(b), Some(a)) =
                        (self.object(&at, blocker), self.object(&at, attacker))
                    {
                        if let Some(combat) = self.combat.as_mut() {
                            combat.must_block.push_back((b, a));
                        }
                    }
                }
                Effect::PreventCombatDamage { of, to, by } => {
                    if let Some(of) = self.object(&at, of) {
                        self.shields.push(Shield {
                            of,
                            to,
                            by,
                            combat_only: true,
                        });
                    }
                }
                // CR 615.3, 514.2: a shield until the turn ends, on the object
                // as it is now (CR 400.7).
                Effect::PreventDamageTo(of) => {
                    if let Some(of) = self.object(&at, of) {
                        self.shields.push(Shield {
                            of,
                            to: true,
                            by: false,
                            combat_only: false,
                        });
                    }
                }
                Effect::Scry(n) => {
                    let cards: Vec<CardId> = self
                        .player(p)
                        .library
                        .iter()
                        .take(n as usize)
                        .copied()
                        .collect();
                    if !cards.is_empty() {
                        self.waiting = Waiting::Scry {
                            player: p,
                            cards,
                            resume,
                        };
                        return;
                    }
                }
                Effect::RemoveAllCounters { on, counter } => {
                    for o in self.objects_on(&at, &on) {
                        let n = self.counters_on(o, &counter);
                        self.battlefield.remove_counters(o, &counter, n);
                    }
                }
                // CR 609.3: as many as it has, if fewer.
                Effect::RemoveCounters { on, counter, n } => {
                    for o in self.objects_on(&at, &on) {
                        self.battlefield.remove_counters(o, &counter, n);
                    }
                }
                Effect::PutCounters { on, counter, n } => {
                    let n = self.amount(&at, n);
                    for o in self.objects_on(&at, &on) {
                        self.battlefield.put_counters(o, counter.clone(), n);
                    }
                }
                Effect::UntilEndOfTurn { on, ops, per } => {
                    let ops = match per {
                        None => ops,
                        Some(per) => {
                            let n = match per {
                                lower::Per::Each(f) => {
                                    let all = self.characteristics();
                                    at.object
                                        .filter(|o| all.contains_key(o))
                                        .map_or(0, |o| self.count(&f, o, &all[&o], &all))
                                }
                                lower::Per::X => self.amount(&at, lower::Amount::X),
                            } as i32;
                            ops.into_iter()
                                .map(|op| match op {
                                    model::Op::ModifyPt(d) => {
                                        model::Op::ModifyPt(model::pt(d.power * n, d.toughness * n))
                                    }
                                    other => other,
                                })
                                .collect()
                        }
                    };
                    // CR 611.2c: the set it affects fixed as it resolves.
                    let set = self.objects_on(&at, &on);
                    if self.sets_unknown_subtypes(&at, &set, &ops) {
                        continue;
                    }
                    if !set.is_empty() {
                        let t = self.battlefield.resolve(set, ops);
                        self.until_end_of_turn.push(t);
                    }
                }
                // CR 611.2a, 611.2c: until the game ends.
                Effect::Indefinitely { on, ops } => {
                    let set = self.objects_on(&at, &on);
                    if self.sets_unknown_subtypes(&at, &set, &ops) {
                        continue;
                    }
                    if !set.is_empty() {
                        self.battlefield.resolve(set, ops);
                    }
                }
                Effect::GainControl { who: w, of } => {
                    let Some(q) = who(w) else { continue };
                    for o in self.objects_on(&at, &lower::On::One(of)) {
                        self.battlefield
                            .resolve([o], vec![model::Op::SetController(q)]);
                        // CR 302.6: sick again under its new controller.
                        if let Some(perm) = self.permanents.get_mut(&o) {
                            perm.since = self.turn;
                        }
                        self.remove_from_combat(o);
                    }
                }
                Effect::May(w, then) => {
                    let Some(q) = who(w) else { continue };
                    // CR 608.2d: a "may" priced by a sacrifice is offered
                    // only to a player who can pay all of it; one who
                    // can't, can't choose to.
                    // The lowering makes the payer the one asked.
                    if let Some(Effect::SacrificeChosen { n, filter, .. }) = then.first() {
                        let count = self.amount(&at, n.clone());
                        if (self.sacrificable(q, filter).len() as u32) < count {
                            continue;
                        }
                    }
                    // CR 608.2d: "you may remove a +1/+1 counter from it.
                    // If you do" is no option with fewer counters there,
                    // or it gone.
                    if let Some(Effect::RemoveCounters { on, counter, n }) = then.first() {
                        let from = self.objects_on(&at, on);
                        if from.is_empty()
                            || from.iter().any(|o| self.counters_on(*o, counter) < *n)
                        {
                            continue;
                        }
                    }
                    // CR 609.3: "you may exile it. If you do" can't be done
                    // with it gone, so isn't offered.
                    if then.contains(&Effect::ExileDied) && !self.died_card_still(&at) {
                        continue;
                    }
                    // CR 701.59b: one unable to collect evidence can't
                    // choose to. A card the "may" exiles before is no
                    // longer there to collect (Lamplight Phoenix's
                    // ruling: it can't pay for its own return).
                    if let Some(k) = then
                        .iter()
                        .position(|e| matches!(e, Effect::CollectEvidence(_)))
                    {
                        let Effect::CollectEvidence(n) = then[k] else {
                            unreachable!("found")
                        };
                        let except = then[..k]
                            .contains(&Effect::ExileDied)
                            .then(|| at.what.card());
                        let (known, hidden) = self.evidence(q, except);
                        let total: u32 = known.iter().map(|(_, mv)| mv).sum();
                        if total < n {
                            if hidden > 0 {
                                self.halted = Some(Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "evidence among cards no one named",
                                        "offers to collect evidence from a graveyard whose \
                                         named cards fall short and whose others' mana values \
                                         are unknown, so whether it can be chosen is unknown",
                                    ),
                                });
                                return;
                            }
                            continue;
                        }
                    }
                    self.waiting = Waiting::May {
                        player: q,
                        at: here,
                    };
                    return;
                }
                Effect::PutFromHand {
                    filter,
                    tapped,
                    mana_value,
                } => {
                    let filter = match mana_value {
                        None => filter,
                        // CR 608.2h: counted now, from the source as it
                        // last existed if it has left.
                        Some(kind) => {
                            let n = at.object.map_or(0, |o| self.counters_on(o, &kind));
                            CardFilter(
                                filter
                                    .0
                                    .into_iter()
                                    .map(|mut f| {
                                        f.0.push(Pred::ManaValue(Cmp::Eq, n));
                                        f
                                    })
                                    .collect(),
                            )
                        }
                    };
                    self.waiting = Waiting::PutFromHand {
                        player: p,
                        filter,
                        tapped,
                        resume,
                    };
                    return;
                }
                Effect::RevealTop {
                    whose, ref n, into, ..
                }
                | Effect::LookAtTop { whose, ref n, into } => {
                    let n = n.clone();
                    let revealed = matches!(e, Effect::RevealTop { .. });
                    let blind = matches!(e, Effect::RevealTop { blind: true, .. });
                    let Some(q) = who(whose) else { continue };
                    let cards: Vec<CardId> = self
                        .player(q)
                        .library
                        .iter()
                        .take(self.amount(&at, n) as usize)
                        .copied()
                        .collect();
                    at.found.insert(into, cards.clone());
                    let hidden: Vec<CardId> = cards
                        .into_iter()
                        .filter(|c| self.known(*c).is_none())
                        .collect();
                    // A card revealed is seen by all (CR 701.20a), so a
                    // hidden one is named; one looked at stays hidden.
                    if revealed && !hidden.is_empty() {
                        self.waiting = Waiting::Reveal {
                            player: q,
                            cards: hidden,
                            looked: false,
                            blind,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::SeparatePiles { from, into } => {
                    let cards = self.still_in_library(&at, Cards::Bound(from));
                    let opponents: Vec<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| *q != p && !self.player(*q).left)
                        .collect();
                    // "An opponent": with several, the controller chooses
                    // which, a choice the game doesn't ask yet; with none
                    // left, no one separates them.
                    let [opponent] = opponents.as_slice() else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a spell")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "SeparatePiles without exactly one opponent",
                                "an opponent separates the piles, and the game asks only \
                                 a game with exactly one",
                            ),
                        });
                        return;
                    };
                    self.waiting = Waiting::SeparatePiles {
                        player: *opponent,
                        cards,
                        into,
                        resume: at,
                    };
                    return;
                }
                Effect::ChoosePile { from, first, into } => {
                    let all = self.still_in_library(&at, Cards::Bound(from));
                    let one = at
                        .found
                        .get(&first)
                        .cloned()
                        .expect("SeparatePiles binds the first pile before ChoosePile");
                    let (a, b): (Vec<CardId>, Vec<CardId>) =
                        all.into_iter().partition(|c| one.contains(c));
                    self.waiting = Waiting::ChoosePile {
                        player: p,
                        piles: [a, b],
                        into,
                        resume: at,
                    };
                    return;
                }
                Effect::Gather { from, into } => {
                    let cards = from
                        .iter()
                        .flat_map(|s| at.found.get(s).cloned().unwrap_or_default())
                        .collect();
                    at.found.insert(into, cards);
                }
                Effect::ChooseAmong { from, n, into }
                | Effect::ChooseAmongExiled { from, n, into } => {
                    let cards = if matches!(e, Effect::ChooseAmongExiled { .. }) {
                        at.found
                            .get(&from)
                            .into_iter()
                            .flatten()
                            .copied()
                            .filter(|c| self.exile.contains(c))
                            .collect()
                    } else {
                        self.still_in_library(&at, Cards::Bound(from))
                    };
                    if cards.len() <= n as usize {
                        at.found.insert(into, cards);
                    } else {
                        self.waiting = Waiting::ChooseAmong {
                            player: p,
                            cards,
                            n: n as usize,
                            into,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::ToHand { cards, who: w } => {
                    let Some(q) = who(w) else { continue };
                    for c in self.still_in_library(&at, cards) {
                        let owner = self.owner(c);
                        self.players[owner.0 as usize].library.keep(|x| *x != c);
                        self.players[q.0 as usize].hand.push_back(c);
                    }
                }
                Effect::ChooseMatching {
                    from,
                    up_to,
                    filter,
                    total_mana_value,
                    enters,
                    reveals,
                    into,
                } => {
                    let cards = self.still_in_library(&at, Cards::Bound(from));
                    self.waiting = Waiting::ChooseMatching {
                        player: p,
                        cards,
                        up_to,
                        filter,
                        total_mana_value,
                        enters,
                        reveals,
                        into,
                        hands: Vec::new(),
                        hands_up_to: None,
                        resume: at,
                    };
                    return;
                }
                Effect::PutFromHands {
                    whose,
                    filter,
                    up_to,
                    into,
                } => {
                    // CR 101.4: in APNAP order. One with no card in hand
                    // has none to choose, and choosing none is the "may"
                    // declined (CR 107.1c).
                    let n = self.players.len();
                    let choosers: Vec<PlayerId> = (0..n)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % n) as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left && !self.player(*q).hand.is_empty())
                        .collect();
                    if let Some((q, rest)) = choosers.split_first() {
                        let hand = self.player(*q).hand.len() as u32;
                        self.waiting = Waiting::ChooseMatching {
                            player: *q,
                            cards: self.player(*q).hand.iter().copied().collect(),
                            up_to: up_to.map_or(hand, |n| n.min(hand)),
                            filter,
                            total_mana_value: None,
                            enters: true,
                            reveals: false,
                            into,
                            hands: rest.to_vec(),
                            hands_up_to: up_to,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::ToLibrary {
                    cards,
                    top,
                    from,
                    order: lower::Arranged::Random,
                } => {
                    let mut cards: Vector<CardId> =
                        self.still_found(&at, cards, from).into_iter().collect();
                    self.rng.shuffle(&mut cards);
                    let cards: Vec<CardId> = cards.into_iter().collect();
                    self.put_in_library(&cards, top);
                }
                Effect::ToLibrary {
                    cards,
                    top,
                    from,
                    order: lower::Arranged::Chosen,
                } => {
                    let cards = self.still_found(&at, cards, from);
                    match cards.len() {
                        0 => {}
                        1 => self.put_in_library(&cards, top),
                        _ => {
                            self.waiting = Waiting::Arrange {
                                player: p,
                                cards,
                                top,
                                resume: at,
                            };
                            return;
                        }
                    }
                }
                // CR 406.3: exiled face up. A card the engine doesn't
                // know stays hidden to it until a line names it.
                Effect::ExileTop {
                    whose,
                    n,
                    into,
                    face_down,
                } => {
                    let Some(q) = who(whose) else { continue };
                    let n = self.amount(&at, n);
                    let cards: Vec<CardId> = self
                        .player(q)
                        .library
                        .iter()
                        .take(n as usize)
                        .copied()
                        .collect();
                    // CR 607.2a: an ability's exile is linked to its
                    // object's other abilities; a spell's to none.
                    let linked = (!matches!(at.what, Instructions::Spell { .. }))
                        .then_some(at.object)
                        .flatten();
                    for c in &cards {
                        self.players[q.0 as usize].library.keep(|x| x != c);
                        self.put_in_exile(*c);
                        if let Some(source) = linked {
                            self.exiled_with.insert(*c, source);
                        }
                        if face_down {
                            self.exiled_face_down.insert(*c);
                        }
                    }
                    at.found.insert(into, cards);
                }
                // CR 607.2a: the cards still in exile from an exile of
                // this object's, each to its owner's hand (CR 400.7).
                Effect::ExiledWithToHands => {
                    let Some(object) = at.object else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a card")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "ExiledWithToHands with no object",
                                "returns the cards exiled with an object, and the ability \
                                 resolving has none",
                            ),
                        });
                        return;
                    };
                    let cards: Vec<CardId> = self
                        .exile
                        .iter()
                        .copied()
                        .filter(|c| self.exiled_with.get(c) == Some(&object))
                        .collect();
                    for c in cards {
                        self.exile.keep(|x| *x != c);
                        self.exiled_with.remove(&c);
                        self.exiled_face_down.remove(&c);
                        let owner = self.owner(c);
                        self.players[owner.0 as usize].hand.push_back(c);
                    }
                }
                Effect::MayPlayExiled {
                    cards,
                    lands,
                    until,
                    any_type,
                } => {
                    let given = self.turn;
                    // zero: no exile ran, so no card was exiled this way.
                    for c in at.found.get(&cards).cloned().unwrap_or_default() {
                        if self.exile.contains(&c) {
                            self.may_play.insert(
                                c,
                                MayPlay {
                                    player: p,
                                    given,
                                    lands,
                                    until,
                                    any_type,
                                },
                            );
                        }
                    }
                }
                Effect::ExtraLandsThisTurn(n) => {
                    *self.extra_lands_this_turn.entry(p).or_default() += n;
                }
                Effect::ToGraveyard { cards, from } => {
                    for c in self.still_found(&at, cards, from) {
                        let owner = self.owner(c);
                        let player = &mut self.players[owner.0 as usize];
                        player.library.keep(|x| *x != c);
                        player.hand.keep(|x| *x != c);
                        let left = match from {
                            lower::FoundIn::Library => Left::Library,
                            lower::FoundIn::Hand => Left::Elsewhere,
                        };
                        self.put_into_graveyard(owner, c, left);
                    }
                }
                Effect::IfAmount { n, cmp, than, .. } => {
                    let holds = match (self.compared(&at, n), self.compared(&at, than)) {
                        (Some(n), Some(than)) => cmp.holds_signed(n, than),
                        // CR 608.2b: an amount of an illegal target can't
                        // be found, and what needs it doesn't happen.
                        _ => false,
                    };
                    if holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::IfControl { control, .. } => {
                    let all = self.characteristics();
                    let n = all
                        .iter()
                        .filter(|(o, c)| {
                            c.controller == p
                                && control.any_of.iter().any(|f| {
                                    f.matches(&Seen {
                                        id: **o,
                                        chars: c,
                                        source: ObjectId(u32::MAX),
                                        source_chars: c,
                                        source_attached_to: None,
                                        source_chosen: None,
                                        token: self.battlefield.objects[*o].token,
                                        attacking: self.battlefield.attacking.contains(*o),
                                        blocking: self.battlefield.blocking.contains(*o),
                                        source_defending: None,
                                    })
                                })
                        })
                        .count();
                    if control.count.holds(n as u32) {
                        at = here;
                        at.next.push(0);
                    }
                }
                // CR 118.12a: they may pay; if they don't, what follows.
                Effect::UnlessLife { who: w, life, .. } => {
                    let Some(q) = who(w) else { continue };
                    let life = self.amount(&at, life);
                    // CR 119.4: with too little life, the rest is followed.
                    if self.player(q).life < life as i32 {
                        at = here;
                        at.next.push(0);
                        continue;
                    }
                    self.waiting = Waiting::PayLifeOr {
                        player: q,
                        life,
                        at: here,
                    };
                    return;
                }
                Effect::ChooseDrawn { n, into } => {
                    let player = self.player(p);
                    let cards: Vec<CardId> = player
                        .hand
                        .iter()
                        .copied()
                        .filter(|c| player.drawn.contains(c))
                        .collect();
                    if cards.len() <= n as usize {
                        at.found.insert(into, cards);
                    } else {
                        self.waiting = Waiting::ChooseAmong {
                            player: p,
                            cards,
                            n: n as usize,
                            into,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::Nth { from, k, into } => {
                    let card: Vec<CardId> = at
                        .found
                        .get(&from)
                        .and_then(|v| v.get(k))
                        .copied()
                        .into_iter()
                        .collect();
                    at.found.insert(into, card);
                }
                // CR 118.12, 608.2d: paid only if it can be, and what
                // follows only if it is.
                Effect::MayPayMana { who: w, owed, .. } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::PayUnless {
                        player: q,
                        owed,
                        pays_for: true,
                        at: here,
                    };
                    return;
                }
                Effect::MayPayX {
                    who: w,
                    symbols,
                    base,
                    ..
                } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::MayPayX {
                        player: q,
                        symbols,
                        base,
                        at: here,
                    };
                    return;
                }
                Effect::Unless { who: w, cost, .. } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = match cost {
                        lower::UnlessCost::Mana(owed) => Waiting::PayUnless {
                            player: q,
                            owed,
                            pays_for: false,
                            at: here,
                        },
                        // CR 702.24a, 608.2h: counted as it resolves.
                        lower::UnlessCost::ManaTimes { each, times } => {
                            let n = self.amount(&at, times);
                            Waiting::PayUnless {
                                player: q,
                                owed: each.times(n),
                                pays_for: false,
                                at: here,
                            }
                        }
                        lower::UnlessCost::Discard(filter) => {
                            // With no card to discard, what follows.
                            let (legal, unsure) = self.discardable(q, &filter);
                            if legal.is_empty() && unsure == 0 {
                                at = here;
                                at.next.push(0);
                                continue;
                            }
                            Waiting::DiscardUnless {
                                player: q,
                                filter,
                                at: here,
                            }
                        }
                        lower::UnlessCost::SacrificePower { filter, power } => {
                            // Nor with too little power to sacrifice.
                            let most: u32 = self
                                .sacrificable(q, &filter)
                                .iter()
                                .map(|o| self.power(*o))
                                .sum();
                            if most < power {
                                at = here;
                                at.next.push(0);
                                continue;
                            }
                            Waiting::SacrificeUnless {
                                player: q,
                                filter,
                                power,
                                at: here,
                            }
                        }
                        // CR 118.3: a cost that can't be paid fully isn't,
                        // and what follows is (CR 118.12a).
                        lower::UnlessCost::Return(returned) => {
                            let (count, legal) = self.returnable(q, &returned);
                            if (legal.len() as u32) < count {
                                at = here;
                                at.next.push(0);
                                continue;
                            }
                            Waiting::ReturnUnless {
                                player: q,
                                returned,
                                at: here,
                            }
                        }
                    };
                    return;
                }
                Effect::ChooseName(filter) => {
                    self.waiting = Waiting::ChooseName {
                        player: p,
                        filter,
                        resume,
                    };
                    return;
                }
                Effect::ExileItself => at.exiles_itself = true,
                Effect::FromOutside(filter) => {
                    self.waiting = Waiting::FromOutside {
                        player: p,
                        filter,
                        resume,
                    };
                    return;
                }
                Effect::SearchNamed { whose: w, up_to } => {
                    let Some(q) = who(w) else { continue };
                    let Some(name) = at.name.clone() else {
                        self.refuse_reading(&at, "name chosen");
                        continue;
                    };
                    // A hidden card of their graveyard may be one of the
                    // name, which everyone would see (CR 400.2).
                    let graveyard = self.player(q).graveyard.clone();
                    if self.unread(
                        graveyard,
                        self.face_name(at.what.card()).unwrap_or("an instruction"),
                        "a search of a graveyard for cards of a name",
                    ) {
                        continue;
                    }
                    self.waiting = Waiting::SearchNamed {
                        player: p,
                        whose: q,
                        name,
                        up_to,
                        resume,
                    };
                    return;
                }
                Effect::ProtectionFromAColor { on } => {
                    self.waiting = Waiting::ChooseColor {
                        player: p,
                        on,
                        resume,
                    };
                    return;
                }
                // CR 115.7a: another target legal for the spell, as if it
                // were chosen now by the spell's controller, never the spell
                // itself (CR 115.5); with none, the target is unchanged.
                Effect::ChangeTarget(slot) => {
                    let Some(Target::Spell(spell)) = at.targets[slot] else {
                        continue;
                    };
                    let Some((controller, now, x)) = self.stack.iter().find_map(|o| match o {
                        StackObject::Spell {
                            card,
                            controller,
                            targets,
                            x,
                            ..
                        } if *card == spell => Some((*controller, targets.clone(), *x)),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let specs = self.spell_targets(spell);
                    let (Some([spec]), [now]) = (specs.as_deref(), now.as_slice()) else {
                        self.refuse_reading(&at, "one target slot");
                        continue;
                    };
                    let simple = matches!(
                        spec,
                        TargetSpec::Player { .. }
                            | TargetSpec::Permanent(_)
                            | TargetSpec::Any
                            | TargetSpec::PlayerOrPlaneswalker
                            | TargetSpec::Spell(_)
                            | TargetSpec::SpellWithSingleTarget(_)
                            | TargetSpec::Ability { .. }
                    );
                    if !simple {
                        let card = self
                            .face_name(at.what.card())
                            .unwrap_or("an instruction")
                            .to_string();
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card,
                                refusal: Unrunnable::new(
                                    "a target changed of a kind not yet read again",
                                    "changes a target of a kind (up to one, from a graveyard, \
                                     with mana value X, one of several from one word) whose \
                                     other legal choices the engine doesn't list as it resolves",
                                ),
                            });
                        continue;
                    }
                    let chars = self.spell_chars(spell);
                    let mut options: Vec<Target> = self
                        .legal_targets(spec, controller, chars.as_ref(), None, TargetX::Set(x))
                        .into_iter()
                        .filter(|t| t != now && *t != Target::Spell(spell))
                        .collect();
                    // The spell resolving is on the stack until it is put
                    // into the graveyard as the last of it (CR 608.2n), so
                    // a target it can be, as the rulings on Misdirection
                    // say, though the engine has taken it off already.
                    if let Instructions::Spell { card: own, .. } = at.what {
                        let single =
                            matches!(at.targets.as_slice(), [Some(t)] if *t != Target::Nothing);
                        let fits =
                            |f: &CardFilter| self.spell_chars(own).is_some_and(|c| f.matches(&c));
                        let can = match spec {
                            TargetSpec::Spell(f) => fits(f),
                            TargetSpec::SpellWithSingleTarget(f) => single && fits(f),
                            _ => false,
                        };
                        if can && Target::Spell(own) != *now {
                            options.push(Target::Spell(own));
                        }
                    }
                    if options.is_empty() {
                        continue;
                    }
                    self.waiting = Waiting::ChangeTarget {
                        player: p,
                        spell,
                        options,
                        resume,
                    };
                    return;
                }
                // CR 701.59a: the "may" around it was offered only if it
                // could be done; one nested where that wasn't checked, and
                // can't be done, is refused rather than left unanswerable.
                Effect::CollectEvidence(n) => {
                    let (known, hidden) = self.evidence(p, None);
                    if known.iter().map(|(_, mv)| mv).sum::<u32>() < n {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                if hidden > 0 {
                                    "evidence among cards no one named"
                                } else {
                                    "evidence it can't collect"
                                },
                                "collects evidence where its named cards fall short, not \
                                 offered as a choice the player could decline",
                            ),
                        });
                        return;
                    }
                    self.waiting = Waiting::CollectEvidence {
                        player: p,
                        n,
                        resume,
                    };
                    return;
                }
                // CR 400.7e: the card the dying permanent became, which a
                // card that left the graveyard and came back isn't. Gone,
                // it does nothing (CR 609.3); a "may" around it isn't
                // offered then.
                Effect::ExileDied => {
                    let card = at.what.card();
                    if !self.died_card_still(&at) {
                        continue;
                    }
                    let owner = self.owner(card);
                    self.players[owner.0 as usize]
                        .graveyard
                        .keep(|c| *c != card);
                    self.put_in_exile(card);
                }
                // CR 400.7j, 110.2a: the card `ExileDied` exiled in the same
                // "may", which was offered only with it there to exile,
                // under the control of the ability's controller, the one
                // the instruction tells to put it there.
                Effect::ReturnExiledDied { tapped } => {
                    let card = at.what.card();
                    if !self.exile.contains(&card) {
                        continue;
                    }
                    let how = self.entering(card, p);
                    if how.chooses()
                        || self.chooses_as_enters(card, p)
                        || self.as_copy(card, p).is_some()
                    {
                        self.halted = Some(Rejected::Refused {
                            card: self.face_name(card).unwrap_or("a card").to_string(),
                            refusal: Unrunnable::new(
                                "ReturnExiledDied with a choice as it enters",
                                "returns a card from exile that has a choice to make as it \
                                 enters, which the game can't stop for there",
                            ),
                        });
                        return;
                    }
                    self.exile.keep(|c| *c != card);
                    self.exiled_with.remove(&card);
                    let outer = self.entering.is_some();
                    self.entering.get_or_insert_with(Vec::new);
                    self.arrive(card, p, tapped || how.tapped);
                    if !outer {
                        self.entered();
                    }
                }
                // CR 609.7a: chosen as the effect is created, as it
                // resolves. With no legal source there is nothing to
                // choose, and nothing to prevent.
                Effect::PreventNextDamageFromChosen { of } => {
                    let (sources, elsewhere) = self.damage_sources(&of);
                    if sources.is_empty() && elsewhere.is_empty() {
                        continue;
                    }
                    self.waiting = Waiting::ChooseDamageSource {
                        player: p,
                        of,
                        resume,
                    };
                    return;
                }
                // CR 701.20a: seen by all, so a hidden card of it is named;
                // CR 701.20e: looked at, seen by one, named the same.
                Effect::RevealHand(w) | Effect::LookAtHand(w) => {
                    let Some(q) = who(w) else { continue };
                    let hidden: Vec<CardId> = self
                        .player(q)
                        .hand
                        .iter()
                        .copied()
                        .filter(|c| self.known(*c).is_none())
                        .collect();
                    if !hidden.is_empty() {
                        self.waiting = Waiting::Reveal {
                            player: q,
                            cards: hidden,
                            looked: false,
                            // CR 701.20e: shown to the one who looks, and
                            // nothing after reads what they are, so a log
                            // that never prints them leaves them hidden.
                            blind: matches!(e, Effect::LookAtHand(_)),
                            resume,
                        };
                        return;
                    }
                }
                // CR 701.9a: no choice in it, the name chosen.
                Effect::DiscardNamed(w) => {
                    let Some(q) = who(w) else { continue };
                    let cards: Vec<CardId> = self
                        .player(q)
                        .hand
                        .iter()
                        .copied()
                        .filter(|c| {
                            at.name
                                .as_ref()
                                .is_some_and(|n| self.card(*c).is_some_and(|t| t.has_name(n)))
                        })
                        .collect();
                    self.discard(q, &cards);
                    self.discarded += cards.len() as u32;
                }
                Effect::IfThisTurn { cond, holds, .. } => {
                    let held = match &cond {
                        lower::ThisTurn::PermanentLeft(f) => {
                            self.left_this_turn.iter().any(|c| f.matches_card(c))
                        }
                    };
                    if held == holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::Gifted { .. } => {
                    if matches!(at.what, Instructions::Spell { gift: Some(_), .. }) {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::Kicked { was, .. } => {
                    let kicked = matches!(at.what, Instructions::Spell { kicked: true, .. });
                    if kicked == was {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::IfCheck { check, holds, .. } => {
                    let held = match check {
                        lower::Check::YourLife(cmp, n) => cmp
                            .holds_signed(i64::from(self.players[p.0 as usize].life), i64::from(n)),
                        // A hidden card in a graveyard is still a card there.
                        lower::Check::CardsInYourGraveyard(count) => {
                            count.holds(self.player(p).graveyard.len() as u32)
                        }
                        lower::Check::CastFromGraveyard => match at.what {
                            Instructions::Spell { from_graveyard, .. } => from_graveyard,
                            _ => {
                                self.refuse_reading(&at, "zone it was cast from");
                                false
                            }
                        },
                    };
                    if held == holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::Reveal { cards, into } => {
                    let cards = at.found.get(&cards).cloned().unwrap_or_default();
                    at.found.insert(into, cards.clone());
                    let hidden: Vec<CardId> = cards
                        .into_iter()
                        .filter(|c| self.known(*c).is_none())
                        .collect();
                    // Seen by all, so a hidden one is named (CR 701.20a).
                    if let Some(&c) = hidden.first() {
                        self.waiting = Waiting::Reveal {
                            player: self.owner(c),
                            cards: hidden,
                            looked: true,
                            blind: false,
                            resume: at,
                        };
                        return;
                    }
                }
                // CR 701.27f: only if it hasn't transformed since the
                // ability was put on the stack.
                Effect::Transform => {
                    let side = match at.what {
                        Instructions::Activated(_, printed, ..) => Some(printed),
                        Instructions::Triggered(_, t) => t.printed().map(|(p, _)| p),
                        Instructions::Spell { .. } => None,
                    };
                    if let Some(id) = at.object.filter(|id| {
                        self.permanents.get(id).is_some_and(|perm| {
                            side.is_none_or(|s| self.printed_up(perm.card) == s)
                        })
                    }) {
                        self.transform(id);
                    }
                }
                // CR 707.4: it copies the target while staying the same
                // permanent, nothing entering or leaving.
                Effect::BecomeCopy { of, except } => {
                    let me = at.object.filter(|id| self.permanents.contains_key(id));
                    let copied = self.object(&at, of).and_then(|o| self.copiable(o));
                    if let (Some(id), Some(copied)) = (me, copied) {
                        let printed = match at.what {
                            Instructions::Activated(c, printed, n, ..) => Some((c, printed, n)),
                            Instructions::Triggered(c, t) => t.printed().map(|(p, n)| (c, p, n)),
                            Instructions::Spell { .. } => None,
                        };
                        let this = match printed {
                            Some((c, printed, n)) => self
                                .printed(c, printed)
                                .runs
                                .as_ref()
                                .ok()
                                .and_then(|r| r.lowered.unread_text.get(n as usize))
                                .cloned(),
                            _ => None,
                        };
                        self.become_copy(id, &copied, &except, this.as_deref());
                    }
                }
                // CR 608.2b: the target as it is now; one gone is
                // illegal, and does nothing. A "was" reads one gone as it
                // last existed (CR 608.2h).
                Effect::IfTarget {
                    target,
                    filter,
                    past,
                    ..
                } => {
                    let holds = match at.targets[target] {
                        Some(Target::Spell(c)) => self
                            .spell_chars(c)
                            .is_some_and(|ch| filter.matches_card(&ch)),
                        Some(Target::Object(o)) => self
                            .characteristics()
                            .get(&o)
                            .or(past
                                .then(|| self.last_known.get(&o).map(|l| &l.chars))
                                .flatten())
                            .is_some_and(|ch| filter.matches_card(ch)),
                        _ => false,
                    };
                    if holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                // "Otherwise, …": the answer the "if" before it gave, not
                // asked again, since what its instructions did may have
                // changed what the card is (a Phyrexian Metamorph copying).
                Effect::IfCard {
                    otherwise: true, ..
                } => {
                    let mut asked = here.next.clone();
                    *asked.last_mut().expect("a cursor") -= 1;
                    if at.held.get(&asked) == Some(&false) {
                        at = here;
                        at.next.push(0);
                    }
                }
                // CR 608.2c: "if you do" of a choice, followed only if a
                // card was chosen.
                Effect::IfChosen { card, .. } => {
                    if at.found.get(&card).is_some_and(|c| !c.is_empty()) {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::IfCard { card, filter, .. } => {
                    let refuse = |node: &str, why: &str| {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(node, why),
                            });
                    };
                    let holds = match at.found.get(&card).map(Vec::as_slice) {
                        // Nothing found, as a search may find nothing
                        // (CR 701.23b) or a library be empty, is no card
                        // that matches: Thrasios's "Otherwise, draw a card".
                        None | Some([]) => Some(false),
                        Some([c]) => match self.known(*c) {
                            Some(k) => match k.printed.as_ref() {
                                Some(ch) => Some(filter.matches(ch)),
                                None => {
                                    refuse(
                                        "an \"if\" of a card the engine can't read",
                                        "asks what a card is, and its characteristics aren't read",
                                    );
                                    None
                                }
                            },
                            // A hidden card is neither one that matches
                            // nor one that doesn't.
                            None => {
                                refuse(
                                    "an \"if\" of a hidden card",
                                    "asks what a card is, and it is hidden",
                                );
                                None
                            }
                        },
                        // "If an instant card is revealed this way" of
                        // several: whether any is, which nothing lowers.
                        Some(_) => {
                            refuse(
                                "an \"if\" of several cards",
                                "asks what a card is of several cards",
                            );
                            None
                        }
                    };
                    if let Some(h) = holds {
                        let asked = here.next.clone();
                        if h {
                            at = here;
                            at.next.push(0);
                        }
                        at.held.insert(asked, h);
                    }
                }
            }
        }
        self.done(&at)
    }

    /// The cards the instructions resolving have found so far: a search
    /// for "up to two" finds each once (CR 701.23a).
    fn found_already(at: &Resuming) -> BTreeSet<CardId> {
        at.found.values().flatten().copied().collect()
    }

    /// The cards an instruction names that are still in a library, where
    /// the instruction found them: one moved since is a new object (CR
    /// 400.7).
    fn still_in_library(&self, at: &Resuming, cards: Cards) -> Vec<CardId> {
        self.still_found(at, cards, lower::FoundIn::Library)
    }

    /// The cards an instruction names that are still in the zone `from`
    /// it found them in (CR 400.7).
    fn still_found(&self, at: &Resuming, cards: Cards, from: lower::FoundIn) -> Vec<CardId> {
        let bound = |s: Slot| at.found.get(&s).cloned().unwrap_or_default();
        let named = match cards {
            Cards::Bound(s) => bound(s),
            Cards::Rest { of, from } => {
                let of = bound(of);
                bound(from)
                    .into_iter()
                    .filter(|c| !of.contains(c))
                    .collect()
            }
            Cards::Matching { from, filter } => bound(from)
                .into_iter()
                .filter(|c| {
                    self.known(*c)
                        .and_then(|k| k.printed.as_ref())
                        .is_some_and(|ch| filter.matches(ch))
                })
                .collect(),
        };
        named
            .into_iter()
            .filter(|c| {
                let owner = self.player(self.owner(*c));
                match from {
                    lower::FoundIn::Library => owner.library.contains(c),
                    lower::FoundIn::Hand => owner.hand.contains(c),
                }
            })
            .collect()
    }

    /// Put these cards of a library or a hand on the library's top or
    /// bottom, the first topmost (CR 401.4).
    fn put_in_library(&mut self, cards: &[CardId], top: bool) {
        for c in cards {
            let owner = self.owner(*c);
            let player = &mut self.players[owner.0 as usize];
            player.library.keep(|x| x != c);
            player.hand.keep(|x| x != c);
        }
        if top {
            for c in cards.iter().rev() {
                let owner = self.owner(*c);
                self.players[owner.0 as usize].library.push_front(*c);
            }
        } else {
            for c in cards {
                let owner = self.owner(*c);
                self.players[owner.0 as usize].library.push_back(*c);
                self.bottomed += 1;
            }
        }
    }

    /// The cards in the graveyards of the players `whose` names, relative
    /// to the instruction's controller.
    fn counted_graveyards<'g>(
        &'g self,
        at: &Resuming,
        whose: lower::Whose,
    ) -> impl Iterator<Item = CardId> + 'g {
        let me = at.controller.0 as usize;
        self.players
            .iter()
            .enumerate()
            .filter(move |(q, _)| match whose {
                lower::Whose::Yours => *q == me,
                lower::Whose::Opponents => *q != me,
                lower::Whose::Each => true,
            })
            .flat_map(|(_, player)| player.graveyard.iter().copied())
    }

    /// How much an amount is as the instruction is followed.
    fn amount(&self, at: &Resuming, n: lower::Amount) -> u32 {
        match n {
            lower::Amount::N(n) => n,
            lower::Amount::X => match at.what {
                Instructions::Spell { x: Some(x), .. }
                | Instructions::Activated(.., Some(x), _) => x,
                // No cost set it: X chosen as it resolves (CR 107.3f) or
                // 0 for an {X} spell cast without paying it (CR 107.3b),
                // neither of which the engine asks or knows: refused.
                _ => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "an X no cost set",
                                "reads an X that no cost it was cast for set",
                            ),
                        });
                    0
                }
            },
            lower::Amount::CountOf(f) => self.objects_on(at, &lower::On::Each(f)).len() as u32,
            // Bound only by an instruction that ran: none bound is none
            // exiled.
            lower::Amount::PerBound { each, slot } => {
                each * at.found.get(&slot).map_or(0, Vec::len) as u32 // zero: no card was exiled this way
            }
            lower::Amount::PerFound { each, slot, filter } => {
                let matching = at
                    .found
                    .get(&slot)
                    .map(|cards| {
                        cards
                            .iter()
                            .filter(|c| {
                                self.known(**c)
                                    .and_then(|k| k.printed.as_ref())
                                    .is_some_and(|ch| filter.matches(ch))
                            })
                            .count()
                    })
                    .unwrap_or(0);
                each * matching as u32
            }
            lower::Amount::CardsInGraveyards {
                whose,
                named,
                filter,
            } => {
                // Every card counts whatever it is: a hidden one too.
                if named.is_none() && filter == lower::CardFilter(vec![Filter::default()]) {
                    return self.counted_graveyards(at, whose).count() as u32;
                }
                let card = self
                    .face_name(at.what.card())
                    .unwrap_or("an instruction")
                    .to_string();
                if self.unread(
                    self.counted_graveyards(at, whose),
                    &card,
                    "Amount::CardsInGraveyards",
                ) {
                    return 0;
                }
                self.counted_graveyards(at, whose)
                    .filter(|c| {
                        self.known(*c).is_some_and(|k| {
                            named.as_ref().is_none_or(|n| k.text.has_name(n))
                                && k.printed.as_ref().is_some_and(|ch| filter.matches(ch))
                        })
                    })
                    .count() as u32
            }
            lower::Amount::ThatMuch => at.amount.unwrap_or(0),
            lower::Amount::PaidX => match at.paid.as_ref().and_then(|p| p.x) {
                Some(n) => n,
                None => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "an X no payment set",
                                "reads the X of a \"you may pay {X}\" not paid",
                            ),
                        });
                    0
                }
            },
            lower::Amount::CycledX => match at.amount {
                Some(n) => n,
                // A cycling cost with no {X} sets none: its controller
                // would choose one (CR 107.3f), which the engine doesn't
                // ask.
                None => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "an X no cycling cost set",
                                "reads the X of a cycling cost with no {X}",
                            ),
                        });
                    0
                }
            },
            lower::Amount::CastSpellManaValue => match at.amount {
                Some(n) => n,
                None => {
                    self.refuse_reading(at, "the mana value of the spell cast");
                    0
                }
            },
            lower::Amount::Times(k, n) => k * self.amount(at, *n),
            lower::Amount::ThatPlayerControls(f) => {
                let all = self.characteristics();
                self.objects_on(at, &lower::On::Each(f))
                    .into_iter()
                    .filter(|o| at.player.is_some_and(|q| all[o].controller == q))
                    .count() as u32
            }
            lower::Amount::CountersOnItself(kind) => {
                at.object.map_or(0, |o| self.counters_on(o, &kind))
            }
            // CR 107.1b: a negative power or toughness gains or loses no life. One with none, or that the engine has no
            // record of, is refused.
            lower::Amount::PowerOf(o) => match self.now_or_last(at, o).and_then(|c| c.pt) {
                Some(p) => p.power.max(0) as u32,
                None => {
                    self.refuse_reading(at, "power");
                    0
                }
            },
            lower::Amount::ToughnessOf(o) => match self.now_or_last(at, o).and_then(|c| c.pt) {
                Some(p) => p.toughness.max(0) as u32,
                None => {
                    self.refuse_reading(at, "toughness");
                    0
                }
            },
            lower::Amount::TargetCardManaValue(s) => {
                // The card's own face, never the copiable values it took
                // on entering: what it was in the graveyard (CR 608.2h,
                // 707.2).
                let printed = match at.targets.get(s).copied().flatten() {
                    Some(Target::Card(c)) => self.cards[c.0 as usize]
                        .face
                        .up()
                        .and_then(|k| k.printed.as_ref()),
                    _ => None,
                };
                match printed {
                    Some(ch) => ch.mana_value,
                    // A target gone does nothing (CR 608.2b), but an
                    // amount of it can't be read as anything.
                    None => {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "the mana value of a target card gone or unknown",
                                    "reads the mana value of a target card it can't see",
                                ),
                            });
                        0
                    }
                }
            }
            lower::Amount::ManaValueOfObj(o) => match self.now_or_last(at, o) {
                Some(c) => c.mana_value,
                None => {
                    self.refuse_reading(at, "mana value");
                    0
                }
            },
            lower::Amount::ManaValueOf(s) => match at.found.get(&s).map(Vec::as_slice) {
                Some([c]) => self
                    .known(*c)
                    .and_then(|k| k.printed.as_ref())
                    .map_or(0, |ch| ch.mana_value),
                _ => 0,
            },
        }
    }

    /// An amount an "if" compares, signed: a negative power is compared
    /// as it is (CR 107.1b). `None` if it is of a target illegal now,
    /// which can't be found (CR 608.2b); one of an object the engine has
    /// no record of is refused.
    fn compared(&self, at: &Resuming, n: lower::Amount) -> Option<i64> {
        // CR 115.6: an "up to one" left empty is no target, and nothing
        // is read of it, as of an illegal one.
        let illegal = |o: Obj| matches!(o, Obj::Target(s) if matches!(at.targets[s], None | Some(Target::Nothing)));
        let pt = |o: Obj, what: &str| {
            if illegal(o) {
                return None;
            }
            let pt = self.now_or_last(at, o).and_then(|c| c.pt);
            if pt.is_none() {
                self.refuse_reading(at, what);
            }
            Some(pt.map_or((0, 0), |p| (p.power, p.toughness)))
        };
        Some(match n {
            lower::Amount::PowerOf(o) => i64::from(pt(o, "power")?.0),
            lower::Amount::ToughnessOf(o) => i64::from(pt(o, "toughness")?.1),
            lower::Amount::ManaValueOfObj(o) if illegal(o) => return None,
            n => i64::from(self.amount(at, n)),
        })
    }

    /// Refuse an instruction that reads `what` of an object the engine has
    /// no record of, rather than read it as 0.
    fn refuse_reading(&self, at: &Resuming, what: &str) {
        self.unknowable
            .borrow_mut()
            .get_or_insert_with(|| Rejected::Refused {
                card: self
                    .face_name(at.what.card())
                    .unwrap_or("an instruction")
                    .to_string(),
                refusal: Unrunnable::new(
                    format!("the {what} of what has none"),
                    format!("reads the {what} of an object with none it knows"),
                ),
            });
    }

    /// The permanent an instruction names, if it is still on the
    /// battlefield: one that left is a new object, and the instruction
    /// does nothing to it (CR 400.7).
    fn object(&self, at: &Resuming, on: Obj) -> Option<ObjectId> {
        self.named(at, on)
            .filter(|o| self.permanents.contains_key(o))
    }

    /// The tapped permanents `on` matches, which only can be untapped (CR
    /// 701.26b).
    fn untappable(&self, at: &Resuming, on: &lower::On) -> Vec<ObjectId> {
        self.objects_on(at, on)
            .into_iter()
            .filter(|o| self.permanents.get(o).is_some_and(|p| p.tapped))
            .collect()
    }

    /// The permanents an instruction acts on: the one it names, if it is
    /// still there, or each the filter matches now, read from the
    /// ability's source; a spell's, off the battlefield, is its card with
    /// its controller (CR 608.2h).
    fn objects_on(&self, at: &Resuming, on: &lower::On) -> Vec<ObjectId> {
        match on {
            lower::On::One(o) => self.object(at, *o).into_iter().collect(),
            // An illegal target (CR 608.2b), or none chosen (CR 115.6), is
            // no object.
            lower::On::Targets(slots) => slots
                .iter()
                .filter_map(|s| self.object(at, Obj::Target(*s)))
                .collect(),
            // CR 603.7c: those still on the battlefield, the same objects.
            lower::On::Made(s) => at
                .objects
                .get(s)
                .into_iter()
                .flatten()
                .copied()
                .filter(|o| self.permanents.contains_key(o))
                .collect(),
            lower::On::EachCounted { each, counters } => self
                .objects_on(at, each)
                .into_iter()
                .filter(|o| counters.iter().all(|c| self.has_counter(*o, c)))
                .collect(),
            lower::On::EachWithManaValue { filter, cmp, n } => {
                let n = self.amount(at, (**n).clone());
                let mut preds = filter.0.clone();
                preds.push(Pred::ManaValue(*cmp, n));
                self.objects_on(at, &lower::On::Each(Filter(preds)))
            }
            lower::On::Each(f) => {
                let all = self.characteristics();
                let here = at.object.filter(|o| all.contains_key(o));
                let mut card = self.known(at.what.card()).and_then(|k| k.printed.clone());
                if let Some(c) = &mut card {
                    c.controller = at.controller;
                }
                let Some(source_chars) = here.map(|o| &all[&o]).or(card.as_ref()) else {
                    return Vec::new();
                };
                let source = here.unwrap_or(ObjectId(u32::MAX));
                all.iter()
                    .filter(|(o, c)| {
                        f.matches(&Seen {
                            id: **o,
                            chars: c,
                            source,
                            source_chars,
                            source_attached_to: here
                                .and_then(|s| self.battlefield.objects[&s].attached_to),
                            source_chosen: here
                                .and_then(|s| self.battlefield.objects[&s].chosen_type.as_ref()),
                            token: self.battlefield.objects[*o].token,
                            attacking: self.battlefield.attacking.contains(*o),
                            blocking: self.battlefield.blocking.contains(*o),
                            source_defending: self.defending(source),
                        })
                    })
                    .map(|(o, _)| *o)
                    .collect()
            }
        }
    }

    /// The object an instruction names, whether or not it is still there.
    fn named(&self, at: &Resuming, on: Obj) -> Option<ObjectId> {
        match on {
            Obj::Itself => at.object,
            Obj::Triggering => at.triggering,
            Obj::Sacrificed => at.paid.as_ref().and_then(|p| p.sacrificed),
            Obj::Target(s) => match at.targets[s] {
                Some(Target::Object(o)) => Some(o),
                _ => None,
            },
            Obj::Found(s) => match at.found.get(&s).map(Vec::as_slice) {
                Some([c]) => self
                    .permanents
                    .iter()
                    .find(|(_, p)| p.card == *c)
                    .map(|(o, _)| *o),
                _ => None,
            },
        }
    }

    /// What an object an instruction names is, or was as it last existed
    /// (CR 608.2h).
    /// The player a trigger event names, as its ability resolves. None
    /// only for a permanent neither on the battlefield nor ever left it,
    /// which no event names.
    fn event_player(&self, e: EventPlayer) -> Option<PlayerId> {
        match e {
            EventPlayer::Is(q) => Some(q),
            EventPlayer::ControllerOf(o) => self
                .characteristics()
                .get(&o)
                .map(|c| c.controller)
                .or_else(|| self.last_known.get(&o).map(|l| l.chars.controller)),
        }
    }

    fn now_or_last(&self, at: &Resuming, on: Obj) -> Option<Chars> {
        let o = self.named(at, on)?;
        self.characteristics()
            .remove(&o)
            .or_else(|| self.last_known.get(&o).map(|l| l.chars.clone()))
    }

    /// Who deals a resolving instruction's damage: its permanent, as
    /// `source_of` reads it, or else its card, a spell.
    fn dealt_from(&self, at: &Resuming) -> DealtFrom {
        match at.object {
            Some(o) => self.object_dealt_from(Some(o)),
            None => DealtFrom {
                object: None,
                card: Some(at.what.card()),
            },
        }
    }

    /// A permanent as a source of damage, as it is or last existed.
    fn object_dealt_from(&self, object: Option<ObjectId>) -> DealtFrom {
        let card = object.and_then(|o| {
            self.permanents
                .get(&o)
                .map(|p| p.card)
                .or_else(|| self.last_known.get(&o).map(|l| l.card))
        });
        DealtFrom { object, card }
    }

    /// The one player or permanent `to` names, if it still can be dealt
    /// damage: a permanent gone is dealt none (CR 400.7).
    fn dealt_to(&self, at: &Resuming, p: PlayerId, to: DamageTo) -> Option<Target> {
        match to {
            DamageTo::Each(_)
            | DamageTo::EachPlayer
            | DamageTo::EachOpponent
            | DamageTo::EachAnd { .. }
            | DamageTo::Targets(_) => {
                unreachable!("each is dealt at once, not to one")
            }
            DamageTo::You => Some(Target::Player(p)),
            DamageTo::EventPlayer => at.player.map(Target::Player),
            DamageTo::ControllerOf(o) => self
                .now_or_last(at, o)
                .map(|c| Target::Player(c.controller)),
            DamageTo::Target(s) => at.targets[s],
            DamageTo::Itself => at
                .object
                .filter(|o| self.permanents.contains_key(o))
                .map(Target::Object),
            DamageTo::Attacked => at
                .object
                .and_then(|o| self.combat.as_ref()?.attackers.get(&o).copied())
                .map(Target::Player),
        }
    }

    /// What the resolving spell or ability's source is now, or as it last
    /// existed (CR 113.7a).
    /// A spell is its card, controlled by the player who cast it (CR
    /// 112.2), not the printed characteristics' placeholder controller.
    fn source_of(&self, at: &Resuming) -> Option<Chars> {
        let now = at.object.and_then(|o| {
            self.characteristics()
                .remove(&o)
                .or_else(|| self.last_known.get(&o).map(|l| l.chars.clone()))
        });
        now.or_else(|| {
            let mut printed = self.known(at.what.card())?.printed.clone()?;
            printed.controller = at.controller;
            Some(printed)
        })
    }

    /// The legal choices of a source of damage `of` matches (CR 609.7a):
    /// the permanents, then the cards of the other objects a player may
    /// choose: spells on the stack, the sources off the battlefield of
    /// abilities on the stack, and what is in the command zone. The
    /// other objects CR 609.7a names, those a target, a shield waiting
    /// or a delayed trigger refers to off the battlefield, aren't listed:
    /// a line choosing one diverges by name. One whose characteristics no one knows is among the others,
    /// as it may match.
    fn damage_sources(&self, of: &Filter) -> (Vec<ObjectId>, Vec<CardId>) {
        let sources = self
            .characteristics()
            .into_iter()
            .filter(|(_, c)| of.matches_card(c))
            .map(|(o, _)| o)
            .collect();
        let off_battlefield = self.stack.iter().filter_map(|o| match *o {
            StackObject::Spell { card, .. } => Some((card, None)),
            StackObject::Trigger { source, object, .. }
            | StackObject::Ability { source, object, .. } => {
                // A permanent still there is among `sources`.
                (!object.is_some_and(|o| self.permanents.contains_key(&o)))
                    .then_some((source, object))
            }
        });
        let commanders = self.command.iter().map(|c| (*c, None));
        let elsewhere: BTreeSet<CardId> = off_battlefield
            .chain(commanders)
            .filter(|(card, object)| {
                self.source_chars(*card, *object)
                    .is_none_or(|c| of.matches_card(&c))
            })
            .map(|(card, _)| card)
            .collect();
        (sources, elsewhere.into_iter().collect())
    }

    /// A spell's or ability's source, for what its quality is (CR
    /// 702.16b): the permanent, as it is now or last existed (CR 113.7a),
    /// or the card itself, a spell on the stack having its card's
    /// characteristics.
    fn source_chars(&self, card: CardId, object: Option<ObjectId>) -> Option<Chars> {
        object
            .and_then(|o| {
                self.characteristics()
                    .remove(&o)
                    .or_else(|| self.last_known.get(&o).map(|l| l.chars.clone()))
            })
            .or_else(|| self.known(card).and_then(|k| k.printed.clone()))
    }

    /// `n` damage a source `by` controls would deal, as the replacement
    /// effects doubling it make it (CR 614.1a). The affected player or
    /// controller would choose their order (CR 616.1), but the engine's
    /// damage replacements only multiply and its prevention prevents all
    /// of it, so every order deals the same.
    fn replaced_damage(&self, by: PlayerId, n: u32) -> u32 {
        self.damage_multipliers
            .iter()
            .filter(|(p, _)| *p == by)
            .fold(n, |n, (_, k)| n.saturating_mul(*k))
    }

    /// Damage from one source, dealt at once (CR 120.3): a player loses
    /// that much life, a creature has it marked; lifelink gains the
    /// source's controller the total (CR 702.15b), and deathtouch makes it
    /// lethal (CR 702.2b).
    /// The permanents dealt damage, and how much, are returned for what
    /// waits for it to trigger.
    fn deal(
        &mut self,
        source: Option<&Chars>,
        from: DealtFrom,
        controller: PlayerId,
        hits: &[(Target, u32)],
    ) -> Dealt {
        let has = |k: Keyword| source.is_some_and(|c| c.has(k));
        let now = self.characteristics();
        let mut total = 0;
        let mut dealt = Dealt::default();
        let by = source.map_or(controller, |c| c.controller);
        for (to, n) in hits {
            let n = &self.replaced_damage(by, *n);
            // CR 702.16e: damage from a source with the quality is
            // prevented.
            // CR 615.12: none, while damage can't be prevented.
            let prevented = !self.unpreventable
                && match (to, source) {
                    (Target::Object(o), s) => {
                        s.is_some_and(|s| now.get(o).is_some_and(|c| c.protected_from(s)))
                            // CR 615.1, 615.6.
                            || self
                                .shields
                                .iter()
                                .any(|sh| sh.to && !sh.combat_only && sh.of == *o)
                    }
                    // CR 615.1a.
                    (Target::Player(q), _) => self.you_have(*q, ForYou::PreventAllDamage),
                    _ => false,
                };
            // CR 609.7b, 615.9: a shield on the source chosen, if it still
            // matches, used up only by damage it prevents.
            let shield = match (to, from.object, source) {
                (Target::Player(q), Some(id), Some(c)) if !self.unpreventable && *n > 0 => self
                    .next_shields
                    .iter()
                    .position(|sh| sh.to == *q && sh.source == id && sh.of.matches_card(c)),
                _ => None,
            };
            // CR 616.1e: with another prevention applying too, the player
            // dealt the damage chooses which applies first, and so whether
            // the shield is used up, which the engine doesn't ask.
            if let (true, Some(_)) = (prevented, shield) {
                self.unknowable
                    .borrow_mut()
                    .get_or_insert_with(|| Rejected::Refused {
                        card: from
                            .card
                            .and_then(|c| self.face_name(c))
                            .unwrap_or("a source")
                            .to_string(),
                        refusal: Unrunnable::new(
                            "a next-damage shield beside another prevention",
                            "its damage is prevented by a shield on it and by another \
                             prevention effect, and the player dealt it chooses which applies",
                        ),
                    });
            }
            let prevented = prevented || shield.map(|k| self.next_shields.remove(k)).is_some();
            // Only a player or a permanent is dealt damage: an "up to one
            // target" left empty (CR 115.6) or a permanent gone is dealt
            // none, so lifelink and "deals damage" don't count it.
            let there = match to {
                Target::Player(_) => true,
                Target::Object(o) => self.permanents.contains_key(o),
                Target::Spell(_) | Target::Ability(_) | Target::Card(_) | Target::Nothing => false,
            };
            if prevented && *n > 0 && there {
                self.prevented.push_back(Prevented {
                    source: from.card,
                    to: *to,
                    amount: *n,
                });
            }
            if *n == 0 || prevented || !there {
                continue;
            }
            total += n;
            match to {
                // CR 120.3a.
                Target::Player(q) => {
                    self.lose_life(*q, *n);
                    dealt.players.insert(*q);
                }
                Target::Object(o) => {
                    // CR 120.3h: damage to a battle removes that many
                    // defense counters.
                    if now.get(o).is_some_and(|c| c.is(CardType::Battle)) {
                        self.battlefield
                            .remove_counters(*o, &Counter::named("defense"), *n);
                    }
                    // CR 120.3c: to a planeswalker, that many loyalty
                    // counters.
                    if now.get(o).is_some_and(|c| c.is(CardType::Planeswalker)) {
                        self.battlefield
                            .remove_counters(*o, &Counter::loyalty(), *n);
                    }
                    // CR 120.3e: marked only on a creature, so a planeswalker
                    // that becomes one later in the turn has none.
                    let creature = now.get(o).is_some_and(|c| c.is(CardType::Creature));
                    if let Some(perm) = self.permanents.get_mut(o) {
                        if creature {
                            perm.damage += n;
                            perm.deathtouched |= has(Keyword::Deathtouch);
                        }
                        *dealt.objects.entry(*o).or_insert(0) += n;
                    }
                }
                // No instruction deals damage to a spell, an ability or
                // a card.
                Target::Spell(_) | Target::Ability(_) | Target::Card(_) | Target::Nothing => {}
            }
        }
        if has(Keyword::Lifelink) {
            let controller = source.map_or(controller, |c| c.controller);
            self.gain_life(controller, total);
        }
        dealt.total = total;
        dealt
    }

    /// What waits for damage dealt at once triggers: a permanent dealt
    /// some, and the permanent `by` that dealt it to each player.
    fn damage_triggers(
        &mut self,
        hit: Dealt,
        by: Option<ObjectId>,
        combat: bool,
        controller: PlayerId,
    ) {
        if let Some(source) = by.filter(|_| hit.total > 0) {
            self.trigger_on(Event::DealtBy {
                source,
                amount: hit.total,
            });
        }
        // A permanent source's controller is read again as the trigger
        // resolves; a spell's, or a source gone, is the one it had.
        let source_controller = by.map_or(EventPlayer::Is(controller), EventPlayer::ControllerOf);
        for (&object, &amount) in &hit.objects {
            self.trigger_on(Event::DamagedBy {
                object,
                by: source_controller,
                amount,
            });
        }
        if !hit.objects.is_empty() {
            self.trigger_on(Event::Damaged(hit.objects));
        }
        for player in hit.players {
            if let Some(source) = by {
                self.trigger_on(Event::DamagedPlayer {
                    source,
                    player,
                    combat,
                });
            }
            self.trigger_on(Event::PlayerDamaged { player, controller });
        }
    }

    /// CR 601.2, 602.2b: an X announced that leaves a target slot with
    /// no legal choice, as Repeal's at an X no nonland permanent's mana
    /// value is, makes the casting illegal, so it isn't an answer.
    fn x_leaves_targets(
        &self,
        slots: &[TargetSpec],
        p: PlayerId,
        source: Option<&Chars>,
        object: Option<ObjectId>,
        x: u32,
    ) -> bool {
        slots.iter().all(|s| {
            !self
                .legal_targets(s, p, source, object, TargetX::Set(Some(x)))
                .is_empty()
        })
    }

    /// The X announced for the spell or ability on top of the stack whose
    /// targets are being chosen (CR 601.2b–c, 602.2b); a trigger has none.
    fn choosing_x(&self, choosing: &Choosing) -> TargetX {
        match (choosing, self.stack.back()) {
            (Choosing::Spell { .. }, Some(StackObject::Spell { x, .. }))
            | (Choosing::Ability { .. }, Some(StackObject::Ability { x, .. })) => TargetX::Set(*x),
            _ => TargetX::Set(None),
        }
    }

    /// Every legal choice for a target slot of a spell or ability `p`
    /// controls (CR 115.1, 115.4): players still in the game, and
    /// permanents. Nothing on the engine's battlefield has hexproof, shroud
    /// or protection, which are refused as they are read.
    /// `object` is the source's permanent, if it is one: "defending player"
    /// is the player it is attacking (CR 508.5).
    /// `x` is what a target "with mana value X" compares with.
    fn legal_targets(
        &self,
        spec: &TargetSpec,
        p: PlayerId,
        source: Option<&Chars>,
        object: Option<ObjectId>,
        x: TargetX,
    ) -> Vec<Target> {
        // CR 115.4, 702.11c: a player with hexproof can't be the target
        // of an opponent's spell or ability; CR 702.18a: one with shroud
        // can't be anyone's.
        let players = || {
            (0..self.players.len())
                .map(|q| PlayerId(q as u8))
                .filter(|q| {
                    !self.player(*q).left
                        && (*q == p || !self.you_have(*q, ForYou::Hexproof))
                        && !self.you_have(*q, ForYou::Shroud)
                })
        };
        // CR 702.16b: not a permanent with protection from the source;
        // CR 702.18a, 702.11b: nor one with shroud, nor with hexproof
        // unless its controller's.
        let permanents = |f: &dyn Fn(ObjectId, &Chars) -> bool| -> Vec<Target> {
            self.characteristics()
                .into_iter()
                .filter(|(o, c)| {
                    f(*o, c)
                        && !source.is_some_and(|s| c.protected_from(s))
                        && !c.has(Keyword::Shroud)
                        && !(c.has(Keyword::Hexproof) && c.controller != p)
                })
                .map(|(o, _)| Target::Object(o))
                .collect()
        };
        match spec {
            TargetSpec::Player { opponent } => players()
                .filter(|q| !opponent || *q != p)
                .map(Target::Player)
                .collect(),
            TargetSpec::Permanent(filter) => permanents(&|o, c| {
                filter.0.iter().all(|pred| match pred {
                    Pred::YouControl => c.controller == p,
                    // CR 508.1k: an attacking creature, from combat.
                    Pred::Attacking => self.battlefield.attacking.contains(&o),
                    Pred::AttackingOrBlocking => {
                        self.battlefield.attacking.contains(&o)
                            || self.battlefield.blocking.contains(&o)
                    }
                    Pred::OpponentsControl => c.controller != p,
                    Pred::DefendingControls => {
                        object.and_then(|o| self.defending(o)) == Some(c.controller)
                    }
                    // "Other": not the permanent whose enters trigger it
                    // is, the only reading lowered (`lower`'s `own_enters`).
                    Pred::Other => object.is_some_and(|s| s != o),
                    Pred::Counter(c) => self.has_counter(o, c),
                    other => Filter(vec![other.clone()]).matches_card(c),
                })
            }),
            TargetSpec::PermanentManaValueX { filter, cmp } => {
                let filter = match x {
                    TargetX::Unannounced => filter.clone(),
                    TargetX::Set(Some(x)) => {
                        let mut f = filter.clone();
                        f.0.push(Pred::ManaValue(*cmp, x));
                        f
                    }
                    // An X no cost set: 0 for an {X} spell cast without
                    // paying it (CR 107.3b), which the engine doesn't
                    // set yet, refused as `amount`'s X is.
                    TargetX::Set(None) => {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: "a spell or ability".into(),
                                refusal: Unrunnable::new(
                                    "a target with mana value X no cost set",
                                    "reads an X that no cost it was cast for set",
                                ),
                            });
                        return Vec::new();
                    }
                };
                self.legal_targets(&TargetSpec::Permanent(filter), p, source, object, x)
            }
            TargetSpec::Any => players()
                .map(Target::Player)
                .chain(permanents(&|_, c| {
                    c.is(CardType::Creature)
                        || c.is(CardType::Planeswalker)
                        || c.is(CardType::Battle)
                }))
                .collect(),
            TargetSpec::PlayerOrPlaneswalker => players()
                .map(Target::Player)
                .chain(permanents(&|_, c| c.is(CardType::Planeswalker)))
                .collect(),
            // CR 115.5: a spell can't target itself, and the one whose
            // mode or targets are being chosen is on top of the stack.
            TargetSpec::Spell(filter) => {
                let casting = match &self.waiting {
                    Waiting::Targets {
                        card,
                        choosing: Choosing::Spell { .. },
                        ..
                    }
                    | Waiting::Mode { card, .. } => Some(*card),
                    _ => None,
                };
                self.stack
                    .iter()
                    .filter_map(|o| match o {
                        StackObject::Spell { card, .. }
                            if Some(*card) != casting
                                && self.spell_chars(*card).is_some_and(|c| filter.matches(&c)) =>
                        {
                            Some(Target::Spell(*card))
                        }
                        _ => None,
                    })
                    .collect()
            }
            // As `Spell`, of a spell with one target slot that holds one.
            TargetSpec::SpellWithSingleTarget(filter) => self
                .legal_targets(&TargetSpec::Spell(filter.clone()), p, source, object, x)
                .into_iter()
                .filter(|t| {
                    self.stack.iter().any(|o| {
                        matches!(o, StackObject::Spell { card, targets, .. }
                            if Target::Spell(*card) == *t
                                && matches!(targets.as_slice(), [only] if *only != Target::Nothing))
                    })
                })
                .collect(),
            // CR 115.5: an ability choosing its targets is on the stack
            // already, and can't be its own.
            TargetSpec::Ability {
                activated,
                triggered,
            } => {
                let choosing = match &self.waiting {
                    Waiting::Targets {
                        choosing: Choosing::Ability { .. },
                        ..
                    } => match self.stack.back() {
                        Some(StackObject::Ability { seq, .. }) => Some(*seq),
                        _ => None,
                    },
                    _ => None,
                };
                self.stack
                    .iter()
                    .filter_map(|o| match o {
                        StackObject::Ability { seq, .. } if *activated => Some(*seq),
                        StackObject::Trigger { seq, .. } if *triggered => Some(*seq),
                        _ => None,
                    })
                    .filter(|seq| Some(*seq) != choosing)
                    .map(Target::Ability)
                    .collect()
            }
            TargetSpec::GraveyardCard { filter, whose } => {
                let cards: Vec<CardId> = (0..self.players.len())
                    .map(|q| PlayerId(q as u8))
                    .filter(|q| match whose {
                        lower::Whose::Yours => *q == p,
                        lower::Whose::Opponents => *q != p,
                        lower::Whose::Each => true,
                    })
                    .flat_map(|q| self.player(q).graveyard.iter().copied())
                    .collect();
                let legal: Vec<Target> = cards
                    .iter()
                    .copied()
                    .filter(|c| {
                        self.known(*c)
                            .and_then(|k| k.printed.as_ref())
                            .is_some_and(|ch| filter.matches(ch))
                    })
                    .map(Target::Card)
                    .collect();
                // With none it can see, whether there is a target at all
                // (CR 601.2c, 603.3d) turns on what a hidden one is.
                if legal.is_empty() {
                    self.unread(
                        cards,
                        "a spell or ability",
                        "a target card in a graveyard no one named",
                    );
                }
                legal
            }
            // Every graveyard's: whose it must be is the answer's other
            // slot (`coheres`).
            TargetSpec::GraveyardCardOf { filter, .. } => {
                let cards: Vec<CardId> = (0..self.players.len())
                    .flat_map(|q| self.players[q].graveyard.iter().copied())
                    .collect();
                let legal: Vec<Target> = cards
                    .iter()
                    .copied()
                    .filter(|c| {
                        self.known(*c)
                            .and_then(|k| k.printed.as_ref())
                            .is_some_and(|ch| filter.matches(ch))
                    })
                    .map(Target::Card)
                    .collect();
                if legal.is_empty() {
                    self.unread(
                        cards,
                        "a spell or ability",
                        "a target card in a graveyard no one named",
                    );
                }
                legal
            }
            TargetSpec::UpToOne(spec) => {
                let mut legal = self.legal_targets(spec, p, source, object, x);
                legal.push(Target::Nothing);
                legal
            }
            // Which others its word's slots hold is `coheres`'s.
            TargetSpec::OfWord { spec, .. } => self.legal_targets(spec, p, source, object, x),
        }
    }

    /// The slots and damage of the instruction dividing damage among the
    /// targets of `spell` on the stack, if it has one.
    fn divides(&self, spell: CardId) -> Option<(Vec<usize>, u32)> {
        let mode = self.stack.iter().rev().find_map(|o| match o {
            StackObject::Spell { card, mode, .. } if *card == spell => Some(*mode),
            _ => None,
        })?;
        let program = self.runs_of(spell).spell.as_ref()?.program(mode)?;
        // One at most (`lower`'s `Scope::divides`), modes joined too.
        program.effects.iter().find_map(|e| match e {
            Effect::DamageDivided { slots, n } => Some((slots.clone(), *n)),
            _ => None,
        })
    }

    /// The targets chosen in `slots` for the spell on top of the stack,
    /// in slot order, those left empty aside.
    fn divided_among(&self, slots: &[usize]) -> Vec<Target> {
        let Some(StackObject::Spell { targets, .. }) = self.stack.back() else {
            return Vec::new();
        };
        slots
            .iter()
            .filter_map(|s| targets.get(*s))
            .filter(|t| **t != Target::Nothing)
            .copied()
            .collect()
    }

    /// Records `amounts`, one for each target chosen in `slots` in order,
    /// as `spell`'s division, by slot.
    fn divide(&mut self, spell: CardId, slots: &[usize], amounts: &[u32]) {
        let targets = match self.stack.back() {
            Some(StackObject::Spell { targets, .. }) => targets.clone(),
            _ => unreachable!("the spell is on top"),
        };
        let mut amounts = amounts.iter();
        let by_slot = slots
            .iter()
            .map(|s| match targets.get(*s) {
                Some(Target::Nothing) | None => 0,
                Some(_) => *amounts.next().expect("an amount for each target"),
            })
            .collect();
        self.divided.insert(spell, by_slot);
    }

    /// What no one slot's legal targets say: a card "from their
    /// graveyard" is in the graveyard of the player chosen for "target
    /// player", and the slots of one word "target" hold no object twice
    /// (CR 601.2c).
    fn coheres(&self, slots: &[TargetSpec], chosen: &[Target]) -> bool {
        // CR 601.2c: an object chosen once for each word "target".
        let of_word = |s: &TargetSpec| match s {
            TargetSpec::OfWord { word, .. } => Some(*word),
            TargetSpec::UpToOne(inner) => match &**inner {
                TargetSpec::OfWord { word, .. } => Some(*word),
                _ => None,
            },
            _ => None,
        };
        let twice = slots.iter().zip(chosen).enumerate().any(|(k, (s, t))| {
            *t != Target::Nothing
                && of_word(s).is_some_and(|w| {
                    slots[..k]
                        .iter()
                        .zip(chosen)
                        .any(|(s2, t2)| of_word(s2) == Some(w) && t2 == t)
                })
        });
        if twice {
            return false;
        }
        let of = |s: &TargetSpec| match s {
            TargetSpec::GraveyardCardOf { player, word, .. } => Some((*player, *word)),
            TargetSpec::UpToOne(inner) => match &**inner {
                TargetSpec::GraveyardCardOf { player, word, .. } => Some((*player, *word)),
                _ => None,
            },
            _ => None,
        };
        slots.iter().zip(chosen).enumerate().all(|(k, (s, t))| {
            let Some((player, word)) = of(s) else {
                return true;
            };
            let Target::Card(c) = t else {
                return true;
            };
            let theirs = match chosen.get(player) {
                Some(Target::Player(q)) => self.player(*q).graveyard.contains(c),
                _ => false,
            };
            let again = slots[..k]
                .iter()
                .zip(chosen)
                .any(|(s2, t2)| of(s2).is_some_and(|(_, w)| w == word) && t2 == t);
            theirs && !again
        })
    }

    /// CR 603.3b: the triggered abilities waiting, the active player's
    /// first, then each other player's in turn order, each player's in the
    /// order they choose. Whether any went on the stack, or the game now
    /// waits on a choice.
    fn put_triggers(&mut self, then: PlayerId) -> Put {
        let mut put = Put::Nothing;
        let n = self.players.len();
        for k in 0..n {
            let p = PlayerId(((self.active.0 as usize + k) % n) as u8);
            loop {
                let mine: Vec<Pending> = self
                    .pending
                    .iter()
                    .filter(|t| t.controller == p)
                    .copied()
                    .collect();
                let Some(first) = mine.first().copied() else {
                    break;
                };
                if mine.len() > 1 && !first.ordered {
                    self.pending.keep(|t| t.controller != p);
                    self.waiting = Waiting::Order {
                        player: p,
                        pending: mine,
                        then,
                    };
                    return Put::Waiting;
                }
                let at = self
                    .pending
                    .iter()
                    .position(|t| *t == first)
                    .expect("pending");
                self.pending.remove(at);
                // CR 603.3c, 700.2b: a modal one's mode is announced first,
                // one whose targets can't be chosen can't be; with none
                // it is removed from the stack.
                if let TriggerOf::Printed(side, n) = first.ability {
                    if self.face_runs(first.source, side).triggered[&n]
                        .modes
                        .is_some()
                    {
                        if self.choosable_trigger_modes(&first).is_empty() {
                            continue;
                        }
                        self.waiting = Waiting::TriggerMode {
                            pending: first,
                            then,
                        };
                        return Put::Waiting;
                    }
                }
                let slots = self
                    .program(Instructions::Triggered(first.source, first.ability))
                    .targets
                    .clone();
                if slots.is_empty() {
                    let warded = match first.ability {
                        TriggerOf::Ward(k) => vec![self.wards[k as usize].1],
                        _ => Vec::new(),
                    };
                    self.push_trigger(first, warded);
                    put = Put::Some;
                    continue;
                }
                // CR 603.3d: one with a target slot nothing can fill is
                // removed from the stack.
                let source = self.source_chars(first.source, first.object);
                if slots.iter().any(|s| {
                    self.legal_targets(
                        s,
                        first.controller,
                        source.as_ref(),
                        first.object,
                        TargetX::Set(None),
                    )
                    .is_empty()
                }) {
                    continue;
                }
                self.waiting = Waiting::Targets {
                    player: first.controller,
                    card: first.source,
                    slots,
                    choosing: Choosing::Trigger {
                        pending: first,
                        then,
                    },
                };
                return Put::Waiting;
            }
        }
        put
    }

    fn push_trigger(&mut self, t: Pending, targets: Vec<Target>) {
        self.abilities += 1;
        self.stack.push_back(StackObject::Trigger {
            source: t.source,
            object: t.object,
            ability: t.ability,
            controller: t.controller,
            targets,
            triggering: t.triggering,
            amount: t.amount,
            player: t.player,
            exiled: t.exiled,
            seq: self.abilities,
        });
        self.became_targets();
    }

    /// CR 702.21a: the spell or ability just put on the stack, its targets
    /// chosen, becomes the target of each permanent it targets, and each
    /// ward of one an opponent of its controller controls triggers. Ward's
    /// "counter that spell or ability" needs no target, so the warded
    /// spell or ability is put in its slot as it is made.
    fn became_targets(&mut self) {
        if let Some(k) = self.stack.len().checked_sub(1) {
            self.became_targets_of(k);
        }
    }

    /// As `became_targets`, of the spell or ability `k`th on the stack.
    fn became_targets_of(&mut self, k: usize) {
        let Some(top) = self.stack.get(k) else {
            return;
        };
        let (of, controller, targets) = match top {
            StackObject::Spell {
                card,
                controller,
                targets,
                ..
            } => (Target::Spell(*card), *controller, targets.clone()),
            StackObject::Ability {
                seq,
                controller,
                targets,
                ..
            }
            | StackObject::Trigger {
                seq,
                controller,
                targets,
                ..
            } => (Target::Ability(*seq), *controller, targets.clone()),
        };
        // An object targeted in two slots of one spell or ability became
        // a target in one event, so it triggers once (CR 603.2c), as the
        // rulings on ward and heroic have it.
        let mut seen = BTreeSet::new();
        let targeted: Vec<ObjectId> = targets
            .iter()
            .filter_map(|t| match t {
                Target::Object(o) => Some(*o),
                _ => None,
            })
            .filter(|o| seen.insert(*o))
            .collect();
        for o in &targeted {
            self.trigger_on(Event::BecameTarget {
                object: *o,
                spell: matches!(of, Target::Spell(_)),
                controller,
            });
        }
        let all = self.characteristics();
        for o in targeted {
            let Some(c) = all.get(&o) else { continue };
            if c.controller == controller {
                continue;
            }
            for a in &c.abilities {
                let Ability::Keyword(Keyword::Ward(cost)) = a else {
                    continue;
                };
                let otherwise = vec![Effect::Counter(0)];
                let unless = match *cost {
                    WardCost::Mana(n) => Effect::Unless {
                        who: Who::EventPlayer,
                        cost: lower::UnlessCost::Mana(ManaCost {
                            generic: n,
                            shards: Vec::new(),
                        }),
                        otherwise,
                    },
                    WardCost::Life(n) => Effect::UnlessLife {
                        who: Who::EventPlayer,
                        life: lower::Amount::N(n),
                        otherwise,
                    },
                    // CR 702.21b: the power as the ward resolves, the
                    // permanent's own, as it last existed if it is gone
                    // (CR 608.2h).
                    WardCost::LifeEqualToPower => Effect::UnlessLife {
                        who: Who::EventPlayer,
                        life: lower::Amount::PowerOf(Obj::Itself),
                        otherwise,
                    },
                };
                self.wards.push_back((
                    Program {
                        targets: Vec::new(),
                        effects: vec![unless],
                    },
                    of,
                ));
                self.pending.push_back(Pending {
                    source: self.permanents[&o].card,
                    object: Some(o),
                    ability: TriggerOf::Ward(self.wards.len() as u32 - 1),
                    controller: c.controller,
                    triggering: None,
                    amount: None,
                    player: Some(EventPlayer::Is(controller)),
                    ordered: false,
                    exiled: None,
                });
            }
        }
    }

    /// The card whose spell or ability is resolving and waits on a choice
    /// its instructions ask for, if any.
    pub fn resolving(&self) -> Option<CardId> {
        let at = match &self.waiting {
            Waiting::Discard {
                then: Some((at, _)),
                ..
            }
            | Waiting::ChooseFromHand { resume: at, .. }
            | Waiting::ExileFromHand { resume: at, .. }
            | Waiting::UntapUpTo { resume: at, .. }
            | Waiting::Scry { resume: at, .. }
            | Waiting::Search { resume: at, .. }
            | Waiting::May { at, .. }
            | Waiting::Reveal { resume: at, .. }
            | Waiting::SeparatePiles { resume: at, .. }
            | Waiting::ChoosePile { resume: at, .. }
            | Waiting::ChooseAmong { resume: at, .. }
            | Waiting::ChooseMatching { resume: at, .. }
            | Waiting::Arrange { resume: at, .. }
            | Waiting::PutFromHand { resume: at, .. }
            | Waiting::ChooseMana { resume: at, .. }
            | Waiting::PayUnless { at, .. }
            | Waiting::DiscardUnless { at, .. }
            | Waiting::SacrificeUnless { at, .. }
            | Waiting::ReturnUnless { at, .. }
            | Waiting::PayLifeOr { at, .. }
            | Waiting::ChooseName { resume: at, .. }
            | Waiting::FromOutside { resume: at, .. }
            | Waiting::ChooseColor { resume: at, .. }
            | Waiting::ChooseDamageSource { resume: at, .. }
            | Waiting::CollectEvidence { resume: at, .. }
            | Waiting::ChangeTarget { resume: at, .. }
            | Waiting::SearchNamed { resume: at, .. }
            | Waiting::Sacrifice {
                then: AfterSacrifice::Resolving(at),
                ..
            }
            | Waiting::ReturnToHand {
                then: AfterReturn::Resolving(at),
                ..
            } => at,
            _ => return None,
        };
        Some(at.what.card())
    }

    /// The creatures attacking, and whom (CR 506.3).
    pub fn attacks(&self) -> Vec<(ObjectId, PlayerId)> {
        self.combat
            .as_ref()
            .map(|c| c.attackers.iter().map(|(a, d)| (*a, *d)).collect())
            .unwrap_or_default()
    }

    /// The creatures blocking, and what each blocks.
    pub fn blocks(&self) -> Vec<(ObjectId, ObjectId)> {
        self.combat
            .as_ref()
            .map(|c| c.blockers.iter().map(|(b, a)| (*b, *a)).collect())
            .unwrap_or_default()
    }

    /// The card whose spell or ability most recently finished resolving.
    pub fn last_resolved(&self) -> Option<CardId> {
        self.last_resolved
    }

    /// Every card whose spell or ability left the stack this game with
    /// every target illegal (CR 608.2b, 608.3b), in order.
    pub fn fizzled(&self) -> &Vector<CardId> {
        &self.fizzled
    }

    /// The permanents' cards a stun counter came off this turn instead of
    /// untapping (CR 122.1d), and their controllers, in order.
    pub fn unstunned(&self) -> &Vector<(PlayerId, CardId)> {
        &self.unstunned
    }

    /// The triggered abilities waiting to be put on the stack.
    pub fn pending(&self) -> &Vector<Pending> {
        &self.pending
    }

    /// Each triggered ability on the battlefield waiting for what
    /// happened triggers (CR 603.2): an enters ability whose filter the
    /// permanent matches, its own included (CR 603.6a); an attacks ability
    /// for each attacker it matches (CR 508.3a), and exalted for one that
    /// attacks alone (CR 506.5); prowess for its controller's spell.
    fn trigger_on(&mut self, event: Event) {
        let all = self.characteristics();
        let mut triggered = Vec::new();
        for (src, chars) in &all {
            let card = self.permanents[src].card;
            let Some(runs) = self.known(card).and_then(|k| k.runs.as_ref().ok()) else {
                continue;
            };
            let seen = |id: ObjectId| Seen {
                id,
                chars: &all[&id],
                source: *src,
                source_chars: chars,
                source_attached_to: self.battlefield.objects[src].attached_to,
                source_chosen: self.battlefield.objects[src].chosen_type.as_ref(),
                token: self.battlefield.objects[&id].token,
                attacking: self.battlefield.attacking.contains(&id),
                blocking: self.battlefield.blocking.contains(&id),
                source_defending: self.defending(*src),
            };
            for (n, t) in &runs.triggered {
                if !chars.abilities.contains(&Ability::Unread(*n))
                    || t.from_graveyard()
                    || t.from_exile()
                {
                    continue;
                }
                let fired = |e: &TriggerEvent| -> Vec<(Option<ObjectId>, Option<u32>)> {
                    match (e, &event) {
                        (TriggerEvent::DealtDamage(f), Event::Damaged(hit)) => hit
                            .iter()
                            .filter(|(id, _)| all.contains_key(*id) && f.matches(&seen(**id)))
                            .map(|(id, n)| (Some(*id), Some(*n)))
                            .collect(),
                        (
                            TriggerEvent::DamagedBySource(f),
                            Event::DamagedBy { object, amount, .. },
                        ) => (all.contains_key(object) && f.matches(&seen(*object)))
                            .then_some((Some(*object), Some(*amount)))
                            .into_iter()
                            .collect(),
                        (
                            TriggerEvent::DealsDamageToPlayer {
                                what,
                                combat,
                                opponent,
                            },
                            Event::DamagedPlayer {
                                source,
                                player,
                                combat: c,
                            },
                        ) if all.contains_key(source)
                            && (*c || !combat)
                            && (!opponent || *player != chars.controller) =>
                        {
                            what.matches(&seen(*source))
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::DealsDamage(f), Event::DealtBy { source, amount }) => {
                            (all.contains_key(source) && f.matches(&seen(*source)))
                                .then_some((None, Some(*amount)))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::TransformsInto(f), Event::Transformed(id))
                        | (TriggerEvent::TurnedFaceUp(f), Event::TurnedFaceUp(id)) => f
                            .matches(&seen(*id))
                            .then_some((Some(*id), None))
                            .into_iter()
                            .collect(),
                        (TriggerEvent::Dies(f), Event::Died(id))
                        | (TriggerEvent::DiesAtOnce(f), Event::Died(id)) => {
                            let dead = |y: ObjectId| {
                                let l = &self.last_known[&y];
                                f.matches(&Seen {
                                    id: y,
                                    chars: &l.chars,
                                    source: *src,
                                    source_chars: chars,
                                    source_attached_to: self.battlefield.objects[src].attached_to,
                                    source_chosen: self.battlefield.objects[src]
                                        .chosen_type
                                        .as_ref(),
                                    token: l.token,
                                    attacking: false,
                                    blocking: false,
                                    source_defending: self.defending(*src),
                                })
                            };
                            // CR 603.2c: "one or more" fires once for the
                            // event, on the first of it the filter matches.
                            let once = !matches!(e, TriggerEvent::DiesAtOnce(_))
                                || self
                                    .died_together
                                    .iter()
                                    .find(|y| dead(**y))
                                    .is_none_or(|y| y == id);
                            (dead(*id) && once)
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::Begins { step, whose }, Event::Begins(s)) => {
                            let mine = chars.controller == self.active;
                            let holds = match whose {
                                lower::Whose::Yours => mine,
                                lower::Whose::Each => true,
                                lower::Whose::Opponents => !mine,
                            };
                            (step == s && holds)
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::Enters(f), Event::Entered(id)) => f
                            .matches(&seen(*id))
                            .then_some((Some(*id), None))
                            .into_iter()
                            .collect(),
                        (TriggerEvent::Exerted(f), Event::Exerted(ids))
                        | (TriggerEvent::Attacks(f), Event::Attacked(ids)) => ids
                            .iter()
                            .filter(|id| f.matches(&seen(**id)))
                            .map(|id| (Some(*id), None))
                            .collect(),
                        (TriggerEvent::AttacksWith { filter, n }, Event::Attacked(ids)) => {
                            let with = ids
                                .iter()
                                .filter(|id| {
                                    all.get(id)
                                        .is_some_and(|c| c.controller == chars.controller)
                                        && filter.matches(&seen(**id))
                                })
                                .count();
                            (with >= *n as usize)
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        // CR 702.149a: power as the layers have it now.
                        (TriggerEvent::AttacksBeside { filter, n }, Event::Attacked(ids)) => {
                            let others = ids
                                .iter()
                                .filter(|id| *id != src && filter.matches(&seen(**id)))
                                .count();
                            (ids.contains(src) && others >= *n as usize)
                                .then_some((None, None))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::Trains, Event::Attacked(ids)) => {
                            let power = |id: &ObjectId| {
                                all.get(id).and_then(|c| c.pt).map_or(i32::MIN, |p| p.power)
                            };
                            let mine = power(src);
                            (ids.contains(src)
                                && ids.iter().any(|id| id != src && power(id) > mine))
                            .then_some((None, None))
                            .into_iter()
                            .collect()
                        }
                        (TriggerEvent::AttacksAlone(f), Event::Attacked(ids)) => {
                            match ids.as_slice() {
                                [id] if f.matches(&seen(*id)) => vec![(Some(*id), None)],
                                _ => vec![],
                            }
                        }
                        (
                            TriggerEvent::YourSourceDamages { opponent },
                            Event::PlayerDamaged { player, controller },
                        ) => (*controller == chars.controller
                            && (!opponent || *player != chars.controller))
                            .then_some((None, None))
                            .into_iter()
                            .collect(),
                        (
                            TriggerEvent::BecomesTarget { filter: f, spell },
                            Event::BecameTarget {
                                object: id,
                                spell: by_spell,
                                ..
                            },
                        ) => {
                            ((!spell || *by_spell) && all.contains_key(id) && f.matches(&seen(*id)))
                                .then_some((Some(*id), None))
                                .into_iter()
                                .collect()
                        }
                        (TriggerEvent::BecomesTapped(f), Event::BecameTapped(id))
                        | (TriggerEvent::TappedForMana(f), Event::TappedForMana(id)) => f
                            .matches(&seen(*id))
                            .then_some((Some(*id), None))
                            .into_iter()
                            .collect(),
                        (
                            TriggerEvent::Discards { by, cards }
                            | TriggerEvent::Cycles { by, cards },
                            Event::Discarded {
                                player: q,
                                card,
                                cycled,
                            },
                        ) if *cycled || matches!(e, TriggerEvent::Discards { .. }) => {
                            let who = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *q == chars.controller,
                                lower::CastBy::Opponents => *q != chars.controller,
                            };
                            // Whose discard it is is asked first: an
                            // unknown card another player discards asks
                            // nothing of the filter.
                            let matches = who
                                && match self.known(*card).and_then(|k| k.printed.as_ref()) {
                                    Some(c) => cards.matches(c),
                                    // Any card at all asks nothing of it.
                                    None if cards.0 == [crate::model::Filter::default()] => true,
                                    None => {
                                        self.unknowable.borrow_mut().get_or_insert_with(|| {
                                            Rejected::Refused {
                                            card: self
                                                .face_name(*card)
                                                .unwrap_or("a card")
                                                .to_string(),
                                            refusal: Unrunnable::new(
                                                "a discarded card the engine can't read",
                                                "a card was discarded whose characteristics the \
                                                 engine doesn't know, and a triggered ability asks \
                                                 what kind of card it is",
                                            ),
                                        }
                                        });
                                        false
                                    }
                                };
                            matches.then_some((None, None)).into_iter().collect()
                        }
                        (TriggerEvent::LosesLife(by), Event::LostLife { player, amount }) => {
                            let lost = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *player == chars.controller,
                                lower::CastBy::Opponents => *player != chars.controller,
                            };
                            lost.then_some((None, Some(*amount))).into_iter().collect()
                        }
                        (TriggerEvent::Draws { by, nth }, Event::Drew(q)) => {
                            let drew = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *q == chars.controller,
                                lower::CastBy::Opponents => *q != chars.controller,
                            } && nth
                                .is_none_or(|n| self.player(*q).drawn.len() == n as usize);
                            drew.then_some((None, None)).into_iter().collect()
                        }
                        (
                            TriggerEvent::Casts {
                                by,
                                spells,
                                targeting,
                            },
                            Event::Cast { card, controller },
                        ) => {
                            let printed = self.spell_chars(*card);
                            let caster = match by {
                                lower::CastBy::Anyone => true,
                                lower::CastBy::You => *controller == chars.controller,
                                lower::CastBy::Opponents => *controller != chars.controller,
                            };
                            // CR 601.2c: its targets were chosen before it
                            // became cast (CR 601.2i), so the spell is on
                            // the stack with them.
                            let targets = |f: &crate::model::Filter| match self.stack.iter().find(
                                |s| matches!(s, StackObject::Spell { card: c, .. } if c == card),
                            ) {
                                Some(StackObject::Spell { targets, .. }) => {
                                    targets.iter().any(|t| {
                                        matches!(t, Target::Object(o)
                                        if all.contains_key(o) && f.matches(&seen(*o)))
                                    })
                                }
                                _ => {
                                    self.unknowable.borrow_mut().get_or_insert_with(|| {
                                        Rejected::Refused {
                                            card: self.face_name(*card).unwrap_or("a spell").to_string(),
                                            refusal: Unrunnable::new(
                                                "a spell cast that isn't on the stack",
                                                "a spell was cast that the stack doesn't hold, and a \
                                                 triggered ability asks what it targets",
                                            ),
                                        }
                                    });
                                    false
                                }
                            };
                            // The spell's mana value, X its number (CR
                            // 202.3e), is the event's amount: "that
                            // spell's mana value". It is read as cast, its
                            // mana value on the stack being fixed until it
                            // leaves, and after it the last it had there
                            // (CR 608.2h).
                            let mana_value = printed
                                .as_ref()
                                .filter(|c| spells.matches(c))
                                .map(|c| c.mana_value);
                            (caster
                                && mana_value.is_some()
                                && targeting.as_ref().is_none_or(targets))
                            .then_some((None, mana_value))
                            .into_iter()
                            .collect()
                        }
                        (TriggerEvent::Blocks(f), Event::Blocked { blockers, .. }) => blockers
                            .iter()
                            .filter(|id| all.contains_key(*id) && f.matches(&seen(**id)))
                            .map(|id| (Some(*id), None))
                            .collect(),
                        (TriggerEvent::AttacksUnblocked(f), Event::Unblocked(ids)) => ids
                            .iter()
                            .filter(|id| all.contains_key(*id) && f.matches(&seen(**id)))
                            .map(|id| (Some(*id), None))
                            .collect(),
                        (TriggerEvent::BecomesBlocked(f), Event::Blocked { blocked, .. }) => {
                            blocked
                                .iter()
                                .filter(|id| all.contains_key(*id) && f.matches(&seen(**id)))
                                .map(|id| (Some(*id), None))
                                .collect()
                        }
                        _ => vec![],
                    }
                };
                // CR 603.2c: an "or" triggers once for the event, by the
                // first of its parts that it is.
                let objects = t
                    .event
                    .parts()
                    .into_iter()
                    .map(fired)
                    .find(|o| !o.is_empty())
                    .unwrap_or_default();
                // A spell cast names its caster, "that player", a draw who
                // drew, and a step beginning the player whose turn it is
                // (CR 102.1).
                let player = match &event {
                    Event::Begins(_) => Some(EventPlayer::Is(self.active)),
                    Event::Cast { controller, .. } => Some(EventPlayer::Is(*controller)),
                    Event::Drew(q) => Some(EventPlayer::Is(*q)),
                    Event::LostLife { player, .. } => Some(EventPlayer::Is(*player)),
                    Event::Discarded { player, .. } => Some(EventPlayer::Is(*player)),
                    Event::DamagedPlayer { player, .. } => Some(EventPlayer::Is(*player)),
                    Event::BecameTarget { controller, .. } => Some(EventPlayer::Is(*controller)),
                    Event::DamagedBy { by, .. } => Some(*by),
                    _ => None,
                };
                // CR 603.2: whose turn the event happens in is part of it.
                let in_turn = match t.during {
                    None => true,
                    Some(lower::During::YourTurn) => self.active() == chars.controller,
                    Some(lower::During::NotYourTurn) => self.active() != chars.controller,
                };
                // CR 603.4: an intervening "if" checked as it triggers.
                let objects = objects.into_iter().filter(|(triggering, _)| {
                    in_turn
                        && t.condition
                            .as_ref()
                            .is_none_or(|c| self.intervening(c, *src, chars, *triggering, &all))
                });
                for (triggering, amount) in objects {
                    triggered.push(Pending {
                        source: card,
                        object: Some(*src),
                        ability: TriggerOf::Printed(self.printed_up(card), *n),
                        controller: chars.controller,
                        triggering,
                        amount,
                        player,
                        ordered: false,
                        exiled: None,
                    });
                }
            }
        }
        // CR 603.10a: a creature's own "when this creature dies" looks
        // back at it as it last existed, and so does the dies trigger of
        // each permanent that left beside it in one event (`together`):
        // Goblin Sharpshooter's "Whenever a creature dies" sees each
        // creature Wrath of God destroys with it, whichever left first.
        // One that left earlier in the event, before this one, didn't see
        // it on the battlefield (`trigger_on`'s loop over it), and one
        // still there does.
        // A face-down permanent's characteristics as it last existed name
        // no ability (CR 708.2a), so none of its card's triggers, and a
        // card the log never named, revealed as it left (CR 708.9), has
        // no text to read.
        if let Event::Died(id) = &event {
            let died = self.last_known[id].clone();
            let sources = match &self.together {
                Some(t) => t.clone(),
                None => vec![*id],
            };
            let mut refused = None;
            for x in sources {
                let l = self.last_known[&x].clone();
                let runs = self
                    .seen(l.card)
                    .then(|| &self.printed(l.card, l.printed).runs);
                let Some(Ok(runs)) = runs else { continue };
                for (n, t) in &runs.triggered {
                    let Some((f, at_once)) = t.event.parts().into_iter().find_map(|e| match e {
                        TriggerEvent::Dies(f) => Some((f, false)),
                        TriggerEvent::DiesAtOnce(f) => Some((f, true)),
                        _ => None,
                    }) else {
                        continue;
                    };
                    if !l.chars.abilities.contains(&Ability::Unread(*n)) {
                        continue;
                    }
                    let seen = Seen {
                        id: *id,
                        chars: &died.chars,
                        source: x,
                        source_chars: &l.chars,
                        source_attached_to: None,
                        source_chosen: None,
                        token: died.token,
                        attacking: false,
                        blocking: false,
                        source_defending: self.defending(x),
                    };
                    // What a source gone beside the creature was attached
                    // to or chose isn't kept as it last existed, nor what
                    // an intervening "if" would read of the battlefield
                    // before the event, so a trigger the rest of whose
                    // filter matches and that reads either is refused.
                    let unkept = |p: &Pred| {
                        matches!(
                            p,
                            Pred::AttachedTo | Pred::OfChosenType | Pred::DefendingControls
                        )
                    };
                    let rest = Filter(f.0.iter().filter(|p| !unkept(p)).cloned().collect());
                    if x != *id
                        && rest.matches(&seen)
                        && (f.0.iter().any(unkept) || t.condition.is_some())
                    {
                        refused.get_or_insert(Rejected::Refused {
                            card: self.face_name(l.card).unwrap_or("a permanent").to_string(),
                            refusal: Unrunnable::new(
                                "a dies trigger relative to a source that left beside it",
                                "a dies trigger reads what its source was attached to or \
                                 chose, or has an intervening \"if\", and the source left the \
                                 battlefield in the same event, as it last existed without \
                                 either",
                            ),
                        });
                        continue;
                    }
                    // CR 603.2c: "one or more" fires once for the event,
                    // on the first of it the filter matches.
                    let once = !at_once
                        || self
                            .died_together
                            .iter()
                            .find(|y| {
                                let d = &self.last_known[*y];
                                f.matches(&Seen {
                                    id: **y,
                                    chars: &d.chars,
                                    token: d.token,
                                    ..seen
                                })
                            })
                            .is_none_or(|y| y == id);
                    // CR 603.4: its intervening "if" read as it triggers,
                    // from the source as it last existed.
                    if once
                        && f.matches(&seen)
                        && t.condition
                            .as_ref()
                            .is_none_or(|c| self.intervening(c, x, &l.chars, None, &all))
                    {
                        triggered.push(Pending {
                            source: l.card,
                            object: Some(x),
                            ability: TriggerOf::Printed(l.printed, *n),
                            controller: l.chars.controller,
                            triggering: None,
                            amount: None,
                            player: None,
                            ordered: false,
                            exiled: None,
                        });
                    }
                }
            }
            if let Some(r) = refused {
                self.halted.get_or_insert(r);
            }
        }
        // CR 113.6k: "when you cast this spell" triggers from the stack,
        // its controller the caster; a face-down spell has no abilities
        // (CR 708.2).
        let face_down = |c: CardId| {
            self.stack.iter().any(
                |o| matches!(o, StackObject::Spell { card, via: Via::FaceDown, .. } if *card == c),
            )
        };
        if let Some((card, controller)) = match &event {
            Event::Cast { card, controller } if !face_down(*card) => Some((card, controller)),
            _ => None,
        } {
            let printed = self.printed_up(*card);
            if let Ok(runs) = &self.printed(*card, printed).runs {
                for (n, t) in &runs.triggered {
                    if t.event.parts().contains(&&TriggerEvent::CastsItself) {
                        // CR 702.40a: storm counts the spells cast before
                        // this one this turn, by anyone: `cast_done` has
                        // recorded this one last. One it couldn't record
                        // has already refused the step (`unknowable`), and
                        // the count is `None`, refused, only if nothing
                        // was recorded at all.
                        let storm = matches!(t.program.effects.as_slice(), [Effect::Storm]);
                        let before = self.cast_this_turn.len().checked_sub(1);
                        triggered.push(Pending {
                            source: *card,
                            object: None,
                            ability: TriggerOf::Printed(printed, *n),
                            controller: *controller,
                            triggering: None,
                            amount: if storm {
                                before.map(|k| k as u32)
                            } else {
                                None
                            },
                            player: Some(EventPlayer::Is(*controller)),
                            ordered: false,
                            exiled: None,
                        });
                    }
                }
            }
        }
        // CR 702.62a: each suspended card of the active player's, at the
        // beginning of their upkeep.
        if let Event::Begins(TurnStep::Upkeep) = &event {
            for (c, _) in self.suspended.iter() {
                let owner = self.owner(*c);
                if owner == self.active {
                    triggered.push(Pending {
                        source: *c,
                        object: None,
                        ability: TriggerOf::Suspend(false),
                        controller: owner,
                        triggering: None,
                        amount: None,
                        player: None,
                        ordered: false,
                        exiled: None,
                    });
                }
            }
        }
        // CR 113.6m, 108.4a, 603.3a: a card's ability that moves it out of
        // its owner's graveyard triggers there, its controller its owner,
        // as does one whose intervening "if" says its card is in its
        // owner's graveyard (CR 113.6b, 603.4), which holds as it is
        // looked for there. Only a step beginning triggers one yet.
        if let Event::Begins(step) = &event {
            for (q, player) in self.players.iter().enumerate() {
                let owner = PlayerId(q as u8);
                for c in player.graveyard.iter() {
                    let Some(runs) = self.known(*c).and_then(|k| k.runs.as_ref().ok()) else {
                        continue;
                    };
                    for (n, t) in &runs.triggered {
                        let TriggerEvent::Begins { step: s, whose } = &t.event else {
                            continue;
                        };
                        let mine = owner == self.active;
                        let holds = match whose {
                            lower::Whose::Yours => mine,
                            lower::Whose::Each => true,
                            lower::Whose::Opponents => !mine,
                        };
                        if t.from_graveyard()
                            && s == step
                            && holds
                            && matches!(t.condition, None | Some(lower::Intervening::InGraveyard))
                            && t.during.is_none()
                        {
                            triggered.push(Pending {
                                source: *c,
                                object: None,
                                ability: TriggerOf::Printed(self.printed_up(*c), *n),
                                controller: owner,
                                triggering: None,
                                amount: None,
                                player: Some(EventPlayer::Is(self.active)),
                                ordered: false,
                                exiled: None,
                            });
                        }
                    }
                }
            }
        }
        // CR 113.6b, 108.4a, 603.4: an ability whose intervening "if"
        // says its card is exiled triggers there, its controller the
        // card's owner, once for each attacking creature it names. Its
        // filter reads nothing of a source on the battlefield
        // (`lower::triggered`).
        if let Event::Unblocked(ids) = &event {
            let nowhere = ObjectId(u32::MAX);
            // A card in exile the game can't read could be one whose
            // ability works there. A hidden one is passed over when the
            // caller presumes hidden cards inert (`presume_graveyard_inert`):
            // a trigger of its would be a line of its own, which a replay
            // then can't follow and stops at by name.
            // A card exiled face down has no abilities there (CR 406.3a).
            let face_up = |c: &&CardId| !self.exiled_face_down.contains(*c);
            let unread = self
                .exile
                .iter()
                .filter(face_up)
                .find_map(|c| match self.known(*c) {
                    None if self.presume_inert => None,
                    None => Some(("a hidden card".to_string(), None)),
                    Some(k) => match &k.runs {
                        Err(why) if k.in_exile => Some((k.text.name.clone(), Some(why.clone()))),
                        _ => None,
                    },
                });
            if let Some((card, why)) = unread {
                self.halted = Some(Rejected::Refused {
                    card,
                    refusal: why.unwrap_or_else(|| {
                        Unrunnable::new(
                            "a hidden card in exile",
                            "a card no one has named is in exile as a creature attacks \
                             unblocked, where an ability of it could trigger",
                        )
                    }),
                });
                return;
            }
            for c in self.exile.iter().filter(face_up) {
                let Some(runs) = self.known(*c).and_then(|k| k.runs.as_ref().ok()) else {
                    continue;
                };
                let owner = self.owner(*c);
                let stamp = self.exile_stamps[c];
                let mut source_chars = runs.lowered.chars.clone();
                source_chars.controller = owner;
                for (n, t) in &runs.triggered {
                    let TriggerEvent::AttacksUnblocked(f) = &t.event else {
                        continue;
                    };
                    if !t.from_exile() {
                        continue;
                    }
                    for id in ids {
                        let Some(chars) = all.get(id) else { continue };
                        let seen = Seen {
                            id: *id,
                            chars,
                            source: nowhere,
                            source_chars: &source_chars,
                            source_attached_to: None,
                            source_chosen: None,
                            token: self.battlefield.objects[id].token,
                            attacking: self.battlefield.attacking.contains(id),
                            blocking: self.battlefield.blocking.contains(id),
                            source_defending: None,
                        };
                        if f.matches(&seen) {
                            triggered.push(Pending {
                                source: *c,
                                object: None,
                                ability: TriggerOf::Printed(self.printed_up(*c), *n),
                                controller: owner,
                                triggering: Some(*id),
                                amount: None,
                                player: None,
                                ordered: false,
                                exiled: Some(stamp),
                            });
                        }
                    }
                }
            }
        }
        // CR 603.7b–c: a delayed trigger waiting for this step, of a
        // later turn than the one it was created in, triggers once; one
        // waiting for the next such step, at the first to begin since it
        // was created (CR 513.2).
        if let Event::Begins(step) = &event {
            for (k, d) in self.delayed.iter_mut().enumerate() {
                if !d.fired && d.step == *step && (d.next || d.created < self.turn) {
                    d.fired = true;
                    triggered.push(Pending {
                        source: d.source,
                        object: d.object,
                        ability: TriggerOf::Delayed(k as u32),
                        controller: d.controller,
                        triggering: None,
                        amount: None,
                        player: None,
                        ordered: false,
                        exiled: None,
                    });
                }
            }
        }
        self.pending.extend(triggered);
    }

    /// Whether an intervening "if" holds (CR 603.4): the permanents the
    /// source's controller controls that it counts, read from the source,
    /// less the object the event names when it says "other"; or the source
    /// having come under its controller's control since their last upkeep
    /// began, which is their previous turn's (CR 702.30a).
    fn intervening(
        &self,
        c: &lower::Intervening,
        source: ObjectId,
        source_chars: &Chars,
        triggering: Option<ObjectId>,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> bool {
        let (control, excluding) = match c {
            lower::Intervening::Control { control, excluding } => (control, *excluding),
            lower::Intervening::OnBattlefield => {
                return self.battlefield.objects.contains_key(&source)
            }
            lower::Intervening::Tapped => {
                return self.permanents.get(&source).is_some_and(|p| p.tapped)
            }
            // CR 608.2h: of the source as it is now, or as it last
            // existed if it has left.
            lower::Intervening::IsType(t) => return source_chars.types.contains(t),
            lower::Intervening::Exiled | lower::Intervening::InGraveyard => {
                unreachable!(
                    "an ability that functions in exile or a graveyard is read of its card there"
                )
            }
            lower::Intervening::Evoked => {
                return self
                    .permanents
                    .get(&source)
                    .is_some_and(|p| self.evoked.contains(&p.card))
            }
            // CR 608.2h: as it last existed, if it has left as its
            // trigger resolves.
            lower::Intervening::Kicked => {
                return match self.permanents.get(&source) {
                    Some(p) => self.kicked.contains(&p.card),
                    None => self.last_known.get(&source).is_some_and(|l| l.kicked),
                }
            }
            // Only a "dies" trigger of its own has it (`lower::keyword_trigger`),
            // so the source has left and has a last known state.
            lower::Intervening::HadNo(counter) => {
                let Some(l) = self.last_known.get(&source) else {
                    unreachable!("HadNo is only a dies trigger's, of a source that left");
                };
                return l.counters.get(counter).is_none_or(|n| *n == 0);
            }
            lower::Intervening::LifeGained(cmp, n) => {
                return cmp.holds(self.player(source_chars.controller).gained_life, *n)
            }
            lower::Intervening::ArrivedSinceLastUpkeep => {
                let last = self.player(source_chars.controller).last_turn;
                return self
                    .permanents
                    .get(&source)
                    .is_some_and(|p| last.is_none_or(|t| p.since >= t));
            }
        };
        let n = all
            .iter()
            .filter(|(o, ch)| {
                ch.controller == source_chars.controller
                    && !(excluding && Some(**o) == triggering)
                    && control.any_of.iter().any(|f| {
                        f.matches(&Seen {
                            id: **o,
                            chars: ch,
                            source,
                            source_chars,
                            source_attached_to: self
                                .battlefield
                                .objects
                                .get(&source)
                                .and_then(|x| x.attached_to),
                            source_chosen: self
                                .battlefield
                                .objects
                                .get(&source)
                                .and_then(|x| x.chosen_type.as_ref()),
                            token: self.battlefield.objects[*o].token,
                            attacking: self.battlefield.attacking.contains(*o),
                            blocking: self.battlefield.blocking.contains(*o),
                            source_defending: self.defending(source),
                        })
                    })
            })
            .count();
        control.count.holds(n as u32)
    }

    /// CR 508.1a, 302.6, 702.3b: untapped creatures `p` controls that have
    /// been theirs since their turn began, or have haste, and lack
    /// defender, and no static says they can't attack (CR 508.1c).
    fn can_attack(&self, p: PlayerId) -> Vec<ObjectId> {
        let began = self.player(p).turn_began;
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                let perm = &self.permanents[*id];
                c.controller == p
                    && c.is(CardType::Creature)
                    && !perm.tapped
                    && (began.is_some_and(|t| perm.since < t)
                        || c.has(Keyword::Haste)
                        || self.hasty.contains(&perm.card))
                    && !c.has(Keyword::Defender)
                    && !self.restrained(**id, &all, true)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Whether `ops` set the card types of an object of `set` that has a
    /// subtype of no set the engine knows (an Aura, an Equipment), which
    /// may or may not go with the card types it loses (CR 205.1a): refused
    /// by name.
    fn sets_unknown_subtypes(&self, at: &Resuming, set: &[ObjectId], ops: &[model::Op]) -> bool {
        if !ops.iter().any(|o| matches!(o, model::Op::SetTypes { .. })) {
            return false;
        }
        let all = self.characteristics();
        let unknown = set.iter().any(|o| {
            all.get(o)
                .is_some_and(|c| c.subtypes.iter().any(|s| matches!(s, Subtype::Other(_))))
        });
        if unknown {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: self
                        .face_name(at.what.card())
                        .unwrap_or("an instruction")
                        .to_string(),
                    refusal: Unrunnable::new(
                        "card types set on an object with a subtype of no set",
                        "sets the card types of an object whose subtypes it can't tell \
                         are of the types it loses",
                    ),
                });
        }
        unknown
    }

    /// Whether a static the permanent still has keeps it from untapping
    /// in its controller's untap step (CR 502.3).
    fn stays_tapped(&self, id: ObjectId, chars: &Chars) -> bool {
        let Some(runs) = self
            .known(self.permanents[&id].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            // zero: a card the engine can't run is refused before it
            // reaches the battlefield, and a hidden one (face down) has no
            // abilities to keep it tapped (CR 708.2a).
            return false;
        };
        chars
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Unread(n) if runs.doesnt_untap.contains(n)))
    }

    /// Whether a static keeps the permanent from attacking (or, `attack`
    /// false, blocking) now: one a permanent still has whose filter
    /// matches it as that permanent sees it (its own, or Pacifism's
    /// enchanted creature), while its "as long as" holds and its "unless"
    /// doesn't (CR 508.1c, 509.1b, 611.3a).
    fn restrained(&self, id: ObjectId, all: &BTreeMap<ObjectId, Chars>, attack: bool) -> bool {
        all.iter().any(|(src, chars)| {
            let Some(runs) = self
                .known(self.permanents[src].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                // zero: a card the engine can't run is refused before it
                // reaches the battlefield, and a face-down one has no
                // abilities (CR 708.2a).
                return false;
            };
            chars.abilities.iter().any(|a| {
                let Ability::Unread(n) = a else { return false };
                let Some(rule) = runs.combat_rules.get(n) else {
                    return false;
                };
                if !(if attack { rule.attack } else { rule.block }) {
                    return false;
                }
                let object = &self.battlefield.objects[src];
                let on = rule.on.matches(&Seen {
                    id,
                    chars: &all[&id],
                    source: *src,
                    source_chars: chars,
                    source_attached_to: object.attached_to,
                    source_chosen: object.chosen_type.as_ref(),
                    token: self.battlefield.objects[&id].token,
                    attacking: self.battlefield.attacking.contains(&id),
                    blocking: self.battlefield.blocking.contains(&id),
                    source_defending: self.defending(*src),
                });
                let exists = match &rule.while_ {
                    None => true,
                    Some(lower::While::CardsInYourGraveyard(count)) => count
                        .holds(self.players[chars.controller.0 as usize].graveyard.len() as u32),
                };
                let excused = match &rule.unless {
                    None => false,
                    Some(lower::Unless::YouControl(cond)) => {
                        self.you_control(cond, *src, chars, all)
                    }
                    Some(lower::Unless::YouCastThisTurn(f)) => self
                        .cast_this_turn
                        .iter()
                        .any(|(q, c)| *q == chars.controller && f.matches(c)),
                };
                on && exists && !excused
            })
        })
    }

    /// CR 508.1d: the creatures of `can` a requirement of their own makes
    /// attack. Each restriction the engine knows binds one attacker and
    /// one defender at a time, so the most requirements obeyable is each
    /// such creature attacking some player it may attack at no cost; one
    /// only a cost lets attack isn't required to (its controller "is not
    /// required to pay that cost"). Battles and planeswalkers aren't
    /// offered as defenders (`defenders` is players, CR 506.3), so one free
    /// to attack only a battle is wrongly let stay home; a replayed line
    /// attacking either is unfollowed by name.
    fn must_attack_now(&self, can: &[ObjectId], defenders: &[PlayerId]) -> Vec<ObjectId> {
        let all = self.characteristics();
        can.iter()
            .filter(|c| self.must_attack(**c, &all))
            .filter(|c| {
                defenders
                    .iter()
                    .any(|d| self.attack_cost(&[(**c, *d)]) == Some(ManaCost::default()))
            })
            .copied()
            .collect()
    }

    /// Whether the permanent has an "attacks each combat if able" of its
    /// own it still has (CR 508.1d).
    fn must_attack(&self, id: ObjectId, all: &BTreeMap<ObjectId, Chars>) -> bool {
        let Some(runs) = self
            .known(self.permanents[&id].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            return false;
        };
        all[&id]
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Unread(n) if runs.must_attack.contains(n)))
    }

    /// CR 508.1c, 508.1h: the total mana the attack `declared` costs, or
    /// `None` if it disobeys a restriction: each attacker a permanent's
    /// rule matches attacking that permanent's controller can't, or costs
    /// that rule's tax.
    fn attack_cost(&self, declared: &[(ObjectId, PlayerId)]) -> Option<ManaCost> {
        let all = self.characteristics();
        let mut total = ManaCost::default();
        for (id, chars) in &all {
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &chars.abilities {
                let Ability::Unread(n) = a else { continue };
                let Some(rule) = runs.attack_rules.get(n) else {
                    continue;
                };
                let source = &self.battlefield.objects[id];
                let n = declared
                    .iter()
                    .filter(|(a, d)| {
                        *d == chars.controller
                            && rule.attackers.matches(&Seen {
                                id: *a,
                                chars: &all[a],
                                source: *id,
                                source_chars: chars,
                                source_attached_to: source.attached_to,
                                source_chosen: source.chosen_type.as_ref(),
                                token: self.battlefield.objects[a].token,
                                attacking: false,
                                blocking: false,
                                source_defending: self.defending(*id),
                            })
                    })
                    .count() as u32;
                match &rule.tax {
                    None if n > 0 => return None,
                    None => {}
                    Some(each) => total = total.plus(&each.times(n)),
                }
            }
        }
        Some(total)
    }

    /// CR 509.1a: untapped creatures `p` controls that no static says
    /// can't block (CR 509.1b).
    fn can_block(&self, p: PlayerId) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                c.controller == p
                    && c.is(CardType::Creature)
                    && !self.permanents[*id].tapped
                    && !self.restrained(**id, &all, false)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// The player `o` is attacking, or was until it was removed from
    /// combat or left (CR 508.5): "defending player" for its abilities.
    fn defending(&self, o: ObjectId) -> Option<PlayerId> {
        self.combat.as_ref()?.defended.get(&o).copied()
    }

    /// CR 509.1a–c: each blocker one of `p`'s untapped creatures, blocking
    /// one creature attacking `p`, no restriction disobeyed, and as many
    /// requirements obeyed as any such declaration could (CR 509.1c:
    /// provoke's, CR 702.39a).
    fn legal_blocks(
        &self,
        p: PlayerId,
        declared: &[(ObjectId, ObjectId)],
    ) -> Result<bool, Rejected> {
        let Decision::Blockers { can, attackers, .. } = self.decision() else {
            return Ok(false);
        };
        let chars = self.characteristics();
        let mut seen = BTreeSet::new();
        let shape = declared.iter().all(|(b, a)| {
            can.contains(b) && attackers.contains(a) && seen.insert(*b) && chars[b].controller == p
        });
        if !shape || !self.unrestricted(&chars, p, &attackers, declared) {
            return Ok(false);
        }
        // Each requirement counts, so one made twice (two instances of
        // provoke, CR 702.39b) is obeyed twice by one block.
        let mut required: BTreeMap<(ObjectId, ObjectId), usize> = BTreeMap::new();
        for r in self.combat.iter().flat_map(|c| &c.must_block) {
            let (b, a) = r;
            if can.contains(b) && chars[b].controller == p && attackers.contains(a) {
                *required.entry(*r).or_insert(0) += 1;
            }
        }
        let required: Vec<((ObjectId, ObjectId), usize)> = required.into_iter().collect();
        if required.len() > 16 {
            return Err(Rejected::Refused {
                card: "a requirement to block".into(),
                refusal: Unrunnable::new(
                    "more than 16 requirements to block",
                    "the game can't weigh more than 16 requirements to block (CR 509.1c) yet",
                ),
            });
        }
        let obeyed = |d: &[(ObjectId, ObjectId)]| -> usize {
            required
                .iter()
                .filter(|(r, _)| d.contains(r))
                .map(|(_, n)| n)
                .sum()
        };
        let here = obeyed(declared);
        // Every set of requirements one declaration could obey, each blocker
        // in one: if one obeying more than this one can be completed to a
        // declaration with no restriction disobeyed, this one is illegal.
        Ok((0u32..1 << required.len()).all(|bits| {
            let set: Vec<(ObjectId, ObjectId)> = (0..required.len())
                .filter(|k| bits & (1 << k) != 0)
                .map(|k| required[k].0)
                .collect();
            let mut blockers = BTreeSet::new();
            obeyed(&set) <= here
                || !set.iter().all(|(b, _)| blockers.insert(*b))
                || !self.completes(&chars, p, &can, &attackers, set)
        }))
    }

    /// Whether blocks with these, and perhaps more of `can` (a creature
    /// with menace needs a second), disobey no restriction.
    fn completes(
        &self,
        chars: &BTreeMap<ObjectId, Chars>,
        p: PlayerId,
        can: &[ObjectId],
        attackers: &[ObjectId],
        declared: Vec<(ObjectId, ObjectId)>,
    ) -> bool {
        if self.unrestricted(chars, p, attackers, &declared) {
            return true;
        }
        let Some(lone) = attackers.iter().find(|a| {
            chars[*a].has(Keyword::Menace) && declared.iter().filter(|(_, x)| x == *a).count() == 1
        }) else {
            return false;
        };
        can.iter()
            .filter(|c| chars[*c].controller == p && !declared.iter().any(|(b, _)| b == *c))
            .any(|c| {
                let mut more = declared.clone();
                more.push((*c, *lone));
                self.completes(chars, p, can, attackers, more)
            })
    }

    /// No restriction on blocking disobeyed: a creature with flying
    /// blocked only by creatures with flying or reach (CR 702.9b), one
    /// with menace by two or more (CR 702.111b), and one with protection
    /// by none with its quality (CR 702.16f).
    fn unrestricted(
        &self,
        chars: &BTreeMap<ObjectId, Chars>,
        p: PlayerId,
        attackers: &[ObjectId],
        declared: &[(ObjectId, ObjectId)],
    ) -> bool {
        attackers.iter().all(|a| {
            let by: Vec<ObjectId> = declared
                .iter()
                .filter(|(_, x)| x == a)
                .map(|(b, _)| *b)
                .collect();
            let flying = chars[a].has(Keyword::Flying);
            let menace = chars[a].has(Keyword::Menace);
            // CR 702.14c: the defending player controls a land of a
            // type it walks.
            let walked = chars.values().any(|c| {
                c.controller == p
                    && c.is(CardType::Land)
                    && c.subtypes.iter().any(|s| {
                        matches!(s, Subtype::BasicLand(t)
                            if chars[a].has(Keyword::Landwalk(*t)))
                    })
            });
            (!walked || by.is_empty())
                && self.evades_none(chars, *a, &by)
                && by.iter().all(|b| self.may_block(chars, *b, *a))
                && (!menace || by.is_empty() || by.len() >= 2)
                // CR 702.16f.
                && by.iter().all(|b| !chars[a].protected_from(&chars[b]))
                // CR 702.28b.
                && by
                    .iter()
                    .all(|b| chars[a].has(Keyword::Shadow) == chars[b].has(Keyword::Shadow))
                && (!flying
                    || by
                        .iter()
                        .all(|b| chars[b].has(Keyword::Flying) || chars[b].has(Keyword::Reach)))
        })
    }

    /// CR 509.1b: blocker `b` blocking attacker `a` disobeys none of the
    /// statics of its own it still has that say what it may block
    /// (Dreamcaller Siren's "can block only creatures with flying").
    fn may_block(&self, chars: &BTreeMap<ObjectId, Chars>, b: ObjectId, a: ObjectId) -> bool {
        let Some(runs) = self
            .known(self.permanents[&b].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            // zero: a face-down blocker has no abilities (CR 708.2), and
            // only a card that runs enters (`runs_of`).
            return true;
        };
        let source = &self.battlefield.objects[&b];
        chars[&b].abilities.iter().all(|ab| {
            let Ability::Unread(n) = ab else { return true };
            runs.blocks_only.get(n).is_none_or(|f| {
                f.matches(&Seen {
                    id: a,
                    chars: &chars[&a],
                    source: b,
                    source_chars: &chars[&b],
                    source_attached_to: source.attached_to,
                    source_chosen: source.chosen_type.as_ref(),
                    token: self.battlefield.objects[&a].token,
                    attacking: true,
                    blocking: false,
                    source_defending: self.defending(b),
                })
            })
        })
    }

    /// CR 509.1b: attacker `a` blocked by `by` disobeys none of the
    /// statics of its own it still has that restrict its blockers.
    fn evades_none(&self, chars: &BTreeMap<ObjectId, Chars>, a: ObjectId, by: &[ObjectId]) -> bool {
        if self.cant_be_blocked.contains(&a) && !by.is_empty() {
            return false;
        }
        let Some(runs) = self
            .known(self.permanents[&a].card)
            .and_then(|k| k.runs.as_ref().ok())
        else {
            return true;
        };
        let source = &self.battlefield.objects[&a];
        let matches = |f: &Filter, b: ObjectId| {
            f.matches(&Seen {
                id: b,
                chars: &chars[&b],
                source: a,
                source_chars: &chars[&a],
                source_attached_to: source.attached_to,
                source_chosen: source.chosen_type.as_ref(),
                token: self.battlefield.objects[&b].token,
                attacking: false,
                blocking: false,
                source_defending: self.defending(a),
            })
        };
        chars[&a].abilities.iter().all(|ab| {
            let Ability::Unread(n) = ab else { return true };
            match runs.evasions.get(n) {
                None => true,
                Some(lower::Evasion::Unblockable) => by.is_empty(),
                Some(lower::Evasion::By(f)) => by.iter().all(|b| !matches(f, *b)),
                Some(lower::Evasion::ExceptBy(f)) => by.iter().all(|b| matches(f, *b)),
            }
        })
    }

    /// CR 508.1h: the attack's total cost, owed before `declared` attack,
    /// `exerted` among them.
    fn pay_attack(
        &mut self,
        player: PlayerId,
        declared: Vec<(ObjectId, PlayerId)>,
        exerted: Vec<ObjectId>,
        owed: ManaCost,
    ) {
        if owed == ManaCost::default() {
            self.declare_attackers(player, &declared, &exerted);
        } else {
            self.waiting = Waiting::PayAttack {
                player,
                declared,
                exerted,
                owed,
            };
        }
    }

    /// Of `declared`, the attackers that may be exerted as they attack:
    /// those with an exert ability they still have (CR 701.43d).
    fn exertable(&self, declared: &[(ObjectId, PlayerId)]) -> Vec<ObjectId> {
        let chars = self.characteristics();
        declared
            .iter()
            .map(|(a, _)| *a)
            .filter(|a| {
                self.known(self.permanents[a].card)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|runs| {
                        runs.exerts
                            .iter()
                            .any(|n| chars[a].abilities.contains(&Ability::Unread(*n)))
                    })
            })
            .collect()
    }

    /// CR 508.1b–f, 508.1m: the attackers attack, tapping unless they
    /// have vigilance (CR 702.20b), and what waits for them triggers, an
    /// exerted one's "when you do" too (CR 701.43d, 607.2h); then the
    /// active player gets priority (CR 508.2).
    fn declare_attackers(
        &mut self,
        p: PlayerId,
        declared: &[(ObjectId, PlayerId)],
        exerted: &[ObjectId],
    ) {
        let chars = self.characteristics();
        let mut combat = Combat::default();
        for (a, d) in declared {
            combat.attackers.insert(*a, *d);
            combat.defended.insert(*a, *d);
            if !chars[a].has(Keyword::Vigilance) {
                self.tap(*a);
            }
        }
        self.battlefield.attacking = combat.attackers.keys().copied().collect();
        self.combat = Some(combat);
        if !declared.is_empty() {
            self.trigger_on(Event::Attacked(declared.iter().map(|(a, _)| *a).collect()));
        }
        // CR 701.43a: each won't untap during `p`'s next untap step.
        for e in exerted {
            self.exerted.push_back((*e, p));
        }
        if !exerted.is_empty() {
            self.trigger_on(Event::Exerted(exerted.to_vec()));
        }
        self.give_priority(p, 0);
    }

    /// CR 506.4: a permanent removed from combat stops being an
    /// attacking, blocking, blocked or unblocked creature; a creature it
    /// blocked stays blocked (CR 509.1h).
    fn remove_from_combat(&mut self, o: ObjectId) {
        if let Some(combat) = self.combat.as_mut() {
            combat.attackers.remove(&o);
            combat.blockers.remove(&o);
            combat.blocked.remove(&o);
        }
        self.battlefield.attacking.remove(&o);
        self.battlefield.blocking.remove(&o);
    }

    /// CR 509.1: each defending player in turn order from the active
    /// player declares blockers, then the active player gets priority (CR
    /// 509.2).
    fn declare_blockers(&mut self, mut rest: Vec<PlayerId>) {
        while !rest.is_empty() {
            let p = rest.remove(0);
            if !self.can_block(p).is_empty() {
                self.waiting = Waiting::Blockers { player: p, rest };
                return;
            }
        }
        // zero: no combat was begun, so no creature attacks.
        let unblocked: Vec<ObjectId> = self
            .combat
            .as_ref()
            .map(|c| {
                c.attackers
                    .keys()
                    .filter(|a| !c.blocked.contains(*a))
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        if !unblocked.is_empty() {
            self.trigger_on(Event::Unblocked(unblocked));
        }
        self.give_priority(self.active, 0);
    }

    /// A creature's power as it assigns damage, 0 if it has none.
    fn power(&self, id: ObjectId) -> u32 {
        self.characteristics()
            .get(&id)
            .and_then(|c| c.pt)
            .map_or(0, |p| p.power.max(0) as u32)
    }

    /// The damage that is lethal to `to` from `source` (CR 702.19b): the
    /// creature's toughness less the damage on it, 1 from a source with
    /// deathtouch (CR 702.2c), 0 for a player.
    fn lethal(&self, source: ObjectId, to: Target) -> u32 {
        let Target::Object(o) = to else { return 0 };
        let chars = self.characteristics();
        if chars
            .get(&source)
            .is_some_and(|c| c.has(Keyword::Deathtouch))
        {
            return 1;
        }
        let toughness = chars.get(&o).and_then(|c| c.pt).map_or(0, |p| p.toughness);
        let marked = self.permanents.get(&o).map_or(0, |p| p.damage as i32);
        (toughness - marked).max(0) as u32
    }

    /// CR 510.1, 510.4: the creatures that assign combat damage in this
    /// step, attackers first, then each assigns it.
    fn combat_damage(&mut self, first: bool) {
        let Some(combat) = self.combat.clone() else {
            return self.give_priority(self.active, 0);
        };
        let chars = self.characteristics();
        let strikes = |id: &ObjectId| {
            let c = &chars[id];
            let fs = c.has(Keyword::FirstStrike);
            let ds = c.has(Keyword::DoubleStrike);
            if first {
                fs || ds
            } else {
                !combat.struck.contains(id) || ds
            }
        };
        let left: Vec<ObjectId> = combat
            .attackers
            .keys()
            .chain(combat.blockers.keys())
            .filter(|id| chars.contains_key(id) && strikes(id) && self.power(**id) > 0)
            .copied()
            .collect();
        self.assign_from(left, Vec::new(), first);
    }

    /// Each creature in `left` assigns its combat damage (CR 510.1a–d): an
    /// unblocked attacker to the player it attacks, a blocked one to its
    /// blocker, its controller dividing it among two or more or, with
    /// trample, past them to the player (CR 702.19b); a blocker to the
    /// attacker it blocks. Then it is dealt at once (CR 510.2).
    fn assign_from(&mut self, mut left: Vec<ObjectId>, mut assigned: Assigned, first: bool) {
        let combat = self.combat.clone().unwrap_or_default();
        while !left.is_empty() {
            let id = left.remove(0);
            let power = self.power(id);
            if let Some(defender) = combat.attackers.get(&id) {
                let blockers: Vec<ObjectId> = combat
                    .blockers
                    .iter()
                    .filter(|(b, a)| **a == id && self.permanents.contains_key(*b))
                    .map(|(b, _)| *b)
                    .collect();
                let chars = self.characteristics();
                let trample = chars[&id].has(Keyword::Trample);
                let player = Target::Player(*defender);
                match blockers.as_slice() {
                    // CR 510.1b.
                    _ if !combat.blocked.contains(&id) => assigned.push((id, player, power)),
                    // CR 510.1c, 702.19e.
                    [] if trample => assigned.push((id, player, power)),
                    [] => {}
                    [b] if !trample => assigned.push((id, Target::Object(*b), power)),
                    _ => {
                        let mut to: Vec<Target> =
                            blockers.iter().map(|b| Target::Object(*b)).collect();
                        if trample {
                            to.push(player);
                        }
                        self.waiting = Waiting::Assign {
                            player: chars[&id].controller,
                            source: id,
                            to,
                            left,
                            assigned,
                            first,
                        };
                        return;
                    }
                }
            } else if let Some(a) = combat.blockers.get(&id) {
                // CR 510.1d.
                if self.permanents.contains_key(a) && combat.attackers.contains_key(a) {
                    assigned.push((id, Target::Object(*a), power));
                }
            }
        }
        // CR 510.2: dealt simultaneously, each source's at once.
        let chars = self.characteristics();
        let sources: BTreeSet<ObjectId> = assigned.iter().map(|(s, _, _)| *s).collect();
        let mut dealt: BTreeMap<ObjectId, u32> = BTreeMap::new();
        let mut hit_players: Vec<(ObjectId, PlayerId, PlayerId)> = Vec::new();
        let mut dealt_by: Vec<(ObjectId, u32)> = Vec::new();
        let mut damaged_by: Vec<(ObjectId, ObjectId, u32)> = Vec::new();
        self.lost_together = Some(BTreeMap::new());
        for s in &sources {
            // CR 615.6: damage a shield prevents is never dealt; CR
            // 615.12: none, while damage can't be prevented.
            let shielded = |t: &Target| {
                !self.unpreventable
                    && self
                        .shields
                        .iter()
                        .any(|sh| (sh.by && sh.of == *s) || (sh.to && *t == Target::Object(sh.of)))
            };
            let (hits, stopped): (Vec<_>, Vec<_>) = assigned
                .iter()
                .filter(|(x, _, _)| x == s)
                .map(|(_, t, n)| (*t, *n))
                .partition(|(t, _)| !shielded(t));
            let source = chars.get(s).cloned();
            let controller = source.as_ref().map_or(self.active, |c| c.controller);
            let from = self.object_dealt_from(Some(*s));
            // As much as `deal` would have dealt (CR 614.1a).
            for (to, n) in stopped {
                let amount = self.replaced_damage(controller, n);
                if amount > 0 {
                    self.prevented.push_back(Prevented {
                        source: from.card,
                        to,
                        amount,
                    });
                }
            }
            let hit = self.deal(source.as_ref(), from, controller, &hits);
            if hit.total > 0 {
                dealt_by.push((*s, hit.total));
            }
            for (o, n) in hit.objects {
                *dealt.entry(o).or_insert(0) += n;
                damaged_by.push((o, *s, n));
            }
            // CR 702.164c: combat damage to a player from a creature
            // with toxic gives them its total toxic value in poison
            // counters (CR 702.164b), beside the damage's other results.
            // `deal` reads a source with no characteristics as having no
            // keyword, lifelink nor this.
            // zero: no characteristics, no toxic ability to add up.
            let toxic: u32 = source.as_ref().map_or(0, |c| {
                c.abilities
                    .iter()
                    .map(|a| match a {
                        Ability::Keyword(Keyword::Toxic(n)) => *n,
                        // zero: an ability that isn't toxic adds nothing to its total.
                        _ => 0,
                    })
                    .sum()
            });
            for q in hit.players {
                self.players[q.0 as usize].poison += toxic;
                hit_players.push((*s, controller, q));
            }
        }
        // One event for all of it: a creature dealt damage by two at once
        // is dealt it once (CR 510.2).
        if !dealt.is_empty() {
            self.trigger_on(Event::Damaged(dealt));
        }
        // CR 603.2c: "whenever a source deals damage to this creature"
        // is an occurrence for each source.
        for (object, source, amount) in damaged_by {
            self.trigger_on(Event::DamagedBy {
                object,
                by: EventPlayer::ControllerOf(source),
                amount,
            });
        }
        for (source, amount) in dealt_by {
            self.trigger_on(Event::DealtBy { source, amount });
        }
        let lost = self
            .lost_together
            .take()
            .expect("opened as the combat damage was dealt");
        for (player, amount) in lost {
            self.trigger_on(Event::LostLife { player, amount });
        }
        for (s, controller, player) in hit_players {
            self.trigger_on(Event::DamagedPlayer {
                source: s,
                player,
                combat: true,
            });
            self.trigger_on(Event::PlayerDamaged { player, controller });
        }
        if first {
            if let Some(c) = self.combat.as_mut() {
                c.struck.extend(sources);
            }
        }
        self.give_priority(self.active, 0);
    }

    fn proceed(&mut self, then: Then) {
        match then {
            Then::Priority(p) => self.give_priority(p, 0),
            Then::Resume(at) => self.follow(at),
        }
    }

    /// The card enters the battlefield under `controller`'s control,
    /// tapped if the instruction putting it there says so or its own
    /// replacement effect does, then `then`. Which of those apply is read
    /// off the permanent as it would exist on the battlefield (CR 614.12),
    /// so a land that enters having lost its abilities enters untapped.
    fn enter(&mut self, card: CardId, controller: PlayerId, put_tapped: bool, then: Then) {
        // CR 707.5, 614.12: entering as a copy is chosen first, since the
        // copy's text is what the rest of how it enters is read from; the
        // order is its controller's to choose (CR 616.1), and this is the
        // one the copy's own replacement effects need.
        if let Some((a, of)) = self.as_copy(card, controller) {
            let (may, copy_tapped, except) = (a.may, a.tapped, a.except.clone());
            if !of.is_empty() {
                self.waiting = Waiting::EnterAsCopy {
                    player: controller,
                    card,
                    of,
                    may,
                    tapped: put_tapped,
                    copy_tapped,
                    except,
                    then,
                };
                return;
            }
        }
        self.enter_as_itself(card, controller, put_tapped, then);
    }

    /// `enter`, once whether it enters as a copy is settled.
    fn enter_as_itself(
        &mut self,
        card: CardId,
        controller: PlayerId,
        put_tapped: bool,
        then: Then,
    ) {
        let HowEnters {
            tapped,
            pays,
            discard,
            reveals,
        } = self.entering(card, controller);
        let tapped = tapped || put_tapped;
        if let Some(filter) = discard {
            self.waiting = Waiting::DiscardToEnter {
                player: controller,
                card,
                filter,
                tapped,
                then,
            };
            return;
        }
        match pays {
            // CR 614.12a: the choice is made before it enters. Paying is
            // a choice even when something else has it enter tapped.
            Some(life) if self.player(controller).life >= life as i32 => {
                self.waiting = Waiting::PayOrEnterTapped {
                    player: controller,
                    card,
                    life,
                    tapped,
                    then,
                };
            }
            // CR 119.4: unable to pay the life, so nothing to choose.
            Some(_) => self.place(card, controller, true, then),
            // CR 614.12a: the choice is made before it enters, among the
            // cards in hand, by their types. A card whose type line the
            // engine can't read may be one to reveal or not.
            None => match reveals {
                Some(_)
                    if self
                        .player(controller)
                        .hand
                        .iter()
                        .any(|c| self.known(*c).is_some_and(|k| k.printed.is_none())) =>
                {
                    self.halted = Some(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a land").to_string(),
                        refusal: Unrunnable::new(
                            "RevealOrEnterTapped with an unread card in hand",
                            "may reveal a card from the hand by its types, and the type line \
                             of one there is one the engine can't read",
                        ),
                    });
                }
                Some(filter) => {
                    self.waiting = Waiting::RevealOrEnterTapped {
                        player: controller,
                        card,
                        filter,
                        tapped,
                        then,
                    };
                }
                None => self.place(card, controller, tapped, then),
            },
        }
    }

    /// The cards in `player`'s hand `filter` matches, by their printed
    /// characteristics, and how many cards there are hidden, which it may
    /// or may not match.
    fn in_hand_matching(&self, player: PlayerId, filter: &CardFilter) -> (Vec<CardId>, usize) {
        let hand = &self.player(player).hand;
        let legal = hand
            .iter()
            .copied()
            .filter(|c| {
                self.known(*c)
                    .and_then(|k| k.printed.as_ref())
                    .is_some_and(|ch| filter.matches(ch))
            })
            .collect();
        (
            legal,
            hand.iter().filter(|c| self.known(**c).is_none()).count(),
        )
    }

    /// Which of the card's own replacement effects on how it enters apply,
    /// read off the permanent as it would exist on the battlefield (CR
    /// 614.12): whether one has it enter tapped, and the life one offers to
    /// pay instead. A condition counts the permanents its controller
    /// controls, never itself, since it isn't on the battlefield yet.
    fn entering(&self, card: CardId, controller: PlayerId) -> HowEnters {
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let mut would = self.layer_state();
        let id = would.enter(chars, runs.lowered.statics.clone());
        let now = characteristics(&would);
        let me = &now[&id];
        let holds = |cond: &YouControl| {
            let n = now
                .iter()
                .filter(|(o, c)| {
                    **o != id
                        && c.controller == controller
                        && cond.any_of.iter().any(|f| {
                            f.matches(&Seen {
                                id: **o,
                                chars: c,
                                source: id,
                                source_chars: me,
                                source_attached_to: None,
                                source_chosen: None,
                                token: would.objects[*o].token,
                                attacking: would.attacking.contains(*o),
                                blocking: would.blocking.contains(*o),
                                source_defending: self.defending(id),
                            })
                        })
                })
                .count();
            cond.count.holds(n as u32)
        };
        let mut how = HowEnters::default();
        for (n, e) in &runs.enters {
            if !me.abilities.contains(&Ability::Unread(*n)) {
                continue;
            }
            match e {
                Enters::Tapped => how.tapped = true,
                Enters::TappedUnless(cond) => how.tapped |= !holds(cond),
                Enters::TappedIf(cond) => how.tapped |= holds(cond),
                Enters::TappedUnlessPaysLife(life) => how.pays = Some(*life),
                Enters::TappedUnlessReveals(f) => how.reveals = Some(f.clone()),
                Enters::DiscardOrGraveyard(f) => how.discard = Some(f.clone()),
                Enters::WithCounters(..)
                | Enters::WithCountersPerCard { .. }
                | Enters::ChooseCreatureType
                | Enters::ChooseName
                | Enters::Prepared
                | Enters::AsCopy(_) => {}
            }
        }
        how
    }

    /// Whether a permanent on the battlefield has the object about to enter
    /// enter tapped (CR 614.1d), judged by its characteristics as it would
    /// exist there (CR 614.12): Authority of the Consuls' "Creatures your
    /// opponents control enter tapped." Only effects that already exist
    /// apply (CR 614.12), so the source is read as it is before the object
    /// enters, without that object's statics, and a permanent the same
    /// instruction put onto the battlefield with it is none.
    fn tapped_by_others(
        &self,
        chars: &Chars,
        statics: &[crate::model::StaticAbility],
        token: bool,
    ) -> bool {
        // No instruction putting several onto the battlefield at once:
        // zero: then none entered with this one
        let batch = self.entering.as_deref().unwrap_or_default();
        let sources: Vec<(ObjectId, &Filter, u16)> = self
            .permanents
            .iter()
            .filter(|(id, _)| !batch.contains(id))
            .filter_map(|(id, perm)| match self.known(perm.card).map(|k| &k.runs) {
                Some(Ok(runs)) => Some((id, runs)),
                // A face-down permanent has no abilities (CR 708.2a), and a
                // copy whose values don't run was refused as it was made.
                _ => None,
            })
            .flat_map(|(id, runs)| runs.taps_entering.iter().map(|(n, f)| (*id, f, *n)))
            .collect();
        if sources.is_empty() {
            return false;
        }
        let before = self.characteristics();
        let mut would = self.layer_state();
        let id = if token {
            would.create_token(chars.clone(), statics.to_vec())
        } else {
            would.enter(chars.clone(), statics.to_vec())
        };
        let me = &characteristics(&would)[&id];
        sources.into_iter().any(|(src, filter, n)| {
            let source_chars = &before[&src];
            source_chars.abilities.contains(&Ability::Unread(n))
                && filter.matches(&Seen {
                    id,
                    chars: me,
                    source: src,
                    source_chars,
                    source_attached_to: self.battlefield.objects[&src].attached_to,
                    source_chosen: self.battlefield.objects[&src].chosen_type.as_ref(),
                    token,
                    attacking: false,
                    blocking: false,
                    source_defending: self.defending(src),
                })
        })
    }

    /// Whether the card's own "as this enters, choose a creature type" or
    /// "… choose a card name" applies as it would enter (CR 614.12).
    fn chooses_as_enters(&self, card: CardId, controller: PlayerId) -> bool {
        self.chooses(card, controller, &Enters::ChooseCreatureType)
            || self.chooses(card, controller, &Enters::ChooseName)
    }

    /// Whether the card's own `choice` applies as it would enter (CR
    /// 614.12).
    fn chooses(&self, card: CardId, controller: PlayerId, choice: &Enters) -> bool {
        let runs = self.runs_of(card);
        if !runs.enters.values().any(|e| e == choice) {
            return false;
        }
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let mut would = self.layer_state();
        let id = would.enter(chars, runs.lowered.statics.clone());
        let me = &characteristics(&would)[&id];
        runs.enters
            .iter()
            .any(|(n, e)| e == choice && me.abilities.contains(&Ability::Unread(*n)))
    }

    /// The card's own "enter as a copy of", if it applies as it would
    /// enter (CR 614.12), and the permanents it may copy: those its filter
    /// matches but face-down ones, whose copiable values no text gives
    /// (CR 707.2) and which nothing here copies.
    fn as_copy(&self, card: CardId, controller: PlayerId) -> Option<(&AsCopy, Vec<ObjectId>)> {
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let mut would = self.layer_state();
        let id = would.enter(chars, runs.lowered.statics.clone());
        let now = characteristics(&would);
        let me = &now[&id];
        let a = runs.enters.iter().find_map(|(n, e)| match e {
            Enters::AsCopy(a) if me.abilities.contains(&Ability::Unread(*n)) => Some(a),
            _ => None,
        })?;
        let of = now
            .iter()
            .filter(|(o, c)| {
                **o != id
                    && self.permanents.get(*o).is_some_and(|p| !p.face_down)
                    && a.of.matches(&Seen {
                        id: **o,
                        chars: c,
                        source: id,
                        source_chars: me,
                        source_attached_to: None,
                        source_chosen: None,
                        token: would.objects[*o].token,
                        attacking: would.attacking.contains(*o),
                        blocking: would.blocking.contains(*o),
                        source_defending: self.defending(id),
                    })
            })
            .map(|(o, _)| *o)
            .collect();
        Some((a, of))
    }

    /// A permanent's copiable values (CR 707.2): those a copy effect gave
    /// it, or its card's face up (CR 707.8); `None` for a face-down one.
    fn copiable(&self, o: ObjectId) -> Option<Arc<Known>> {
        let perm = self.permanents.get(&o).filter(|p| !p.face_down)?;
        self.known_arc(perm.card).cloned()
    }

    /// The card becomes a copy of `copied`, with the exceptions (CR 707.9):
    /// "except it has this ability" adds the line of the ability making
    /// the copy, `this`, to the copied rules text (CR 707.9a). A copy of a
    /// copy has what the copy has (CR 707.3). One whose exceptions can't
    /// be made, or whose copiable values with them the engine can't run,
    /// is no copy, and why is the error.
    fn make_copy(
        &mut self,
        card: CardId,
        copied: &Arc<Known>,
        except: &[lower::Except],
        this: Option<&str>,
    ) -> Result<(), Unrunnable> {
        let values = excepted(copied, except, this)?;
        self.copies.push_back(values);
        self.cards[card.0 as usize].copy = Some(CopyId(self.copies.len() as u32 - 1));
        Ok(())
    }

    /// Embalm or eternalize resolving: a token copy of the ability's source
    /// card, which its cost exiled, as that card's copiable values are
    /// with the keyword's exceptions (CR 702.128a, 702.129a, 707.9b).
    fn create_copy_of_card(&mut self, at: &Resuming, except: &[lower::Except]) {
        let source = at.what.card();
        let Some(copied) = self.known_arc(source).cloned() else {
            unreachable!("only a known card's ability resolves")
        };
        let values = match excepted(&copied, except, None) {
            Ok(v) => v,
            Err(refusal) => {
                self.halted = Some(Rejected::Refused {
                    card: copied.text.name.clone(),
                    refusal,
                });
                return;
            }
        };
        self.entering.get_or_insert_with(Vec::new);
        self.cards.push_back(CardEntry {
            owner: at.controller,
            commander: false,
            made: Made::Token,
            face: Face::One(values),
            copy: None,
        });
        let card = CardId(self.cards.len() as u32 - 1);
        self.arrive(card, at.controller, false);
        self.created += 1;
        self.entered();
    }
}

/// `copied`'s copiable values with a copy effect's exceptions (CR 707.9):
/// "except it has this ability" adds the line of the ability making the
/// copy, `this`, to the copied rules text (CR 707.9a). Exceptions the
/// engine can't make, or values with them it can't run, are the error.
fn excepted(
    copied: &Arc<Known>,
    except: &[lower::Except],
    this: Option<&str>,
) -> Result<Arc<Known>, Unrunnable> {
    let mut text = copied.text.clone();
    // CR 707.9d: an exception that sets a characteristic doesn't copy
    // a characteristic-defining ability that defines it, which the
    // engine can't take out of a card's text. Any static setting colors
    // is refused, one coloring other objects too.
    let statics = match &copied.runs {
        Ok(r) => r.lowered.statics.as_slice(),
        Err(r) => return Err(r.clone()),
    };
    let defines = |pt: bool| {
        statics.iter().flat_map(|s| &s.ops).any(|op| match op {
            model::Op::DefinePt { .. } => pt,
            model::Op::SetColors(_) => !pt,
            _ => false,
        })
    };
    for e in except {
        let defined = match e {
            lower::Except::Colors(_) => defines(false),
            lower::Except::Pt(_) => defines(true),
            _ => false,
        };
        if defined {
            return Err(Unrunnable::new(
                    "a copy that sets what a characteristic-defining ability defines",
                    format!(
                        "the game can't leave {}'s characteristic-defining ability out of a copy (CR 707.9d)",
                        text.name
                    ),
                ));
        }
    }
    for e in except {
        match (e, this, &mut text.oracle) {
            // A text that runs is one face's (`CardText::as_card`), so
            // these are its own.
            (lower::Except::Colors(colors), ..) => text.colors = colors.clone(),
            (lower::Except::Pt(pt), ..) => text.pt = Some(*pt),
            (lower::Except::NoManaCost, ..) => {
                text.mana_cost = String::new();
                text.mana_value = 0;
            }
            (lower::Except::HasThisAbility, Some(line), Oracle::OneFace(rules)) => {
                if !rules.is_empty() {
                    rules.push('\n');
                }
                rules.push_str(line);
            }
            (lower::Except::Has(lines), _, Oracle::OneFace(rules)) => {
                for line in lines {
                    if !rules.is_empty() {
                        rules.push('\n');
                    }
                    rules.push_str(line);
                }
            }
            (lower::Except::AlsoIs(words), ..) => {
                text.type_line = also_is(&text.type_line, words).ok_or_else(|| {
                    Unrunnable::new(
                        "a copy that is also a subtype",
                        format!(
                            "{} can't gain a subtype none of its types has (CR 205.3d)",
                            text.name
                        ),
                    )
                })?;
            }
            (lower::Except::Has(_), ..) => {
                return Err(Unrunnable::new(
                    "a copy that has abilities",
                    "the game can't add abilities to a copy of a face of two texts yet",
                ))
            }
            // CR 707.9a: "this ability" is the printed line of the
            // ability making the copy; one whose line isn't known, or
            // a face of two texts, can't keep it.
            (lower::Except::HasThisAbility, ..) => return Err(Unrunnable::new(
                "a copy that has this ability",
                "the game can't give a copy the ability that made it, whose text it doesn't know",
            )),
        }
    }
    let values = if text == copied.text {
        Arc::clone(copied)
    } else {
        known(text)
    };
    if let Err(r) = &values.runs {
        return Err(r.clone());
    }
    Ok(values)
}

impl Game {
    /// A permanent becomes a copy where it is (CR 707.4), its layer 1
    /// values the copy's from now on (CR 613.2a). Copiable values the
    /// engine can't run, which an exception's line could make of a copy
    /// that runs, are no copy it makes.
    fn become_copy(
        &mut self,
        id: ObjectId,
        copied: &Arc<Known>,
        except: &[lower::Except],
        this: Option<&str>,
    ) {
        let card = self.permanents[&id].card;
        // A copy the engine can't make is refused, never left uncopied.
        if let Err(refusal) = self.make_copy(card, copied, except, this) {
            self.halted = Some(Rejected::Refused {
                card: copied.text.name.clone(),
                refusal,
            });
            return;
        }
        let Ok(runs) = &self.known(card).expect("a copy is known").runs else {
            unreachable!("a copy made runs")
        };
        let mut chars = runs.lowered.chars.clone();
        chars.controller = self.battlefield.objects[&id].printed.controller;
        let statics = runs.lowered.statics.clone();
        self.battlefield.become_copy(id, chars, statics);
    }

    /// What the engine runs of the text an ability is printed on.
    fn face_runs(&self, card: CardId, printed: Printed) -> &Runnable {
        self.printed(card, printed)
            .runs
            .as_ref()
            .expect("only a card that runs has abilities")
    }

    fn runs_of(&self, card: CardId) -> &Runnable {
        match self.known(card) {
            Some(k) => k.runs.as_ref().expect("only a card that runs enters"),
            None => unreachable!("only a known card enters"),
        }
    }

    /// The permanent becomes untapped, unless it has a stun counter, one
    /// of which is removed instead (CR 122.1d). Only a tapped permanent
    /// can be untapped (CR 701.26b), so an untapped one keeps its
    /// counters.
    fn untap(&mut self, o: ObjectId) {
        let Some(perm) = self.permanents.get_mut(&o) else {
            return;
        };
        if !perm.tapped {
            return;
        }
        let stunned = self
            .battlefield
            .objects
            .get(&o)
            .is_some_and(|ob| ob.counters.contains_key(&Counter::Stun));
        if stunned {
            let card = perm.card;
            self.battlefield.remove_counters(o, &Counter::Stun, 1);
            let controller = self.characteristics()[&o].controller;
            self.unstunned.push_back((controller, card));
        } else {
            perm.tapped = false;
        }
    }

    /// The card is put onto the battlefield, a new object (CR 400.7).
    fn place(&mut self, card: CardId, controller: PlayerId, tapped: bool, then: Then) {
        // CR 614.12a: the name is chosen before it enters.
        if self.chooses(card, controller, &Enters::ChooseName) {
            self.waiting = Waiting::ChooseNameEntering {
                player: controller,
                card,
                tapped,
                then,
            };
            return;
        }
        // CR 614.12a: the type is chosen before it enters.
        if self.chooses(card, controller, &Enters::ChooseCreatureType) {
            self.waiting = Waiting::ChooseCreatureType {
                player: controller,
                card,
                tapped,
                then,
            };
            return;
        }
        self.arrive(card, controller, tapped);
        self.proceed(then);
    }

    /// The card arrives on the battlefield, and what waits for that
    /// triggers.
    fn arrive(&mut self, card: CardId, controller: PlayerId, tapped: bool) {
        self.arrive_attached(card, controller, tapped, None);
    }

    /// As `arrive`, with the creature type or name chosen as it entered,
    /// there before anything sees it enter.
    fn arrive_chosen(&mut self, card: CardId, controller: PlayerId, tapped: bool, chosen: Chosen) {
        self.arrive_with(card, controller, tapped, None, Some(chosen), None);
    }

    /// As `arrive`, attached to `to` as it enters, as an Aura spell
    /// resolves (CR 608.3c).
    fn arrive_attached(
        &mut self,
        card: CardId,
        controller: PlayerId,
        tapped: bool,
        to: Option<ObjectId>,
    ) {
        self.arrive_with(card, controller, tapped, to, None, None);
    }

    fn arrive_with(
        &mut self,
        card: CardId,
        controller: PlayerId,
        tapped: bool,
        to: Option<ObjectId>,
        chosen: Option<Chosen>,
        extra: Option<(Counter, u32)>,
    ) {
        let (chosen, named) = match chosen {
            None => (None, None),
            Some(Chosen::Type(t)) => (Some(t), None),
            Some(Chosen::Name(n)) => (None, Some(n)),
        };
        // A way in that skipped the choice would leave "the chosen name"
        // naming nothing it should (CR 614.12a).
        if named.is_none() && self.chooses(card, controller, &Enters::ChooseName) {
            self.halted = Some(Rejected::Refused {
                card: self.face_name(card).unwrap_or("a card").to_string(),
                refusal: Unrunnable::new(
                    "a card name chosen as it enters, by this way in",
                    "puts a permanent onto the battlefield that chooses a card name as it \
                     enters by a way the game can't ask that choice in yet (CR 614.12a)",
                ),
            });
            return;
        }
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let statics = runs.lowered.statics.clone();
        let protector = match self.protector(card, &chars) {
            Ok(p) => p,
            Err(refusal) => {
                self.halted = Some(Rejected::Refused {
                    card: self.face_name(card).unwrap_or("a battle").to_string(),
                    refusal,
                });
                return;
            }
        };
        let loyalty = match self.printed_loyalty(card, &chars) {
            Ok(n) => n,
            Err(refusal) => {
                self.halted = Some(Rejected::Refused {
                    card: self.face_name(card).unwrap_or("a planeswalker").to_string(),
                    refusal,
                });
                return;
            }
        };
        let token = self.cards[card.0 as usize].made == Made::Token;
        let tapped = tapped || self.tapped_by_others(&chars, &statics, token);
        let id = if token {
            self.battlefield.create_token(chars, statics)
        } else {
            self.battlefield.enter(chars, statics)
        };
        self.permanents.insert(
            id,
            Permanent {
                card,
                tapped,
                since: self.turn,
                entered: self.turn,
                damage: 0,
                deathtouched: false,
                face_down: false,
                protector: protector.map(|(p, _)| p),
                named,
            },
        );
        // CR 614.1c, 122.6: with its counters as it enters, before what
        // waits for it to enter looks.
        let counters: Vec<(Counter, u32)> = self
            .runs_of(card)
            .enters
            .values()
            .filter_map(|e| match e {
                Enters::WithCounters(c, n) => Some((c.clone(), *n)),
                Enters::WithCountersPerCard {
                    counter,
                    named,
                    filter,
                } => {
                    let yard = &self.players[controller.0 as usize].graveyard;
                    // A hidden card there may be one it counts: the game
                    // refuses, and no counters are put on it.
                    if self.unread(
                        yard.iter().copied(),
                        self.face_name(card).unwrap_or("a permanent"),
                        "EntersWithCounters for each card in a graveyard",
                    ) {
                        return None;
                    }
                    // A card whose type line the engine couldn't read, or
                    // with an ability it can't, which may define what it is
                    // there (CR 604.3: changeling), may be one it counts.
                    let mut known = Vec::new();
                    for c in yard {
                        match self.known(*c) {
                            Some(k) if k.runs.is_ok() => match &k.printed {
                                Some(ch) => known.push((&k.text.name, ch)),
                                None => return self.unreadable_in_graveyard(card),
                            },
                            _ => return self.unreadable_in_graveyard(card),
                        }
                    }
                    let n = known
                        .into_iter()
                        .filter(|(name, ch)| {
                            named.as_ref().is_none_or(|n| *name == n) && filter.matches(ch)
                        })
                        .count() as u32;
                    Some((counter.clone(), n))
                }
                _ => None,
            })
            .chain(extra)
            .chain(protector.map(|(_, defense)| (Counter::named("defense"), defense)))
            .chain(loyalty.map(|n| (Counter::loyalty(), n)))
            .collect();
        for (c, n) in counters {
            self.battlefield.put_counters(id, c, n);
        }
        if let Some(to) = to {
            self.battlefield.attach(id, to);
        }
        if let Some(o) = self.battlefield.objects.get_mut(&id) {
            o.chosen_type = chosen;
        }
        if self
            .runs_of(card)
            .enters
            .values()
            .any(|e| *e == Enters::Prepared)
        {
            self.prepare(id);
        }
        match self.entering.as_mut() {
            Some(batch) => batch.push(id),
            None => self.trigger_on(Event::Entered(id)),
        }
    }

    /// How many copies of a prepare spell named `name` the game has made
    /// in exile (CR 722.3c), cast or not.
    pub fn prepare_copies_made(&self, name: &str) -> usize {
        self.cards
            .iter()
            .filter(|e| e.made == Made::CardCopy)
            .filter(|e| e.face.up().is_some_and(|k| k.text.name == name))
            .count()
    }

    /// `id` becomes prepared (CR 722.3a): its controller creates a copy
    /// of it in exile with only its prepare spell's characteristics,
    /// which they own and may cast (CR 722.3c, 112.2a). A permanent with
    /// no prepare spell, or prepared already, doesn't (CR 722.3a).
    fn prepare(&mut self, id: ObjectId) {
        if self.prepared.values().any(|o| *o == id) {
            return;
        }
        let perm = self
            .permanents
            .get(&id)
            .expect("a permanent being prepared");
        let card = perm.card;
        // CR 708.2: a face-down permanent has no prepare spell.
        if perm.face_down {
            return;
        }
        let entry = &self.cards[card.0 as usize];
        let refuse = |why: &str| Rejected::Refused {
            card: self.face_name(card).unwrap_or("a permanent").to_string(),
            refusal: Unrunnable::new(why.to_string(), format!("the game can't prepare {why} yet")),
        };
        let two = match (&entry.face, entry.made, entry.copy) {
            (Face::Two(two, _), _, None) if two.layout == TwoFaced::Prepare => two,
            // A card's own faces are all it is: one with none is no
            // preparation card.
            (_, Made::Card, None) => return,
            // Values a copy effect gave it, or a token, may carry a
            // prepare spell (CR 722.2b), which the engine's copiable
            // values don't keep.
            _ => {
                self.halted = Some(refuse("a copy that may have a prepare spell"));
                return;
            }
        };
        // A copy of a card resolving as a permanent spell would enter as
        // one, which no object here does.
        let spell = two.back.printed.as_ref();
        if !spell.is_some_and(|ch| ch.is(CardType::Instant) || ch.is(CardType::Sorcery)) {
            self.halted = Some(refuse("a prepare spell that isn't an instant or sorcery"));
            return;
        }
        let face = Face::One(Arc::clone(&two.back));
        let controller = self.characteristics()[&id].controller;
        self.cards.push_back(CardEntry {
            owner: controller,
            commander: false,
            made: Made::CardCopy,
            face,
            copy: None,
        });
        let copy = CardId(self.cards.len() as u32 - 1);
        self.put_in_exile(copy);
        self.prepared.insert(copy, id);
    }

    /// A permanent entering with counters for each card in a graveyard of
    /// some kind, where a card there may be of it or not: refused, and no
    /// counters put on it.
    fn unreadable_in_graveyard<T>(&self, card: CardId) -> Option<T> {
        self.unknowable
            .borrow_mut()
            .get_or_insert_with(|| Rejected::Refused {
                card: self.face_name(card).unwrap_or("a permanent").to_string(),
                refusal: Unrunnable::new(
                    "EntersWithCounters for each card in a graveyard",
                    "counts the cards in a graveyard by what they are, and one of them has an \
                     ability or a type line the engine can't read",
                ),
            });
        None
    }

    /// The loyalty counters a planeswalker enters with, its printed
    /// loyalty (CR 306.5b), or `None` for any other permanent. One printed
    /// "X", or a token copy whose text carries none, is refused by name.
    fn printed_loyalty(&self, card: CardId, chars: &Chars) -> Result<Option<u32>, Unrunnable> {
        if !chars.is(CardType::Planeswalker) {
            return Ok(None);
        }
        self.known(card)
            .and_then(|k| k.text.loyalty)
            .map(Some)
            .ok_or_else(|| {
                Unrunnable::new("Planeswalker", "a planeswalker with no printed loyalty")
            })
    }

    /// A battle's protector and the defense counters it enters with, or
    /// `None` for any other permanent. A Siege's controller chooses its
    /// protector among their opponents (CR 310.12a); with one opponent
    /// that is no choice, and with several the engine has no decision for
    /// it yet. It enters with its printed defense in defense counters (CR
    /// 310.4b).
    fn protector(
        &self,
        card: CardId,
        chars: &Chars,
    ) -> Result<Option<(PlayerId, u32)>, Unrunnable> {
        if !chars.is(CardType::Battle) {
            return Ok(None);
        }
        if !is_siege(chars) {
            return Err(Unrunnable::new(
                "Battle",
                "a battle that isn't a Siege chooses its protector",
            ));
        }
        let defense = self
            .card(card)
            .and_then(|t| t.defense)
            .ok_or_else(|| Unrunnable::new("Battle", "a battle with no printed defense"))?;
        let opponents: Vec<PlayerId> = (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| *q != chars.controller && !self.player(*q).left)
            .collect();
        match opponents.as_slice() {
            [q] => Ok(Some((*q, defense))),
            _ => Err(Unrunnable::new(
                "Siege",
                "a Siege's protector is chosen among several opponents, or none",
            )),
        }
    }

    /// CR 508.4: put onto the battlefield attacking `q`, it is attacking
    /// but never attacked, so nothing waiting for attackers declared
    /// sees it. It isn't attacking outside combat, nor when it is a
    /// noncreature or its controller isn't the attacking player (CR
    /// 506.3a–b); entering after blockers are declared, it is unblocked
    /// (CR 506.3d).
    fn enter_attacking(&mut self, id: ObjectId, controller: PlayerId, q: PlayerId) {
        let creature = self
            .characteristics()
            .get(&id)
            .is_some_and(|c| c.is(CardType::Creature));
        if controller != self.active || !creature {
            return;
        }
        if let Some(combat) = self.combat.as_mut() {
            combat.attackers.insert(id, q);
            self.battlefield.attacking.insert(id);
        }
    }

    /// CR 603.6a: the permanents one instruction put onto the battlefield
    /// all entered at once, so each one's enters triggers see the others.
    fn entered(&mut self) {
        for id in self.entering.take().unwrap_or_default() {
            if self.permanents.contains_key(&id) {
                self.trigger_on(Event::Entered(id));
            }
        }
    }

    /// A face-down spell becomes a face-down permanent: a 2/2 with no
    /// abilities, so nothing of its own applies as it enters (CR 708.3),
    /// what waits for a creature to enter triggering.
    fn arrive_face_down(&mut self, card: CardId, controller: PlayerId) {
        // CR 708.3: its own statics have no effect, but another
        // permanent's replacement sees the 2/2 creature it is (CR 708.2a).
        let tapped = self.tapped_by_others(&face_down_chars(controller), &[], false);
        let id = self
            .battlefield
            .enter(face_down_chars(controller), Vec::new());
        self.permanents.insert(
            id,
            Permanent {
                card,
                tapped,
                since: self.turn,
                entered: self.turn,
                damage: 0,
                deathtouched: false,
                face_down: true,
                protector: None,
                named: None,
            },
        );
        self.trigger_on(Event::Entered(id));
    }

    /// A face-down permanent turns face up: its card's characteristics and
    /// abilities, the same object, and abilities relating to it entering
    /// neither trigger nor apply (CR 708.8, 702.37e). What waits for it to
    /// be turned face up triggers.
    fn turn_face_up(&mut self, id: ObjectId) {
        let Some(perm) = self.permanents.get_mut(&id) else {
            return;
        };
        perm.face_down = false;
        let card = perm.card;
        let controller = self.battlefield.objects[&id].printed.controller;
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let statics = runs.lowered.statics.clone();
        self.battlefield.turn_over(id, chars, statics);
        self.trigger_on(Event::TurnedFaceUp(id));
    }

    /// A permanent transforms, turned over to its other face, the same
    /// object with a new timestamp (CR 701.27a, 712.18, 613.7g); one that
    /// isn't a transforming double-faced card, or would transform into
    /// an instant or sorcery face, doesn't (CR 701.27c–d). What waits for
    /// it to transform triggers (CR 701.27e).
    fn transform(&mut self, id: ObjectId) {
        let card = self.permanents[&id].card;
        let Some(two) = self
            .two_faces(card)
            .filter(|t| t.layout == TwoFaced::Transforming)
        else {
            return;
        };
        let to = match self.side_up(card) {
            Side::Front => Side::Back,
            Side::Back => Side::Front,
        };
        let face = &two.face(to).text.type_line;
        if type_words(face).any(|w| w == "Instant" || w == "Sorcery") {
            return;
        }
        // A face the engine can't run (`Face::of`) would be up with
        // nothing of it run.
        if let Err(why) = &two.face(to).runs {
            self.halted.get_or_insert(Rejected::Refused {
                card: two.front.text.name.clone(),
                refusal: Unrunnable::new(
                    format!("its back face: {}", why.node),
                    format!("it transforms into a face the engine can't run: {why}"),
                ),
            });
            return;
        }
        self.turn_up(card, to);
        let controller = self.battlefield.objects[&id].printed.controller;
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let statics = runs.lowered.statics.clone();
        self.battlefield.turn_over(id, chars, statics);
        self.transformed += 1;
        self.trigger_on(Event::Transformed(id));
    }

    /// Exactly `count` distinct cards of `p`'s hand.
    fn chosen_from_hand(&self, p: PlayerId, count: usize, cards: &[CardId]) -> bool {
        let hand = &self.player(p).hand;
        let distinct: BTreeSet<CardId> = cards.iter().copied().collect();
        distinct.len() == count && cards.len() == count && cards.iter().all(|c| hand.contains(c))
    }

    /// A discarded card goes to a public zone, the graveyard (CR 400.2),
    /// so it is one whose name is known.
    fn can_discard(&self, p: PlayerId, count: usize, cards: &[CardId]) -> bool {
        self.chosen_from_hand(p, count, cards) && cards.iter().all(|c| self.known(*c).is_some())
    }

    /// CR 701.9a: from the hand to the graveyard, but a card with
    /// madness to exile instead, its trigger waiting (CR 702.35a).
    fn discard(&mut self, p: PlayerId, cards: &[CardId]) {
        self.discard_as(p, cards, false)
    }

    /// CR 701.9a: each card discarded is an event of its own (CR 603.2c);
    /// a cycling cost's discard is one that "cycles" also names (CR
    /// 702.29a, 702.29d).
    fn discard_as(&mut self, p: PlayerId, cards: &[CardId], cycled: bool) {
        let player = &mut self.players[p.0 as usize];
        player.hand.keep(|c| !cards.contains(c));
        for c in cards {
            // A card the engine refuses may still have madness, which
            // would replace this discard.
            if let Some(k) = self.known(*c) {
                if let (Err(why), true) = (&k.runs, says_madness(&k.text.rules_text())) {
                    self.halted = Some(Rejected::Refused {
                        card: k.text.name.clone(),
                        refusal: why.clone(),
                    });
                    return;
                }
            }
            match self.madness_trigger(*c) {
                Some(n) => {
                    self.put_in_exile(*c);
                    self.madness.insert(*c);
                    self.pending.push_back(Pending {
                        source: *c,
                        object: None,
                        ability: TriggerOf::Printed(Printed::Face(Side::Front), n),
                        controller: p,
                        triggering: None,
                        amount: None,
                        player: None,
                        ordered: false,
                        exiled: None,
                    });
                }
                None => self.put_into_graveyard(p, *c, Left::Elsewhere),
            }
            self.trigger_on(Event::Discarded {
                player: p,
                card: *c,
                cycled,
            });
        }
    }

    /// The index of a card's madness trigger, if it has madness.
    fn madness_trigger(&self, c: CardId) -> Option<u16> {
        let runs = self.known(c)?.runs.as_ref().ok()?;
        runs.triggered
            .iter()
            .find(|(_, t)| t.event == TriggerEvent::ExiledByMadness)
            .map(|(n, _)| *n)
    }

    /// CR 121.1, 121.4: a card drawn, which what waits for it triggers
    /// on; from an empty library, none is.
    fn draw(&mut self, p: PlayerId) {
        let player = &mut self.players[p.0 as usize];
        match player.library.pop_front() {
            Some(c) => {
                player.hand.push_back(c);
                player.drawn.push_back(c);
                self.trigger_on(Event::Drew(p));
            }
            None => player.drew_from_empty = true,
        }
    }

    fn in_game(&self) -> usize {
        self.players.iter().filter(|p| !p.left).count()
    }

    /// The next player after `p` in turn order who is still in the game.
    fn next_in_game(&self, p: PlayerId) -> PlayerId {
        let n = self.players.len();
        (1..=n)
            .map(|i| PlayerId(((p.0 as usize + i) % n) as u8))
            .find(|q| !self.player(*q).left)
            .unwrap_or(p)
    }

    fn begin_turn(&mut self, p: PlayerId) {
        self.turn += 1;
        self.battlefield.active = Some(p);
        self.bottomed = 0;
        self.left_this_turn.clear();
        self.cast_this_turn.clear();
        self.unstunned.clear();
        self.returned = 0;
        self.transformed = 0;
        self.milled.clear();
        self.shuffled = 0;
        self.created = 0;
        self.discarded = 0;
        self.used = OrdSet::new();
        self.loyal = OrdSet::new();
        self.active = p;
        let player = &mut self.players[p.0 as usize];
        player.last_turn = player.turn_began;
        player.turn_began = Some(self.turn);
        for player in &mut self.players {
            player.lands_played = 0;
            player.lost_life = false;
            player.gained_life = 0;
            player.drawn = Vector::new();
        }
        self.run_from(Step::Untap);
    }

    /// Begin `step` and run the turn-based actions and the steps no one
    /// gets priority in, until a player has to decide.
    fn run_from(&mut self, mut step: Step) {
        loop {
            self.step = step;
            match step {
                // CR 502.3, and no one gets priority (CR 502.4). Phasing and
                // day/night (CR 502.1–502.2) aren't modelled.
                Step::Untap => {
                    let active = self.active;
                    let chars = self.characteristics();
                    // CR 701.43a–b: the exerting ends in this untap step.
                    let exerted: BTreeSet<ObjectId> = self
                        .exerted
                        .iter()
                        .filter(|(_, by)| *by == active)
                        .map(|(o, _)| *o)
                        .collect();
                    self.exerted.keep(|(_, by)| *by != active);
                    for (id, c) in chars {
                        if c.controller == active
                            && !self.stays_tapped(id, &c)
                            && !exerted.contains(&id)
                        {
                            self.untap(id);
                        }
                    }
                }
                Step::Draw => {
                    // CR 504.1, then what waits for the step triggers (CR
                    // 504.2).
                    self.draw(self.active);
                    self.trigger_on(Event::Begins(TurnStep::Draw));
                    return self.give_priority(self.active, 0);
                }
                // CR 503.1a, 513.1a.
                Step::Upkeep | Step::End => {
                    let s = if step == Step::Upkeep {
                        TurnStep::Upkeep
                    } else {
                        TurnStep::End
                    };
                    self.trigger_on(Event::Begins(s));
                    return self.give_priority(self.active, 0);
                }
                // CR 508.1: declaring no attackers is no choice when no
                // creature can attack.
                Step::DeclareAttackers => {
                    let p = self.active;
                    if self.can_attack(p).is_empty() {
                        self.combat = Some(Combat::default());
                        return self.give_priority(p, 0);
                    }
                    self.waiting = Waiting::Attackers { player: p };
                    return;
                }
                Step::DeclareBlockers => {
                    let attacked: BTreeSet<PlayerId> = self
                        .combat
                        .as_ref()
                        .map(|c| c.attackers.values().copied().collect())
                        .unwrap_or_default();
                    let n = self.players.len();
                    let rest = (1..n)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % n) as u8))
                        .filter(|q| attacked.contains(q))
                        .collect();
                    return self.declare_blockers(rest);
                }
                Step::FirstStrikeDamage => return self.combat_damage(true),
                Step::CombatDamage => return self.combat_damage(false),
                Step::Cleanup => {
                    let player = self.player(self.active);
                    let count = player.hand.len().saturating_sub(HAND_SIZE);
                    if count > 0 && !player.left {
                        self.waiting = Waiting::Discard {
                            player: self.active,
                            count,
                            random: false,
                            then: None,
                        };
                        return;
                    }
                    // CR 514.2.
                    let ended = std::mem::take(&mut self.until_end_of_turn);
                    self.extra_lands_this_turn.clear();
                    // "Until the end of your next turn": through a turn
                    // of theirs after the one it was given in.
                    let (active, turn) = (self.active, self.turn);
                    self.may_play = self
                        .may_play
                        .iter()
                        .filter(|(_, m)| {
                            !(m.until == lower::ExiledFor::EndOfYourNextTurn
                                && m.player == active
                                && m.given < turn)
                        })
                        .map(|(c, v)| (*c, *v))
                        .collect();
                    self.battlefield.end(&ended);
                    self.damage_multipliers.clear();
                    self.unpreventable = false;
                    self.cant_cast.clear();
                    self.shields.clear();
                    self.next_shields.clear();
                    self.exile_if_dies.clear();
                    self.cant_be_blocked.clear();
                    let ids: Vec<ObjectId> = self.permanents.keys().copied().collect();
                    for id in ids {
                        if let Some(perm) = self.permanents.get_mut(&id) {
                            perm.damage = 0;
                            perm.deathtouched = false;
                        }
                    }
                    // CR 514.3a: no one gets priority unless state-based
                    // actions were performed or abilities triggered
                    // (madness's, of a card discarded to hand size).
                    if self.state_based_actions() != Checked::Nothing || !self.pending.is_empty() {
                        return self.give_priority(self.active, 0);
                    }
                }
                // CR 507.1: what waits for the beginning of combat.
                Step::BeginningOfCombat => {
                    self.trigger_on(Event::Begins(TurnStep::BeginningOfCombat));
                    return self.give_priority(self.active, 0);
                }
                // CR 505.1b: the turn's second main phase, the engine
                // making no additional one (CR 505.1a).
                Step::PostcombatMain => {
                    self.trigger_on(Event::Begins(TurnStep::SecondMain));
                    return self.give_priority(self.active, 0);
                }
                _ => return self.give_priority(self.active, 0),
            }
            match self.after(step) {
                Some(next) => step = next,
                None => return,
            }
        }
    }

    /// End the step with priority: all players passed with the stack empty.
    fn end_step(&mut self) {
        // A cleanup step with priority in it is followed by another
        // (CR 514.3a).
        let next = match self.step {
            Step::Cleanup => {
                self.empty_pools();
                Some(Step::Cleanup)
            }
            step => self.after(step),
        };
        if let Some(next) = next {
            self.run_from(next);
        }
    }

    /// Empty the pools as `step` ends (CR 500.5) and say which step is
    /// next, beginning the next turn after cleanup and returning `None`.
    fn after(&mut self, step: Step) -> Option<Step> {
        self.empty_pools();
        // CR 511.3.
        if step == Step::EndOfCombat {
            self.combat = None;
            self.battlefield.attacking.clear();
            self.battlefield.blocking.clear();
        }
        let mut next = step.next();
        while let Some(s) = next.filter(|s| self.skips(*s)) {
            next = s.next();
        }
        match next {
            // CR 103.8a: in a two-player game the starting player skips
            // their first draw step. In other multiplayer games no one
            // does (CR 103.8c).
            Some(Step::Draw) if self.turn == 1 && self.players.len() == 2 => {
                Some(Step::PrecombatMain)
            }
            Some(next) => Some(next),
            None => {
                // CR 800.4k: a player who left begins no turn.
                let next = self.next_in_game(self.active);
                self.begin_turn(next);
                None
            }
        }
    }

    /// CR 508.8: with no attackers, the declare blockers and combat damage
    /// steps are skipped; CR 510.4: the first-strike damage step happens
    /// only for a creature with first or double strike in combat; CR
    /// 614.10: a draw step a permanent of the active player's skips.
    fn skips(&self, s: Step) -> bool {
        let fighting: Vec<ObjectId> = self
            .combat
            .as_ref()
            .map(|c| {
                c.attackers
                    .keys()
                    .chain(c.blockers.keys())
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        let live: Vec<&ObjectId> = fighting
            .iter()
            .filter(|id| self.permanents.contains_key(*id))
            .collect();
        match s {
            Step::DeclareBlockers | Step::CombatDamage => fighting.is_empty(),
            Step::FirstStrikeDamage => {
                let chars = self.characteristics();
                !live.iter().any(|id| {
                    chars[*id].has(Keyword::FirstStrike) || chars[*id].has(Keyword::DoubleStrike)
                })
            }
            // CR 614.10: decided as the step would begin, so a permanent
            // gone in the upkeep skips nothing.
            Step::Draw => self.you_have(self.active, ForYou::SkipDrawStep),
            _ => false,
        }
    }

    fn empty_pools(&mut self) {
        for p in &mut self.players {
            p.pool = ManaPool::default();
            p.held.clear();
        }
    }

    /// Give `p` priority, after state-based actions (CR 704.3). If they have
    /// left, the next player in turn order gets it (CR 800.4a, 800.4j).
    fn give_priority(&mut self, p: PlayerId, passes: usize) {
        match self.state_based_actions() {
            Checked::GameOver => return,
            Checked::Commander(card) => {
                self.waiting = Waiting::ReturnCommander {
                    owner: self.owner(card),
                    card,
                    then: p,
                    passes,
                };
                return;
            }
            Checked::Legend(player, among) => {
                self.waiting = Waiting::LegendRule {
                    player,
                    among,
                    then: p,
                    passes,
                };
                return;
            }
            Checked::Nothing | Checked::Performed => {}
        }
        // CR 603.3: then triggered abilities go on the stack, and with one
        // put there the passes start again.
        let passes = match self.put_triggers(p) {
            Put::Waiting => return,
            Put::Some => 0,
            Put::Nothing => passes,
        };
        let p = if self.player(p).left {
            self.next_in_game(p)
        } else {
            p
        };
        self.waiting = Waiting::Priority { player: p, passes };
    }

    /// CR 702.131b: a player controlling a permanent with ascend and ten
    /// or more permanents gets the city's blessing. Checked whenever
    /// state-based actions are, so before any player has priority (CR
    /// 117.5): ten held only partway through one resolution, and gone
    /// before it ends, is missed. No game is known to need it.
    fn ascend(&mut self) {
        let now = self.characteristics();
        for q in 0..self.players.len() {
            let q = PlayerId(q as u8);
            if self.player(q).citys_blessing {
                continue;
            }
            let theirs: Vec<(&ObjectId, &Chars)> =
                now.iter().filter(|(_, c)| c.controller == q).collect();
            // Read from the permanent as it is now: one face down, or
            // that lost its abilities, has no ascend (CR 708.2, 613.1f).
            let ascends = theirs.iter().any(|(id, c)| {
                self.permanents
                    .get(*id)
                    .and_then(|perm| self.known(perm.card))
                    .and_then(|k| k.runs.as_ref().ok())
                    .and_then(|r| r.ascend)
                    .is_some_and(|n| c.abilities.contains(&Ability::Unread(n)))
            });
            if ascends && theirs.len() >= 10 {
                self.players[q.0 as usize].citys_blessing = true;
            }
        }
    }

    /// Whether `p` has the city's blessing (CR 702.131c).
    pub fn citys_blessing(&self, p: PlayerId) -> bool {
        self.player(p).citys_blessing
    }

    /// Perform state-based actions until none apply (CR 704.3). A player
    /// who loses leaves the game, and the game ends when one player or none
    /// is left. A commander's owner choosing where it goes stops the check
    /// with a decision (CR 903.9a).
    fn state_based_actions(&mut self) -> Checked {
        let mut checked = Checked::Nothing;
        // CR 310.12b: a Siege's last defense counter removed triggers its
        // "exile it, then you may cast it transformed", and it stays on
        // the battlefield until that leaves the stack (CR 704.5v). The
        // engine can't cast a card transformed yet.
        let now = self.characteristics();
        if let Some(id) = self.permanents.keys().find(|id| {
            now.get(*id)
                .is_some_and(|c| c.is(CardType::Battle) && is_siege(c))
                && self.counters_on(**id, &Counter::named("defense")) == 0
        }) {
            let card = self.permanents[id].card;
            self.halted = Some(Rejected::Refused {
                card: self.face_name(card).unwrap_or("a Siege").to_string(),
                refusal: Unrunnable::new(
                    "Siege",
                    "its last defense counter removed, it is exiled and cast transformed",
                ),
            });
            return checked;
        }
        self.ascend();
        loop {
            // CR 704.5d, 111.7: a token in a zone other than the
            // battlefield ceases to exist; CR 704.5e: a copy of a card,
            // but a prepared permanent's copy in exile (CR 722.3c).
            let cards = self.cards.clone();
            let prepared = self.prepared.clone();
            let gone = |c: &CardId| match cards[c.0 as usize].made {
                Made::Card => false,
                Made::Token => true,
                Made::CardCopy => !prepared.contains_key(c),
            };
            let elsewhere = self.players.iter().any(|p| {
                p.hand
                    .iter()
                    .chain(&p.graveyard)
                    .chain(&p.library)
                    .any(gone)
            }) || self.exile.iter().any(gone);
            if elsewhere {
                for p in &mut self.players {
                    p.hand.keep(|c| !gone(c));
                    p.graveyard.keep(|c| !gone(c));
                    p.library.keep(|c| !gone(c));
                }
                self.exile.keep(|c| !gone(c));
                checked = Checked::Performed;
            }
            let losers: Vec<PlayerId> = (0..self.players.len())
                .map(|p| PlayerId(p as u8))
                .filter(|p| {
                    let player = self.player(*p);
                    // CR 704.5a, 704.5b, 704.5c.
                    !player.left
                        && (player.life <= 0 || player.drew_from_empty || player.poison >= 10)
                })
                .collect();
            // CR 704.5f: toughness 0 or less puts a creature into its
            // owner's graveyard, which isn't destruction, as an illegal
            // Aura's is (CR 704.5m); lethal damage and deathtouch destroy
            // it (CR 704.5g, 704.5h), which indestructible and umbra
            // armor stop (`destroy`).
            let chars = self.characteristics();
            // CR 704.5i: a planeswalker with loyalty 0 goes there too.
            let dying: Vec<ObjectId> = chars
                .iter()
                .filter(|(id, c)| {
                    c.pt.is_some_and(|p| p.toughness <= 0)
                        || c.is(CardType::Planeswalker)
                            && self.counters_on(**id, &Counter::loyalty()) == 0
                })
                .map(|(id, _)| *id)
                .chain(self.illegal_auras())
                .collect();
            let destroyed: Vec<ObjectId> = chars
                .iter()
                .filter(|(id, c)| {
                    let perm = &self.permanents[*id];
                    c.is(CardType::Creature)
                        && !c.has(Keyword::Indestructible)
                        && c.pt.is_some_and(|p| {
                            p.toughness > 0
                                && (perm.damage >= p.toughness as u32 || perm.deathtouched)
                                && perm.damage > 0
                        })
                })
                .map(|(id, _)| *id)
                .collect();
            let loose = self.illegal_equipment();
            if !loose.is_empty() {
                for id in loose {
                    self.battlefield.detach(id);
                }
                checked = Checked::Performed;
            }
            // CR 704.5q: +1/+1 and -1/-1 counters on one permanent are
            // removed in pairs, which undying and persist read.
            let paired: Vec<(ObjectId, u32)> = self
                .battlefield
                .objects
                .iter()
                .filter_map(|(id, o)| {
                    let plus = o.counters.get(&Counter::PlusOne).copied()?;
                    let minus = o.counters.get(&Counter::MinusOne).copied()?;
                    Some((*id, plus.min(minus))).filter(|(_, n)| *n > 0)
                })
                .collect();
            if !paired.is_empty() {
                for (id, n) in paired {
                    self.battlefield.remove_counters(id, &Counter::PlusOne, n);
                    self.battlefield.remove_counters(id, &Counter::MinusOne, n);
                }
                checked = Checked::Performed;
            }
            if losers.is_empty() && dying.is_empty() && destroyed.is_empty() {
                if let Some(legends) = self.legends() {
                    return legends;
                }
                // CR 903.9a: one that has left the graveyard or exile it
                // was put into since is no longer offered.
                let players = &self.players;
                let exile = &self.exile;
                self.commanders_moved
                    .keep(|c| exile.contains(c) || players.iter().any(|p| p.graveyard.contains(c)));
                return match self.commanders_moved.front() {
                    Some(c) => Checked::Commander(*c),
                    None => checked,
                };
            }
            checked = Checked::Performed;
            // CR 704.3: all at once.
            let began = self.begin_together();
            // Destroyed first, while an Aura put into a graveyard beside
            // them is still there to replace a destruction (CR 704.3).
            self.destroy(&destroyed);
            // A destruction the game refused changed nothing, so checking
            // again would find it again; the step returns the refusal.
            if self.halted.is_some() {
                self.end_together(began);
                return checked;
            }
            for id in dying {
                self.put_in_graveyard(id);
            }
            self.end_together(began);
            for p in losers {
                self.leave(p);
            }
            let remaining: Vec<PlayerId> = (0..self.players.len())
                .map(|p| PlayerId(p as u8))
                .filter(|p| !self.player(*p).left)
                .collect();
            match remaining.as_slice() {
                [] => {
                    self.waiting = Waiting::Over(Outcome::Draw);
                    return Checked::GameOver;
                }
                [winner] => {
                    self.waiting = Waiting::Over(Outcome::Won(*winner));
                    return Checked::GameOver;
                }
                _ => {}
            }
        }
    }

    /// CR 704.5m, 303.4c–d: Auras attached to nothing, to an object gone
    /// from the battlefield, to themselves, or to one their enchant ability
    /// or protection (CR 702.16c) says they can't enchant.
    fn illegal_auras(&self) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                c.subtypes.contains(&Subtype::Other("Aura".into())) && {
                    let enchant = self
                        .known(self.permanents[*id].card)
                        .and_then(|k| k.runs.as_ref().ok())
                        .and_then(|r| r.enchant.as_ref());
                    let on = self.battlefield.objects[*id].attached_to;
                    match (enchant, on.and_then(|o| all.get(&o).map(|oc| (o, oc)))) {
                        (Some(f), Some((o, oc))) if o != **id => {
                            oc.protected_from(c)
                                || !f.0.iter().all(|pred| match pred {
                                    Pred::YouControl => oc.controller == c.controller,
                                    Pred::OpponentsControl => oc.controller != c.controller,
                                    other => Filter(vec![other.clone()]).matches_card(oc),
                                })
                        }
                        _ => true,
                    }
                }
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// CR 704.5n, 301.5c: Equipment attached to an object gone from the
    /// battlefield, to itself, to a permanent that isn't a creature, or to
    /// one with protection from it (CR 702.16c), which become unattached
    /// and stay where they are.
    fn illegal_equipment(&self) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                c.subtypes.contains(&Subtype::Other("Equipment".into()))
                    && self.battlefield.objects[*id].attached_to.is_some_and(|o| {
                        match all.get(&o) {
                            Some(oc) => {
                                o == **id || !oc.is(CardType::Creature) || oc.protected_from(c)
                            }
                            None => true,
                        }
                    })
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// CR 704.5j: the first player controlling two or more legendary
    /// permanents with the same name, and those permanents.
    fn legends(&self) -> Option<Checked> {
        let mut named: BTreeMap<(PlayerId, &str), Vec<ObjectId>> = BTreeMap::new();
        for (id, c) in self.characteristics() {
            if c.supertypes.contains(&Supertype::Legendary) {
                let Some(text) = self.card(self.permanents[&id].card) else {
                    continue;
                };
                let name = text.name.as_str();
                named.entry((c.controller, name)).or_default().push(id);
            }
        }
        named
            .into_iter()
            .find(|(_, ids)| ids.len() > 1)
            .map(|((p, _), ids)| Checked::Legend(p, ids))
    }

    /// A player loses life, paid or dealt as damage (CR 119.3, 119.4,
    /// 120.3a), and has lost life this turn.
    fn lose_life(&mut self, q: PlayerId, n: u32) {
        if n > 0 {
            let player = &mut self.players[q.0 as usize];
            player.life -= n as i32;
            player.lost_life = true;
            match self.lost_together.as_mut() {
                Some(lost) => *lost.entry(q).or_insert(0) += n,
                None => self.trigger_on(Event::LostLife {
                    player: q,
                    amount: n,
                }),
            }
        }
    }

    /// An untapped permanent becomes tapped (CR 701.26a), which what waits
    /// for that triggers on.
    fn tap(&mut self, id: ObjectId) {
        if let Some(perm) = self.permanents.get_mut(&id) {
            if !perm.tapped {
                perm.tapped = true;
                self.trigger_on(Event::BecameTapped(id));
            }
        }
    }

    /// Destroy permanents at once (CR 701.8a): one with indestructible
    /// isn't (CR 702.12b), and for one with an Aura with umbra armor on it
    /// that Aura is destroyed instead and the permanent's damage removed
    /// (CR 702.89a), the Aura's own destruction among the rest, so the
    /// Aura saves it even when both were to be destroyed. Two such Auras
    /// are two replacement effects its controller chooses between (CR
    /// 616.1), which the game can't ask yet, so it refuses.
    fn destroy(&mut self, ids: &[ObjectId]) {
        let chars = self.characteristics();
        let aura = Subtype::Other("Aura".into());
        let armor = |id: ObjectId| -> Vec<ObjectId> {
            self.battlefield
                .objects
                .iter()
                .filter(|(a, o)| {
                    o.attached_to == Some(id)
                        && chars.get(a).is_some_and(|c| {
                            c.subtypes.contains(&aura) && c.has(Keyword::UmbraArmor)
                        })
                })
                .map(|(a, _)| *a)
                .collect()
        };
        let mut pending: Vec<ObjectId> = ids.to_vec();
        let mut seen = BTreeSet::new();
        let mut saved = Vec::new();
        let mut graveyard = Vec::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(c) = chars.get(&id) else { continue };
            if c.has(Keyword::Indestructible) {
                continue;
            }
            match armor(id).as_slice() {
                [] => graveyard.push(id),
                [armor] => {
                    saved.push(id);
                    pending.push(*armor);
                }
                _ => {
                    let card = self.permanents[&id].card;
                    self.halted.get_or_insert(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a permanent").to_string(),
                        refusal: Unrunnable::new(
                            "two umbra armors on one permanent",
                            "would be destroyed with two Auras with umbra armor on it, whose \
                             controller chooses which replaces it (CR 616.1), and the game \
                             can't ask yet",
                        ),
                    });
                    return;
                }
            }
        }
        for id in saved {
            if let Some(perm) = self.permanents.get_mut(&id) {
                perm.damage = 0;
                perm.deathtouched = false;
            }
        }
        let began = self.begin_together();
        for id in graveyard {
            self.put_in_graveyard(id);
        }
        self.end_together(began);
    }

    /// Begin an event in which permanents leave the battlefield at once,
    /// unless one has begun, and say whether it did.
    fn begin_together(&mut self) -> bool {
        if self.together.is_some() {
            return false;
        }
        self.together = Some(Vec::new());
        self.died_together.clear();
        true
    }

    fn end_together(&mut self, began: bool) {
        if began {
            self.together = None;
            self.died_together.clear();
        }
    }

    /// A permanent is put into its owner's graveyard.
    fn put_in_graveyard(&mut self, id: ObjectId) {
        self.leave_battlefield(id, Zone::Graveyard);
    }

    /// A permanent leaves the battlefield for a zone of its owner's, kept
    /// as it last existed (CR 608.2h); a creature put into a graveyard
    /// dies (CR 700.4), which what waits for that triggers, looking back
    /// at the battlefield as it was (CR 603.10a).
    fn leave_battlefield(&mut self, id: ObjectId, to: Zone) {
        // CR 614.1a, 700.4: "if it would die, exile it instead".
        let to = if to == Zone::Graveyard && self.exile_if_dies.contains(&id) {
            Zone::Exile
        } else {
            to
        };
        let Some(chars) = self.characteristics().remove(&id) else {
            return;
        };
        let Some(perm) = self.permanents.remove(&id) else {
            return;
        };
        self.hasty.remove(&perm.card);
        self.evoked.remove(&perm.card);
        let kicked = self.kicked.remove(&perm.card).is_some();
        let object = self.battlefield.objects.get(&id).cloned();
        let token = object.as_ref().is_some_and(|o| o.token);
        self.last_known.insert(
            id,
            LastKnown {
                chars: chars.clone(),
                counters: object.map(|o| o.counters).unwrap_or_default(),
                card: perm.card,
                printed: self.printed_up(perm.card),
                token,
                kicked,
            },
        );
        self.left_this_turn.push_back(chars.clone());
        self.battlefield.leave(id);
        // CR 722.3c: its copy stays in exile only while it is on the
        // battlefield prepared; gone, the copy ceases to exist (CR 704.5e).
        let copies: Vec<CardId> = self
            .prepared
            .iter()
            .filter(|(_, o)| **o == id)
            .map(|(c, _)| *c)
            .collect();
        for c in copies {
            self.prepared.remove(&c);
        }
        // CR 712.8a: its front face in any other zone, and no copy: the
        // copy effect applied to the object, which is gone (CR 400.7).
        self.turn_to_card(perm.card);
        self.cards[perm.card.0 as usize].copy = None;
        let owner = self.owner(perm.card);
        match to {
            Zone::Graveyard => self.put_into_graveyard(owner, perm.card, Left::Elsewhere),
            Zone::Hand => {
                self.players[owner.0 as usize].hand.push_back(perm.card);
                self.returned += 1;
            }
            Zone::Exile => self.put_in_exile(perm.card),
            Zone::Library(End::Bottom) => {
                self.players[owner.0 as usize].library.push_back(perm.card)
            }
            Zone::Library(End::Top) => self.players[owner.0 as usize].library.push_front(perm.card),
        }
        if to == Zone::Graveyard {
            if let Some(stamp) = self.graveyard_stamps.get(&perm.card) {
                self.died_as.insert(id, *stamp);
            }
            // CR 702.93a, 702.79a: undying and persist trigger on any
            // permanent put into a graveyard from the battlefield (CR
            // 700.4); the engine's return of the card is tested only on a
            // creature, so a noncreature's still refuses.
            let returns = |t: &lower::Triggered| {
                t.programs().flat_map(|p| &p.effects).any(|e| {
                    matches!(
                        e,
                        Effect::ReturnDied {
                            counter: Some(_),
                            ..
                        }
                    )
                })
            };
            // Its text read only for a noncreature: a face-down permanent,
            // whose card may be one no one has seen, is a creature (CR
            // 708.2a).
            let undying = (!chars.is(CardType::Creature))
                .then(|| self.printed(perm.card, self.last_known[&id].printed))
                .filter(|printed| {
                    printed.runs.as_ref().is_ok_and(|r| {
                        r.triggered.iter().any(|(n, t)| {
                            chars.abilities.contains(&Ability::Unread(*n)) && returns(t)
                        })
                    })
                })
                .map(|printed| printed.text.name.clone());
            if let Some(card) = undying {
                self.halted = Some(Rejected::Refused {
                    card,
                    refusal: Unrunnable::new(
                        "undying or persist of a noncreature",
                        "a noncreature permanent with undying or persist was put into a \
                         graveyard, and the engine doesn't return a noncreature with them yet",
                    ),
                });
            }
        }
        // CR 700.4: any permanent put into a graveyard from the battlefield
        // dies, a Food as much as a creature; what a trigger waits for is
        // its filter's to say.
        if let Some(t) = self.together.as_mut() {
            t.push(id);
        }
        if to == Zone::Graveyard {
            if self.together.is_some() {
                self.died_together.push(id);
            }
            self.trigger_on(Event::Died(id));
        }
        self.return_exiled_until(id);
    }

    /// CR 610.3, 610.3c: what `id` exiled "until" it leaves the
    /// battlefield returns under its owner's control as it leaves. A
    /// token stays in exile (CR 111.8: "If such a token would change
    /// zones, it remains in its current zone instead"). A card whose
    /// entering asks a choice (a copy, life paid, a discard, a creature
    /// type, what an Aura enchants: CR 614.12, 303.4f) is refused, since
    /// a permanent leaving can't stop to ask it.
    fn return_exiled_until(&mut self, id: ObjectId) {
        let back: Vec<CardId> = self
            .exiled_until
            .iter()
            .filter(|(_, (o, _))| *o == id)
            .map(|(c, _)| *c)
            .collect();
        for c in back {
            let Some((_, from)) = self.exiled_until.remove(&c) else {
                unreachable!("listed above")
            };
            if !self.exile.contains(&c) || self.cards[c.0 as usize].made != Made::Card {
                continue;
            }
            let owner = self.owner(c);
            // Brain Maggot's: back to its owner's hand, hidden there as
            // it was if no one named it.
            if from == ExiledFrom::Hand {
                self.exile.keep(|x| *x != c);
                self.exiled_with.remove(&c);
                self.players[owner.0 as usize].hand.push_back(c);
                continue;
            }
            let Some(k) = self.known(c).filter(|k| k.runs.is_ok()) else {
                self.halted = Some(Rejected::Refused {
                    card: "a hidden card".into(),
                    refusal: Unrunnable::new(
                        "ExileUntilLeaves of a card that doesn't run",
                        "a card exiled until a permanent leaves returns, and the game \
                         can't run it",
                    ),
                });
                return;
            };
            let name = k.text.name.clone();
            let aura = self
                .runs_of(c)
                .lowered
                .chars
                .subtypes
                .contains(&Subtype::Other("Aura".into()));
            let how = self.entering(c, owner);
            let tapped = how.tapped;
            if aura
                || how.chooses()
                || self.chooses_as_enters(c, owner)
                || self.as_copy(c, owner).is_some()
            {
                self.halted = Some(Rejected::Refused {
                    card: name,
                    refusal: Unrunnable::new(
                        "ExileUntilLeaves returning a card that chooses as it enters",
                        "a card exiled until a permanent leaves returns as it leaves, and \
                         how it enters asks a choice the game can't stop for there",
                    ),
                });
                return;
            }
            self.exile.keep(|x| *x != c);
            self.exiled_with.remove(&c);
            self.arrive(c, owner, tapped);
        }
    }

    /// CR 800.4a: everything the player owns leaves the game. Nothing
    /// changes control yet, so that is everything they control too.
    fn leave(&mut self, p: PlayerId) {
        let cards = self.cards.clone();
        let owned = |c: &CardId| cards[c.0 as usize].owner == p;
        let player = &mut self.players[p.0 as usize];
        player.left = true;
        player.drew_from_empty = false;
        player.library.clear();
        player.hand.clear();
        player.graveyard.clear();
        player.pool = ManaPool::default();
        player.held.clear();
        self.command.keep(|c| !owned(c));
        self.exile.keep(|c| !owned(c));
        self.commanders_moved.keep(|c| !owned(c));
        // CR 800.4a: their spells and abilities on the stack cease to exist.
        self.stack.keep(|o| match o {
            StackObject::Spell { card, .. } => !owned(card),
            StackObject::Ability { controller, .. } | StackObject::Trigger { controller, .. } => {
                *controller != p
            }
        });
        self.pending.keep(|t| t.controller != p);
        let gone: Vec<ObjectId> = self
            .permanents
            .iter()
            .filter(|(_, perm)| owned(&perm.card))
            .map(|(id, _)| *id)
            .collect();
        let all = self.characteristics();
        for id in &gone {
            if let Some(chars) = all.get(id) {
                self.left_this_turn.push_back(chars.clone());
            }
            if let Some(perm) = self.permanents.remove(id) {
                self.cards[perm.card.0 as usize].copy = None;
            }
            self.battlefield.leave(*id);
        }
        // CR 610.3: what they exiled "until" they leave returns once they
        // have all left, one card after another rather than at once (CR
        // 610.3d), which no game so far tells apart.
        for id in gone {
            self.return_exiled_until(id);
        }
    }
}

/// The zone a card exiled "until" an event returns to (CR 610.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExiledFrom {
    Battlefield,
    Hand,
}

fn unlowered(r: Refusal) -> Unrunnable {
    let node = match &r {
        Refusal::TypeLine(_) => "type line".to_string(),
        Refusal::Unparsed { .. } => "Insight breaks".to_string(),
        Refusal::Unlowered { node, .. } => node.clone(),
    };
    Unrunnable::new(node, r.to_string())
}

/// Partner, which works before the game (CR 702.124a), and companion,
/// which works outside it (CR 702.139a): its condition is the deck's, and
/// the game's part is the special action putting it into a hand (CR
/// 116.2g). The keywords the engine runs are the layers'
/// (`model::Keyword`).
fn before_the_game(k: &i::Keyword) -> bool {
    (k.name.eq_ignore_ascii_case("partner") && k.param.is_none())
        || k.name.eq_ignore_ascii_case("companion")
}

/// "Morph {2}{W}{W}": `None` if the keyword isn't morph, and its cost if
/// that is all mana (CR 702.37a). Megamorph's counter isn't run, so it
/// stays refused.
fn morph_cost(k: &i::Keyword) -> Option<Option<ManaCost>> {
    if !k.name.eq_ignore_ascii_case("morph") {
        return None;
    }
    Some(match k.param.as_ref() {
        Some(i::KeywordParam::Cost(c)) => match c.as_slice() {
            [i::Cost::Mana(m)] => ManaCost::from_symbols(m).ok(),
            _ => None,
        },
        _ => None,
    })
}

/// The characteristics of a face-down spell or permanent: a 2/2 creature
/// with no text, name, subtypes or mana cost (CR 702.37c, 708.2a).
fn face_down_chars(controller: PlayerId) -> Chars {
    Chars {
        types: BTreeSet::from([CardType::Creature]),
        supertypes: BTreeSet::new(),
        subtypes: BTreeSet::new(),
        colors: BTreeSet::new(),
        abilities: BTreeSet::new(),
        pt: Some(model::pt(2, 2)),
        mana_value: 0,
        controller,
    }
}

/// Whether a card's words give it madness, read without Insight, so a card
/// the engine refuses is known to have it (CR 702.35a).
fn says_madness(text: &str) -> bool {
    text.lines()
        .any(|l| l.trim_start().to_lowercase().starts_with("madness"))
}

/// Abilities that work only from a hand or a graveyard, which nothing
/// offers yet (CR 702.29a, 702.29e, 702.53a; unearth, scavenge and plot,
/// CR 702.84a, 702.97a, 702.170a), disturb, which casts a card
/// transformed from a graveyard (CR 702.146a, 712.11a), and flashback
/// whose cost the engine can't pay (CR 702.34a).
fn hand_keyword(k: &i::Keyword) -> bool {
    let name = k.name.to_lowercase();
    name.ends_with("cycling")
        || matches!(
            name.as_str(),
            "transmute" | "flashback" | "unearth" | "scavenge" | "plot" | "disturb"
        )
}

/// Embalm's and eternalize's ability (CR 702.128a, 702.129a), less the
/// exile from the graveyard its cost begins with, which the action pays:
/// `None` for another keyword, the error for a cost other than mana with
/// no {X}.
fn graveyard_copy(k: &i::Keyword) -> Option<Result<Activated, String>> {
    let name = k.name.to_lowercase();
    let zombie = lower::Except::AlsoIs(vec![lower::TypeWord::Subtype("Zombie".into())]);
    let except = match name.as_str() {
        "embalm" => vec![
            lower::Except::Colors(vec![Color::White]),
            lower::Except::NoManaCost,
            zombie,
        ],
        "eternalize" => vec![
            lower::Except::Colors(vec![Color::Black]),
            lower::Except::Pt(model::pt(4, 4)),
            lower::Except::NoManaCost,
            zombie,
        ],
        _ => return None,
    };
    let cost = match k.param.as_ref() {
        Some(i::KeywordParam::Cost(c)) => match c.as_slice() {
            [i::Cost::Mana(m)] if !m.0.iter().any(|s| s == "X") => ManaCost::from_symbols(m).ok(),
            _ => None,
        },
        _ => None,
    };
    let Some(cost) = cost else {
        return Some(Err(format!("{name}: a cost other than mana")));
    };
    Some(Ok(Activated {
        cost: lower::ActivationCost {
            mana: Some(cost),
            ..Default::default()
        },
        program: lower::Program {
            targets: Vec::new(),
            effects: vec![Effect::CreateCopyOfCard(except)],
        },
        limits: lower::ActivationLimits {
            sorcery_speed: true,
            ..Default::default()
        },
        modes: None,
    }))
}

/// Whether these instructions sacrifice their own permanent, or may
/// ("you may sacrifice this land").
fn sacrifices_itself(effects: &[Effect]) -> bool {
    effects.iter().any(|e| match e {
        Effect::Sacrifice(lower::On::One(lower::Obj::Itself)) => true,
        Effect::May(_, then) => sacrifices_itself(then),
        _ => false,
    })
}

/// "Cycling {2}": its mana cost, if that is all its cost is, and how many
/// {X} it has, announced as it is cycled (CR 107.3a); landcycling and the
/// like search instead (`lower::typecycling`).
fn cycling_cost(k: &i::Keyword) -> Option<(ManaCost, u32)> {
    if !k.name.eq_ignore_ascii_case("cycling") {
        return None;
    }
    match k.param.as_ref()? {
        i::KeywordParam::Cost(c) => match c.as_slice() {
            [i::Cost::Mana(m)] => {
                let (xs, rest): (Vec<_>, Vec<_>) = m.0.iter().cloned().partition(|s| s == "X");
                let cost = ManaCost::from_symbols(&i::Mana(rest)).ok()?;
                Some((cost, xs.len() as u32))
            }
            _ => None,
        },
        _ => None,
    }
}

/// What of a card's abilities the game runs, or the first it can't. The
/// layers carry triggered abilities and statics such as "enters tapped"
/// unread (ADR-0037); one the game can't run is refused by name rather
/// than skipped. A non-mana activated ability is safe to carry, since
/// nothing offers to activate one yet.
fn runnable(lowered: Lowered) -> Result<Runnable, Unrunnable> {
    let mut runs = Runnable {
        mana: BTreeMap::new(),
        granted_mana: BTreeMap::new(),
        activated: BTreeMap::new(),
        enters: BTreeMap::new(),
        triggered: BTreeMap::new(),
        spell: None,
        flash: false,
        uncounterable: false,
        opening: None,
        for_you: BTreeMap::new(),
        cycling: None,
        graveyard_copy: None,
        graveyard_abilities: BTreeMap::new(),
        suspend: None,
        plot: None,
        cost_changes: BTreeMap::new(),
        own_cost_changes: BTreeMap::new(),
        attack_rules: BTreeMap::new(),
        combat_rules: BTreeMap::new(),
        evasions: BTreeMap::new(),
        blocks_only: BTreeMap::new(),
        must_attack: BTreeSet::new(),
        doesnt_untap: BTreeSet::new(),
        bans_named: BTreeSet::new(),
        taps_entering: BTreeMap::new(),
        exerts: BTreeSet::new(),
        alternatives: BTreeMap::new(),
        from_graveyard: BTreeMap::new(),
        kicker: None,
        buyback: None,
        gift: false,
        ascend: None,
        additional: None,
        enchant: None,
        mana_triggers: BTreeMap::new(),
        extra_lands: BTreeMap::new(),
        graveyard_casts: BTreeMap::new(),
        grants_escape: BTreeMap::new(),
        graveyard_locks: BTreeMap::new(),
        dormant: Vec::new(),
        lowered,
    };
    // The paragraph a spell's last was, when it was its only one, so that
    // an "instead" said in a paragraph of its own (void's) reads the
    // instruction it replaces.
    let mut paragraph: Option<(&[i::Objects], Vec<i::Effect>)> = None;
    for (n, a) in runs.lowered.unread.iter().enumerate() {
        let n = n as u16;
        // An ability word adds no rules (CR 207.2c), and a `Let` binds the
        // targets and objects the ability names.
        let mut a = a;
        let mut bind: &[i::Objects] = &[];
        loop {
            match a {
                i::Ability::Labelled { ability, .. } => a = ability,
                i::Ability::Let { ability, bind: b } => {
                    bind = b;
                    a = ability
                }
                _ => break,
            }
        }
        // A `Let` may bind only a description ("a creature spell of the
        // chosen type" its mana is spent on), which is no target.
        let bound = bind.iter().any(|o| {
            matches!(
                o.quant,
                i::Quant::Target { .. } | i::Quant::AnyTarget { .. }
            )
        });
        match a {
            // With a target it isn't a mana ability (CR 605.5a).
            i::Ability::Activated {
                cost,
                effect,
                limits,
            } => match m::mana_ability(a, bind).filter(|_| !bound) {
                None => {
                    let def = lower::activated(bind, cost, effect, limits).map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its activated ability: {node}"),
                        )
                    });
                    match def {
                        Ok(def) if def.limits.in_graveyard => {
                            runs.graveyard_abilities.insert(n, def);
                        }
                        def => {
                            if let Err(r) = &def {
                                runs.dormant
                                    .push(format!("an activated ability: {}", r.node));
                            }
                            runs.activated.insert(n, def);
                        }
                    }
                }
                Some(Ok(def)) => {
                    runs.mana.insert(n, def);
                }
                Some(Err(node)) => {
                    return Err(Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its mana ability: {node}"),
                    ))
                }
            },
            // CR 606.2: an activated ability with a loyalty symbol in its
            // cost; one the engine can't run is carried and refused as it
            // is activated, as any activated ability is.
            i::Ability::Loyalty { change, effect } => {
                let def = lower::loyalty(bind, change, effect).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its loyalty ability: {node}"),
                    )
                });
                if let Err(r) = &def {
                    runs.dormant.push(format!("a loyalty ability: {}", r.node));
                }
                runs.activated.insert(n, def);
            }
            // CR 702.193a: "Power-up — [Cost]: [Effect]" is that ability,
            // activated only once and costing less the turn its permanent
            // entered.
            i::Ability::KeywordOn {
                keyword: i::Prefix::PowerUp,
                ability,
            } if matches!(&**ability, i::Ability::Activated { .. })
                && m::mana_ability(ability, &[]).is_none() =>
            {
                let i::Ability::Activated {
                    cost,
                    effect,
                    limits,
                } = &**ability
                else {
                    unreachable!("matched above")
                };
                let def = lower::activated(bind, cost, effect, limits)
                    .and_then(|def| match def.limits.in_graveyard {
                        true => Err("a power-up ability from a graveyard".to_string()),
                        false => Ok(def),
                    })
                    .map(|mut def| {
                        def.limits.power_up = true;
                        def
                    })
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its power-up ability: {node}"),
                        )
                    });
                if let Err(r) = &def {
                    runs.dormant
                        .push(format!("an activated ability: {}", r.node));
                }
                runs.activated.insert(n, def);
            }
            i::Ability::Keywords(ks) => {
                for k in ks {
                    if k.name.eq_ignore_ascii_case("flash") {
                        runs.flash = true;
                    } else if let Some((cost, x)) = cycling_cost(k) {
                        runs.cycling = Some((
                            n,
                            Activated {
                                cost: lower::ActivationCost {
                                    mana: Some(cost),
                                    x,
                                    ..Default::default()
                                },
                                program: lower::Program {
                                    targets: Vec::new(),
                                    effects: vec![Effect::Draw {
                                        who: lower::Who::You,
                                        n: lower::Amount::N(1),
                                    }],
                                },
                                limits: Default::default(),
                                modes: None,
                            },
                        ));
                    } else if let Some(cycling) = lower::typecycling(k) {
                        // One the engine can't run, or a second cycling,
                        // is carried and never offered.
                        match cycling {
                            Ok((cost, program)) if runs.cycling.is_none() => {
                                runs.cycling = Some((
                                    n,
                                    Activated {
                                        cost: lower::ActivationCost {
                                            mana: Some(cost),
                                            ..Default::default()
                                        },
                                        program,
                                        limits: Default::default(),
                                        modes: None,
                                    },
                                ))
                            }
                            Ok(_) => runs.dormant.push(format!("a second cycling: {}", k.name)),
                            Err(node) => runs.dormant.push(format!("typecycling: {node}")),
                        }
                    } else if let Some(copy) = graveyard_copy(k) {
                        // One the engine can't pay for, or a second, is
                        // carried and never offered by its bare name.
                        match copy {
                            Ok(def) if runs.graveyard_copy.is_none() => {
                                runs.graveyard_copy = Some((n, def))
                            }
                            _ => runs.dormant.push(k.name.to_lowercase()),
                        }
                    } else if let Some(suspend) = lower::suspend(k) {
                        runs.suspend = Some(suspend.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?);
                    } else if let Some(plot) = lower::plot(k) {
                        // One the engine can't pay for is carried and
                        // never offered: the card is still cast from hand.
                        match plot {
                            Ok(cost) => runs.plot = Some(cost),
                            Err(node) => runs.dormant.push(format!("plot: {node}")),
                        }
                    } else if let Some(t) = lower::keyword_trigger(k) {
                        runs.triggered.insert(n, t);
                    } else if let Some(evoke) = lower::evoke(k) {
                        // One the engine can't pay for is carried and
                        // never offered: the card is still cast from hand.
                        match evoke {
                            Ok((alt, t)) => {
                                runs.alternatives.insert(n, alt);
                                runs.triggered.insert(n, t);
                            }
                            Err(node) => runs.dormant.push(format!("evoke: {node}")),
                        }
                    } else if let Some(madness) = lower::madness(k) {
                        // Its discard is replaced whether or not its cost
                        // can be paid, so one that can't is refused.
                        let (alt, t) = madness.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        runs.alternatives.insert(n, alt);
                        runs.triggered.insert(n, t);
                    } else if let Some(alt) = lower::flashback(k) {
                        // One the engine can't pay for is carried and
                        // never offered: the card is still cast from hand.
                        match alt {
                            Ok(alt) => {
                                runs.alternatives.insert(n, alt);
                            }
                            Err(node) => runs.dormant.push(format!("flashback: {node}")),
                        }
                    } else if let Some(alt) = lower::sneak(k) {
                        // Carried and never offered when the engine can't
                        // pay it, or a permanent spell cast for it would
                        // have to enter attacking (CR 702.190b): the card
                        // is still cast for its mana cost.
                        let permanent = !(runs.lowered.chars.is(CardType::Instant)
                            || runs.lowered.chars.is(CardType::Sorcery));
                        match alt {
                            Ok(_) if permanent => {
                                runs.dormant.push("sneak: a permanent spell".into())
                            }
                            Ok(alt) => {
                                runs.alternatives.insert(n, alt);
                            }
                            Err(node) => runs.dormant.push(format!("sneak: {node}")),
                        }
                    } else if let Some(equip) = lower::equip(k) {
                        let def = equip.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        });
                        if let Err(r) = &def {
                            runs.dormant.push(format!("equip: {}", r.node));
                        }
                        runs.activated.insert(n, def);
                    } else if let Some(enchant) = lower::enchant(k) {
                        let filter = enchant.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        // CR 702.5c: each instance applies; one is run.
                        if runs.enchant.replace(filter).is_some() {
                            return Err(Unrunnable::new(
                                "a second enchant",
                                "the game can't run two enchant abilities yet",
                            ));
                        }
                    } else if let Some(kicker) = lower::kicker(k) {
                        // One the engine can't pay for is carried and
                        // never offered: the card is cast unkicked.
                        match kicker {
                            Ok(_) if runs.kicker.is_some() => {
                                return Err(Unrunnable::new(
                                    "a second kicker",
                                    "the game can't run two kickers yet",
                                ))
                            }
                            Ok(cost) => runs.kicker = Some(cost),
                            Err(node) => runs.dormant.push(format!("kicker: {node}")),
                        }
                    } else if let Some(buyback) = lower::buyback(k) {
                        // Never left dormant: a line saying it was paid
                        // would find it never offered.
                        let cost = buyback.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        if runs.buyback.replace(cost).is_some() {
                            return Err(Unrunnable::new(
                                "a second buyback",
                                "the game can't run two buybacks yet",
                            ));
                        }
                    } else if let Some(gift) = lower::gift(k) {
                        gift.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        runs.gift = true;
                    } else if k.name.eq_ignore_ascii_case("ascend") && k.param.is_none() {
                        // CR 702.131a: on an instant or sorcery it is a
                        // spell ability, which isn't run.
                        if runs.lowered.chars.is(CardType::Instant)
                            || runs.lowered.chars.is(CardType::Sorcery)
                        {
                            return Err(Unrunnable::new(
                                "keyword ascend on a spell",
                                "the game can't run ascend on an instant or sorcery yet",
                            ));
                        }
                        runs.ascend = Some(n);
                    } else if let Some(cost) = morph_cost(k) {
                        // Read with the card (`Known::morph`); one the
                        // engine can't pay is never turned face up.
                        if cost.is_none() {
                            runs.dormant.push("morph: a cost other than mana".into());
                        }
                    } else if k.name.eq_ignore_ascii_case("crew") {
                        // CR 702.122a: crew, an activated ability, carried
                        // and never offered. A Vehicle no one crews is no
                        // creature, as it would be, with no power or
                        // toughness (CR 301.7a, 208.3), and a line crewing one
                        // is refused by name (the replay reads `dormant`).
                        runs.dormant.push("crew".into());
                    } else if hand_keyword(k) {
                        runs.dormant.push(k.name.to_lowercase());
                    } else if !before_the_game(k) {
                        return Err(Unrunnable::new(
                            format!("keyword {}", k.name),
                            format!("the game can't run {} yet", k.name),
                        ));
                    }
                }
            }
            i::Ability::Static(parts) if ForYou::read(parts).is_some() => {
                runs.for_you
                    .insert(n, ForYou::read(parts).expect("read above"));
            }
            // CR 305.2a.
            i::Ability::Static(parts)
                if matches!(parts.as_slice(), [i::Static::ExtraLand(i::Amount::N(_))]) =>
            {
                if let [i::Static::ExtraLand(i::Amount::N(k))] = parts.as_slice() {
                    runs.extra_lands.insert(n, *k);
                }
            }
            i::Ability::Static(parts) if lower::graveyard_lock(parts).is_some() => {
                let lock = lower::graveyard_lock(parts)
                    .expect("a graveyard lock")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its static ability: {node}"),
                        )
                    })?;
                runs.graveyard_locks.insert(n, lock);
            }
            i::Ability::Static(parts) if lower::grants_escape(bind, parts).is_some() => {
                let grant = lower::grants_escape(bind, parts)
                    .expect("a grant of escape")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its grant of escape: {node}"),
                        )
                    })?;
                runs.grants_escape.insert(n, grant);
            }
            i::Ability::Static(parts) if lower::graveyard_casts(parts).is_some() => {
                let permission = lower::graveyard_casts(parts)
                    .expect("a graveyard permission")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its permission to cast: {node}"),
                        )
                    })?;
                runs.graveyard_casts.insert(n, permission);
            }
            i::Ability::Static(parts) if lower::from_graveyard(parts).is_some() => {
                let permission = lower::from_graveyard(parts)
                    .expect("a graveyard permission")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its permission to cast it: {node}"),
                        )
                    })?;
                runs.from_graveyard.insert(n, permission);
            }
            i::Ability::Static(parts) if lower::alternative_cost(parts).is_some() => {
                match lower::alternative_cost(parts).expect("an alternative cost") {
                    Ok(alt) => {
                        runs.alternatives.insert(n, alt);
                    }
                    Err(node) => runs.dormant.push(format!("an alternative cost: {node}")),
                }
            }
            // Never left dormant: cast without it, the spell would cost
            // less than it does.
            i::Ability::Static(parts) if lower::additional_cost(parts).is_some() => {
                let other = lower::additional_cost(parts)
                    .expect("an additional cost")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its additional cost: {node}"),
                        )
                    })?;
                if runs.additional.is_some() {
                    return Err(Unrunnable::new(
                        "a second additional cost",
                        "the game can't run two additional costs on one spell yet",
                    ));
                }
                runs.additional = Some(other);
            }
            i::Ability::Static(parts) if lower::combat_rule(parts).is_some() => {
                let rule = lower::combat_rule(parts)
                    .expect("a combat rule")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its combat restriction: {node}"),
                        )
                    })?;
                runs.combat_rules.insert(n, rule);
            }
            i::Ability::Static(parts) if lower::blocks_only(parts).is_some() => {
                let only = lower::blocks_only(parts)
                    .expect("a blocking restriction")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its blocking restriction: {node}"),
                        )
                    })?;
                runs.blocks_only.insert(n, only);
            }
            i::Ability::Static(parts) if lower::evasion(parts).is_some() => {
                let rule = lower::evasion(parts).expect("an evasion").map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its blocking restriction: {node}"),
                    )
                })?;
                runs.evasions.insert(n, rule);
            }
            i::Ability::Static(parts) if lower::attacks_each_combat(parts) => {
                runs.must_attack.insert(n);
            }
            i::Ability::Static(parts) if lower::doesnt_untap(parts).is_some() => {
                lower::doesnt_untap(parts)
                    .expect("an untap restriction")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its untap restriction: {node}"),
                        )
                    })?;
                runs.doesnt_untap.insert(n);
            }
            i::Ability::Static(parts) if lower::cant_be_countered(parts) => {
                runs.uncounterable = true;
            }
            i::Ability::Static(parts) if lower::bans_named_activations(parts) => {
                runs.bans_named.insert(n);
            }
            i::Ability::Static(parts) if lower::taps_entering(parts).is_some() => {
                let filter = lower::taps_entering(parts)
                    .expect("an enters-tapped replacement")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run what enters tapped: {node}"),
                        )
                    })?;
                runs.taps_entering.insert(n, filter);
            }
            i::Ability::Static(parts) if lower::exert(parts).is_some() => {
                let when = lower::exert(parts).expect("an exert").map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its exert: {node}"),
                    )
                })?;
                runs.exerts.insert(n);
                if let Some(t) = when {
                    runs.triggered.insert(n, t);
                }
            }
            i::Ability::Static(parts) if lower::attack_rule(bind, parts).is_some() => {
                let rule = lower::attack_rule(bind, parts)
                    .expect("an attack rule")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its attack restriction: {node}"),
                        )
                    })?;
                runs.attack_rules.insert(n, rule);
            }
            i::Ability::Static(parts) if lower::own_cost_change(parts).is_some() => {
                let change = lower::own_cost_change(parts)
                    .expect("a cost change")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its cost change: {node}"),
                        )
                    })?;
                runs.own_cost_changes.insert(n, change);
            }
            i::Ability::Static(parts) if lower::cost_change(parts).is_some() => {
                let change = lower::cost_change(parts)
                    .expect("a cost change")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its cost change: {node}"),
                        )
                    })?;
                runs.cost_changes.insert(n, change);
            }
            i::Ability::OpeningHandAction(i::OpeningHandAction::BeginOnBattlefield {
                not_starting_player: false,
                counters: None,
                if_you_do,
            }) if if_you_do.is_empty() => runs.opening = Some(Opening::Begins),
            i::Ability::OpeningHandAction(i::OpeningHandAction::Reveal(effects)) => {
                let program = lower::opening_reveal(effects).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its reveal from the opening hand: {node}"),
                    )
                })?;
                runs.opening = Some(Opening::Reveals(program));
            }
            i::Ability::Static(parts) => {
                let line = runs.lowered.unread_text.get(n as usize).cloned();
                let e = enters(parts, line.as_deref()).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its static ability {node} yet"),
                    )
                })?;
                runs.enters.insert(n, e);
            }
            // A spell's instructions (CR 113.3a), which run as it resolves:
            // lowering them into actions is the next slice.
            i::Ability::Spell(effects) if effects.is_empty() => {}
            i::Ability::Spell(effects) if lower::modes(bind, effects).is_some() => {
                let refused = |node: String| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run a spell's {node} yet"),
                    )
                };
                let modes = lower::modes(bind, effects)
                    .expect("modal")
                    .map_err(refused)?;
                if runs.spell.is_some() {
                    return Err(Unrunnable::new(
                        "a modal spell of several paragraphs",
                        "the game can't run a modal spell's other paragraph yet",
                    ));
                }
                runs.spell = Some(SpellText::Modes(
                    modes
                        .into_iter()
                        .map(|(k, m)| {
                            let k = Modes::of(k).expect("lowered with at most 16 modes");
                            (k, m.map_err(refused))
                        })
                        .collect(),
                ));
            }
            // "Void — ~ deals 3 damage instead if …": the paragraph before
            // and this one, lowered as one.
            i::Ability::Spell(effects)
                if matches!(effects.as_slice(), [i::Effect::Instead { .. }])
                    && bind.is_empty()
                    && paragraph.is_some() =>
            {
                let (first_bind, mut joined) = paragraph.take().expect("matched");
                joined.extend(effects.iter().cloned());
                let program = lower::spell(first_bind, &joined).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run a spell's {node} yet"),
                    )
                })?;
                runs.spell = Some(SpellText::One(program));
            }
            i::Ability::Spell(effects) => {
                paragraph = runs.spell.is_none().then(|| (bind, effects.clone()));
                let program = lower::spell(bind, effects).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run a spell's {node} yet"),
                    )
                })?;
                match &mut runs.spell {
                    None => runs.spell = Some(SpellText::One(program)),
                    // CR 608.2c: its paragraphs one after the other; a
                    // second with targets would number its slots anew.
                    Some(SpellText::One(first)) if program.targets.is_empty() => {
                        first.effects.extend(program.effects)
                    }
                    Some(SpellText::Modes(_)) => {
                        return Err(Unrunnable::new(
                            "a modal spell of several paragraphs",
                            "the game can't run a modal spell's other paragraph yet",
                        ))
                    }
                    Some(_) => {
                        return Err(Unrunnable::new(
                            "a spell of several paragraphs with targets",
                            "the game can't run a later paragraph's targets yet",
                        ))
                    }
                }
            }
            i::Ability::Triggered {
                trigger,
                effect,
                limits,
            } if lower::mana_trigger(bind, trigger, effect, limits).is_some() => {
                let def = lower::mana_trigger(bind, trigger, effect, limits)
                    .expect("a triggered mana ability")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its triggered mana ability: {node}"),
                        )
                    })?;
                runs.mana_triggers.insert(n, def);
            }
            i::Ability::Triggered {
                trigger,
                effect,
                limits,
            } => {
                let def = lower::triggered(bind, trigger, effect, limits).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its triggered ability: {node}"),
                    )
                })?;
                runs.triggered.insert(n, def);
            }
            other => {
                let node = short(other);
                return Err(Unrunnable::new(
                    node.clone(),
                    format!("the game can't run its {node} ability yet"),
                ));
            }
        }
    }
    if runs.gift {
        // CR 702.174b: a permanent's gift is a triggered ability, as it
        // enters, which the engine doesn't make.
        if is_permanent(&runs.lowered.chars) {
            return Err(Unrunnable::new(
                "gift on a permanent",
                "the game can't run a permanent's gift yet",
            ));
        }
        // CR 702.174e, 702.174j: "the chosen player draws a card", before
        // any other instruction of the spell.
        let draw = lower::Effect::Gifted {
            then: vec![lower::Effect::Draw {
                who: lower::Who::Gifted,
                n: lower::Amount::N(1),
            }],
        };
        let programs: Vec<&mut Program> = match &mut runs.spell {
            Some(SpellText::One(p)) => vec![p],
            Some(SpellText::Modes(m)) => {
                m.iter_mut().filter_map(|(_, p)| p.as_mut().ok()).collect()
            }
            None => {
                return Err(Unrunnable::new(
                    "gift without a spell",
                    "the game can't run a gift with no instructions to come before",
                ))
            }
        };
        for p in programs {
            p.effects.insert(0, draw.clone());
        }
    }
    if let Some(more) = &runs.additional {
        // Cast without paying its mana cost, suspend's and plot's casts
        // pay nothing else here, an additional cost among it (CR 601.2f).
        if runs.suspend.is_some() || runs.plot.is_some() {
            return Err(Unrunnable::new(
                "an additional cost of a card cast for free",
                "the game can't pay an additional cost of a spell cast without paying its \
                 mana cost yet",
            ));
        }
        // CR 118.9d: added to each alternative cost too.
        let clash: Vec<u16> = runs
            .alternatives
            .iter()
            .filter(|(_, a)| a.other.and(more).is_none())
            .map(|(n, _)| *n)
            .collect();
        for n in clash {
            runs.alternatives.remove(&n);
            runs.dormant
                .push("an alternative cost moving what its additional cost moves too".into());
        }
    }
    // CR 601.2f, 702.27a: bought back, its cost is added to whichever
    // cost it was cast for, which here holds one cost moving cards or
    // permanents of each kind.
    if let Some((_, bought)) = &runs.buyback {
        // zero: a spell with no additional cost asks nothing more (CR 601.2f).
        let base = runs.additional.clone().unwrap_or_default();
        let clashes = std::iter::once(lower::OtherCosts::default())
            .chain(runs.alternatives.values().map(|a| a.other.clone()))
            .any(|o| o.and(&base).and_then(|o| o.and(bought)).is_none());
        if clashes {
            return Err(Unrunnable::new(
                "a buyback cost moving what another cost moves too",
                "the game can't pay a buyback cost beside another cost moving the same kind \
                 of thing yet",
            ));
        }
    }
    // CR 605.1a: what a static grants is run only as a mana ability on
    // the object that has it, so any other is refused by name.
    for (n, a) in runs.lowered.granted.iter().enumerate() {
        let def = match m::mana_ability(a, &[]) {
            Some(Ok(def)) => def,
            Some(Err(node)) => {
                return Err(Unrunnable::new(
                    node.clone(),
                    format!("the game can't run the mana ability it grants: {node}"),
                ))
            }
            None => {
                return Err(Unrunnable::new(
                    "a granted ability that isn't a mana ability",
                    "the game runs only mana abilities a static grants",
                ))
            }
        };
        // "Activate only once each turn" is kept by the ability's index
        // on its object (`Game::used`), which a granted one shares with
        // the object's own.
        if def.once_per_turn {
            return Err(Unrunnable::new(
                "a granted mana ability activated once each turn",
                "the game can't track a granted ability's activations yet",
            ));
        }
        // CR 106.6: whose chosen type a granted ability's "of the chosen
        // type" means, the land's or the granter's, isn't read yet.
        if def.spend_only.is_some() {
            return Err(Unrunnable::new(
                "a granted mana ability limited by SpendOnly",
                "the game can't tell whose choice a granted ability's spending reads",
            ));
        }
        runs.granted_mana.insert(n as u16, def);
    }
    Ok(runs)
}

/// CR 310.12: a battle of the Siege type.
fn is_siege(chars: &Chars) -> bool {
    chars.subtypes.contains(&Subtype::Other("Siege".into()))
}

/// An "enters tapped" static of the card's own (CR 614.1d).
fn enters(parts: &[i::Static], line: Option<&str>) -> Result<Enters, String> {
    let itself = |o: &i::Objects| o.quant == i::Quant::SelfRef;
    match parts {
        [i::Static::EntersTapped(what)] if itself(what) => Ok(Enters::Tapped),
        [i::Static::EntersPrepared(what)] if itself(what) => Ok(Enters::Prepared),
        [i::Static::EntersTappedUnless {
            what,
            unless: i::Condition::YouControl(objects),
        }] if itself(what) => Ok(Enters::TappedUnless(lower::you_control(objects)?)),
        [i::Static::If {
            cond: i::Condition::YouControl(objects),
            then,
            ..
        }] if matches!(then.as_slice(), [i::Static::EntersTapped(what)] if itself(what)) => {
            Ok(Enters::TappedIf(lower::you_control(objects)?))
        }
        [i::Static::Replacement { event, instead }] => lower::discard_to_enter(event, instead)
            .map(Enters::DiscardOrGraveyard)
            .ok_or_else(|| "Replacement".to_string()),
        [i::Static::EntersWithCounters {
            what,
            n: i::Amount::N(n),
            kind,
        }] if itself(what) => lower::put_counter(kind).map(|c| Enters::WithCounters(c, *n)),
        [i::Static::EntersWithCounters {
            what,
            n: i::Amount::CountOf(o),
            kind,
        }] if itself(what) => {
            let counter = lower::put_counter(kind)?;
            match lower::cards_in_graveyards(o) {
                Some(Ok(lower::Amount::CardsInGraveyards {
                    whose: lower::Whose::Yours,
                    named,
                    filter,
                })) => Ok(Enters::WithCountersPerCard {
                    counter,
                    named,
                    filter,
                }),
                Some(Err(e)) => Err(e),
                _ => {
                    Err("EntersWithCounters for each of other than cards in your graveyard".into())
                }
            }
        }
        [i::Static::EntersAsCopy {
            may,
            tapped,
            what,
            of,
            except,
        }] if itself(what) => Ok(Enters::AsCopy(AsCopy {
            may: *may,
            tapped: *tapped,
            of: lower::copy_of(of)?,
            except: lower::excepts(except, line)?,
        })),
        [i::Static::AsEnters { what, then }]
            if itself(what) && lower::chooses_creature_type(then) =>
        {
            Ok(Enters::ChooseCreatureType)
        }
        [i::Static::AsEnters { what, then }] if itself(what) && lower::chooses_card_name(then) => {
            Ok(Enters::ChooseName)
        }
        [i::Static::AsEnters { what, then }] if itself(what) => {
            match (
                lower::pays_life_or_tapped(then),
                lower::reveals_or_tapped(then),
            ) {
                (Some(life), _) => Ok(Enters::TappedUnlessPaysLife(life)),
                (None, Some(filter)) => Ok(Enters::TappedUnlessReveals(filter)),
                (None, None) => Err("AsEnters".to_string()),
            }
        }
        [one] => Err(short(one)),
        _ => Err("a static ability of several parts".into()),
    }
}

/// A type line with these words added, each where the type line spells
/// it: a card type after the supertypes, a subtype after the dash; one it
/// has already isn't added twice (CR 205.1b, 707.9b). `None` if a subtype
/// isn't a creature type added to a creature, the only kind the engine
/// adds (CR 205.3d).
fn also_is(type_line: &str, words: &[lower::TypeWord]) -> Option<String> {
    let (left, right) = match type_line.split_once(" — ") {
        Some((l, r)) => (l.to_string(), Some(r.to_string())),
        None => (type_line.to_string(), None),
    };
    let mut left: Vec<String> = left.split_whitespace().map(str::to_string).collect();
    let mut right: Vec<String> = right
        .map(|r| r.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    for w in words {
        match w {
            lower::TypeWord::Type(t) if !left.contains(t) => {
                let at = left
                    .iter()
                    .position(|x| {
                        !matches!(
                            x.as_str(),
                            "Basic" | "Legendary" | "Snow" | "World" | "Ongoing"
                        )
                    })
                    .unwrap_or(left.len());
                left.insert(at, t.clone());
            }
            lower::TypeWord::Type(_) => {}
            lower::TypeWord::Subtype(t) => {
                let creature_type = vivisurgeons_insight::vocab::vocab()
                    .creature_types
                    .contains(&t.to_lowercase());
                if !(creature_type && left.iter().any(|x| x == "Creature")) {
                    return None;
                }
                if !right.contains(t) {
                    right.push(t.clone());
                }
            }
        }
    }
    Some(if right.is_empty() {
        left.join(" ")
    } else {
        format!("{} — {}", left.join(" "), right.join(" "))
    })
}

/// Where a card put into a graveyard came from, as far as a trigger on
/// its going there asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    Library,
    Elsewhere,
}

/// A zone a permanent can leave the battlefield for, its owner's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Graveyard,
    Exile,
    Hand,
    /// The top or the bottom of its owner's library (CR 400.3).
    Library(End),
}

/// A permanent as it last existed on the battlefield (CR 608.2h, 113.7a).
#[derive(Clone, Debug)]
struct LastKnown {
    chars: Chars,
    counters: OrdMap<Counter, u32>,
    card: CardId,
    /// The text it had up: its face (CR 712.8d–e), or the copiable values
    /// it had as a copy (CR 707.2).
    printed: Printed,
    token: bool,
    /// It was a kicked spell (CR 400.7d), which "if it was kicked" still
    /// reads of it once it has left (CR 608.2h).
    kicked: bool,
}

/// Damage one source dealt at once (CR 120.3): to each permanent, how
/// much, and the players dealt any.
#[derive(Default)]
struct Dealt {
    objects: BTreeMap<ObjectId, u32>,
    players: BTreeSet<PlayerId>,
    /// All the damage dealt, to players and permanents.
    total: u32,
}

/// What putting triggered abilities on the stack did.
enum Put {
    Nothing,
    Some,
    /// The game waits on a choice: an order or targets.
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Checked {
    Nothing,
    Performed,
    /// A commander's owner chooses whether it goes to the command zone.
    Commander(CardId),
    /// A player keeps one of these legendary permanents.
    Legend(PlayerId, Vec<ObjectId>),
    GameOver,
}

/// The card types before the dash, front face first.
fn type_words(type_line: &str) -> impl Iterator<Item = &str> {
    let front = type_line.split("//").next().unwrap_or("");
    let types = front.split('—').next().unwrap_or("");
    types.split_whitespace()
}

/// A card with a companion ability, written "Companion — [Condition]"
/// (CR 702.139a). Whether its starting deck fulfils the condition is the
/// deck's to say, as a deck's legality is: a game is set up from what was
/// revealed.
pub fn is_companion(card: &CardText) -> bool {
    card.rules_text()
        .lines()
        .any(|l| l.starts_with("Companion —") || l.starts_with("Companion—"))
}

/// Whether a type line, front face first, has the land card type.
fn is_land(type_line: &str) -> bool {
    type_words(type_line).any(|w| w == "Land")
}

/// CR 110.4b; a kindred card is the other type it has (CR 308.1).
fn is_permanent(chars: &Chars) -> bool {
    lower::PERMANENT_TYPES.iter().any(|t| chars.is(*t))
}

/// A target slot something on the stack fills.
fn on_the_stack(t: &TargetSpec) -> bool {
    matches!(
        t,
        TargetSpec::Spell(_) | TargetSpec::SpellWithSingleTarget(_) | TargetSpec::Ability { .. }
    )
}

/// Every `n` of `of`, each in `of`'s order.
fn subsets(of: &[ObjectId], n: usize) -> Vec<Vec<ObjectId>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    for (k, o) in of.iter().enumerate() {
        for mut rest in subsets(&of[k + 1..], n - 1) {
            rest.insert(0, *o);
            out.push(rest);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forests(n: usize) -> DeckCards {
        DeckCards {
            hidden: 0,
            companion: None,
            commander: Vec::new(),
            library: (0..n).map(|_| CardText::basic("Forest")).collect(),
        }
    }

    /// CR 704.5a: a player at 0 life loses the next time a player would
    /// receive priority, and with one player left the game ends (CR 104.2a).
    /// Nothing deals damage yet, so the life is set by hand.
    #[test]
    fn zero_life_loses_when_priority_would_be_given() {
        let mut game = Game::new(vec![forests(20), forests(20)], 1);
        game.players[1].life = 0;
        let d = game.step(Answer::Act(Action::Pass)).unwrap();
        assert_eq!(d, Decision::Over(Outcome::Won(PlayerId(0))));
        assert!(game.player(PlayerId(1)).has_left());
    }

    /// CR 800.4, 800.4a: in a multiplayer game the rest play on, and the
    /// player's permanents leave with them.
    #[test]
    fn a_multiplayer_game_goes_on_without_the_loser() {
        let mut game = Game::new(vec![forests(20), forests(20), forests(20)], 1);
        game.players[2].life = -1;
        let d = game.step(Answer::Act(Action::Pass)).unwrap();
        assert_eq!(
            d,
            Decision::Priority {
                player: PlayerId(1),
                actions: vec![Action::Pass]
            }
        );
        assert!(game.player(PlayerId(2)).has_left());
        assert!(game.player(PlayerId(2)).hand().is_empty());
    }

    /// CR 205.1b, 205.3d, 707.9b: "in addition to its other types" keeps
    /// the copied type line and adds the word where it is spelled; a
    /// creature type only on a creature.
    #[test]
    fn a_copy_also_is_its_exception_types() {
        use lower::TypeWord::{Subtype as Sub, Type};
        let illusion = [Sub("Illusion".into())];
        let artifact = [Type("Artifact".into())];
        let also = |line: &str, w: &[lower::TypeWord]| also_is(line, w);
        assert_eq!(
            also("Creature — Goblin", &illusion).as_deref(),
            Some("Creature — Goblin Illusion")
        );
        assert_eq!(
            also("Creature", &illusion).as_deref(),
            Some("Creature — Illusion")
        );
        assert_eq!(
            also("Legendary Creature — Elf Druid", &artifact).as_deref(),
            Some("Legendary Artifact Creature — Elf Druid")
        );
        assert_eq!(
            also("Artifact Creature — Golem", &artifact).as_deref(),
            Some("Artifact Creature — Golem")
        );
        assert_eq!(also("Artifact — Vehicle", &illusion), None);
        assert_eq!(also("Land — Forest", &illusion), None);
    }
}
