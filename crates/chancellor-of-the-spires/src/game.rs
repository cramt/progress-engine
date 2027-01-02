//! A game of Magic, Commander or constructed, as a state machine that
//! stops at every decision (ADR-0043). The engine runs the turn-based and state-based actions
//! itself and stops when a player has to choose, returning a [`Decision`]
//! with the legal answers; [`Game::step`] takes one of them and runs on to
//! the next. A game replays from its seed and its answers.
//!
//! This file holds the game's state and what it reads off it; the rest of
//! `impl Game` is split by what it does: `decision` (what the game asks),
//! `answer` (taking an answer), `actions` (what a player may do and how
//! it is paid), `cast` (doing it), `resolve` (the stack's top resolving),
//! `triggers` (targets and triggered abilities), `combat`, `enter`
//! (a permanent entering, or as a copy) and `turn` (steps, priority, the
//! state-based actions and zone changes). The crate's README says which
//! rules the engine runs.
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
    self, Activated, Attacks, CardFilter, Cards, DamageTo, Effect, End, Lowered, Obj, Program,
    Refusal, Slot, TargetSpec, TriggerEvent, Triggered, TurnStep, Who,
};
use crate::mana::{self as m, short};
pub use crate::mana::{Convoked, Mana, ManaCost, ManaPool, Shard};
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
/// CR 903.10a, 704.6c.
pub const COMMANDER_DAMAGE: u32 = 21;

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
    /// of its prepare spell (CR 723.3c).
    CardCopy,
}

/// Copiable values a copy effect made, by their place in `Game::copies`:
/// kept for the whole game, so an ability of them on the stack is still
/// read after its permanent has left or copied something else (CR 113.7a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyId(u32);

/// The text an ability is printed on: a face of its card, which stays the
/// ability's when its permanent transforms (CR 701.27g), or the copiable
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
    /// A card with two faces the engine plays (CR 709, 712, 716), each
    /// read as a card of its own, and which characteristics it has.
    Two(Arc<TwoFaces>, Up),
}

/// Which characteristics a card with two faces has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Up {
    /// The card's, in every zone but the stack and the battlefield: a
    /// double-faced or adventurer card's front's (CR 712.6a, 716.4), a
    /// split card's halves' together (CR 709.4).
    Card,
    /// The face cast or played (CR 709.3b, 712.6e, 716.3b), or turned up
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
                    // characteristics until its back is up (CR 712.6a,
                    // 712.6c). The engine turns the back up only by
                    // transforming it or by putting it onto the
                    // battlefield transformed (CR 712.11a, only as a
                    // permanent exiled returns, `ExiledToBattlefield`): it
                    // never casts one transformed (CR 712.8a: disturb is
                    // dormant, a Siege's "cast transformed" refused). So a
                    // back the engine can't run is refused as it would
                    // transform or enter, not before.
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

/// Why a token's text doesn't run, if it doesn't: what `lower` asks of a
/// token given abilities, so the ability that creates it is refused
/// rather than the card.
pub(crate) fn token_refused(text: &CardText) -> Option<String> {
    known(text.clone())
        .runs
        .as_ref()
        .err()
        .map(|u| u.node.clone())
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
        // face (CR 712.6a).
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
            // A token it creates must run too, or it couldn't enter: a
            // double-faced one (an Incubator, CR 701.53b) each face, as
            // a two-faced card is read.
            let refused = r.tokens().find_map(|t| {
                let faces = match t.layout() {
                    Some(_) => [Side::Front, Side::Back]
                        .into_iter()
                        .filter_map(|side| t.face(side))
                        .collect(),
                    None => vec![t.clone()],
                };
                faces
                    .into_iter()
                    .find_map(|f| known(f).runs.as_ref().err().cloned())
            });
            match refused {
                // A token's line Insight can't read waits on Insight as
                // the card's own would.
                Some(why) => Err(Unrunnable {
                    whose: why.whose,
                    ..Unrunnable::new(
                        format!("a token: {}", why.node),
                        format!("a token it creates: {why}"),
                    )
                }),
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
                more.other
                    .cards
                    .as_ref()
                    .is_some_and(|c| c.count == lower::CardCount::X)
            });
            let x_counters = r
                .enters
                .values()
                .any(|e| matches!(e, Enters::WithCountersX(_)));
            if x_counters && x == 0 {
                return Err(Unrunnable::new(
                    "EntersWithCounters X with no X in the mana cost",
                    "it enters with X counters, and its mana cost has no X to say what X is",
                ));
            }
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
        // CR 702.73a, 604.3: a changeling card is every creature type
        // wherever it is, which its characteristics say (`lower::printed`).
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
    /// `Ability::Granted`'s index: every one it grants is one of these,
    /// of `granted_triggered` or of `granted_activated`, or the card is
    /// refused.
    granted_mana: BTreeMap<u16, m::ManaAbility>,
    /// The triggered abilities its statics grant other objects, by
    /// `Ability::Granted`'s index (CR 613.1f): the object that has one
    /// is its source, "this creature" (CR 113.7, 113.10).
    granted_triggered: BTreeMap<u16, Triggered>,
    /// The activated abilities other than mana abilities its statics
    /// grant other objects, by `Ability::Granted`'s index (CR 113.10,
    /// 613.1f): the object that has one is its source (CR 113.7).
    granted_activated: BTreeMap<u16, Activated>,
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
    /// Serum Powder's "Any time you could mulligan and this card is in
    /// your hand, you may exile all the cards from your hand, then draw
    /// that many cards" (CR 103.5b).
    powder: bool,
    /// Cycling (CR 702.29a), by its index, and its cost and instruction.
    cycling: Option<(u16, Activated)>,
    /// Embalm or eternalize (CR 702.128a, 702.129a), by its index: its
    /// mana cost and its token copy, activated from its owner's graveyard
    /// as a sorcery with the card exiled as part of the cost.
    graveyard_copy: Option<(u16, Activated)>,
    /// Activated abilities that function only in its owner's graveyard
    /// (CR 113.6m), by index: offered there, never on the battlefield.
    graveyard_abilities: BTreeMap<u16, Activated>,
    /// Activated abilities that function only in its owner's hand,
    /// discarding it as their cost (CR 113.6m), by index: offered there,
    /// never on the battlefield.
    hand_abilities: BTreeMap<u16, Activated>,
    /// The printed cost of every loyalty ability it has, by index, those
    /// the game refuses to run included: a log line paying one is that
    /// ability's activation, refused by name as it is activated (CR
    /// 606.4).
    loyalty_costs: BTreeMap<u16, lower::LoyaltyCost>,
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
    /// Statics that put a floor under every spell's total cost (CR
    /// 601.2f), by index.
    cost_floors: BTreeMap<u16, lower::CostFloor>,
    /// Its changes to its own cost as a spell (CR 113.6d).
    own_cost_changes: BTreeMap<u16, lower::OwnCostChange>,
    /// Statics that restrict attacking its controller or make it cost
    /// (CR 508.1c, 508.1h), by index, so each works only while the
    /// permanent has it.
    attack_rules: BTreeMap<u16, lower::AttackRule>,
    /// Statics that keep the permanent itself from attacking or blocking
    /// (CR 508.1c, 509.1b), by index.
    combat_rules: BTreeMap<u16, lower::CombatRule>,
    /// "If one or more +1/+1 counters would be put on a creature you
    /// control, that many plus one … instead" (CR 614.1a), by index.
    more_counters: BTreeMap<u16, lower::MoreCounters>,
    /// "If one or more tokens would be created under your control, twice
    /// that many of those tokens are created instead" (CR 614.1a), by
    /// index.
    doubles_tokens: BTreeSet<u16>,
    /// "If a source you control would deal damage to an opponent …, it
    /// deals double that damage instead" (CR 614.1a), by index.
    damage_replacements: BTreeMap<u16, lower::DamageReplacement>,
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
    /// Overload (CR 702.96a): the index of its alternative cost in
    /// `alternatives`, and its instructions with every "target" changed
    /// to "each", which a spell cast for that cost follows.
    overload: Option<(u16, Program)>,
    /// The indices in `alternatives` of web-slinging's, a keyword a
    /// cast's line names when it is paid (CR 702.188a), so a line that
    /// says nothing of how was never cast for it.
    named_alternatives: BTreeSet<u16>,
    /// Its optional additional cost, kicker's, teamwork's or a blight its
    /// text lists, which it may be cast paying (CR 601.2b, 118.8b,
    /// 702.33a, 702.194a).
    optional: Option<lower::OptionalCost>,
    /// Entwine (CR 702.42a): every mode of its spell, the choice in
    /// `spell` it allows, and the additional cost that choice is cast with.
    entwine: Option<(Modes, ManaCost)>,
    /// The optional cost whose paying chooses more than one mode of its
    /// spell, and not paying it one (`lower::upgraded_by`).
    upgraded_by: Option<lower::Paid>,
    /// Buyback's cost, mana and the rest, the additional cost it may be
    /// cast with to return to its owner's hand as it resolves (CR
    /// 702.27a).
    buyback: Option<(ManaCost, lower::OtherCosts)>,
    /// Gift's additional cost, an opponent its caster may choose (CR
    /// 702.174a): only "gift a card", on an instant or sorcery.
    gift: bool,
    /// Convoke (CR 702.51a): creatures may be tapped toward its total cost.
    convoke: bool,
    /// Ascend on a permanent (CR 702.131b): its controller gets the city's
    /// blessing once they control ten or more permanents. Its place among
    /// the unread abilities, which an effect may remove (CR 613.1f).
    ascend: Option<u16>,
    /// Start your engines! on a permanent (CR 702.179a): its controller's
    /// speed becomes 1 if they have none. Its place among the unread
    /// abilities, as `ascend`'s.
    start_your_engines: Option<u16>,
    /// "As an additional cost to cast this spell, sacrifice a land": paid
    /// whichever way it is cast (CR 601.2f, 118.9d), but face down, when
    /// it has no text (CR 702.37c).
    additional: Option<lower::Additional>,
    /// An Aura's enchant ability: what it targets as a spell and may
    /// enchant (CR 303.4a, 702.5a), read from its controller.
    enchant: Option<Filter>,
    /// Its triggered mana abilities (CR 605.1b), by index.
    mana_triggers: BTreeMap<u16, lower::ManaTrigger>,
    /// The triggered abilities, by index, whose text says "This ability
    /// triggers only once each turn": a limit on the ability, which
    /// triggers once each turn for each object that has it (CR 400.7: a
    /// new object's is another).
    once_each_turn: BTreeSet<u16>,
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
    /// Grand Abolisher's "During your turn, your opponents can't cast
    /// spells or activate abilities of …", Stony Silence's "Activated
    /// abilities of artifacts can't be activated." (CR 101.2), by index.
    lockouts: BTreeMap<u16, lower::Lockout>,
    /// The abilities it carries that nothing offers to activate yet.
    dormant: Vec<String>,
}

impl Runnable {
    /// The instructions its spell follows in `mode`, cast `via`: overload's
    /// changed text if cast for that cost (CR 702.96a).
    fn spell_program(&self, mode: Modes, via: Via) -> Option<&Program> {
        match &self.overload {
            Some((n, changed)) if via == Via::Alternative(*n) => Some(changed),
            _ => self.spell.as_ref()?.program(mode),
        }
    }

    /// The tokens its instructions create, as their text.
    fn tokens(&self) -> impl Iterator<Item = &CardText> {
        fn walk<'a>(effects: &'a [Effect], out: &mut Vec<&'a CardText>) {
            for e in effects {
                if let Effect::Create { token, .. }
                | Effect::EmpowerJace { token, .. }
                | Effect::Amass { token, .. } = e
                {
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
        if let Some((_, p)) = &self.overload {
            walk(&p.effects, &mut out);
        }
        for p in self
            .triggered
            .values()
            .chain(self.granted_triggered.values())
            .flat_map(lower::Triggered::programs)
        {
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
        for a in self
            .graveyard_abilities
            .values()
            .chain(self.hand_abilities.values())
        {
            walk(&a.program.effects, &mut out);
        }
        for p in self
            .granted_activated
            .values()
            .flat_map(lower::Activated::programs)
        {
            walk(&p.effects, &mut out);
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
    /// "Choose one —", "Choose one or both —" (CR 700.2): each choice of modes and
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
    Color(Color),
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
    /// Raid's "This creature enters with a +1/+1 counter on it if you
    /// attacked this turn", Gnarlid Colony's "If this creature was
    /// kicked, it enters with two +1/+1 counters on it": that many, only
    /// if `cond` holds as it enters (CR 614.1c, 614.12).
    WithCountersIf {
        counter: Counter,
        n: u32,
        cond: EntersIf,
    },
    /// Guiding Hydra's "This creature enters with X +1/+1 counters on
    /// it": the X of the spell that became it (CR 107.3m), 0 for a card
    /// that wasn't one, whose X off the stack is 0 (CR 107.3g).
    WithCountersX(Counter),
    /// Diregraf Colossus's "This creature enters with a +1/+1 counter on
    /// it for each Zombie card in your graveyard": one for each card in
    /// its controller's graveyard of that name, if one is given, that the
    /// filter matches, counted as it enters (CR 614.1c, 122.6).
    WithCountersPerCard {
        counter: Counter,
        named: Option<String>,
        filter: CardFilter,
    },
    /// Dyadrine, Synthesis Amalgam's "Dyadrine enters with a number of
    /// +1/+1 counters on it equal to the amount of mana spent to cast it",
    /// and converge's "This creature enters with a +1/+1 counter on it for
    /// each color of mana spent to cast it" when `colors`: of the spell
    /// that became it, as its total cost was paid (CR 601.2h, 106.1a,
    /// 614.1c), converge an ability word (CR 207.2c).
    WithCountersSpent { counter: Counter, colors: bool },
    /// Luxknight Breacher's "This creature enters with a +1/+1 counter on
    /// it for each other creature and/or artifact you control", and Prime
    /// Speaker Zegana's "enters with X +1/+1 counters on it, where X is
    /// the greatest power among other creatures you control" when
    /// `greatest_power`: over the permanents `over` matches as it enters,
    /// never itself or one entering with it, which aren't on the
    /// battlefield yet (CR 603.6d, 614.12).
    WithCountersOver {
        counter: Counter,
        over: Filter,
        greatest_power: bool,
    },
    /// "As this enchantment enters, choose a creature type" (CR 614.12a).
    ChooseCreatureType,
    /// Heraldic Banner's "As this artifact enters, choose a color",
    /// Thriving Bluff's "This land enters tapped. As it enters, choose a
    /// color other than red": one of `colors` (CR 614.12a, 105.4), and
    /// whether it enters tapped too (CR 614.1c).
    ChooseColor { colors: Vec<Color>, tapped: bool },
    /// Pithing Needle's "As this artifact enters, choose a card name" (CR
    /// 614.12a, 201.4).
    ChooseName,
    /// Vesuva's "You may have this land enter tapped as a copy of any land
    /// on the battlefield" (CR 614.1c, 707.5).
    AsCopy(AsCopy),
    /// "This creature enters prepared." (CR 723.3a).
    Prepared,
}

/// What an `Enters::WithCountersIf` asks as its permanent enters.
#[derive(PartialEq)]
enum EntersIf {
    /// What its controller did this turn, or what happened under their
    /// control (CR 207.2c: raid, disappear).
    ThisTurn(lower::ThisTurn),
    /// The spell that became it was kicked (CR 702.33d).
    Kicked,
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
/// it can't run yet, the whole reason, and whose work it waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unrunnable {
    pub node: String,
    pub why: String,
    pub whose: Whose,
}

/// Whose work a refusal waits on: the engine's, a node it has no rule
/// for, or Insight's, a line its grammar can't read, which no rule here
/// can fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Engine,
    Insight,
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
            whose: Whose::Engine,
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
}

#[derive(Clone, Debug)]
pub struct Player {
    life: i32,
    /// The life they began the game with (CR 103.4, 103.4c).
    starting_life: i32,
    /// The top is the front.
    library: Vector<CardId>,
    hand: Vector<CardId>,
    graveyard: graveyard::Graveyard,
    /// The mana in their pool that may pay for anything.
    pool: ManaPool,
    /// The mana in their pool that may be spent only as the ability that
    /// made it says, by what it may pay for (CR 106.6).
    held: BTreeMap<SpendKey, ManaPool>,
    /// Of their pool, the mana an effect keeps as each step of this
    /// combat ends (CR 500.5): firebending's.
    kept_mana: ManaPool,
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
    /// Their energy counters (CR 107.14, 122.1).
    energy: u32,
    /// The energy counters they have gotten this game, however many they
    /// have paid since.
    energy_gotten: u32,
    /// The life they have gained this turn, each gain as much as it was
    /// after what replaced it (CR 119.3, 614.1a).
    gained_life: u32,
    /// Whether a card has left their graveyard this turn, by any way out
    /// `Game::announce_left` sees: a token or a copy ceasing to exist
    /// there is no card (CR 108.2b, 109.1).
    card_left_graveyard: bool,
    /// The city's blessing (CR 702.131c), kept for the rest of the game.
    citys_blessing: bool,
    /// Their speed (CR 702.179b): none until a rule or effect sets it.
    speed: Option<u8>,
    /// The turn their speed's own triggered ability last triggered in,
    /// which triggers only once each turn (CR 702.179d).
    speed_triggered: Option<u32>,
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
    /// `m` taken out of the pool of unrestricted mana. Kept mana is of
    /// the same types as the rest, so what is spent is taken to be the
    /// rest first, as the player spending it would choose, and the kept
    /// shrinks only to what is left: mana added after can't become kept.
    fn spend(&mut self, m: &ManaPool) {
        self.pool = self.pool.minus(m);
        self.kept_mana = self.kept_mana.common(&self.pool);
    }

    pub fn life(&self) -> i32 {
        self.life
    }
    pub fn poison(&self) -> u32 {
        self.poison
    }
    pub fn energy(&self) -> u32 {
        self.energy
    }
    /// The energy counters they have gotten this game, paid since or not.
    pub fn energy_gotten(&self) -> u32 {
        self.energy_gotten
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
    /// Its controller at the last check of state: one changed since, by
    /// a resolved effect or a static's (Control Magic's), starts `since`
    /// again and removes it from combat (CR 302.6, 506.4).
    pub controlled_by: PlayerId,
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
    /// Saddled (CR 702.171b): until the end of the turn, or until it
    /// leaves the battlefield, a new object then (CR 400.7).
    pub saddled: bool,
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
        /// Its optional additional cost was paid: it was kicked (CR
        /// 702.33d), cast using teamwork (CR 702.194b) or its blight paid
        /// (CR 118.8b), whichever its card has.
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
    /// The triggered ability a player's speed has (CR 702.179d): "Whenever
    /// one or more opponents lose life during your turn, if your speed is
    /// less than 4, your speed increases by 1." It has no source, and is
    /// controlled by that player.
    Speed { controller: PlayerId, seq: u32 },
    /// An activated ability (CR 602.2a): the card whose ability it is, by
    /// its index among that card's unread abilities, and who activated
    /// it. It exists independently of its source (CR 113.7a), so a source
    /// sacrificed to pay for it changes nothing.
    Ability {
        source: CardId,
        /// The permanent it was activated from, "this artifact", or none
        /// for one activated from a hand (cycling, CR 702.29a).
        object: Option<ObjectId>,
        /// Which ability, and the text it is printed on (CR 701.27g,
        /// 113.7a).
        ability: ActivatedOf,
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
    /// A warped card's: cast only after the turn it was exiled in has
    /// ended (CR 702.185a–b).
    warped: bool,
    /// With `ExiledFor::WhileYouControlSource`, the permanent whose
    /// ability gave it, which `player` must still control.
    source: Option<ObjectId>,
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
    Activated(CardId, ActivatedOf, Option<u32>, Option<u8>),
    Triggered(CardId, TriggerOf),
}

/// A printed ability whose resolutions this turn are counted, by the
/// face and index it is printed at: triggered and activated abilities are
/// numbered apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Resolved {
    Triggered(Printed, u16),
    Activated(Printed, u16),
}

/// Which triggered ability: one a card prints, by the face it is printed
/// on and its index among that face's unread abilities, or a delayed one
/// a resolving spell or ability created (CR 603.7a), by its place in
/// `Game::delayed`. The face stays the one it triggered from when the
/// permanent transforms (CR 701.27g).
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
    /// A reflexive one (CR 603.12), its instructions and the cards they
    /// read `Game::reflexive`'s at this place, made as the spell that
    /// created it resolved.
    Reflexive(u32),
    /// One another permanent's static grants the object it triggered
    /// from (CR 613.1f): the granting card, the face whose rules text
    /// grants it, and its index among what that text grants
    /// (`Ability::Granted`). Its text is the granter's, kept here so the
    /// ability resolves once the granter has left or let go.
    Granted(CardId, Printed, u16),
}

/// Which activated ability: one its source's card prints, by the face
/// it is printed on and its index among that face's unread abilities, or
/// one another permanent's static grants its source (CR 113.10, 613.1f):
/// the granting card, the face whose rules text grants it, and its index
/// among what that text grants (`Ability::Granted`). Its text is the
/// granter's, kept here so the ability resolves once the granter has
/// left or let go (CR 113.7a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActivatedOf {
    Printed(Printed, u16),
    Granted(CardId, Printed, u16),
}

impl ActivatedOf {
    /// The face it is printed on and its index among that face's unread
    /// abilities; `None` for a granted one, whose text no card the
    /// object is prints: `granted_activated` refuses what would need it
    /// read back as it resolves.
    fn printed(self) -> Option<(Printed, u16)> {
        match self {
            ActivatedOf::Printed(p, n) => Some((p, n)),
            ActivatedOf::Granted(..) => None,
        }
    }
}

impl TriggerOf {
    /// The face it is printed on and its index among that face's unread
    /// abilities, whatever mode it has; `None` for one no card prints.
    fn printed(self) -> Option<(Printed, u16)> {
        match self {
            TriggerOf::Printed(p, n) | TriggerOf::Moded(p, n, _) => Some((p, n)),
            TriggerOf::Delayed(_)
            | TriggerOf::Suspend(_)
            | TriggerOf::Ward(_)
            | TriggerOf::Reflexive(_) => None,
            // Its text is among what the granter's grants, not the
            // object's printed abilities: `granted_trigger` refuses what
            // would need them read back as it resolves.
            TriggerOf::Granted(..) => None,
        }
    }
}

/// What a delayed triggered ability waits for (CR 603.7a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    Step {
        step: TurnStep,
        /// The turn it was created in: it waits for a later one's step,
        /// unless `next`.
        created: u32,
        /// It waits for the next such step to begin, this turn's if it
        /// hasn't yet (CR 513.2).
        next: bool,
    },
    /// Earthbend's "when that land dies or is put into exile" (CR
    /// 701.66a): this permanent leaving the battlefield for its owner's
    /// graveyard or exile, looking back at it (CR 603.10a). Once it has,
    /// `went` is the card it became there.
    DiesOrExiled {
        object: ObjectId,
        went: Option<Went>,
    },
    /// "When that creature dies this turn" (CR 603.7b): this permanent
    /// put into a graveyard from the battlefield (CR 700.4) during the
    /// turn it was created in, looking back at it (CR 603.10a).
    DiesThisTurn { object: ObjectId, created: u32 },
}

/// The card a permanent became in the zone it left the battlefield for,
/// by the timestamp it got entering it: once it leaves that zone, it is a
/// new object (CR 400.7), which "return it" doesn't find (CR 603.6c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Went {
    card: CardId,
    to: WentTo,
    stamp: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WentTo {
    Graveyard,
    Exile,
}

/// A delayed triggered ability (CR 603.7a): whose, and what it waits for,
/// its instructions those of the effect that created it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Delayed {
    source: CardId,
    controller: PlayerId,
    waits: Waits,
    program: Program,
    /// The objects the instruction that created it had made, which its
    /// own name (CR 603.7c).
    objects: OrdMap<Slot, Vec<ObjectId>>,
    /// The cards the instruction that created it had found, and of those
    /// then in exile the timestamp each went there with: one that left
    /// and came back is a new object, which its own "that card" doesn't
    /// name (CR 603.7c, 400.7).
    found: OrdMap<Slot, Vec<CardId>>,
    exiled: OrdMap<CardId, Timestamp>,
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
    /// The energy paid for a "you may pay any amount of {E}" (CR
    /// 107.14), none included.
    energy: Option<u32>,
    /// Whether its controller won the coin it flipped (CR 705.2).
    flip: Option<bool>,
    /// The one permanent an activated ability's cost sacrificed or
    /// tapped, "the sacrificed creature", "the tapped creature" (CR
    /// 602.2b, 601.2h), read as it is, or as it last existed (CR 608.2h).
    cost_object: Option<CostObject>,
}

/// The one permanent an activated ability's cost names, and what the cost
/// did to it: a cost that does both is refused (`lower::activated_with`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CostObject {
    Sacrificed(ObjectId),
    Tapped(ObjectId),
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
    /// As `Resolving`, the permanents sacrificed bound to the slot, which
    /// "the sacrificed creature" names.
    Binding(Resuming, Slot),
    /// As `Resolving`, an instruction that has each of several players
    /// sacrifice at once, this player the only one with a choice (CR
    /// 101.4).
    Each(Resuming),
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
    Resolving(Box<Resuming>),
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
    /// `convoking` once a creature has been tapped for its convoke.
    Spell { from_command: bool, convoking: bool },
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

/// The counters a permanent entered with, and the player who put them
/// (CR 122.6a), held until the others entering with it have.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CountersEntered {
    object: ObjectId,
    by: PlayerId,
    counters: Vec<(Counter, u32)>,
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
    /// These permanents dealt combat damage to a player in one combat
    /// damage step, all at once (CR 510.2): one event, however many of
    /// them or players.
    CombatDamagedPlayers(Vec<ObjectId>),
    /// This permanent dealt this much damage to this player, combat damage
    /// or not.
    DamagedPlayer {
        source: ObjectId,
        player: PlayerId,
        amount: u32,
        combat: bool,
    },
    /// This permanent dealt this much damage, to anything, at once,
    /// combat damage or not (CR 120.2a, 120.2b).
    DealtBy {
        source: ObjectId,
        amount: u32,
        combat: bool,
    },
    /// This permanent was turned face up (CR 702.37e).
    TurnedFaceUp(ObjectId),
    /// A permanent transformed (CR 701.27a).
    Transformed(ObjectId),
    /// A player lost life, `amount` of it at once (CR 119.3).
    LostLife { player: PlayerId, amount: u32 },
    /// A source caused a player to gain life, `amount` of it (CR 119.3,
    /// 119.9): each source's gain its own event.
    GainedLife { player: PlayerId, amount: u32 },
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
    /// This permanent left the battlefield, for any zone, as it last
    /// existed (CR 603.6c).
    Left(ObjectId),
    /// Its controller sacrificed this permanent, which is gone, as it
    /// last existed (CR 701.21a, 603.10a).
    Sacrificed(ObjectId),
    /// This player drew a card (CR 121.2).
    Drew(PlayerId),
    /// This player scried or surveilled some number above zero, after
    /// the cards were moved, or after there were none to look at (CR
    /// 701.22b, 701.22d, 701.25c, 701.25d).
    Looked(PlayerId, lower::Looked),
    /// This player activated an exhaust or loyalty ability, once it
    /// became activated (CR 602.2b, 601.2i). Other activations raise no
    /// event: no trigger the engine runs looks for one.
    Activated(PlayerId, lower::ActivatedKind),
    /// This player discarded this card, to pay a cycling cost if `cycled`
    /// (CR 701.9a, 702.29a).
    Discarded {
        player: PlayerId,
        card: CardId,
        cycled: bool,
    },
    /// These cards left this player's graveyard together, one event (CR
    /// 603.2c), announced as they leave, before any arrives where it goes,
    /// since the triggers on it look back in time (CR 603.10a).
    LeftGraveyard {
        player: PlayerId,
        cards: Vec<CardId>,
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
    /// Lore counters were put onto this permanent, `before` on it and
    /// `after` (CR 715.2b).
    LoreCounters {
        object: ObjectId,
        before: u32,
        after: u32,
    },
    /// This player put these counters on this permanent, so many of each
    /// kind, on the battlefield or as it entered (CR 122.6, 122.6a): one
    /// event, however many kinds.
    CountersPut {
        object: ObjectId,
        by: PlayerId,
        counters: Vec<(Counter, u32)>,
    },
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
    /// Whether it is combat damage (CR 510.2), which a replacement of
    /// "noncombat damage" leaves alone.
    combat: bool,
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
    /// The spell on top of the stack, then its cost is paid: `base` is its
    /// cost before cost changes, whose total is determined once its
    /// targets are chosen (CR 601.2c, 601.2f), a reduction "if it targets"
    /// one of them among them.
    Spell { base: ManaCost, from_command: bool },
    /// The activated ability on top of the stack, from `object`, or from
    /// its card in a graveyard with none, then its mana cost, if it has
    /// one, is paid (CR 602.2b).
    Ability {
        object: Option<ObjectId>,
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
    Resume(Box<Resuming>),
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
    /// CR 601.2b, 702.180b: `player` casting `card` for its harmonize
    /// cost chooses the creature it taps, if any.
    Harmonize {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 601.2b, 702.194a: as `Kicker`, for its teamwork, tapping
    /// creatures with total power `power` or more.
    Teamwork {
        player: PlayerId,
        card: CardId,
        power: u32,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 601.2b, 118.8b: as `Kicker`, for the optional additional cost
    /// its text lists, a blight or a behold.
    PayOptional {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 601.2h, 701.68a: `player`, paying the costs of `spell`, chooses
    /// the creature its blight puts `n` -1/-1 counters on. CR 601.2h pays
    /// costs in any order; the engine pays it once the mana is paid and
    /// what the costs tap is tapped, before the sacrifices.
    BlightCost {
        player: PlayerId,
        spell: CardId,
        n: u32,
    },
    /// CR 601.2b, 702.27a: as `Kicker`, for its buyback.
    Buyback {
        player: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    },
    /// CR 601.2b: as `Kicker`, for the mana its additional cost may be
    /// paid with instead.
    Instead {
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
    /// CR 701.25a.
    Surveil {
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
    /// "Reveal cards from the top of your library until you reveal a
    /// land card", reaching a card no one had named: `cards` is the
    /// library from the top, and the game names the hidden ones of them
    /// revealed, up to the first the filter matches (the module's
    /// "Hidden cards"). `resume` is that instruction, followed again once
    /// they are named.
    RevealUntil {
        player: PlayerId,
        cards: Vec<CardId>,
        filter: CardFilter,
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
        /// As many as `up_to` are chosen if as many match (CR 609.3).
        must: bool,
        resume: Resuming,
    },
    /// `player` chooses cards of `cards` to exile, no two for the same
    /// card type (CR 205.2a), bound to `into`.
    ExileOnePerType {
        player: PlayerId,
        cards: Vec<CardId>,
        into: Slot,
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
        /// Put onto the battlefield attacking (CR 508.4).
        attacking: bool,
        /// The slot the card put is bound to, if one is.
        into: Option<Slot>,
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
    /// "Each player discards a card": the first of `choosers` chooses
    /// that many cards of their hand, the rest after them in APNAP order,
    /// and then the `chosen` are discarded at once (CR 101.4, 701.9a),
    /// all of them bound to `into`.
    EachDiscards {
        choosers: Vec<(PlayerId, usize)>,
        random: bool,
        chosen: Vec<(PlayerId, Vec<CardId>)>,
        into: Slot,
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
    /// "Blight 2": `player` chooses a creature they control to put `n`
    /// -1/-1 counters on (CR 701.68a, 608.2d), for `spell`'s instruction.
    Blight {
        player: PlayerId,
        spell: CardId,
        n: u32,
        resume: Resuming,
    },
    /// `player`, the owner of `object`, chooses the top or the bottom of
    /// their library to put it on (CR 608.2d, 400.3), for `spell`'s
    /// instruction.
    TopOrBottom {
        player: PlayerId,
        spell: CardId,
        object: ObjectId,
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
    /// CR 614.12a, 105.4: `card` is about to enter under `player`'s
    /// control, who chooses one of `colors` for it first; then `then`.
    ChooseColorEntering {
        player: PlayerId,
        card: CardId,
        colors: Vec<Color>,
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
        /// Where what it finds goes: onto the battlefield, it must be a
        /// card the engine runs.
        goes: lower::Goes,
        reveals: bool,
        into: Slot,
        /// The searches of this instruction still to come after this one
        /// (`Effect::Search`'s `up_to`), each finding one more card.
        left: u32,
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
    /// CR 601.2h, 602.2b: `player` taps untapped permanents `filter`
    /// matches, as many as `need` says, to pay for `spell`, the mana paid,
    /// or for the activated ability of `spell` on top of the stack.
    TapForCost {
        player: PlayerId,
        spell: CardId,
        need: lower::Tapping,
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
    /// `at` points to, or, `pays_for`, for the "you may pay life. If you
    /// do" one, whose instructions are followed only if they pay (CR
    /// 118.12).
    PayLifeOr {
        player: PlayerId,
        life: u32,
        pays_for: bool,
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
    /// CR 107.14: `player` chooses how many of their energy counters
    /// to pay for the "you may pay any amount of {E}" instruction `at`
    /// points to.
    PayEnergy {
        player: PlayerId,
        at: Resuming,
    },
    /// CR 705.2: `player` flips the coin of the instruction `at` points
    /// to, and wins or loses.
    FlipCoin {
        player: PlayerId,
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

/// What a sacrifice is for (CR 701.21a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sacrificing {
    /// To pay a spell's or an activated ability's cost (CR 601.2h,
    /// 602.2b).
    Cost,
    /// As an instruction of the spell's, or of its ability's, has one
    /// player sacrifice as it resolves.
    Instruction,
    /// As an instruction that has each of several players sacrifice at
    /// once (CR 101.4): "each opponent sacrifices a creature".
    EachPlayer,
}

/// Who has to choose, and the legal answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// CR 103.5: take a mulligan (`Answer::Mulligan(true)`) or keep.
    Mulligan {
        player: PlayerId,
        /// The cards in their hand they may use as they declare (CR
        /// 103.5b), answered `Answer::Powder`: Serum Powder's.
        powder: Vec<CardId>,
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
    /// or cancel the cast (CR 734.1). `owed` is as it may be paid: by mana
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
    /// CR 601.2b, 702.180b: `player` casting `card` for its harmonize cost
    /// chooses up to one of `creatures`, the untapped creatures they
    /// control, to tap as its cost is paid, reducing that cost by its
    /// power (CR 702.180a), answered `Answer::Harmonize`.
    Harmonize {
        player: PlayerId,
        card: CardId,
        creatures: Vec<ObjectId>,
    },
    /// CR 601.2b, 702.194a: `player` casting `card` announces whether they
    /// pay its teamwork, tapping untapped creatures they control with
    /// total power `power` or more as its costs are paid (CR 601.2h),
    /// answered `Answer::Teamwork`.
    Teamwork {
        player: PlayerId,
        card: CardId,
        power: u32,
    },
    /// CR 601.2b, 118.8b: `player` casting `card` announces whether they
    /// pay `cost`, the optional additional cost its text lists, answered
    /// `Answer::PayOptional`: a blight, whose creature is chosen as the
    /// costs are paid (CR 601.2h, 701.68a), a `Blight` decision, or a
    /// behold, which moves nothing (CR 701.4a).
    PayOptional {
        player: PlayerId,
        card: CardId,
        cost: lower::OptionalCost,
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
    /// CR 601.2b, 601.2f: `player` casting `card` announces whether they
    /// pay its additional cost's `other`, or `cost` more instead, answered
    /// `Answer::Instead`.
    Instead {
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
    /// "Blight 2" of `card`'s: `player` chooses one of `legal`, the
    /// creatures they control, to put `n` -1/-1 counters on (CR 701.68a,
    /// 608.2d), answered with `Answer::Blight`.
    Blight {
        player: PlayerId,
        card: CardId,
        n: u32,
        legal: Vec<ObjectId>,
    },
    /// Trip Up's "Target nonland permanent's owner puts it on their
    /// choice of the top or bottom of their library": `player`, the owner
    /// of `object`, chooses the end for `card`'s instruction (CR 608.2d),
    /// answered with `Answer::LibraryEnd`.
    TopOrBottom {
        player: PlayerId,
        card: CardId,
        object: ObjectId,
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
    /// "Reveal cards from the top of your library until you reveal a land
    /// card" (CR 701.20a), reaching hidden cards: `cards` is `player`'s
    /// library from the top, answered `Answer::Reveal` with what each
    /// hidden one revealed is, in order, up to and with the first the
    /// filter matches, or each of them if none does. A deck file's cards
    /// are all known, so only a replay is asked this.
    RevealUntil {
        player: PlayerId,
        cards: Vec<CardId>,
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
        /// The cards chosen are put onto the battlefield.
        enters: bool,
    },
    /// "For each card type, you may exile a card of that type from among
    /// them": choose any of `cards`, revealed and so known, each given a
    /// card type it has that no other chosen card is given (CR 205.2a),
    /// none too, answered `Answer::Choose`.
    ExileOnePerType {
        player: PlayerId,
        cards: Vec<CardId>,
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
    /// CR 701.25a: look at `cards`, the top of the library, and put any
    /// number into the graveyard and the rest on top in any order,
    /// answered with `Answer::Surveil`.
    Surveil {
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
        /// Where an instruction after puts what it finds.
        goes: lower::Goes,
        known: Vec<CardId>,
        hidden: usize,
    },
    /// CR 601.2h, 701.21a: sacrifice exactly `count` of `legal`, the
    /// permanents `player` controls that the cost names, to pay for
    /// `spell`, or as `spell`'s instruction says, as `why` says, answered
    /// `Answer::Sacrifice`.
    Sacrifice {
        player: PlayerId,
        spell: CardId,
        count: u32,
        legal: Vec<ObjectId>,
        why: Sacrificing,
    },
    /// CR 601.2h, 602.2b, 701.26a: tap of `legal`, the untapped
    /// permanents `player` controls that the cost names, as many as `need`
    /// says (exactly that many, or any number with that total power, CR
    /// 702.122a), to pay for `spell` or its ability, answered `Answer::Tap`.
    TapForCost {
        player: PlayerId,
        spell: CardId,
        need: lower::Tapping,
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
    /// followed. Asked only of a player with that much life. With
    /// `pays_for`, it is a "you may pay 2 life. If you do" (CR 118.12),
    /// and what follows happens only if `true` pays it.
    PayLifeOr {
        player: PlayerId,
        card: CardId,
        life: u32,
        /// Whether it is a ward's "counter it unless that player pays"
        /// (CR 702.21a), `card` the warded permanent's.
        ward: bool,
        pays_for: bool,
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
    /// CR 705.2: whether `player` wins the coin flip of `card`'s "flip a
    /// coin", answered `Answer::Flip`: chance's, which a replay takes
    /// from its log.
    FlipCoin {
        player: PlayerId,
        card: CardId,
    },
    /// CR 107.14: how many of their `max` energy counters `player` pays
    /// for `card`'s "you may pay any amount of {E}" as it resolves,
    /// answered `Answer::X`, 0 for none.
    PayEnergy {
        player: PlayerId,
        card: CardId,
        max: u32,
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
        /// Whether it is a ward's "counter it unless that player pays"
        /// (CR 702.21a), `card` the warded permanent's.
        ward: bool,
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
    /// answered `Answer::Color`; or, `entering`, the color `card` chooses
    /// as it enters (CR 614.12a), one its text allows.
    ChooseColor {
        player: PlayerId,
        card: CardId,
        entering: bool,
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

/// What mana a restricted mana ability made may pay for (CR 106.6): the
/// spells and abilities its restriction names, with the creature type its
/// source chose as it entered where it says "of the chosen type", kept
/// with the mana.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpendKey {
    only: m::SpendOnly,
    /// `None` where nothing it names is of the chosen type, or where none
    /// was chosen, which halts the game as the mana is made.
    chosen: Option<Subtype>,
}

impl SpendKey {
    /// Whether it may pay for a spell, or an ability of a source, with
    /// these characteristics, an ability activated from a permanent where
    /// `of_permanent` says so. A special action's cost is neither (CR
    /// 116.2).
    fn admits(&self, chars: &Chars, paying: Paying, of_permanent: bool) -> bool {
        let spend = match paying {
            Paying::Spell { .. } => self.only.spells(),
            Paying::Ability => self
                .only
                .abilities()
                .filter(|a| a.any_zone || of_permanent)
                .map(|a| &a.of),
            Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion => None,
        };
        match spend {
            None => false,
            Some(m::Spend::Any) => true,
            Some(m::Spend::AnyOf(ones)) => ones.iter().any(|one| {
                let of = match &one.of {
                    m::SpendOf::Type(t) => chars.is(*t),
                    m::SpendOf::NotType(t) => !chars.is(*t),
                    m::SpendOf::Supertype(t) => chars.supertypes.contains(t),
                    m::SpendOf::Subtype(t) => chars.subtypes.contains(t),
                };
                let chosen = match (one.of_chosen, &self.chosen) {
                    (false, _) => true,
                    (true, Some(t)) => chars.subtypes.contains(t),
                    (true, None) => false,
                };
                of && chosen && one.subtype.iter().all(|t| chars.subtypes.contains(t))
            }),
        }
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
    /// A two-faced card is cast by its front (CR 712.8).
    Cast(CardId),
    /// Play a modal double-faced card by its back face, a land (CR
    /// 712.9, 305.1).
    PlayBack(CardId),
    /// Cast a modal double-faced card by its back face (CR 712.8b), or
    /// an adventurer card as its Adventure (CR 716.3).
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
    /// An activated ability of a card in its owner's hand that functions
    /// only there, discarding the card as its cost, by its index (CR
    /// 113.6m, 602.2).
    ActivateFromHand(CardId, u16),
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
    /// Tap this untapped creature for a spell with convoke rather than
    /// pay this symbol of its total cost (CR 702.51a, 702.51c). Once one is,
    /// the cost is being paid, so no more mana abilities are activated
    /// (CR 601.2g–h).
    Convoke(ObjectId, Convoked),
    /// Stop casting: the spell returns where it was, and the mana abilities
    /// activated while casting it are reversed (CR 734.1–734.2).
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// CR 103.5: `true` takes a mulligan, `false` keeps.
    Mulligan(bool),
    /// CR 103.5b: this card's "any time you could mulligan" action, after
    /// which the player declares again.
    Powder(CardId),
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
    /// CR 601.2b, 702.194a: `true` pays the spell's teamwork.
    Teamwork(bool),
    /// CR 601.2b, 702.180b: the creature a spell's harmonize taps, `None`
    /// tapping none.
    Harmonize(Option<ObjectId>),
    /// CR 601.2b, 118.8b: `true` pays the optional additional cost its
    /// text lists: a blight, which a player who controls no creature can't
    /// choose (CR 701.68b), or a behold, which one with nothing of its
    /// quality can't (CR 701.4a).
    PayOptional(bool),
    /// CR 601.2b, 702.27a: `true` pays the spell's buyback.
    Buyback(bool),
    /// CR 601.2b: `true` pays the mana the spell's additional cost may be
    /// paid with instead.
    Instead(bool),
    /// CR 601.2d: the damage each target gets, in `Decision::Divide`'s
    /// order.
    Divide(Vec<u32>),
    /// CR 702.174a, 702.174k: the opponent the spell's gift is promised
    /// to, `None` not promising it.
    Gift(Option<PlayerId>),
    /// CR 107.3a: the X announced.
    X(u32),
    /// CR 705.2: whether the coin flip was won.
    Flip(bool),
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
    /// CR 701.25a: the cards put back on top, the first on top, and those
    /// put into the graveyard, in the order they go there.
    Surveil {
        top: Vec<CardId>,
        graveyard: Vec<CardId>,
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
    /// The creature chosen to blight (CR 701.68a).
    Blight(ObjectId),
    /// The end of their library an owner chose to put their permanent on
    /// (CR 608.2d).
    LibraryEnd(End),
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
    /// The player whose speed's own triggered ability triggered (CR
    /// 702.179d), waiting to be put on the stack. It has no source, so it
    /// is no `Pending`, and it is only ever the active player's.
    speed_pending: Option<PlayerId>,
    /// How many activated and triggered abilities have been put on the
    /// stack, each one's `seq`.
    abilities: u32,
    /// The one permanent each activated ability's cost sacrificed or
    /// tapped, by the ability's `seq`.
    cost_object: OrdMap<u32, CostObject>,
    /// Every delayed triggered ability created this game (CR 603.7a).
    delayed: Vector<Delayed>,
    /// The instructions of every ward trigger this game (CR 702.21a):
    /// "counter that spell or ability unless that player pays", the
    /// spell or ability in its one slot, the player its event's.
    wards: Vector<(Program, Target)>,
    /// Every reflexive triggered ability created this game (CR 603.12):
    /// its instructions, and the cards the instructions before it bound,
    /// which "cards discarded this way" reads.
    reflexive: Vector<(Program, OrdMap<Slot, Vec<CardId>>)>,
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
    /// The counters those permanents entered with, by whom, announced as
    /// they all have entered, so each sees the others' (CR 122.6, 603.6a).
    entering_counters: Vector<CountersEntered>,
    /// The combat this turn, from the declaration of attackers to the end
    /// of combat (CR 506, 511.3).
    combat: Option<Combat>,
    /// The "until end of turn" effects to end in cleanup (CR 514.2).
    until_end_of_turn: Vec<Timestamp>,
    /// The text each permanent had as one of its abilities gave it a
    /// quoted one until end of turn (`Effect::GrantsItself`): the ability
    /// is that text's, by its place there, so with other text it can't be
    /// read (CR 707.2, 613.1f).
    quoted_on: OrdMap<ObjectId, Printed>,
    /// "If any source you control would deal damage … this turn, it deals
    /// double that damage … instead": for each, the player whose sources
    /// it watches and the multiplier, ending in cleanup (CR 514.2).
    damage_multipliers: Vec<(PlayerId, u32)>,
    /// "Damage can't be prevented this turn": the prevention effects apply
    /// and prevent nothing (CR 615.12), until cleanup (CR 514.2).
    unpreventable: bool,
    /// No player gains life until cleanup (CR 119.7, 514.2).
    no_life_gain: bool,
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
    /// Fog's "Prevent all combat damage that would be dealt this turn",
    /// until cleanup (CR 514.2).
    combat_damage_prevented: bool,
    /// Each permanent kept from untapping in the next untap step of the
    /// player controlling it then, whoever controlled it as that was said
    /// (CR 502.3; Spore Cloud's ruling: such an effect doesn't track
    /// controllers).
    untap_skipped: Vec<ObjectId>,
    /// Pillar of Flame's "If a creature dealt damage this way would die
    /// this turn, exile it instead": as `exile_if_dies`, while the object
    /// is a creature.
    exile_if_creature_dies: Vec<ObjectId>,
    /// The objects the instruction dealing damage just followed dealt
    /// damage to, "a creature dealt damage this way", taken by the
    /// instruction the lowering puts right after it.
    damaged_this_way: Option<Vec<ObjectId>>,
    /// "It can't be blocked this turn": the attackers no block may
    /// include (CR 509.1b), until cleanup (CR 514.2).
    cant_be_blocked: Vec<ObjectId>,
    /// "It can't block this turn": creatures no block may include (CR
    /// 509.1b), until cleanup (CR 514.2).
    cant_block: Vec<ObjectId>,
    /// Cards an instruction put on the bottom of a library this turn.
    bottomed: u32,
    /// The permanents that left the battlefield this turn, as they last
    /// existed there (CR 608.2h), for void's "if a nonland permanent left
    /// the battlefield this turn".
    left_this_turn: Vector<Chars>,
    /// Those of them put into a graveyard, which died (CR 700.4), for
    /// morbid's "if a creature died this turn".
    died_this_turn: Vector<Chars>,
    /// The permanents that entered the battlefield this turn, each as it
    /// entered (CR 603.10), wherever it is now.
    arrived_this_turn: Vector<(ObjectId, Chars)>,
    /// Each permanent counters were put on this turn, on the battlefield
    /// or as it entered (CR 122.6), by the player who put them, its
    /// controller for those it entered with (CR 122.6a), with its
    /// characteristics then and the kinds put, for "if you put a counter
    /// on a creature this turn".
    counters_this_turn: Vector<(PlayerId, ObjectId, Chars, Vec<Counter>)>,
    /// The permanents declared as attackers this turn, in any of its
    /// combats (CR 508.1a), and no creature put onto the battlefield
    /// attacking, which never attacked (CR 508.4): "creatures that
    /// attacked this turn".
    attacked_this_turn: OrdSet<ObjectId>,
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
    /// instruction, and a card in a graveyard an instruction targeted or
    /// chose from among cards milled.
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
    /// Loyalty counters spells and abilities put on each permanent this
    /// turn, not a loyalty ability's cost (CR 606.4) nor those it entered
    /// with (CR 306.5b).
    loyalty_put: OrdMap<ObjectId, u32>,
    /// Cards discarded this turn by an instruction that chose none of
    /// them ("discards all cards with that name").
    discarded: u32,
    /// Each card discarded to a graveyard this turn, by the graveyard
    /// timestamp it got there: while it still has that one, it is the
    /// object discarded (CR 400.7), which mayhem asks for (CR 702.187b).
    discarded_to_graveyard: OrdMap<CardId, model::Timestamp>,
    /// The abilities limited to once each turn activated this turn, by
    /// their permanent and index (CR 602.5b).
    used: OrdSet<(ObjectId, u16)>,
    /// Each object's triggered abilities limited to once each turn that
    /// have triggered this turn.
    triggered_once: OrdSet<(ObjectId, TriggerOf)>,
    /// How many times each permanent's printed triggered and activated
    /// abilities have resolved this turn, by whether it is activated and
    /// the face and index it is printed at, a modal one's modes counted as
    /// one ability.
    resolved_this_turn: OrdMap<(ObjectId, Resolved), u32>,
    /// The spells on the stack that mana was spent on that makes them
    /// uncounterable (CR 106.6, Cavern of Souls). A card put on the stack
    /// is a new object (CR 400.7) and leaves it.
    spent_uncounterable: OrdSet<CardId>,
    /// Who cast each spell and the mana of each type spent to, at its
    /// card's last cast (CR 601.2a, 601.2h), which a trigger on its casting
    /// records. Convoke and delve pay "rather than pay that mana" (CR
    /// 702.51a, 702.66a), spending none. Its caster stays its caster,
    /// whoever controls it later (CR 601.2a).
    mana_spent: OrdMap<CardId, SpellWas>,
    /// The permanents a loyalty ability of was activated this turn (CR
    /// 606.3), each of its object (CR 400.7).
    loyal: OrdSet<ObjectId>,
    /// The exhaust and power-up abilities activated this game, each of its
    /// object (CR 702.177a, 702.193a), which a permanent that enters again
    /// is a new one of (CR 400.7).
    activated_once: OrdSet<(ObjectId, u16)>,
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
    /// player who may cast it from exile while it stays there (CR 716.3d).
    adventuring: OrdMap<CardId, PlayerId>,
    /// Each prepared permanent's copy of its prepare spell, in exile,
    /// with that permanent (CR 723.3a, 723.3c).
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
    /// A spell was cast for its warp cost this turn (CR 702.185c).
    warped_this_turn: bool,
    /// The permanent spell resolving into a permanent now, if it was cast
    /// for its warp cost, whose permanent warp's delayed trigger exiles
    /// (CR 702.185a). Cleared as it enters and as anything resolves, as
    /// `entering_x` is.
    entering_warped: Option<CardId>,
    /// Spells cast for their sneak cost, each with the player the creature
    /// returned to pay it was attacking: the permanent the spell becomes
    /// attacks them (CR 702.190b).
    sneaking: OrdMap<CardId, PlayerId>,
    /// The permanent spell resolving into a permanent now, if it was cast
    /// for its sneak cost, and whom it enters attacking (CR 702.190b).
    /// Cleared as it enters and as anything resolves.
    entering_sneaked: Option<(CardId, PlayerId)>,
    /// Permanents that were kicked spells, as their abilities can read
    /// (CR 400.7d, 702.33d).
    kicked: OrdSet<CardId>,
    /// The permanent spell resolving into a permanent now and the X it was
    /// cast with, for "enters with X counters" (CR 107.3m); `None` inside
    /// for one cast with no X recorded. Cleared as anything resolves.
    entering_x: Option<(CardId, Option<u32>)>,
    /// Permanents that were permanent spells, and the X each was cast
    /// with, which its own enters trigger reads (CR 107.3m); `None`
    /// inside for one cast with no X recorded.
    spell_x: OrdMap<CardId, Option<u32>>,
    /// Permanents that were permanent spells, who cast each and the mana
    /// of each type spent to (CR 601.2h), which "if you cast it" and "if
    /// {W}{W} was spent to cast it" read of it. A permanent that wasn't a
    /// spell no one cast, and isn't here.
    spell_mana: OrdMap<CardId, SpellWas>,
    /// Spells on the stack whose buyback was paid (CR 702.27a), which go
    /// to their owner's hand as they resolve.
    bought_back: OrdSet<CardId>,
    /// Spells on the stack whose additional cost was paid with the mana
    /// it offers instead (CR 601.2b, 601.2f).
    paid_instead: OrdSet<CardId>,
    /// The creature chosen for each spell on the stack cast for its
    /// harmonize cost that taps one (CR 702.180b), which reduces its
    /// total cost by its power and is tapped as that cost is paid.
    harmonized: OrdMap<CardId, ObjectId>,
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
    /// The combat damage each commander has dealt each player this game
    /// (CR 903.10a), by the commander's card: partners count apart (CR
    /// 702.124d), and a commander keeps its count through every zone.
    commander_damage: OrdMap<(PlayerId, CardId), u32>,
    /// The game as it was before the spell being cast was proposed, to
    /// return to if the cast is cancelled (CR 734.1).
    before_cast: Option<Box<Game>>,
    turn: u32,
    active: PlayerId,
    step: Step,
    /// What is still to come in this turn and the turns after it.
    turns: plan::Turns,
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

/// Why a player can't concede now (`Game::concede`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unconceded {
    /// They have left the game already.
    Left,
    /// Someone is making a choice other than whether to pass priority.
    NotAtPriority,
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
                graveyard: graveyard::Graveyard::default(),
                pool: ManaPool::default(),
                held: BTreeMap::new(),
                kept_mana: ManaPool::default(),
                lands_played: 0,
                drew_from_empty: false,
                turn_began: None,
                last_turn: None,
                lost_life: false,
                poison: 0,
                energy: 0,
                energy_gotten: 0,
                gained_life: 0,
                card_left_graveyard: false,
                citys_blessing: false,
                speed: None,
                speed_triggered: None,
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
            speed_pending: None,
            abilities: 0,
            last_resolved: None,
            fizzled: Vector::new(),
            unstunned: Vector::new(),
            exerted: Vector::new(),
            entering: None,
            entering_counters: Vector::new(),
            combat: None,
            until_end_of_turn: Vec::new(),
            quoted_on: OrdMap::new(),
            damage_multipliers: Vec::new(),
            unpreventable: false,
            no_life_gain: false,
            cant_cast: OrdSet::new(),
            shields: Vec::new(),
            next_shields: Vec::new(),
            prevented: Vector::new(),
            exile_if_dies: Vec::new(),
            combat_damage_prevented: false,
            untap_skipped: Vec::new(),
            exile_if_creature_dies: Vec::new(),
            damaged_this_way: None,
            cant_be_blocked: Vec::new(),
            cant_block: Vec::new(),
            delayed: Vector::new(),
            wards: Vector::new(),
            reflexive: Vector::new(),
            countered: Vector::new(),
            last_known: OrdMap::new(),
            cost_object: OrdMap::new(),
            bottomed: 0,
            left_this_turn: Vector::new(),
            died_this_turn: Vector::new(),
            arrived_this_turn: Vector::new(),
            counters_this_turn: Vector::new(),
            attacked_this_turn: OrdSet::new(),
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
            loyalty_put: OrdMap::new(),
            discarded: 0,
            discarded_to_graveyard: OrdMap::new(),
            used: OrdSet::new(),
            triggered_once: OrdSet::new(),
            resolved_this_turn: OrdMap::new(),
            spent_uncounterable: OrdSet::new(),
            mana_spent: OrdMap::new(),
            loyal: OrdSet::new(),
            activated_once: OrdSet::new(),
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
            warped_this_turn: false,
            entering_warped: None,
            sneaking: OrdMap::new(),
            entering_sneaked: None,
            bought_back: OrdSet::new(),
            paid_instead: OrdSet::new(),
            harmonized: OrdMap::new(),
            divided: OrdMap::new(),
            replaced: Vector::new(),
            kicked: OrdSet::new(),
            entering_x: None,
            spell_x: OrdMap::new(),
            spell_mana: OrdMap::new(),
            madness: OrdSet::new(),
            cast_resolving: None,
            cast_then: None,
            command,
            commander_casts: OrdMap::new(),
            commanders_moved: Vector::new(),
            commander_damage: OrdMap::new(),
            before_cast: None,
            turn: 0,
            active: PlayerId(0),
            step: Step::Untap,
            turns: plan::Turns::new(PlayerId(0)),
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
    /// The cards in `p`'s hand whose "any time you could mulligan" action
    /// they may take now (CR 103.5b).
    fn powders(&self, p: PlayerId) -> Vec<CardId> {
        self.player(p)
            .hand
            .iter()
            .copied()
            .filter(|c| {
                self.known(*c)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|r| r.powder)
            })
            .collect()
    }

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
        // CR 119.7: a gain does nothing, and nothing replaces it.
        if n == 0 || self.no_life_gain {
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
        // CR 119.9: "whenever [a player] gains life" is whenever a source
        // causes them to, so each call, one source's gain, is an event.
        self.trigger_on(Event::GainedLife {
            player: q,
            amount: n + more,
        });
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
    /// Whether this turn has a declare attackers step now or still to come
    /// (CR 500.8: an additional combat phase has one).
    pub fn attackers_to_come(&self) -> bool {
        self.step == Step::DeclareAttackers
            || self.turns.to_come().any(|s| s == Step::DeclareAttackers)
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
    /// Of the cards a pending "from among them" choice offers, those its
    /// filter matches, which a replay reads where a log never says which
    /// was chosen. `None` with no such choice pending; refused for a card
    /// hidden or one the filter can't read.
    pub fn matching_offered(&self) -> Option<Result<Vec<CardId>, Unrunnable>> {
        let Waiting::ChooseMatching {
            cards,
            filter,
            enters,
            ..
        } = &self.waiting
        else {
            return None;
        };
        let mut matching = Vec::new();
        for c in cards {
            let Some(known) = self.known(*c) else {
                return Some(Err(Unrunnable::new(
                    "a hidden card offered among cards to choose",
                    "offers a hidden card, which may match",
                )));
            };
            match known.found_by(filter, *enters) {
                Ok(true) => matching.push(*c),
                Ok(false) => {}
                Err(refusal) => return Some(Err(refusal)),
            }
        }
        Some(Ok(matching))
    }

    /// What the card is now: the copiable values a copy effect gave its
    /// permanent, or else the face of the card that is up (CR 707.2,
    /// 712.6).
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
    /// 709.3, 712.8b, 712.9) or transforms. A card with one face has
    /// only its front.
    fn turn_up(&mut self, c: CardId, side: Side) {
        if let Face::Two(_, up) = &mut self.cards[c.0 as usize].face {
            *up = Up::Face(side);
        }
    }
    /// A two-faced card leaving the stack or the battlefield has its
    /// card's characteristics again (CR 709.4, 712.6a, 716.4).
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
    /// Whether the cards in `p`'s graveyard the filter matches are as many
    /// as `count` says, asked by `card`'s ability: every card, hidden or
    /// not, when the filter asks nothing. A hidden card, or one whose type
    /// line the engine can't read, may or may not match, so the answer is
    /// read only when it is the same either way; otherwise the game is
    /// refused, and the answer never acted on.
    pub(crate) fn graveyard_holds(
        &self,
        p: PlayerId,
        filter: &lower::CardFilter,
        count: crate::model::Count,
        card: &str,
    ) -> bool {
        let graveyard = &self.player(p).graveyard;
        if *filter == lower::CardFilter(vec![Filter::default()]) {
            return count.holds(graveyard.len() as u32);
        }
        let hidden = graveyard
            .iter()
            .filter(|c| self.known(**c).is_none())
            .count() as u32;
        let unread = graveyard
            .iter()
            .filter(|c| self.known(**c).is_some_and(|k| k.printed.is_none()))
            .count() as u32;
        let matching = graveyard
            .iter()
            .filter(|c| {
                self.known(**c)
                    .and_then(|k| k.printed.as_ref())
                    .is_some_and(|ch| filter.matches(ch))
            })
            .count() as u32;
        // A count's answer only turns once as the number grows, so if it is
        // the same with none of the unknown cards matching and all of them,
        // it is the same whatever they are.
        let low = count.holds(matching);
        if low == count.holds(matching + hidden + unread) {
            return low;
        }
        // The replay names a hidden card by the node `Amount`'s count of
        // them refuses with, and tries another way past it.
        if hidden > 0 {
            self.unread(graveyard.iter().copied(), card, "Amount::CardsInGraveyards");
        } else {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: card.to_string(),
                    refusal: Unrunnable::new(
                        "cards in a graveyard of a type line the engine can't read",
                        "counts the cards in a graveyard by what they are, and one of them \
                         has a type line the engine can't read",
                    ),
                });
        }
        // zero: the game is refused, so this answer is never acted on.
        false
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
    /// The cards in exile `p` may play for as long as each permission
    /// lasts: this turn, until the end of their next turn, while it stays
    /// exiled, or while they control the permanent that gave it (CR
    /// 611.2a, 611.2b, 514.2). One that left exile is no longer one (CR
    /// 400.7).
    pub fn may_play(&self, p: PlayerId) -> impl Iterator<Item = CardId> + '_ {
        self.may_play
            .iter()
            .filter(move |(c, m)| {
                m.player == p
                    && self.exile.contains(c)
                    && !(m.warped && m.given == self.turn)
                    && (m.until != lower::ExiledFor::WhileYouControlSource
                        || m.source.is_some_and(|o| {
                            self.permanents
                                .get(&o)
                                .is_some_and(|perm| perm.controlled_by == p)
                        }))
            })
            .map(|(c, _)| *c)
    }

    /// The cards whose warp's delayed trigger is on the stack, waiting to
    /// exile the permanent its spell became (CR 702.185a).
    pub fn warp_exiling(&self) -> impl Iterator<Item = CardId> + '_ {
        self.stack.iter().filter_map(|o| match o {
            StackObject::Trigger {
                source,
                ability: TriggerOf::Delayed(k),
                ..
            } if self.delayed[*k as usize].program.effects == [Effect::ExileWarped] => {
                Some(*source)
            }
            _ => None,
        })
    }

    /// Whether the card is a warped card in exile (CR 702.185b).
    pub fn is_warped(&self, c: CardId) -> bool {
        self.exile.contains(&c) && self.may_play.get(&c).is_some_and(|m| m.warped)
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
    /// The instruction a cursor is at, as lowered.
    fn instruction_at(&self, at: &Resuming) -> Option<&Effect> {
        let (k, outer) = at.next.split_last()?;
        let mut list: &[Effect] = &self.program(at.what).effects;
        for j in outer {
            list = list.get(*j)?.inner()?;
        }
        list.get(*k)
    }
    /// What the "may" waiting would have its player do, as lowered.
    pub fn waiting_may(&self) -> Option<&[Effect]> {
        let Waiting::May { at, .. } = &self.waiting else {
            return None;
        };
        match self.instruction_at(at)? {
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
    /// resolved (CR 716.3d).
    pub fn adventuring(&self, p: PlayerId) -> impl Iterator<Item = CardId> + '_ {
        self.adventuring
            .iter()
            .filter(move |(c, q)| **q == p && self.exile.contains(c))
            .map(|(c, _)| *c)
    }
    /// The copies of prepare spells in exile `p` may cast: each of a
    /// prepared permanent `p` controls (CR 723.3c).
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
                Effect::Draw { .. } | Effect::EachDraws { .. } => true,
                Effect::Delayed { effects, .. }
                | Effect::May(_, effects)
                | Effect::MayPayX { then: effects, .. }
                | Effect::MayPayMana { then: effects, .. }
                | Effect::MayPayLife { then: effects, .. }
                | Effect::IfCard { then: effects, .. }
                | Effect::IfChosen { then: effects, .. }
                | Effect::IfDeclined { then: effects }
                | Effect::IfTarget { then: effects, .. }
                | Effect::IfTriggering { then: effects, .. }
                | Effect::IfThisTurn { then: effects, .. }
                | Effect::IfNthResolution { then: effects, .. }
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
                ability,
                x,
                mode,
                ..
            }) => Instructions::Activated(*source, *ability, *x, *mode),
            Some(StackObject::Trigger {
                source, ability, ..
            }) => Instructions::Triggered(*source, *ability),
            _ => return true,
        };
        let effects = &self.program(what).effects;
        effects.is_empty() || draws(effects)
    }
    /// Whether the top of the stack is a triggered ability that puts a
    /// card its controller chooses from their hand onto the battlefield
    /// attacking as it resolves (CR 508.4: Kinscaer Sentry's).
    pub fn top_puts_from_hand_attacking(&self) -> bool {
        fn puts(effects: &[Effect]) -> bool {
            effects.iter().any(|e| {
                matches!(
                    e,
                    Effect::PutFromHand {
                        attacking: true,
                        ..
                    }
                ) || e.inner().is_some_and(puts)
            })
        }
        match self.stack.back() {
            Some(StackObject::Trigger {
                source, ability, ..
            }) => puts(
                &self
                    .program(Instructions::Triggered(*source, *ability))
                    .effects,
            ),
            _ => false,
        }
    }
    /// What an Aura or Equipment on the battlefield is attached to.
    pub fn attached_to(&self, id: ObjectId) -> Option<ObjectId> {
        self.battlefield.objects.get(&id)?.attached_to
    }

    pub fn permanents(&self) -> &OrdMap<ObjectId, Permanent> {
        &self.permanents
    }
    /// Whether the permanent is a token (CR 111.1).
    pub fn is_token(&self, id: ObjectId) -> bool {
        self.battlefield.objects.get(&id).is_some_and(|o| o.token)
    }
    /// Whether the card is a face-down spell on the stack (CR 708.4).
    pub fn face_down_on_stack(&self, c: CardId) -> bool {
        self.stack
            .iter()
            .any(|o| matches!(o, StackObject::Spell { card, via: Via::FaceDown, .. } if *card == c))
    }

    /// The combat damage `commander` has dealt `to` this game (CR
    /// 903.10a).
    pub fn commander_damage(&self, to: PlayerId, commander: CardId) -> u32 {
        let dealt = self.commander_damage.get(&(to, commander)).copied();
        // zero: no combat damage from it yet is none, the count CR 903.10a starts from.
        dealt.unwrap_or(0)
    }

    /// The cards of `owner`'s commanders (CR 903.3).
    pub fn commanders_of(&self, owner: PlayerId) -> Vec<CardId> {
        (0..self.cards.len() as u32)
            .map(CardId)
            .filter(|c| {
                let entry = &self.cards[c.0 as usize];
                entry.commander && entry.owner == owner
            })
            .collect()
    }

    /// The players still in the game other than `p`, each `p`'s opponent
    /// (CR 806.1, 800.4a).
    pub(crate) fn opponents_in_game(&self, p: PlayerId) -> Vec<PlayerId> {
        (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| *q != p && !self.player(*q).left)
            .collect()
    }

    /// CR 104.3a: `p` concedes, and leaves the game at once (CR 800.4a).
    /// Only while someone has priority: a concession in the middle of a
    /// choice would leave the choice to another player (CR 800.4g–h),
    /// which no log has needed. With priority theirs, it passes to the
    /// next player still in the game (CR 800.4a); with one player left,
    /// they win (CR 104.2a).
    pub fn concede(&mut self, p: PlayerId) -> Result<(), Unconceded> {
        if self.player(p).left {
            return Err(Unconceded::Left);
        }
        let Waiting::Priority { player, passes } = self.waiting else {
            return Err(Unconceded::NotAtPriority);
        };
        self.leave(p);
        let remaining: Vec<PlayerId> = (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| !self.player(*q).left)
            .collect();
        match remaining.as_slice() {
            [] => self.waiting = Waiting::Over(Outcome::Draw),
            [winner] => self.waiting = Waiting::Over(Outcome::Won(*winner)),
            _ if player == p => {
                let next = self.next_in_game(p);
                self.give_priority(next, passes);
            }
            _ => {}
        }
        Ok(())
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

    /// Which ability an activation activates, and the text it is
    /// printed on: its source's own, or one another permanent grants it
    /// (CR 613.1f). `None` for an ability its source doesn't have.
    fn activated_of(&self, a: &Activation) -> Option<ActivatedOf> {
        let card = self.permanents.get(&a.source)?.card;
        match a.ability {
            Ability::Unread(n) => {
                self.known(card)?;
                Some(ActivatedOf::Printed(self.printed_up(card), n))
            }
            Ability::Granted { from, n } => {
                let by = self.permanents.get(&from)?.card;
                self.known(by)?;
                Some(ActivatedOf::Granted(by, self.printed_up(by), n))
            }
            _ => None,
        }
    }

    /// The activated ability an activation activates, of those the engine
    /// runs: none for one it doesn't.
    fn activation_def(&self, a: &Activation) -> Option<&Activated> {
        let card = self.permanents.get(&a.source)?.card;
        self.activated_def(card, self.activated_of(a)?)
    }

    /// An activated ability the engine runs, of `source`'s card: its own
    /// or one granted it. `None` for cycling, embalm and eternalize, an
    /// ability that functions from a graveyard or a hand and one it can't
    /// run.
    pub(super) fn activated_def(&self, source: CardId, of: ActivatedOf) -> Option<&Activated> {
        match of {
            ActivatedOf::Printed(side, n) => self
                .printed(source, side)
                .runs
                .as_ref()
                .ok()?
                .activated
                .get(&n)?
                .as_ref()
                .ok(),
            ActivatedOf::Granted(by, side, n) => self
                .printed(by, side)
                .runs
                .as_ref()
                .ok()?
                .granted_activated
                .get(&n),
        }
    }

    /// Whether `of` is one of `source`'s printed abilities activated other
    /// than from the battlefield: cycling, embalm or eternalize, or one
    /// that functions from a graveyard or a hand (CR 113.6m).
    pub(super) fn card_ability_elsewhere(&self, source: CardId, of: ActivatedOf) -> bool {
        let Some((side, n)) = of.printed() else {
            return false;
        };
        let runs = self.face_runs(source, side);
        runs.cycling.as_ref().is_some_and(|(k, _)| *k == n)
            || runs.graveyard_copy.as_ref().is_some_and(|(k, _)| *k == n)
            || runs.graveyard_abilities.contains_key(&n)
            || runs.hand_abilities.contains_key(&n)
    }

    /// Whether a known card's statics grant an activated ability other
    /// than a mana ability (`Runnable::granted_activated`): its station
    /// rows' and max speed's, which it grants itself, among them.
    pub fn grants_activated(&self, c: CardId) -> bool {
        self.known(c)
            .and_then(|k| k.runs.as_ref().ok())
            .is_some_and(|r| !r.granted_activated.is_empty())
    }

    /// Whether the activation's cost discards its activator's hand (Bomat
    /// Courier's "Discard your hand").
    pub fn discards_hand(&self, a: &Activation) -> bool {
        self.activation_def(a).is_some_and(|d| d.cost.discard_hand)
    }

    /// Whether the activation's effect is to untap its one target, and
    /// nothing else: Quirion Ranger's "Untap target creature."
    pub fn only_untaps_its_target(&self, a: &Activation) -> bool {
        self.activation_def(a).is_some_and(|d| {
            d.program.targets.len() == 1
                && matches!(
                    d.program.effects.as_slice(),
                    [Effect::Untap(lower::On::One(Obj::Target(0)))]
                )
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
                ability,
                x,
                mode,
                object,
                ..
            } => (
                Instructions::Activated(*source, *ability, *x, *mode),
                (*object)?,
            ),
            StackObject::Trigger {
                source,
                ability,
                object,
                ..
            } => (Instructions::Triggered(*source, *ability), (*object)?),
            // Speed's ability has no source (CR 702.179d).
            StackObject::Spell { .. } | StackObject::Speed { .. } => return None,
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

    /// The printed loyalty costs of the loyalty abilities of a card of
    /// this text, those the engine refuses to run included (CR 606.2,
    /// 606.4).
    pub fn loyalty_costs(text: &CardText) -> Vec<lower::LoyaltyCost> {
        match &known(text.clone()).runs {
            Ok(runs) => runs.loyalty_costs.values().copied().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// The loyalty cost of the ability an activation activates, if it is
    /// a loyalty ability (CR 606.2, 606.4).
    pub fn loyalty_cost(&self, a: &Activation) -> Option<lower::LoyaltyCost> {
        self.activation_def(a)?.cost.loyalty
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

    /// How many loyalty counters spells and abilities have put on
    /// permanent `o` this turn: not a loyalty ability's cost (CR 606.4)
    /// nor the loyalty it entered with (CR 306.5b).
    pub fn loyalty_put(&self, o: ObjectId) -> u32 {
        // zero: an entry is made as the first counter is put.
        self.loyalty_put.get(&o).copied().unwrap_or(0)
    }

    /// `loyalty_put` for every permanent: those with none put this turn
    /// have no entry.
    pub fn loyalty_put_all(&self) -> BTreeMap<ObjectId, u32> {
        self.loyalty_put.iter().map(|(o, n)| (*o, *n)).collect()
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
        self.battlefield
            .objects
            .get(&id)
            .is_some_and(|o| c.holds(&o.counters))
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

    /// How many counters of the kind are on the permanent, or were as it
    /// last existed (CR 122.1, 608.2h): `None` when the game has no record
    /// of it either way, where `counters_on` reads 0.
    pub fn counters_of(&self, id: ObjectId, kind: &Counter) -> Option<u32> {
        self.battlefield
            .objects
            .get(&id)
            .map(|o| &o.counters)
            .or_else(|| self.last_known.get(&id).map(|l| &l.counters))
            .map(|c| c.get(kind).copied().unwrap_or(0)) // zero: a record without the kind has none of it
    }

    /// How many counters of every kind are on the permanent, or were as
    /// it last existed (CR 122.1, 608.2h): `None` when the game has no
    /// record of it either way.
    pub fn all_counters_on(&self, id: ObjectId) -> Option<u32> {
        self.battlefield
            .objects
            .get(&id)
            .map(|o| &o.counters)
            .or_else(|| self.last_known.get(&id).map(|l| &l.counters))
            .map(|c| c.values().sum())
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

    /// CR 701.17a, 701.17b: `q` puts the top `n` cards of their library
    /// into their graveyard, as many as possible.
    fn mill(&mut self, q: PlayerId, n: usize) -> Vec<CardId> {
        let cards: Vec<CardId> = self.player(q).library.iter().take(n).copied().collect();
        for &c in &cards {
            self.players[q.0 as usize].library.keep(|x| *x != c);
            // CR 400.3: its owner's graveyard.
            let owner = self.owner(c);
            self.put_into_graveyard(owner, c, Left::Library);
            self.milled.push_back(c);
            self.milled_now.push_back(c);
        }
        cards
    }

    /// Cards that left `owner`'s graveyard together, announced as they
    /// leave (CR 603.2c, 603.10a), returned for wherever they go. A token
    /// among them, there until state-based actions are checked, is no card
    /// (CR 108.2b), nor is a copy of one (CR 109.1).
    fn left_graveyard(&mut self, owner: PlayerId, left: graveyard::LeftGraveyard) -> Vec<CardId> {
        let cards = left.into_announced();
        self.announce_left(owner, &cards);
        cards
    }

    fn announce_left(&mut self, player: PlayerId, cards: &[CardId]) {
        let cards: Vec<CardId> = cards
            .iter()
            .copied()
            .filter(|c| self.cards[c.0 as usize].made == Made::Card)
            .collect();
        if !cards.is_empty() {
            self.players[player.0 as usize].card_left_graveyard = true;
            self.trigger_on(Event::LeftGraveyard { player, cards });
        }
    }

    /// Replenish's cards, put onto the battlefield together but taken out
    /// of their graveyards one at a time as each enters: announced here,
    /// one event for each owner's graveyard, before any has entered (CR
    /// 603.2c, 603.10a). Each is taken out later as `announced_before`.
    fn left_graveyard_together(&mut self, cards: &[CardId]) {
        let mut by_owner: BTreeMap<PlayerId, Vec<CardId>> = BTreeMap::new();
        for c in cards {
            by_owner.entry(self.owner(*c)).or_default().push(*c);
        }
        for (player, cards) in by_owner {
            self.announce_left(player, &cards);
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
            let t = Pending {
                source: card,
                object: None,
                ability: TriggerOf::Printed(printed, n),
                controller: owner,
                triggering: None,
                amount: None,
                player: None,
                ordered: false,
                exiled: None,
            };
            if self.keeps_once_each_turn(&t) {
                self.pending.push_back(t);
            }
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
        state.life = self
            .players
            .iter()
            .enumerate()
            .map(|(q, p)| (PlayerId(q as u8), i64::from(p.life)))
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
        state.max_speed = self
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.speed == Some(4))
            .map(|(q, _)| PlayerId(q as u8))
            .collect();
        state.gained_life_this_turn = self
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.gained_life > 0)
            .map(|(q, _)| PlayerId(q as u8))
            .collect();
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
        self.read_this_turn(&mut state);
        state
    }

    /// Reads, for each static in `state` whose condition is what happened
    /// this turn, whether it holds for each player, of each object that
    /// may have it: the layers say which object has it and who controls
    /// that (a static granting a static gives it to another, CR 613.1f),
    /// and "another creature" is read of that object.
    pub(super) fn read_this_turn(&self, state: &mut State) {
        let mut read = OrdMap::new();
        if !state
            .statics
            .values()
            .any(|s| matches!(s.condition, Some(model::Condition::ThisTurn(_))))
        {
            state.this_turn = read;
            return;
        }
        let objects: Vec<ObjectId> = state
            .objects
            .keys()
            .chain(state.graveyard_sources.keys())
            .copied()
            .collect();
        for (s, ability) in state.statics.iter() {
            let Some(model::Condition::ThisTurn(t)) = &ability.condition else {
                continue;
            };
            for o in &objects {
                let players = (0..self.players.len())
                    .map(|q| PlayerId(q as u8))
                    .filter(|p| self.happened_this_turn(t, *p, Some(*o)))
                    .collect();
                read.insert((*s, *o), players);
            }
        }
        state.this_turn = read;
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
    /// 712.8c, 716.3a), a card with one face's only one.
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

/// The zone a card exiled "until" an event returns to (CR 610.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExiledFrom {
    Battlefield,
    Hand,
}

fn unlowered(r: Refusal) -> Unrunnable {
    let (node, whose) = match &r {
        Refusal::TypeLine(_) => ("type line".to_string(), Whose::Engine),
        Refusal::Unparsed { .. } => ("Insight breaks".to_string(), Whose::Insight),
        Refusal::Unlowered { node, .. } => (node.clone(), Whose::Engine),
    };
    Unrunnable {
        whose,
        ..Unrunnable::new(node, r.to_string())
    }
}

/// Partner, which works before the game (CR 702.124a), and companion,
/// which works outside it (CR 702.139a): its condition is the deck's, and
/// the game's part is the special action putting it into a hand (CR
/// 116.2g). The keywords the engine runs are the layers'
/// (`model::Keyword`).
/// "exile all the cards from your hand, then draw that many cards": the
/// only instructions a mulligan-time action runs (CR 103.5b).
fn exiles_hand_draws_that_many(effects: &[i::Effect]) -> bool {
    matches!(effects, [i::Effect::Exile(o), i::Effect::Draw { who: i::Player::You, n: i::Amount::ThatMany }]
    if o.quant == i::Quant::All
        && o.filter == i::Filter {
            kind: Some(i::Noun::Card),
            posts: vec![i::Post::In(i::Zone::Hand(i::Player::You))],
            ..i::Filter::default()
        })
}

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
/// transformed from a graveyard (CR 702.146a, 712.8a), splice, which
/// works only from a hand as a spell of its quality is cast (CR 702.47a),
/// and flashback whose cost the engine can't pay (CR 702.34a).
fn hand_keyword(k: &i::Keyword) -> bool {
    let name = k.name.to_lowercase();
    name.ends_with("cycling")
        || matches!(
            name.as_str(),
            "transmute" | "flashback" | "unearth" | "scavenge" | "plot" | "disturb" | "splice"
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
        granted_triggered: BTreeMap::new(),
        granted_activated: BTreeMap::new(),
        activated: BTreeMap::new(),
        enters: BTreeMap::new(),
        triggered: BTreeMap::new(),
        spell: None,
        flash: false,
        uncounterable: false,
        opening: None,
        powder: false,
        for_you: BTreeMap::new(),
        cycling: None,
        graveyard_copy: None,
        graveyard_abilities: BTreeMap::new(),
        hand_abilities: BTreeMap::new(),
        loyalty_costs: BTreeMap::new(),
        suspend: None,
        plot: None,
        cost_changes: BTreeMap::new(),
        cost_floors: BTreeMap::new(),
        own_cost_changes: BTreeMap::new(),
        attack_rules: BTreeMap::new(),
        combat_rules: BTreeMap::new(),
        more_counters: BTreeMap::new(),
        doubles_tokens: BTreeSet::new(),
        damage_replacements: BTreeMap::new(),
        evasions: BTreeMap::new(),
        blocks_only: BTreeMap::new(),
        must_attack: BTreeSet::new(),
        doesnt_untap: BTreeSet::new(),
        bans_named: BTreeSet::new(),
        taps_entering: BTreeMap::new(),
        exerts: BTreeSet::new(),
        alternatives: BTreeMap::new(),
        from_graveyard: BTreeMap::new(),
        overload: None,
        named_alternatives: BTreeSet::new(),
        optional: None,
        entwine: None,
        upgraded_by: None,
        buyback: None,
        gift: false,
        convoke: false,
        ascend: None,
        start_your_engines: None,
        additional: None,
        enchant: None,
        mana_triggers: BTreeMap::new(),
        once_each_turn: BTreeSet::new(),
        extra_lands: BTreeMap::new(),
        graveyard_casts: BTreeMap::new(),
        grants_escape: BTreeMap::new(),
        graveyard_locks: BTreeMap::new(),
        lockouts: BTreeMap::new(),
        dormant: Vec::new(),
        lowered,
    };
    // The paragraph a spell's last was, when it was its only one, and the
    // face's line it was read from, so that an "instead" said in a
    // paragraph of its own (void's) reads the instruction it replaces, and
    // a paragraph naming its targets (infusion's) names them.
    let mut paragraph: Option<(&[i::Objects], Vec<i::Effect>, usize)> = None;
    // Every paragraph of a spell's instructions, and an overload's cost by
    // its index, for the text overload changes (CR 702.96a).
    let mut paragraphs: Vec<(&[i::Objects], &[i::Effect])> = Vec::new();
    let mut overload: Option<(u16, lower::Alternative)> = None;
    // The modal paragraph and entwine's cost, for the choice of every
    // mode it allows (CR 702.42a).
    let mut modal: Option<(&[i::Objects], &[i::Effect])> = None;
    let mut entwine: Option<ManaCost> = None;
    // The quoted triggered abilities its abilities grant it that can't
    // run, refused as the ability granting one is (below).
    let mut quoted_refused: Vec<(lower::Quoted, Unrunnable)> = Vec::new();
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
                        Ok(def) => match def.limits.elsewhere {
                            Some(lower::Elsewhere::Graveyard(_)) => {
                                runs.graveyard_abilities.insert(n, def);
                            }
                            Some(lower::Elsewhere::Hand) => {
                                runs.hand_abilities.insert(n, def);
                            }
                            None => {
                                runs.activated.insert(n, Ok(def));
                            }
                        },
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
                if let Ok(cost) = lower::loyalty_cost(change) {
                    runs.loyalty_costs.insert(n, cost);
                }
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
            // entered; CR 702.177a: "Exhaust — [Cost]: [Effect]" is that
            // ability, activated only once.
            i::Ability::KeywordOn {
                keyword: keyword @ (i::Prefix::PowerUp | i::Prefix::Exhaust),
                ability,
            } if matches!(&**ability, i::Ability::Activated { .. })
                && m::mana_ability(ability, &[]).is_none() =>
            {
                let (power_up, name) = match keyword {
                    i::Prefix::PowerUp => (true, "power-up"),
                    _ => (false, "exhaust"),
                };
                let i::Ability::Activated {
                    cost,
                    effect,
                    limits,
                } = &**ability
                else {
                    unreachable!("matched above")
                };
                let def = lower::activated(bind, cost, effect, limits)
                    .and_then(|def| match def.limits.elsewhere {
                        Some(lower::Elsewhere::Graveyard(_)) => {
                            Err(format!("a {name} ability from a graveyard"))
                        }
                        Some(lower::Elsewhere::Hand) => {
                            Err(format!("a {name} ability from a hand"))
                        }
                        None => Ok(def),
                    })
                    .map(|mut def| {
                        def.limits.only_once = true;
                        def.limits.power_up = power_up;
                        def
                    })
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its {name} ability: {node}"),
                        )
                    });
                if let Err(r) = &def {
                    runs.dormant
                        .push(format!("an activated ability: {}", r.node));
                }
                runs.activated.insert(n, def);
            }
            // A mana ability activated only once is no mana ability the
            // engine runs yet (CR 702.177a, 702.193a), and a mana ability
            // it can't run refuses the card.
            i::Ability::KeywordOn {
                keyword: keyword @ (i::Prefix::PowerUp | i::Prefix::Exhaust),
                ability,
            } if m::mana_ability(ability, &[]).is_some() => {
                let name = match keyword {
                    i::Prefix::PowerUp => "power-up",
                    _ => "exhaust",
                };
                return Err(Unrunnable::new(
                    format!("an {name} mana ability"),
                    format!("the game can't run its {name} mana ability, activated only once"),
                ));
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
                    } else if let Some(t) = lower::job_select(k)
                        .or_else(|| lower::mobilize(k))
                        .or_else(|| lower::firebending(k))
                    {
                        let t = t.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        runs.triggered.insert(n, t);
                    } else if let Some(alt) = lower::overload(k) {
                        // One the engine can't pay for is carried and
                        // never offered: the card is still cast for its
                        // mana cost.
                        match alt {
                            Ok(_) if overload.is_some() => {
                                runs.dormant.push("a second overload".into())
                            }
                            Ok(alt) => overload = Some((n, alt)),
                            Err(node) => runs.dormant.push(format!("overload: {node}")),
                        }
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
                    } else if let Some(alt) = lower::beam_me_up(k) {
                        // One the engine can't pay refuses its card, never
                        // carried: no card ran carrying it before.
                        let alt = alt.map_err(|node| {
                            Unrunnable::new(
                                format!("beam me up: {node}"),
                                format!("the game can't run its beam me up: {node}"),
                            )
                        })?;
                        runs.alternatives.insert(n, alt);
                    } else if let Some(alt) = lower::mayhem(k) {
                        // As beam me up: refused, never carried, when the
                        // engine can't pay it.
                        let alt = alt.map_err(|node| {
                            Unrunnable::new(
                                format!("mayhem: {node}"),
                                format!("the game can't run its mayhem: {node}"),
                            )
                        })?;
                        runs.alternatives.insert(n, alt);
                    } else if let Some(alt) = lower::harmonize(k) {
                        // As beam me up. Its exile is applied only to a
                        // spell that leaves the stack as it resolves, so a
                        // permanent card's, which would be exiled as it
                        // enters (CR 702.180a), is refused.
                        let alt = alt.map_err(|node| {
                            Unrunnable::new(
                                format!("harmonize: {node}"),
                                format!("the game can't run its harmonize: {node}"),
                            )
                        })?;
                        let chars = &runs.lowered.chars;
                        if !chars.is(CardType::Instant) && !chars.is(CardType::Sorcery) {
                            return Err(Unrunnable::new(
                                "harmonize on a permanent card",
                                "the game can't exile a permanent spell cast for its harmonize \
                                 cost as it resolves yet",
                            ));
                        }
                        runs.alternatives.insert(n, alt);
                    } else if let Some(alt) = lower::sneak(k) {
                        // Carried and never offered when the engine can't
                        // pay it: the card is still cast for its mana cost.
                        match alt {
                            Ok(alt) => {
                                runs.alternatives.insert(n, alt);
                            }
                            Err(node) => runs.dormant.push(format!("sneak: {node}")),
                        }
                    } else if let Some(alt) = lower::web_slinging(k) {
                        // One the engine can't pay for is carried and
                        // never offered: the card is still cast for its
                        // mana cost.
                        match alt {
                            Ok(alt) => {
                                runs.alternatives.insert(n, alt);
                                runs.named_alternatives.insert(n);
                            }
                            Err(node) => runs.dormant.push(format!("web-slinging: {node}")),
                        }
                    } else if let Some(station) = lower::station(k) {
                        // CR 702.184a: an activated ability, offered as
                        // any is; one the engine can't read refuses the
                        // card, since its thresholds hang on it.
                        let def = station.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        runs.activated.insert(n, Ok(def));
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
                            Ok(_) if runs.optional.is_some() => {
                                return Err(Unrunnable::new(
                                    "a second optional additional cost",
                                    "the game can't run two kickers, or a kicker and a teamwork, \
                                     yet",
                                ))
                            }
                            Ok((mana, other)) => {
                                runs.optional = Some(lower::OptionalCost::Kicker(mana, other))
                            }
                            Err(node) => runs.dormant.push(format!("kicker: {node}")),
                        }
                    } else if let Some(teamwork) = lower::teamwork(k) {
                        let n = teamwork.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        if runs.optional.is_some() {
                            return Err(Unrunnable::new(
                                "a second optional additional cost",
                                "the game can't run two kickers, or a kicker and a teamwork, yet",
                            ));
                        }
                        runs.optional = Some(lower::OptionalCost::Teamwork(n));
                    } else if let Some(cost) = lower::entwine(k) {
                        // One the engine can't pay for is carried and
                        // never offered: the spell is cast for its modes.
                        match cost {
                            Ok(_) if entwine.is_some() => {
                                return Err(Unrunnable::new(
                                    "a second entwine",
                                    "the game can't run two entwine abilities yet",
                                ))
                            }
                            Ok(cost) => entwine = Some(cost),
                            Err(node) => runs.dormant.push(format!("entwine: {node}")),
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
                    } else if let Some(change) = lower::affinity(k) {
                        let change = change.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        // CR 702.41b: each instance applies, which one
                        // keyword line's index can't hold apart.
                        if runs.own_cost_changes.insert(n, change).is_some() {
                            return Err(Unrunnable::new(
                                "a second affinity",
                                "the game can't run two affinities on one line yet",
                            ));
                        }
                    } else if let Some(gift) = lower::gift(k) {
                        gift.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        })?;
                        runs.gift = true;
                    } else if k.name.eq_ignore_ascii_case("sunburst") && k.param.is_none() {
                        // CR 702.44a: a +1/+1 counter if it enters as a
                        // creature, ignoring type-changing effects, and a
                        // charge counter otherwise, which its printed type
                        // line says. CR 702.44b: none unless it enters as a
                        // resolving spell, which alone leaves a record of
                        // its mana (`Game::spell_mana`). CR 702.44d: each
                        // instance applies, each its own line.
                        let counter = if runs.lowered.chars.is(CardType::Creature) {
                            Counter::PlusOne
                        } else {
                            Counter::named("charge")
                        };
                        runs.enters.insert(
                            n,
                            Enters::WithCountersSpent {
                                counter,
                                colors: true,
                            },
                        );
                    } else if k.name.eq_ignore_ascii_case("convoke") && k.param.is_none() {
                        // CR 702.51d: a second instance is redundant.
                        runs.convoke = true;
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
                    } else if k.name.eq_ignore_ascii_case("start your engines!")
                        && k.param.is_none()
                    {
                        runs.start_your_engines = Some(n);
                    } else if let Some(cost) = morph_cost(k) {
                        // Read with the card (`Known::morph`); one the
                        // engine can't pay is never turned face up.
                        if cost.is_none() {
                            runs.dormant.push("morph: a cost other than mana".into());
                        }
                    } else if let Some(saddle) = lower::saddle(k) {
                        // CR 702.171a: offered as crew is.
                        let def = saddle.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        });
                        if let Err(r) = &def {
                            runs.dormant.push(format!("saddle: {}", r.node));
                        }
                        runs.activated.insert(n, def);
                    } else if let Some(crew) = lower::crew(k) {
                        // CR 702.122a: an activated ability, offered as
                        // equip is; one the engine can't read is carried
                        // and never offered, and a Vehicle no one crews is
                        // no creature (CR 301.7a, 208.3).
                        let def = crew.map_err(|node| {
                            Unrunnable::new(node.clone(), format!("the game can't run {node} yet"))
                        });
                        if let Err(r) = &def {
                            runs.dormant.push(format!("crew: {}", r.node));
                        }
                        runs.activated.insert(n, def);
                    } else if let Some(alt) = lower::warp(k) {
                        // CR 702.185a: one the engine can't pay for is
                        // carried and never offered, and the card is
                        // still cast for its mana cost.
                        match alt {
                            Ok(alt) => {
                                runs.alternatives.insert(n, alt);
                            }
                            Err(node) => runs.dormant.push(format!("warp: {node}")),
                        }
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
            i::Ability::Static(parts) if lower::lockout(parts).is_some() => {
                let lockout = lower::lockout(parts).expect("a lockout").map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its static ability: {node}"),
                    )
                })?;
                runs.lockouts.insert(n, lockout);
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
            i::Ability::Static(parts) if lower::more_counters(bind, parts).is_some() => {
                let more = lower::more_counters(bind, parts)
                    .expect("a replacement of counters put")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its static ability: {node}"),
                        )
                    })?;
                runs.more_counters.insert(n, more);
            }
            i::Ability::Static(parts) if lower::doubles_tokens(bind, parts).is_some() => {
                lower::doubles_tokens(bind, parts)
                    .expect("a replacement of tokens created")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its static ability: {node}"),
                        )
                    })?;
                runs.doubles_tokens.insert(n);
            }
            i::Ability::Static(parts) if lower::damage_replacement(bind, parts).is_some() => {
                let replacement = lower::damage_replacement(bind, parts)
                    .expect("a replacement of damage dealt")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its static ability: {node}"),
                        )
                    })?;
                runs.damage_replacements.insert(n, replacement);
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
            // Never left dormant: a line saying it was paid would find it
            // never offered.
            i::Ability::Static(parts) if lower::optional_additional_cost(parts).is_some() => {
                let cost = lower::optional_additional_cost(parts)
                    .expect("an optional additional cost")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its optional additional cost: {node}"),
                        )
                    })?;
                if runs.optional.is_some() {
                    return Err(Unrunnable::new(
                        "a second optional additional cost",
                        "the game can't run two optional additional costs on one spell yet",
                    ));
                }
                runs.optional = Some(cost);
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
            i::Ability::Static(parts) if lower::cost_floor(parts).is_some() => {
                let floor = lower::cost_floor(parts)
                    .expect("a cost floor")
                    .map_err(|node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run its cost floor: {node}"),
                        )
                    })?;
                runs.cost_floors.insert(n, floor);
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
            i::Ability::OpeningHandAction(i::OpeningHandAction::AnyTimeCouldMulligan(effects))
                if exiles_hand_draws_that_many(effects) =>
            {
                runs.powder = true;
            }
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
                modal = Some((bind, effects));
                runs.upgraded_by = lower::modes_upgraded_by(effects);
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
                paragraphs.push((bind, effects));
                let (first_bind, mut joined, _) = paragraph.take().expect("matched");
                joined.extend(effects.iter().cloned());
                let program = lower::spell(first_bind, &joined).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run a spell's {node} yet"),
                    )
                })?;
                runs.spell = Some(SpellText::One(program));
            }
            // Infusion's "If you gained life this turn, that creature's
            // controller loses 3 life": a paragraph naming the one before's
            // targets, lowered with it as one (CR 608.2c).
            i::Ability::Spell(effects)
                if bind.is_empty() && paragraph.is_some() && lower::links_back(effects) =>
            {
                paragraphs.push((bind, effects));
                let (first_bind, first, line) = paragraph.take().expect("matched");
                let program = lower::spell_with_linked(first_bind, &first, line, effects).map_err(
                    |node| {
                        Unrunnable::new(
                            node.clone(),
                            format!("the game can't run a spell's {node} yet"),
                        )
                    },
                )?;
                runs.spell = Some(SpellText::One(program));
            }
            i::Ability::Spell(effects) => {
                paragraphs.push((bind, effects));
                paragraph = runs
                    .spell
                    .is_none()
                    .then(|| {
                        runs.lowered.unread_line[n as usize].map(|l| (bind, effects.clone(), l))
                    })
                    .flatten();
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
                let quoted = runs.lowered.quoted.iter().find(|(_, k)| *k == n);
                // "This ability triggers only once each turn", printed: a
                // granted one would be limited for each object granted it,
                // which nothing keys yet, so it stays refused.
                let once = quoted.is_none() && limits.as_slice() == [i::Limit::TimesPerTurn(1)];
                let limits: &[i::Limit] = if once { &[] } else { limits };
                let def = lower::triggered(bind, trigger, effect, limits).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its triggered ability: {node}"),
                    )
                });
                match (def, quoted) {
                    (Ok(def), _) => {
                        if once {
                            runs.once_each_turn.insert(n);
                        }
                        runs.triggered.insert(n, def);
                    }
                    (Err(r), Some((q, _))) => quoted_refused.push((
                        q.clone(),
                        Unrunnable::new(
                            r.node.clone(),
                            format!(
                                "the game can't run the triggered ability it grants: {}",
                                r.node
                            ),
                        ),
                    )),
                    (Err(r), None) => return Err(r),
                }
            }
            // CR 715.2: a chapter symbol is a keyword ability representing
            // a triggered ability.
            i::Ability::Chapter { chapters, effect } => {
                let def = lower::chapter(bind, chapters, effect).map_err(|node| {
                    Unrunnable::new(
                        node.clone(),
                        format!("the game can't run its chapter ability: {node}"),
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
    // "If this spell was cast using teamwork, choose both instead" of a
    // card without teamwork, or with entwine choosing both too. A
    // kicker's announcement doesn't check the modes chosen with it.
    if let Some(by) = runs.upgraded_by {
        if !runs
            .optional
            .as_ref()
            .is_some_and(|o| !matches!(o, lower::OptionalCost::Kicker(..)) && by.answered_by(o))
        {
            return Err(Unrunnable::new(
                "a choice of modes an optional cost the card lacks changes",
                "the game can't run a choice of modes an optional cost the card doesn't have \
                 changes",
            ));
        }
        if entwine.is_some() {
            return Err(Unrunnable::new(
                "entwine beside a choice of modes an optional cost changes",
                "the game can't run entwine beside a choice of modes an optional cost changes yet",
            ));
        }
    }
    // "If this spell's additional cost was paid" with no optional cost the
    // game offers, one it can't pay left dormant, would read as never paid.
    // "If a Dragon was beheld" reads the behold its spell may be cast
    // paying, so only of that cost's quality: a behold that the condition
    // names nothing of can't say what was beheld.
    for what in lower::beheld_qualities(&runs.lowered.unread) {
        let same = match (&runs.optional, lower::beheld(&what)) {
            (Some(lower::OptionalCost::Behold(f)), Ok(g)) => *f == g,
            _ => false,
        };
        if !same {
            return Err(Unrunnable::new(
                "a beheld quality other than its optional cost's",
                "the game can't run \"if a [quality] was beheld\" but of the behold the spell \
                 may be cast paying",
            ));
        }
    }
    if runs.optional.is_none() && lower::reads_additional_cost_paid(&runs.lowered.unread) {
        return Err(Unrunnable::new(
            "an additional cost paid that the game never offers",
            "the game can't run \"if this spell's additional cost was paid\" without an optional \
             cost it offers",
        ));
    }
    // CR 702.42a: entwine allows one more choice of modes, all of them,
    // refused if chosen as the others are when the engine can't run it.
    if let Some(cost) = entwine {
        let (Some(SpellText::Modes(choices)), Some((bind, effects))) = (&mut runs.spell, modal)
        else {
            return Err(Unrunnable::new(
                "entwine on a spell that isn't modal",
                "the game can't run entwine on a spell with no modes",
            ));
        };
        match lower::all_modes(bind, effects).expect("modal") {
            Ok((all, program)) => {
                let all = Modes::of(all).expect("lowered with at most 16 modes");
                // "Choose two —" of two modes: entwine chooses no more.
                if choices.iter().any(|(k, _)| *k == all) {
                    runs.dormant
                        .push("entwine: a spell that chooses every mode already".into());
                } else {
                    choices.push((
                        all,
                        program.map_err(|node| {
                            Unrunnable::new(
                                node.clone(),
                                format!("the game can't run a spell's {node} yet"),
                            )
                        }),
                    ));
                    runs.entwine = Some((all, cost));
                }
            }
            Err(node) => runs.dormant.push(format!("entwine: {node}")),
        }
    }
    // CR 702.96a: overload's text change, over the spell's one paragraph;
    // one the engine can't make leaves the cost dormant, and the card is
    // still cast for its mana cost.
    if let Some((n, alt)) = overload {
        let changed = match (&runs.spell, paragraphs.as_slice()) {
            // Gift's draw is added to the printed instructions below.
            _ if runs.gift => Err("an overloaded spell with a gift".into()),
            (Some(SpellText::One(_)), [(bind, effects)]) => lower::overloaded(bind, effects)
                .and_then(|(bind, effects)| lower::spell(&bind, &effects)),
            (Some(SpellText::Modes(_)), _) => Err("an overloaded modal spell".into()),
            (None, _) => Err("overload without a spell's instructions".into()),
            _ => Err("an overloaded spell of several paragraphs".into()),
        };
        match changed {
            Ok(program) if program.targets.is_empty() => {
                runs.alternatives.insert(n, alt);
                runs.overload = Some((n, program));
            }
            // CR 702.96b: it "won't require any targets".
            Ok(_) => runs
                .dormant
                .push("overload: a target left after the change".into()),
            Err(node) => runs.dormant.push(format!("overload: {node}")),
        }
    }
    // An activated ability granting one is carried and refused as it is
    // activated, as one that can't run is; anything else granting one,
    // refused with it.
    for (q, r) in &quoted_refused {
        for (m, a) in runs.lowered.unread.iter().enumerate() {
            let m = m as u16;
            if !lower::quoted_grants(a).contains(q) {
                continue;
            }
            match runs.activated.get(&m) {
                Some(Ok(_)) => {
                    runs.dormant
                        .push(format!("an activated ability: {}", r.node));
                    runs.activated.insert(m, Err(r.clone()));
                }
                Some(Err(_)) => {}
                None => return Err(r.clone()),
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
            .filter(|(_, a)| a.other.and(&more.other).is_none())
            .map(|(n, _)| *n)
            .collect();
        for n in clash {
            runs.alternatives.remove(&n);
            runs.dormant
                .push("an alternative cost moving what its additional cost moves too".into());
        }
    }
    // CR 601.2f, 702.33a: kicked, its cost beyond mana is added to
    // whichever cost it was cast for, its additional cost and its buyback,
    // which here holds one cost moving cards or permanents of each kind.
    if let Some(lower::OptionalCost::Kicker(_, kick)) = &runs.optional {
        // The kicker is announced before whether the additional cost is
        // paid with mana instead (CR 601.2b), so whether the two can be
        // paid together isn't known yet as it is.
        if *kick != lower::OtherCosts::default()
            && runs
                .additional
                .as_ref()
                .is_some_and(|a| a.instead.is_some())
        {
            return Err(Unrunnable::new(
                "a kicker cost beside an additional cost mana may pay instead",
                "the game can't pay a kicker cost beside an additional cost that may be paid \
                 with mana instead yet",
            ));
        }
        let base = match &runs.additional {
            Some(more) => more.other.clone(),
            // zero: a spell with no additional cost asks nothing more (CR 601.2f).
            None => lower::OtherCosts::default(),
        };
        let bought = match &runs.buyback {
            Some((_, bought)) => bought.clone(),
            // zero: a spell with no buyback asks nothing more (CR 702.27a).
            None => lower::OtherCosts::default(),
        };
        let clashes = std::iter::once(lower::OtherCosts::default())
            .chain(runs.alternatives.values().map(|a| a.other.clone()))
            .any(|o| {
                o.and(&base)
                    .and_then(|o| o.and(kick))
                    .and_then(|o| o.and(&bought))
                    .is_none()
            });
        if clashes {
            return Err(Unrunnable::new(
                "a kicker cost moving what another cost moves too",
                "the game can't pay a kicker cost beside another cost moving the same kind of \
                 thing yet",
            ));
        }
    }
    // CR 601.2f, 702.27a: bought back, its cost is added to whichever
    // cost it was cast for, which here holds one cost moving cards or
    // permanents of each kind.
    if let Some((_, bought)) = &runs.buyback {
        // Paying an additional cost with the mana it offers instead would
        // clash with nothing, but the game checks the other way of paying
        // it, so a clash there refuses.
        let base = match &runs.additional {
            Some(more) => more.other.clone(),
            // zero: a spell with no additional cost asks nothing more (CR 601.2f).
            None => lower::OtherCosts::default(),
        };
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
    // CR 605.1a, 113.10: what a static grants is run only as a mana,
    // triggered or activated ability on the object that has it, so any
    // other is refused by name.
    for (n, a) in runs.lowered.granted.iter().enumerate() {
        let def = match m::mana_ability(a, &[]) {
            Some(Ok(def)) => def,
            Some(Err(node)) => {
                return Err(Unrunnable::new(
                    node.clone(),
                    format!("the game can't run the mana ability it grants: {node}"),
                ))
            }
            // CR 113.10, 613.1f: Web-Shooters' "Equipped creature has
            // \"Whenever this creature attacks, tap target creature an
            // opponent controls.\"\"", run as the object's own.
            None => match a {
                i::Ability::Triggered {
                    trigger,
                    effect,
                    limits,
                } => {
                    let def = granted_trigger(trigger, effect, limits)?;
                    runs.granted_triggered.insert(n as u16, def);
                    continue;
                }
                // CR 113.10a, 602.1: Trusty Boomerang's "Equipped
                // creature has \"{1}, {T}: Tap target creature. …\"\"",
                // activated as the object's own.
                i::Ability::Activated {
                    cost,
                    effect,
                    limits,
                } => {
                    let def = lower::activated(&[], cost, effect, limits);
                    let def = granted_activated(def, "activated")?;
                    runs.granted_activated.insert(n as u16, def);
                    continue;
                }
                // CR 606.2: Way of the Healer's "Planeswalkers you control
                // have \"[−2]: …\"\"".
                i::Ability::Loyalty { change, effect } => {
                    let def = granted_activated(lower::loyalty(&[], change, effect), "loyalty")?;
                    runs.granted_activated.insert(n as u16, def);
                    continue;
                }
                _ => {
                    return Err(Unrunnable::new(
                        "a granted keyword or other ability",
                        "the game runs only mana, triggered and activated abilities a static \
                         grants written out",
                    ))
                }
            },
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
        // type" means, the land's or the granter's, isn't read yet. A
        // restriction naming no chosen type reads nobody's choice.
        if def.spend_only.as_ref().is_some_and(m::SpendOnly::of_chosen) {
            return Err(Unrunnable::new(
                "a granted mana ability limited by SpendOnly",
                "the game can't tell whose choice a granted ability's spending reads",
            ));
        }
        // Whose choice "the chosen color" of a granted ability means isn't
        // read yet.
        if matches!(def.adds, m::Adds::Chosen { .. }) {
            return Err(Unrunnable::new(
                "a granted mana ability of the chosen color",
                "the game can't tell whose choice a granted ability's \"chosen color\" reads",
            ));
        }
        runs.granted_mana.insert(n as u16, def);
    }
    // "The chosen color" is the one its own "as this enters, choose a
    // color" named (CR 614.12a): with no such choice it would name none.
    if runs
        .mana
        .values()
        .any(|a| matches!(a.adds, m::Adds::Chosen { .. }))
        && !runs
            .enters
            .values()
            .any(|e| matches!(e, Enters::ChooseColor { .. }))
    {
        return Err(Unrunnable::new(
            "mana of the chosen color of a card that chooses none",
            "adds mana of \"the chosen color\" but chooses no color as it enters",
        ));
    }
    Ok(runs)
}

/// Whether instructions read back the printed ability they are of: "this
/// ability has resolved" counts a printed ability's resolutions,
/// transforming checks the face the ability was printed on (CR 701.27g),
/// a copy keeps "this ability" by its printed text, and the replay reads
/// a sacrifice of itself or an "unless you return" off a printed ability.
/// A granted ability's text is printed on no card the object is.
fn printed_only(effects: &[Effect]) -> bool {
    effects.iter().any(|e| {
        matches!(
            e,
            Effect::IfNthResolution { .. }
                | Effect::Transform
                | Effect::BecomeCopy { .. }
                | Effect::Sacrifice(lower::On::One(lower::Obj::Itself))
                | Effect::Unless {
                    cost: lower::UnlessCost::Return(_),
                    ..
                }
        ) || e.inner().is_some_and(printed_only)
    })
}

/// An activated ability other than a mana ability a static grants another
/// object (CR 113.10a), lowered as `kind`'s, read as that object's own:
/// "this creature" is the object that has it (CR 113.7). What the engine
/// keeps by an ability's place on its object, or reads back off its
/// printed text, is refused by name, since a granted one's place is among
/// the granter's text.
fn granted_activated(def: Result<Activated, String>, kind: &str) -> Result<Activated, Unrunnable> {
    let refuse = |node: String| {
        Unrunnable::new(
            node.clone(),
            format!("the game can't run the {kind} ability it grants: {node}"),
        )
    };
    let def = def.map_err(refuse)?;
    // CR 113.6c, 702.178b: one that functions from a graveyard is granted
    // there too by max speed, which the engine offers only on the
    // battlefield; and one from a hand, likewise.
    match def.limits.elsewhere {
        Some(lower::Elsewhere::Graveyard(_)) => {
            return Err(refuse("a granted ability from a graveyard".into()))
        }
        Some(lower::Elsewhere::Hand) => return Err(refuse("a granted ability from a hand".into())),
        None => {}
    }
    // "Activate only once each turn": kept by the ability's index on its
    // object (`Game::used`), which a granted one shares with the object's
    // own. Exhaust's and power-up's "only once" are keywords, never read
    // inside quotes (`lower::activated` leaves both unset).
    if def.limits.once_per_turn {
        return Err(refuse(
            "a granted ability activated only once each turn".into(),
        ));
    }
    if def.programs().any(|p| printed_only(&p.effects)) {
        return Err(refuse(
            "a granted ability reading back its printed text".into(),
        ));
    }
    Ok(def)
}

/// A triggered ability a static grants another object (CR 113.10), read
/// as that object's own: "this creature" is the object that has it (CR
/// 113.7). Only one that triggers on what the object does or what
/// happens while it is on the battlefield: one that looks back at it
/// leaving (CR 603.10a), one on its entering, or one that works from
/// another zone,
/// is refused by name, since the engine looks for those among its printed
/// abilities only. So is a modal one, and a limit (`lower::triggered`).
fn granted_trigger(
    trigger: &i::Trigger,
    effect: &[i::Effect],
    limits: &[i::Limit],
) -> Result<Triggered, Unrunnable> {
    let refuse = |node: String| {
        Unrunnable::new(
            node.clone(),
            format!("the game can't run the triggered ability it grants: {node}"),
        )
    };
    let def = lower::triggered(&[], trigger, effect, limits).map_err(refuse)?;
    fn on_the_battlefield(e: &TriggerEvent) -> bool {
        match e {
            TriggerEvent::Attacks(_)
            | TriggerEvent::AttacksAlone(_)
            | TriggerEvent::Blocks(_)
            | TriggerEvent::BecomesBlocked(_)
            | TriggerEvent::AttacksUnblocked(_)
            | TriggerEvent::Casts { .. }
            | TriggerEvent::DealsDamageToPlayer { .. }
            | TriggerEvent::DealsDamage { .. }
            | TriggerEvent::DealtDamage(_)
            | TriggerEvent::BecomesTapped(_) => true,
            TriggerEvent::Or(parts) => parts.iter().all(on_the_battlefield),
            _ => false,
        }
    }
    if !def.event.parts().iter().all(|e| on_the_battlefield(e)) {
        return Err(refuse(
            "a granted trigger looking back or on another zone".into(),
        ));
    }
    if def.from_graveyard() || def.from_exile() || def.modes.is_some() {
        return Err(refuse(
            "a granted trigger from another zone or with modes".into(),
        ));
    }
    // CR 603.4: an intervening "if" is checked again as it resolves.
    if def.condition.is_some() || printed_only(&def.program.effects) {
        return Err(refuse(
            "a granted trigger reading its printed ability".into(),
        ));
    }
    Ok(def)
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
        [i::Static::If { cond, then, .. }]
            if matches!(then.as_slice(), [i::Static::EntersWithCounters {
                what,
                n: i::Amount::N(_),
                ..
            }] if itself(what)) =>
        {
            let [i::Static::EntersWithCounters {
                n: i::Amount::N(n),
                kind,
                ..
            }] = then.as_slice()
            else {
                unreachable!("matched in the guard")
            };
            let cond = match cond {
                i::Condition::WasKicked => EntersIf::Kicked,
                c => match lower::this_turn(c) {
                    // What entered this turn, and counters put this turn,
                    // are asked as the permanent itself is entering with
                    // counters (CR 122.6), which the record may or may not
                    // hold yet.
                    Some(t) => match t? {
                        lower::ThisTurn::Entered { .. }
                        | lower::ThisTurn::YouPutCounters { .. } => {
                            return Err(
                                "EntersWithCounters if what is entering may be what it asks".into(),
                            )
                        }
                        t => EntersIf::ThisTurn(t),
                    },
                    None => return Err("EntersWithCounters if other than this turn's".into()),
                },
            };
            Ok(Enters::WithCountersIf {
                counter: lower::put_counter(kind)?,
                n: *n,
                cond,
            })
        }
        [i::Static::EntersWithCounters {
            what,
            n: i::Amount::X,
            kind,
        }] if itself(what) => lower::put_counter(kind).map(Enters::WithCountersX),
        [i::Static::EntersWithCounters {
            what,
            n: n @ (i::Amount::ManaSpentToCast(o) | i::Amount::ColorsOfManaSpentToCast(o)),
            kind,
        }] if itself(what) && itself(o) => {
            lower::put_counter(kind).map(|counter| Enters::WithCountersSpent {
                counter,
                colors: matches!(n, i::Amount::ColorsOfManaSpentToCast(_)),
            })
        }
        // Not a count of cards in a graveyard, which the arm after this
        // reads, nor of anything else that isn't permanents.
        [i::Static::EntersWithCounters {
            what,
            n: i::Amount::CountOf(o),
            kind,
        }] if itself(what)
            && lower::cards_in_graveyards(o).is_none()
            && o.filter.kind.is_none() =>
        {
            Ok(Enters::WithCountersOver {
                counter: lower::put_counter(kind)?,
                over: lower::counted(o)?,
                greatest_power: false,
            })
        }
        [i::Static::EntersWithCounters {
            what,
            n:
                i::Amount::Greatest {
                    stat: i::Stat::Power,
                    among,
                },
            kind,
        }] if itself(what) && among.quant == i::Quant::Plural && among.filter.kind.is_none() => {
            Ok(Enters::WithCountersOver {
                counter: lower::put_counter(kind)?,
                over: lower::counted(among)?,
                greatest_power: true,
            })
        }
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
        [i::Static::AsEnters { what, then }]
            if itself(what) && lower::chooses_color(then).is_some() =>
        {
            lower::chooses_color(then)
                .expect("matched in the guard")
                .map(|colors| Enters::ChooseColor {
                    colors,
                    tapped: false,
                })
        }
        [i::Static::EntersTapped(tapped), i::Static::AsEnters { what, then }]
            if itself(tapped) && itself(what) && lower::chooses_color(then).is_some() =>
        {
            lower::chooses_color(then)
                .expect("matched in the guard")
                .map(|colors| Enters::ChooseColor {
                    colors,
                    tapped: true,
                })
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

/// The permanent spell a permanent was: who cast it (CR 601.2) and the
/// mana of each type spent to (CR 601.2h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SpellWas {
    caster: PlayerId,
    mana: ManaPool,
}

/// A permanent as it last existed on the battlefield (CR 608.2h, 113.7a).
#[derive(Clone, Debug)]
struct LastKnown {
    chars: Chars,
    counters: OrdMap<Counter, u32>,
    card: CardId,
    /// The text it had up: its face (CR 712.6c–d), or the copiable values
    /// it had as a copy (CR 707.2).
    printed: Printed,
    token: bool,
    /// It was a kicked spell (CR 400.7d), which "if it was kicked" still
    /// reads of it once it has left (CR 608.2h).
    kicked: bool,
    /// The X of the spell it was (`Game::spell_x`), which its enters
    /// trigger still reads once it has left (CR 608.2h).
    spell_x: Option<Option<u32>>,
    /// The spell it was (`Game::spell_mana`), if it was one, which its
    /// enters trigger still reads once it has left (CR 608.2h).
    spell_mana: Option<SpellWas>,
    /// What it was attached to (CR 301.5, 303.4b), which "enchanted
    /// creature" still reads of it once it has left (CR 608.2h).
    attached_to: Option<ObjectId>,
}

/// Damage one source dealt at once (CR 120.3): to each permanent, how
/// much, and the players dealt any.
#[derive(Default)]
struct Dealt {
    objects: BTreeMap<ObjectId, u32>,
    players: BTreeMap<PlayerId, u32>,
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

mod actions;
mod answer;
mod cast;
mod combat;
mod decision;
mod enter;
mod graveyard;
mod plan;
mod resolve;
mod triggers;
mod turn;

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

    /// CR 704.6c, 903.10a: 21 combat damage from one commander loses the
    /// game, 20 doesn't, and the game goes on without the loser (CR 800.4).
    #[test]
    fn twenty_one_damage_from_one_commander_loses() {
        let commander = DeckCards {
            commander: vec![CardText::basic("Forest")],
            ..forests(20)
        };
        let mut game = Game::new(vec![commander, forests(20), forests(20)], 1);
        let c = game.command()[0];
        game.commander_damage.insert((PlayerId(1), c), 20);
        game.commander_damage.insert((PlayerId(2), c), 21);
        let d = game.step(Answer::Act(Action::Pass)).unwrap();
        assert_eq!(
            d,
            Decision::Priority {
                player: PlayerId(1),
                actions: vec![Action::Pass]
            }
        );
        assert!(!game.player(PlayerId(1)).has_left());
        assert!(game.player(PlayerId(2)).has_left());
    }

    /// CR 104.3a, 800.4a: a player who concedes with priority leaves at
    /// once and the next player in turn order gets it; with one player
    /// left, they win (CR 104.2a).
    #[test]
    fn a_concession_passes_priority_on_and_the_last_player_wins() {
        let mut game = Game::new(vec![forests(20), forests(20), forests(20)], 1);
        assert_eq!(game.concede(PlayerId(0)), Ok(()));
        assert!(game.player(PlayerId(0)).has_left());
        assert_eq!(
            game.decision(),
            Decision::Priority {
                player: PlayerId(1),
                actions: vec![Action::Pass]
            }
        );
        assert_eq!(game.concede(PlayerId(0)), Err(Unconceded::Left));
        assert_eq!(game.concede(PlayerId(2)), Ok(()));
        assert_eq!(game.decision(), Decision::Over(Outcome::Won(PlayerId(1))));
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
