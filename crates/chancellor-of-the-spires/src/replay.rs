//! A real game, from PDBot's Magic Online log, replayed through the engine
//! (ADR-0043, "Real games replayed are the acceptance test").
//!
//! Each line of the log becomes the engine's answers: a land played, a
//! spell cast and paid for, priority passed until the turn and step the
//! next line is in. Magic Online already judged every line legal, so the
//! first one the engine won't follow ends the replay with a typed
//! [`Stop`]: a card the engine refuses by name, an answer it calls illegal,
//! a state that disagrees with the log, or a kind of line the replay
//! doesn't follow yet. No line is skipped or faked to keep going; lines
//! that aren't game actions (chat, spectators, the client's notices) are
//! the only ones passed over.
//!
//! What the log hides stays hidden (`game`'s "Hidden cards"): each library
//! is [`DECK_SIZE`] cards no one has named, a card is named as it enters a
//! hand only when the log first shows it (played, cast, discarded), and
//! which lands paid a cost, and what a search found, are chosen for, never
//! read: the first choice that works, gone back on when a later spell
//! can't be paid for.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use crate::deck::{CardText, DeckCards, Side, TwoFaced};
use crate::game::{
    self, Action, Activation, Answer, CardId, Decision, Format, Found, Game, Mana, ManaActivation,
    ManaCost, ManaPool, Modes, Outcome, Payment, Rejected, Sacrificing, Setup, StackObject, Step,
    Target, TriggerOf, Unconceded, Unnameable, COMMANDER_DAMAGE, COMMANDER_LIFE, HAND_SIZE,
};
use crate::log::{self, Entry, Event, Object};
use crate::lower::{self, CastFrom, CastWhen, PaidWith, Tapping};
use crate::mana::short;
use crate::model::{Ability, Color, Counter, ObjectId, PlayerId};

/// The deck size assumed: the log never says, and every format these
/// games are played in (constructed, Penny Dreadful) has a 60-card
/// minimum that most decks sit at (CR 100.2a).
pub const DECK_SIZE: usize = 60;
/// CR 903.5a.
pub const COMMANDER_DECK_SIZE: usize = 100;

/// How many earlier choices (payments, searches) the replay may go back
/// and make again when a later spell can't be paid for, per game. It was
/// 64 until a fetchland's find twelve lines before an unpayable Mana Leak
/// sat behind more later choices than that (game 933380242).
pub const BACKTRACKS: usize = 512;
/// The most ways to read one combat's blocks the replay lists: past it, it
/// stops by name rather than drop some untried.
const BLOCK_READINGS: usize = 4096;
/// The most sets of cards collecting evidence may exile that the replay
/// lists: past it, it stops by name rather than drop some untried.
const EVIDENCE_SETS: usize = 4096;

/// The targets of what has none: speed's triggered ability (CR 702.179d).
static NO_TARGETS: Vec<Target> = Vec::new();

/// One game replayed: what the engine did for each line, how it ended,
/// and the engine's game where it ended (`None` if it was never set up).
#[derive(Clone)]
pub struct Replay {
    pub trace: Vec<Traced>,
    pub end: End,
    pub game: Option<Game>,
    /// The lands a search found that the log never names anywhere in the
    /// match, named as a hypothesis (`UnseenLand`), which the replay as it
    /// ended relies on.
    pub unseen: Vec<String>,
    /// How many cards no one named the replay as it ended presumed had no
    /// ability that works in a graveyard while they were in one
    /// (`Game::presume_graveyard_inert`).
    pub presumed: usize,
}

/// A real land the log may never name, which a search the log doesn't
/// show the result of may find as a hypothesis: one legal in the game's
/// format, and the colours of mana it makes, W U B R G, to try first the
/// lands making the colours the player's spells need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnseenLand {
    pub name: String,
    pub makes: [bool; 5],
}

/// How many lands the log never names a search may try, best first, before
/// it gives up on the hypothesis.
const UNSEEN_TRIES: usize = 8;

/// A log line followed, by its index in the game's entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traced {
    pub entry: usize,
    pub did: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// Every line followed, to a concession or the end of the log.
    Finished,
    /// The first line the engine wouldn't follow, by its index.
    Stopped { entry: usize, stop: Stop },
    /// No way of following the log got past `diverged`'s line but by
    /// diverging there, and the replay ends at an earlier line on a way
    /// that stopped at `stop`, a refusal to go on with a card no one has
    /// named in a graveyard: that way may be the game's, so its refusal is
    /// what stops the game. But if it isn't, the divergence is the
    /// engine's, so it is reported beside the refusal, never only behind
    /// it (game 924320202: an Accumulated Knowledge refused at line 83 on
    /// one pile, a discard of 1 card where the engine asks for 4 at line
    /// 85 on every other).
    Masked {
        entry: usize,
        stop: Stop,
        diverged: MaskedDivergence,
    },
}

/// The divergence a refusal is reported in front of (`End::Masked`): the
/// line the furthest way diverged at, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskedDivergence {
    pub entry: usize,
    pub divergence: Divergence,
}

impl End {
    pub fn stop(&self) -> Option<&Stop> {
        match self {
            End::Finished => None,
            End::Stopped { stop, .. } | End::Masked { stop, .. } => Some(stop),
        }
    }

    /// The line the replay stopped at, if it did.
    pub fn entry(&self) -> Option<usize> {
        match self {
            End::Finished => None,
            End::Stopped { entry, .. } | End::Masked { entry, .. } => Some(*entry),
        }
    }
}

/// Why a replay ended before the log did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The game can't be set up from the log.
    Setup(SetupStop),
    /// The engine refuses a card by the node of its text it can't run yet.
    Refused {
        card: String,
        node: String,
        why: String,
    },
    /// The engine calls the log's play illegal.
    Illegal { what: String },
    /// The engine's game and the log's disagree, on every way of making
    /// the choices the log doesn't show that could have caused it.
    Diverged(Divergence),
    /// The engine's game and the log's disagreed on every way the replay
    /// tried, but it ran out of tries (`BACKTRACKS`) with earlier choices
    /// still untried, so this isn't known to be a divergence: a game whose
    /// right finds sit under too many later ones (962326960, whose two
    /// Valakut triggers need a Fabled Passage and a Topiary Stomper to have
    /// found Mountains, a Nature's Lore a Stomping Ground and Hour of
    /// Promise two Valakuts).
    GaveUp(Divergence),
    /// A kind of line the replay doesn't follow yet: an activated ability,
    /// a trigger, an attack. `card` is the card it names, if any.
    Unfollowed { event: String, card: Option<String> },
    /// The log names a card the card data doesn't have.
    UnknownCard(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupStop {
    /// Only two-player games are replayed.
    Players(usize),
    /// Nothing says who started: no "chooses to play first", skipped
    /// first draw or first turn.
    NoStarter,
    /// Those disagree.
    StarterDisagrees,
    /// The log begins after the first turn: PDBot started watching late.
    MidGame,
    /// A player mulliganed without the London mulligan's bottoming (CR
    /// 103.5): an older log, or one that doesn't say what they kept.
    NotLondon,
    /// A two-player Commander room: CR 903.7 says 40 life, but Magic
    /// Online's two-player rooms may play Duel Commander's 20 or a total
    /// of their own, and the log never prints a life total.
    TwoPlayerCommanderLife,
    /// A multiplayer game whose first round of turns doesn't name every
    /// player: someone left before their first turn, so their seat is
    /// unknown.
    TurnOrder,
    /// A Commander game with a player who chose no commander in the log.
    NoCommander,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Divergence {
    /// The log's turn isn't the engine's next one.
    Turn { log: u32, engine: u32 },
    /// The player has no card in hand that is, or could be, the one named.
    NotInHand { card: String },
    /// A cost exiles a card from a graveyard that isn't in it.
    NotInGraveyard { card: String },
    /// The engine never offers the play before the turn ends.
    NeverOffered { what: String },
    /// The log leaves home a creature the engine has attack, a
    /// requirement of its own it could obey (CR 508.1d).
    StaysHome { card: String },
    /// No way to pay for the spell with what the player has.
    Unpayable { card: String },
    /// The engine has a player discard to hand size and the log doesn't.
    UnloggedDiscard { count: usize },
    /// The log discards a different number of cards than the engine asks.
    Discards { log: usize, engine: usize },
    /// The engine's game ended and the log's goes on.
    EngineOver,
    /// The log has a player watch who is still in the engine's game.
    StillInGame,
    /// The log's game ended by the rules and the engine's goes on.
    LogOver,
    /// A choice the engine needs and the log doesn't show (the legend rule).
    Unlogged { what: String },
    /// The log's spell has targets and the engine's has none.
    Targets { card: String },
    /// A step skipped where the engine doesn't skip it.
    Skip,
    /// A draw the engine doesn't make: not the active player's in their
    /// draw step (CR 504.1), or a second one.
    Draw,
    /// A search the log doesn't say failed, with no card the player could
    /// have found.
    Unfound,
    /// The engine put a triggered ability on the stack that the log never
    /// shows.
    UnloggedTrigger { card: String },
    /// The log shows a triggered ability the engine never triggered.
    Untriggered { card: String },
    /// The log shows a replacement effect applied that the engine reads
    /// and never applied.
    Unreplaced { card: String },
    /// The log shows damage from a source prevented that the engine dealt,
    /// or never had dealt.
    Unprevented { card: String },
    /// The log names a source of damage chosen that is no legal choice in
    /// the engine (CR 609.7a): gone from the stack, or not of the kind the
    /// instruction says.
    DamageSource { card: String },
    /// The engine applied a replacement effect that a log showing them
    /// never shows.
    UnloggedReplacement { card: String },
    /// A revealed hand has a different number of cards than the engine's.
    HandSize { log: usize, engine: usize },
    /// A hand listed after an instruction exiled a card of it leaves out
    /// a card the instruction can't exile, or leaves out none where the
    /// engine's hand has one it must: `None`.
    LeftOut { card: Option<String> },
    /// The log scries a different number of cards than the engine looks at.
    Scry { log: usize, engine: usize },
    /// The log's surveil puts a different number of cards into the
    /// graveyard and on top than the engine looks at.
    Surveil { log: usize, engine: usize },
    /// The log's surveil puts a card into the graveyard that none of the
    /// cards the engine looks at can be.
    Surveilled { card: String },
    /// The log's "(X is 12.)" isn't the X the engine's spell has.
    X { log: u32, engine: u32 },
    /// Tokens the log creates "under [a player]'s control" that the engine
    /// has fewer of under that player's.
    TokenController { token: String },
    /// The log gives a player control of a permanent of that name another
    /// player controlled, and once what is on the stack has resolved the
    /// engine gives them none.
    Controller { card: String },
    /// The log counters a spell the engine let leave the stack otherwise,
    /// or countered with another card.
    Countered { card: String },
    /// The log exiles a card with warp's delayed trigger that the engine
    /// resolved it without exiling (CR 702.185a).
    NotWarped { card: String },
    /// The log puts a permanent on top of or on the bottom of a library
    /// with a spell the engine resolved without putting it there.
    PutInLibrary { card: String },
    /// The log puts a card onto the battlefield attacking as its own
    /// trigger resolves, and the engine resolved that trigger without
    /// putting it there.
    NotEnteredAttacking { card: String },
    /// The log sacrifices a permanent the player has none of to sacrifice
    /// to the instruction the engine is following.
    Sacrificed { card: String },
    /// The log sacrifices a different number of permanents than the
    /// instruction has the player sacrifice.
    Sacrifices { log: usize, engine: usize },
    /// The log's battle is protected by another player than the engine
    /// chose, or is another player's (CR 310.9a).
    Protector { card: String },
    /// The log incubates a number of +1/+1 counters the Incubator the
    /// engine just made has another number of, or the token it just made
    /// is no Incubator of that player's: `None` (CR 701.53a).
    Incubated { log: u32, engine: Option<u32> },
    /// What the log says is true (Arena's state at a turn's first main
    /// phase) isn't the engine's: a player's life, how many cards a zone
    /// holds, or the permanents they control.
    Disagrees {
        what: Checked,
        log: String,
        engine: String,
    },
    /// The log mills a different number of cards than the engine, a card
    /// the engine milled is known to be one the line doesn't name, or is
    /// another player's than the line says.
    Milled { card: Option<String> },
}

/// What of a player's part of the game a [`Divergence::Disagrees`] is
/// about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    Life,
    Hand,
    Library,
    Graveyard,
    /// The nontoken permanents they control, by name.
    Permanents,
    /// How many tokens they control.
    Tokens,
    /// The combat damage a commander has dealt a player (CR 903.10a).
    CommanderDamage,
}

impl Stop {
    /// The reason without the card, for ranking reasons by games.
    pub fn kind(&self) -> String {
        match self {
            Stop::Setup(s) => format!("setup: {s:?}"),
            Stop::Refused { node, .. } => format!("refused: {node}"),
            Stop::Illegal { .. } => "illegal".into(),
            Stop::Diverged(d) => format!("diverged: {}", short(d)),
            Stop::GaveUp(d) => format!("gave up going back: {}", short(d)),
            Stop::Unfollowed { event, .. } => format!("unfollowed: {event}"),
            Stop::UnknownCard(_) => "unknown card".into(),
        }
    }

    /// The card the stop is about, if any.
    pub fn card(&self) -> Option<&str> {
        match self {
            Stop::Refused { card, .. } | Stop::UnknownCard(card) => Some(card),
            Stop::Unfollowed { card, .. } => card.as_deref(),
            Stop::Diverged(d) | Stop::GaveUp(d) => d.card(),
            _ => None,
        }
    }
}

impl Divergence {
    /// The card the divergence is about, if any.
    fn card(&self) -> Option<&str> {
        match self {
            Divergence::NotInHand { card }
            | Divergence::NotInGraveyard { card }
            | Divergence::Unpayable { card }
            | Divergence::Targets { card }
            | Divergence::UnloggedTrigger { card }
            | Divergence::Untriggered { card }
            | Divergence::Unreplaced { card }
            | Divergence::Unprevented { card }
            | Divergence::DamageSource { card }
            | Divergence::UnloggedReplacement { card }
            | Divergence::Countered { card }
            | Divergence::NotWarped { card }
            | Divergence::Sacrificed { card }
            | Divergence::Protector { card }
            | Divergence::Controller { card } => Some(card),
            _ => None,
        }
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stop::Setup(s) => write!(f, "can't set the game up: {s:?}"),
            Stop::Refused { card, why, .. } => write!(f, "refuses {card}: {why}"),
            Stop::Illegal { what } => write!(f, "illegal: {what}"),
            Stop::Diverged(d) => write!(f, "diverged: {d:?}"),
            Stop::GaveUp(d) => write!(
                f,
                "gave up going back, out of tries with earlier choices untried: {d:?}"
            ),
            Stop::Unfollowed { event, card } => match card {
                Some(c) => write!(f, "doesn't follow {event} ({c})"),
                None => write!(f, "doesn't follow {event}"),
            },
            Stop::UnknownCard(c) => write!(f, "no card data for {c}"),
        }
    }
}

/// Replay one game of a match. `cards` gives a card's text by the name the
/// log uses, or `None` if there is no such card.
pub fn replay(
    m: &log::Match,
    g: &log::Game,
    cards: &mut dyn FnMut(&str) -> Option<CardText>,
    unseen: &[UnseenLand],
) -> Replay {
    replay_searching(m, g, cards, unseen, BACKTRACKS)
}

/// As `replay`, going back at most `backtracks` times rather than
/// `BACKTRACKS`: the batch gate reruns a game that newly gives up with a
/// bigger budget, to tell the search from the engine.
pub fn replay_searching(
    m: &log::Match,
    g: &log::Game,
    cards: &mut dyn FnMut(&str) -> Option<CardText>,
    unseen: &[UnseenLand],
    backtracks: usize,
) -> Replay {
    let mentioned = m
        .games
        .iter()
        .flat_map(|g| &g.entries)
        .flat_map(|e| e.event.cards())
        .map(|c| c.name().to_string())
        .collect();
    let mut r = Driver {
        cards,
        unseen_lands: unseen,
        mentioned,
        alternatives: HashMap::new(),
        alternative_beside: false,
        unseen: Vec::new(),
        activated: (0, Vec::new()),
        pick: None,
        aim_pick: None,
        x_pick: None,
        early: None,
        late: None,
        from_hand: None,
        untapped: None,
        kept_untapped: BTreeSet::new(),
        settle: None,
        partial: None,
        counted: BTreeMap::new(),
        loyalty_shown: (0, BTreeMap::new()),
        loyalty_lines: LoyaltyLines::default(),
        named: HashMap::new(),
        trace: Vec::new(),
        seats: Vec::new(),
        game: None,
        drawn: 0,
        checkpoints: Vec::new(),
        at: 0,
        lands: Vec::new(),
        demand: Vec::new(),
        matched: BTreeSet::new(),
        consumed: BTreeSet::new(),
        replaced: BTreeSet::new(),
        prevented: BTreeSet::new(),
        bottomed: (0, 0),
        created: (0, 0),
        shuffled: (0, 0),
        discarded: (0, 0),
        returned: (0, 0),
        milled: (0, 0),
        transformed: (0, 0),
        counter_mana_lines: BTreeSet::new(),
        face_down: BTreeMap::new(),
        entries: g.entries.clone(),
        respond: None,
        presumed: 0,
        budget: backtracks,
    };
    let end = r.run(m, g);
    Replay {
        presumed: r.presumed,
        trace: r.trace,
        end,
        game: r.game,
        unseen: r.unseen,
    }
}

/// The nodes the engine refuses a hidden card in a graveyard by: there at
/// all, read by what it is, or named as a card it was presumed not to be.
const UNSEEN_IN_GRAVEYARD: [&str; 6] = [
    "a hidden card in a graveyard",
    "Amount::CardsInGraveyards",
    "DefinedCount::Graveyard",
    "a target card in a graveyard no one named",
    "a card presumed to have no ability in a graveyard",
    "evidence among cards no one named",
];

/// Name a hidden card: one presumed in a graveyard to have no ability that
/// works there and named as one that has is refused, the game the replay
/// played until then not the log's.
fn name_hidden(game: &mut Game, c: CardId, text: CardText) -> Result<(), Stop> {
    game.reveal(c, text).map_err(|e| match e {
        Unnameable::WorksInGraveyard(card) => Stop::Refused {
            card,
            node: UNSEEN_IN_GRAVEYARD[4].into(),
            why: "it was in a graveyard no one named, presumed to have no ability that works \
                  there, and it may have one"
                .into(),
        },
        other => panic!("a hidden card: {other:?}"),
    })
}

/// Name a card milled hidden in the step just followed
/// (`Game::reveal_milled`), refused as `name_hidden` refuses.
fn name_milled(game: &mut Game, c: CardId, text: CardText) -> Result<(), Stop> {
    game.reveal_milled(c, text).map_err(|e| match e {
        Unnameable::WorksInGraveyard(card) => Stop::Refused {
            card,
            node: UNSEEN_IN_GRAVEYARD[4].into(),
            why: "it was milled no one naming it, presumed to have no ability that works \
                  in a graveyard, and it may have one"
                .into(),
        },
        other => panic!("a hidden card: {other:?}"),
    })
}

/// Where a way of following the log stopped: its line, the stop, its
/// trace, the lands the log never names it relied on and how many cards
/// it presumed in a graveyard (`Replay::presumed`).
type WayStopped = (usize, Stop, Vec<Traced>, Vec<String>, usize);

/// A point to go back to: the game as it was at a choice the log doesn't
/// show (a payment, a search), the other ways to make it, and the line to
/// go on from once one is made.
struct Checkpoint {
    game: Game,
    entry: usize,
    trace: usize,
    resume: usize,
    others: Vec<Retry>,
    /// What the replay knew of the log there.
    knew: Knew,
    /// What later stop is reason to come back here.
    back: Back,
}

/// What a card discarded from its owner's hand as a cost pays for
/// (`Driver::cycle`).
#[derive(Clone, Copy)]
enum FromHand<'a> {
    /// Its cycling (CR 702.29a).
    Cycling,
    /// Its ability that functions only in a hand (CR 113.6m), by its
    /// index, at the targets the activating line names.
    Discarding(u16, &'a [log::Aim]),
}

/// The stops a choice the log doesn't show can cause, so the stops that
/// are reason to go back and make it otherwise.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Back {
    /// A payment, a search, a target, a mana colour, a card chosen: a
    /// later spell or play it leaves impossible, or a trigger the log
    /// does or doesn't show (Valakut's five other Mountains, one of them
    /// a Stomping Ground Nature's Lore found).
    Unplayable,
    /// A payment whose ways differ only in which permanents tap
    /// (`Game::mana_activation_only_taps`): what `Unplayable` is reason
    /// for, but of triggers only one of a card that triggers on a tapping
    /// (City of Brass). Valakut's trigger that never came is reason to go
    /// back to the searches for its Mountains, not to the lands that paid
    /// for each spell since.
    Paid,
    /// A "may" the log shows no answer to, whose answer is known only
    /// from what follows: any line that can't be followed.
    Any,
    /// A spell cast after what is on the stack resolves, or in response
    /// to it: a trigger the log does or doesn't show.
    Triggers,
    /// Cards put into a hand or a graveyard unseen (Fact or Fiction's
    /// piles): a card played that the hand doesn't hold, a hand of
    /// another size, or a card from the graveyard, and the engine
    /// refusing to go on with a hidden card in a graveyard.
    Cards,
    /// Which of the creatures of a name blocked which: a creature that
    /// died or lived, a trigger of it, a life total, or a play it leaves
    /// impossible.
    Combat,
    /// A permanent tapped for mana that ends untapped either way (the
    /// untap a line activates): only a trigger of its tapping, shown or
    /// not, tells the two apart.
    TappedTrigger,
}

/// What a way's stop is reason to go back for: the kinds of choice
/// (`Back`) that could have caused it.
#[derive(Clone, Copy)]
struct Reasons {
    triggers: bool,
    /// A trigger the log does or doesn't show.
    trigger: bool,
    /// Such a trigger of a card that may trigger on a tapping
    /// (`Driver::may_trigger_on_tapping`).
    tapped_trigger: bool,
    unpayable: bool,
    cards: bool,
    unseen_in_graveyard: bool,
}

/// The stop where the log removes a spell or ability for its targets and
/// the engine has none of that name left on the stack.
const RESOLVED_NOT_REMOVED: &str = "RemovedForNoTargets of one the engine resolved";

/// The stop of a trigger line of a permanent its own mana ability may have
/// sacrificed unlogged (`Driver::trigger`).
const SACRIFICED_FOR_MANA: &str =
    "a trigger of a permanent its own mana ability may have sacrificed, no line activating it";

impl Reasons {
    /// Whether a choice of this kind could have caused the stop.
    fn cause(self, b: Back) -> bool {
        match b {
            // A find entering or a target leaving can trigger: a trigger
            // the log doesn't show, or one it shows that never came.
            Back::Unplayable => self.unpayable || self.trigger,
            // A land tapped to pay can trigger (City of Brass): of ways of
            // paying that differ in nothing else, only that is reason to
            // pay otherwise for a trigger.
            Back::Paid => self.unpayable || self.tapped_trigger,
            Back::Any => true,
            // Or a cost it can't pay once what is on the stack resolves
            // (Chill's tax on a red spell).
            Back::Triggers => self.triggers || self.unpayable,
            // Of refusals, only those of hidden cards in a graveyard:
            // another pile may have left none.
            Back::Cards => self.cards || self.unseen_in_graveyard,
            Back::Combat => self.unpayable || self.triggers,
            Back::TappedTrigger => self.trigger,
        }
    }

    /// `taps` says whether a card of a name may trigger on being tapped
    /// (City of Brass), which a payment tapping it or not explains.
    fn of(stop: &Stop, taps: &dyn Fn(&str) -> bool) -> Reasons {
        // What resolving first would show and the log doesn't:
        // a trigger, a choice (Duress's, answered with a
        // Lightning Bolt), or a discard (Gerrard's Verdict's,
        // answered with Survival of the Fittest's).
        // Or a spell or ability the log says left the stack for its
        // targets, which resolved instead: Reverent Mantra cast in
        // response to the second of two Mogg Fanatic abilities, not after
        // it (CR 608.2b).
        let triggers = matches!(
            stop,
            Stop::Diverged(
                Divergence::UnloggedTrigger { .. }
                    | Divergence::Untriggered { .. }
                    | Divergence::Unreplaced { .. }
                    | Divergence::Unprevented { .. }
                    | Divergence::DamageSource { .. }
                    | Divergence::UnloggedReplacement { .. }
                    | Divergence::Unlogged { .. }
                    | Divergence::UnloggedDiscard { .. }
            )
        ) || matches!(stop, Stop::Unfollowed { event, .. } if event == RESOLVED_NOT_REMOVED);
        let trigger = matches!(
            stop,
            Stop::Diverged(Divergence::UnloggedTrigger { .. } | Divergence::Untriggered { .. })
        );
        let tapped_trigger = match stop {
            Stop::Diverged(
                Divergence::UnloggedTrigger { card } | Divergence::Untriggered { card },
            ) => taps(card),
            _ => false,
        };
        // A permanent tapped to pay can't then attack, block or
        // be tapped again: a play never offered is reason to
        // go back too.
        let unpayable = matches!(
            stop,
            Stop::Diverged(
                Divergence::Unpayable { .. }
                    | Divergence::EngineOver
                    // Too little damage dealt by the time
                    // the log's game ends, which an earlier
                    // choice of timing may explain.
                    | Divergence::LogOver
                    | Divergence::NeverOffered { .. }
                    // A creature tapped to pay that the
                    // engine left untapped to attack.
                    | Divergence::StaysHome { .. }
                    // A target named for what a search found.
                    | Divergence::Targets { .. }
                    // Or of two permanents of a name, the other one's
                    // control the log changes (Annex on a Cloudpost
                    // beside a Vesuva copying it).
                    | Divergence::Controller { .. }
                    // Or an amount of damage prevented that only the other
                    // of two permanents of a name explains, a +1/+1 counter
                    // aimed at it (Luminarch Aspirant's on one of two
                    // Champions of the Parish under Tangle).
                    | Divergence::Unprevented { .. }
                    // A card a cost exiles that an earlier
                    // choice put elsewhere.
                    | Divergence::NotInGraveyard { .. }
            )
        );
        // Of two stops at one line, a card refused or a line
        // the replay can't follow yet says more than what
        // another way of following it ran into: the engine
        // hasn't disagreed with the log on every way there.
        let cards = matches!(
            stop,
            Stop::Diverged(
                Divergence::NotInHand { .. }
                    | Divergence::NotInGraveyard { .. }
                    | Divergence::UnloggedDiscard { .. }
                    | Divergence::Discards { .. }
                    | Divergence::HandSize { .. }
                    | Divergence::LeftOut { .. }
            )
        );
        // Or what reads a card no one named in a graveyard by
        // what it is, which another pile may not leave there.
        let unseen_in_graveyard = match stop {
            Stop::Refused { node, .. } => UNSEEN_IN_GRAVEYARD.contains(&node.as_str()),
            Stop::Unfollowed { event, .. } => event == "a target card in a graveyard no one named",
            _ => false,
        };
        Reasons {
            triggers,
            trigger,
            tapped_trigger,
            unpayable,
            cards,
            unseen_in_graveyard,
        }
    }
}

/// `Game::loyalty_put` in turn `turn` as line `line`, the last to begin
/// an action (a cast, an activation, a trigger, a land, an attack or
/// block, a turn), began: what has been put since is what that action
/// did, which the lines after it report.
#[derive(Clone, Default)]
struct LoyaltyLines {
    line: Option<usize>,
    turn: u32,
    since: BTreeMap<ObjectId, u32>,
}

/// The replay's own record of the lines it has matched, put back with the
/// game when it goes back to a checkpoint.
#[derive(Clone)]
struct Knew {
    drawn: u32,
    matched: BTreeSet<u32>,
    consumed: BTreeSet<usize>,
    replaced: BTreeSet<usize>,
    prevented: BTreeSet<usize>,
    bottomed: (u32, u32),
    created: (u32, u32),
    shuffled: (u32, u32),
    discarded: (u32, u32),
    returned: (u32, u32),
    milled: (u32, u32),
    transformed: (u32, u32),
    counter_mana_lines: BTreeSet<usize>,
    respond: Option<usize>,
    unseen: Vec<String>,
    activated: (u32, Vec<ObjectId>),
    pick: Option<(usize, usize)>,
    aim_pick: Option<(usize, usize)>,
    x_pick: Option<(usize, u32)>,
    early: Option<usize>,
    late: Option<usize>,
    from_hand: Option<usize>,
    untapped: Option<usize>,
    kept_untapped: BTreeSet<(usize, ObjectId)>,
    settle: Option<(usize, usize)>,
    partial: Option<(usize, usize)>,
    counted: BTreeMap<(ObjectId, Counter), u32>,
    loyalty_shown: (u32, BTreeMap<ObjectId, u32>),
    loyalty_lines: LoyaltyLines,
}

#[derive(Clone)]
enum Retry {
    Pay(Paid),
    Answer(Answer, String),
    /// Follow the line again, casting its spell in response to what is on
    /// the stack rather than after it resolves.
    Respond,
    /// Follow the line again, activating the ability of this one of the
    /// permanents of its name (`which_source`).
    Pick(usize),
    /// Follow the line again, its spell targeting this one of the
    /// permanents of the name it targets (`aim`).
    Aim(usize),
    /// Follow the line again, cycling its card with this X announced
    /// (`cycling_x`).
    CyclingX(u32),
    /// Follow the line again, casting its spell once this many of what is
    /// on the stack above what it answers have resolved
    /// (`above_answered`).
    Settle(usize),
    /// Follow the line, which answers nothing on the stack, again, casting
    /// its spell in response to what is left once the stack is down to
    /// this many objects, the rest above them resolved first.
    Partial(usize),
    /// Follow the line again, casting its spell in its caster's beginning
    /// phase rather than their main phase.
    Early,
    /// Follow the line again, casting its spell in its caster's postcombat
    /// main phase rather than in combat.
    Late,
    /// Follow the line again, casting its spell from its caster's hand
    /// rather than as the prepared copy of its name (`find`).
    FromHand,
    /// Follow the line again, its ability activated without first tapping
    /// the mana sources its return cost uncounts
    /// (`tap_what_a_return_uncounts`).
    Untapped,
    /// Follow the line again, this permanent its own trigger may sacrifice
    /// left untapped (`tap_what_a_trigger_sacrifices`).
    KeepUntapped(ObjectId),
    /// Go on from the checkpoint's game as it is, the choice made there
    /// already: what it was.
    Take(String),
    /// Stop at the line that couldn't be followed, by `stop`: the choice
    /// made at the checkpoint, `chooser`'s at line `after`, was a way the
    /// log can't show the others of (hidden cards put that no line names),
    /// so a line of theirs before `until` that a permanent of theirs could
    /// explain (a spell or ability they can't pay for, a land play never
    /// offered them) is that choice's, once every way has diverged there.
    Stop {
        stop: Stop,
        chooser: PlayerId,
        after: usize,
        until: usize,
    },
}

/// The optional additional costs a cast line says were paid (CR 601.2b):
/// "with kicker", "with buyback".
#[derive(Clone, Copy)]
struct Optional {
    kicked: bool,
    bought_back: bool,
}

struct Driver<'a> {
    cards: &'a mut dyn FnMut(&str) -> Option<CardText>,
    /// The lands a search may find that the log never names.
    unseen_lands: &'a [UnseenLand],
    /// Every card name the match's log names.
    mentioned: HashSet<String>,
    /// The zones each card the log casts may be cast from by an
    /// alternative cost, as read, and whether it is evoke's.
    alternatives: HashMap<String, Vec<(CastFrom, CastWhen, bool)>>,
    /// Whether the last spell `cast_by` cast for its mana cost could have
    /// been cast for an alternative cost instead, where it was.
    alternative_beside: bool,
    /// The lands the log never names that a search has found so far.
    unseen: Vec<String>,
    /// The game's `presumed` as the replay ended, on the way it reports.
    presumed: usize,
    /// How many times it may go back (`BACKTRACKS`).
    budget: usize,
    /// The turn, and the permanents the replay activated an ability of in
    /// it.
    activated: (u32, Vec<ObjectId>),
    /// The line, and which of the permanents of its name to activate, when
    /// it is followed again (`Retry::Pick`).
    pick: Option<(usize, usize)>,
    /// The line, and which of the permanents of a name its spell targets,
    /// when it is followed again (`Retry::Aim`).
    aim_pick: Option<(usize, usize)>,
    /// The line, and the X its cycling announces when it is followed again
    /// (`Retry::CyclingX`).
    x_pick: Option<(usize, u32)>,
    /// The line whose spell is cast in its caster's beginning phase
    /// (`Retry::Early`).
    early: Option<usize>,
    /// The line whose spell is cast in its caster's postcombat main phase
    /// rather than in combat, or whose ability is activated after combat
    /// damage (`Retry::Late`).
    late: Option<usize>,
    /// The line whose spell, named as a prepared permanent's copy is, is
    /// cast from its caster's hand rather than as that copy
    /// (`Retry::FromHand`).
    from_hand: Option<usize>,
    /// The line whose ability is activated with the mana sources its
    /// return cost uncounts left untapped (`Retry::Untapped`).
    untapped: Option<usize>,
    /// The permanents, each at a line, its own trigger may sacrifice that
    /// are left untapped there (`Retry::KeepUntapped`).
    kept_untapped: BTreeSet<(usize, ObjectId)>,
    /// The line whose spell is cast once this many of what is above what
    /// it answers have resolved (`Retry::Settle`).
    settle: Option<(usize, usize)>,
    /// The line, answering nothing, whose spell is cast once the stack is
    /// down to this many objects (`Retry::Partial`): a length, not a count
    /// resolved, so following the line again resolves no more.
    partial: Option<(usize, usize)>,
    /// The counters the log has shown put on each permanent, by kind.
    counted: BTreeMap<(ObjectId, Counter), u32>,
    /// The loyalty counters lines have shown spells and abilities put on
    /// each permanent in the turn it names, against `Game::loyalty_put`.
    loyalty_shown: (u32, BTreeMap<ObjectId, u32>),
    /// `Game::loyalty_put` as the last line to begin an action began.
    loyalty_lines: LoyaltyLines,
    named: HashMap<String, Option<CardText>>,
    trace: Vec<Traced>,
    /// The engine's player for each of the log's.
    seats: Vec<PlayerId>,
    game: Option<Game>,
    /// The last turn whose draw step's draw the log has shown.
    drawn: u32,
    checkpoints: Vec<Checkpoint>,
    /// The line being followed.
    at: usize,
    /// For each engine player, the lands the log shows them playing in any
    /// game of the match: cards their deck has.
    lands: Vec<Vec<String>>,
    /// For each engine player, how many of each colour's mana symbols the
    /// spells they cast this game have, W U B R G.
    demand: Vec<[u32; 5]>,
    /// The triggered abilities on the stack a log line has shown, by their
    /// `seq`.
    matched: BTreeSet<u32>,
    /// The lines a choice was answered from before the replay reached
    /// them: "chooses to use", "declines to use", a card revealed.
    consumed: BTreeSet<usize>,
    /// The engine's replacement effects applied (`Game::replaced`) that a
    /// line has shown, by index.
    replaced: BTreeSet<usize>,
    /// The engine's damage prevented (`Game::prevented`) that a line has
    /// shown, by index.
    prevented: BTreeSet<usize>,
    /// The turn, and how many cards the log has shown going to the bottom
    /// of a library by an instruction in it.
    bottomed: (u32, u32),
    /// The turn, and how many tokens the log has shown created in it.
    created: (u32, u32),
    /// The turn, and how many shuffles by an instruction the log has
    /// shown in it.
    shuffled: (u32, u32),
    /// The turn, and how many cards the log has shown discarded in it by
    /// an instruction with no choice in it.
    discarded: (u32, u32),
    /// The turn, and how many permanents the log has shown returned to a
    /// hand in it.
    returned: (u32, u32),
    /// The turn, and how many cards the log has shown milled in it.
    milled: (u32, u32),
    /// The turn, and how many permanents the log has shown transform in
    /// it.
    transformed: (u32, u32),
    /// The lines followed as a counter put on or taken off for a mana
    /// ability's cost (`counter_cost_mana`), for `counter_mana_repeated`.
    counter_mana_lines: BTreeSet<usize>,
    /// The card cast as each "face-down creature #N", by N. Following the
    /// cast line again after going back to before it casts it again, so
    /// this is never put back.
    face_down: BTreeMap<u32, CardId>,
    /// The game's lines, for the choices a later line shows (a trigger's
    /// targets, the order triggers go on the stack).
    entries: Vec<Entry>,
    /// The line whose spell is cast in response to what is on the stack,
    /// gone back to when casting it after what it answers can't be
    /// followed.
    respond: Option<usize>,
}

type Followed = Result<(), Stop>;

impl Driver<'_> {
    fn game(&mut self) -> &mut Game {
        self.game.as_mut().expect("set up")
    }

    fn knew(&self) -> Knew {
        Knew {
            drawn: self.drawn,
            matched: self.matched.clone(),
            consumed: self.consumed.clone(),
            replaced: self.replaced.clone(),
            prevented: self.prevented.clone(),
            bottomed: self.bottomed,
            created: self.created,
            shuffled: self.shuffled,
            discarded: self.discarded,
            returned: self.returned,
            milled: self.milled,
            transformed: self.transformed,
            counter_mana_lines: self.counter_mana_lines.clone(),
            respond: self.respond,
            unseen: self.unseen.clone(),
            activated: self.activated.clone(),
            pick: self.pick,
            aim_pick: self.aim_pick,
            x_pick: self.x_pick,
            early: self.early,
            late: self.late,
            from_hand: self.from_hand,
            untapped: self.untapped,
            kept_untapped: self.kept_untapped.clone(),
            settle: self.settle,
            partial: self.partial,
            counted: self.counted.clone(),
            loyalty_shown: self.loyalty_shown.clone(),
            loyalty_lines: self.loyalty_lines.clone(),
        }
    }

    /// Put back what the replay knew of the log, with the game it knew it
    /// of.
    fn restore(&mut self, knew: Knew) {
        self.drawn = knew.drawn;
        self.matched = knew.matched;
        self.consumed = knew.consumed;
        self.replaced = knew.replaced;
        self.prevented = knew.prevented;
        self.bottomed = knew.bottomed;
        self.shuffled = knew.shuffled;
        self.created = knew.created;
        self.discarded = knew.discarded;
        self.returned = knew.returned;
        self.milled = knew.milled;
        self.transformed = knew.transformed;
        self.counter_mana_lines = knew.counter_mana_lines;
        self.respond = knew.respond;
        self.unseen = knew.unseen;
        self.activated = knew.activated;
        self.pick = knew.pick;
        self.aim_pick = knew.aim_pick;
        self.x_pick = knew.x_pick;
        self.early = knew.early;
        self.late = knew.late;
        self.from_hand = knew.from_hand;
        self.untapped = knew.untapped;
        self.kept_untapped = knew.kept_untapped;
        self.settle = knew.settle;
        self.partial = knew.partial;
        self.counted = knew.counted;
        self.loyalty_shown = knew.loyalty_shown;
        self.loyalty_lines = knew.loyalty_lines;
    }

    fn presumed_now(&self) -> usize {
        self.game.as_ref().map_or(0, |g| g.presumed().len())
    }

    /// Whether the log's player has left the engine's game (CR 800.4a).
    fn has_left(&self, p: log::Player) -> bool {
        let game = self.game.as_ref().expect("set up");
        game.player(self.seat(p)).has_left()
    }

    fn seat(&self, p: log::Player) -> PlayerId {
        self.seats[p.0 as usize]
    }

    /// The log's player in this seat.
    fn player_of(&self, seat: PlayerId) -> Option<log::Player> {
        self.seats
            .iter()
            .position(|s| *s == seat)
            .map(|k| log::Player(k as u8))
    }

    /// The name of the permanent a line names: a token's is the one the
    /// log gives it, "Goblin Token", which the engine names it too (CR
    /// 111.4), and a card's is its card's.
    fn permanent_name(&mut self, c: &log::Card) -> Result<String, Stop> {
        if c.is_token() {
            return Ok(c.name().to_string());
        }
        Ok(self.text(c.name())?.name)
    }

    fn text(&mut self, name: &str) -> Result<CardText, Stop> {
        if !self.named.contains_key(name) {
            let found = (self.cards)(name);
            self.named.insert(name.to_string(), found);
        }
        self.named[name]
            .clone()
            .ok_or_else(|| Stop::UnknownCard(name.to_string()))
    }

    /// The stop of a choice on the way being followed whose other ways no
    /// line can show (`Retry::Stop`) that explains why `line`, at `i`,
    /// can't be followed: a spell or ability its chooser can't pay for, or
    /// a land play never offered them, by the end of their next turn.
    fn unshown_explains(&self, stop: &Stop, line: &Event, i: usize) -> Option<Stop> {
        let by = match (stop, line) {
            (
                Stop::Diverged(Divergence::Unpayable { .. }),
                Event::Casts(log::Cast { player, .. }),
            )
            | (
                Stop::Diverged(Divergence::Unpayable { .. }),
                Event::Activates(log::Activation { player, .. }),
            )
            | (Stop::Diverged(Divergence::NeverOffered { .. }), Event::PlaysLand { player, .. }) => {
                self.seat(*player)
            }
            _ => return None,
        };
        self.checkpoints
            .iter()
            .rev()
            .flat_map(|cp| &cp.others)
            .find_map(|o| match o {
                Retry::Stop {
                    stop,
                    chooser,
                    after,
                    until,
                } if *chooser == by && *after < i && i < *until => Some(stop.clone()),
                _ => None,
            })
    }

    fn run(&mut self, m: &log::Match, g: &log::Game) -> End {
        if let Err(stop) = self.set_up(m, g) {
            // At the line it couldn't follow: 0, or an opening hand's card.
            return End::Stopped {
                entry: self.at,
                stop,
            };
        }
        let mut backtracks = 0;
        // The failure that got furthest, which is the one reported if no
        // other payment gets past it.
        // With the lands the log never names that its way relied on.
        let mut furthest: Option<WayStopped> = None;
        // How many of the checkpoints now kept the furthest way made too:
        // those below it were on its way, the rest are a later way's own.
        let mut shared = 0;
        // The furthest a way got before the engine refused to go on with a
        // card no one has named in a graveyard (`Back::Cards`): if every
        // other way diverged, this one may be the game's.
        let mut refused_at: Option<WayStopped> = None;
        // The furthest line a way couldn't follow that a choice on that
        // way whose other ways no line can show explains (`Retry::Stop`),
        // and that choice's stop: the game stops there by name if no way
        // gets further.
        let mut unshown_at: Option<(usize, Stop)> = None;
        let mut i = 0;
        while i < g.entries.len() {
            let entry = &g.entries[i];
            self.at = i;
            self.loyalty_line(i, entry);
            match self.follow(g, i, entry) {
                Ok(Next::Line(n)) => i = n,
                Ok(Next::Done) => {
                    self.presumed = self.presumed_now();
                    return End::Finished;
                }
                Err(stop) => {
                    let taps = |n: &str| self.may_trigger_on_tapping(n);
                    let Reasons {
                        triggers,
                        trigger,
                        tapped_trigger,
                        unpayable,
                        cards,
                        unseen_in_graveyard,
                    } = Reasons::of(&stop, &taps);
                    let refused = matches!(stop, Stop::Refused { .. } | Stop::Unfollowed { .. });
                    if unseen_in_graveyard && refused_at.as_ref().is_none_or(|f| i > f.0) {
                        refused_at = Some((
                            i,
                            stop.clone(),
                            self.trace.clone(),
                            self.unseen.clone(),
                            self.presumed_now(),
                        ));
                    }
                    if furthest.as_ref().is_none_or(|f| {
                        i > f.0 || i == f.0 && refused && matches!(f.1, Stop::Diverged(_))
                    }) {
                        furthest = Some((
                            i,
                            stop.clone(),
                            self.trace.clone(),
                            self.unseen.clone(),
                            self.presumed_now(),
                        ));
                        shared = self.checkpoints.len();
                    }
                    // Only a choice made earlier can make a later payment
                    // or play impossible, or lose the game early, so only
                    // then is it worth going back.
                    let retry = backtracks < self.budget;
                    if let Some(kept) = self.unshown_explains(&stop, &g.entries[i].event, i) {
                        if unshown_at.as_ref().is_none_or(|u| i > u.0) {
                            unshown_at = Some((i, kept));
                        }
                    }
                    // A way gone back to that stops before the furthest
                    // way's stop is one way of a later choice that failed,
                    // not proof that the earlier choices the furthest stop
                    // is reason to go back to are wrong: for the choices
                    // both ways made (below `shared`), that reason stands
                    // too. The choices this way made itself answer only
                    // for its own stop.
                    let own = Reasons {
                        triggers,
                        trigger,
                        tapped_trigger,
                        unpayable,
                        cards,
                        unseen_in_graveyard,
                    };
                    let far = furthest
                        .as_ref()
                        .filter(|f| f.0 > i)
                        .map(|f| Reasons::of(&f.1, &|n| self.may_trigger_on_tapping(n)));
                    let shared_now = shared;
                    // The latest choice that could have caused this; any
                    // after it are of a game gone back from.
                    let cause = |k: usize, b: Back| {
                        own.cause(b) || k < shared_now && far.is_some_and(|r| r.cause(b))
                    };
                    let top = |cps: &Vec<Checkpoint>| {
                        cps.last().is_some_and(|cp| !cause(cps.len() - 1, cp.back))
                    };
                    while top(&self.checkpoints) {
                        self.checkpoints.pop();
                    }
                    // A choice whose other ways no line can show is gone
                    // back past: its stop was kept above if it explains.
                    while let Some(Retry::Stop { .. }) = self
                        .checkpoints
                        .last()
                        .and_then(|cp| cp.others.first())
                        .cloned()
                    {
                        let cp = self.checkpoints.last_mut().expect("checked");
                        cp.others.remove(0);
                        if cp.others.is_empty() {
                            self.checkpoints.pop();
                        }
                        while top(&self.checkpoints) {
                            self.checkpoints.pop();
                        }
                    }
                    shared = shared.min(self.checkpoints.len());
                    // A stop kept for going back past isn't a way untried.
                    let untried = self
                        .checkpoints
                        .iter()
                        .any(|cp| cp.others.iter().any(|o| !matches!(o, Retry::Stop { .. })));
                    match self.checkpoints.last_mut().filter(|_| retry) {
                        Some(cp) => {
                            backtracks += 1;
                            let other = cp.others.remove(0);
                            let knew = cp.knew.clone();
                            let mut game = cp.game.clone();
                            let (entry, len, resume) = (cp.entry, cp.trace, cp.resume);
                            if cp.others.is_empty() {
                                self.checkpoints.pop();
                                shared = shared.min(self.checkpoints.len());
                            }
                            self.trace.truncate(len);
                            self.restore(knew);
                            let did = match other {
                                Retry::Respond => {
                                    self.respond = Some(entry);
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Early => {
                                    self.early = Some(entry);
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Late => {
                                    self.late = Some(entry);
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::FromHand => {
                                    self.from_hand = Some(entry);
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Settle(k) => {
                                    self.settle = Some((entry, k));
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Partial(left) => {
                                    self.partial = Some((entry, left));
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Untapped => {
                                    self.untapped = Some(entry);
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::KeepUntapped(o) => {
                                    self.kept_untapped.insert((entry, o));
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Pick(k) => {
                                    self.pick = Some((entry, k));
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Aim(k) => {
                                    self.aim_pick = Some((entry, k));
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::CyclingX(x) => {
                                    self.x_pick = Some((entry, x));
                                    self.game = Some(game);
                                    i = resume;
                                    continue;
                                }
                                Retry::Stop { .. } => unreachable!("gone back past above"),
                                Retry::Take(did) => Ok(did),
                                Retry::Pay(payment) => pay_with(&mut game, &payment)
                                    .map(|()| format!("paid again, {}", describe(&payment))),
                                Retry::Answer(answer, did) => {
                                    self.note_unseen(&answer);
                                    game.step(answer)
                                        .map(|_| format!("chose again: {did}"))
                                        .map_err(|_| Stop::Illegal {
                                            what: "an answer tried before".into(),
                                        })
                                }
                            };
                            match did {
                                Ok(did) => {
                                    self.trace.push(Traced { entry, did });
                                    self.game = Some(game);
                                    i = resume;
                                }
                                Err(_) => continue,
                            }
                        }
                        None => {
                            let (at, stop, trace, unseen, presumed) =
                                furthest.take().expect("recorded");
                            // A divergence is the engine's only if every
                            // way diverged: a way that left a card no one
                            // has named in a graveyard, which the engine
                            // refuses to go on with, may be the game's
                            // (Fact or Fiction's pile), and that refusal
                            // is what stops it, the divergence beside it.
                            // The stop of a choice gone back past that
                            // explains the furthest way's divergence, at a
                            // line of its chooser's in its window.
                            // The way that got furthest stopped at a line
                            // a hidden card put on it may explain.
                            let explained = match (&stop, unshown_at.take()) {
                                (Stop::Diverged(_), Some((line, kept))) if line == at => Some(kept),
                                _ => None,
                            };
                            let (end, trace, unseen, presumed) = match (stop, refused_at.take()) {
                                (Stop::Diverged(divergence), Some(refused)) if !untried => {
                                    let (entry, stop, trace, unseen, presumed) = refused;
                                    let diverged = MaskedDivergence {
                                        entry: at,
                                        divergence,
                                    };
                                    let end = End::Masked {
                                        entry,
                                        stop,
                                        diverged,
                                    };
                                    (end, trace, unseen, presumed)
                                }
                                // Every way diverged, one after a choice
                                // the log can't show the others of: the
                                // line is that choice's to explain, and
                                // the replay can't.
                                (Stop::Diverged(_), None) if explained.is_some() => {
                                    let stop = explained.expect("checked");
                                    (End::Stopped { entry: at, stop }, trace, unseen, presumed)
                                }
                                // Only a way tried and every way left
                                // untried tells a divergence from a search
                                // too big.
                                (Stop::Diverged(d), _) if untried => {
                                    let stop = Stop::GaveUp(d);
                                    (End::Stopped { entry: at, stop }, trace, unseen, presumed)
                                }
                                (stop, _) => {
                                    (End::Stopped { entry: at, stop }, trace, unseen, presumed)
                                }
                            };
                            self.trace = trace;
                            self.unseen = unseen;
                            self.presumed = presumed;
                            return end;
                        }
                    }
                }
            }
        }
        self.presumed = self.presumed_now();
        End::Finished
    }

    /// The players in turn order, who starts, and the mulligans the log
    /// shows, answered in the engine's order (CR 103.5): two players of a
    /// constructed game, or three or more of a Commander one (CR 903).
    fn set_up(&mut self, m: &log::Match, g: &log::Game) -> Followed {
        let n = m.players.len();
        let commander = m.is_commander();
        match (commander, n) {
            (false, 2) | (true, 3..) => {}
            // CR 903.7 has every Commander game start at 40 life, two
            // players too (CR 903.2), but a two-player room on Magic
            // Online may play Duel Commander's 20 or its own 1v1 total,
            // and no line of its logs says which.
            (true, 2) => return Err(Stop::Setup(SetupStop::TwoPlayerCommanderLife)),
            _ => return Err(Stop::Setup(SetupStop::Players(n))),
        }
        let other = |p: log::Player| log::Player(1 - p.0);
        // In a multiplayer game, a player who doesn't play first leaves
        // who does open.
        let chose = g.entries.iter().find_map(|e| match e.event {
            Event::PlaysFirst { player, first } if first || n == 2 => {
                Some(if first { player } else { other(player) })
            }
            _ => None,
        });
        let first = g.entries.iter().find_map(|e| match e.event {
            Event::TurnBegins(t) => Some(t),
            _ => None,
        });
        if first.is_some_and(|t| t.number != 1) {
            return Err(Stop::Setup(SetupStop::MidGame));
        }
        let first_turn = first.map(|t| t.active);
        // CR 103.8a: only the starting player skips a draw before a turn
        // line, when the log prints it early.
        let skipped = g
            .entries
            .iter()
            .take_while(|e| e.turn.is_none())
            .find_map(|e| match e.event {
                Event::Skips {
                    player,
                    step: log::Step::Draw,
                } => Some(player),
                _ => None,
            });
        let said: Vec<log::Player> = [chose, skipped, first_turn].into_iter().flatten().collect();
        let Some(&starter) = said.first() else {
            return Err(Stop::Setup(SetupStop::NoStarter));
        };
        if said.iter().any(|p| *p != starter) {
            return Err(Stop::Setup(SetupStop::StarterDisagrees));
        }
        if n == 2 {
            self.seats = vec![PlayerId(0); 2];
            self.seats[starter.0 as usize] = PlayerId(0);
            self.seats[other(starter).0 as usize] = PlayerId(1);
        } else {
            // Turn order is the first round of turns, the starting player's
            // first (CR 101.4, 103.1); a player out before their first turn
            // leaves their seat unknown.
            let mut order: Vec<log::Player> = Vec::new();
            for e in &g.entries {
                if let Event::TurnBegins(t) = e.event {
                    if t.number != 1 {
                        break;
                    }
                    if !t.extra && !order.contains(&t.active) {
                        order.push(t.active);
                    }
                }
            }
            if order.len() != n {
                return Err(Stop::Setup(SetupStop::TurnOrder));
            }
            if order[0] != starter {
                return Err(Stop::Setup(SetupStop::StarterDisagrees));
            }
            self.seats = vec![PlayerId(0); n];
            for (k, p) in order.iter().enumerate() {
                self.seats[p.0 as usize] = PlayerId(k as u8);
            }
        }
        self.lands = vec![Vec::new(); n];
        for e in m.games.iter().flat_map(|g| &g.entries) {
            if let Event::PlaysLand {
                player,
                card: Object::Card(c),
            } = &e.event
            {
                let seat = self.seat(*player).0 as usize;
                let lands = &mut self.lands[seat];
                if !lands.iter().any(|l| l == c.name()) {
                    lands.push(c.name().to_string());
                }
            }
        }
        self.demand = vec![[0; 5]; n];
        for e in &g.entries {
            if let Event::Casts(cast) = &e.event {
                if let Object::Card(c) = &cast.card {
                    let p = self.seat(cast.player).0 as usize;
                    if let Some(text) = (self.cards)(c.name()) {
                        for (k, symbol) in ["W", "U", "B", "R", "G"].iter().enumerate() {
                            self.demand[p][k] +=
                                text.mana_cost.matches(&format!("{symbol}}}")).count() as u32;
                        }
                    }
                }
            }
        }

        // Mulligans taken, and the London mulligan's bottoming checked.
        let mut taken = vec![0u32; n];
        let mut kept: Vec<Option<(u32, u32)>> = vec![None; n];
        for e in g.entries.iter().take_while(|e| e.turn.is_none()) {
            match e.event {
                Event::Mulligan { player, .. } => taken[self.seat(player).0 as usize] += 1,
                Event::Keeps {
                    player,
                    hand,
                    bottomed,
                } => kept[self.seat(player).0 as usize] = Some((hand, bottomed)),
                _ => {}
            }
        }
        // CR 103.5c: in a multiplayer game the first mulligan is free.
        let free = u32::from(n > 2);
        for p in 0..n {
            let london = match kept[p] {
                Some((hand, bottomed)) => {
                    bottomed == taken[p].saturating_sub(free)
                        && hand as usize + bottomed as usize == HAND_SIZE
                }
                // Still mulliganing when the game ended, or an older log
                // that doesn't say what anyone kept.
                None => taken[p] == 0 || first_turn.is_none(),
            };
            if !london {
                return Err(Stop::Setup(SetupStop::NotLondon));
            }
        }
        // A companion is revealed before the game (CR 702.139a), which the
        // log never prints; the line putting it into a hand names it.
        let mut companions: Vec<Option<CardText>> = vec![None; n];
        for e in &g.entries {
            if let Event::Activates(a) = &e.event {
                if let Some(name) = companion_put(a) {
                    let seat = self.seat(a.player).0 as usize;
                    // A card not in the index stops the game at its line,
                    // not before the first.
                    if let (None, Ok(text)) = (&companions[seat], self.text(name)) {
                        if game::is_companion(&text) {
                            companions[seat] = Some(text);
                        }
                    }
                }
            }
        }
        // Each player's commanders, as they chose them before the game (CR
        // 903.3), by seat.
        let mut commanders: Vec<Option<log::Commanders>> = vec![None; n];
        if commander {
            for e in g.entries.iter().take_while(|e| e.turn.is_none()) {
                if let Event::ChoosesCommander {
                    player,
                    commanders: cs,
                } = &e.event
                {
                    commanders[self.seat(*player).0 as usize] = Some(cs.clone());
                }
            }
        }
        let mut decks = Vec::new();
        let mut sizes = Vec::new();
        for (seat, companion) in companions.into_iter().enumerate() {
            let (commander, size) = if commander {
                let Some(cs) = &commanders[seat] else {
                    return Err(Stop::Setup(SetupStop::NoCommander));
                };
                let mut texts = Vec::new();
                for c in cs.cards() {
                    texts.push(self.text(c.name())?);
                }
                // CR 903.5a: a hundred cards, the commanders among them.
                (texts, COMMANDER_DECK_SIZE)
            } else {
                // A log that says how big each deck is (Arena's: 40 in
                // Limited) has it, by seat; the rest are `DECK_SIZE`.
                let p = self.player_of(PlayerId(seat as u8));
                let size = p
                    .and_then(|p| m.deck_sizes.as_ref()?.get(p.0 as usize).copied())
                    .unwrap_or(DECK_SIZE);
                (Vec::new(), size)
            };
            let hidden = size - commander.len();
            sizes.push(hidden);
            decks.push(DeckCards {
                commander,
                library: Vec::new(),
                hidden,
                companion,
            });
        }
        let mut game = Game::start(Setup {
            format: if commander {
                Format::Commander
            } else {
                Format::Constructed
            },
            decks,
            mulligans: true,
            seed: g.id,
        })
        .expect("the log's decks set up");
        // A card no one names in a graveyard is presumed to have no
        // ability that works there: the log would show it working (a
        // trigger's line, a play only it allows), and a line naming the
        // card there names it then.
        game.presume_graveyard_inert();
        let mut asked = vec![0u32; n];
        let mut begun: Vec<Vec<CardId>> = vec![Vec::new(); n];
        loop {
            let answer = match game.decision() {
                Decision::Mulligan { player, .. } => {
                    let p = player.0 as usize;
                    // The log ends before they keep: so does the setup.
                    if kept[p].is_none() && asked[p] == taken[p] && taken[p] > 0 {
                        break;
                    }
                    let take = asked[p] < taken[p];
                    asked[p] += take as u32;
                    // The hand kept is the opening hand: what the log
                    // puts onto the battlefield from it is named now
                    // (CR 103.6a).
                    if !take {
                        begun[p] = self.name_begun(g, &mut game, player)?;
                    }
                    Answer::Mulligan(take)
                }
                // The cards named stay in the hand.
                Decision::Bottom {
                    player,
                    count,
                    hand,
                } => Answer::Bottom(
                    hand.iter()
                        .copied()
                        .filter(|c| !begun[player.0 as usize].contains(c))
                        .take(count)
                        .collect(),
                ),
                Decision::OpeningHand { player, .. } => {
                    let named: Vec<CardId> = game
                        .player(player)
                        .hand()
                        .iter()
                        .copied()
                        .filter(|c| begun[player.0 as usize].contains(c))
                        .collect();
                    Answer::Begin(named)
                }
                _ => break,
            };
            game.step(answer)
                .expect("a mulligan answer the engine offered");
        }
        let did = if n == 2 {
            format!(
                "set up: {} starts; mulligans {} and {}; libraries of {} and {} hidden cards",
                m.players[starter.0 as usize], taken[0], taken[1], sizes[0], sizes[1]
            )
        } else {
            let list = |xs: &[u32]| {
                xs.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let sizes: Vec<u32> = sizes.iter().map(|s| *s as u32).collect();
            format!(
                "set up: {} starts, {n} players at {COMMANDER_LIFE} life (CR 903.7); mulligans {}; \
                 commanders in the command zone (CR 903.6); libraries of {} hidden cards (CR 903.5a)",
                m.players[starter.0 as usize],
                list(&taken),
                list(&sizes)
            )
        };
        self.trace.push(Traced { entry: 0, did });
        self.game = Some(game);
        Ok(())
    }

    /// The cards the log puts onto the battlefield from `p`'s opening hand
    /// or reveals from it before the first turn (CR 103.6a–b), named from
    /// its hidden cards; one the engine can't run is refused.
    fn name_begun(
        &mut self,
        g: &log::Game,
        game: &mut Game,
        p: PlayerId,
    ) -> Result<Vec<CardId>, Stop> {
        let names: Vec<(usize, String)> = g
            .entries
            .iter()
            .enumerate()
            .take_while(|(_, e)| e.turn.is_none())
            .filter_map(|(k, e)| match &e.event {
                Event::PutsOntoBattlefield {
                    player,
                    card,
                    attacking: None,
                } if self.seat(*player) == p => Some((k, card.name().to_string())),
                Event::Reveals {
                    player,
                    cards,
                    how: log::Reveal::OpeningHand,
                } if self.seat(*player) == p => match cards.as_slice() {
                    [card] => Some((k, card.name().to_string())),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let mut chosen = Vec::new();
        for (k, n) in names {
            self.at = k;
            let text = self.text(&n)?;
            let hand = game.player(p).hand().clone();
            let c = match hand.iter().find(|c| {
                !chosen.contains(*c) && game.card(**c).is_some_and(|t| t.name == text.name)
            }) {
                Some(c) => *c,
                None => {
                    let Some(c) = hand.iter().find(|c| game.card(**c).is_none()) else {
                        return Err(Stop::Diverged(Divergence::NotInHand { card: n }));
                    };
                    name_hidden(game, *c, text)?;
                    *c
                }
            };
            if let Some(r) = game.refusal(c) {
                return Err(Stop::Refused {
                    card: n,
                    node: r.node,
                    why: r.why,
                });
            }
            chosen.push(c);
        }
        self.at = 0;
        Ok(chosen)
    }

    fn did(&mut self, entry: usize, did: impl Into<String>) {
        self.trace.push(Traced {
            entry,
            did: did.into(),
        });
    }

    fn follow(&mut self, g: &log::Game, i: usize, entry: &Entry) -> Result<Next, Stop> {
        use Event::*;
        let unfollowed = |card: Option<&str>| Stop::Unfollowed {
            event: short(&entry.event),
            card: card.map(str::to_string),
        };
        match &entry.event {
            // Not game actions.
            Chat { .. }
            | Watching { .. }
            | Joined(_)
            | Left(_)
            | Disconnected(_)
            | VotesToEject { .. }
            | Notice(_)
            | Blank(_) => {}
            PlaysFirst { .. } | Mulligan { .. } | Keeps { .. } | ChoosesCommander { .. } => {
                self.did(i, "followed in the setup")
            }
            // CR 104.3a, 800.4a: in a multiplayer game a player who
            // concedes, or whom Magic Online puts out of it, leaves it and
            // the rest play on.
            Concedes(who) | LosesToInaction(who) | OutOfTime(who) | TimedOut(who)
                if self.seats.len() > 2 =>
            {
                let p = self.seat(*who);
                match self.game().concede(p) {
                    Ok(()) => self.did(i, "left the game (CR 104.3a, 800.4a)"),
                    Err(Unconceded::Left) => self.did(i, "had left the game already"),
                    Err(Unconceded::NotAtPriority) => {
                        return Err(unfollowed(None));
                    }
                }
            }
            // The line after a player's leaving, or their loss by the
            // rules the engine made already.
            Loses(who) | NowWatching(who) if self.seats.len() > 2 && self.has_left(*who) => {
                self.did(i, "has left the game (CR 800.4a)")
            }
            Loses(who) | LosesToCommanderDamage { player: who, .. } if self.seats.len() > 2 => {
                let commander = match &entry.event {
                    LosesToCommanderDamage { commander, .. } => Some(commander.name().to_string()),
                    _ => None,
                };
                self.lost_by_rules(*who, commander.as_deref())?;
                self.did(
                    i,
                    "lost the game by the rules and left it (CR 104.3b, 704.6c, 800.4a)",
                );
            }
            NowWatching(_) => return Err(Stop::Diverged(Divergence::StillInGame)),
            LosesToCommanderDamage { .. } => return Err(Stop::Diverged(Divergence::LogOver)),
            // CR 903.10a: what the log says the commander has dealt the
            // player, all of it, which the engine's count must be.
            CommanderDamage {
                player,
                total,
                owner,
                commander,
            } => {
                let did = self.commander_damage(*player, *total, *owner, commander.name())?;
                self.did(i, did);
            }
            TimedOut(_) => {
                self.did(i, "the game ends outside the rules");
                return Ok(Next::Done);
            }
            PutsOntoBattlefield { .. } if entry.turn.is_none() => self.did(
                i,
                "begun on the battlefield from the opening hand (CR 103.6a)",
            ),
            // A token the engine put onto the battlefield attacking, as the
            // line before created it, or a card its own trigger puts there
            // as it resolves (CR 508.4: Senu, Keen-Eyed Protector's "put it
            // onto the battlefield attacking", from exile).
            PutsOntoBattlefield {
                player,
                card,
                attacking: Some(log::Target::Player(q)),
            } => {
                let (p, q) = (self.seat(*player), self.seat(*q));
                let name = card.name();
                // A card, not a token another trigger created attacking
                // (Geist of Saint Traft's Angel), and a trigger of theirs
                // on top that puts a card from a hand attacking as it
                // resolves (Kinscaer Sentry's): the line is its, the card
                // one more attacker of that name, one already attacking
                // (the Sentry whose trigger it is) not the card put.
                let game = self.game();
                let top = match game.stack().back().filter(|_| !card.is_token()) {
                    Some(StackObject::Trigger {
                        seq, controller, ..
                    }) if *controller == p && game.top_puts_from_hand_attacking() => Some(*seq),
                    _ => None,
                };
                if let Some(seq) = top {
                    let before = self.attacking_named_count(p, q, name);
                    let turn = self.game().turn();
                    // Until it has resolved: off the stack, and what its
                    // resolution asks (its "may", the card) answered.
                    while self.game().turn() == turn
                        && (self
                            .game()
                            .stack()
                            .iter()
                            .any(|o| matches!(o, StackObject::Trigger { seq: s, .. } if *s == seq))
                            || !matches!(self.game().decision(), Decision::Priority { .. }))
                    {
                        self.pass()?;
                    }
                    if self.attacking_named_count(p, q, name) <= before {
                        return Err(Stop::Diverged(Divergence::NotEnteredAttacking {
                            card: name.to_string(),
                        }));
                    }
                    self.did(
                        i,
                        format!("{name} entered attacking as a trigger resolved (CR 508.4)"),
                    );
                    return Ok(Next::Line(i + 1));
                }
                if self.attacking_named(p, q, name) {
                    self.did(i, format!("{name} entered attacking (CR 508.4)"));
                    return Ok(Next::Line(i + 1));
                }
                let own = match self.game().stack().back() {
                    Some(StackObject::Trigger { source, seq, .. }) => {
                        let (source, seq) = (*source, *seq);
                        (self.name_of(source) == name).then_some(seq)
                    }
                    _ => None,
                };
                let Some(seq) = own else {
                    return Err(unfollowed(Some(name)));
                };
                while self
                    .game()
                    .stack()
                    .iter()
                    .any(|o| matches!(o, StackObject::Trigger { seq: s, .. } if *s == seq))
                {
                    self.pass()?;
                }
                if !self.attacking_named(p, q, name) {
                    return Err(Stop::Diverged(Divergence::NotEnteredAttacking {
                        card: name.to_string(),
                    }));
                }
                self.did(
                    i,
                    format!("{name} entered attacking as its trigger resolved (CR 508.4)"),
                );
            }
            Reveals {
                cards,
                how: log::Reveal::OpeningHand,
                ..
            } if entry.turn.is_none() && cards.len() == 1 => {
                self.did(i, "revealed from the opening hand (CR 103.6b)")
            }
            TurnBegins(t) => {
                if t.extra {
                    return Err(unfollowed(None));
                }
                let seat = self.seat(t.active);
                // A multiplayer game skips the turns of those who have
                // left (CR 800.4k), so the engine's count is the log's
                // turns so far, not one worked out from the number.
                let expected = if self.seats.len() == 2 {
                    2 * t.number - u32::from(seat == PlayerId(0))
                } else {
                    g.entries[..=i]
                        .iter()
                        .filter(|e| matches!(e.event, TurnBegins(_)))
                        .count() as u32
                };
                // Every stun counter the engine took off this turn the log
                // shows, before the next turn clears them.
                if let Some(card) = self.unlogged_stun(i) {
                    return Err(Stop::Diverged(Divergence::UnloggedReplacement { card }));
                }
                self.pass_to_turn(expected)?;
                if let Some(card) = self.unshown_replacement() {
                    return Err(Stop::Diverged(Divergence::UnloggedReplacement { card }));
                }
                let game = self.game();
                if game.active() != seat {
                    return Err(Stop::Diverged(Divergence::Turn {
                        log: expected,
                        engine: game.turn(),
                    }));
                }
                let step = game.step_now();
                self.did(i, format!("turn {expected} begins; at {step:?}"));
            }
            // CR 103.8a: the engine skips it too.
            Skips {
                player,
                step: log::Step::Draw,
            } => {
                let seat = self.seat(*player);
                let game = self.game();
                // CR 614.10: a permanent of theirs says to skip it
                // (Solitary Confinement).
                if game.active() == seat && game.skips_draw_step(seat) {
                    self.did(i, "skips their draw step, as a permanent says (CR 614.10)");
                    return Ok(Next::Line(i + 1));
                }
                if game.turn() != 1 || seat != PlayerId(0) {
                    return Err(Stop::Diverged(Divergence::Skip));
                }
                self.did(i, "the starting player skips their first draw (CR 103.8a)");
            }
            // Newer logs show the draw step's draw (CR 504.1).
            Draws {
                player,
                count: 1,
                with: None,
            } => {
                let p = self.seat(*player);
                self.draw_step(p)?;
                self.did(i, "drew in the draw step (CR 504.1)");
            }
            PlaysLand {
                player,
                card: Object::Card(card),
            } => {
                let p = self.seat(*player);
                let play = self.offered(p, card.name(), Kind::Land, false, false, None)?;
                self.act(Answer::Act(play))?;
                self.did(i, format!("played {}", card.name()));
            }
            // A permanent returned to pay an "unless" (`return_unless`),
            // read ahead as its instruction resolved.
            ReturnedToHand {
                card,
                from: log::Zone::Battlefield,
                ..
            } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(Some(card.name())));
                }
                return Ok(Next::Line(i + 1));
            }
            // An ability that returned it from the graveyard, which a line
            // before said it used (Squee's, CR 113.6m), or an instruction
            // that chose it there (Inspiration from Beyond's "return an
            // instant or sorcery card from your graveyard to your hand"):
            // it is in the engine's hand of that player once that
            // resolves.
            ReturnedToHand {
                card,
                owner,
                from: log::Zone::Graveyard,
            } => {
                let p = self.seat(*owner);
                let name = card.name();
                let has = |r: &Self| {
                    let game = r.game.as_ref().expect("set up");
                    game.player(p)
                        .hand()
                        .iter()
                        .any(|c| game.face_name(*c) == Some(name))
                };
                // Until it has resolved: the engine has taken it off the
                // stack by the time its "may" (CR 608.2d) or that player's
                // choice among the cards of their graveyard is asked. That
                // choice is the card the line names; with none of that
                // name among them, the line isn't followed.
                loop {
                    let game = self.game();
                    let chosen = match game.decision() {
                        Decision::ChooseAmong {
                            player,
                            cards,
                            n: 1,
                            ..
                        } if player == p
                            && cards.iter().all(|c| game.player(p).graveyard().contains(c)) =>
                        {
                            Some(
                                cards
                                    .iter()
                                    .copied()
                                    .find(|c| game.face_name(*c) == Some(name))
                                    .ok_or_else(|| unfollowed(Some(name)))?,
                            )
                        }
                        _ => None,
                    };
                    if let Some(c) = chosen {
                        self.act(Answer::Choose(vec![c]))?;
                        break;
                    }
                    if has(self)
                        || !(!self.game().stack().is_empty()
                            || matches!(self.game().decision(), Decision::May { .. }))
                    {
                        break;
                    }
                    self.pass()?;
                }
                if !has(self) {
                    return Err(unfollowed(Some(name)));
                }
                self.did(i, format!("returned {name} from the graveyard"));
                return Ok(Next::Line(i + 1));
            }
            Casts(cast) => {
                let Object::Card(card) = &cast.card else {
                    return Err(unfollowed(None));
                };
                // A suspended card cast as its last time counter is
                // removed, which its trigger's "may" read ahead (`may`).
                if self.consumed.contains(&i) || self.cast_suspended_later(cast) {
                    if !self.until_consumed(i)? {
                        return Err(Stop::Unfollowed {
                            event: "Casts a suspended card no trigger offers".into(),
                            card: Some(card.name().to_string()),
                        });
                    }
                    self.did(i, "cast without paying its mana cost (CR 702.62a)");
                    return Ok(Next::Line(i + 1));
                }
                // A card an instruction of the spell on top of the stack
                // casts as it resolves, which `cast_from_hand` reads this
                // line for (CR 608.2g: Electrodominance).
                if self.cast_by_resolving(cast) {
                    if !self.until_consumed(i)? {
                        return Err(Stop::Unfollowed {
                            event: "Casts a card by an instruction that offers none".into(),
                            card: Some(card.name().to_string()),
                        });
                    }
                    return Ok(Next::Line(i + 1));
                }
                // A card madness exiled is cast as its trigger resolves,
                // which `may` reads this line for; declined (a way back),
                // the line casts another card of its name.
                if self.cast_by_madness(cast) {
                    if !self.until_consumed(i)? {
                        return Err(Stop::Unfollowed {
                            event: "Casts a madness card no trigger offers".into(),
                            card: Some(card.name().to_string()),
                        });
                    }
                    self.did(i, "cast for its madness cost (CR 702.35a)");
                    return Ok(Next::Line(i + 1));
                }
                // Flashback, suspend, kicker, an alternative cost: the line
                // shows which, though older logs print nothing for
                // Fireblast's sacrifice. Of these, an alternative cost from
                // a hand or flashback from a graveyard is followed.
                let other = || Stop::Unfollowed {
                    event: "Casts other than from hand for its mana cost".into(),
                    card: Some(card.name().to_string()),
                };
                // "with kicker", "(with kicker) from the graveyard", "with
                // buyback": paid beside whichever cost the rest of the
                // line says.
                let mut via = cast.via.clone();
                let mut said = |paid: &str| match via.as_deref() {
                    Some(v) if v.contains(paid) => {
                        let rest = v
                            .replacen(&format!("({paid})"), "", 1)
                            .replacen(paid, "", 1);
                        let rest = rest.split_whitespace().collect::<Vec<_>>().join(" ");
                        via = (!rest.is_empty()).then_some(rest);
                        true
                    }
                    _ => false,
                };
                let optional = Optional {
                    kicked: said("with kicker"),
                    bought_back: said("with buyback"),
                };
                let text = self.text(card.name())?;
                let zones = self
                    .alternatives
                    .entry(text.name.clone())
                    .or_insert_with(|| Game::alternatives_of(&text))
                    .clone();
                // A line that says nothing of how is never sneak's, which
                // the log names (CR 702.190a).
                // Nor evoke's, which the log names too (CR 702.74a).
                // Nor one only when it isn't your turn (Force of Virtue's):
                // its line says "by exiling", or the line before it exiles
                // with the spell (`exiled_for`).
                let unsaid_from_hand =
                    zones.contains(&(CastFrom::Hand, CastWhen::AsItsType, false));
                // Snuff Out's 4 life, which no later line need show.
                let mut unsaid_life = false;
                let routes = match via.as_deref() {
                    // Most logs print nothing for Gush's alternative cost,
                    // but a line beside the cast shows what it returned;
                    // Steam Clean's return line is its own instruction.
                    None if unsaid_from_hand
                        && self.returned_for(i, cast.player, card.name()).is_some() =>
                    {
                        vec![Route::Alternative(CastFrom::Hand)]
                    }
                    // "exiles [Duress] with with [Skeletal Scrying]'s
                    // ability." before the cast: its additional cost's
                    // cards, "exile X cards from your graveyard", paid with
                    // its mana cost (CR 601.2h); with a hand alternative as
                    // well, either.
                    None if self.exiled_for(i, card.name())
                        && Game::additional_exiles(&text).map_err(|r| Stop::Refused {
                            card: card.name().to_string(),
                            node: r.node,
                            why: r.why,
                        })? =>
                    {
                        let mut routes = vec![Route::ManaCost];
                        if zones
                            .iter()
                            .any(|(z, _, named)| *z == CastFrom::Hand && !named)
                        {
                            routes.push(Route::Alternative(CastFrom::Hand));
                        }
                        routes
                    }
                    // "P1 exiles [Ball Lightning] with with [Pyrokinesis]'s
                    // ability." just before a cast line that says nothing of
                    // how: the card the alternative cost exiled (CR 118.9),
                    // whatever its condition (Force of Virtue's turn).
                    // With no alternative cost from a hand the engine
                    // runs, the cards it exiled would pay for nothing
                    // (an alternative cost left dormant, Spinning
                    // Darkness's from a graveyard), so it stops by name:
                    // the card's own refusal, if the engine refuses it. One
                    // the log names when it is paid (warp, evoke) isn't
                    // this one.
                    None if self.exiled_for(i, card.name()) => {
                        if !zones
                            .iter()
                            .any(|(z, _, named)| *z == CastFrom::Hand && !named)
                        {
                            Game::runs(&text).map_err(|r| Stop::Refused {
                                card: card.name().to_string(),
                                node: r.node,
                                why: r.why,
                            })?;
                            return Err(Stop::Unfollowed {
                                event: "a cast the line before pays for by exiling, by no \
                                        alternative cost from a hand the engine runs"
                                    .into(),
                                card: Some(card.name().to_string()),
                            });
                        }
                        vec![Route::Alternative(CastFrom::Hand)]
                    }
                    None if unsaid_from_hand => {
                        unsaid_life = Game::alternative_pays_life(&text);
                        vec![Route::ManaCost, Route::Alternative(CastFrom::Hand)]
                    }
                    None => vec![Route::ManaCost],
                    // Flashback and a card's own permission print the
                    // same words; the card says which it has, and one
                    // with both is a choice the log doesn't show.
                    Some("from the graveyard") => {
                        let permitted =
                            Game::casts_from_graveyard(&text).map_err(|r| Stop::Refused {
                                card: card.name().to_string(),
                                node: r.node,
                                why: r.why,
                            })?;
                        let flashback = zones.iter().any(|(z, _, _)| *z == CastFrom::Graveyard);
                        match (flashback, permitted) {
                            (true, true) => return Err(Stop::Unfollowed {
                                event:
                                    "Casts from the graveyard by flashback or its own permission"
                                        .into(),
                                card: Some(card.name().to_string()),
                            }),
                            (false, true) => vec![Route::FromGraveyard],
                            // Neither: a permanent's permission whose
                            // spells the card is, if its caster has one
                            // (Lurrus of the Dream-Den); a card with one of
                            // its own takes that, never used up, so which
                            // was used changes nothing later.
                            (false, false)
                                if self
                                    .game
                                    .as_ref()
                                    .expect("set up")
                                    .permission_fits(self.seat(cast.player), &text) =>
                            {
                                vec![Route::Permitted]
                            }
                            _ => vec![Route::Alternative(CastFrom::Graveyard)],
                        }
                    }
                    // "casts [Frantic Search] from the graveyard for its
                    // escape cost.": the escape a permanent grants it,
                    // the only escape the engine runs (CR 702.138a).
                    Some(ESCAPED) => vec![Route::Escape],
                    Some(v)
                        if v.starts_with("with Flashback") && v.ends_with("from the graveyard") =>
                    {
                        vec![Route::Alternative(CastFrom::Graveyard)]
                    }
                    Some(v)
                        if v.starts_with("by sacrificing ")
                            || v.starts_with("by exiling ")
                            || returns_to_pay(v) =>
                    {
                        vec![Route::Alternative(CastFrom::Hand)]
                    }
                    // "for its overload cost", some logs adding "using an
                    // alternate cost" (CR 702.96a): the card's own refusal
                    // first, then an overload the engine carries and never
                    // offers, by name. The engine casts it for the first
                    // hand alternative it offers, so a card with another
                    // stops by name too.
                    Some(
                        "for its overload cost" | "for its overload cost using an alternate cost",
                    ) => {
                        Game::runs(&text).map_err(|r| Stop::Refused {
                            card: card.name().to_string(),
                            node: r.node,
                            why: r.why,
                        })?;
                        if !Game::overloads(&text) {
                            let (_, dormant) = Game::reads(&text);
                            let why = dormant
                                .into_iter()
                                .find(|d| d.starts_with("overload"))
                                .unwrap_or_else(|| "overload".into());
                            return Err(Stop::Refused {
                                card: card.name().to_string(),
                                node: "keyword overload".into(),
                                why: format!(
                                    "the game carries overload and never offers it: {why}"
                                ),
                            });
                        }
                        if zones
                            .iter()
                            .filter(|(z, _, _)| *z == CastFrom::Hand)
                            .count()
                            > 1
                        {
                            return Err(Stop::Unfollowed {
                                event: "Casts for its overload cost beside another alternative \
                                        cost from a hand"
                                    .into(),
                                card: Some(card.name().to_string()),
                            });
                        }
                        vec![Route::Alternative(CastFrom::Hand)]
                    }
                    // "by paying {2U} with evoke" (CR 702.74a).
                    Some(v) if v.starts_with("by paying ") && v.ends_with(" with evoke") => {
                        vec![Route::Alternative(CastFrom::Hand)]
                    }
                    // "by paying {4} with warp" (CR 702.185a): the card's
                    // own refusal first, if the engine refuses it, then a
                    // warp it carries and never offers, or grants none of,
                    // by name. The engine casts it for the first hand
                    // alternative it offers, so a card with another stops
                    // by name too.
                    Some(v) if v.starts_with("by paying ") && v.ends_with(" with warp") => {
                        Game::runs(&text).map_err(|r| Stop::Refused {
                            card: card.name().to_string(),
                            node: r.node,
                            why: r.why,
                        })?;
                        let from_hand = zones
                            .iter()
                            .filter(|(z, _, _)| *z == CastFrom::Hand)
                            .count();
                        if !Game::warps(&text) {
                            let (_, dormant) = Game::reads(&text);
                            let why = dormant
                                .into_iter()
                                .find(|d| d.starts_with("warp"))
                                .unwrap_or_else(|| "warp granted by another card".into());
                            return Err(Stop::Refused {
                                card: card.name().to_string(),
                                node: "keyword warp".into(),
                                why: format!("the game carries warp and never offers it: {why}"),
                            });
                        }
                        if from_hand > 1 {
                            return Err(Stop::Unfollowed {
                                event: "Casts for its warp cost beside another alternative \
                                        cost from a hand"
                                    .into(),
                                card: Some(card.name().to_string()),
                            });
                        }
                        vec![Route::Alternative(CastFrom::Hand)]
                    }
                    // Snuff Out's "by paying 4 life", its alternative cost
                    // alone (CR 118.9).
                    Some(v)
                        if v.strip_prefix("by paying ")
                            .and_then(|r| r.strip_suffix(" life"))
                            .is_some_and(|n| n.parse::<u32>().is_ok()) =>
                    {
                        vec![Route::Alternative(CastFrom::Hand)]
                    }
                    // Other spells cast without paying a mana cost print
                    // the same words, so only a card of the player's the
                    // engine holds plotted is taken for one (CR 702.170d).
                    Some("without paying its mana cost")
                        if self.plotted_of(cast.player, card.name()) =>
                    {
                        vec![Route::Plotted]
                    }
                    Some(_) => return Err(other()),
                };
                let p = self.seat(cast.player);
                // A spell targeting a spell on the stack, or a permanent a
                // spell on the stack targets, answers it: it is cast
                // before what it answers resolves.
                let on_stack = cast.targets.iter().any(|a| self.targets_stack(&a.target));
                // "targeting Triggered ability from Goblin Lackey", or an
                // activated ability by its source's name unbracketed,
                // "targeting Rishadan Port": an ability on the stack.
                let at_ability = cast.targets.iter().any(|a| {
                    matches!(&a.target, log::Target::Named(n)
                        if n.starts_with("Triggered ability")
                            || n.starts_with("Activated ability")
                            || self.ability_on_stack(n))
                });
                let mut answers = cast
                    .targets
                    .iter()
                    .any(|a| self.targeted_on_stack(&a.target))
                    || at_ability
                    || self.respond == Some(i);
                // The log never says it was cast in response: it may have
                // been, if what follows says so (a trigger the spell on
                // the stack resolving first would have caused), and in
                // response to only what lies under the top of the stack,
                // the top resolved first: Cunning Nightbonder let resolve
                // to make the Brineborn Cutthroat cast next cheaper, under
                // it the Golos its caster's Mana Leak is cast at after.
                if !answers && !self.game().stack().is_empty() {
                    match self.partial {
                        Some((at, left)) if at == i && !on_stack => {
                            while self.game().stack().len() > left {
                                self.pass()?;
                            }
                            self.did(
                                i,
                                format!(
                                    "the stack resolved down to {left}, cast in response to the rest (CR 608.1)"
                                ),
                            );
                            answers = true;
                        }
                        _ => {
                            // Of a spell that answers one on it, what is
                            // above that resolves first by `Retry::Settle`.
                            let len = self.game().stack().len();
                            let partial = if on_stack { 0 } else { len - 1 };
                            let game = self.game().clone();
                            self.checkpoints.push(Checkpoint {
                                game,
                                entry: i,
                                trace: self.trace.len(),
                                resume: i,
                                others: std::iter::once(Retry::Respond)
                                    .chain((1..=partial).rev().map(Retry::Partial))
                                    .collect(),
                                knew: self.knew(),
                                back: Back::Triggers,
                            });
                        }
                    }
                }
                // What it answers may be under what was put on the stack
                // after it, which the log never says resolved: Polluted
                // Delta's ability, activated in response to a spell and let
                // resolve to find the Island that pays for the Force Spike
                // cast at the spell (CR 117.4, 608.1). Cast above it all
                // first, and if what follows can't then be followed, after
                // each more of it has resolved, the top first.
                let above = if on_stack || answers {
                    self.above_answered(&cast.targets)
                } else {
                    0
                };
                if above > 0 {
                    match self.settle {
                        Some((at, k)) if at == i => {
                            let len = self.game().stack().len();
                            while self.game().stack().len() > len - k {
                                self.pass()?;
                            }
                            self.did(
                                i,
                                format!("{k} of the stack above what it answers resolved first (CR 608.1)"),
                            );
                        }
                        _ => {
                            let game = self.game().clone();
                            self.checkpoints.push(Checkpoint {
                                game,
                                entry: i,
                                trace: self.trace.len(),
                                resume: i,
                                others: (1..=above).map(Retry::Settle).collect(),
                                knew: self.knew(),
                                back: Back::Triggers,
                            });
                        }
                    }
                }
                self.aim_alike(i, &cast.targets)?;
                // The first route that can be paid for; a line that names
                // none is cast for its mana cost if it can be, and for an
                // alternative cost the card has otherwise.
                let routes: Vec<Route> = routes
                    .into_iter()
                    .filter(|r| match r {
                        Route::ManaCost | Route::Plotted => true,
                        Route::Alternative(from) => zones.iter().any(|(z, _, _)| z == from),
                        Route::FromGraveyard | Route::Permitted | Route::Escape => true,
                    })
                    .collect();
                let Some((last, before)) = routes.split_last() else {
                    return Err(other());
                };
                let mut paid = None;
                for route in before {
                    let saved = (
                        self.game.clone(),
                        self.trace.len(),
                        self.checkpoints.len(),
                        self.knew(),
                    );
                    let tried =
                        self.cast_by(i, cast, card.name(), p, *route, optional, on_stack, answers);
                    match tried {
                        // CR 118.9: a line that says nothing of how, for a
                        // card whose alternative pays life its caster was
                        // offered too: either could be, and the life paid
                        // is never shown.
                        Ok(_)
                            if *route == Route::ManaCost
                                && unsaid_life
                                && self.alternative_beside =>
                        {
                            let (game, trace, checkpoints, knew) = saved;
                            self.game = game;
                            self.trace.truncate(trace);
                            self.checkpoints.truncate(checkpoints);
                            self.restore(knew);
                            return Err(Stop::Unfollowed {
                                event: "a cast that says nothing of paying life rather than its \
                                        mana cost, with both payable"
                                    .into(),
                                card: Some(card.name().to_string()),
                            });
                        }
                        Ok(how) => {
                            paid = Some(how);
                            break;
                        }
                        Err(Stop::Diverged(Divergence::Unpayable { .. })) => {
                            let (game, trace, checkpoints, knew) = saved;
                            self.game = game;
                            self.trace.truncate(trace);
                            self.checkpoints.truncate(checkpoints);
                            self.restore(knew);
                        }
                        Err(stop) => return Err(stop),
                    }
                }
                let paid = match paid {
                    Some(paid) => paid,
                    None => {
                        self.cast_by(i, cast, card.name(), p, *last, optional, on_stack, answers)?
                    }
                };
                self.did(i, format!("cast {}, {paid}", card.name()));
            }
            CastsFaceDown { player, .. } => {
                let p = self.seat(*player);
                let did = self.cast_face_down(i, p)?;
                self.did(i, did);
            }
            RevealsHidden {
                object: log::Hidden::FaceDown(n),
                card,
                ..
            } => {
                let did = self.reveal_face_down(*n, card.name())?;
                self.did(i, did);
            }
            TurnsFaceUp {
                player,
                object: log::Hidden::FaceDown(n),
            } => {
                let p = self.seat(*player);
                let did = self.turn_face_up(i, p, *n)?;
                self.did(i, did);
            }
            // Read ahead with another player's discard (`discard`).
            Discards { .. } if self.consumed.contains(&i) => {}
            Discards { player, cards } => {
                let p = self.seat(*player);
                // "discards [X]." then "cycles [X].": the discard is the
                // cost of its cycling (CR 702.29a).
                if let [Object::Card(c)] = cards.as_slice() {
                    let cycles = self.entries[i + 1..]
                        .iter()
                        .position(|e| !matches!(e.event, Chat { .. } | Watching { .. }))
                        .map(|k| i + 1 + k)
                        .filter(|j| {
                            matches!(&self.entries[*j].event,
                                Cycles { player: q, card } if q == player && card.name() == c.name())
                        });
                    if let Some(j) = cycles {
                        // A payment gone back to goes on after both lines.
                        self.cycle(p, c.name(), i, j, FromHand::Cycling)?;
                        for k in i..=j {
                            self.did(k, format!("cycled {} (CR 702.29a)", c.name()));
                        }
                        return Ok(Next::Line(j + 1));
                    }
                    // "discards [Steel Wrecking Ball]." then "activates an
                    // ability of [Steel Wrecking Ball] (Destroy target
                    // artifact.)": the discard is the cost of the card's
                    // ability that functions only in its hand (CR 113.6m).
                    let activates = self.entries[i + 1..]
                        .iter()
                        .position(|e| !matches!(e.event, Chat { .. } | Watching { .. }))
                        .map(|k| i + 1 + k)
                        .and_then(|j| match &self.entries[j].event {
                            Activates(a)
                                if a.player == *player
                                    && matches!(&a.card, Object::Card(x) if x.name() == c.name()) =>
                            {
                                Some((j, a.ability.clone(), a.targets.clone()))
                            }
                            _ => None,
                        });
                    let activates = match activates {
                        Some((j, said, targets)) => self
                            .hand_ability_said(c.name(), &said)?
                            .map(|n| (j, n, targets)),
                        None => None,
                    };
                    if let Some((j, n, targets)) = activates {
                        self.cycle(p, c.name(), i, j, FromHand::Discarding(n, &targets))?;
                        for k in i..=j {
                            self.did(
                                k,
                                format!(
                                    "activated {}'s ability from the hand (CR 113.6m)",
                                    c.name()
                                ),
                            );
                        }
                        return Ok(Next::Line(j + 1));
                    }
                    // "discards [Masticore]." then "activates an ability of
                    // [Survival of the Fittest]": the discard is that
                    // ability's cost, which the engine doesn't pay yet, and
                    // never what is resolving. Bomat Courier's "Discard
                    // your hand" prints a line for each card before it.
                    let mut run = false;
                    // This line and the discards of theirs after it.
                    let mut lines = 1;
                    let after = self.entries[i + 1..].iter().find(|e| match &e.event {
                        Chat { .. } | Watching { .. } => false,
                        Discards { player: q, cards } if q == player && cards.len() == 1 => {
                            run = true;
                            lines += 1;
                            false
                        }
                        _ => true,
                    });
                    // "discards [Island]." twice, then "casts [Forbid] with
                    // buyback": the last as many as its buyback discards
                    // are its cost (CR 702.27a), paid as that line casts it
                    // (`pay_cards`).
                    let after = after.cloned();
                    let buyback_discards = match after.as_ref().map(|e| &e.event) {
                        Some(Casts(c))
                            if c.player == *player
                                && c.via.as_deref().is_some_and(|v| v.contains("with buyback")) =>
                        {
                            match &c.card {
                                Object::Card(x) => self
                                    .text(x.name())
                                    .ok()
                                    .and_then(|t| Game::buyback_discards(&t)),
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    if buyback_discards.is_some_and(|n| lines <= n as usize) {
                        self.did(
                            i,
                            "discarded to pay for the buyback of the spell cast after",
                        );
                        return Ok(Next::Line(i + 1));
                    }
                    let next = after.and_then(|e| match &e.event {
                        Activates(a) if a.player == *player => match &a.card {
                            Object::Card(x) => Some(x.name().to_string()),
                            _ => None,
                        },
                        _ => None,
                    });
                    // A run of them only for a cost of the whole hand.
                    let said = if run { "Discard your hand" } else { "Discard" };
                    let costs_a_discard = |t: &CardText| {
                        matches!(&t.oracle, crate::deck::Oracle::OneFace(_))
                            && t.rules_text().lines().any(|l| {
                                l.split_once(':')
                                    .is_some_and(|(cost, _)| cost.contains(said))
                            })
                    };
                    let paid_by = match next {
                        Some(n) => self.text(&n).is_ok_and(|t| costs_a_discard(&t)),
                        None => false,
                    };
                    if paid_by {
                        // Paid as the next line activates it (`pay_cards`).
                        self.did(
                            i,
                            "discarded to pay for the ability the next line activates",
                        );
                        return Ok(Next::Line(i + 1));
                    }
                }
                // A discard instead of a permanent entering, read ahead
                // as it entered (`discard_to_enter`).
                // Or paying an "unless" (`discard_unless`), which says so.
                if self.until_consumed(i)? {
                    return Ok(Next::Line(i + 1));
                }
                // A resolving spell or ability's: a card chosen from a
                // revealed hand, or cards the player chooses.
                match self.until_choice()? {
                    Decision::ChooseFromHand { whose, .. } if whose == p => {
                        return self.hand_choice(g, i, p)
                    }
                    Decision::Discard { player, .. } if player == p => {
                        return self.discard(g, i, p)
                    }
                    // Another's asked first (CR 101.4): their line later,
                    // or a divergence (`discard`).
                    Decision::Discard { .. }
                        if self
                            .game()
                            .each_discarding()
                            .is_some_and(|c| c.contains(&p)) =>
                    {
                        return self.discard(g, i, p)
                    }
                    _ => {}
                }
                // Discarded by an instruction with no choice in it, which
                // the engine must have discarded this turn.
                let turn = self.game().turn();
                let seen = if self.discarded.0 == turn {
                    self.discarded.1
                } else {
                    0
                } + cards.len() as u32;
                if seen <= self.game().discarded() {
                    self.discarded = (turn, seen);
                    self.did(i, "discarded by the instruction (CR 701.9a)");
                    return Ok(Next::Line(i + 1));
                }
                let game = self.game();
                // CR 514.1: only the active player with more than seven
                // cards discards in cleanup; any other discard is a cost
                // (cycling) or an effect the engine doesn't run.
                if game.active() != p || game.player(p).hand().len() <= HAND_SIZE {
                    let card = cards.iter().find_map(|c| match c {
                        Object::Card(c) => Some(c.name()),
                        _ => None,
                    });
                    return Err(unfollowed(card));
                }
                return self.discard(g, i, p);
            }
            Concedes(_) | LosesToInaction(_) | OutOfTime(_) => {
                self.did(i, "the game ends outside the rules");
                return Ok(Next::Done);
            }
            Wins(who) | Loses(who) => {
                let won = match &entry.event {
                    Wins(_) => self.seat(*who),
                    _ if self.seats.len() == 2 => PlayerId(1 - self.seat(*who).0),
                    // A loss the rest of a multiplayer game goes on after is
                    // followed above.
                    _ => unreachable!("a multiplayer loss is followed by its own arm"),
                };
                // The log stops printing as the game ends, so what was on
                // the stack and ended it is never shown resolving (the
                // last of two Razorkin Needlehead triggers): it resolves
                // now, down to the game's end or an empty stack, and an
                // attack the log shows deals its combat damage.
                let turn = self.game().turn();
                loop {
                    let game = self.game();
                    let fighting =
                        !game.attacks().is_empty() && game.step_now() < Step::EndOfCombat;
                    match game.decision() {
                        Decision::Over(Outcome::Won(p)) if p == won => {
                            self.did(i, "the game ends by the rules (CR 104.2a)");
                            return Ok(Next::Done);
                        }
                        Decision::Over(_) => break,
                        Decision::Priority { .. }
                            if game.stack().is_empty() && !fighting || game.turn() != turn =>
                        {
                            break
                        }
                        _ => {
                            if self.pass().is_err() {
                                break;
                            }
                        }
                    }
                }
                return Err(Stop::Diverged(Divergence::LogOver));
            }
            // CR 116.2g: a companion put into its owner's hand, which the
            // log prints as an ability cast from it.
            Activates(a) if companion_put(a).is_some() => {
                let p = self.seat(a.player);
                let name = companion_put(a).expect("a companion's line");
                let did = self.companion(i, p, name)?;
                self.did(i, did);
            }
            // "(Eternalize {2GG})": embalm or eternalize from the
            // activator's graveyard, which the engine offers.
            Activates(a) if self.copies_from_graveyard(a) => {
                let p = self.seat(a.player);
                let Object::Card(card) = &a.card else {
                    unreachable!("only a card's line copies from a graveyard")
                };
                let name = card.name().to_string();
                let did = self.copy_from_graveyard(i, p, &name)?;
                self.did(i, did);
            }
            // "activates an ability of [Eternal Dragon] ( Return this card
            // from your graveyard to your hand.)": the only ability the
            // card has, which functions only in its owner's graveyard.
            Activates(a) if self.activates_from_graveyard(a) => {
                let p = self.seat(a.player);
                let Object::Card(card) = &a.card else {
                    unreachable!("only a card's line activates from a graveyard")
                };
                let name = card.name().to_string();
                let did = self.activate_from_graveyard(i, p, &name, &a.targets)?;
                self.did(i, did);
            }
            Activates(a) => {
                let Object::Card(card) = &a.card else {
                    return Err(unfollowed(None));
                };
                // "(Eternalize {2GG})": a keyword the engine carries and
                // never offers (`hand_keyword`'s, dormant by its bare name)
                // is refused by name, where looking for it would only go
                // back over earlier choices.
                let said = a.ability.trim_start().to_lowercase();
                let dormant = self.text(card.name()).ok().and_then(|t| {
                    Game::dormant_of(&t)
                        .into_iter()
                        .find(|d| said.starts_with(&format!("{d} ")))
                });
                if let Some(k) = dormant {
                    return Err(Stop::Refused {
                        card: card.name().to_string(),
                        node: format!("keyword {k}"),
                        why: format!("the game carries {k} and never offers it yet"),
                    });
                }
                let p = self.seat(a.player);
                // An ability targeting a spell, or of a permanent a spell
                // or ability on the stack targets, answers it: activated
                // before it resolves (Mogg Fanatic sacrificed to Seal of
                // Fire's damage).
                let game = self.game.as_ref().expect("set up");
                let at_spells = game.permanents().values().any(|perm| {
                    game.card(perm.card).is_some_and(|t| t.name == card.name())
                        && game.activation_targets_the_stack(perm.card)
                });
                let on_stack = at_spells && a.targets.iter().any(|t| self.targets_stack(&t.target))
                    || self.targeted_on_stack(&log::Target::Object(a.card.clone()))
                    || self.respond == Some(i);
                // Or in response to what is on the stack, as a spell may
                // be, if what follows says so: a cost that can't be paid
                // once it has resolved (Grim Lavamancer's mana, after
                // Rishadan Port's ability taps the land).
                if !on_stack && !self.game().stack().is_empty() {
                    let game = self.game().clone();
                    self.checkpoints.push(Checkpoint {
                        game,
                        entry: i,
                        trace: self.trace.len(),
                        resume: i,
                        others: vec![Retry::Respond],
                        knew: self.knew(),
                        back: Back::Triggers,
                    });
                }
                // The ability's text, which the log may print after its
                // last target, where it reads as that target's note.
                // And the cost the line before shows paid, which tells
                // Psychatog's two "+1/+1" abilities apart.
                let quiet = |e: &Entry| matches!(e.event, Chat { .. } | Watching { .. });
                let paid = match (0..i)
                    .rev()
                    .find(|j| !quiet(&self.entries[*j]))
                    .map(|j| &self.entries[j].event)
                {
                    Some(Exiles {
                        by: Some(log::ExiledBy::Source(log::Source::Card(s))),
                        ..
                    }) if s.name() == card.name() => Some("Exile cards from your graveyard"),
                    Some(Discards { player, .. }) if *player == a.player => Some("Discard a card"),
                    _ => None,
                };
                let said = std::iter::once(a.ability.as_str())
                    .chain(a.targets.iter().filter_map(|t| t.note.as_deref()))
                    .collect::<Vec<_>>()
                    .join(" ");
                // One activated in its controller's combat with nothing to
                // answer may have been activated after combat damage, which
                // the log never prints: Mogg Fanatic attacking, then
                // sacrificed for the last point of damage. Tried when the
                // game the log ends doesn't (CR 510.2, 511.1).
                let game = self.game.as_ref().expect("set up");
                let turn = game.turn();
                if !on_stack
                    && game.active() == p
                    && !game.attacks().is_empty()
                    && game.step_now() < Step::EndOfCombat
                    && game.stack().is_empty()
                {
                    if self.late == Some(i) {
                        while self.game().step_now() < Step::EndOfCombat
                            && self.game().turn() == turn
                        {
                            self.pass()?;
                        }
                    } else {
                        let game = self.game().clone();
                        self.checkpoints.push(Checkpoint {
                            game,
                            entry: i,
                            trace: self.trace.len(),
                            resume: i,
                            others: vec![Retry::Late],
                            knew: self.knew(),
                            back: Back::Unplayable,
                        });
                    }
                }
                self.resolve_what_its_cost_exiles(i, card.name())?;
                self.aim_alike(i, &a.targets)?;
                let activation = self.activation(p, card.name(), &said, paid, on_stack)?;
                self.loyalty_paid(i, card.name(), &activation, a.x)?;
                if self.game().discards_hand(&activation) {
                    self.name_discarded_hand(i, p)?;
                }
                self.tap_what_a_return_uncounts(i, card.name())?;
                self.tap_what_an_untap_targets(i, &activation, &a.targets)?;
                self.act(Answer::Act(Action::Activate(activation)))?;
                // CR 602.2b, 601.2b: a modal one's mode, the one the line
                // quotes after "choosing" or prints as its text, by the
                // bullets of the ability's own Oracle line.
                if let Decision::AbilityMode { modes, .. } = self.game().decision() {
                    self.ability_mode(&activation, a, &modes, card.name())?;
                }
                // An {X} in its cost: the X the line prints (CR 107.3a).
                if let Decision::AnnounceX { .. } = self.game().decision() {
                    let Some(x) = a.x else {
                        return Err(Stop::Unfollowed {
                            event: "Activates without the X its cost announces".into(),
                            card: Some(card.name().to_string()),
                        });
                    };
                    self.act(Answer::X(x))?;
                }
                let paid = match self.game().decision() {
                    Decision::Targets { .. }
                    | Decision::Pay { .. }
                    | Decision::PayCards { .. }
                    | Decision::Sacrifice { .. }
                    | Decision::TapForCost { .. }
                    | Decision::ReturnToHand { .. } => {
                        format!(", {}", self.aim_and_pay(i, &a.targets, card.name())?)
                    }
                    _ if !a.targets.is_empty() => {
                        return Err(Stop::Diverged(Divergence::Targets {
                            card: card.name().to_string(),
                        }))
                    }
                    _ => String::new(),
                };
                self.did(i, format!("activated {}'s ability{paid}", card.name()));
            }
            // "Search your library for an enchantment card, reveal it":
            // the card the search finds, which the line names. A search
            // resolving before it that reveals nothing (Viridian
            // Emissary's) is answered as the log never shows it.
            Reveals {
                player,
                cards,
                how: log::Reveal::Plain,
            } if cards.len() == 1 => {
                let p = self.seat(*player);
                let turn = self.game().turn();
                let known = loop {
                    // A card looked at and revealed by a resolving
                    // instruction (Delver of Secrets's), named as the
                    // engine asks (`reveal`), which read this line ahead.
                    if self.consumed.contains(&i) {
                        break None;
                    }
                    let game = self.game();
                    match game.decision() {
                        Decision::Search {
                            player,
                            known,
                            reveals: true,
                            ..
                        } if player == p => break Some(known),
                        Decision::May { card, .. } if game.reveals_looked_at(card) => {
                            self.pass()?
                        }
                        // The card revealed shows the search's "may" taken
                        // (Goblin Matron's).
                        Decision::May { player, card, .. }
                            if player == p && game.may_search_revealing(card) =>
                        {
                            self.act(Answer::May(true))?
                        }
                        Decision::Reveal { .. } if game.looked_at_revealed() => self.pass()?,
                        // Revealed until a card is found, a line a card:
                        // `reveal_until` reads this one and those after.
                        Decision::RevealUntil { player, .. } if player == p => self.pass()?,
                        Decision::Search {
                            player,
                            filter,
                            goes,
                            known,
                            hidden,
                            reveals: false,
                        } => self.search(player, &filter, goes, known, hidden)?,
                        Decision::Priority { .. }
                            if !game.stack().is_empty() && game.turn() == turn =>
                        {
                            self.pass()?
                        }
                        _ => return Err(unfollowed(Some(cards[0].name()))),
                    }
                };
                match known {
                    None => self.did(i, "the card revealed (CR 701.20a)"),
                    Some(known) => {
                        let text = self.text(cards[0].name())?;
                        let game = self.game();
                        let library = game.player(p).library().clone();
                        let found = match known
                            .iter()
                            .find(|c| game.card(**c).is_some_and(|t| t.name == text.name))
                        {
                            Some(c) => Found::Card(*c),
                            None => match library.iter().find(|c| game.card(**c).is_none()) {
                                Some(c) => Found::Hidden(*c, Box::new(text)),
                                None => return Err(Stop::Diverged(Divergence::Unfound)),
                            },
                        };
                        self.act(Answer::Find(found))?;
                        self.did(
                            i,
                            format!("found {}, revealed (CR 701.23a)", cards[0].name()),
                        );
                    }
                }
            }
            // CR 701.23b: the search the ability on the stack makes finds
            // nothing.
            FailsToFind { player, .. } => {
                let p = self.seat(*player);
                let turn = self.game().turn();
                loop {
                    let game = self.game();
                    match game.decision() {
                        Decision::Search { player, .. } if player == p => break,
                        Decision::Priority { .. }
                            if !game.stack().is_empty() && game.turn() == turn =>
                        {
                            self.pass()?
                        }
                        _ => return Err(unfollowed(None)),
                    }
                }
                self.act(Answer::Find(Found::Nothing))?;
                self.did(i, "found nothing (CR 701.23b)");
            }
            Attacked {
                defender: log::Defender::Player(d),
                attackers: log::Attackers::Seen(attackers),
            } => {
                // CR 508.1b: attacking more than one player, the log prints
                // a line for each defending player, one after another, and
                // they are one declaration.
                let mut groups = vec![(self.seat(*d), attackers.clone())];
                while let Some(Attacked {
                    defender: log::Defender::Player(d),
                    attackers: log::Attackers::Seen(a),
                }) = g.entries.get(i + groups.len()).map(|e| &e.event)
                {
                    let q = self.seat(*d);
                    if groups.iter().any(|(p, _)| *p == q) {
                        break;
                    }
                    groups.push((q, a.clone()));
                }
                let mut names = Vec::new();
                let mut defenders = Vec::new();
                for (defender, attackers) in &groups {
                    for a in attackers {
                        names.push(self.called(a)?);
                        defenders.push(*defender);
                    }
                }
                let turn = self.game().turn();
                let (can, must) = loop {
                    let game = self.game();
                    // A spell still on the stack may add a combat (CR 500.8).
                    let none_to_come = !game.attackers_to_come() && game.stack().is_empty();
                    if game.turn() != turn || none_to_come {
                        return Err(Stop::Diverged(Divergence::NeverOffered {
                            what: "an attack".into(),
                        }));
                    }
                    match game.decision() {
                        Decision::Attackers { can, must, .. } => break (can, must),
                        Decision::Priority { .. } => self.act(Answer::Act(Action::Pass))?,
                        _ => self.pass()?,
                    }
                };
                let game = self.game.as_ref().expect("set up");
                let mut declared: Vec<(ObjectId, PlayerId)> = Vec::new();
                for (n, defender) in names.iter().zip(&defenders) {
                    let Some(a) = can.iter().find(|id| {
                        !declared.iter().any(|(x, _)| x == *id) && is_called(game, id, n)
                    }) else {
                        return Err(Stop::Diverged(Divergence::NeverOffered {
                            what: format!("attack with {n}"),
                        }));
                    };
                    declared.push((*a, *defender));
                }
                self.stays_home(&must, &declared)?;
                self.act(Answer::Attack(declared))?;
                if let Decision::Exert { player, can } = self.game().decision() {
                    self.exert(player, can)?;
                }
                let names: Vec<String> = names.iter().map(ToString::to_string).collect();
                if let Decision::PayAttack { player, owed, .. } = self.game().decision() {
                    self.pay_attack(player, owed, &names[0])?;
                }
                self.did(i, format!("attacked with {}", names.join(", ")));
                if groups.len() > 1 {
                    for k in i + 1..i + groups.len() {
                        self.did(k, "attacked in the same declaration (CR 508.1b)");
                    }
                    return Ok(Next::Line(i + groups.len()));
                }
            }
            // Read with the blocks around it (`blocks_ahead`).
            StopsBlocking(c) => self.did(
                i,
                format!(
                    "{}'s block was taken back before blockers were declared",
                    c.name()
                ),
            ),
            Blocks {
                blocker: b @ (Object::Card(_) | Object::Hidden(_)),
                attacker: a @ (Object::Card(_) | Object::Hidden(_)),
            } => {
                let turn = self.game().turn();
                loop {
                    let game = self.game();
                    if let Decision::Blockers { .. } = game.decision() {
                        self.pass()?;
                        break;
                    }
                    // Declared already, by the line before: a second block
                    // line passes no priority, or combat damage would be
                    // dealt before it is checked.
                    if game.turn() != turn || game.step_now() >= Step::DeclareBlockers {
                        break;
                    }
                    self.pass()?;
                }
                let (bn, an) = (self.called(b)?, self.called(a)?);
                if self.taken_back(i) {
                    self.did(i, format!("{bn} blocking {an} was taken back"));
                } else {
                    let game = self.game();
                    if !game
                        .blocks()
                        .iter()
                        .any(|(x, y)| is_called(game, x, &bn) && is_called(game, y, &an))
                    {
                        return Err(Stop::Diverged(Divergence::NeverOffered {
                            what: format!("{bn} blocking {an}"),
                        }));
                    }
                    self.did(i, format!("{bn} blocks {an}"));
                }
            }
            // The opponent chosen for a gift as the spell is cast (CR
            // 702.174a), which the cast line after it says again and the
            // engine is answered with there (`cast_by`).
            Chooses {
                player,
                choice: log::Choice::Player(q),
                by: Some(log::Source::Card(by)),
            } => {
                let next = g.entries[i + 1..]
                    .iter()
                    .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }));
                let promised = next.is_some_and(|e| {
                    matches!(&e.event, Event::Casts(c)
                        if c.player == *player
                            && c.gift == Some(*q)
                            && matches!(&c.card, Object::Card(c) if c.name() == by.name()))
                });
                if !promised {
                    return Err(unfollowed(Some(by.name())));
                }
                self.did(
                    i,
                    "the opponent chosen for its gift, cast next (CR 702.174a)",
                );
            }
            // The cards exiled one per card type, as the engine asks
            // (`exile_one_per_type`), which reads this line ahead.
            Chooses {
                player: q,
                choice: log::Choice::Word(_),
                by: None,
            } if matches!(self.game().decision(),
                Decision::ExileOnePerType { player, .. } if player == self.seat(*q)) =>
            {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(None));
                }
                self.did(
                    i,
                    "exiled them, each for a card type of its own (CR 205.2a)",
                );
            }
            // The cards chosen from among cards in a graveyard, as the
            // engine asks (`choose_public`), which reads this line ahead.
            Chooses {
                player: q,
                choice: log::Choice::Word(w),
                by: None,
            } if w.ends_with("'s ability")
                // Read ahead already, as the "may" before it was.
                && (self.consumed.contains(&i)
                    || matches!(self.game().decision(),
                        Decision::ChooseMatching { player, cards, .. }
                            if player == self.seat(*q) && self.all_in_graveyards(player, &cards))) =>
            {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(None));
                }
                self.did(i, "chose them from among the cards milled (CR 701.17c)");
            }
            // A coin flip's call, its side up and who won, as the engine
            // asks (`flip_coin`), which reads these lines ahead.
            Chooses {
                choice: log::Choice::Word(w),
                by: None,
                ..
            } if coin_side(w).is_some() => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(None));
                }
                self.did(i, format!("called {w} (CR 705.2)"));
            }
            Flips { .. } | FlipResult { .. } => {
                if !self.until_consumed(i)? {
                    return Err(Stop::Unfollowed {
                        event: "a coin flip".into(),
                        card: None,
                    });
                }
                self.did(i, "the coin flipped (CR 705.2)");
            }
            // A creature type chosen as a permanent enters, as the engine
            // asks (`choose_type`), which reads this line ahead.
            Chooses {
                choice: log::Choice::Word(w),
                by: Some(_),
                ..
            } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(None));
                }
                self.did(i, format!("chose {w} (CR 614.12a)"));
            }
            // A colour chosen as an instruction resolves, as the engine
            // asks (`choose_color`), which reads this line ahead.
            Chooses {
                choice: log::Choice::Word(w),
                by: None,
                ..
            } if ["white", "blue", "black", "red", "green"]
                .iter()
                .any(|c| c.eq_ignore_ascii_case(w)) =>
            {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(None));
                }
                self.did(i, format!("chose {w} (CR 105.4)"));
            }
            // A card brought from outside the game as a wish resolves, as
            // the engine asks (`bring_from_outside`), which reads this line
            // ahead. A line no wish consumes isn't followed.
            Chooses {
                choice: log::Choice::Word(w),
                by: None,
                ..
            } if self.text(w).is_ok() => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(Some(w)));
                }
                self.did(i, format!("chose {w} from outside the game (CR 400.11b)"));
            }
            // The card named for a resolving instruction (CR 201.4), named
            // as the engine asks (`choose_name`), which reads this line
            // ahead.
            Names { name, .. } => {
                if !self.until_consumed(i)? {
                    return Err(Stop::Unfollowed {
                        event: "Names".into(),
                        card: Some(name.clone()),
                    });
                }
                self.did(i, format!("named {name} (CR 201.4)"));
            }
            // A stun counter taken off instead of a permanent untapping,
            // which the engine did as it would untap (CR 122.1d): each such
            // line this turn for the card is one the engine took off.
            RemovesCounters { player, counters } if stun_counter(counters).is_some() => {
                let name = stun_counter(counters).expect("matched in the guard");
                let p = self.seat(*player);
                let lines = self.stun_lines(i + 1, p, name);
                // An untap ability on the stack ("Untap this creature.")
                // resolves first, as the line comes once it has.
                let turn = self.game().turn();
                while lines > self.unstunned(p, name) {
                    let game = self.game();
                    if game.turn() != turn
                        || game.stack().is_empty()
                        || !matches!(game.decision(), Decision::Priority { .. })
                    {
                        return Err(unfollowed(Some(name)));
                    }
                    self.pass()?;
                }
                self.did(
                    i,
                    format!("a stun counter came off {name} instead of untapping (CR 122.1d)"),
                );
            }
            // Suspend's upkeep trigger resolving: the time counter comes off (CR
            // 702.62a).
            RemovesCounters { player, counters } if self.time_counters(*player, counters) => {
                let p = self.seat(*player);
                let did = self.remove_time_counter(p, counters)?;
                self.did(i, did);
            }
            // A +N loyalty ability's cost, which the log prints before the
            // line activating it (CR 606.4): that line checks it is the
            // cost of the ability the engine activates. A −N's is taken off
            // as the next arm's are.
            PutsCounters { player, counters } if self.pays_loyalty(i, *player, counters) => {
                self.did(
                    i,
                    "the loyalty cost of the ability the next line activates (CR 606.4)",
                );
            }
            // Counters taken off to pay for the ability the next line
            // activates of the card they are on (Triskelion's), taken off
            // as it is paid (CR 602.2b).
            RemovesCounters { counters, .. }
                if counters.iter().all(|c| {
                    matches!(&c.on, log::Target::Object(Object::Card(card))
                        if self.activates_next(i, card.name()))
                }) && !counters.is_empty() =>
            {
                self.did(i, "removed to pay for the ability the next line activates");
            }
            // Counters taken off by the instruction of an ability of the
            // permanent they are on, on top of the stack: Thing in the
            // Ice's "remove an ice counter from this creature" resolving.
            RemovesCounters { counters, .. } if self.own_ability_on_top(counters).is_some() => {
                self.removed_by_own_ability(counters)?;
                self.did(i, "the counters came off as its ability resolved");
            }
            // Energy paid as a spell resolves, which `pay_energy` reads
            // for the amount (CR 107.14). Only once the engine asks for
            // it: energy paid as a cost is printed before its cast or
            // activation, and is no line this arm reads.
            RemovesCounters { player, counters }
                if !counters.is_empty()
                    && counters
                        .iter()
                        .all(|c| c.kind == "energy" && matches!(c.on, log::Target::Player(_)))
                    && (self.consumed.contains(&i)
                        || matches!(self.game().decision(),
                            Decision::PayEnergy { player: q, .. } if q == self.seat(*player))) =>
            {
                if !self.until_consumed(i)? {
                    return Err(Stop::Unfollowed {
                        event: "energy counters removed from a player".into(),
                        card: None,
                    });
                }
                self.did(i, "the energy paid (CR 107.14)");
            }
            // A counter taken off as a mana ability's cost (Gemstone Mine),
            // which the log prints as it is activated.
            RemovesCounters { player, counters } => {
                let p = self.seat(*player);
                if self.counter_cost_mana(p, counters, true)?.is_none() {
                    return Err(unfollowed(None));
                }
                self.did(i, "a mana ability's counter removed (CR 602.2b)");
            }
            // Echo paid, as the engine asks (`pay_unless`), which reads
            // this line ahead.
            PaysEcho { card, .. } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(Some(card.name())));
                }
                self.did(i, format!("paid {}'s echo (CR 702.30a)", card.name()));
            }
            UsesAbility { card, .. } => {
                // The "may" it answers is answered as the engine asks
                // (`may`), which reads this line ahead.
                if !self.until_consumed(i)? {
                    return Err(unfollowed(Some(card.name())));
                }
                self.did(i, format!("answered {}'s \"may\" (CR 608.2d)", card.name()));
            }
            // A card revealed from a library by a resolving instruction,
            // named as the engine asks (`reveal`), which reads this line
            // ahead.
            // Vendilion Clique's "If you do, that player reveals the chosen
            // card, puts it on the bottom of their library": the card
            // chosen from a hand looked at (CR 701.20e, 608.2d), which the
            // log names only here. A hidden card of that hand is named as
            // it.
            Reveals {
                player,
                cards,
                how: log::Reveal::ToBottom,
            } if cards.len() == 1 => {
                let p = self.seat(*player);
                let name = cards[0].name().to_string();
                match self.until_choice()? {
                    Decision::ChooseFromHand {
                        whose,
                        then: lower::HandChoice::Chosen(_),
                        ..
                    } if whose == p => {}
                    _ => return Err(unfollowed(Some(&name))),
                }
                let text = self.text(&name)?;
                let game = self.game();
                let hand = game.player(p).hand().clone();
                let known = hand
                    .iter()
                    .find(|c| game.card(**c).is_some_and(|k| k.name == text.name));
                let c = match known {
                    Some(c) => *c,
                    None => {
                        let Some(c) = hand.iter().find(|c| game.card(**c).is_none()) else {
                            return Err(Stop::Diverged(Divergence::NotInHand { card: name }));
                        };
                        name_hidden(game, *c, text)?;
                        *c
                    }
                };
                self.act(Answer::Pick(Some(c)))?;
                self.did(
                    i,
                    "the card chosen from the hand looked at, revealed and put on the bottom (CR 701.20e, 701.20a)",
                );
            }
            Reveals {
                player,
                how: log::Reveal::With(log::Source::Card(by)),
                cards,
            } => {
                if !self.until_consumed(i)? {
                    // A hand of one revealed to the instruction resolving,
                    // printed without its count (`hand_choice`).
                    if let [_] = cards.as_slice() {
                        let p = self.seat(*player);
                        // Duress's discard only: a hand looked at (`Chosen`)
                        // or exiled from prints otherwise.
                        if let Decision::ChooseFromHand {
                            whose,
                            then: lower::HandChoice::Discard,
                            ..
                        } = self.until_choice()?
                        {
                            let resolving = self.game().resolving().map(|c| self.name_of(c));
                            if whose == p && resolving.as_deref() == Some(by.name()) {
                                return self.hand_choice(g, i, p);
                            }
                        }
                    }
                    let card = cards.first().map(|c| c.name().to_string());
                    return Err(Stop::Unfollowed {
                        event: format!("Reveals with {}", by.name()),
                        card,
                    });
                }
                self.did(i, "the card revealed (CR 701.20a)");
            }
            // A library an instruction shuffled ("You may have that player
            // shuffle"), which the engine must have shuffled this turn.
            Shuffles(_) => {
                self.until_choice()?;
                let turn = self.game().turn();
                let seen = if self.shuffled.0 == turn {
                    self.shuffled.1
                } else {
                    0
                } + 1;
                if seen > self.game().shuffled() {
                    return Err(unfollowed(None));
                }
                self.shuffled = (turn, seen);
                self.did(i, "shuffled by the instruction (CR 701.24a)");
            }
            // Sylvan Library's "pay 4 life or put the card on top of your
            // library", one line for each card, read ahead as it is asked.
            KeepsCards { .. }
            | PutsInLibrary {
                cards: log::Moved::Unseen(1),
                end: log::End::Top,
                by: None,
                ..
            } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(None));
                }
                self.did(i, "answered a choice read ahead (CR 119.4, 701.25a)");
            }
            // A surveil's cards, read ahead as it is asked (`surveil`).
            PutsInGraveyard { cards, .. } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(cards.first().map(|c| c.name())));
                }
            }
            PutsInLibrary {
                cards: log::Moved::Unseen(_),
                end: log::End::Top,
                by: None,
                ..
            } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(None));
                }
            }
            // Cards exiled from a graveyard to pay for the ability the
            // next line activates (Grim Lavamancer's), named as it is paid
            // (`pay_cards`).
            // CR 702.62a, 116.2f: suspend, a special action.
            Exiles {
                player,
                cards,
                by: Some(log::ExiledBy::Suspend(n)),
            } if cards.len() == 1 => {
                let p = self.seat(*player);
                let did = self.suspend(i, p, cards[0].name(), *n)?;
                self.did(i, did);
            }
            // CR 723.3a, 723.3c: a permanent became prepared, the line
            // naming its prepare spell: the engine's copy of it is made,
            // the stack resolved down to it. This line is the game's
            // `k`th preparing that spell, so it wants `k` copies made.
            Prepares { card, spell } => {
                let k = self.entries[..=i]
                    .iter()
                    .filter(|e| matches!(&e.event, Prepares { spell: s, .. } if s == spell))
                    .count();
                self.until_prepared(spell, k)?;
                let game = self.game();
                let made = game.prepare_copies_made(spell);
                // One the engine made that no line shows.
                if made > k {
                    return Err(Stop::Diverged(Divergence::Unlogged {
                        what: format!("a copy of {spell}"),
                    }));
                }
                if made < k {
                    // The stack resolved and still no copy: the engine's
                    // game disagrees. Stopped at a choice on the way, the
                    // replay hasn't followed it there.
                    let resolved = game.stack().is_empty()
                        || matches!(game.decision(), Decision::Priority { .. });
                    return Err(if resolved {
                        Stop::Diverged(Divergence::NeverOffered {
                            what: format!("prepare {spell}"),
                        })
                    } else {
                        Stop::Unfollowed {
                            event: "Prepares after a choice resolving the stack".into(),
                            card: Some(card.name().to_string()),
                        }
                    });
                }
                self.did(i, format!("a copy of {spell} made in exile (CR 723.3c)"));
            }
            // CR 702.170a, 116.2k: plot, a special action only in its
            // owner's main phase, so the turn's player's; the line names
            // nobody.
            Plotted(card) => {
                let Some(turn) = &entry.turn else {
                    return Err(unfollowed(Some(card.name())));
                };
                let p = self.seat(turn.active);
                let did = self.plot(i, p, card.name())?;
                self.did(i, did);
            }
            // The time counters suspend put on the card it exiled.
            PutsCounters { player, counters } if self.time_counters(*player, counters) => {
                self.did(i, "the time counters suspend put on it (CR 702.62a)");
            }
            // CR 702.185a: "exiles [Red Tiger Mechan] with its own
            // ability.", warp's delayed trigger of that card on the stack:
            // what is on the stack resolves until it is a warped card in
            // exile, and one the engine leaves elsewhere is a divergence.
            Exiles {
                cards,
                by: Some(log::ExiledBy::Itself),
                ..
            } if cards.len() == 1 && !self.warp_exiling(cards[0].name()).is_empty() => {
                let name = cards[0].name().to_string();
                // Which of them the line's is, the log doesn't say.
                let [c] = self.warp_exiling(&name)[..] else {
                    return Err(Stop::Unfollowed {
                        event: "Exiles one of several cards of a name with warp".into(),
                        card: Some(name),
                    });
                };
                self.until_made(|g| g.is_warped(c))?;
                if !self.game().is_warped(c) {
                    return Err(Stop::Diverged(Divergence::NotWarped { card: name }));
                }
                self.did(i, format!("exiled {name} with warp (CR 702.185a)"));
            }
            // Blazing Shoal's card exiled to pay for it, named as it is
            // paid (`pay_cards`). Magic Online sometimes names the
            // caster's opponent as the one exiling, so the cast's line
            // says whose.
            Exiles {
                by: Some(log::ExiledBy::Source(log::Source::Card(c))),
                ..
            } if self.casts_next(i, c.name()) => {
                self.did(i, "exiled to pay for the spell the next line casts");
            }
            // Magic Online sometimes names the activator's opponent as
            // the one exiling, so the activation's line says whose.
            Exiles {
                by: Some(log::ExiledBy::Source(log::Source::Card(c))),
                ..
            } if self.activates_next(i, c.name()) => {
                self.did(i, "exiled to pay for the ability the next line activates");
            }
            // Permanents returned to a hand by a cost or an instruction,
            // which the engine must have returned this turn, each in its
            // owner's hand now.
            ReturnsToHand {
                player,
                cards,
                with: log::Source::Card(c),
            } if self
                .entries
                .get(i + 1..)
                .and_then(|rest| {
                    rest.iter()
                        .position(|e| !matches!(e.event, Chat { .. } | Watching { .. }))
                })
                .is_some_and(|k| {
                    matches!(&self.entries[i + 1 + k].event,
                        Casts(cast) if cast.player == *player
                            && cast.via.as_deref().is_none_or(returns_to_pay)
                            && matches!(&cast.card, Object::Card(d) if d.name() == c.name()))
                }) =>
            {
                // The cost of the spell the next line casts, paid as it is
                // cast (Gush).
                let _ = cards;
                self.did(i, "returned to pay for the spell the next line casts");
            }
            // The cost of the ability the next line activates, paid as it
            // is activated (Quirion Ranger's Forest), which names what it
            // returns (`return_to_hand`).
            ReturnsToHand {
                with: log::Source::Card(c),
                ..
            } if self.activates_next(i, c.name()) => {
                self.did(i, "returned to pay for the ability the next line activates");
            }
            // "[Delver of Secrets] transforms into [Insectile
            // Aberration].": what resolves until the engine has transformed
            // one more permanent this turn, which is the one the line
            // names, its other face up (CR 701.27a).
            Transforms { to, .. } => {
                let turn = self.game().turn();
                let seen = if self.transformed.0 == turn {
                    self.transformed.1
                } else {
                    0
                } + 1;
                while self.game().transformed() < seen {
                    let game = self.game();
                    let passing = game.turn() == turn
                        && match game.decision() {
                            Decision::Priority { .. } => !game.stack().is_empty(),
                            Decision::May { .. }
                            | Decision::CollectEvidence { .. }
                            | Decision::Reveal { .. }
                            | Decision::RevealUntil { .. }
                            | Decision::Targets { .. }
                            | Decision::Order { .. }
                            | Decision::TriggerMode { .. }
                            | Decision::PayUnless { .. }
                            | Decision::MayPayX { .. }
                            | Decision::PayEnergy { .. }
                            | Decision::FlipCoin { .. } => true,
                            _ => false,
                        };
                    if !passing {
                        return Err(unfollowed(Some(to.name())));
                    }
                    self.pass()?;
                }
                let game = self.game();
                if !game
                    .permanents()
                    .values()
                    .any(|perm| game.face_name(perm.card) == Some(to.name()))
                {
                    return Err(unfollowed(Some(to.name())));
                }
                self.transformed = (turn, seen);
                self.did(i, format!("transformed into {} (CR 701.27a)", to.name()));
            }
            // "P mills [X] and [Y].": what resolves until the engine has
            // milled as many more cards this turn as the log has named,
            // a stack object at a time. They are the cards the line names
            // (CR 701.17a), in whatever order: each the engine knows
            // takes a name of its own, the hidden ones the rest.
            Mills {
                player,
                cards: log::Moved::Seen(cards),
            } => {
                let p = self.seat(*player);
                let turn = self.game().turn();
                let before = if self.milled.0 == turn {
                    self.milled.1
                } else {
                    0
                };
                let seen = before + cards.len() as u32;
                while (self.game().milled().len() as u32) < seen {
                    let game = self.game();
                    let passing = game.turn() == turn
                        && match game.decision() {
                            Decision::Priority { .. } => !game.stack().is_empty(),
                            Decision::May { .. }
                            | Decision::CollectEvidence { .. }
                            | Decision::Targets { .. }
                            | Decision::Order { .. }
                            | Decision::TriggerMode { .. }
                            | Decision::PayUnless { .. }
                            | Decision::MayPayX { .. }
                            | Decision::PayEnergy { .. }
                            | Decision::FlipCoin { .. } => true,
                            _ => false,
                        };
                    if !passing {
                        // Milled some, but fewer than the log: the engine
                        // disagrees. None at all: a mill it hasn't made.
                        let milled = game.milled().len() as u32;
                        return Err(if milled > before {
                            Stop::Diverged(Divergence::Milled { card: None })
                        } else {
                            unfollowed(cards.first().map(|c| c.name()))
                        });
                    }
                    self.pass()?;
                }
                if self.game().milled().len() as u32 > seen {
                    return Err(Stop::Diverged(Divergence::Milled { card: None }));
                }
                let milled: Vec<CardId> = self
                    .game()
                    .milled()
                    .iter()
                    .skip(before as usize)
                    .copied()
                    .collect();
                let mut texts = Vec::new();
                for c in cards {
                    texts.push(self.text(c.name())?);
                }
                let game = self.game();
                let mut left: Vec<Option<CardText>> = texts.into_iter().map(Some).collect();
                let mut hidden = Vec::new();
                for c in milled {
                    if game.owner(c) != p {
                        return Err(Stop::Diverged(Divergence::Milled {
                            card: game.card(c).map(|t| t.name.clone()),
                        }));
                    }
                    let Some(name) = game.card(c).map(|t| t.name.clone()) else {
                        hidden.push(c);
                        continue;
                    };
                    let Some(k) = left
                        .iter()
                        .position(|t| t.as_ref().is_some_and(|t| t.name == name))
                    else {
                        return Err(Stop::Diverged(Divergence::Milled { card: Some(name) }));
                    };
                    left[k] = None;
                }
                for (c, text) in hidden.into_iter().zip(left.into_iter().flatten()) {
                    name_milled(game, c, text)?;
                }
                // A card then put onto the battlefield from among them,
                // which no line names (`put_public`): chosen here, before
                // the lines after, which may come after it has entered.
                // Gone back to, this line is followed again, so what it
                // has milled is counted only after.
                if matches!(self.game().decision(),
                    Decision::ChooseMatching { player, cards, enters: true, .. }
                        if self.all_in_graveyards(player, &cards))
                {
                    self.pass()?;
                }
                self.milled = (turn, seen);
                self.did(i, format!("{} milled (CR 701.17a)", cards.len()));
            }
            // "P returns no cards to their owner's hand with [Sword of
            // Light and Shadow]'s ability.": an "up to" return that chose
            // none (CR 115.6). One spell or ability of that source's
            // resolves, unless the "may" line just before resolved it,
            // and the engine has returned no more this turn than the log.
            ReturnsToHand {
                cards,
                with: log::Source::Card(c),
                ..
            } if cards.is_empty() => {
                let turn = self.game().turn();
                let seen = if self.returned.0 == turn {
                    self.returned.1
                } else {
                    0
                };
                let called = |game: &Game, card: &CardId| {
                    game.card(*card).is_some_and(|t| t.is_called(c.name()))
                };
                let on_stack = |game: &Game| {
                    game.stack()
                        .iter()
                        .filter(|o| match o {
                            StackObject::Trigger { source, .. }
                            | StackObject::Ability { source, .. } => called(game, source),
                            StackObject::Spell { card, .. } => called(game, card),
                            // No card's: speed's ability has no source.
                            StackObject::Speed { .. } => false,
                        })
                        .count()
                };
                let waiting = on_stack(self.game());
                // With none of it waiting, it resolved as the "chooses to
                // use [X]'s ability" line just before answered its "may".
                let used_just_before = self.entries[..i]
                    .iter()
                    .rev()
                    .find(|e| !matches!(e.event, Event::Chat { .. }))
                    .is_some_and(|e| {
                        matches!(&e.event, Event::UsesAbility { card, uses: true, .. } if card.name() == c.name())
                    });
                let game = self.game();
                if waiting == 0
                    && !(used_just_before && game.last_resolved().is_some_and(|r| called(game, &r)))
                {
                    return Err(unfollowed(Some(c.name())));
                }
                while waiting > 0
                    && on_stack(self.game()) == waiting
                    && self.game().turn() == turn
                    && matches!(self.game().decision(), Decision::Priority { .. })
                {
                    self.pass()?;
                }
                let game = self.game();
                if on_stack(game) == waiting && waiting > 0
                    || game.resolving().is_some_and(|r| called(game, &r))
                    || game.returned() != seen
                {
                    return Err(unfollowed(Some(c.name())));
                }
                self.did(i, "returned nothing (CR 115.6)");
            }
            ReturnsToHand { cards, .. } if !cards.is_empty() => {
                self.until_choice()?;
                let turn = self.game().turn();
                let seen = if self.returned.0 == turn {
                    self.returned.1
                } else {
                    0
                } + cards.len() as u32;
                let game = self.game();
                let in_hands = cards.iter().all(|c| {
                    let wanted = cards.iter().filter(|d| d.name() == c.name()).count();
                    game.players()
                        .iter()
                        .map(|p| {
                            p.hand()
                                .iter()
                                .filter(|h| game.card(**h).is_some_and(|t| t.is_called(c.name())))
                                .count()
                        })
                        .sum::<usize>()
                        >= wanted
                });
                if seen > game.returned() || !in_hands {
                    return Err(unfollowed(cards.first().map(|c| c.name())));
                }
                self.returned = (turn, seen);
                self.did(i, format!("{} returned to a hand", cards.len()));
            }
            // A permanent a spell put on the bottom or on top of its
            // owner's library, the line naming both (Condemn's, Azorius
            // Charm's): the stack resolves until the card of a permanent
            // of that name is newly at that end of a library, and stops
            // where the spell has left the stack without it. Only a
            // permanent's card counts, since the top of a library changes
            // with any draw or search resolved on the way.
            PutsInLibrary {
                cards: log::Moved::Seen(cards),
                end: end @ (log::End::Bottom | log::End::Top),
                by: Some(log::Source::Card(by)),
                ..
            } if cards.len() == 1 => {
                let name = cards[0].name().to_string();
                let top = match end {
                    log::End::Top => true,
                    log::End::Bottom => false,
                    log::End::Beneath(_) => unreachable!("only the top or the bottom"),
                };
                let ends = |game: &Game| -> Vec<Option<CardId>> {
                    (0..game.players().len())
                        .map(|q| {
                            let library = game.player(PlayerId(q as u8)).library();
                            if top {
                                library.front().copied()
                            } else {
                                library.back().copied()
                            }
                        })
                        .collect()
                };
                let permanents: Vec<CardId> = {
                    let game = self.game();
                    game.permanents()
                        .values()
                        .map(|p| p.card)
                        .filter(|c| game.card(*c).is_some_and(|t| t.is_called(&name)))
                        .collect()
                };
                let before = ends(self.game());
                loop {
                    let game = self.game.as_ref().expect("set up");
                    let called =
                        |c: &CardId, n: &str| game.card(*c).is_some_and(|t| t.is_called(n));
                    if ends(game).iter().zip(&before).any(|(now, was)| {
                        now != was && now.is_some_and(|c| permanents.contains(&c))
                    }) {
                        break;
                    }
                    // Or its owner's choice still asked, the spell
                    // resolving.
                    let there = matches!(game.decision(),
                        Decision::TopOrBottom { card, .. } if called(&card, by.name()))
                        || game.stack().iter().any(|o| {
                            matches!(o, StackObject::Spell { card, .. } if called(card, by.name()))
                        });
                    if !there {
                        return Err(Stop::Diverged(Divergence::PutInLibrary { card: name }));
                    }
                    self.pass()?;
                }
                let at = if top { "on top of" } else { "on the bottom of" };
                self.did(
                    i,
                    format!(
                        "{name} put {at} its owner's library by {} (CR 400.3)",
                        by.name()
                    ),
                );
            }
            // Cards an instruction put on the bottom, which the engine
            // must have put there this turn.
            PutsInLibrary {
                cards: log::Moved::Unseen(n),
                end: log::End::Bottom,
                by: None,
                ..
            } => {
                self.until_choice()?;
                let turn = self.game().turn();
                let seen = if self.bottomed.0 == turn {
                    self.bottomed.1
                } else {
                    0
                } + n;
                if seen > self.game().bottomed() {
                    return Err(unfollowed(None));
                }
                self.bottomed = (turn, seen);
                self.did(
                    i,
                    format!("{n} put on the bottom by the instruction (CR 401.4)"),
                );
            }
            // Energy counters on a player: what a spell or ability on
            // the stack gave them as it resolved (CR 107.14).
            PutsCounters { counters, .. }
                if !counters.is_empty()
                    && counters
                        .iter()
                        .all(|c| c.kind == "energy" && matches!(c.on, log::Target::Player(_))) =>
            {
                self.energy_line(i, counters)?;
            }
            // Poison counters on a player: the toxic creatures' combat
            // damage this turn, which the log prints after the attack
            // and before any line of the turn's second main phase.
            PutsCounters { player, counters }
                if !counters.is_empty()
                    && counters
                        .iter()
                        .all(|c| matches!(c.on, log::Target::Player(_))) =>
            {
                self.poison_line(i, *player, counters)?;
            }
            // What a resolving spell or ability did: checked once what is
            // on the stack this turn resolves, against the permanent of
            // that name with the most of those counters.
            PutsCounters { player, counters } => {
                let p = self.seat(*player);
                self.loyalty_from_now(counters)?;
                // A counter put as a mana ability's cost (Wall of Roots's
                // -0/-1), which the log prints as it is activated: the
                // mana floats until what it pays for is cast.
                let mut activated = self.counter_mana(p, counters)?;
                let mut named = Vec::new();
                if activated.is_none() {
                    // What resolves on the stack this turn until the
                    // counters are there, and no further: a second trigger
                    // waiting is the next line's.
                    named = self.named_permanents(counters)?;
                    let turn = self.game().turn();
                    while self.counters_missing(counters)?.is_some() {
                        // The counters can leave what they went on dead
                        // to state-based actions before anyone has
                        // priority (CR 704.5f): it had them as it last
                        // existed, and a trigger of its dying is the
                        // next line's.
                        if self.died_with(counters, &named)? {
                            break;
                        }
                        named = self.named_permanents(counters)?;
                        let game = self.game();
                        let passing = game.turn() == turn
                            && match game.decision() {
                                Decision::Priority { .. } => !game.stack().is_empty(),
                                d @ Decision::Sacrifice { .. } => self.each_sacrifice_unprinted(&d),
                                Decision::May { .. }
                                | Decision::ChooseName { .. }
                                | Decision::FromOutside { .. }
                                | Decision::ChooseCreatureType { .. }
                                | Decision::ChooseMana { .. }
                                | Decision::ChooseColor { .. }
                                | Decision::ChooseDamageSource { .. }
                                | Decision::CollectEvidence { .. }
                                | Decision::ChangeTarget { .. }
                                | Decision::PayUnless { .. }
                                | Decision::MayPayX { .. }
                                | Decision::PayEnergy { .. }
                                | Decision::FlipCoin { .. }
                                | Decision::DiscardUnless { .. }
                                | Decision::SacrificeUnless { .. }
                                | Decision::ReturnUnless { .. }
                                | Decision::PayLifeOr { .. }
                                | Decision::Surveil { .. }
                                | Decision::Reveal { .. }
                                | Decision::RevealUntil { .. }
                                | Decision::Targets { .. }
                                | Decision::Order { .. }
                                | Decision::TriggerMode { .. }
                                | Decision::Search { .. }
                                | Decision::PayOrEnterTapped { .. }
                                | Decision::RevealOrEnterTapped { .. }
                                | Decision::EnterAsCopy { .. } => true,
                                _ => false,
                            };
                        if !passing {
                            break;
                        }
                        self.pass()?;
                    }
                    activated = self.counter_mana(p, counters)?;
                }
                // The mana ability the replay activated put the counter on
                // its source itself, and its last -0/-1 can leave that dead
                // to state-based actions (CR 704.5f) before it is looked
                // for, as a fifth leaves Wall of Roots 0/0.
                let gone = activated.is_some_and(|o| !self.game().permanents().contains_key(&o))
                    || self.died_with(counters, &named)?;
                if !gone
                    && activated.is_none()
                    && self.counters_missing(counters)?.is_some()
                    && self.counter_mana_repeated(i, *player, counters)
                {
                    let card = match counters.as_slice() {
                        [log::Counted {
                            on: log::Target::Object(Object::Card(c)),
                            ..
                        }] => Some(c.name().to_string()),
                        _ => None,
                    };
                    return Err(Stop::Unfollowed {
                        event:
                            "a mana ability's counter line once more than its permanents activate"
                                .into(),
                        card,
                    });
                }
                if let (false, Some(what)) = (gone, self.counters_missing(counters)?) {
                    return Err(Stop::Diverged(Divergence::NeverOffered { what }));
                }
                // Those the log has shown now, so the next line's are more.
                for counted in counters {
                    if let Some(key) = self.counters_on_named(counted)? {
                        if key.1 == Counter::loyalty() {
                            self.loyalty_shown(key.0, counted.count);
                        }
                        *self.counted.entry(key).or_default() += counted.count;
                    }
                }
                self.did(i, "the counters are on it");
            }
            // CR 701.6a: a spell of the name leaves the stack countered, by
            // the card the line names. What sits above it resolves first,
            // as the log's lines before this one showed it going on. Two
            // spells may share the name (Mana Leak on Mana Leak), so it
            // is the record of what was countered that answers, not one
            // spell picked beforehand.
            Counters { spell, with, .. } => {
                let log::Source::Card(c) = spell else {
                    return Err(unfollowed(None));
                };
                let name = c.name().to_string();
                // "with Triggered ability from Spellstutter Sprite": the
                // engine records the permanent's card.
                let by = match with {
                    log::Source::Card(w) => w.name().to_string(),
                    log::Source::Named(n) => {
                        const FROM: &str = "triggered ability from ";
                        match n.get(..FROM.len()) {
                            Some(p) if p.eq_ignore_ascii_case(FROM) => n[FROM.len()..].to_string(),
                            _ => n.clone(),
                        }
                    }
                };
                let before = self.game().countered().len();
                loop {
                    let game = self.game.as_ref().expect("set up");
                    let called =
                        |c: &CardId, n: &str| game.card(*c).is_some_and(|t| t.is_called(n));
                    if game
                        .countered()
                        .iter()
                        .skip(before)
                        .any(|(s, w)| called(s, &name) && called(w, &by))
                    {
                        break;
                    }
                    let there = game.stack().iter().any(
                        |o| matches!(o, StackObject::Spell { card, .. } if called(card, &name)),
                    );
                    if !there {
                        return Err(Stop::Diverged(Divergence::Countered { card: name }));
                    }
                    self.pass()?;
                }
                self.did(i, format!("{name} countered by {by} (CR 701.6a)"));
            }
            // CR 608.2b: a spell or ability whose targets are all illegal
            // doesn't resolve; the engine's leaves the stack as it would
            // resolve.
            RemovedForNoTargets { spell, player } => {
                // "alice's Triggered ability from Aang's Iceberg is removed
                // …" (or "Triggered Ability"): her trigger, by its source's
                // name, and no spell or activated ability of that name.
                let (name, trigger_of) = match spell {
                    log::Source::Card(c) => (c.name().to_string(), None),
                    log::Source::Named(n) => {
                        const PREFIX: &str = "triggered ability from ";
                        match n.get(..PREFIX.len()) {
                            Some(p) if p.eq_ignore_ascii_case(PREFIX) => {
                                (n[PREFIX.len()..].to_string(), Some(self.seat(*player)))
                            }
                            _ => (n.clone(), None),
                        }
                    }
                };
                // Passing until one of that name has left with its targets
                // illegal, not one that resolved: a choice before it, such
                // as the colour protection was chosen from, was another way.
                let turn = self.game().turn();
                let before = self.game().fizzled().len();
                loop {
                    let game = self.game();
                    let called = |c: &CardId| game.card(*c).is_some_and(|t| t.is_called(&name));
                    // The fizzled are cards, so with a spell or activated
                    // ability of that name on the stack too, which left is
                    // unknown.
                    if trigger_of.is_some()
                        && game.stack().iter().any(|o| match o {
                            StackObject::Spell { card, .. }
                            | StackObject::Ability { source: card, .. } => called(card),
                            StackObject::Trigger { .. } | StackObject::Speed { .. } => false,
                        })
                    {
                        return Err(unfollowed(Some(&name)));
                    }
                    if game.fizzled().iter().skip(before).any(called) {
                        break;
                    }
                    let there = game.stack().iter().any(|o| match o {
                        StackObject::Trigger {
                            source: card,
                            controller,
                            ..
                        } => called(card) && trigger_of.is_none_or(|p| *controller == p),
                        StackObject::Spell { card, .. }
                        | StackObject::Ability { source: card, .. } => {
                            trigger_of.is_none() && called(card)
                        }
                        StackObject::Speed { .. } => false,
                    });
                    // None of that name left on the stack: the engine
                    // resolved what the log says left for its targets,
                    // which another order of casting may explain
                    // (`Reasons::of`).
                    if !there || game.turn() != turn {
                        return Err(Stop::Unfollowed {
                            event: RESOLVED_NOT_REMOVED.into(),
                            card: Some(name),
                        });
                    }
                    // Its target sacrificed for mana in response (Skirk
                    // Prospector's "Sacrifice a Goblin"): no line prints a
                    // mana ability, so it is the way back if passing lets
                    // the spell resolve (CR 605.3a, 701.21a).
                    let top = match game.stack().back() {
                        Some(
                            StackObject::Spell { card, targets, .. }
                            | StackObject::Trigger {
                                source: card,
                                targets,
                                ..
                            }
                            | StackObject::Ability {
                                source: card,
                                targets,
                                ..
                            },
                        ) if called(card) => targets.clone(),
                        _ => Vec::new(),
                    };
                    // One way per permanent sacrificed: the mana it adds
                    // is nothing the line can tell apart.
                    let mut sacrifices: Vec<ManaActivation> = match game.decision() {
                        Decision::Priority { actions, .. } => actions
                            .into_iter()
                            .filter_map(|a| match a {
                                Action::Mana(m)
                                    if m.sacrifices
                                        .is_some_and(|o| top.contains(&Target::Object(o))) =>
                                {
                                    Some(m)
                                }
                                _ => None,
                            })
                            .collect(),
                        _ => Vec::new(),
                    };
                    sacrifices.sort_by_key(|m| m.sacrifices);
                    sacrifices.dedup_by_key(|m| m.sacrifices);
                    if !sacrifices.is_empty() {
                        let others: Vec<Retry> = sacrifices
                            .iter()
                            .map(|m| {
                                let what = match m
                                    .sacrifices
                                    .and_then(|o| game.permanents().get(&o))
                                    .and_then(|p| game.card(p.card))
                                {
                                    Some(t) => t.name.clone(),
                                    None => "a permanent".to_string(),
                                };
                                Retry::Answer(
                                    Answer::Act(Action::Mana(*m)),
                                    format!("sacrificed {what} for mana in response, which no line prints"),
                                )
                            })
                            .collect();
                        let game = game.clone();
                        self.checkpoints.push(Checkpoint {
                            game,
                            entry: i,
                            trace: self.trace.len(),
                            resume: i,
                            others,
                            knew: self.knew(),
                            back: Back::Any,
                        });
                    }
                    self.pass()?;
                }
                self.did(
                    i,
                    format!("{name} left the stack, its targets illegal (CR 608.2b)"),
                );
            }
            // Tokens a resolving instruction created, which the engine
            // must have created this turn.
            Creates {
                count, what, under, ..
            } => {
                let turn = self.game().turn();
                let seen = if self.created.0 == turn {
                    self.created.1
                } else {
                    0
                } + count;
                // Resolving only until they exist: what their entering
                // triggered is on a later line (Champion of the Parish
                // after Adeline's token).
                self.until_created(seen)?;
                if seen > self.game().created() {
                    return Err(Stop::Unfollowed {
                        event: "Creates".into(),
                        card: Some(what.clone()),
                    });
                }
                // "creates a Clue Token under Rakura's control", "three
                // Elephant Tokens": the newest of that name, those this line
                // created, are that player's (CR 111.2); a permanent's id
                // is its timestamp's (`State::tick`).
                if let Some(q) = under {
                    let p = self.seat(*q);
                    let one = if *count > 1 {
                        what.strip_suffix('s').unwrap_or(what)
                    } else {
                        what.as_str()
                    };
                    let game = self.game();
                    let chars = game.characteristics();
                    let mut named: Vec<ObjectId> = game
                        .permanents()
                        .iter()
                        .filter(|(_, perm)| game.card(perm.card).is_some_and(|t| t.name == one))
                        .map(|(o, _)| *o)
                        .collect();
                    named.sort_unstable_by(|a, b| b.cmp(a));
                    let newest = &named[..named.len().min(*count as usize)];
                    if newest.len() < *count as usize
                        || !newest
                            .iter()
                            .all(|o| chars.get(o).is_some_and(|c| c.controller == p))
                    {
                        return Err(Stop::Diverged(Divergence::TokenController {
                            token: what.clone(),
                        }));
                    }
                }
                self.created = (turn, seen);
                self.did(i, format!("{count} {what} created (CR 111.1)"));
            }
            // Training's trigger resolving (CR 702.149a): the one of that
            // card's on the stack, matched to its line, leaves it.
            Trains { card, .. } => {
                let name = card.name();
                let on_stack = |game: &Game, matched: &BTreeSet<u32>| {
                    game.stack().iter().rev().find_map(|o| match o {
                        StackObject::Trigger { source, seq, .. }
                            if matched.contains(seq)
                                && game.card(*source).is_some_and(|t| t.name == name) =>
                        {
                            Some(*seq)
                        }
                        _ => None,
                    })
                };
                let Some(seq) = on_stack(self.game.as_ref().expect("set up"), &self.matched) else {
                    return Err(unfollowed(Some(name)));
                };
                while self
                    .game()
                    .stack()
                    .iter()
                    .any(|o| matches!(o, StackObject::Trigger { seq: s, .. } if *s == seq))
                {
                    self.pass()?;
                }
                self.did(i, format!("{name} trained (CR 702.149a)"));
            }
            TriggerFailed(c) => {
                self.did(
                    i,
                    format!("{}'s trigger has no legal target (CR 603.3d)", c.name()),
                );
            }
            Trigger(t) => {
                let log::Source::Card(c) = &t.source else {
                    let log::Source::Named(n) = &t.source else {
                        unreachable!()
                    };
                    return Err(unfollowed(Some(n)));
                };
                // Sheltered by Ghosts aimed at one of two Champions of the
                // Parish, the tapped one, as the other blocks after.
                self.aim_alike(i, &t.targets)?;
                let p = self.seat(t.player);
                self.trigger(p, c.name(), t.ability.as_deref())?;
                self.did(
                    i,
                    format!("put {}'s triggered ability on the stack", c.name()),
                );
            }
            // A stun counter's replacement (CR 122.1d), which the log
            // names by the permanent it is on and follows with the counter
            // removed: that line is the one checked against the engine.
            AppliesReplacement {
                player,
                source: Object::Card(c),
            } if self.stun_removed_next(i, *player, c.name()) => {
                self.did(
                    i,
                    format!(
                        "applied the stun counter's replacement on {} (CR 122.1d)",
                        c.name()
                    ),
                );
            }
            AppliesReplacement {
                player,
                source: Object::Card(c),
            } => {
                let p = self.seat(*player);
                self.replacement(p, c.name())?;
                self.did(
                    i,
                    format!(
                        "applied {}'s replacement effect (CR 614.1a, 616.1)",
                        c.name()
                    ),
                );
            }
            Draws {
                player,
                count,
                with: Some(source),
            } => {
                let p = self.seat(*player);
                let name = match source {
                    log::Source::Card(c) => c.name().to_string(),
                    log::Source::Named(n) => n.clone(),
                };
                self.drawn_by(p, &name, *count)?;
                self.did(i, format!("drew {count} with {name}"));
            }
            Scry {
                player,
                count,
                top,
                bottom,
            } => {
                let p = self.seat(*player);
                let Decision::Scry { player: q, cards } = self.until_choice()? else {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: "a scry".into(),
                    }));
                };
                if q != p {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: "a scry".into(),
                    }));
                }
                if cards.len() != *count as usize || top + bottom != *count {
                    return Err(Stop::Diverged(Divergence::Scry {
                        log: *count as usize,
                        engine: cards.len(),
                    }));
                }
                // The cards looked at are hidden alike, so which went
                // where is all the log has to say.
                let (t, b) = cards.split_at(*top as usize);
                self.act(Answer::Scry {
                    top: t.to_vec(),
                    bottom: b.to_vec(),
                })?;
                self.did(
                    i,
                    format!("scried {top} to the top, {bottom} to the bottom"),
                );
            }
            Reveals {
                player,
                how: log::Reveal::HandTo(_) | log::Reveal::Many { .. },
                ..
            } => {
                // Cards a resolving instruction reveals from a library,
                // read ahead as it asked (`reveal`).
                if self.until_consumed(i)? {
                    self.did(i, "the cards revealed (CR 701.20a)");
                    return Ok(Next::Line(i + 1));
                }
                let p = self.seat(*player);
                match self.until_choice()? {
                    Decision::ChooseFromHand { whose, .. } if whose == p => {
                        return self.hand_choice(g, i, p)
                    }
                    _ => {
                        // A hand an instruction revealed with nothing hidden
                        // in it, so nothing to name: the engine's has as
                        // many cards, with those the instruction discarded
                        // since.
                        let (cards, by, looked) = match &entry.event {
                            Event::Reveals {
                                cards,
                                how: log::Reveal::HandTo(log::Source::Card(by)),
                                ..
                            } => (cards, by, false),
                            Event::Reveals {
                                cards,
                                how:
                                    log::Reveal::Many {
                                        with: log::Source::Card(by),
                                        ..
                                    },
                                ..
                            } => (cards, by, true),
                            _ => return Err(unfollowed(None)),
                        };
                        let game = self.game.as_ref().expect("set up");
                        let resolved = game
                            .last_resolved()
                            .is_some_and(|c| game.card(c).is_some_and(|t| t.is_called(by.name())));
                        let turn = game.turn();
                        let unmatched = game.discarded()
                            - if self.discarded.0 == turn {
                                self.discarded.1
                            } else {
                                0
                            };
                        let held = game.player(p).hand().len() + unmatched as usize;
                        if !resolved {
                            return Err(unfollowed(None));
                        }
                        let shown =
                            split_halves_once(cards.iter().map(|c| c.name().to_string()).collect());
                        if held != shown.len() {
                            return Err(Stop::Diverged(Divergence::HandSize {
                                log: shown.len(),
                                engine: held,
                            }));
                        }
                        // "Reveals 5 cards with [Gitaxian Probe]" from the
                        // look that just resolved is the hand looked at
                        // (CR 701.20e): each card it lists is one of the
                        // engine's, by the name the log prints, a
                        // two-faced card's front face's.
                        if looked {
                            let mut hand: Vec<&CardText> = Vec::new();
                            for c in game.player(p).hand() {
                                match game.card(*c) {
                                    Some(t) => hand.push(t),
                                    None => return Err(unfollowed(None)),
                                }
                            }
                            for n in &shown {
                                match hand.iter().position(|t| t.is_called(n)) {
                                    Some(k) => {
                                        hand.swap_remove(k);
                                    }
                                    None => {
                                        return Err(Stop::Diverged(Divergence::NotInHand {
                                            card: n.clone(),
                                        }))
                                    }
                                }
                            }
                        }
                        self.did(i, "the hand revealed, nothing in it hidden (CR 701.20a)");
                    }
                }
            }
            // What a resolving instruction put into a hand: checked once
            // what is on the stack this turn resolves.
            PutsInHand { player, cards, .. } => {
                self.until_choice()?;
                let p = self.seat(*player);
                let game = self.game.as_ref().expect("set up");
                let hand = game.player(p).hand();
                let mut left: Vec<CardId> = hand.iter().copied().collect();
                for c in cards {
                    let Some(k) = left
                        .iter()
                        .position(|x| game.card(*x).is_some_and(|t| t.is_called(c.name())))
                    else {
                        return Err(unfollowed(Some(c.name())));
                    };
                    left.remove(k);
                }
                self.did(i, "put into the hand by the instruction");
            }
            // Followed with the cast before it (`mode_said`).
            Sacrifices { player, card } => return self.sacrificed(i, *player, card),
            ChosenMode(_) if self.consumed.contains(&i) => {}
            // "gains control of [Cloudpost] from bob": printed as what
            // changes it resolves, which the replay may not have resolved
            // yet (Annex, CR 613.1b), so followed once a permanent of that
            // name the other player controlled is the player's, what is on
            // the stack resolving this turn until it is. With none of
            // theirs (a player who left, a spell's control) it isn't
            // followed.
            GainsControl { player, card, from } => {
                let (to, from) = (self.seat(*player), self.seat(*from));
                let name = card.name().to_string();
                let of = |game: &Game, by: PlayerId| -> BTreeSet<ObjectId> {
                    let chars = game.characteristics();
                    game.permanents()
                        .iter()
                        .filter(|(id, perm)| {
                            !perm.face_down
                                && game.card(perm.card).is_some_and(|t| t.is_called(&name))
                                && chars.get(id).is_some_and(|c| c.controller == by)
                        })
                        .map(|(id, _)| *id)
                        .collect()
                };
                let theirs = of(self.game(), from);
                if theirs.is_empty() {
                    return Err(unfollowed(Some(card.name())));
                }
                let turn = self.game().turn();
                loop {
                    let game = self.game();
                    if of(game, to).iter().any(|id| theirs.contains(id)) {
                        break;
                    }
                    match game.decision() {
                        Decision::Priority { .. }
                            if !game.stack().is_empty() && game.turn() == turn =>
                        {
                            self.pass()?
                        }
                        Decision::Priority { .. } => {
                            return Err(Stop::Diverged(Divergence::Controller { card: name }))
                        }
                        _ => return Err(unfollowed(Some(card.name()))),
                    }
                }
                self.did(i, format!("{name}'s control changed (CR 613.1b)"));
            }
            // "is protecting bob's [Invasion of Ixalan]": the battle the
            // spell before it puts onto the battlefield, its protector
            // chosen as it enters (CR 310.9a), though the line comes before
            // the spell resolves. A battle of that name already there (an
            // earlier Invasion) isn't the one the line is of.
            Protects {
                player,
                controller,
                card,
            } => {
                let (protector, controller) = (self.seat(*player), self.seat(*controller));
                let name = card.name().to_string();
                let battles = |game: &Game| -> Vec<ObjectId> {
                    game.permanents()
                        .iter()
                        .filter(|(_, perm)| {
                            !perm.face_down
                                && game.card(perm.card).is_some_and(|t| t.is_called(&name))
                        })
                        .map(|(id, _)| *id)
                        .collect()
                };
                let before = battles(self.game());
                let turn = self.game().turn();
                let entered = loop {
                    let game = self.game();
                    if let Some(id) = battles(game).into_iter().find(|id| !before.contains(id)) {
                        break id;
                    }
                    match game.decision() {
                        Decision::Priority { .. }
                            if !game.stack().is_empty() && game.turn() == turn =>
                        {
                            self.pass()?
                        }
                        _ => return Err(unfollowed(Some(card.name()))),
                    }
                };
                let game = self.game();
                let theirs = game
                    .characteristics()
                    .get(&entered)
                    .is_some_and(|c| c.controller == controller);
                if !theirs || game.permanents()[&entered].protector != Some(protector) {
                    return Err(Stop::Diverged(Divergence::Protector { card: name }));
                }
                self.did(i, "protects the battle (CR 310.9a)");
            }
            // "2 damage caused by [Jackal Pup] to bob is prevented.": the
            // engine's prevention of it, as the damage is dealt.
            DamagePrevented { amount, source, to } => {
                self.prevention(*amount, source.name(), to)?;
                self.did(
                    i,
                    format!(
                        "{amount} damage from {} prevented (CR 615.6)",
                        source.name()
                    ),
                );
            }
            // "bob blights [Goblin Matron] 1.": the creature chosen as
            // a blight resolves (CR 701.68a), answered there (`blight`).
            Blights { card, .. } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(Some(card.name())));
                }
                return Ok(Next::Line(i + 1));
            }
            // A source chosen as an instruction resolves (CR 609.7a),
            // answered there (`choose_damage_source`) once what is on the
            // stack has resolved down to it.
            ChoosesDamageSource { card, .. } => {
                if !self.until_consumed(i)? {
                    return Err(unfollowed(Some(card.name())));
                }
                return Ok(Next::Line(i + 1));
            }
            // "bob investigates.", then "bob's [Deduce] creates a Clue
            // Token.": the action is that creation (CR 701.16a), whose
            // count the next line's `Creates` checks against the engine.
            // With no such line the log shows an investigate the engine
            // can't match.
            Investigates(player) => {
                let clue_next = self.entries.get(i + 1).is_some_and(|e| {
                    // Fateful Absence's names the investigating player as
                    // the one creating it, and whose it is: "Rakura's
                    // [Fateful Absence] creates a Clue Token under Rakura's
                    // control."
                    matches!(&e.event, Creates { player: q, count: 1, what, under, .. }
                        if what == "Clue Token"
                            && q == player
                            && under.as_ref().is_none_or(|u| u == player))
                });
                if !clue_next {
                    return Err(unfollowed(None));
                }
                self.did(
                    i,
                    "investigates: the Clue the next line creates (CR 701.16a)",
                );
            }
            // "bob incubates 2.": the Incubator token the engine's
            // instruction creates, entering with that many +1/+1 counters
            // (CR 701.53a), no line creating it. Resolving only until a
            // token more exists, as a creation line does, it is the newest
            // permanent; a permanent's id is its timestamp's
            // (`State::tick`).
            Incubates { player, count } => {
                let turn = self.game().turn();
                let seen = if self.created.0 == turn {
                    self.created.1
                } else {
                    0
                } + 1;
                self.until_created(seen)?;
                let p = self.seat(*player);
                let game = self.game();
                if seen > game.created() {
                    return Err(Stop::Unfollowed {
                        event: "Incubates".into(),
                        card: None,
                    });
                }
                let chars = game.characteristics();
                let newest = game.permanents().keys().max().filter(|o| {
                    game.face_name(game.permanents()[*o].card) == Some("Incubator Token")
                        && chars.get(*o).is_some_and(|c| c.controller == p)
                });
                let engine = newest.map(|o| game.counters_on(*o, &Counter::PlusOne));
                if engine != Some(*count) {
                    return Err(Stop::Diverged(Divergence::Incubated {
                        log: *count,
                        engine,
                    }));
                }
                self.created = (turn, seen);
                self.did(
                    i,
                    format!(
                        "incubates {count}: an Incubator with {count} +1/+1 counters (CR 701.53a)"
                    ),
                );
            }
            State(state) => {
                let checked = self.check_state(state)?;
                self.did(i, checked);
            }
            other => {
                let card = other.cards().first().map(|c| c.name().to_string());
                return Err(unfollowed(card.as_deref()));
            }
        }
        Ok(Next::Line(i + 1))
    }

    /// Check the engine's game against what the log says is true, once
    /// what is on the stack has resolved: Arena's state is taken where
    /// the stack is empty, at a turn's first main phase, and the replay
    /// resolves a spell only when a later line needs it to have.
    /// CR 903.10a: the log's total of the combat damage `owner`'s
    /// commander of this name has dealt `player`, after combat damage.
    /// The line comes after the damage step it counts, so the engine
    /// passes on through combat until its count is the log's or combat
    /// is over.
    fn commander_damage(
        &mut self,
        player: log::Player,
        total: u32,
        owner: log::Player,
        name: &str,
    ) -> Result<String, Stop> {
        let (p, o) = (self.seat(player), self.seat(owner));
        let text = self.text(name)?;
        let who = |x: String| format!("P{}: {x}", player.0 + 1);
        let game = self.game();
        let Some(c) = game
            .commanders_of(o)
            .into_iter()
            .find(|c| game.card(*c).is_some_and(|t| t.name == text.name))
        else {
            return Err(Stop::Diverged(Divergence::Disagrees {
                what: Checked::CommanderDamage,
                log: who(format!("{total} from {name}")),
                engine: who(format!("{name} is no commander of P{}", owner.0 + 1)),
            }));
        };
        let turn = game.turn();
        loop {
            let game = self.game();
            let dealt = game.commander_damage(p, c);
            if dealt == total {
                return Ok(format!(
                    "{name} has dealt {total} combat damage, as the engine counts (CR 903.10a)"
                ));
            }
            let fighting = game.turn() == turn && game.step_now() <= Step::CombatDamage;
            if dealt > total || !fighting {
                return Err(Stop::Diverged(Divergence::Disagrees {
                    what: Checked::CommanderDamage,
                    log: who(format!("{total} from {name}")),
                    engine: who(format!("{dealt} from {name}")),
                }));
            }
            self.pass()?;
        }
    }

    /// A player the log has lose by the rules (CR 104.3b, 704.6c) while
    /// the rest of the game goes on: what was on the stack resolves and
    /// combat deals its damage, this turn, until they have left; and a
    /// loss to a commander's damage is that commander's 21 (CR 903.10a).
    fn lost_by_rules(&mut self, who: log::Player, commander: Option<&str>) -> Result<(), Stop> {
        let p = self.seat(who);
        let turn = self.game().turn();
        loop {
            let game = self.game();
            if game.player(p).has_left() {
                break;
            }
            let fighting = !game.attacks().is_empty() && game.step_now() < Step::EndOfCombat;
            let settled = matches!(game.decision(), Decision::Priority { .. })
                && game.stack().is_empty()
                && !fighting;
            if settled || game.turn() != turn || matches!(game.decision(), Decision::Over(_)) {
                return Err(Stop::Diverged(Divergence::LogOver));
            }
            self.pass()?;
        }
        let Some(name) = commander else {
            return Ok(());
        };
        let text = self.text(name)?;
        let seats = self.seats.len() as u8;
        let game = self.game();
        let by = (0..seats).map(PlayerId).find_map(|o| {
            game.commanders_of(o)
                .into_iter()
                .find(|c| game.card(*c).is_some_and(|t| t.name == text.name))
        });
        let dealt = by.map(|c| game.commander_damage(p, c));
        if dealt.is_some_and(|d| d >= COMMANDER_DAMAGE) {
            return Ok(());
        }
        let p_log = who.0 + 1;
        Err(Stop::Diverged(Divergence::Disagrees {
            what: Checked::CommanderDamage,
            log: format!("P{p_log}: 21 or more from {name}"),
            engine: format!(
                "P{p_log}: {}",
                match dealt {
                    Some(d) => format!("{d} from {name}"),
                    None => format!("{name} is no commander"),
                }
            ),
        }))
    }

    fn check_state(&mut self, state: &log::State) -> Result<String, Stop> {
        let turn = self.game().turn();
        while !self.game().stack().is_empty() && self.game().turn() == turn {
            self.pass()?;
        }
        let disagrees = |what, log: String, engine: String| {
            Err(Stop::Diverged(Divergence::Disagrees { what, log, engine }))
        };
        for (k, seen) in state.players.iter().enumerate() {
            let Ok(k) = u8::try_from(k) else { break };
            let p = self.seat(log::Player(k));
            let game = self.game.as_ref().expect("set up");
            let player = game.player(p);
            let who = |x: String| format!("P{}: {x}", k + 1);
            if player.life() != seen.life {
                return disagrees(
                    Checked::Life,
                    who(seen.life.to_string()),
                    who(player.life().to_string()),
                );
            }
            let counts = [
                (Checked::Hand, seen.hand.len(), player.hand().len()),
                (Checked::Library, seen.library, player.library().len()),
                (
                    Checked::Graveyard,
                    seen.graveyard.len(),
                    player.graveyard().len(),
                ),
            ];
            for (what, log, engine) in counts {
                if log != engine {
                    return disagrees(what, who(log.to_string()), who(engine.to_string()));
                }
            }
            let chars = game.characteristics();
            let mut cards: Vec<String> = Vec::new();
            let mut tokens = 0;
            for (o, perm) in game.permanents() {
                if chars.get(o).is_none_or(|c| c.controller != p) {
                    continue;
                }
                let name = game.face_name(perm.card).unwrap_or("").to_string();
                if game.is_token(*o) {
                    tokens += 1;
                } else {
                    cards.push(name);
                }
            }
            cards.sort();
            let mut logged: Vec<String> = Vec::new();
            let mut logged_tokens = 0;
            for perm in &seen.battlefield {
                match perm {
                    log::Permanent::Card(c) => logged.push(self.text(c.name())?.name),
                    log::Permanent::Token(_) => logged_tokens += 1,
                    log::Permanent::FaceDown => logged.push(String::new()),
                }
            }
            logged.sort();
            if logged != cards {
                let only = |a: &[String], b: &[String]| {
                    let mut b = b.to_vec();
                    let mut out = Vec::new();
                    for x in a {
                        match b.iter().position(|y| y == x) {
                            Some(at) => {
                                b.remove(at);
                            }
                            None => out.push(x.clone()),
                        }
                    }
                    out.join(", ")
                };
                return disagrees(
                    Checked::Permanents,
                    who(format!("only the log has [{}]", only(&logged, &cards))),
                    who(format!("only the engine has [{}]", only(&cards, &logged))),
                );
            }
            if logged_tokens != tokens {
                return disagrees(
                    Checked::Tokens,
                    who(logged_tokens.to_string()),
                    who(tokens.to_string()),
                );
            }
        }
        Ok("the game's state is the log's: life, hand, library, graveyard and permanents".into())
    }

    /// Pass priority to `p`'s draw step this turn, where the engine has
    /// drawn for them.
    fn draw_step(&mut self, p: PlayerId) -> Followed {
        let turn = self.game().turn();
        loop {
            let drawn = self.drawn;
            let game = self.game();
            let step = game.step_now();
            if game.turn() != turn || game.active() != p || step > Step::Draw || drawn == turn {
                return Err(Stop::Diverged(Divergence::Draw));
            }
            if step == Step::Draw {
                self.drawn = turn;
                return Ok(());
            }
            self.pass()?;
        }
    }

    /// Whether the log's target is a permanent a spell or ability on the
    /// stack targets.
    fn targeted_on_stack(&self, t: &log::Target) -> bool {
        let called = match t {
            log::Target::Object(Object::Card(c)) => Called::Name(c.name().to_string()),
            log::Target::Object(Object::Hidden(log::Hidden::FaceDown(n))) => {
                match self.face_down.get(n) {
                    Some(c) => Called::FaceDown(*c),
                    None => return false,
                }
            }
            _ => return false,
        };
        let game = self.game.as_ref().expect("set up");
        game.stack().iter().any(|o| {
            let (StackObject::Spell { targets, .. }
            | StackObject::Trigger { targets, .. }
            | StackObject::Ability { targets, .. }) = o
            else {
                // Speed's ability has no targets (CR 702.179d).
                return false;
            };
            targets.iter().any(|t| match t {
                Target::Object(id) => is_called(game, id, &called),
                _ => false,
            })
        })
    }

    /// How many spells and abilities are on the stack above the topmost
    /// one the line answers, by one of the log's `targets`: one it names
    /// (a spell by its card, an ability by its source's name, a
    /// "Triggered ability from" one by its source) or one targeting a
    /// permanent it names. None when it answers none.
    fn above_answered(&self, targets: &[log::Aim]) -> usize {
        let game = self.game.as_ref().expect("set up");
        let called = |card: CardId, n: &str| game.card(card).is_some_and(|t| t.is_called(n));
        let answered = |o: &StackObject| {
            let (card, aimed) = match o {
                StackObject::Spell { card, targets, .. }
                | StackObject::Ability {
                    source: card,
                    targets,
                    ..
                }
                | StackObject::Trigger {
                    source: card,
                    targets,
                    ..
                } => (*card, targets),
                // No card names it, and it has no targets.
                StackObject::Speed { .. } => return false,
            };
            targets.iter().any(|a| match &a.target {
                log::Target::Object(Object::Card(c)) => {
                    called(card, c.name())
                        || aimed.iter().any(|t| match t {
                            Target::Object(id) => {
                                is_called(game, id, &Called::Name(c.name().to_string()))
                            }
                            _ => false,
                        })
                }
                log::Target::Object(Object::Hidden(log::Hidden::FaceDown(n))) => {
                    self.face_down.get(n) == Some(&card) && game.face_down_on_stack(card)
                }
                log::Target::Named(n) => match n.strip_prefix("Triggered ability from ") {
                    Some(source) => {
                        matches!(o, StackObject::Trigger { .. })
                            && called(card, source.trim_end_matches('.'))
                    }
                    None => !matches!(o, StackObject::Spell { .. }) && called(card, n),
                },
                _ => false,
            })
        };
        game.stack().iter().rev().position(answered).unwrap_or(0) // zero: answering nothing on the stack, nothing is above it
    }

    /// Whether the log's target is a spell on the stack.
    fn targets_stack(&self, t: &log::Target) -> bool {
        let game = self.game.as_ref().expect("set up");
        if let log::Target::Object(Object::Hidden(log::Hidden::FaceDown(n))) = t {
            return self
                .face_down
                .get(n)
                .is_some_and(|c| game.face_down_on_stack(*c));
        }
        let log::Target::Object(Object::Card(c)) = t else {
            return false;
        };
        game.stack().iter().any(|o| match o {
            StackObject::Spell { card, .. }
            | StackObject::Ability { source: card, .. }
            | StackObject::Trigger { source: card, .. } => {
                game.card(*card).is_some_and(|t| t.is_called(c.name()))
            }
            StackObject::Speed { .. } => false,
        })
    }

    fn act(&mut self, answer: Answer) -> Followed {
        match self.game().step(answer) {
            Ok(_) => Ok(()),
            Err(Rejected::Illegal(a)) => Err(Stop::Illegal {
                what: format!("{a:?}"),
            }),
            Err(Rejected::Refused { card, refusal }) => Err(Stop::Refused {
                card,
                node: refusal.node,
                why: refusal.why,
            }),
        }
    }

    /// Pass priority until the engine's turn is `turn`.
    fn pass_to_turn(&mut self, turn: u32) -> Followed {
        loop {
            let game = self.game();
            if game.turn() == turn {
                return Ok(());
            }
            if game.turn() > turn {
                return Err(Stop::Diverged(Divergence::Turn {
                    log: turn,
                    engine: game.turn(),
                }));
            }
            self.pass()?;
        }
    }

    /// Answer the decision with a pass, or stop if it isn't priority.
    fn pass(&mut self) -> Followed {
        match self.game().decision() {
            Decision::Priority { .. } => {
                // A triggered ability no line has shown isn't resolved:
                // the log shows each as it goes on the stack.
                let top = self.game().stack().back().cloned();
                // No log read yet shows speed's (CR 702.179d), so how one
                // would is unknown.
                if let Some(StackObject::Speed { .. }) = top {
                    return Err(Stop::Refused {
                        card: "a player's speed".into(),
                        node: "speed's trigger in a log".into(),
                        why: "the replay can't tell how a log shows speed's triggered ability yet"
                            .into(),
                    });
                }
                if let Some(StackObject::Trigger { source, seq, .. }) = top {
                    if !self.matched.contains(&seq) {
                        let card = self.name_of(source);
                        return Err(Stop::Diverged(Divergence::UnloggedTrigger { card }));
                    }
                }
                self.tap_what_a_trigger_sacrifices()?;
                self.tap_what_a_trigger_returns()?;
                self.act(Answer::Act(Action::Pass))
            }
            Decision::Targets {
                card,
                slots,
                word,
                theirs,
                ..
            } => {
                let name = self.name_of(card);
                let aims = self
                    .next_trigger_lines()
                    .into_iter()
                    .find(|t| source_name(t) == Some(name.as_str()))
                    .map(|t| t.targets)
                    .ok_or_else(|| {
                        Stop::Diverged(Divergence::Unlogged {
                            what: format!("the targets of {name}'s triggered ability"),
                        })
                    })?;
                let chosen = self.aim(&aims, &slots, &word, &theirs, &name)?;
                self.act(Answer::Targets(chosen))
            }
            // CR 603.3c: the mode the line putting it on the stack says,
            // quoted after "choosing" or as its text, by the bullets of
            // the ability's own Oracle line. Its line is the one being
            // followed, of its player's from a card of that name: each
            // trigger's line is followed before the next is put on the
            // stack (two Dread Presences' on one Swamp, in the order their
            // lines show). Asked as another line is followed, or that line
            // saying none of them, the replay stops by name, never taking
            // a later line's mode.
            Decision::TriggerMode {
                player,
                card,
                ability,
                modes,
            } => {
                let name = self.name_of(card);
                let Some(text) = self
                    .game()
                    .trigger_texts(card, ability)
                    .map(|(this, _)| this.to_string())
                else {
                    return Err(Stop::Unfollowed {
                        event: "a modal triggered ability no Oracle line prints".into(),
                        card: Some(name),
                    });
                };
                let line = match self.entries.get(self.at).map(|e| &e.event) {
                    Some(Event::Trigger(t))
                        if self.seat(t.player) == player
                            && source_name(t) == Some(name.as_str()) =>
                    {
                        Some(t)
                    }
                    _ => None,
                };
                let k = line
                    .and_then(|t| match (t.modes.as_slice(), &t.ability) {
                        ([one], _) => bullet_said(&text, one),
                        ([], Some(said)) => bullet_said(&text, said),
                        _ => None,
                    })
                    .ok_or_else(|| Stop::Unfollowed {
                        event: "the mode of a modal triggered ability no line says".into(),
                        card: Some(name.clone()),
                    })?;
                let offered = u8::try_from(k).ok().filter(|k| modes.contains(k));
                let Some(k) = offered else {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: format!("mode {} of {name}'s triggered ability", k + 1),
                    }));
                };
                self.act(Answer::TriggerMode(k))
            }
            Decision::Order { triggers, .. } => {
                // The order the log shows them go on the stack.
                let names: Vec<String> = triggers.iter().map(|c| self.name_of(*c)).collect();
                let mut order: Vec<usize> = Vec::new();
                for t in self.next_trigger_lines() {
                    let Some(n) = source_name(&t) else { continue };
                    if let Some(k) = (0..names.len()).find(|k| !order.contains(k) && names[*k] == n)
                    {
                        order.push(k);
                    }
                }
                // A game conceded before the rest of them went on the
                // stack never shows them: the opponent of two Valakut
                // triggers conceding at the first. They go on after the
                // ones shown, in an order nothing after can tell.
                let ended = self
                    .entries
                    .iter()
                    .skip(self.at)
                    .find(|e| {
                        !matches!(
                            e.event,
                            Event::Trigger(_) | Event::Chat { .. } | Event::Watching { .. }
                        )
                    })
                    .is_some_and(|e| {
                        matches!(
                            e.event,
                            Event::Concedes(_) | Event::LosesToInaction(_) | Event::OutOfTime(_)
                        )
                    });
                if ended {
                    order.extend(
                        (0..names.len())
                            .filter(|k| !order.contains(k))
                            .collect::<Vec<_>>(),
                    );
                }
                // One the turn's lines never show is a trigger the log
                // doesn't have, as a lone one is when it is passed
                // (City of Brass tapped to pay): another payment may
                // explain it.
                if let Some(k) = (0..names.len()).find(|k| !order.contains(k)) {
                    return Err(Stop::Diverged(Divergence::UnloggedTrigger {
                        card: names[k].clone(),
                    }));
                }
                // Triggers of one name the log can't tell apart (two
                // suspended Search for Tomorrows, one with a counter
                // left): the other order of them, if what follows says so.
                let mut other = order.clone();
                for k in 0..other.len() {
                    if let Some(j) =
                        (k + 1..other.len()).find(|j| names[other[*j]] == names[other[k]])
                    {
                        other.swap(k, j);
                        break;
                    }
                }
                if other != order {
                    let game = self.game().clone();
                    self.checkpoints.push(Checkpoint {
                        game,
                        entry: self.at,
                        trace: self.trace.len(),
                        resume: self.at,
                        others: vec![Retry::Answer(
                            Answer::Order(other),
                            "put triggered abilities of one name on the stack in the other order"
                                .into(),
                        )],
                        knew: self.knew(),
                        back: Back::Triggers,
                    });
                }
                self.act(Answer::Order(order))
            }
            // An empty hand revealed is nothing to choose from, and the
            // log prints nothing for it.
            Decision::ChooseFromHand { hand, .. } if hand.is_empty() => {
                self.act(Answer::Pick(None))
            }
            // "You may choose a nonland card from it": a card chosen is
            // revealed, and the log prints that (`Reveal::ToBottom`), so
            // with no line for it none was.
            // A line printing the card chosen reached after another line
            // answered here stops as that line unfollowed, not as this
            // choice: no game is known to order them so.
            Decision::ChooseFromHand {
                may: true,
                then: lower::HandChoice::Chosen(_),
                ..
            } => self.act(Answer::Pick(None)),
            Decision::ChooseFromHand { .. } => Err(Stop::Diverged(Divergence::Unlogged {
                what: "a card chosen from a revealed hand".into(),
            })),
            Decision::CastFromHand { player, source, .. } => self.cast_from_hand(player, source),
            Decision::ExileFromHand { hand, .. } => self.exile_from_hand(hand),
            Decision::UntapUpTo { player, n, legal } => self.untap_up_to(player, n, legal),
            Decision::Blight {
                player,
                card,
                n,
                legal,
            } => self.blight(player, card, n, legal),
            Decision::TopOrBottom {
                player,
                card,
                object,
            } => self.top_or_bottom(player, card, object),
            // No line this turn shows an attack: none is declared.
            Decision::Attackers { must, .. } => {
                if self.attack_ahead() {
                    return Err(Stop::Diverged(Divergence::Unlogged {
                        what: "a line before the attack that shows it".into(),
                    }));
                }
                self.stays_home(&must, &[])?;
                self.act(Answer::Attack(Vec::new()))
            }
            // Two attackers of one name the log can't tell apart: the
            // first reading, and the others gone back to if a later line
            // can't be followed (one enchanted, and dying, the other not).
            Decision::Blockers { can, attackers, .. } => {
                let mut ways = self.blocks_ahead(&can, &attackers)?.into_iter();
                let blocks = ways.next().expect("one way at least");
                let others: Vec<Retry> = ways
                    .map(|b| {
                        Retry::Answer(
                            Answer::Block(b),
                            "read the blocks of creatures of one name another way".into(),
                        )
                    })
                    .collect();
                if !others.is_empty() {
                    let game = self.game().clone();
                    self.checkpoints.push(Checkpoint {
                        game,
                        entry: self.at,
                        trace: self.trace.len(),
                        resume: self.at,
                        others,
                        knew: self.knew(),
                        back: Back::Combat,
                    });
                }
                self.act(Answer::Block(blocks))
            }
            // The log never shows how damage was divided: lethal to each
            // blocker in turn, and the rest to the last, or past them to
            // the player with trample (CR 702.19b).
            Decision::Assign {
                power, to, lethal, ..
            } => {
                let mut left = power;
                let mut amounts: Vec<u32> = lethal
                    .iter()
                    .zip(&to)
                    .map(|(l, t)| match t {
                        Target::Player(_)
                        | Target::Spell(_)
                        | Target::Ability(_)
                        | Target::Card(_)
                        | Target::Nothing => 0,
                        Target::Object(_) => {
                            let n = (*l).min(left);
                            left -= n;
                            n
                        }
                    })
                    .collect();
                if let Some(last) = amounts.last_mut() {
                    *last += left;
                }
                self.act(Answer::Assign(amounts))
            }
            Decision::Scry { .. } => Err(Stop::Diverged(Divergence::Unlogged {
                what: "a scry".into(),
            })),
            Decision::Discard { count, .. } => {
                Err(Stop::Diverged(Divergence::UnloggedDiscard { count }))
            }
            // CR 704.5j: the log never shows which was kept, nor can it
            // tell two of one name apart: the first, and the others gone
            // back to if a later line can't be followed.
            Decision::LegendRule { among, .. } => {
                let game = self.game().clone();
                self.checkpoints.push(Checkpoint {
                    game,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: among[1..]
                        .iter()
                        .map(|o| Retry::Answer(Answer::Keep(*o), "kept another (CR 704.5j)".into()))
                        .collect(),
                    knew: self.knew(),
                    back: Back::Any,
                });
                self.act(Answer::Keep(among[0]))?;
                let at = self.at;
                self.did(
                    at,
                    format!(
                        "kept the first of {} legendary permanents of one name (CR 704.5j)",
                        among.len()
                    ),
                );
                Ok(())
            }
            // CR 903.9a: the log never says whether a commander went back
            // to the command zone. It goes, as a player all but always
            // has it go, and staying where it went is the way back a later
            // line (a cast from a graveyard) needs.
            Decision::ReturnCommander { .. } => {
                let game = self.game().clone();
                self.checkpoints.push(Checkpoint {
                    game,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: vec![Retry::Answer(
                        Answer::CommandZone(false),
                        "left the commander where it went (CR 903.9a)".into(),
                    )],
                    knew: self.knew(),
                    back: Back::Any,
                });
                self.act(Answer::CommandZone(true))?;
                let at = self.at;
                self.did(at, "put the commander into the command zone (CR 903.9a)");
                Ok(())
            }
            Decision::Over(_) => Err(Stop::Diverged(Divergence::EngineOver)),
            Decision::Search {
                player,
                filter,
                goes,
                known,
                hidden,
                ..
            } => self.search(player, &filter, goes, known, hidden),
            Decision::May { card, .. } => self.may(card),
            Decision::ChooseName { player, card, .. } => self.choose_name(player, card),
            Decision::FromOutside { player, card, .. } => self.bring_from_outside(player, card),
            Decision::SearchNamed { .. } => self.search_named(),
            Decision::ChooseCreatureType { player, card } => self.choose_type(player, card),
            Decision::PayUnless {
                player,
                card,
                owed,
                pays_for: false,
                ..
            } => self.pay_unless(player, card, owed),
            Decision::PayUnless {
                player,
                card,
                owed,
                pays_for: true,
                ..
            } => self.may_pay(player, card, owed),
            Decision::MayPayX { player, card } => self.may_pay_x(player, card),
            Decision::PayEnergy { player, card, max } => self.pay_energy(player, card, max),
            Decision::FlipCoin { player, card } => self.flip_coin(player, card),
            Decision::PayAttack { player, owed, .. } => self.pay_attack(player, owed, "an attack"),
            Decision::Exert { player, can } => self.exert(player, can),
            Decision::PayLifeOr {
                card,
                life,
                pays_for: true,
                ..
            } => self.may_pay_life(card, life),
            Decision::PayLifeOr {
                player, card, ward, ..
            } => self.pay_life_or(player, card, ward),
            Decision::ChooseMana {
                player, options, ..
            } => self.choose_mana(player, options),
            Decision::ChooseColor {
                player,
                card,
                entering: true,
            } => self.choose_color_entering(player, card),
            Decision::ChooseColor { player, .. } => self.choose_color(player),
            Decision::ChangeTarget {
                player, options, ..
            } => self.change_target(player, options),
            Decision::ChooseDamageSource {
                player,
                card,
                sources,
                elsewhere,
            } => self.choose_damage_source(player, card, sources, elsewhere),
            Decision::CollectEvidence {
                card,
                n,
                known,
                hidden,
                ..
            } => self.collect_evidence(card, n, known, hidden),
            Decision::Sacrifice { .. } => self.sacrifice(),
            Decision::TapForCost { .. } => self.tap_for_cost(),
            Decision::ReturnToHand { .. } => self.return_to_hand(),
            Decision::PayCards { .. } => {
                let at = self.at;
                self.pay_cards(at)
            }
            Decision::Reveal {
                player,
                cards,
                blind,
            } => self.reveal(player, &cards, blind),
            Decision::RevealUntil { player, cards } => self.reveal_until(player, &cards),
            Decision::SeparatePiles { cards, .. } => self.separate_piles(cards),
            // The piles differ only in which cards `separate_piles` put in
            // the first, so taking it, as many ways as it tries, is each
            // way the cards could have been split.
            Decision::ChoosePile { .. } => self.act(Answer::Pile(0)),
            // Cards looked at are hidden alike to the log: which is chosen,
            // and the order they go back in, is nothing it can tell.
            Decision::ChooseAmong { player, cards, n } => self.choose_among(player, cards, n),
            Decision::ChooseMatching {
                player,
                cards,
                up_to,
                reveals: true,
                ..
            } => self.choose_revealed(player, cards, up_to),
            Decision::ChooseMatching {
                player,
                cards,
                up_to,
                enters,
                ..
            } if self.all_in_graveyards(player, &cards) => {
                self.choose_public(player, cards, up_to, enters)
            }
            Decision::ChooseMatching {
                player,
                cards,
                up_to,
                ..
            } => self.choose_matching(player, cards, up_to),
            Decision::ExileOnePerType { player, cards } => self.exile_one_per_type(player, cards),
            Decision::Arrange { cards, .. } => self.act(Answer::Arrange(cards)),
            Decision::PutFromHand { player, .. } => self.put_from_hand(player),
            Decision::DiscardToEnter { player, .. } => self.discard_to_enter(player),
            Decision::Surveil { player, cards } => self.surveil(player, cards),
            Decision::DiscardUnless {
                player, card, ward, ..
            } => self.discard_unless(player, card, ward),
            // No log shows one paid: Phyrexian Dreadnought's twelve power
            // sacrificed would be its caster's whole board.
            Decision::SacrificeUnless { card, .. } => {
                self.act(Answer::Sacrifice(Vec::new()))?;
                let name = self.name_of(card);
                let at = self.at;
                self.did(at, format!("sacrificed nothing for {name} (CR 118.12a)"));
                Ok(())
            }
            Decision::ReturnUnless {
                player,
                card,
                count,
                legal,
            } => {
                debug_assert_eq!(count, 1, "the lowering asks for one permanent");
                self.return_unless(player, card, legal)
            }
            Decision::PayOrEnterTapped { card, life, .. } => self.pay_or_tap(card, life),
            Decision::RevealOrEnterTapped {
                player,
                card,
                legal,
                unsure,
            } => self.reveal_or_tap(player, card, &legal, unsure),
            Decision::EnterAsCopy {
                player,
                card,
                of,
                may,
            } => self.enter_as_copy(player, card, &of, may),
            // A spell cast as something resolves, whose line isn't the
            // one followed: its division is that line's.
            Decision::Divide { card, .. } => Err(Stop::Unfollowed {
                event: "a division of damage away from its cast line".into(),
                card: Some(self.name_of(card)),
            }),
            // CR 601.2b: how an additional cost was paid, which no line
            // says.
            Decision::Instead { card, .. } => Err(Stop::Unfollowed {
                event: "an additional cost that may be paid with mana instead".into(),
                card: Some(self.name_of(card)),
            }),
            // CR 702.194b: whether a spell was cast using teamwork, which
            // no line read yet says.
            Decision::Teamwork { card, .. } => Err(Stop::Unfollowed {
                event: "a spell with teamwork".into(),
                card: Some(self.name_of(card)),
            }),
            // CR 702.180b: which creature a harmonize tapped, which no
            // line read yet says.
            Decision::Harmonize { card, .. } => Err(Stop::Unfollowed {
                event: "a spell cast for its harmonize cost".into(),
                card: Some(self.name_of(card)),
            }),
            // CR 118.8b: whether a spell's optional additional cost was
            // paid, which no line read yet says.
            Decision::PayOptional { card, .. } => Err(Stop::Unfollowed {
                event: "a spell with an optional additional cost".into(),
                card: Some(self.name_of(card)),
            }),
            d @ (Decision::Pay { .. }
            | Decision::PayX { .. }
            | Decision::Gift { .. }
            | Decision::Kicker { .. }
            | Decision::Buyback { .. }
            | Decision::AnnounceX { .. }
            | Decision::AbilityMode { .. }
            | Decision::Mode { .. }
            | Decision::Mulligan { .. }
            | Decision::Bottom { .. }
            | Decision::OpeningHand { .. }) => {
                unreachable!("the replay answers {d:?} where it arises")
            }
        }
    }

    /// CR 508.1d: a creature the engine has attack that the log's
    /// declaration leaves home diverges here, before the engine is asked,
    /// rather than reading as the log's player attacking illegally.
    fn stays_home(&self, must: &[ObjectId], declared: &[(ObjectId, PlayerId)]) -> Result<(), Stop> {
        match must.iter().find(|m| !declared.iter().any(|(a, _)| a == *m)) {
            None => Ok(()),
            Some(m) => Err(Stop::Diverged(Divergence::StaysHome {
                card: self.name_of(self.game.as_ref().expect("set up").permanents()[m].card),
            })),
        }
    }

    /// Whether a line from the one being followed to the end of the turn
    /// shows an attack.
    fn attack_ahead(&self) -> bool {
        // Passing to a new turn's line, the lines after it are that turn's.
        if matches!(self.entries[self.at].event, Event::TurnBegins(_)) {
            return false;
        }
        self.entries
            .iter()
            .skip(self.at + 1)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
            .any(|e| matches!(e.event, Event::Attacked { .. }))
    }

    /// The blocks the log shows from the line being followed to the end of
    /// the turn, as every declaration the defending player could have
    /// made: each blocker a creature of `can` of that name, each attacker
    /// any of `attackers` of its name. The first has each blocker on an
    /// attacker not yet blocked where one is left.
    fn blocks_ahead(
        &mut self,
        can: &[ObjectId],
        attackers: &[ObjectId],
    ) -> Result<Vec<Vec<(ObjectId, ObjectId)>>, Stop> {
        let mut lines: Vec<(Object, Object)> = Vec::new();
        for e in self
            .entries
            .iter()
            .skip(self.at)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
        {
            match &e.event {
                Event::Blocks {
                    blocker: b @ (Object::Card(_) | Object::Hidden(_)),
                    attacker: a @ (Object::Card(_) | Object::Hidden(_)),
                } => lines.push((b.clone(), a.clone())),
                // A block taken back before blockers are declared: that
                // blocker's line is no block. The line names the blocker
                // alone, so with two blockers of its name blocking
                // different attackers, which one stopped isn't known.
                Event::StopsBlocking(c) => {
                    let theirs: Vec<usize> = (0..lines.len())
                        .filter(|k| matches!(&lines[*k].0, Object::Card(x) if x == c))
                        .collect();
                    let attacked: BTreeSet<String> = theirs
                        .iter()
                        .map(|k| format!("{:?}", lines[*k].1))
                        .collect();
                    if attacked.len() > 1 {
                        return Err(Stop::Unfollowed {
                            event: "StopsBlocking of one of several blockers of a name".into(),
                            card: Some(c.name().to_string()),
                        });
                    }
                    if let Some(k) = theirs.last() {
                        lines.remove(*k);
                    }
                }
                _ => {}
            }
        }
        let names: Vec<(String, String)> = lines
            .iter()
            .filter_map(|(b, a)| match (b, a) {
                (Object::Card(x), Object::Card(y)) => {
                    Some((x.name().to_string(), y.name().to_string()))
                }
                _ => None,
            })
            .collect();
        // Each line's blockers and attackers of the names it gives.
        let mut each: Vec<(Vec<ObjectId>, Vec<ObjectId>)> = Vec::new();
        for (b, a) in lines {
            let (b, a) = (self.called(&b)?, self.called(&a)?);
            let game = self.game.as_ref().expect("set up");
            let named = |ids: &[ObjectId], n: &Called| -> Vec<ObjectId> {
                ids.iter()
                    .filter(|id| is_called(game, id, n))
                    .copied()
                    .collect()
            };
            let (blockers, of_name) = (named(can, &b), named(attackers, &a));
            if blockers.is_empty() || of_name.is_empty() {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("{b} blocking {a}"),
                }));
            }
            each.push((blockers, of_name));
        }
        // Every way to read the lines, depth first: of creatures of a name,
        // the first not yet blocking, and an attacker not yet blocked before
        // one that is. Two blockers on one of two attackers of a name is as
        // possible as one on each (CR 509.1a), and the log prints both the
        // same; so is either of two blockers of a name on either attacker.
        // Of lines naming the same two names, a later one's blocker comes
        // later among them, so each declaration is listed once.
        fn every(
            each: &[(Vec<ObjectId>, Vec<ObjectId>)],
            so_far: &mut Vec<(ObjectId, ObjectId)>,
            out: &mut Vec<Vec<(ObjectId, ObjectId)>>,
        ) {
            if out.len() > BLOCK_READINGS {
                return;
            }
            let k = so_far.len();
            let Some((blockers, of_name)) = each.get(k) else {
                out.push(so_far.clone());
                return;
            };
            let after = (0..k)
                .rev()
                .find(|j| each[*j] == each[k])
                .and_then(|j| blockers.iter().position(|b| *b == so_far[j].0));
            let (fresh, taken): (Vec<ObjectId>, Vec<ObjectId>) = of_name
                .iter()
                .partition(|x| !so_far.iter().any(|(_, y)| y == *x));
            let free: Vec<ObjectId> = blockers
                .iter()
                .enumerate()
                .filter(|(n, b)| {
                    after.is_none_or(|a| *n > a) && !so_far.iter().any(|(x, _)| x == *b)
                })
                .map(|(_, b)| *b)
                .collect();
            for blocker in free {
                for a in fresh.iter().chain(&taken) {
                    so_far.push((blocker, *a));
                    every(each, so_far, out);
                    so_far.pop();
                }
            }
        }
        let mut out = Vec::new();
        every(&each, &mut Vec::new(), &mut out);
        if out.len() > BLOCK_READINGS {
            return Err(Stop::Unfollowed {
                event: "Blocks: more ways to read a combat's blocks than the replay lists".into(),
                card: None,
            });
        }
        if out.is_empty() {
            // More lines blocking with a token than the engine has
            // creatures of its name, where it has every one the log's
            // "creates" lines made: the log printing a block twice, which
            // no reading of the rules gives (CR 509.1a), stopped by name.
            // With fewer than the log made, it is the engine's.
            if let Some(n) = self.token_blocks_beyond_created(&names, can) {
                return Err(Stop::Unfollowed {
                    event: "Blocks: more lines blocking with a token than the log created".into(),
                    card: Some(n),
                });
            }
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: "more blockers of a name than there are".into(),
            }));
        }
        Ok(out)
    }

    /// The token name more of `names`, the block lines' blockers and
    /// attackers, give than there are creatures of it among `can`, every
    /// line of it the same block repeated, where `can` has as many as every
    /// "creates" line of the game before this one made for the blocking
    /// player (Crashing Footfalls's "creates two Rhino Tokens.").
    fn token_blocks_beyond_created(
        &self,
        names: &[(String, String)],
        can: &[ObjectId],
    ) -> Option<String> {
        let game = self.game.as_ref().expect("set up");
        let chars = game.characteristics();
        let defender = chars.get(can.first()?)?.controller;
        names
            .iter()
            .map(|(b, _)| b)
            .filter(|n| n.ends_with(" Token"))
            .find(|n| {
                let theirs: Vec<&(String, String)> =
                    names.iter().filter(|(b, _)| b == *n).collect();
                if theirs.iter().any(|pair| *pair != theirs[0]) {
                    return false;
                }
                let lines = theirs.len();
                let plural = format!("{n}s");
                let created: u32 = self.entries[..self.at]
                    .iter()
                    .filter_map(|e| match &e.event {
                        Event::Creates {
                            player,
                            count,
                            what,
                            under,
                            ..
                        } if (what == *n || *what == plural)
                            && self.seat(under.unwrap_or(*player)) == defender =>
                        {
                            Some(*count)
                        }
                        _ => None,
                    })
                    .sum();
                let have = can
                    .iter()
                    .filter(|id| {
                        game.permanents()
                            .get(*id)
                            .and_then(|x| game.card(x.card))
                            .is_some_and(|t| t.name == **n)
                    })
                    .count();
                created > 0 && have == created as usize && lines > have
            })
            .cloned()
    }

    /// Whether the block on line `i` is taken back before blockers are
    /// declared: the next line this turn naming its blocker, as a block or
    /// not, says it stops blocking (as `blocks_ahead` reads it).
    fn taken_back(&self, i: usize) -> bool {
        let Event::Blocks {
            blocker: Object::Card(c),
            ..
        } = &self.entries[i].event
        else {
            return false;
        };
        self.entries
            .iter()
            .skip(i + 1)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|e| match &e.event {
                Event::Blocks {
                    blocker: Object::Card(x),
                    ..
                } if x == c => Some(false),
                Event::StopsBlocking(x) if x == c => Some(true),
                _ => None,
            })
            .unwrap_or(false)
    }

    /// The name a log gives a card: a two-faced card's by the face up.
    /// Whether a permanent named `name` that `p` controls is attacking `q`.
    fn attacking_named(&self, p: PlayerId, q: PlayerId, name: &str) -> bool {
        self.attacking_named_count(p, q, name) > 0
    }

    /// How many of `p`'s creatures named `name` are attacking `q`.
    fn attacking_named_count(&self, p: PlayerId, q: PlayerId, name: &str) -> usize {
        let game = self.game.as_ref().expect("set up");
        let chars = game.characteristics();
        game.attacks()
            .iter()
            .filter(|(a, d)| {
                *d == q
                    && chars.get(a).is_some_and(|c| c.controller == p)
                    && game
                        .permanents()
                        .get(a)
                        .and_then(|x| game.card(x.card))
                        .is_some_and(|t| t.name == name)
            })
            .count()
    }

    fn name_of(&self, c: CardId) -> String {
        let game = self.game.as_ref().expect("set up");
        game.face_name(c).map(str::to_string).unwrap_or_default()
    }

    /// The triggered abilities the log shows from the line being followed
    /// to the end of the turn.
    fn next_trigger_lines(&self) -> Vec<log::Trigger> {
        self.entries
            .iter()
            .skip(self.at)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)) || e.turn.is_none())
            .filter_map(|e| match &e.event {
                Event::Trigger(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    /// The log's targets as the engine's, one per slot: a player by their
    /// seat, a card by a permanent of that name among the slot's legal
    /// targets. Two permanents of one name are told apart by nothing the
    /// log says, so the first is taken.
    fn aim(
        &mut self,
        aims: &[log::Aim],
        slots: &[Vec<Target>],
        word: &[usize],
        theirs: &[Option<usize>],
        card: &str,
    ) -> Result<Vec<Target>, Stop> {
        let wrong = || {
            Stop::Diverged(Divergence::Targets {
                card: card.to_string(),
            })
        };
        // "Up to one target": a line naming no target chose none, which
        // the log tells apart from a target only when every slot may be
        // left empty.
        if aims.is_empty() && slots.iter().all(|s| s.contains(&Target::Nothing)) {
            return Ok(vec![Target::Nothing; slots.len()]);
        }
        // Fewer named than slots: the "up to one" slots left empty, only
        // when exactly that many may be, so which ones is never a guess
        // (Raubahn's trigger naming only the attacker, no Equipment).
        let upto = slots
            .iter()
            .filter(|s| s.contains(&Target::Nothing))
            .count();
        let skip_upto = aims.len() < slots.len() && slots.len() - aims.len() == upto;
        // Or the last "up to" slots of one word "target" that has more
        // than one ("up to three target cards", Pyrokinesis's "any number
        // of target creatures", whose first must be chosen), when they
        // are the only ones that may be empty: slots of one word are
        // alike, so which of them are left empty is no choice (CR
        // 601.2c).
        let mut alike_empty = vec![false; slots.len()];
        if aims.len() < slots.len() && !skip_upto {
            let missing = slots.len() - aims.len();
            let of_word = |w: usize| (0..slots.len()).filter(move |k| word[*k] == w);
            let upto_words: BTreeSet<usize> = (0..slots.len())
                .filter(|k| slots[*k].contains(&Target::Nothing))
                .map(|k| word[k])
                .collect();
            let [w] = upto_words.into_iter().collect::<Vec<_>>()[..] else {
                return Err(wrong());
            };
            let group: Vec<usize> = of_word(w).collect();
            if group.len() < missing
                || group.len() == 1
                || !group[group.len() - missing..]
                    .iter()
                    .all(|k| slots[*k].contains(&Target::Nothing))
            {
                return Err(wrong());
            }
            for k in &group[group.len() - missing..] {
                alike_empty[*k] = true;
            }
        }
        if aims.len() > slots.len() {
            return Err(wrong());
        }
        let mut out = Vec::new();
        let mut aims = aims.iter();
        for (k, legal) in slots.iter().enumerate() {
            if (skip_upto && legal.contains(&Target::Nothing)) || alike_empty[k] {
                out.push(Target::Nothing);
                continue;
            }
            let aim = aims.next().ok_or_else(wrong)?;
            let t = match &aim.target {
                // An ability on the stack: "Triggered ability from Phyrexian
                // Dreadnought", or an activated one by its source's name.
                _ if legal.iter().any(|t| matches!(t, Target::Ability(_))) => {
                    self.aimed_ability(&aim.target, legal).ok_or_else(wrong)?
                }
                log::Target::Player(p) => Target::Player(self.seat(*p)),
                log::Target::Object(o @ (Object::Card(_) | Object::Hidden(_))) => {
                    let called = self.called(o)?;
                    let k = match self.aim_pick {
                        Some((at, k)) if at == self.at => k,
                        _ => 0,
                    };
                    let game = self.game.as_ref().expect("set up");
                    // Of permanents of one name, an opponent's first, as
                    // most spells aimed at one are removal; an Aura's
                    // caster's own first.
                    let (caster, aura) = match game.decision() {
                        Decision::Targets { player, card, .. } => (
                            Some(player),
                            game.card(card)
                                .is_some_and(|t| t.type_line.contains("Aura")),
                        ),
                        _ => (None, false),
                    };
                    let chars = game.characteristics();
                    let mut matching: Vec<&Target> = legal
                        .iter()
                        .filter(|t| match (t, &called) {
                            (Target::Object(o), _) => is_called(game, o, &called),
                            (Target::Spell(c), Called::Name(name)) => {
                                !game.face_down_on_stack(*c)
                                    && game.card(*c).is_some_and(|t| t.is_called(name))
                            }
                            (Target::Spell(c), Called::FaceDown(d)) => {
                                c == d && game.face_down_on_stack(*c)
                            }
                            (Target::Card(c), Called::Name(name)) => {
                                game.card(*c).is_some_and(|t| t.is_called(name))
                            }
                            (
                                Target::Player(_)
                                | Target::Ability(_)
                                | Target::Card(_)
                                | Target::Nothing,
                                _,
                            ) => false,
                        })
                        .collect();
                    matching.sort_by_key(|t| match t {
                        Target::Object(o) => {
                            let mine = chars.get(o).map(|c| c.controller) == caster;
                            mine != aura
                        }
                        _ => false,
                    });
                    // A card "from their graveyard": only that player's
                    // (`Decision::Targets`'s `theirs`), so one in another
                    // graveyard is never taken for a hidden one there.
                    let slot = out.len();
                    if let Some(p) = theirs[slot] {
                        let owner = match out.get(p) {
                            Some(Target::Player(q)) => Some(*q),
                            _ => None,
                        };
                        matching.retain(|t| match t {
                            Target::Card(c) => Some(game.owner(*c)) == owner,
                            _ => false,
                        });
                    }
                    // Cards of one name the log doesn't tell apart (two
                    // Wall of Blossoms): one word "target" never takes a
                    // card twice, and another word may (CR 601.2c).
                    matching.retain(|t| !(0..slot).any(|j| word[j] == word[slot] && out[j] == **t));
                    // A card in a graveyard the log names that may be one
                    // no one named there, which the engine can't offer.
                    let hidden_there = game
                        .players()
                        .iter()
                        .any(|q| q.graveyard().iter().any(|c| game.card(*c).is_none()));
                    if matching.is_empty()
                        && hidden_there
                        && legal
                            .iter()
                            .all(|t| matches!(t, Target::Card(_) | Target::Nothing))
                    {
                        return Err(Stop::Unfollowed {
                            event: "a target card in a graveyard no one named".into(),
                            card: Some(card.to_string()),
                        });
                    }
                    **matching.get(k).or(matching.first()).ok_or_else(wrong)?
                }
                _ => return Err(wrong()),
            };
            if !legal.contains(&t) {
                return Err(wrong());
            }
            out.push(t);
        }
        Ok(out)
    }

    /// Whether an ability on the stack is of a source called `name`.
    fn ability_on_stack(&self, name: &str) -> bool {
        let game = self.game.as_ref().expect("set up");
        game.stack().iter().any(|o| match o {
            StackObject::Trigger { source, .. } | StackObject::Ability { source, .. } => {
                game.card(*source).is_some_and(|t| t.is_called(name))
            }
            StackObject::Spell { .. } | StackObject::Speed { .. } => false,
        })
    }

    /// The ability on the stack among `legal` a log's target names, by its
    /// source: the topmost of that name, the one just put there being what
    /// is answered.
    fn aimed_ability(&self, target: &log::Target, legal: &[Target]) -> Option<Target> {
        let (name, trigger) = match target {
            log::Target::Named(n) => match n.strip_prefix("Triggered ability from ") {
                Some(n) => (n, Some(true)),
                None => match n.strip_prefix("Activated ability from ") {
                    Some(n) => (n, Some(false)),
                    None => (n.as_str(), None),
                },
            },
            log::Target::Object(Object::Card(c)) => (c.name(), None),
            _ => return None,
        };
        let game = self.game.as_ref().expect("set up");
        game.stack().iter().rev().find_map(|o| {
            let (source, seq, is_trigger) = match o {
                StackObject::Trigger { source, seq, .. } => (*source, *seq, true),
                StackObject::Ability { source, seq, .. } => (*source, *seq, false),
                // No source for a log to name it by.
                StackObject::Spell { .. } | StackObject::Speed { .. } => return None,
            };
            (trigger.is_none_or(|t| t == is_trigger)
                && legal.contains(&Target::Ability(seq))
                && game.card(source).is_some_and(|t| t.is_called(name)))
            .then_some(Target::Ability(seq))
        })
    }

    /// `p` surveils `cards` (CR 701.25a): their next line, "puts [X] into
    /// their graveyard", "puts N cards on top of their library" or both on
    /// one line, says which went where, naming those put into the
    /// graveyard. It is printed as the surveil resolves, so before any
    /// spell is cast, land played or ability activated after it; a line
    /// of that shape past one is another instruction's (Fact or Fiction's
    /// pile, Sylvan Library's card). A hidden card is named as it is put
    /// there; a known one must be the card named. With no such line the
    /// surveil is one the log doesn't show. Cards kept on top in an order
    /// the log never shows are alike only while all are hidden.
    fn surveil(&mut self, p: PlayerId, cards: Vec<CardId>) -> Followed {
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| {
                *k == self.at
                    || !matches!(
                        e.event,
                        Event::TurnBegins(_)
                            | Event::Casts(_)
                            | Event::CastsFaceDown { .. }
                            | Event::Activates(_)
                            | Event::PlaysLand { .. }
                    )
            })
            .find_map(|(k, e)| match &e.event {
                Event::PutsInGraveyard {
                    player,
                    cards,
                    then_top,
                } if self.seat(*player) == p && !self.consumed.contains(&k) => {
                    let names: Vec<String> = cards.iter().map(|c| c.name().to_string()).collect();
                    Some((k, names, *then_top as usize))
                }
                Event::PutsInLibrary {
                    player,
                    cards: log::Moved::Unseen(n),
                    owner,
                    end: log::End::Top,
                    by: None,
                } if self.seat(*player) == p
                    && self.seat(*owner) == p
                    && !self.consumed.contains(&k) =>
                {
                    Some((k, Vec::new(), *n as usize))
                }
                _ => None,
            });
        let Some((k, names, top)) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: "a surveil".into(),
            }));
        };
        if names.len() + top != cards.len() {
            return Err(Stop::Diverged(Divergence::Surveil {
                log: names.len() + top,
                engine: cards.len(),
            }));
        }
        let mut left = cards.clone();
        let mut graveyard = Vec::new();
        for name in &names {
            let game = self.game();
            let known = left
                .iter()
                .position(|c| game.card(*c).is_some_and(|t| t.is_called(name)));
            let at = match known {
                Some(at) => at,
                None => {
                    let Some(at) = left.iter().position(|c| game.card(*c).is_none()) else {
                        return Err(Stop::Diverged(Divergence::Surveilled {
                            card: name.clone(),
                        }));
                    };
                    let text = self.text(name)?;
                    name_hidden(self.game.as_mut().expect("set up"), left[at], text)?;
                    at
                }
            };
            graveyard.push(left.remove(at));
        }
        let game = self.game();
        if left.len() > 1 && left.iter().any(|c| game.card(*c).is_some()) {
            return Err(Stop::Unfollowed {
                event: "the order of a surveil's cards kept on top, one of them known, which \
                        no line shows"
                    .into(),
                card: None,
            });
        }
        self.consumed.insert(k);
        self.did(
            k,
            format!(
                "surveiled {} into the graveyard, {top} on top (CR 701.25a)",
                names.len()
            ),
        );
        self.act(Answer::Surveil {
            top: left,
            graveyard,
        })
    }

    /// Mox Diamond would enter, and `p` may discard a land card instead:
    /// the log's next "discards [X]" line of theirs this turn says they
    /// did, and which; with none, they didn't, and it went to the
    /// graveyard.
    fn discard_to_enter(&mut self, p: PlayerId) -> Followed {
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Discards { player, cards }
                    if self.seat(*player) == p && !self.consumed.contains(&k) =>
                {
                    match cards.as_slice() {
                        [Object::Card(c)] => Some((k, c.name().to_string())),
                        _ => None,
                    }
                }
                _ => None,
            });
        let Some((k, name)) = said else {
            return self.act(Answer::Pick(None));
        };
        let Some(c) = self.in_hand(p, &name)? else {
            return Err(Stop::Diverged(Divergence::NotInHand { card: name }));
        };
        self.consumed.insert(k);
        self.did(k, "discarded instead, so it entered (CR 614.1a)");
        self.act(Answer::Pick(Some(c)))
    }

    /// "Each opponent exiles a card from their hand" (Yarok's Fenlurker):
    /// the log never names the card. Any card still hidden is one no line
    /// has shown, and hidden cards are alike by name until a line names
    /// one, so the first of them; then each card of another name the hand
    /// holds, if a later line can't be followed without it. A hidden card
    /// first because it is the pick a later line contradicts soonest: the
    /// hand left can play fewer unnamed cards. Hidden cards differ in one
    /// way, drawn this turn or not, which only Sylvan Library's choice
    /// reads; a Fenlurker resolving between a draw and that choice would
    /// need the drawn card tried apart.
    fn exile_from_hand(&mut self, hand: Vec<CardId>) -> Followed {
        let game = self.game();
        let mut picks: Vec<CardId> = Vec::new();
        let mut names: Vec<Option<String>> = Vec::new();
        for c in hand {
            let name = game.card(c).map(|t| t.name.clone());
            if !names.contains(&name) {
                names.push(name);
                picks.push(c);
            }
        }
        // Hidden first.
        let hidden = names.iter().position(Option::is_none);
        if let Some(k) = hidden {
            picks.swap(0, k);
            names.swap(0, k);
        }
        let Some((first, others)) = picks.split_first() else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: "a card exiled from an empty hand".into(),
            }));
        };
        if !others.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: others
                    .iter()
                    .zip(&names[1..])
                    .map(|(c, n)| {
                        Retry::Answer(
                            Answer::Pick(Some(*c)),
                            format!(
                                "exiled {} from the hand instead",
                                n.as_deref().unwrap_or("a card no line names")
                            ),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(Answer::Pick(Some(*first)))?;
        let at = self.at;
        self.did(
            at,
            match &names[0] {
                Some(n) => format!("exiled {n} from the hand, which the log never names"),
                None => "exiled a card no line names from the hand".to_string(),
            },
        );
        Ok(())
    }

    /// "Untap up to three lands": which, the log never says. Its player
    /// untaps as many as it lets them of their own, the first of them
    /// first, and the replay goes back to each other set of that many if
    /// a later line can't be followed without it (a land that makes the
    /// colour a later spell needs). Sets alike by name and stun counters
    /// are one, as `exile_from_hand`'s cards are: three of eight tapped
    /// Islands is one try, not 56, but a stunned Island stays tapped (CR
    /// 122.1d), so it is no other Island and comes last. Untapping fewer,
    /// or an opponent's, leaves the player less mana and nothing more, so
    /// it is never tried.
    fn untap_up_to(&mut self, p: PlayerId, n: u32, legal: Vec<ObjectId>) -> Followed {
        let chars = self.game().characteristics();
        let mut mine: Vec<ObjectId> = legal
            .into_iter()
            .filter(|o| chars.get(o).is_some_and(|c| c.controller == p))
            .collect();
        let game = self.game();
        mine.sort_by_key(|o| game.counters_on(*o, &Counter::Stun) > 0);
        let k = mine.len().min(n as usize);
        let name = |o: &ObjectId| {
            (
                game.card(game.permanents()[o].card).map(|t| t.name.clone()),
                game.counters_on(*o, &Counter::Stun),
            )
        };
        let mut sets: Vec<Vec<ObjectId>> = Vec::new();
        let mut seen: BTreeSet<Vec<(Option<String>, u32)>> = BTreeSet::new();
        let mut pick: Vec<usize> = (0..k).collect();
        // Every set of `k` of `mine`, in order, one of each by its names.
        loop {
            let set: Vec<ObjectId> = pick.iter().map(|i| mine[*i]).collect();
            let mut names: Vec<(Option<String>, u32)> = set.iter().map(name).collect();
            names.sort();
            if seen.insert(names) {
                sets.push(set);
            }
            let Some(i) = (0..k).rev().find(|i| pick[*i] < mine.len() - k + i) else {
                break;
            };
            pick[i] += 1;
            for j in i + 1..k {
                pick[j] = pick[j - 1] + 1;
            }
        }
        let describe = |game: &Game, set: &[ObjectId]| -> String {
            let names: Vec<String> = set
                .iter()
                .map(|o| {
                    let name = game
                        .card(game.permanents()[o].card)
                        .map_or("a card no line names".to_string(), |t| t.name.clone());
                    format!("{name} #{}", o.0)
                })
                .collect();
            if names.is_empty() {
                "nothing".to_string()
            } else {
                names.join(", ")
            }
        };
        let first = sets.remove(0);
        if !sets.is_empty() {
            let game = self.game().clone();
            let others = sets
                .iter()
                .map(|set| {
                    Retry::Answer(
                        Answer::Untap(set.clone()),
                        format!("untapped {} instead", describe(&game, set)),
                    )
                })
                .collect();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others,
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        let did = format!("untapped {}", describe(self.game(), &first));
        self.act(Answer::Untap(first))?;
        let at = self.at;
        self.did(at, did);
        Ok(())
    }

    /// "Sacrifice this creature unless you discard a card" (CR 118.12a):
    /// the log's next "discards [X]" line of `p`'s this turn says they
    /// paid, and with what; with none, they didn't, and the permanent's
    /// sacrifice prints nothing. Masticore's and Solitary Confinement's
    /// upkeep, where the discard is the line after the trigger's.
    fn discard_unless(&mut self, p: PlayerId, card: CardId, ward: bool) -> Followed {
        let source = self.name_of(card);
        let (before, knew) = (self.game().clone(), self.knew());
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Discards { player, cards }
                    if self.seat(*player) == p && !self.consumed.contains(&k) =>
                {
                    match cards.as_slice() {
                        [Object::Card(c)] => Some((k, c.name().to_string())),
                        _ => None,
                    }
                }
                _ => None,
            });
        let Some((k, name)) = said else {
            self.act(Answer::Pick(None))?;
            let at = self.at;
            self.did(at, format!("discarded nothing for {source} (CR 118.12a)"));
            return Ok(());
        };
        let Some(c) = self.in_hand(p, &name)? else {
            return Err(Stop::Diverged(Divergence::NotInHand { card: name }));
        };
        // A ward's payment is never printed, nor the spell or ability it
        // counters, so the discard found may be a later one, cleanup's:
        // with a way back that doesn't pay (CR 702.21a).
        if ward {
            self.checkpoints.push(Checkpoint {
                game: before,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Answer(
                    Answer::Pick(None),
                    format!("discarded nothing for {source}'s ward (CR 118.12a)"),
                )],
                knew,
                back: Back::Any,
            });
        }
        self.consumed.insert(k);
        self.did(
            k,
            format!("discarded for {source}'s \"unless\" (CR 118.12a)"),
        );
        self.act(Answer::Pick(Some(c)))
    }

    /// "Sacrifice it unless you return a non-Lair land you control to its
    /// owner's hand" (CR 118.12a): the log's next "[X] is returned to
    /// p's hand from the battlefield" lines this turn say they paid, and
    /// with what; with none, they didn't. Of permanents of its name, a
    /// tapped one: the untapped one left does all a tapped one could.
    fn return_unless(&mut self, p: PlayerId, card: CardId, mut legal: Vec<ObjectId>) -> Followed {
        let source = self.name_of(card);
        let said: Vec<(usize, String)> = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .filter_map(|(k, e)| match &e.event {
                Event::ReturnedToHand {
                    card,
                    owner,
                    from: log::Zone::Battlefield,
                } if self.seat(*owner) == p && !self.consumed.contains(&k) => {
                    Some((k, card.name().to_string()))
                }
                _ => None,
            })
            .take(1)
            .collect();
        if said.is_empty() {
            self.act(Answer::ReturnToHand(Vec::new()))?;
            let at = self.at;
            self.did(at, format!("returned nothing for {source} (CR 118.12a)"));
            return Ok(());
        }
        let game = self.game.as_ref().expect("set up");
        let name = |o: &ObjectId| {
            game.face_name(game.permanents()[o].card)
                .map(str::to_string)
        };
        legal.sort_by_key(|o| !game.permanents()[o].tapped);
        let [(_, n)] = said.as_slice() else {
            unreachable!("the lowering asks for one permanent")
        };
        let Some(first) = legal
            .iter()
            .find(|o| name(o).as_deref() == Some(n.as_str()))
        else {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("returning {n} to its owner's hand"),
            }));
        };
        let chosen = vec![*first];
        let first = format!("returned {n} for {source}'s \"unless\" (CR 118.12a)");
        for (k, _) in &said {
            self.consumed.insert(*k);
        }
        let at = self.at;
        self.did(at, first);
        self.act(Answer::ReturnToHand(chosen))
    }

    /// The index of `name`'s ability that functions only in a hand (CR
    /// 113.6m) whose effect an "activates an ability of" line prints as
    /// `said`: `None` when no such ability's does, and stopped by name when
    /// another of its abilities' effects reads the same, since the line
    /// doesn't say which.
    fn hand_ability_said(&mut self, name: &str, said: &str) -> Result<Option<u16>, Stop> {
        let Ok(text) = self.text(name) else {
            return Ok(None);
        };
        let hand = Game::hand_ability_texts(&text);
        if hand.is_empty() {
            return Ok(None);
        }
        let said = said.trim().trim_end_matches("...").to_lowercase();
        if said.is_empty() {
            return Ok(None);
        }
        let reads = |line: &str| {
            let effect = line.split_once(": ").map_or(line, |(_, e)| e);
            effect.to_lowercase().starts_with(&said)
        };
        let from_hand: Vec<u16> = hand
            .iter()
            .filter(|(_, line)| reads(line))
            .map(|(n, _)| *n)
            .collect();
        let elsewhere = text
            .rules_text()
            .lines()
            .any(|line| reads(line) && !hand.iter().any(|(_, l)| l == line));
        match from_hand.as_slice() {
            [] => Ok(None),
            [n] if !elsewhere => Ok(Some(*n)),
            _ => Err(Stop::Unfollowed {
                event: "Activates an ability that reads as one from a hand and another".into(),
                card: Some(name.to_string()),
            }),
        }
    }

    /// `p` cycles the card of this name from their hand, or activates its
    /// ability that discards it there (CR 113.6m): offered any time they
    /// have priority, the stack resolving first down to what a later
    /// line shows resolving, as a play's does.
    fn cycle(
        &mut self,
        p: PlayerId,
        name: &str,
        from: usize,
        i: usize,
        how: FromHand<'_>,
    ) -> Followed {
        let what = match how {
            FromHand::Cycling => "cycle",
            FromHand::Discarding(..) => "activate from a hand",
        };
        self.text(name)?;
        let turn = self.game().turn();
        // Cycled in response to what is on the stack if what follows says
        // so, as an ability may be: Eternal Dragon cycled with the Swamp
        // Rishadan Port's ability is about to tap, leaving the Wasteland
        // activated next untapped.
        let respond = self.respond == Some(from);
        if !respond && !self.game().stack().is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: from,
                trace: self.trace.len(),
                resume: from,
                others: vec![Retry::Respond],
                knew: self.knew(),
                back: Back::Triggers,
            });
        }
        while !respond && !self.game().stack().is_empty() && !self.resolves_later() {
            self.pass()?;
            if self.game().turn() != turn {
                break;
            }
        }
        loop {
            let game = self.game();
            if game.turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("{what} {name}"),
                }));
            }
            if let Decision::Priority { player, .. } = game.decision() {
                if player == p {
                    if let Some(c) = self.in_hand(p, name)? {
                        let Decision::Priority { actions, .. } = self.game().decision() else {
                            unreachable!("naming a card changes no decision")
                        };
                        match how {
                            FromHand::Cycling if actions.contains(&Action::Cycle(c)) => {
                                let before = self.game().clone();
                                self.act(Answer::Act(Action::Cycle(c)))?;
                                if let Decision::AnnounceX { .. } = self.game().decision() {
                                    self.cycling_x(from, i, before, name)?;
                                }
                                self.aim_and_pay(i, &[], name)?;
                                return Ok(());
                            }
                            FromHand::Discarding(n, targets)
                                if actions.contains(&Action::ActivateFromHand(c, n)) =>
                            {
                                self.act(Answer::Act(Action::ActivateFromHand(c, n)))?;
                                self.aim_and_pay(i, targets, name)?;
                                return Ok(());
                            }
                            _ => {}
                        }
                        if let Some(r) = self.game().refusal(c) {
                            return Err(Stop::Refused {
                                card: name.to_string(),
                                node: r.node,
                                why: r.why,
                            });
                        }
                        // One from a hand waits for its timing (CR 602.5d)
                        // or a target (CR 601.2c) within the turn, as one
                        // from a graveyard does, and is a divergence if
                        // never offered.
                        if let FromHand::Cycling = how {
                            return Err(Stop::Unfollowed {
                                event: "Cycles".into(),
                                card: Some(name.to_string()),
                            });
                        }
                    }
                }
            }
            self.pass()?;
        }
    }

    /// The X announced for an {X} in a cycling cost (CR 107.3a), which the
    /// log never prints: the largest its cycler can pay for first, as a
    /// Shark Typhoon is cycled for all the mana there is, and each smaller
    /// one down to 0 kept to go back to, from `before` it was cycled, the
    /// lines followed again from the discard at `from`. A larger X can't
    /// be paid if a smaller one can't, so the payable ones are every X up
    /// to the first that can't be.
    fn cycling_x(&mut self, from: usize, i: usize, before: Game, name: &str) -> Followed {
        let now = self.game().clone();
        let payable = |x: u32| -> Result<bool, Stop> {
            let mut g = now.clone();
            if g.step(Answer::X(x)).is_err() {
                return Ok(false);
            }
            match g.decision() {
                Decision::Pay { player, owed, .. } => Ok(!solve(
                    &owed,
                    g.spendable(player),
                    g.player(player).life(),
                    &unlogged_mana(&g, player),
                )
                .is_empty()),
                _ if x == 0 => Ok(true),
                // Nothing owed for an X above 0 would leave every X
                // payable, with nothing to bound the search.
                _ => Err(Stop::Unfollowed {
                    event: "Cycles for an X whose cost owes nothing".into(),
                    card: Some(name.to_string()),
                }),
            }
        };
        if !payable(0)? {
            return Err(Stop::Diverged(Divergence::Unpayable {
                card: name.to_string(),
            }));
        }
        let mut most = 0;
        while payable(most + 1)? {
            most += 1;
        }
        let x = match self.x_pick {
            Some((at, x)) if at == i && x <= most => x,
            _ => {
                if most > 0 {
                    self.checkpoints.push(Checkpoint {
                        game: before,
                        entry: i,
                        trace: self.trace.len(),
                        resume: from,
                        others: (0..most).rev().map(Retry::CyclingX).collect(),
                        knew: self.knew(),
                        back: Back::Any,
                    });
                }
                most
            }
        };
        self.did(
            i,
            format!(
                "announced X = {x} for its cycling cost, which the log never prints (CR 107.3a)"
            ),
        );
        self.act(Answer::X(x))
    }

    /// A spell being cast or an ability activated: the targets the log
    /// shows, chosen before the cost (CR 601.2c, 602.2b), then its mana
    /// paid by the first payment the solver finds, the others kept to go
    /// back to. What paid it, said.
    fn aim_and_pay(&mut self, i: usize, targets: &[log::Aim], name: &str) -> Result<String, Stop> {
        // CR 601.2b: how an additional cost was paid comes before the
        // targets, and no line says it, whichever way the spell was cast.
        if let Decision::Instead { .. } = self.game().decision() {
            return Err(Stop::Unfollowed {
                event: "an additional cost that may be paid with mana instead".into(),
                card: Some(name.to_string()),
            });
        }
        if let Decision::Targets {
            slots,
            word,
            theirs,
            ..
        } = self.game().decision()
        {
            let chosen = self.aim(targets, &slots, &word, &theirs, name)?;
            self.act(Answer::Targets(chosen.clone()))?;
            // CR 601.2d: "targeting [Mogg Fanatic] for 2, and [Grim
            // Lavamancer] for 2.": each target's share, its note.
            if let Decision::Divide { among, .. } = self.game().decision() {
                let named: Vec<(Target, &log::Aim)> = chosen
                    .iter()
                    .filter(|t| **t != Target::Nothing)
                    .copied()
                    .zip(targets)
                    .collect();
                let shares = among
                    .iter()
                    .map(|t| {
                        named.iter().find(|(c, _)| c == t).and_then(|(_, a)| {
                            a.note.as_deref()?.strip_prefix("for ")?.parse().ok()
                        })
                    })
                    .collect::<Option<Vec<u32>>>()
                    .ok_or_else(|| Stop::Unfollowed {
                        event: "a division of damage the log doesn't give".into(),
                        card: Some(name.to_string()),
                    })?;
                self.act(Answer::Divide(shares))?;
            }
        } else if !targets.is_empty() {
            return Err(Stop::Diverged(Divergence::Targets {
                card: name.to_string(),
            }));
        }
        if let Decision::PayCards { .. } = self.game().decision() {
            self.pay_cards(i)?;
        }
        // What a cost taps, with no mana to pay before it.
        if let Decision::TapForCost { .. } = self.game().decision() {
            self.tap_for_cost()?;
        }
        // An ability's sacrifice with no mana to pay before it.
        if let Decision::Sacrifice { .. } = self.game().decision() {
            self.sacrifice()?;
        }
        // And what it returns to hand, named by the line beside this one
        // (Quirion Ranger's Forest), answered while this is the line
        // followed.
        if let Decision::ReturnToHand { .. } = self.game().decision() {
            self.return_to_hand()?;
        }
        if !matches!(self.game().decision(), Decision::Pay { .. }) {
            return Ok("no mana to pay".into());
        }
        self.tap_what_returns(i, name)?;
        self.tap_what_is_sacrificed()?;
        let payments = self.payments()?;
        let Some((first, rest)) = payments.split_first() else {
            return Err(Stop::Diverged(Divergence::Unpayable {
                card: name.to_string(),
            }));
        };
        if !rest.is_empty() {
            let game = self.game().clone();
            let back = paid_back(&game, &payments);
            self.checkpoints.push(Checkpoint {
                game,
                entry: i,
                trace: self.trace.len(),
                resume: i + 1,
                others: rest.iter().cloned().map(Retry::Pay).collect(),
                knew: self.knew(),
                back,
            });
        }
        pay_with(self.game(), first)?;
        // The rest of its cost, which the log doesn't show either.
        if let Decision::TapForCost { .. } = self.game().decision() {
            self.tap_for_cost()?;
        }
        if let Decision::Sacrifice { .. } = self.game().decision() {
            self.sacrifice()?;
        }
        if let Decision::PayCards { .. } = self.game().decision() {
            self.pay_cards(i)?;
        }
        if let Decision::ReturnToHand { .. } = self.game().decision() {
            self.return_to_hand()?;
        }
        Ok(describe(first))
    }

    /// A spell whose cost returns permanents to hand, Gush's Islands: those
    /// the line beside it names are tapped for mana first, as many as the
    /// cost returns that aren't tapped already, the mana floating (CR
    /// 601.2g–h). The log never shows a mana ability, and a land returned
    /// untapped would have made nothing.
    fn tap_what_returns(&mut self, i: usize, name: &str) -> Followed {
        let Decision::Pay { player, .. } = self.game().decision() else {
            return Ok(());
        };
        let Some(q) = self.player_of(player) else {
            return Ok(());
        };
        let Some(j) = self.returned_for(i, q, name) else {
            return Ok(());
        };
        let Event::ReturnsToHand { cards, .. } = &self.entries[j].event else {
            return Ok(());
        };
        let names: Vec<String> = cards.iter().map(|c| c.name().to_string()).collect();
        let game = self.game();
        let name_of = |o: &ObjectId| {
            game.card(game.permanents()[o].card)
                .map(|t| t.name.clone())
                .unwrap_or_default()
        };
        let tapped = game
            .permanents()
            .iter()
            .filter(|(o, p)| {
                p.tapped
                    && game.characteristics()[*o].controller == player
                    && names.contains(&name_of(o))
            })
            .count();
        let mut wanted = names.len().saturating_sub(tapped);
        while wanted > 0 {
            let Decision::Pay { actions, .. } = self.game().decision() else {
                return Ok(());
            };
            let game = self.game();
            let tap = actions.iter().find_map(|a| match a {
                Payment::Mana(m)
                    if m.pays.is_empty()
                        && m.sacrifices.is_none()
                        && m.taps.is_empty()
                        && !game.permanents()[&m.source].tapped
                        && names.contains(
                            &game
                                .card(game.permanents()[&m.source].card)
                                .map(|t| t.name.clone())
                                .unwrap_or_default(),
                        ) =>
                {
                    Some(*a)
                }
                _ => None,
            });
            let Some(tap) = tap else {
                return Ok(());
            };
            self.act(Answer::Pay(tap))?;
            wanted -= 1;
        }
        Ok(())
    }

    /// A permanent the triggered ability about to resolve sacrifices of
    /// itself, Sanctum of Ugin's "you may sacrifice this land": tapped for
    /// mana first by its controller, at priority (CR 605.3a), the mana
    /// floating until the step ends (CR 106.4), for what a later line
    /// casts (Kozilek, Butcher of Truth, paid for with Sanctum's {C}). The
    /// log never shows a mana ability, and sacrificed untapped it would
    /// have made nothing. Left untapped instead, to go back to, as its
    /// "may" may be declined.
    fn tap_what_a_trigger_sacrifices(&mut self) -> Followed {
        let i = self.at;
        let game = self.game();
        let Some(o) = game.top_sacrifices_its_permanent() else {
            return Ok(());
        };
        if self.kept_untapped.contains(&(i, o)) {
            return Ok(());
        }
        let game = self.game();
        let Decision::Priority { player, actions } = game.decision() else {
            return Ok(());
        };
        // Only the player with priority's own permanents offer them mana.
        if game.triggers_on_tapping(o) {
            return Ok(());
        }
        // Only its own {T}, no other cost: what else it spends, taps or
        // pays costs more than the tap.
        let mut mana: Vec<ManaActivation> = actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m) if m.source == o && game.costs_only_its_tap(m) => Some(*m),
                _ => None,
            })
            .collect();
        if mana.is_empty() {
            return Ok(());
        }
        let card = game.permanents()[&o].card;
        self.by_colour(player, &mut mana, |m| m.adds);
        let name = self.name_of(card);
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game,
            entry: i,
            trace: self.trace.len(),
            resume: i,
            others: mana[1..]
                .iter()
                .map(|m| {
                    Retry::Answer(
                        Answer::Act(Action::Mana(*m)),
                        format!("tapped {name} for {} instead", m.adds),
                    )
                })
                .chain(std::iter::once(Retry::KeepUntapped(o)))
                .collect(),
            knew: self.knew(),
            // Tapped, a creature can't block either, not only pay.
            back: Back::Any,
        });
        self.act(Answer::Act(Action::Mana(mana[0])))?;
        self.did(
            i,
            format!(
                "tapped {name} for {} before its ability sacrifices it, the mana floating",
                mana[0].adds
            ),
        );
        Ok(())
    }

    /// A land the triggered ability about to resolve has its controller
    /// return for an "unless", the line after naming it (Rith's Grove's
    /// Forest): tapped for mana first, at priority (CR 605.3a), the mana
    /// floating until the step ends (CR 106.4), for what a later line casts
    /// (Armageddon, its fourth mana the Forest's). The log never shows a
    /// mana ability, and returned untapped it would have made nothing. Left
    /// untapped instead, to go back to: a land a later line needs
    /// untapped, or whose tapping would have triggered unseen.
    fn tap_what_a_trigger_returns(&mut self) -> Followed {
        let i = self.at;
        let game = self.game();
        let Some(returner) = game.top_returns_unless() else {
            return Ok(());
        };
        // Only the returner's own lands, which only they can tap: with
        // another player to act, none of `actions` is one of them.
        let Decision::Priority { actions, .. } = game.decision() else {
            return Ok(());
        };
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(i)
            .take_while(|(k, e)| *k == i || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::ReturnedToHand {
                    card,
                    owner,
                    from: log::Zone::Battlefield,
                } if self.seat(*owner) == returner && !self.consumed.contains(&k) => {
                    Some(card.name().to_string())
                }
                _ => None,
            });
        let Some(name) = said else {
            return Ok(());
        };
        let game = self.game.as_ref().expect("set up");
        let named: Vec<ObjectId> = game
            .permanents()
            .iter()
            .filter(|(o, p)| {
                game.characteristics()[*o].controller == returner
                    && game.face_name(p.card) == Some(name.as_str())
            })
            .map(|(o, _)| *o)
            .collect();
        let kept = &self.kept_untapped;
        let Some(&o) = named.iter().find(|o| !kept.contains(&(i, **o))) else {
            return Ok(());
        };
        // A land whose tapping triggers is tapped too: the log shows the
        // trigger if it was, and leaving it untapped is the way back.
        let game = self.game.as_ref().expect("set up");
        let mut mana: Vec<ManaActivation> = actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m) if m.source == o && game.costs_only_its_tap(m) => Some(*m),
                _ => None,
            })
            .collect();
        if mana.is_empty() {
            return Ok(());
        }
        self.by_colour(returner, &mut mana, |m| m.adds);
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game,
            entry: i,
            trace: self.trace.len(),
            resume: i,
            others: mana[1..]
                .iter()
                .map(|m| {
                    Retry::Answer(
                        Answer::Act(Action::Mana(*m)),
                        format!("tapped {name} for {} instead", m.adds),
                    )
                })
                .chain(std::iter::once(Retry::KeepUntapped(o)))
                .collect(),
            knew: self.knew(),
            back: Back::Any,
        });
        self.act(Answer::Act(Action::Mana(mana[0])))?;
        self.did(
            i,
            format!(
                "tapped {name} for {} before it is returned for an \"unless\", the mana floating",
                mana[0].adds
            ),
        );
        Ok(())
    }

    /// An ability whose cost returns a permanent to hand that a mana
    /// ability counts, the line before naming it (Wirewood Symbiote's
    /// Elf, and Gaea's Cradle's "{G} for each creature you control"):
    /// that source is tapped for mana first, at priority (CR 605.3a), the
    /// mana floating until the step ends (CR 106.4). Its mana is counted
    /// as it is activated (CR 608.2h, 605.3b), and the log never shows a
    /// mana ability, so tapping it after would have made less. Left
    /// untapped instead, to go back to.
    fn tap_what_a_return_uncounts(&mut self, i: usize, name: &str) -> Followed {
        let quiet = |e: &Entry| matches!(e.event, Event::Chat { .. } | Event::Watching { .. });
        let Some(j) = (0..i).rev().find(|j| !quiet(&self.entries[*j])) else {
            return Ok(());
        };
        let Event::ReturnsToHand {
            cards,
            with: log::Source::Card(c),
            ..
        } = &self.entries[j].event
        else {
            return Ok(());
        };
        if c.name() != name {
            return Ok(());
        }
        let names: Vec<String> = cards.iter().map(|c| c.name().to_string()).collect();
        let game = self.game();
        let Decision::Priority { player, actions } = game.decision() else {
            return Ok(());
        };
        let returned: Vec<ObjectId> = game
            .permanents()
            .iter()
            .filter(|(o, perm)| {
                game.characteristics()[*o].controller == player
                    && game
                        .card(perm.card)
                        .is_some_and(|t| names.contains(&t.name))
            })
            .map(|(o, _)| *o)
            .collect();
        let taps: Vec<ManaActivation> = actions
            .iter()
            .filter_map(|a| match a {
                // Not one that sacrifices or taps others: that costs
                // more than the tap.
                Action::Mana(m)
                    if m.sacrifices.is_none()
                        && m.taps.is_empty()
                        && returned.iter().any(|o| game.mana_counts(m, *o)) =>
                {
                    Some(*m)
                }
                _ => None,
            })
            .collect();
        // One tap per source, its first way: a source whose ability
        // counts adds one pool (`Adds::ForEach`), however its own cost is
        // paid; unless it adds one of several, a color the log never
        // names (Sanctum Weaver), which no line here says.
        let mut adds: BTreeMap<ObjectId, BTreeSet<String>> = BTreeMap::new();
        for m in &taps {
            adds.entry(m.source).or_default().insert(m.adds.to_string());
        }
        if let Some(m) = taps.iter().find(|m| adds[&m.source].len() > 1) {
            let name = game
                .permanents()
                .get(&m.source)
                .and_then(|perm| game.card(perm.card))
                .map_or_else(|| format!("#{}", m.source.0), |t| t.name.clone());
            return Err(Stop::Refused {
                card: name,
                node: "a mana ability counting a returned permanent, of one of several colors"
                    .into(),
                why: "tapped first, its color is one no line names".into(),
            });
        }
        let mut seen = BTreeSet::new();
        let taps: Vec<ManaActivation> =
            taps.into_iter().filter(|m| seen.insert(m.source)).collect();
        if taps.is_empty() || self.untapped == Some(i) {
            return Ok(());
        }
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game,
            entry: i,
            trace: self.trace.len(),
            resume: i,
            others: vec![Retry::Untapped],
            knew: self.knew(),
            // Tapped, a creature that counts (Priest of Titania) can't
            // attack or block either, not only pay.
            back: Back::Any,
        });
        for m in taps {
            self.act(Answer::Act(Action::Mana(m)))?;
            self.did(
                i,
                format!(
                    "tapped #{} for {} first, the mana floating",
                    m.source.0, m.adds
                ),
            );
        }
        Ok(())
    }

    /// A permanent of the activator's the ability about to be activated
    /// untaps, its one target, which the line names (Quirion Ranger's
    /// "Untap target creature." of Fyndhorn Elves): tapped for mana first,
    /// at priority (CR 605.3a), the mana floating until the step ends (CR
    /// 106.4). The log never shows a mana ability, and untapped, the untap
    /// would have done nothing. Only one of its name on the battlefield,
    /// so the target is the one tapped. Left untapped instead, to go back
    /// to.
    fn tap_what_an_untap_targets(
        &mut self,
        i: usize,
        activation: &Activation,
        targets: &[log::Aim],
    ) -> Followed {
        let [log::Aim {
            target: log::Target::Object(Object::Card(c)),
            ..
        }] = targets
        else {
            return Ok(());
        };
        if !self.game().only_untaps_its_target(activation) {
            return Ok(());
        }
        let name = self.permanent_name(c)?;
        let game = self.game.as_ref().expect("set up");
        let Decision::Priority { player, actions } = game.decision() else {
            return Ok(());
        };
        let called = Called::Name(name.clone());
        let named: Vec<ObjectId> = game
            .permanents()
            .keys()
            .filter(|o| is_called(game, o, &called))
            .copied()
            .collect();
        let [o] = named.as_slice() else {
            return Ok(());
        };
        let o = *o;
        if game.permanents()[&o].tapped
            || game.characteristics()[&o].controller != player
            || self.kept_untapped.contains(&(i, o))
        {
            return Ok(());
        }
        let mut mana: Vec<ManaActivation> = actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m) if m.source == o && game.costs_only_its_tap(m) => Some(*m),
                _ => None,
            })
            .collect();
        if mana.is_empty() {
            return Ok(());
        }
        self.by_colour(player, &mut mana, |m| m.adds);
        // Tapped first, it ends untapped all the same and the mana is
        // more, never less: left untapped is a way back only from a
        // trigger of its tapping. Its colour is one from any play the
        // mana leaves impossible.
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game: game.clone(),
            entry: i,
            trace: self.trace.len(),
            resume: i,
            others: vec![Retry::KeepUntapped(o)],
            knew: self.knew(),
            back: Back::TappedTrigger,
        });
        if mana.len() > 1 {
            self.checkpoints.push(Checkpoint {
                game,
                entry: i,
                trace: self.trace.len(),
                resume: i,
                others: mana[1..]
                    .iter()
                    .map(|m| {
                        Retry::Answer(
                            Answer::Act(Action::Mana(*m)),
                            format!("tapped {name} for {} instead", m.adds),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        self.act(Answer::Act(Action::Mana(mana[0])))?;
        self.did(
            i,
            format!(
                "tapped {name} for {} before the ability untaps it, the mana floating",
                mana[0].adds
            ),
        );
        Ok(())
    }

    /// The lines this turn before line `end` in which `p` removes a stun
    /// counter from `name`.
    fn stun_lines(&self, end: usize, p: PlayerId, name: &str) -> usize {
        self.entries[..end]
            .iter()
            .rev()
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
            .filter(|e| match &e.event {
                Event::RemovesCounters { player, counters } => {
                    self.seat(*player) == p && stun_counter(counters) == Some(name)
                }
                _ => false,
            })
            .count()
    }

    /// The stun counters the engine took off `p`'s permanents called
    /// `name` this turn instead of untapping them (CR 122.1d).
    fn unstunned(&self, p: PlayerId, name: &str) -> usize {
        let game = self.game.as_ref().expect("set up");
        game.unstunned()
            .iter()
            .filter(|(q, c)| *q == p && game.card(*c).is_some_and(|t| t.is_called(name)))
            .count()
    }

    /// A card a stun counter came off this turn, in the engine, more
    /// often than the log's lines before line `end` show.
    fn unlogged_stun(&self, end: usize) -> Option<String> {
        let game = self.game.as_ref()?;
        game.unstunned().iter().find_map(|(p, c)| {
            let name = game.card(*c)?.name.clone();
            (self.unstunned(*p, &name) > self.stun_lines(end, *p, &name)).then_some(name)
        })
    }

    /// Whether the next line (chat aside) is `player` removing a stun
    /// counter from `name`.
    fn stun_removed_next(&self, i: usize, player: log::Player, name: &str) -> bool {
        self.entries[i + 1..]
            .iter()
            .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }))
            .is_some_and(|e| {
                matches!(&e.event, Event::RemovesCounters { player: q, counters }
                    if *q == player && stun_counter(counters) == Some(name))
            })
    }

    /// Whether line `i`, loyalty counters put on a card, is the cost of
    /// the loyalty ability the next line has `player` activate of it: one
    /// of its loyalty abilities puts that many.
    fn pays_loyalty(&self, i: usize, player: log::Player, counters: &[log::Counted]) -> bool {
        let Some((name, n)) = loyalty_line(counters) else {
            return false;
        };
        let next = self.entries[i + 1..]
            .iter()
            .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }));
        let activates = next.is_some_and(|e| {
            matches!(&e.event, Event::Activates(a)
                if a.player == player
                    && matches!(&a.card, Object::Card(c) if c.name() == name))
        });
        // The card's text, not a permanent's: a permanent spell of its
        // name resolves first as the next line is followed. A card with
        // loyalty abilities to activate was named as it was cast or put
        // onto the battlefield.
        let Some(Some(text)) = self.named.get(name).filter(|_| activates) else {
            return false;
        };
        Game::loyalty_costs(text).contains(&lower::LoyaltyCost::Put(n))
    }

    /// The loyalty ability line `i` activates of `name` costs what the
    /// line before it, chat aside, shows paid (CR 606.4): "puts two
    /// loyalty counters on" a +2. With no such line, only a cost the log
    /// never prints, a 0 or a −X's (announced as "X is 2"), is the
    /// engine's.
    fn loyalty_paid(
        &self,
        i: usize,
        name: &str,
        activation: &Activation,
        x: Option<u32>,
    ) -> Result<(), Stop> {
        let Some(cost) = self.game.as_ref().expect("set up").loyalty_cost(activation) else {
            return Ok(());
        };
        let shown = (0..i)
            .rev()
            .map(|j| &self.entries[j].event)
            .find(|e| !matches!(e, Event::Chat { .. } | Event::Watching { .. }))
            .and_then(|e| match e {
                Event::PutsCounters { counters, .. } => loyalty_line(counters)
                    .filter(|(on, _)| *on == name)
                    .map(|(_, n)| lower::LoyaltyCost::Put(n)),
                Event::RemovesCounters { counters, .. } => loyalty_line(counters)
                    .filter(|(on, _)| *on == name)
                    .map(|(_, n)| lower::LoyaltyCost::Remove(n)),
                _ => None,
            });
        let agrees = match (shown, cost) {
            (Some(shown), cost) if shown == cost => true,
            (Some(lower::LoyaltyCost::Remove(n)), lower::LoyaltyCost::RemoveX) => x == Some(n),
            (None, lower::LoyaltyCost::Put(0) | lower::LoyaltyCost::RemoveX) => true,
            _ => false,
        };
        if agrees {
            return Ok(());
        }
        Err(Stop::Diverged(Divergence::NeverOffered {
            what: format!("activate {name} for the loyalty cost the log shows paid"),
        }))
    }

    /// Whether the line after `i`, chat aside, activates an ability of
    /// the card called `name`.
    fn activates_next(&self, i: usize, name: &str) -> bool {
        self.entries[i + 1..]
            .iter()
            .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }))
            .is_some_and(|e| {
                matches!(&e.event, Event::Activates(a)
                    if matches!(&a.card, Object::Card(c) if c.name() == name))
            })
    }

    /// Whether the next line (chat aside) casts `name` by exiling a card:
    /// Blazing Shoal's "by exiling a red card with mana value X from your
    /// hand", or Pyrokinesis's line that says nothing of how, after "exiles
    /// [Ball Lightning] with with [Pyrokinesis]'s ability.", or Flash of
    /// Insight's flashback, "Exile X blue cards from your graveyard", cast
    /// "from the graveyard" after "exiles [Opt], [Gush], … with with [Flash
    /// of Insight]'s ability.".
    /// Coffin Purge's line exiling as it resolves, before its flashback
    /// "from the graveyard" for {B} alone, is no cost of that cast.
    fn casts_next(&mut self, i: usize, name: &str) -> bool {
        let from_graveyard_exiles = match self.text(name) {
            Ok(t) => Game::graveyard_cast_exiles(&t),
            // An unknown card's line is followed as itself, and stops
            // there by name if nothing explains it.
            Err(_) => false,
        };
        self.entries[i + 1..]
            .iter()
            .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }))
            .is_some_and(|e| {
                matches!(&e.event, Event::Casts(cast)
                    if cast.via.as_deref().is_none_or(|v| {
                        v.starts_with("by exiling ")
                            || v == ESCAPED
                            || (v == "from the graveyard" && from_graveyard_exiles)
                    })
                        && matches!(&cast.card, Object::Card(c) if c.name() == name))
            })
    }

    /// Whether the line before line `i` (chat aside) exiles cards with
    /// `spell`: the cost of the spell line `i` casts.
    fn exiled_for(&self, i: usize, spell: &str) -> bool {
        (0..i)
            .rev()
            .find(|j| {
                !matches!(
                    self.entries[*j].event,
                    Event::Chat { .. } | Event::Watching { .. }
                )
            })
            .is_some_and(|j| {
                matches!(&self.entries[j].event, Event::Exiles {
                    by: Some(log::ExiledBy::Source(log::Source::Card(s))),
                    ..
                } if s.name() == spell)
            })
    }

    /// A spell on the stack that the line before line `i` exiles from a
    /// graveyard to pay for `source`'s ability resolves first: Shock, then
    /// Grim Lavamancer exiling it, while what Shock answered (Rishadan
    /// Port's ability) may still wait beneath.
    fn resolve_what_its_cost_exiles(&mut self, i: usize, source: &str) -> Followed {
        let before = (0..i).rev().find(|j| {
            !matches!(
                self.entries[*j].event,
                Event::Chat { .. } | Event::Watching { .. }
            )
        });
        let Some(Event::Exiles {
            cards,
            by: Some(log::ExiledBy::Source(log::Source::Card(s))),
            ..
        }) = before.map(|j| &self.entries[j].event)
        else {
            return Ok(());
        };
        if s.name() != source {
            return Ok(());
        }
        let names: Vec<String> = cards.iter().map(|c| c.name().to_string()).collect();
        let turn = self.game().turn();
        loop {
            let game = self.game();
            let waiting = game.stack().iter().any(|o| {
                matches!(o, StackObject::Spell { card, .. }
                    if game.card(*card).is_some_and(|t| names.iter().any(|n| t.is_called(n))))
            });
            if !waiting || game.turn() != turn {
                return Ok(());
            }
            self.pass()?;
        }
    }

    /// Suspend `name` from `p`'s hand (CR 702.62a, 116.2f): offered when
    /// it could be cast, within this turn, its cost paid as a spell's.
    fn suspend(&mut self, i: usize, p: PlayerId, name: &str, n: u32) -> Result<String, Stop> {
        let turn = self.game().turn();
        let Some(card) = self.in_hand(p, name)? else {
            return Err(Stop::Diverged(Divergence::NotInHand {
                card: name.to_string(),
            }));
        };
        if let Some(r) = self.game().refusal(card) {
            return Err(Stop::Refused {
                card: name.to_string(),
                node: r.node,
                why: r.why,
            });
        }
        loop {
            let game = self.game();
            if game.turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("suspend {name}"),
                }));
            }
            if let Decision::Priority { player, actions } = game.decision() {
                if player == p && actions.contains(&Action::Suspend(card)) {
                    break;
                }
            }
            self.pass()?;
        }
        self.act(Answer::Act(Action::Suspend(card)))?;
        let paid = self.aim_and_pay(i, &[], name)?;
        match self.game().suspended().get(&card) {
            Some(k) if *k == n => Ok(format!(
                "suspended {name} with {n} time counter{} (CR 702.62a), {paid}",
                if n == 1 { "" } else { "s" }
            )),
            _ => Err(Stop::Unfollowed {
                event: "Exiles with as many time counters as suspend doesn't put".into(),
                card: Some(name.to_string()),
            }),
        }
    }

    /// Put `p`'s companion `name` into their hand (CR 116.2g): offered in
    /// their main phase with the stack empty, within this turn, {3} paid
    /// as a spell's cost is.
    fn companion(&mut self, i: usize, p: PlayerId, name: &str) -> Result<String, Stop> {
        let text = self.text(name)?;
        let named = |game: &Game| {
            game.player(p)
                .companion()
                .filter(|c| game.card(*c).is_some_and(|t| t.name == text.name))
        };
        let Some(card) = named(self.game()) else {
            // Not a companion: the ability of some other card in no zone
            // the engine activates from. Or one already put into the
            // hand, which the action does once a game.
            return Err(if game::is_companion(&text) {
                Stop::Diverged(Divergence::NeverOffered {
                    what: format!("put the companion {name} into a hand"),
                })
            } else {
                Stop::Unfollowed {
                    event: "Activates of a card not on the battlefield".into(),
                    card: Some(name.to_string()),
                }
            });
        };
        let turn = self.game().turn();
        loop {
            let game = self.game();
            if game.turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("put the companion {name} into a hand"),
                }));
            }
            if let Decision::Priority { player, actions } = game.decision() {
                if player == p && actions.contains(&Action::Companion(card)) {
                    break;
                }
            }
            self.pass()?;
        }
        self.act(Answer::Act(Action::Companion(card)))?;
        let paid = self.aim_and_pay(i, &[], name)?;
        Ok(format!(
            "put the companion {name} into their hand for {{3}} (CR 116.2g), {paid}"
        ))
    }

    /// Whether an activation's line is embalm's or eternalize's, of a card
    /// whose ability the engine offers.
    fn copies_from_graveyard(&mut self, a: &log::Activation) -> bool {
        let Object::Card(card) = &a.card else {
            return false;
        };
        let said = a.ability.trim_start().to_lowercase();
        (said.starts_with("embalm ") || said.starts_with("eternalize "))
            && self
                .text(card.name())
                .is_ok_and(|t| Game::copies_from_graveyard(&t))
    }

    /// Embalm or eternalize `name` from `p`'s graveyard (CR 702.128a,
    /// 702.129a): offered in their main phase with the stack empty, within
    /// this turn, its cost paid as an ability's.
    fn copy_from_graveyard(&mut self, i: usize, p: PlayerId, name: &str) -> Result<String, Stop> {
        let text = self.text(name)?;
        let game = self.game();
        let named = game
            .player(p)
            .graveyard()
            .iter()
            .copied()
            .find(|c| game.card(*c).is_some_and(|t| t.name == text.name));
        let Some(card) = named else {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("{name}'s ability from a graveyard"),
            }));
        };
        let turn = self.game().turn();
        loop {
            let game = self.game();
            if game.turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("{name}'s ability from a graveyard"),
                }));
            }
            if let Decision::Priority { player, actions } = game.decision() {
                if player == p && actions.contains(&Action::CopyFromGraveyard(card)) {
                    break;
                }
            }
            self.pass()?;
        }
        self.act(Answer::Act(Action::CopyFromGraveyard(card)))?;
        let paid = self.aim_and_pay(i, &[], name)?;
        Ok(format!(
            "exiled {name} from the graveyard for its token copy (CR 702.128a, 702.129a), {paid}"
        ))
    }

    /// Whether an activation's line is of a card whose only activated
    /// ability the engine offers functions in its owner's graveyard (CR
    /// 113.6m), and prints that ability's words: "( Return this card from
    /// your graveyard to your hand.)" of Eternal Dragon's "{3}{W}{W}:
    /// Return this card from your graveyard to your hand. Activate only
    /// during your upkeep.", cut short with "..." or not.
    fn activates_from_graveyard(&mut self, a: &log::Activation) -> bool {
        let Object::Card(card) = &a.card else {
            return false;
        };
        let Ok(text) = self.text(card.name()) else {
            return false;
        };
        if !Game::activates_only_from_graveyard(&text) {
            return false;
        }
        let said = a.ability.trim().trim_end_matches("...").to_lowercase();
        !said.is_empty()
            && text.rules_text().lines().any(|line| {
                let effect = line.split_once(": ").map_or(line, |(_, e)| e);
                effect.to_lowercase().contains(&said)
                    && line.to_lowercase().contains("from your graveyard")
            })
    }

    /// Activate `name`'s ability from `p`'s graveyard (CR 113.6m, 602.2):
    /// offered at its timing, within this turn, its cost paid as an
    /// ability's, at the targets the line names. Two cards of the name
    /// there are alike to every later line, both public in the same zone,
    /// so the first is taken.
    fn activate_from_graveyard(
        &mut self,
        i: usize,
        p: PlayerId,
        name: &str,
        targets: &[log::Aim],
    ) -> Result<String, Stop> {
        let text = self.text(name)?;
        let game = self.game();
        let named = game
            .player(p)
            .graveyard()
            .iter()
            .copied()
            .find(|c| game.card(*c).is_some_and(|t| t.name == text.name));
        let never = || {
            Stop::Diverged(Divergence::NeverOffered {
                what: format!("{name}'s ability from a graveyard"),
            })
        };
        let Some(card) = named else {
            return Err(never());
        };
        let turn = self.game().turn();
        let action = loop {
            let game = self.game();
            // Past its owner's upkeep, an upkeep-only ability is never
            // offered again this turn: going on would only play the turn
            // out to some other line's divergence.
            let upkeep_over = game.graveyard_abilities_upkeep_only(card)
                && !(game.active() == p && game.step_now() == Step::Upkeep);
            if game.turn() != turn || upkeep_over {
                return Err(never());
            }
            if let Decision::Priority { player, actions } = game.decision() {
                let offered = actions
                    .iter()
                    .find(|a| matches!(a, Action::ActivateFromGraveyard(c, _) if *c == card));
                if let (true, Some(a)) = (player == p, offered) {
                    break *a;
                }
            }
            self.pass()?;
        };
        self.act(Answer::Act(action))?;
        let paid = self.aim_and_pay(i, targets, name)?;
        Ok(format!(
            "activated {name}'s ability from the graveyard (CR 113.6m), {paid}"
        ))
    }

    /// Plot `name` from `p`'s hand (CR 702.170a, 116.2k): offered in their
    /// main phase with the stack empty, within this turn, its cost paid as
    /// a spell's.
    fn plot(&mut self, i: usize, p: PlayerId, name: &str) -> Result<String, Stop> {
        let turn = self.game().turn();
        // The log prints the same words for a spell or an exiled card an
        // effect makes plotted (CR 702.170c), which isn't in any hand: with
        // one of that name on the stack or in exile and not yet plotted,
        // the line isn't taken for the special action on a hidden card.
        let game = self.game();
        let named = |c: &CardId| game.card(*c).is_some_and(|t| t.name == name);
        let plotted: Vec<CardId> = game.plotted().map(|(c, _)| c).collect();
        let elsewhere = game
            .exile()
            .iter()
            .filter(|c| !plotted.contains(c))
            .any(named)
            || game.stack().iter().any(|o| match o {
                StackObject::Spell { card, .. } => named(card),
                _ => false,
            });
        if elsewhere {
            return Err(Stop::Unfollowed {
                event: "Plotted a card that may be an effect's, not from a hand".into(),
                card: Some(name.to_string()),
            });
        }
        let Some(card) = self.in_hand(p, name)? else {
            return Err(Stop::Diverged(Divergence::NotInHand {
                card: name.to_string(),
            }));
        };
        if let Some(r) = self.game().refusal(card) {
            return Err(Stop::Refused {
                card: name.to_string(),
                node: r.node,
                why: r.why,
            });
        }
        loop {
            let game = self.game();
            if game.turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("plot {name}"),
                }));
            }
            if let Decision::Priority { player, actions } = game.decision() {
                if player == p && actions.contains(&Action::Plot(card)) {
                    break;
                }
            }
            self.pass()?;
        }
        self.act(Answer::Act(Action::Plot(card)))?;
        let paid = self.aim_and_pay(i, &[], name)?;
        if !self.game().plotted().any(|(c, _)| c == card) {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("plot {name}"),
            }));
        }
        Ok(format!("plotted {name} (CR 702.170a), {paid}"))
    }

    /// The cards of that name whose warp's delayed trigger is on the
    /// stack (CR 702.185a).
    fn warp_exiling(&self, name: &str) -> Vec<CardId> {
        let Some(game) = self.game.as_ref() else {
            return Vec::new();
        };
        game.warp_exiling()
            .filter(|c| game.card(*c).is_some_and(|t| t.name == name))
            .collect()
    }

    /// Whether the engine holds a card named `name` of `player`'s
    /// plotted in exile (CR 702.170a).
    fn plotted_of(&self, player: log::Player, name: &str) -> bool {
        let Some(game) = self.game.as_ref() else {
            return false;
        };
        let p = self.seat(player);
        game.plotted()
            .any(|(c, _)| game.owner(c) == p && game.card(c).is_some_and(|t| t.name == name))
    }

    /// Whether a counters line's are time counters on a card of
    /// `player`'s the engine has exiled by suspend (CR 702.62a).
    fn time_counters(&self, player: log::Player, counters: &[log::Counted]) -> bool {
        let [c] = counters else { return false };
        let log::Target::Object(Object::Card(card)) = &c.on else {
            return false;
        };
        let Some(game) = self.game.as_ref() else {
            return false;
        };
        let p = self.seat(player);
        c.kind == "time"
            && game.exile().iter().any(|x| {
                game.owner(*x) == p
                    && game.has_suspend(*x)
                    && game.card(*x).is_some_and(|t| t.name == card.name())
            })
    }

    /// The time counter suspend's upkeep trigger removes from `p`'s card,
    /// that trigger resolving first (CR 702.62a).
    fn remove_time_counter(
        &mut self,
        p: PlayerId,
        counters: &[log::Counted],
    ) -> Result<String, Stop> {
        let [c] = counters else {
            unreachable!("one counted")
        };
        let log::Target::Object(Object::Card(card)) = &c.on else {
            unreachable!("a card")
        };
        let name = card.name().to_string();
        let count = |game: &Game| -> u32 {
            game.suspended()
                .iter()
                .filter(|(x, _)| {
                    game.owner(**x) == p && game.card(**x).is_some_and(|t| t.name == name)
                })
                .map(|(_, k)| *k)
                .sum()
        };
        let before = count(self.game());
        if before == 0 {
            return Err(Stop::Unfollowed {
                event: "RemovesCounters from a card not suspended".into(),
                card: Some(name),
            });
        }
        let turn = self.game().turn();
        while count(self.game()) + c.count > before {
            if self.game().turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("remove a time counter from {name}"),
                }));
            }
            self.pass()?;
        }
        Ok(format!("a time counter removed from {name} (CR 702.62a)"))
    }

    /// Whether a line casts a card "without paying its mana cost with
    /// [X]", X the spell on top of the stack, whose instruction casts it
    /// as it resolves (CR 608.2g), not a permission used with priority
    /// (Omniscience).
    fn cast_by_resolving(&self, cast: &log::Cast) -> bool {
        let Some(by) = cast
            .via
            .as_deref()
            .and_then(|v| v.strip_prefix("without paying its mana cost with "))
        else {
            return false;
        };
        let game = self.game.as_ref().expect("set up");
        match game.stack().back() {
            Some(StackObject::Spell {
                card, controller, ..
            }) => *controller == self.seat(cast.player) && game.face_name(*card) == Some(by),
            _ => false,
        }
    }

    /// The card the next cast line, from the one being followed to the
    /// end of the turn, casts "without paying its mana cost with
    /// [source]", `p`'s, from their hand, a hidden card named as it; none
    /// when the next cast is another, the log printing every cast (CR
    /// 608.2g), so a later spell of the name's line isn't taken.
    fn cast_from_hand(&mut self, p: PlayerId, source: CardId) -> Followed {
        let by = self.name_of(source);
        let via = format!("without paying its mana cost with {by}");
        let next = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Casts(c) if !self.consumed.contains(&k) => Some((k, c)),
                _ => None,
            });
        let cast = next.and_then(|(k, c)| match &c.card {
            Object::Card(x)
                if self.seat(c.player) == p && c.via.as_deref() == Some(via.as_str()) =>
            {
                Some((k, x.name().to_string(), c.targets.clone()))
            }
            _ => None,
        });
        let Some((k, name, targets)) = cast else {
            self.act(Answer::Pick(None))?;
            let at = self.at;
            self.did(
                at,
                format!("cast nothing from the hand with {by}, which no line casts"),
            );
            return Ok(());
        };
        self.consumed.insert(k);
        // CR 712.8b, 716.3a: the face cast is the one evaluated, and the
        // instruction is offered only the front.
        if self.text(&name)?.side_named(&name) == Side::Back {
            return Err(Stop::Unfollowed {
                event: "Casts a back face with a resolving instruction".into(),
                card: Some(name),
            });
        }
        let Some(c) = self.in_hand(p, &name)? else {
            return Err(Stop::Diverged(Divergence::NotInHand { card: name }));
        };
        let Decision::CastFromHand { legal, .. } = self.game().decision() else {
            unreachable!("waiting on a cast from a hand")
        };
        if !legal.contains(&c) {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("casting {name} with {by}"),
            }));
        }
        self.act(Answer::Pick(Some(c)))?;
        // A mode, a gift, kicker or buyback the line would say: not read
        // here yet, so stopped by name.
        if matches!(
            self.game().decision(),
            Decision::Mode { .. }
                | Decision::Gift { .. }
                | Decision::Kicker { .. }
                | Decision::Teamwork { .. }
                | Decision::Harmonize { .. }
                | Decision::PayOptional { .. }
                | Decision::Buyback { .. }
                | Decision::Instead { .. }
        ) {
            return Err(Stop::Unfollowed {
                event: "Casts with a resolving instruction a spell with a mode or an optional cost"
                    .into(),
                card: Some(name),
            });
        }
        let paid = self.aim_and_pay(k, &targets, &name)?;
        self.did(
            k,
            format!("cast {name} from the hand with {by} as it resolved (CR 608.2g), {paid}"),
        );
        Ok(())
    }

    /// Whether a line saying nothing of how it casts names a card of its
    /// player's madness exiled, its trigger yet to resolve (CR 702.35a).
    fn cast_by_madness(&self, cast: &log::Cast) -> bool {
        let Object::Card(card) = &cast.card else {
            return false;
        };
        let game = self.game.as_ref().expect("set up");
        let p = self.seat(cast.player);
        cast.via.is_none()
            && game
                .madness_exiled()
                .any(|x| game.owner(x) == p && game.card(x).is_some_and(|t| t.name == card.name()))
    }

    /// Whether a line casts a card by suspend: it says so, or names a
    /// card of its player's the engine holds exiled by suspend and none in
    /// their hand.
    fn cast_suspended_later(&self, cast: &log::Cast) -> bool {
        let Object::Card(card) = &cast.card else {
            return false;
        };
        if cast
            .via
            .as_deref()
            .is_some_and(|v| v.contains("with suspend"))
        {
            return true;
        }
        if cast.via.is_some() {
            return false;
        }
        let game = self.game.as_ref().expect("set up");
        let p = self.seat(cast.player);
        // Exiled by suspend and its counters all gone, or its trigger
        // still to come.
        let waiting = game.exile().iter().any(|x| {
            game.owner(*x) == p
                && game.card(*x).is_some_and(|t| t.name == card.name())
                && game.has_suspend(*x)
        });
        let in_hand = game
            .player(p)
            .hand()
            .iter()
            .any(|x| game.card(*x).is_some_and(|t| t.name == card.name()));
        waiting && !in_hand
    }

    /// The cards an activated ability's cost takes (CR 602.2b, 601.2h):
    /// those the line before line `i`, which activates it, names, "discards
    /// [Anger]." or "exiles [Bloodstained Mire] and [Shock] with [Grim
    /// Lavamancer]'s ability.", a hidden card in hand named as one; the
    /// first legal ones with no such line, which a hidden hand can't give.
    fn pay_cards(&mut self, i: usize) -> Followed {
        let Decision::PayCards {
            player,
            source,
            how,
            count,
            legal,
            ..
        } = self.game().decision()
        else {
            unreachable!("paying cards")
        };
        // A spell's cost, not an ability's: the cards it exiles may be
        // read later, so only the log's naming will do.
        let for_spell = self
            .game()
            .stack()
            .iter()
            .any(|o| matches!(o, StackObject::Spell { card, .. } if *card == source));
        let source = self.name_of(source);
        let q = self.player_of(player);
        let before = (0..i).rev().find(|j| {
            !matches!(
                self.entries[*j].event,
                Event::Chat { .. } | Event::Watching { .. }
            )
        });
        // A discard of several cards prints a line for each (Forbid's
        // buyback), the last `count` of a run of them read as its cost.
        let discarded = || {
            let mut names = Vec::new();
            for e in self.entries[..i].iter().rev() {
                match &e.event {
                    Event::Chat { .. } | Event::Watching { .. } => {}
                    Event::Discards { player: p, cards } if Some(*p) == q => {
                        for c in cards.iter().rev() {
                            match c {
                                Object::Card(c) => names.push(c.name().to_string()),
                                _ => return None,
                            }
                        }
                    }
                    _ => break,
                }
                if names.len() >= count as usize {
                    break;
                }
            }
            names.reverse();
            (!names.is_empty()).then_some(names)
        };
        let named: Option<Vec<String>> = before.and_then(|j| match (&self.entries[j].event, how) {
            (Event::Discards { .. }, PaidWith::Discard) => discarded(),
            // Whoever the line names (`Exiles` in `follow`).
            (
                Event::Exiles {
                    cards,
                    by: Some(log::ExiledBy::Source(log::Source::Card(s))),
                    ..
                },
                PaidWith::ExileFromGraveyard,
            ) if s.name() == source => Some(cards.iter().map(|c| c.name().to_string()).collect()),
            // "P1 exiles [Volcanic Salvo] with with [Blazing Shoal]." before
            // the line casting it.
            (
                Event::Exiles {
                    cards,
                    by: Some(log::ExiledBy::Source(log::Source::Card(s))),
                    ..
                },
                PaidWith::ExileFromHand,
            ) if s.name() == source => Some(cards.iter().map(|c| c.name().to_string()).collect()),
            _ => None,
        });
        let chosen = match named {
            Some(names) => {
                let mut chosen = Vec::new();
                for n in &names {
                    let c = match how {
                        PaidWith::Discard | PaidWith::ExileFromHand => {
                            let text = self.text(n)?;
                            let game = self.game();
                            let hand = game.player(player).hand().clone();
                            let c = hand
                                .iter()
                                .find(|c| {
                                    !chosen.contains(*c)
                                        && game.card(**c).is_some_and(|t| t.name == text.name)
                                })
                                .or_else(|| hand.iter().find(|c| game.card(**c).is_none()))
                                .copied();
                            if let Some(c) = c {
                                if game.card(c).is_none() {
                                    name_hidden(game, c, text)?;
                                }
                            }
                            c
                        }
                        PaidWith::ExileFromGraveyard => {
                            let game = self.game();
                            let graveyard = game.player(player).graveyard().clone();
                            match graveyard.iter().find(|c| {
                                !chosen.contains(*c)
                                    && game.card(**c).is_some_and(|t| t.is_called(n))
                            }) {
                                Some(c) => Some(*c),
                                // Not one named there: one no one named,
                                // which the log names now.
                                None => match graveyard
                                    .iter()
                                    .find(|c| !chosen.contains(*c) && game.card(**c).is_none())
                                {
                                    Some(c) => {
                                        let text = self.text(n)?;
                                        name_hidden(self.game(), *c, text)?;
                                        Some(*c)
                                    }
                                    None => None,
                                },
                            }
                        }
                    };
                    let Some(c) = c else {
                        let card = n.clone();
                        return Err(Stop::Diverged(match how {
                            PaidWith::Discard | PaidWith::ExileFromHand => {
                                Divergence::NotInHand { card }
                            }
                            PaidWith::ExileFromGraveyard => Divergence::NotInGraveyard { card },
                        }));
                    };
                    chosen.push(c);
                }
                chosen
            }
            // A card a spell's cost exiles from the hand sets its X, and
            // one exiled from a graveyard is one no longer there, so only
            // the log's naming will do; none is always so.
            None if count == 0 => Vec::new(),
            None if legal.len() >= count as usize
                && how != PaidWith::ExileFromHand
                && !(for_spell && how == PaidWith::ExileFromGraveyard) =>
            {
                legal[..count as usize].to_vec()
            }
            None => {
                return Err(Stop::Unfollowed {
                    event: "a cost's cards the log never names".into(),
                    card: Some(source),
                })
            }
        };
        self.act(Answer::Choose(chosen))
    }

    /// The hand an activation's "Discard your hand" discards (Bomat
    /// Courier's), which the lines before line `i` name a card each: each
    /// a card of `p`'s hand, of its name or hidden and named now. A hand
    /// holding more than the lines name is one the log shows otherwise.
    fn name_discarded_hand(&mut self, i: usize, p: PlayerId) -> Followed {
        let q = self.player_of(p);
        let mut names = Vec::new();
        for e in self.entries[..i].iter().rev() {
            match &e.event {
                Event::Chat { .. } | Event::Watching { .. } => {}
                // A line a card each, as the lines before an activation
                // are read as its cost (`follow`'s `Discards`).
                Event::Discards { player, cards } if Some(*player) == q => match cards.as_slice() {
                    [Object::Card(c)] => names.push(c.name().to_string()),
                    _ => break,
                },
                _ => break,
            }
        }
        names.reverse();
        let mut chosen: Vec<CardId> = Vec::new();
        for name in &names {
            let text = self.text(name)?;
            let game = self.game();
            let hand = game.player(p).hand().clone();
            let free = |c: &&CardId| !chosen.contains(*c);
            let c = hand
                .iter()
                .filter(free)
                .find(|c| game.card(**c).is_some_and(|t| t.name == text.name))
                .or_else(|| hand.iter().filter(free).find(|c| game.card(**c).is_none()))
                .copied();
            let Some(c) = c else {
                return Err(Stop::Diverged(Divergence::NotInHand { card: name.clone() }));
            };
            if game.card(c).is_none() {
                name_hidden(game, c, text)?;
            }
            chosen.push(c);
        }
        let engine = self.game().player(p).hand().len();
        if engine != names.len() {
            return Err(Stop::Diverged(Divergence::Discards {
                log: names.len(),
                engine,
            }));
        }
        Ok(())
    }

    /// A spell whose cost sacrifices permanents the player has no more of
    /// than it takes, Fireblast's two Mountains: those untapped are tapped
    /// for mana first, the mana floating (CR 601.2g–h), which a later line
    /// may spend (Grim Lavamancer's {R}, activated in response too). The
    /// log never shows a mana ability, and a land sacrificed untapped would
    /// have made nothing. A land whose tapping triggers is left alone.
    fn tap_what_is_sacrificed(&mut self) -> Followed {
        let Decision::Pay { player, spell, .. } = self.game().decision() else {
            return Ok(());
        };
        let Some((count, legal)) = self.game().sacrificed_for(player, spell) else {
            return Ok(());
        };
        if legal.len() != count as usize {
            return Ok(());
        }
        for o in legal {
            let Decision::Pay { actions, .. } = self.game().decision() else {
                return Ok(());
            };
            let game = self.game();
            if game.permanents()[&o].tapped || game.triggers_on_tapping(o) {
                continue;
            }
            let tap = actions.iter().find(|a| {
                matches!(a, Payment::Mana(m)
                    if m.source == o && m.pays.is_empty() && m.sacrifices.is_none() && m.taps.is_empty())
            });
            if let Some(tap) = tap.copied() {
                self.act(Answer::Pay(tap))?;
            }
        }
        Ok(())
    }

    /// The "returns [Island] and [Island] to its owner's hand with
    /// [Gush]'s ability" line beside line `i`, which casts `spell`: the
    /// log prints the cost's line before the cast, or after it.
    fn returned_for(&self, i: usize, player: log::Player, spell: &str) -> Option<usize> {
        let quiet = |e: &Entry| matches!(e.event, Event::Chat { .. } | Event::Watching { .. });
        let is_it = |j: usize| {
            matches!(&self.entries[j].event, Event::ReturnsToHand {
                player: q,
                with: log::Source::Card(c),
                ..
            } if *q == player && c.name() == spell)
        };
        // An instruction's return, followed as its line is (Wayward
        // Guide-Beast's), is named by that line.
        if is_it(i) {
            return Some(i);
        }
        let before = (0..i).rev().find(|j| !quiet(&self.entries[*j]));
        let after = (i + 1..self.entries.len()).find(|j| !quiet(&self.entries[*j]));
        before.filter(|j| is_it(*j)).or(after.filter(|j| is_it(*j)))
    }

    /// Permanents returned to hand to pay for a spell (CR 601.2h): those
    /// the log's "returns [Island] and [Island] to its owner's hand" line
    /// next names, the tapped first of permanents of one name, since a
    /// land tapped for mana pays twice that way, and the first legal ones
    /// with no such line.
    fn return_to_hand(&mut self) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let Decision::ReturnToHand {
            player,
            count,
            mut legal,
            ..
        } = game.decision()
        else {
            unreachable!("waiting on a return to hand")
        };
        let spell = match game.decision() {
            Decision::ReturnToHand { spell, .. } => game.card(spell).map(|t| t.name.clone()),
            _ => None,
        };
        let named: Vec<String> = spell
            .and_then(|n| {
                let q = self.player_of(player)?;
                self.returned_for(self.at, q, &n)
            })
            .map(|j| match &self.entries[j].event {
                Event::ReturnsToHand { cards, .. } => {
                    cards.iter().map(|c| c.name().to_string()).collect()
                }
                _ => Vec::new(),
            })
            .unwrap_or_default();
        let name = |o: &ObjectId| {
            game.card(game.permanents()[o].card)
                .map(|t| t.name.clone())
                .unwrap_or_default()
        };
        legal.sort_by_key(|o| !game.permanents()[o].tapped);
        let mut chosen = Vec::new();
        for n in &named {
            match legal
                .iter()
                .position(|o| !chosen.contains(o) && name(o) == *n)
            {
                Some(k) => chosen.push(legal[k]),
                // The log returns a permanent the engine can't: another
                // in its place would be a guess.
                None => {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: format!("returning {n} to its owner's hand"),
                    }))
                }
            }
        }
        // One no line names (sneak's unblocked attacker): the first,
        // and each other gone back to if a later line can't be followed.
        if count == 1 && chosen.is_empty() && legal.len() > 1 {
            let others: Vec<Retry> = legal[1..]
                .iter()
                .map(|o| {
                    Retry::Answer(
                        Answer::ReturnToHand(vec![*o]),
                        format!("returned {} instead", name(o)),
                    )
                })
                .collect();
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others,
                knew: self.knew(),
                back: Back::Any,
            });
        }
        for o in &legal {
            if chosen.len() >= count as usize {
                break;
            }
            if !chosen.contains(o) {
                chosen.push(*o);
            }
        }
        chosen.truncate(count as usize);
        self.act(Answer::ReturnToHand(chosen))
    }

    /// Permanents sacrificed to pay for a spell (CR 601.2h), which the log
    /// never names: first a creature whose dies trigger the lines right
    /// after show, then one no later line of the game names, then the
    /// rest, and another choice gone back to if any later line can't be
    /// followed.
    fn sacrifice(&mut self) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let d = game.decision();
        let Decision::Sacrifice {
            why, count, legal, ..
        } = &d
        else {
            unreachable!("waiting on a sacrifice")
        };
        let at = self.at;
        match why {
            Sacrificing::Cost => self.sacrifice_unprinted(at + 1, "to pay (CR 701.21a)"),
            // One its line prints is that line's, reached there.
            Sacrificing::EachPlayer if !self.each_sacrifice_unprinted(&d) => {
                Err(Stop::Diverged(Divergence::Unlogged {
                    what: "a sacrifice reached before the line that prints it".into(),
                }))
            }
            // Of more than one, `sacrifice_unprinted` tries one set alone.
            Sacrificing::EachPlayer if *count > 1 && legal.len() > *count as usize => {
                Err(Stop::Unfollowed {
                    event: "a sacrifice of several permanents no line prints".into(),
                    card: None,
                })
            }
            // The line being followed is followed again for each other
            // choice.
            Sacrificing::EachPlayer => {
                self.sacrifice_unprinted(at, "as each player sacrificing did (CR 101.4)")
            }
            // An instruction's sacrifice the log prints line by line
            // (`sacrificed`); one reached anywhere else is one it doesn't
            // show.
            Sacrificing::Instruction => Err(Stop::Diverged(Divergence::Unlogged {
                what: "a sacrifice".into(),
            })),
        }
    }

    /// A sacrifice the log doesn't print, whose permanents are chosen by
    /// what the lines after it show: one a trigger of dies first, then
    /// one no later line names as a permanent, then the one a later line
    /// names last. Each other choice of one is a way back, resumed at line
    /// `resume`.
    fn sacrifice_unprinted(&mut self, resume: usize, why: &str) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let Decision::Sacrifice {
            player,
            count,
            legal,
            ..
        } = game.decision()
        else {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("a sacrifice {why}"),
            }));
        };
        let name = |o: &ObjectId| {
            game.card(game.permanents()[o].card)
                .map(|t| t.name.clone())
                .unwrap_or_default()
        };
        let dying: Vec<String> = self.entries[self.at + 1..]
            .iter()
            .take_while(|e| {
                matches!(
                    e.event,
                    Event::Trigger(_) | Event::Chat { .. } | Event::Watching { .. }
                )
            })
            .filter_map(|e| match &e.event {
                Event::Trigger(t) if self.seat(t.player) == player => {
                    source_name(t).map(str::to_string)
                }
                _ => None,
            })
            .collect();
        // The first later line naming each card as a permanent: a land
        // played or a spell cast is another card of the name.
        let mut later: BTreeMap<String, usize> = BTreeMap::new();
        for (k, e) in self.entries[self.at + 1..].iter().enumerate() {
            for c in e.event.permanents_named() {
                later.entry(c.name().to_string()).or_insert(k);
            }
        }
        // Of those named later, the one named last first: Dust Bowl's land
        // is a Plains before the Mishra's Factory activated three turns on.
        let mut ranked = legal.clone();
        ranked.sort_by_key(|o| {
            let n = name(o);
            if dying.contains(&n) {
                (0, 0)
            } else {
                match later.get(&n) {
                    None => (1, 0),
                    Some(k) => (2, usize::MAX - k),
                }
            }
        });
        // The first `count` of the ranking, then each other choice of one.
        let count = count as usize;
        let mut choices: Vec<Vec<ObjectId>> = vec![ranked.iter().take(count).copied().collect()];
        if count == 1 {
            choices.extend(ranked.iter().skip(1).map(|o| vec![*o]));
        }
        let described: Vec<String> = choices
            .iter()
            .map(|c| c.iter().map(name).collect::<Vec<_>>().join(" and "))
            .collect();
        let others: Vec<Retry> = choices
            .iter()
            .zip(&described)
            .skip(1)
            .map(|(c, d)| {
                Retry::Answer(
                    Answer::Sacrifice(c.clone()),
                    format!("sacrificed {d} instead"),
                )
            })
            .collect();
        if !others.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume,
                others,
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(Answer::Sacrifice(choices[0].clone()))?;
        let at = self.at;
        self.did(at, format!("sacrificed {} {why}", described[0]));
        Ok(())
    }

    /// The permanents a cost taps (CR 601.2h, 602.2b, 701.26a), which
    /// the log never names: first those no later line of this turn names
    /// as a permanent (an attack, a block, an activation), then those
    /// named latest, each other choice kept as a way back resumed at the
    /// next line. A cost of a total power (crew's, CR 702.122a) tries
    /// every set that reaches it, the fewest first, since a player may tap
    /// more than it needs. More ways than `TAP_CHOICES` stop by name rather
    /// than drop any.
    fn tap_for_cost(&mut self) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let Decision::TapForCost {
            need, legal, spell, ..
        } = game.decision()
        else {
            unreachable!("waiting on a tap for a cost")
        };
        // A face-down permanent's card may be one no one has seen: it has
        // no name a later line could give it (CR 708.2a).
        let name = |o: &ObjectId| game.card(game.permanents()[o].card).map(|t| t.name.clone());
        let called = |o: &ObjectId| name(o).unwrap_or_else(|| "a face-down permanent".into());
        let turn = self.entries[self.at].turn;
        let mut later: BTreeMap<String, usize> = BTreeMap::new();
        for (k, e) in self.entries[self.at + 1..]
            .iter()
            .take_while(|e| e.turn == turn)
            .enumerate()
        {
            for c in e.event.permanents_named() {
                later.entry(c.name().to_string()).or_insert(k);
            }
        }
        let mut ranked = legal.clone();
        ranked.sort_by_key(|o| match name(o).and_then(|n| later.get(&n)) {
            None => (0, 0),
            Some(k) => (1, usize::MAX - k),
        });
        let too_many = || Stop::Unfollowed {
            event: "a cost tapping permanents with more ways than the replay tries".into(),
            card: game.card(spell).map(|t| t.name.clone()),
        };
        let choices = match need {
            Tapping::Exactly(count) => {
                let count = count as usize;
                if ways(ranked.len(), count) > TAP_CHOICES {
                    return Err(too_many());
                }
                combinations(&ranked, count)
            }
            Tapping::TotalPower(n) => {
                // Every subset is looked at, so a board past this many is
                // stopped before it is counted.
                if ranked.len() > TOTAL_POWER_TAPPABLE {
                    return Err(too_many());
                }
                let chars = game.characteristics();
                // A creature with no power read may be in the set: the
                // engine refuses it by name as it is tapped. A power below
                // 0 is summed as it is (CR 107.1b).
                let reaches = |set: &[ObjectId]| {
                    let mut total = 0i64;
                    for o in set {
                        match chars.get(o).and_then(|c| c.pt) {
                            Some(pt) => total += i64::from(pt.power),
                            None => return true,
                        }
                    }
                    total >= i64::from(n)
                };
                let mut out = Vec::new();
                for k in 1..=ranked.len() {
                    out.extend(combinations(&ranked, k).into_iter().filter(|s| reaches(s)));
                    if out.len() > TAP_CHOICES {
                        return Err(too_many());
                    }
                }
                out
            }
        };
        let described: Vec<String> = choices
            .iter()
            .map(|c| c.iter().map(called).collect::<Vec<_>>().join(" and "))
            .collect();
        let Some(first) = choices.first().cloned() else {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: "a cost tapping permanents".into(),
            }));
        };
        let others: Vec<Retry> = choices
            .iter()
            .zip(&described)
            .skip(1)
            .map(|(c, d)| Retry::Answer(Answer::Tap(c.clone()), format!("tapped {d} instead")))
            .collect();
        if !others.is_empty() {
            let game = self.game().clone();
            let at = self.at;
            self.checkpoints.push(Checkpoint {
                game,
                entry: at,
                trace: self.trace.len(),
                resume: at + 1,
                others,
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(Answer::Tap(first))?;
        let at = self.at;
        self.did(at, format!("tapped {} to pay (CR 701.26a)", described[0]));
        Ok(())
    }

    /// Which attackers `player` exerted as they attacked (CR 508.1g,
    /// 701.43d), which the log never says: only the "when you do" of one
    /// that has it, among the triggers put on the stack after the attack
    /// line (CR 607.2h). So of each name, as many are exerted as those
    /// lines name that card. One with no target for its "when you do"
    /// (Glorybringer with no non-Dragon creature to hit) shows nothing
    /// either way, and is taken as not exerted: the engine then has it
    /// untap when it may not have. No way back is kept: no card the
    /// engine runs yet can show it tapped (a target "tapped creature" is
    /// refused), so none could be tested; a line that needs it untapped
    /// stops the game, as an attack it isn't made to or a block. A trigger
    /// line the exert didn't cause (another of the card's own) leaves the
    /// engine's "when you do" on the stack unshown, and stops the game
    /// there.
    fn exert(&mut self, player: PlayerId, can: Vec<ObjectId>) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let mut shown: BTreeMap<String, usize> = BTreeMap::new();
        for e in self.entries[self.at + 1..].iter().take_while(|e| {
            matches!(
                e.event,
                Event::Trigger(_) | Event::Chat { .. } | Event::Watching { .. }
            )
        }) {
            if let Event::Trigger(t) = &e.event {
                if self.seat(t.player) == player {
                    if let Some(n) = source_name(t) {
                        *shown.entry(n.to_string()).or_default() += 1;
                    }
                }
            }
        }
        let mut exerted = Vec::new();
        let mut names = Vec::new();
        for o in &can {
            let Some(n) = game.card(game.permanents()[o].card).map(|t| t.name.clone()) else {
                return Err(Stop::Unfollowed {
                    event: "an exert of a hidden creature".into(),
                    card: None,
                });
            };
            if let Some(k) = shown.get_mut(&n).filter(|k| **k > 0) {
                *k -= 1;
                exerted.push(*o);
                names.push(n);
            }
        }
        let did = if names.is_empty() {
            "exerted none".to_string()
        } else {
            format!("exerted {} (CR 701.43d)", names.join(" and "))
        };
        self.act(Answer::Exert(exerted))?;
        let at = self.at;
        self.did(at, did);
        Ok(())
    }

    /// "sacrifices [Swamp]." and the lines of the same player's after it,
    /// one a permanent: what an instruction resolving had them sacrifice
    /// (CR 701.21a), as many lines as it asks. Of permanents of one name,
    /// which ones the log can't tell, so each other set of them is a way
    /// back.
    fn sacrificed(
        &mut self,
        i: usize,
        player: log::Player,
        card: &log::Card,
    ) -> Result<Next, Stop> {
        let p = self.seat(player);
        let (count, legal) = match self.until_choice()? {
            Decision::Sacrifice {
                player: q,
                count,
                legal,
                why: Sacrificing::Instruction | Sacrificing::EachPlayer,
                ..
            } if q == p => (count as usize, legal),
            _ => {
                return Err(Stop::Unfollowed {
                    event: short(&self.entries[i].event),
                    card: Some(card.name().to_string()),
                })
            }
        };
        let mut lines: Vec<(usize, log::Card)> = Vec::new();
        for (j, e) in self.entries.iter().enumerate().skip(i) {
            match &e.event {
                Event::Chat { .. } | Event::Watching { .. } => {}
                Event::Sacrifices { player: q, card } if *q == player => {
                    lines.push((j, card.clone()));
                }
                _ => break,
            }
            if lines.len() == count {
                break;
            }
        }
        let names = lines
            .iter()
            .map(|(_, c)| self.called(&Object::Card(c.clone())))
            .collect::<Result<Vec<Called>, Stop>>()?;
        let lines: Vec<usize> = lines.into_iter().map(|(j, _)| j).collect();
        if lines.len() != count {
            return Err(Stop::Diverged(Divergence::Sacrifices {
                log: lines.len(),
                engine: count,
            }));
        }
        // Each name's permanents, and how many of them the lines take.
        let game = self.game();
        let mut wanted: Vec<(Called, usize)> = Vec::new();
        for n in names {
            match wanted.iter_mut().find(|(w, _)| *w == n) {
                Some((_, k)) => *k += 1,
                None => wanted.push((n, 1)),
            }
        }
        let mut per_name: Vec<Vec<Vec<ObjectId>>> = Vec::new();
        for (n, k) in &wanted {
            let of: Vec<ObjectId> = legal
                .iter()
                .filter(|o| is_called(game, o, n))
                .copied()
                .collect();
            if of.len() < *k {
                return Err(Stop::Diverged(Divergence::Sacrificed {
                    card: n.to_string(),
                }));
            }
            per_name.push(combinations(&of, *k));
        }
        let mut choices: Vec<Vec<ObjectId>> = vec![Vec::new()];
        for sets in &per_name {
            choices = choices
                .iter()
                .flat_map(|c| {
                    sets.iter().map(move |s| {
                        let mut c = c.clone();
                        c.extend(s);
                        c
                    })
                })
                .collect();
        }
        let last = *lines.last().expect("count is at least one");
        if choices.len() > 1 {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: i,
                trace: self.trace.len(),
                resume: last + 1,
                others: choices[1..]
                    .iter()
                    .map(|c| {
                        Retry::Answer(
                            Answer::Sacrifice(c.clone()),
                            "sacrificed others of the same names (CR 701.21a)".into(),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(Answer::Sacrifice(choices[0].clone()))?;
        for j in lines {
            self.did(j, "sacrificed to the instruction resolving (CR 701.21a)");
        }
        Ok(Next::Line(last + 1))
    }

    /// The mana an instruction adds, which the log never says: the colour
    /// the player's next spell this turn asks most first, then their
    /// spells this game, the others gone back to if a later spell can't
    /// be paid for.
    fn choose_mana(&mut self, p: PlayerId, mut options: Vec<ManaPool>) -> Followed {
        self.by_colour(p, &mut options, |o| *o);
        if options.len() > 1 {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: options[1..]
                    .iter()
                    .map(|o| Retry::Answer(Answer::Mana(*o), format!("added {o} instead")))
                    .collect(),
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        let first = options[0];
        self.act(Answer::Mana(first))?;
        let at = self.at;
        self.did(at, format!("added {first} (CR 106.3)"));
        Ok(())
    }

    /// The colour chosen (CR 105.4): the one a line this turn says `p`
    /// chose ("alice chooses black."), which few logs print. Otherwise the
    /// likeliest is one of the spells and abilities of `p`'s opponents on
    /// the stack, the top first, which the protection would stop; every
    /// colour stays a way back, since only later lines tell them apart.
    fn choose_color(&mut self, p: PlayerId) -> Followed {
        let letters = [
            ("W", Color::White),
            ("U", Color::Blue),
            ("B", Color::Black),
            ("R", Color::Red),
            ("G", Color::Green),
        ];
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Chooses {
                    player: q,
                    choice: log::Choice::Word(w),
                    by: None,
                } if self.seat(*q) == p && !self.consumed.contains(&k) => letters
                    .iter()
                    .find(|(_, c)| format!("{c:?}").eq_ignore_ascii_case(w))
                    .map(|(_, c)| (k, *c)),
                _ => None,
            });
        if let Some((k, c)) = said {
            self.consumed.insert(k);
            self.act(Answer::Color(c))?;
            let at = self.at;
            self.did(at, format!("chose {c:?}, as the log says (CR 105.4)"));
            return Ok(());
        }
        let threats: Vec<CardId> = self
            .game()
            .stack()
            .iter()
            .rev()
            .filter_map(|o| match *o {
                StackObject::Spell {
                    card, controller, ..
                }
                | StackObject::Trigger {
                    source: card,
                    controller,
                    ..
                }
                | StackObject::Ability {
                    source: card,
                    controller,
                    ..
                } => (controller != p).then_some(card),
                // No card, so no colour to order by.
                StackObject::Speed { .. } => None,
            })
            .collect();
        let mut colors: Vec<Color> = Vec::new();
        for card in threats {
            // Only an order: one whose text is unknown is no colour first.
            let Some(cost) = self.game().card(card).map(|t| t.mana_cost.clone()) else {
                continue;
            };
            for (l, c) in letters {
                if cost.contains(&format!("{l}}}")) && !colors.contains(&c) {
                    colors.push(c);
                }
            }
        }
        for (_, c) in letters {
            if !colors.contains(&c) {
                colors.push(c);
            }
        }
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game,
            entry: self.at,
            trace: self.trace.len(),
            resume: self.at,
            others: colors[1..]
                .iter()
                .map(|c| Retry::Answer(Answer::Color(*c), format!("chose {c:?} instead")))
                .collect(),
            knew: self.knew(),
            back: Back::Any,
        });
        let first = colors[0];
        self.act(Answer::Color(first))?;
        let at = self.at;
        self.did(at, format!("chose {first:?} (CR 105.4)"));
        Ok(())
    }

    /// The new target `p` chose for a spell (CR 115.7a), which no line
    /// prints: an opponent of `p`, then what an opponent controls, then
    /// the rest, each one after the first a way back, so a later line
    /// that only one of them explains decides.
    fn change_target(&mut self, p: PlayerId, mut options: Vec<Target>) -> Followed {
        let game = self.game();
        let chars = game.characteristics();
        let theirs = |t: &Target| match t {
            Target::Player(q) => *q != p,
            Target::Object(o) => chars.get(o).is_some_and(|c| c.controller != p),
            _ => false,
        };
        let players = |t: &Target| matches!(t, Target::Player(_));
        // Only an order: a stable sort keeps the engine's within each.
        options.sort_by_key(|t| (!theirs(t), !players(t)));
        let (first, rest) = options.split_first().expect("a target to change to");
        if !rest.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: rest
                    .iter()
                    .map(|t| {
                        Retry::Answer(
                            Answer::NewTarget(*t),
                            format!("changed the target to {t:?} instead"),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Any,
            });
        }
        let first = *first;
        self.act(Answer::NewTarget(first))?;
        let at = self.at;
        self.did(at, format!("changed the target to {first:?} (CR 115.7a)"));
        Ok(())
    }

    /// The cards collecting evidence exiled (CR 701.59a), which no log
    /// seen names. Every set of the graveyard's cards whose mana values
    /// reach `n` is tried, the least mana value first, the rest each a way
    /// back, so a later line only one explains decides. Cards of one name
    /// are one choice, as the game can't tell them apart, unless one is
    /// the source of a triggered ability on the stack or a target of
    /// something there, which its own card leaving may change. A graveyard holding a card no one
    /// named, which may be among them, stops by name.
    fn collect_evidence(
        &mut self,
        card: CardId,
        n: u32,
        known: Vec<(CardId, u32)>,
        hidden: usize,
    ) -> Followed {
        if hidden > 0 {
            return Err(Stop::Unfollowed {
                event: "evidence collected from a graveyard holding a card no one named".into(),
                card: Some(self.name_of(card)),
            });
        }
        let game = self.game();
        // A card a trigger on the stack is from, or one something there
        // targets, is set apart: which of its name leaves can matter.
        let apart: BTreeSet<CardId> =
            game.stack()
                .iter()
                .flat_map(|o| {
                    let (from, targets) = match o {
                        StackObject::Trigger {
                            source, targets, ..
                        } => (Some(*source), targets),
                        StackObject::Spell { targets, .. }
                        | StackObject::Ability { targets, .. } => (None, targets),
                        StackObject::Speed { .. } => (None, &NO_TARGETS),
                    };
                    from.into_iter()
                        .chain(targets.iter().filter_map(|t| match t {
                            Target::Card(c) => Some(*c),
                            _ => None,
                        }))
                })
                .collect();
        // Each group: its cards and the mana value of each.
        let mut groups: Vec<(Option<String>, u32, Vec<CardId>)> = Vec::new();
        for (c, mv) in known {
            let key = (!apart.contains(&c))
                .then(|| game.card(c).map(|t| t.name.clone()))
                .flatten();
            match groups
                .iter_mut()
                .find(|(k, v, _)| key.is_some() && *k == key && *v == mv)
            {
                Some((_, _, cards)) => cards.push(c),
                None => groups.push((key, mv, vec![c])),
            }
        }
        let ways = groups
            .iter()
            .try_fold(1usize, |w, (_, _, cards)| w.checked_mul(cards.len() + 1))
            .filter(|w| *w <= EVIDENCE_SETS);
        if ways.is_none() {
            return Err(Stop::Unfollowed {
                event: format!(
                    "evidence collected from a graveyard of more than {EVIDENCE_SETS} sets of cards"
                ),
                card: Some(self.name_of(card)),
            });
        }
        // How many of each group, for every way to reach `n`.
        let mut sets: Vec<Vec<usize>> = vec![Vec::new()];
        for (_, _, cards) in &groups {
            sets = sets
                .into_iter()
                .flat_map(|s| {
                    (0..=cards.len()).map(move |k| {
                        let mut s = s.clone();
                        s.push(k);
                        s
                    })
                })
                .collect();
        }
        let total = |s: &[usize]| -> u32 {
            s.iter()
                .zip(&groups)
                .map(|(k, (_, mv, _))| *k as u32 * mv)
                .sum()
        };
        sets.retain(|s| total(s) >= n);
        sets.sort_by_key(|s| (total(s), s.iter().sum::<usize>()));
        let answer = |s: &[usize]| -> Vec<CardId> {
            s.iter()
                .zip(&groups)
                .flat_map(|(k, (_, _, cards))| cards[..*k].iter().copied())
                .collect()
        };
        let Some((first, rest)) = sets.split_first() else {
            unreachable!("the \"may\" is offered only with evidence to collect (CR 701.59b)")
        };
        let name = self.name_of(card);
        if !rest.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: rest
                    .iter()
                    .map(|s| {
                        Retry::Answer(
                            Answer::Choose(answer(s)),
                            format!("collected other evidence for {name}"),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Any,
            });
        }
        let chosen = answer(first);
        let names: Vec<String> = chosen.iter().map(|c| self.name_of(*c)).collect();
        self.act(Answer::Choose(chosen))?;
        let at = self.at;
        self.did(
            at,
            format!(
                "collected evidence {n} for {name}: {}, which no line names (CR 701.59a)",
                names.join(", ")
            ),
        );
        Ok(())
    }

    /// The creature `p` blights `n` for `card`'s instruction (CR
    /// 701.68a): the one the line "bob blights [Goblin Matron] 1." names
    /// this turn. Of several of that name, the first, the others a way
    /// back. No such line, another count, or a name none of `legal` is
    /// called diverges, which a "may" declined may explain.
    fn blight(&mut self, p: PlayerId, card: CardId, n: u32, legal: Vec<ObjectId>) -> Followed {
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Blights {
                    player: q,
                    card,
                    count,
                } if self.seat(*q) == p && !self.consumed.contains(&k) => {
                    Some((k, card.name().to_string(), *count))
                }
                _ => None,
            });
        let source = self.name_of(card);
        let Some((k, name, count)) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("{source}'s blight {n}, which no line shows"),
            }));
        };
        if count != n {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("{source}'s blight {n}, where the line blights {count}"),
            }));
        }
        let called = Called::Name(name.clone());
        let game = self.game();
        let answers: Vec<ObjectId> = legal
            .into_iter()
            .filter(|o| is_called(game, o, &called))
            .collect();
        let Some((first, rest)) = answers.split_first() else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("{source}'s blight of {name}, which no creature of theirs is called"),
            }));
        };
        self.consumed.insert(k);
        if !rest.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: rest
                    .iter()
                    .map(|o| Retry::Answer(Answer::Blight(*o), format!("blighted another {name}")))
                    .collect(),
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(Answer::Blight(*first))?;
        let at = self.at;
        self.did(at, format!("blighted {name} {n} (CR 701.68a)"));
        Ok(())
    }

    /// The end of their library `p` put `object` on for `card`'s
    /// instruction (CR 608.2d): the one the line being followed, "bob puts
    /// [Ornithopter] on top of their library with [Trip Up].", says of
    /// that permanent's name. Asked as any other line is followed, or that
    /// line another end or another card's, it diverges: a later line may
    /// be another instruction's.
    fn top_or_bottom(&mut self, p: PlayerId, card: CardId, object: ObjectId) -> Followed {
        let source = self.name_of(card);
        let Some(moved) = self.game().permanents().get(&object).map(|perm| perm.card) else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("where {source} put a permanent no longer there"),
            }));
        };
        let name = self.name_of(moved);
        let game = self.game.as_ref().expect("set up");
        let called = |c: CardId, n: &str| game.card(c).is_some_and(|t| t.is_called(n));
        let said = match self.entries.get(self.at).map(|e| &e.event) {
            Some(Event::PutsInLibrary {
                player,
                cards: log::Moved::Seen(cards),
                owner,
                end,
                by: Some(log::Source::Card(by)),
            }) if self.seat(*player) == p
                && self.seat(*owner) == p
                && called(card, by.name())
                && matches!(cards.as_slice(), [c] if called(moved, c.name())) =>
            {
                match end {
                    log::End::Top => Some(lower::End::Top),
                    log::End::Bottom => Some(lower::End::Bottom),
                    log::End::Beneath(_) => None,
                }
            }
            _ => None,
        };
        let Some(end) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("which end of a library {source} put {name} on, which no line shows"),
            }));
        };
        self.act(Answer::LibraryEnd(end))?;
        let at = self.at;
        let on = match end {
            lower::End::Top => "on top of",
            lower::End::Bottom => "on the bottom of",
        };
        self.did(
            at,
            format!("{name} put {on} its owner's library by their choice (CR 608.2d)"),
        );
        Ok(())
    }

    /// The source of damage `p` chose (CR 609.7a): the one the line
    /// "bob chooses [Jackal Pup] as a damage source." names, which every
    /// log seen prints. Of several legal choices of that name, a permanent
    /// first, the others a way back. One off the battlefield, `elsewhere`,
    /// the engine refuses. A source of no line is a stop by name; one no legal
    /// choice is called diverges, which resolving less first may explain
    /// (a spell on the stack chosen).
    fn choose_damage_source(
        &mut self,
        p: PlayerId,
        card: CardId,
        sources: Vec<ObjectId>,
        elsewhere: Vec<CardId>,
    ) -> Followed {
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::ChoosesDamageSource { player: q, card }
                    if self.seat(*q) == p && !self.consumed.contains(&k) =>
                {
                    Some((k, card.name().to_string()))
                }
                _ => None,
            });
        let Some((k, name)) = said else {
            return Err(Stop::Unfollowed {
                event: "a source of damage chosen that no line names".into(),
                card: Some(self.name_of(card)),
            });
        };
        self.consumed.insert(k);
        let called = Called::Name(name.clone());
        let game = self.game();
        // Every legal choice of that name, the permanents first, each
        // other one a way back.
        let answers: Vec<Answer> = sources
            .into_iter()
            .filter(|o| is_called(game, o, &called))
            .map(Answer::DamageSource)
            .chain(
                elsewhere
                    .into_iter()
                    .filter(|c| game.card(*c).is_some_and(|t| t.is_called(&name)))
                    .map(Answer::DamageSourceElsewhere),
            )
            .collect();
        let Some((first, rest)) = answers.split_first() else {
            return Err(Stop::Diverged(Divergence::DamageSource { card: name }));
        };
        if !rest.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: rest
                    .iter()
                    .map(|a| {
                        Retry::Answer(
                            a.clone(),
                            format!("chose another {name} as the damage source"),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(first.clone())?;
        let at = self.at;
        self.did(at, format!("chose {name} as the damage source (CR 609.7a)"));
        Ok(())
    }

    /// Sort mana by the colour `p`'s next spell this turn asks most, then
    /// their spells this game.
    fn by_colour<T>(&mut self, p: PlayerId, items: &mut [T], mana: impl Fn(&T) -> ManaPool) {
        let next = self
            .entries
            .iter()
            .skip(self.at)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|e| match &e.event {
                Event::Casts(c) if self.seat(c.player) == p => match &c.card {
                    Object::Card(c) => Some(c.name().to_string()),
                    _ => None,
                },
                _ => None,
            });
        let cost = next
            .and_then(|n| self.text(&n).ok())
            .map(|t| t.mana_cost)
            .unwrap_or_default();
        let demand = self.demand[p.0 as usize];
        let colours = [Mana::White, Mana::Blue, Mana::Black, Mana::Red, Mana::Green];
        let letters = ["W", "U", "B", "R", "G"];
        items.sort_by_key(|t| {
            let o = mana(t);
            let (now, game): (usize, u32) = (0..5)
                .filter(|k| o.get(colours[*k]) > 0)
                .map(|k| {
                    (
                        cost.matches(&format!("{}}}", letters[k])).count(),
                        demand[k],
                    )
                })
                .fold((0, 0), |(a, b), (x, y)| (a + x, b + y));
            (std::cmp::Reverse(now), std::cmp::Reverse(game))
        });
    }

    /// Whether a card of this name may trigger on a tapping a payment
    /// makes or doesn't: one of the game's cards of the name that does,
    /// or whose text the engine can't run, or none of them in the game to
    /// read (a card a search found that no line names yet).
    fn may_trigger_on_tapping(&self, name: &str) -> bool {
        let Some(game) = self.game.as_ref() else {
            return true;
        };
        let mut named = (0..game.card_count())
            .map(|c| CardId(c as u32))
            .filter(|c| game.card(*c).is_some_and(|t| t.is_called(name)))
            .peekable();
        named.peek().is_none() || named.any(|c| game.card_triggers_on_tapping(c) != Some(false))
    }

    /// A trigger line of a permanent that triggers on becoming tapped
    /// (City of Brass), with nothing on the stack: it was tapped for mana,
    /// which the log never shows, and the mana floats. Whether it was.
    fn tapped_for_mana(&mut self, name: &str) -> Result<bool, Stop> {
        let game = self.game.as_ref().expect("set up");
        let Decision::Priority { player, actions } = game.decision() else {
            return Ok(false);
        };
        if !game.stack().is_empty() {
            return Ok(false);
        }
        let mut mana: Vec<ManaActivation> = actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m)
                    if game
                        .card(game.permanents()[&m.source].card)
                        .is_some_and(|t| t.is_called(name))
                        && game.triggers_on_tapping(m.source) =>
                {
                    Some(*m)
                }
                _ => None,
            })
            .collect();
        if mana.is_empty() {
            return Ok(false);
        }
        self.by_colour(player, &mut mana, |m| m.adds);
        self.pass_to_main_for_next_cast(player)?;
        if mana.len() > 1 {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: mana[1..]
                    .iter()
                    .map(|m| {
                        Retry::Answer(
                            Answer::Act(Action::Mana(*m)),
                            format!("tapped {name} for {} instead", m.adds),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        self.act(Answer::Act(Action::Mana(mana[0])))?;
        let at = self.at;
        self.did(
            at,
            format!("tapped {name} for {}, the mana floating", mana[0].adds),
        );
        Ok(true)
    }

    /// An "unless" `p` may pay (CR 118.12a), which the log shows only for
    /// echo: "paid the echo cost for [X]", read ahead to the end of the
    /// turn. Anything else isn't paid, and is paid instead, with the first
    /// payment found, if a later line can't be followed otherwise (Mana
    /// Leak's {3}).
    fn pay_unless(&mut self, p: PlayerId, card: CardId, owed: ManaCost) -> Followed {
        let name = self.name_of(card);
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::PaysEcho { player, card: c }
                    if self.seat(*player) == p
                        && c.name() == name
                        && !self.consumed.contains(&k) =>
                {
                    Some(k)
                }
                _ => None,
            });
        let game = self.game.as_ref().expect("set up");
        let pool = game.spendable(p);
        let payments = solve(&owed, pool, game.player(p).life(), &unlogged_mana(game, p));
        if let Some(k) = said {
            let Some(first) = payments.first() else {
                return Err(Stop::Diverged(Divergence::Unpayable { card: name }));
            };
            self.consumed.insert(k);
            pay_with(self.game(), first)?;
            let at = self.at;
            self.did(at, format!("paid {owed} for {name}'s echo (CR 702.30a)"));
            return Ok(());
        }
        // Echo paid says so, so an echo with no line wasn't.
        let text = self.text(&name).ok();
        let keyword = |k: &str| {
            text.as_ref()
                .is_some_and(|t| t.rules_text().lines().any(|l| l.starts_with(k)))
        };
        // Cumulative upkeep's payment is never printed, nor, in any log
        // the replay has, the sacrifice when it isn't: the permanent's
        // later age counters show it kept. So it is paid, with a
        // checkpoint to go back and not pay if a later line can't be
        // followed then (CR 702.24a).
        if keyword("Cumulative upkeep") {
            if let Some(first) = payments.first() {
                let mut unpaid = self.game().clone();
                unpaid
                    .step(Answer::Pay(Payment::Cancel))
                    .map_err(|_| Stop::Illegal {
                        what: "declining an \"unless\"".into(),
                    })?;
                self.checkpoints.push(Checkpoint {
                    game: unpaid,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: vec![Retry::Take(format!(
                        "didn't pay {owed} for {name}'s cumulative upkeep (CR 702.24a)"
                    ))],
                    knew: self.knew(),
                    back: Back::Any,
                });
                pay_with(self.game(), first)?;
                let at = self.at;
                self.did(
                    at,
                    format!("paid {owed} for {name}'s cumulative upkeep (CR 702.24a)"),
                );
                return Ok(());
            }
        }
        if !keyword("Echo") {
            if let Some(first) = payments.first() {
                let mut paid = self.game().clone();
                pay_with(&mut paid, first)?;
                self.checkpoints.push(Checkpoint {
                    game: paid,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: vec![Retry::Take(format!("paid {owed} for {name}'s \"unless\""))],
                    knew: self.knew(),
                    back: Back::Any,
                });
            }
        }
        self.act(Answer::Pay(Payment::Cancel))?;
        let at = self.at;
        self.did(at, format!("didn't pay {owed} for {name} (CR 118.12a)"));
        Ok(())
    }

    /// A "you may pay {2}{G}. If you do, …" (Genesis): the log prints no
    /// payment, only what follows it, so it is declined, with a way back
    /// that pays, for when a later line can't be followed otherwise (CR
    /// 118.12).
    fn may_pay(&mut self, p: PlayerId, card: CardId, owed: ManaCost) -> Followed {
        let name = self.name_of(card);
        let game = self.game.as_ref().expect("set up");
        let pool = game.spendable(p);
        let payments = solve(&owed, pool, game.player(p).life(), &unlogged_mana(game, p));
        if let Some(first) = payments.first() {
            let mut paid = self.game().clone();
            match pay_with(&mut paid, first) {
                Ok(()) => self.checkpoints.push(Checkpoint {
                    game: paid,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: vec![Retry::Take(format!(
                        "paid {owed} for {name}'s \"you may pay\" (CR 118.12)"
                    ))],
                    knew: self.knew(),
                    back: Back::Any,
                }),
                // Paying does what the engine refuses (Ashling, Rekindled
                // transforming into a back face it can't run): no way to go
                // back to, as no retry the engine refuses is, and declining
                // is still followed. A later line only paying explains has
                // nothing to go back to, and diverges there.
                Err(Stop::Refused { .. }) => {}
                Err(other) => return Err(other),
            }
        }
        self.act(Answer::Pay(Payment::Cancel))?;
        let at = self.at;
        self.did(
            at,
            format!("didn't pay {owed} for {name}'s \"you may pay\" (CR 118.12)"),
        );
        Ok(())
    }

    /// `card`'s "you may pay 2 life. If you do": the life paid is
    /// never printed, only what paying does, so not paid, with a
    /// checkpoint to go back and pay if a later line can't be followed
    /// then (CR 118.12), as for a "you may pay" of mana.
    fn may_pay_life(&mut self, card: CardId, life: u32) -> Followed {
        let name = self.name_of(card);
        let mut paid = self.game().clone();
        match paid.step(Answer::PayLife(true)) {
            Ok(_) => self.checkpoints.push(Checkpoint {
                game: paid,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Take(format!(
                    "paid {life} life for {name}'s \"you may pay\" (CR 118.12)"
                ))],
                knew: self.knew(),
                back: Back::Any,
            }),
            // Paying does what the engine refuses: no way to go back to,
            // and declining is still followed, as for mana.
            Err(Rejected::Refused { .. }) => {}
            Err(Rejected::Illegal(_)) => {
                return Err(Stop::Illegal {
                    what: format!("paying {life} life for {name}"),
                })
            }
        }
        self.act(Answer::PayLife(false))?;
        let at = self.at;
        self.did(
            at,
            format!("didn't pay {life} life for {name}'s \"you may pay\" (CR 118.12)"),
        );
        Ok(())
    }

    /// `card`'s "flip a coin" for `p`: won or lost as the log's next lines
    /// show, "won the flip." or "lost the flip.", or a call ("chooses
    /// heads.") and the side up ("flipped a tails."), won if they match
    /// (CR 705.2). With neither, the replay can't say, and stops by name.
    fn flip_coin(&mut self, p: PlayerId, card: CardId) -> Followed {
        let name = self.name_of(card);
        let mut call: Option<(usize, bool)> = None;
        let mut result: Option<(Vec<usize>, bool)> = None;
        for (k, e) in self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .filter(|(k, _)| !self.consumed.contains(k))
        {
            match &e.event {
                // Another spell of theirs cast: the lines after it are
                // of the game past this flip.
                Event::Casts(c)
                    if self.seat(c.player) == p
                        && !matches!(&c.card, Object::Card(x) if x.name() == name) =>
                {
                    break
                }
                Event::FlipResult { player, won } if self.seat(*player) == p => {
                    let mut lines = vec![k];
                    lines.extend(call.map(|(c, _)| c));
                    result = Some((lines, *won));
                    break;
                }
                Event::Chooses {
                    player,
                    choice: log::Choice::Word(w),
                    by: None,
                } if self.seat(*player) == p && call.is_none() => {
                    if let Some(heads) = coin_side(w) {
                        call = Some((k, heads));
                    }
                }
                Event::Flips {
                    player,
                    heads,
                    tails,
                } if self.seat(*player) == p && heads + tails == 1 => {
                    let Some((c, called_heads)) = call else { break };
                    result = Some((vec![c, k], called_heads == (*heads == 1)));
                    break;
                }
                _ => {}
            }
        }
        let Some((lines, won)) = result else {
            return Err(Stop::Unfollowed {
                event: format!("{name}'s coin flip, which no line shows"),
                card: Some(name),
            });
        };
        self.consumed.extend(lines);
        self.act(Answer::Flip(won))?;
        let at = self.at;
        self.did(
            at,
            format!(
                "{} {name}'s coin flip (CR 705.2)",
                if won { "won" } else { "lost" }
            ),
        );
        Ok(())
    }

    /// `card`'s "you may pay any amount of {E}" for `p`, who has `max`:
    /// the energy the log's line removes from them, this one or the next
    /// past the line showing what they got, or none if that line is
    /// another (CR 107.14). Energy the log never shows removed wasn't paid.
    fn pay_energy(&mut self, p: PlayerId, card: CardId, max: u32) -> Followed {
        let name = self.name_of(card);
        let energy_on_p = |counters: &[log::Counted], seat: &dyn Fn(log::Player) -> PlayerId| {
            !counters.is_empty()
                && counters.iter().all(|c| {
                    c.kind == "energy" && matches!(c.on, log::Target::Player(q) if seat(q) == p)
                })
        };
        let seat = |q: log::Player| self.seat(q);
        let next = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .filter(|(k, _)| !self.consumed.contains(k))
            .find(|(_, e)| {
                !matches!(&e.event, Event::PutsCounters { counters, .. } if energy_on_p(counters, &seat))
            });
        let paid = match next {
            Some((k, e)) => match &e.event {
                Event::RemovesCounters { player, counters }
                    if self.seat(*player) == p && energy_on_p(counters, &seat) =>
                {
                    Some((k, counters.iter().map(|c| c.count).sum::<u32>()))
                }
                _ => None,
            },
            None => None,
        };
        let n = paid.map_or(0, |(_, n)| n); // zero: no line removes their energy, so none was paid
        if n > max {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!(
                    "{n} energy paid for {name}, of the {max} player {} has",
                    p.0
                ),
            }));
        }
        if let Some((k, _)) = paid {
            self.consumed.insert(k);
        }
        self.act(Answer::X(n))?;
        let at = self.at;
        self.did(
            at,
            format!("paid {n} of {max} energy for {name} (CR 107.14)"),
        );
        Ok(())
    }

    /// A "you may pay {X}. If you do, create X …" (Decree of Justice):
    /// the log never prints the X, only the tokens made, so it is the
    /// least X whose payment makes as many of the tokens a line of this
    /// turn from that card names, the first such line that some X
    /// explains (a Decree cast the same turn prints its Angels too), and
    /// the line is taken. With no line,
    /// the "may" was declined (CR 107.3f, 118.12); with lines none
    /// explains, the replay can't say what was paid, and stops by name.
    /// The mana is paid as a cast's is, the other payments kept to go
    /// back to.
    fn may_pay_x(&mut self, p: PlayerId, card: CardId) -> Followed {
        let name = self.name_of(card);
        let lines: Vec<(usize, u32, String)> = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .filter(|(k, _)| !self.consumed.contains(k))
            .filter_map(|(k, e)| match &e.event {
                Event::Creates {
                    player,
                    source,
                    count,
                    what,
                    ..
                } if self.seat(*player) == p && source.name() == name => {
                    Some((k, *count, what.clone()))
                }
                _ => None,
            })
            .collect();
        if lines.is_empty() {
            self.act(Answer::May(false))?;
            let at = self.at;
            self.did(
                at,
                format!("declined {name}'s \"you may pay {{X}}\", for which no line creates tokens (CR 118.12)"),
            );
            return Ok(());
        }
        for (k, count, what) in lines {
            let token = what.strip_suffix('s').unwrap_or(&what).to_string();
            let Some(x) = self.x_making(p, &name, &token, count)? else {
                continue;
            };
            self.consumed.insert(k);
            self.act(Answer::X(x))?;
            let payments = self.payments()?;
            let Some((first, rest)) = payments.split_first() else {
                unreachable!("x_making paid it")
            };
            if !rest.is_empty() {
                let game = self.game().clone();
                let back = paid_back(&game, &payments);
                self.checkpoints.push(Checkpoint {
                    game,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: rest.iter().cloned().map(Retry::Pay).collect(),
                    knew: self.knew(),
                    back,
                });
            }
            pay_with(self.game(), first)?;
            let at = self.at;
            self.did(
                at,
                format!(
                    "paid X = {x} for {name}, {}, as many as the {count} {what} it creates (CR 107.3f)",
                    describe(first)
                ),
            );
            return Ok(());
        }
        Err(Stop::Diverged(Divergence::Unlogged {
            what: format!(
                "an X for {name}'s \"you may pay {{X}}\" that makes the tokens a line of its shows"
            ),
        }))
    }

    /// The least X that, paid for the "you may pay {X}" waiting, makes
    /// `count` tokens named `token`, or `None` if paying more makes
    /// too many or none pays enough. Each X costs at least one more
    /// mana, so the search ends where none pays.
    fn x_making(
        &self,
        p: PlayerId,
        name: &str,
        token: &str,
        count: u32,
    ) -> Result<Option<u32>, Stop> {
        let now = self.game.as_ref().expect("set up");
        // Every card of its name, so a token that died at once counts.
        let tokens = |g: &Game| {
            (0..g.card_count())
                .filter(|c| g.card(CardId(*c as u32)).is_some_and(|t| t.name == token))
                .count() as u32
        };
        let before = tokens(now);
        for x in 0.. {
            let mut paid = now.clone();
            paid.step(Answer::X(x)).map_err(|_| Stop::Illegal {
                what: format!("announcing X = {x} for {name}"),
            })?;
            let Decision::PayX { owed, .. } = paid.decision() else {
                unreachable!("an X announced is paid")
            };
            let payments = solve(
                &owed,
                paid.spendable(p),
                paid.player(p).life(),
                &unlogged_mana(&paid, p),
            );
            let Some(first) = payments.first() else {
                return Ok(None);
            };
            pay_with(&mut paid, first)?;
            let made = tokens(&paid).saturating_sub(before);
            if made == count {
                return Ok(Some(x));
            }
            if made > count {
                return Ok(None);
            }
        }
        unreachable!("an X too large to pay ends the search")
    }

    /// A target named by a name two permanents share: nothing the log
    /// says tells them apart (Naturalize on one of two Mox Diamonds,
    /// Rishadan Port on one of two Forests), so the other is tried if a
    /// later play can't be made.
    fn aim_alike(&mut self, i: usize, targets: &[log::Aim]) -> Followed {
        let mut alike = 0;
        for a in targets {
            if let log::Target::Object(Object::Card(c)) = &a.target {
                let called = Called::Name(self.permanent_name(c)?);
                let game = self.game.as_ref().expect("set up");
                let n = game
                    .permanents()
                    .keys()
                    .filter(|id| is_called(game, id, &called))
                    .count();
                alike = alike.max(n);
            }
        }
        if alike > 1 && self.aim_pick.is_none_or(|(at, _)| at != i) {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: i,
                trace: self.trace.len(),
                resume: i,
                others: (1..alike).map(Retry::Aim).collect(),
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        Ok(())
    }

    /// An attack's cost, which the log never prints paid (Elephant Grass's
    /// {2} for each nonblack attacker): the first payment found, the
    /// attack never offered if there is none (CR 508.1h–j).
    fn pay_attack(&mut self, p: PlayerId, owed: ManaCost, attacker: &str) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let pool = game.spendable(p);
        let payments = solve(&owed, pool, game.player(p).life(), &unlogged_mana(game, p));
        let Some(first) = payments.first() else {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("attack with {attacker}, paying {owed}"),
            }));
        };
        pay_with(self.game(), first)?;
        let at = self.at;
        self.did(at, format!("paid {owed} to attack (CR 508.1h)"));
        Ok(())
    }

    /// Mana a line shows made in `p`'s own turn, for the spell their next
    /// line casts: if that is a sorcery-speed spell, it was made in a main
    /// phase, where the log never says the turn has got to, so the turn
    /// goes on to the next one first (mana made in the draw step or combat
    /// is gone by then, CR 500.5).
    fn pass_to_main_for_next_cast(&mut self, p: PlayerId) -> Followed {
        let next = self
            .entries
            .iter()
            .skip(self.at + 1)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|e| match &e.event {
                Event::Casts(c) if self.seat(c.player) == p => match &c.card {
                    Object::Card(c) => Some(c.name().to_string()),
                    _ => None,
                },
                _ => None,
            });
        // The face the line names: an Adventure's is its own (CR 716.3b).
        let Some(text) = next.and_then(|n| {
            let t = self.text(&n).ok()?;
            Some(t.face(t.side_named(&n)).unwrap_or(t))
        }) else {
            return Ok(());
        };
        let fast = text.type_line.contains("Instant")
            || text.rules_text().lines().any(|l| l.starts_with("Flash"));
        let turn = self.game().turn();
        // What `p` alone has on the stack resolves first, as a
        // sorcery-speed cast asks it empty (CR 117.1a), when no line
        // between this one and the cast acts: Windswept Heath's ability
        // activated in the upkeep, Gemstone Mine tapped after it for the
        // Anurid Brushhopper the next line casts. With another player's
        // object there, or a line acting first, the mana may have been
        // made in answer to it, where it is.
        let quiet = |e: &Entry| {
            matches!(
                e.event,
                Event::Chat { .. } | Event::Watching { .. } | Event::RemovesCounters { .. }
            )
        };
        let settled = self
            .entries
            .iter()
            .skip(self.at + 1)
            .take_while(|e| !matches!(&e.event, Event::Casts(c) if self.seat(c.player) == p))
            .all(quiet);
        let own = |game: &Game| {
            game.stack().iter().all(|o| match o {
                StackObject::Spell { controller, .. }
                | StackObject::Trigger { controller, .. }
                | StackObject::Ability { controller, .. }
                | StackObject::Speed { controller, .. } => *controller == p,
            })
        };
        while !fast
            && self.game().active() == p
            && self.game().turn() == turn
            && (self.game().stack().is_empty() || (settled && own(self.game())))
            && !self.game().step_now().is_main()
        {
            self.pass()?;
        }
        Ok(())
    }

    /// The card `player` names for `card`'s instruction (CR 201.4): the
    /// log's "names [X] for [Cabal Therapy]" line, from the line being
    /// followed to the end of the turn.
    /// The creature type chosen as `card` enters: the log's "chooses Beast
    /// for [Engineered Plague]" line, read ahead to the end of the turn.
    fn choose_type(&mut self, player: PlayerId, card: CardId) -> Followed {
        let by = self.name_of(card);
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Chooses {
                    player: q,
                    choice: log::Choice::Word(w),
                    by: Some(log::Source::Card(s)),
                } if self.seat(*q) == player && s.name() == by && !self.consumed.contains(&k) => {
                    Some((k, w.clone()))
                }
                _ => None,
            });
        let Some((k, word)) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("the creature type chosen for {by}"),
            }));
        };
        self.consumed.insert(k);
        self.act(Answer::CreatureType(word))
    }

    /// The color a permanent chose as it entered (CR 614.12a): the one the
    /// log says it chose, "chooses red for [Uncharted Haven]", or none.
    fn choose_color_entering(&mut self, player: PlayerId, card: CardId) -> Followed {
        let by = self.name_of(card);
        let colors = [
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ];
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Chooses {
                    player: q,
                    choice: log::Choice::Word(w),
                    by: Some(log::Source::Card(s)),
                } if self.seat(*q) == player && s.name() == by && !self.consumed.contains(&k) => {
                    colors
                        .iter()
                        .find(|c| format!("{c:?}").eq_ignore_ascii_case(w))
                        .map(|c| (k, *c))
                }
                _ => None,
            });
        let Some((k, c)) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("the color chosen for {by}"),
            }));
        };
        self.consumed.insert(k);
        self.act(Answer::Color(c))
    }

    fn choose_name(&mut self, player: PlayerId, card: CardId) -> Followed {
        let by = self.name_of(card);
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::Names {
                    player: q,
                    name,
                    for_source: log::Source::Card(s),
                } if self.seat(*q) == player && s.name() == by && !self.consumed.contains(&k) => {
                    Some((k, name.clone()))
                }
                _ => None,
            });
        let Some((k, name)) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("the name chosen for {by}"),
            }));
        };
        let text = self.text(&name)?;
        // CR 201.4b: a split card is named by one half, the half the log
        // prints; its two names together are no name, which the game
        // refuses.
        let text = match (text.layout(), text.face(text.side_named(&name))) {
            (Some(TwoFaced::Split), Some(half)) if half.name == name => half,
            _ => text,
        };
        self.consumed.insert(k);
        self.act(Answer::Name(Box::new(text)))?;
        // Unmoored Ego's search follows the name with no line of its own
        // but the draws, which read ahead from here.
        if matches!(self.game().decision(), Decision::SearchNamed { .. }) {
            self.search_named()?;
        }
        Ok(())
    }

    /// The card a wish brings from outside the game: the log's bare
    /// "chooses Deranged Hermit." line of that player's, the next line not
    /// yet followed, as the wish resolves. The log names no source on it,
    /// and Satyr Wayfinder's and Grisly Salvage's choices print the same
    /// way, so a line any later is never taken for the wish's. Without
    /// one naming a card, the card is unlogged, and the "may" before it
    /// the way back. A card the wish can't bring is the engine's to
    /// reject.
    fn bring_from_outside(&mut self, player: PlayerId, card: CardId) -> Followed {
        let by = self.name_of(card);
        let next = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            // The line being followed comes after the wish resolved, so
            // it is the wish's own only if it is that line.
            .find(|(k, e)| {
                !self.consumed.contains(k)
                    && !matches!(e.event, Event::Chat { .. } | Event::Watching { .. })
            });
        let said = next.and_then(|(k, e)| match &e.event {
            Event::Chooses {
                player: q,
                choice: log::Choice::Word(w),
                by: None,
            } if self.seat(*q) == player => Some((k, w.clone())),
            _ => None,
        });
        let text = said.as_ref().and_then(|(_, w)| self.text(w).ok());
        let (Some((k, name)), Some(text)) = (said, text) else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("the card {by} brought from outside the game"),
            }));
        };
        self.consumed.insert(k);
        self.act(Answer::FromOutside(Some(Box::new(text))))?;
        self.did(
            k,
            format!("brought {name} into the game from outside it with {by}"),
        );
        Ok(())
    }

    /// A search for cards of a name chosen in a player's graveyard, hand
    /// and library, each exiled (Unmoored Ego's), which the log never
    /// shows but by the cards drawn for those of the hand: so many of the
    /// hand, the graveyard's named cards up to the rest, and none of the
    /// library, whose cards are hidden and may be left there (CR 701.23b).
    fn search_named(&mut self) -> Followed {
        let Decision::SearchNamed {
            card,
            whose,
            name,
            up_to,
            graveyard,
            hand,
            hidden_hand,
            ..
        } = self.game().decision()
        else {
            unreachable!("asked only at a SearchNamed")
        };
        let by = self.name_of(card);
        // The draw line for those of the hand, before the next turn, and
        // before another cast of the card, whose line it would be.
        let drawn = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| {
                *k == self.at
                    || !matches!(&e.event, Event::TurnBegins(_))
                        && !matches!(&e.event, Event::Casts(c)
                            if matches!(&c.card, Object::Card(x) if x.name() == by))
            })
            .find_map(|(k, e)| match &e.event {
                Event::Draws {
                    player,
                    count,
                    with: Some(log::Source::Card(s)),
                } if self.seat(*player) == whose
                    && s.name() == by
                    && !self.consumed.contains(&k) =>
                {
                    Some((k, *count))
                }
                _ => None,
            });
        if let Some((k, _)) = drawn {
            self.consumed.insert(k);
        }
        let drawn = drawn.map(|(_, n)| n);
        // No draw line: none was exiled from the hand.
        let from_hand = drawn.unwrap_or(0) as usize; // zero: no line draws, so none of the hand was found
        if from_hand > hand.len() + hidden_hand.len() || from_hand > up_to as usize {
            return Err(Stop::Diverged(Divergence::Draw));
        }
        let text = self.text(&name)?;
        let mut found: Vec<Found> = hand.iter().map(|c| Found::Card(*c)).collect();
        found.extend(
            hidden_hand
                .iter()
                .map(|c| Found::Hidden(*c, Box::new(text.clone()))),
        );
        found.truncate(from_hand);
        let room = up_to as usize - from_hand;
        found.extend(graveyard.iter().take(room).map(|c| Found::Card(*c)));
        let did = format!(
            "found {from_hand} {name} in the hand and {} in the graveyard, none in the \
             library, which the log never shows",
            graveyard.len().min(room)
        );
        self.act(Answer::Finds(found))?;
        let at = self.at;
        self.did(at, did);
        Ok(())
    }

    /// Whether the line being followed returns permanents to a hand that
    /// the engine hasn't returned yet this turn: more than the lines before
    /// it this turn named, and the engine has returned.
    fn names_returns_left(&self) -> bool {
        let Event::ReturnsToHand { cards, .. } = &self.entries[self.at].event else {
            return false;
        };
        let game = self.game.as_ref().expect("set up");
        let before = if self.returned.0 == game.turn() {
            self.returned.1
        } else {
            0
        };
        game.returned() < before + cards.len() as u32
    }

    /// Pass priority while something on the stack resolves this turn, and
    /// answer what `pass` answers, until a choice a line has to show.
    /// An each-player sacrifice (CR 101.4) the line being followed, or
    /// the first after it that isn't a trigger's or a chat's, doesn't
    /// print as the player's: the log prints such a sacrifice in some
    /// games ("sacrifices [Etali, Primal Storm].", Plaguecrafter's) and
    /// not in others (Kaya's Guile's, never), so one with no line is
    /// passed on, chosen by what later lines show, and one with its line
    /// there is that line's (`sacrificed`). A sacrifice line further on is
    /// another instruction's (a Diabolic Edict cast after).
    fn each_sacrifice_unprinted(&self, d: &Decision) -> bool {
        let Decision::Sacrifice {
            why: Sacrificing::EachPlayer,
            player,
            ..
        } = d
        else {
            return false;
        };
        let next = self.entries[self.at..]
            .iter()
            .enumerate()
            .filter(|(k, _)| !self.consumed.contains(&(self.at + k)))
            .map(|(_, e)| &e.event)
            .find(|e| {
                !matches!(
                    e,
                    Event::Trigger(_) | Event::Chat { .. } | Event::Watching { .. }
                )
            });
        !matches!(next, Some(Event::Sacrifices { player: q, .. }) if self.seat(*q) == *player)
    }

    fn until_choice(&mut self) -> Result<Decision, Stop> {
        let turn = self.game().turn();
        loop {
            let d = self.game().decision();
            if self.each_sacrifice_unprinted(&d) {
                self.pass()?;
                continue;
            }
            let game = self.game();
            match game.decision() {
                Decision::Priority { .. } if !game.stack().is_empty() && game.turn() == turn => {
                    self.pass()?
                }
                Decision::Search { .. }
                | Decision::PayOrEnterTapped { .. }
                | Decision::RevealOrEnterTapped { .. }
                | Decision::EnterAsCopy { .. }
                | Decision::May { .. }
                | Decision::ChooseName { .. }
                | Decision::FromOutside { .. }
                | Decision::ChooseCreatureType { .. }
                | Decision::ChooseMana { .. }
                | Decision::ChooseColor { .. }
                | Decision::ChooseDamageSource { .. }
                | Decision::CollectEvidence { .. }
                | Decision::ChangeTarget { .. }
                | Decision::PayUnless { .. }
                | Decision::MayPayX { .. }
                | Decision::PayEnergy { .. }
                | Decision::FlipCoin { .. }
                | Decision::DiscardUnless { .. }
                | Decision::SacrificeUnless { .. }
                | Decision::ReturnUnless { .. }
                | Decision::PayLifeOr { .. }
                | Decision::Surveil { .. }
                | Decision::Reveal { .. }
                | Decision::RevealUntil { .. }
                | Decision::ChooseAmong { .. }
                | Decision::ChooseMatching { .. }
                | Decision::ExileOnePerType { .. }
                | Decision::SeparatePiles { .. }
                | Decision::ChoosePile { .. }
                | Decision::ExileFromHand { .. }
                | Decision::CastFromHand { .. }
                | Decision::UntapUpTo { .. }
                | Decision::Blight { .. }
                | Decision::TopOrBottom { .. }
                | Decision::Arrange { .. }
                | Decision::PutFromHand { .. } => self.pass()?,
                // An instruction's return (Wayward Guide-Beast's), answered
                // from the line being followed while it names more than
                // have gone back this turn; a second return there is the
                // next line's to name, and handed back.
                Decision::ReturnToHand { .. } if self.names_returns_left() => self.pass()?,
                d => return Ok(d),
            }
        }
    }

    /// As `until_choice`, stopping as soon as `n` tokens have been
    /// created this turn.
    fn until_created(&mut self, n: u32) -> Result<(), Stop> {
        self.until_made(|g| g.created() >= n)
    }

    /// As `until_choice`, stopping as soon as `k` copies of the prepare
    /// spell `spell` have been made.
    fn until_prepared(&mut self, spell: &str, k: usize) -> Result<(), Stop> {
        self.until_made(|g| g.prepare_copies_made(spell) >= k)
    }

    /// As `until_choice`, stopping as soon as `done` holds.
    fn until_made(&mut self, done: impl Fn(&Game) -> bool) -> Result<(), Stop> {
        let turn = self.game().turn();
        while !done(self.game()) {
            let d = self.game().decision();
            if self.each_sacrifice_unprinted(&d) {
                self.pass()?;
                continue;
            }
            let game = self.game();
            match game.decision() {
                Decision::Priority { .. } if !game.stack().is_empty() && game.turn() == turn => {
                    self.pass()?
                }
                Decision::Search { .. }
                | Decision::PayOrEnterTapped { .. }
                | Decision::RevealOrEnterTapped { .. }
                | Decision::EnterAsCopy { .. }
                | Decision::May { .. }
                | Decision::ChooseName { .. }
                | Decision::FromOutside { .. }
                | Decision::ChooseCreatureType { .. }
                | Decision::ChooseMana { .. }
                | Decision::ChooseColor { .. }
                | Decision::ChooseDamageSource { .. }
                | Decision::CollectEvidence { .. }
                | Decision::ChangeTarget { .. }
                | Decision::PayUnless { .. }
                | Decision::MayPayX { .. }
                | Decision::PayEnergy { .. }
                | Decision::FlipCoin { .. }
                | Decision::DiscardUnless { .. }
                | Decision::SacrificeUnless { .. }
                | Decision::ReturnUnless { .. }
                | Decision::PayLifeOr { .. }
                | Decision::Surveil { .. }
                | Decision::Reveal { .. }
                | Decision::RevealUntil { .. }
                | Decision::ChooseAmong { .. }
                | Decision::ChooseMatching { .. }
                | Decision::ExileOnePerType { .. }
                | Decision::SeparatePiles { .. }
                | Decision::ChoosePile { .. }
                | Decision::ExileFromHand { .. }
                | Decision::CastFromHand { .. }
                | Decision::UntapUpTo { .. }
                | Decision::Blight { .. }
                | Decision::TopOrBottom { .. }
                | Decision::Arrange { .. }
                | Decision::PutFromHand { .. } => self.pass()?,
                _ => break,
            }
        }
        Ok(())
    }

    /// The log's line that `p` applied a replacement effect of a card
    /// called `name` (CR 614.1a), which comes as the event it modifies
    /// happens and nothing else logs that event: an application of the
    /// engine's that no line has shown, the earliest, or the first the
    /// engine makes as what is on the stack resolves or the turn goes on to
    /// combat damage, never past a declaration of attackers. A card none of whose text the engine reads as a
    /// replacement it records is a stop by name before anything resolves.
    fn replacement(&mut self, p: PlayerId, name: &str) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let called: Vec<CardId> = (0..game.card_count())
            .map(|c| CardId(c as u32))
            .filter(|c| game.card(*c).is_some_and(|t| t.is_called(name)))
            .collect();
        if !called.iter().any(|c| game.reads_replacement(*c)) {
            return Err(match called.iter().find_map(|c| game.refusal(*c)) {
                Some(r) => Stop::Refused {
                    card: name.to_string(),
                    node: r.node,
                    why: r.why,
                },
                None => Stop::Unfollowed {
                    event: "AppliesReplacement".into(),
                    card: Some(name.to_string()),
                },
            });
        }
        let turn = self.game().turn();
        loop {
            let game = self.game.as_ref().expect("set up");
            let found = game.replaced().iter().enumerate().find(|(k, r)| {
                !self.replaced.contains(k)
                    && r.player == p
                    && game.card(r.source).is_some_and(|t| t.is_called(name))
            });
            if let Some((k, _)) = found {
                self.replaced.insert(k);
                return Ok(());
            }
            let passing = game.turn() == turn
                && (matches!(
                    game.decision(),
                    Decision::Priority { .. }
                        | Decision::Targets { .. }
                        | Decision::Order { .. }
                        | Decision::TriggerMode { .. }
                        | Decision::Blockers { .. }
                        | Decision::Assign { .. }
                        | Decision::May { .. }
                        | Decision::ChooseName { .. }
                        | Decision::FromOutside { .. }
                        | Decision::ChooseMana { .. }
                        | Decision::ChooseColor { .. }
                        | Decision::ChooseDamageSource { .. }
                        | Decision::CollectEvidence { .. }
                        | Decision::ChangeTarget { .. }
                        | Decision::PayUnless { .. }
                        | Decision::MayPayX { .. }
                        | Decision::PayEnergy { .. }
                        | Decision::FlipCoin { .. }
                        | Decision::DiscardUnless { .. }
                        | Decision::SacrificeUnless { .. }
                        | Decision::ReturnUnless { .. }
                        | Decision::PayLifeOr { .. }
                        | Decision::Surveil { .. }
                        | Decision::PutFromHand { .. }
                        | Decision::Search { .. }
                        | Decision::Reveal { .. }
                        | Decision::RevealUntil { .. }
                        | Decision::ChooseAmong { .. }
                        | Decision::ChooseMatching { .. }
                        | Decision::ExileOnePerType { .. }
                        | Decision::SeparatePiles { .. }
                        | Decision::ChoosePile { .. }
                        | Decision::ExileFromHand { .. }
                        | Decision::CastFromHand { .. }
                        | Decision::UntapUpTo { .. }
                        | Decision::Blight { .. }
                        | Decision::TopOrBottom { .. }
                        | Decision::Arrange { .. }
                        | Decision::PayOrEnterTapped { .. }
                        | Decision::RevealOrEnterTapped { .. }
                        | Decision::EnterAsCopy { .. }
                        | Decision::LegendRule { .. }
                ) || self.each_sacrifice_unprinted(&game.decision()));
            if !passing {
                return Err(Stop::Diverged(Divergence::Unreplaced {
                    card: name.to_string(),
                }));
            }
            self.pass()?;
        }
    }

    /// The log's line that `amount` damage from a source called `name` to
    /// `to` was prevented: an amount the engine prevented that no line has
    /// shown, the earliest, or the first the engine prevents as what is
    /// on the stack resolves or the turn goes on through combat damage,
    /// never past a declaration of attackers.
    fn prevention(&mut self, amount: u32, name: &str, to: &log::Target) -> Followed {
        let called = match to {
            log::Target::Player(_) => None,
            log::Target::Object(o) => Some(self.called(o)?),
            _ => {
                return Err(Stop::Unfollowed {
                    event: "DamagePrevented to a target no bracket names".into(),
                    card: Some(name.to_string()),
                })
            }
        };
        let player = match to {
            log::Target::Player(q) => Some(self.seat(*q)),
            _ => None,
        };
        let turn = self.game().turn();
        loop {
            let game = self.game.as_ref().expect("set up");
            let found = game.prevented().iter().enumerate().find(|(k, r)| {
                !self.prevented.contains(k)
                    && r.amount == amount
                    && r.source
                        .and_then(|c| game.card(c))
                        .is_some_and(|t| t.is_called(name))
                    && match (r.to, player, &called) {
                        (Target::Player(p), Some(q), _) => p == q,
                        (Target::Object(o), None, Some(c)) => is_called(game, &o, c),
                        _ => false,
                    }
            });
            if let Some((k, _)) = found {
                self.prevented.insert(k);
                return Ok(());
            }
            let passing = game.turn() == turn
                && (matches!(
                    game.decision(),
                    Decision::Priority { .. }
                        | Decision::Targets { .. }
                        | Decision::Order { .. }
                        | Decision::TriggerMode { .. }
                        | Decision::Blockers { .. }
                        | Decision::Assign { .. }
                        | Decision::May { .. }
                        | Decision::ChooseName { .. }
                        | Decision::FromOutside { .. }
                        | Decision::ChooseMana { .. }
                        | Decision::ChooseColor { .. }
                        | Decision::ChooseDamageSource { .. }
                        | Decision::CollectEvidence { .. }
                        | Decision::ChangeTarget { .. }
                        | Decision::PayUnless { .. }
                        | Decision::MayPayX { .. }
                        | Decision::PayEnergy { .. }
                        | Decision::FlipCoin { .. }
                        | Decision::DiscardUnless { .. }
                        | Decision::SacrificeUnless { .. }
                        | Decision::ReturnUnless { .. }
                        | Decision::PayLifeOr { .. }
                        | Decision::Surveil { .. }
                        | Decision::PutFromHand { .. }
                        | Decision::Search { .. }
                        | Decision::Reveal { .. }
                        | Decision::RevealUntil { .. }
                        | Decision::ChooseAmong { .. }
                        | Decision::ChooseMatching { .. }
                        | Decision::ExileOnePerType { .. }
                        | Decision::SeparatePiles { .. }
                        | Decision::ChoosePile { .. }
                        | Decision::ExileFromHand { .. }
                        | Decision::CastFromHand { .. }
                        | Decision::UntapUpTo { .. }
                        | Decision::Blight { .. }
                        | Decision::TopOrBottom { .. }
                        | Decision::Arrange { .. }
                        | Decision::PayOrEnterTapped { .. }
                        | Decision::RevealOrEnterTapped { .. }
                        | Decision::EnterAsCopy { .. }
                        | Decision::LegendRule { .. }
                ) || self.each_sacrifice_unprinted(&game.decision()));
            if !passing {
                return Err(Stop::Diverged(Divergence::Unprevented {
                    card: name.to_string(),
                }));
            }
            self.pass()?;
        }
    }

    /// Whether the engine has applied a replacement effect no line of a
    /// log that shows them has shown: as many lines as applications, each
    /// its own (CR 614.5).
    fn unshown_replacement(&self) -> Option<String> {
        if !self
            .entries
            .iter()
            .any(|e| matches!(e.event, Event::AppliesReplacement { .. }))
        {
            return None;
        }
        let game = self.game.as_ref().expect("set up");
        game.replaced()
            .iter()
            .enumerate()
            .find(|(k, _)| !self.replaced.contains(k))
            .map(|(_, r)| self.name_of(r.source))
    }

    /// The log shows a triggered ability going on the stack: the engine's
    /// own, from a card of that name, put there as the rules have it,
    /// resolving what is on the stack first if that is what triggers it.
    fn trigger(&mut self, p: PlayerId, name: &str, said: Option<&str>) -> Followed {
        let text = self.text(name)?;
        let turn = self.game().turn();
        loop {
            let game = self.game.as_ref().expect("set up");
            let found = game.stack().iter().rev().find_map(|o| match o {
                StackObject::Trigger {
                    source,
                    seq,
                    ability,
                    ..
                } if !self.matched.contains(seq)
                    && game.card(*source).is_some_and(|t| t.name == text.name)
                    && reads_as(game, *source, *ability, said) =>
                {
                    Some(*seq)
                }
                _ => None,
            });
            if let Some(seq) = found {
                self.matched.insert(seq);
                return Ok(());
            }
            if self.tapped_for_mana(&text.name)? {
                continue;
            }
            let game = self.game.as_ref().expect("set up");
            match game.decision() {
                // What is on the stack resolves, or the turn goes on to
                // what triggers it, combat damage.
                Decision::Priority { .. } if game.turn() == turn => self.pass()?,
                d @ Decision::Sacrifice { .. } if self.each_sacrifice_unprinted(&d) => self.pass()?,
                // An attack the log shows after this line can't come
                // before it: the trigger never came, which an earlier
                // choice may explain (a search finding Valakut).
                Decision::Attackers { .. } if game.turn() == turn && self.attack_ahead() => {
                    return Err(Stop::Diverged(Divergence::Untriggered {
                        card: name.to_string(),
                    }))
                }
                // And what resolving it asks: Goblin Lackey's "may" puts
                // the creature whose trigger this is.
                Decision::Targets { .. }
                | Decision::Order { .. }
                | Decision::TriggerMode { .. }
                | Decision::Attackers { .. }
                | Decision::Blockers { .. }
                | Decision::Assign { .. }
                | Decision::May { .. }
                | Decision::ChooseName { .. }
                | Decision::FromOutside { .. }
                | Decision::ChooseMana { .. }
                | Decision::ChooseColor { .. }
                | Decision::ChooseDamageSource { .. }
                | Decision::CollectEvidence { .. }
                | Decision::ChangeTarget { .. }
                | Decision::PayUnless { .. }
                | Decision::MayPayX { .. } | Decision::PayEnergy { .. } | Decision::FlipCoin { .. }
                | Decision::DiscardUnless { .. }
                | Decision::SacrificeUnless { .. }
                | Decision::ReturnUnless { .. }
                | Decision::PayLifeOr { .. }
                | Decision::Surveil { .. }
                | Decision::PutFromHand { .. }
                | Decision::Search { .. }
                | Decision::Reveal { .. }
                | Decision::RevealUntil { .. }
                | Decision::ChooseAmong { .. }
                | Decision::ChooseMatching { .. }
                | Decision::ExileOnePerType { .. }
                | Decision::SeparatePiles { .. }
                | Decision::ChoosePile { .. }
                | Decision::ExileFromHand { .. }
                | Decision::CastFromHand { .. }
                | Decision::UntapUpTo { .. }
                | Decision::Blight { .. }
                | Decision::TopOrBottom { .. }
                | Decision::Arrange { .. }
                | Decision::PayOrEnterTapped { .. }
                | Decision::RevealOrEnterTapped { .. }
                | Decision::EnterAsCopy { .. }
                // CR 704.3, 704.5j, 603.3: the legend rule's choice comes before a
                // trigger goes on the stack, the trigger of the legendary
                // permanent put into its owner's graveyard among them.
                | Decision::LegendRule { .. }
                    if game.turn() == turn =>
                {
                    self.pass()?
                }
                _ => {
                    // A card whose text the engine can't run never
                    // triggers: Bloodghast in a graveyard.
                    let refused = (0..game.card_count())
                        .map(|c| CardId(c as u32))
                        .filter(|c| game.card(*c).is_some_and(|t| t.name == text.name))
                        .find_map(|c| game.refusal(c));
                    if refused.is_none() {
                        // Its own mana ability sacrificing it, which no
                        // line shows (CR 605.3b), for mana no line spends:
                        // Terrarion's "When this artifact is put into a
                        // graveyard from the battlefield" read by the line,
                        // its player's Terrarion still on the battlefield.
                        // When and for what, the replay can't tell, so it
                        // stops by name.
                        let chars = game.characteristics();
                        let sacrificed = game.permanents().iter().any(|(o, perm)| {
                            game.card(perm.card).is_some_and(|t| t.name == text.name)
                                && chars[o].controller == p
                                && game
                                    .sacrificed_for_mana_triggers(*o)
                                    .into_iter()
                                    .any(|t| reads_as(game, perm.card, t, said))
                        });
                        if sacrificed {
                            return Err(Stop::Unfollowed {
                                event: SACRIFICED_FOR_MANA.into(),
                                card: Some(name.to_string()),
                            });
                        }
                    }
                    return Err(match refused {
                        Some(r) => Stop::Refused {
                            card: name.to_string(),
                            node: r.node,
                            why: r.why,
                        },
                        None => Stop::Diverged(Divergence::Untriggered {
                            card: name.to_string(),
                        }),
                    });
                }
            }
        }
    }

    /// The log shows `p` drawing with a spell or ability of `name`'s: the
    /// engine's resolving it draws, so it resolves, or has already drawn
    /// and waits on a later instruction's choice.
    fn drawn_by(&mut self, p: PlayerId, name: &str, count: u32) -> Followed {
        let source = self.permanent_name(&log::Card::new(name))?;
        let named = |game: &Game, c: &CardId| game.card(*c).is_some_and(|t| t.name == source);
        // Whether a line of the game activates an ability of it (`theirs`).
        let logged = self.entries.iter().any(|e| {
            matches!(&e.event, Event::Activates(a)
                if matches!(&a.card, Object::Card(c) if c.name() == name))
        });
        let game = self.game();
        if game.resolving().is_some_and(|c| named(game, &c)) {
            return Ok(());
        }
        // Each object of its name on the stack as the line is reached, told
        // apart, and not their count: resolving one can put another of its
        // name there (Spiteful Visions's draw triggering its own "Whenever a
        // player draws a card"), which a count would take for the first
        // still waiting.
        let key = |o: &StackObject| match o {
            StackObject::Spell { card, .. } => (Some(*card), None),
            StackObject::Ability { seq, .. }
            | StackObject::Trigger { seq, .. }
            | StackObject::Speed { seq, .. } => (None, Some(*seq)),
        };
        let there: Vec<_> = game
            .stack()
            .iter()
            .filter(|o| match o {
                StackObject::Spell { card, .. }
                | StackObject::Ability { source: card, .. }
                | StackObject::Trigger { source: card, .. } => named(game, card),
                StackObject::Speed { .. } => false,
            })
            .map(key)
            .collect();
        let on_stack = |game: &Game| {
            game.stack()
                .iter()
                .filter(|o| there.contains(&key(o)))
                .count()
        };
        let mut waiting = on_stack(game);
        if waiting == 0 {
            // It resolved already, drawing as it went: the line is printed
            // after a choice it asked for first, a scry before the draw.
            if game.last_resolved().is_some_and(|c| named(game, &c)) {
                return Ok(());
            }
            // An ability that adds mana and draws was a mana ability on
            // MTGO when older logs were played, so they never show it
            // activated, where CR 605.1a now makes it none and it goes on
            // the stack (CR 405.1). When and for what its mana was spent,
            // no line says. A log that shows it activated anywhere was
            // played after, and a draw with none on the stack diverges.
            let theirs = !logged
                && game.permanents().iter().any(|(o, perm)| {
                    game.characteristics()[o].controller == p
                        && named(game, &perm.card)
                        && game.adds_mana_and_draws(*o)
                });
            if theirs {
                return Err(Stop::Unfollowed {
                    event: "a draw by an ability no line activates, a mana ability when the log was played".into(),
                    card: Some(source),
                });
            }
            return Err(Stop::Diverged(Divergence::Draw));
        }
        let before = game.player(p).hand().len();
        // Only until one of its name has resolved: of two Enchantress's
        // Presence triggers with an Argothian Enchantress trigger between
        // them, the line is the top one's draw. One of its name whose
        // instructions draw nothing can't be the line's, and the next of
        // its name is looked for: Kozilek, Butcher of Truth countered,
        // its shuffle trigger above its cast trigger's draw.
        while waiting > 0 && on_stack(self.game()) == waiting {
            // A choice of a spell above it that no line shows and none
            // after this one answers, a shock land Archdruid's Charm put
            // onto the battlefield, is made as `pass` makes it, with a way
            // back. One read from later lines would take them out of order,
            // so it stops the loop.
            // A search that reveals nothing is lineless too: a Profane
            // Tutor cast by suspend above Phyrexian Arena's draw finds a
            // card the log never shows, and `search` makes it with a way
            // back per card. One that reveals prints a line of its own,
            // before the draw's, so meeting it here is a divergence.
            let lineless = matches!(
                self.game().decision(),
                Decision::Priority { .. }
                    | Decision::Search { reveals: false, .. }
                    | Decision::PayOrEnterTapped { .. }
                    | Decision::RevealOrEnterTapped { .. }
            );
            if !lineless {
                break;
            }
            let game = self.game();
            let passed_over = game.stack().back().is_some_and(|o| match o {
                StackObject::Trigger { source, .. } | StackObject::Ability { source, .. } => {
                    named(game, source) && !game.top_may_draw()
                }
                StackObject::Spell { .. } | StackObject::Speed { .. } => false,
            });
            self.pass()?;
            if passed_over && on_stack(self.game()) + 1 == waiting {
                waiting -= 1;
                // Still resolving, asking a choice no line shows (Outcaster
                // Trailblazer's "add one mana of any color" above its draw
                // trigger): made as `pass` makes it, with a way back, to
                // the end of it, so neither its "may" nor its resolving is
                // taken for the draw.
                while self
                    .game()
                    .resolving()
                    .is_some_and(|c| named(self.game(), &c))
                {
                    self.pass()?;
                }
            }
        }
        // Decree of Justice's cycle trigger above its own draw: the
        // tokens a paid X makes are printed before the draw, so with the
        // draw reached it was declined (CR 118.12), and the draw is
        // followed on.
        if let Decision::MayPayX { card, .. } = self.game().decision() {
            if named(self.game(), &card) {
                self.act(Answer::May(false))?;
                let at = self.at;
                self.did(
                    at,
                    format!("declined {name}'s \"you may pay {{X}}\", whose tokens no line before its draw shows (CR 118.12)"),
                );
                return self.drawn_by(p, name, count);
            }
        }
        // "You may draw two additional cards": the line is the draw, so
        // the "may" was taken, as was "you may sacrifice this land. If
        // you do, draw a card.". A "may" of its name that draws nothing
        // (Ill-Timed Explosion's "Then you may discard two cards", asked
        // once its draw is made) is no draw's, and is left to the lines
        // after.
        let mut asks = false;
        if let Decision::May { card, .. } = self.game().decision() {
            if named(self.game(), &card) {
                if self.game().waiting_may().is_some_and(|then| {
                    then.iter().any(|e| matches!(e, lower::Effect::Draw { .. }))
                }) {
                    self.act(Answer::May(true))?;
                    // Reactor Raid's "You may sacrifice an artifact or
                    // creature. If you do, draw two cards.": the draw
                    // shows it paid, and which, the lines after it.
                    if let Decision::Sacrifice { .. } = self.game().decision() {
                        let at = self.at;
                        self.sacrifice_unprinted(at, &format!("for {name}'s draw"))?;
                    }
                    return Ok(());
                }
                asks = true;
            }
        }
        let game = self.game();
        let resolving = game.resolving().is_some_and(|c| named(game, &c));
        let drew = game.player(p).hand().len() >= before + count as usize;
        // Waiting on a "may" that draws nothing, the draw must be made.
        if (asks || !resolving) && !drew {
            return Err(Stop::Diverged(Divergence::Draw));
        }
        Ok(())
    }

    /// A card chosen from `p`'s revealed hand, and the hand the log shows:
    /// "discards [X]" and then "reveals their hand to [Duress], containing
    /// …" (the hand after the discard), or that reveal before the discard,
    /// "reveals their hand to [Revealing Eye]'s ability, containing …", or
    /// "reveals 5 cards with [Duress]: …" or, for a hand of one, "reveals
    /// [X] with [Duress]." (all of it, in either order), or the reveal
    /// alone when no card was chosen.
    /// The hand's hidden cards are named from them, and the engine's hand
    /// must have as many cards as the log's.
    fn hand_choice(&mut self, g: &log::Game, i: usize, p: PlayerId) -> Result<Next, Stop> {
        if let Decision::ChooseFromHand {
            then: lower::HandChoice::Exile(_) | lower::HandChoice::ExileUntilLeaves,
            ..
        } = self.game().decision()
        {
            return self.hand_exile(g, i, p);
        }
        let mut discarded: Option<String> = None;
        let mut revealed: Option<Vec<String>> = None;
        // Whether the reveal is the whole hand, the discarded card with it.
        let mut whole = false;
        let by = self.game().resolving().map(|c| self.name_of(c));
        let mut j = i;
        // A discard that pays for a cycling, "discards [X]." then "cycles
        // [X].", is that cost's and not the card chosen. Not any ability
        // activated next: a fetchland after Thoughtseize's discard is
        // the next line in game 944591328.
        let cycled = |j: usize, p: PlayerId, discards: &[Object]| {
            g.entries[j + 1..]
                .iter()
                .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }))
                .is_some_and(|e| match (&e.event, discards) {
                    (Event::Cycles { player, card }, [Object::Card(c)]) => {
                        self.seat(*player) == p && card.name() == c.name()
                    }
                    _ => false,
                })
        };
        while j < g.entries.len() {
            match &g.entries[j].event {
                Event::Discards { player, cards }
                    if self.seat(*player) == p && discarded.is_none() && !cycled(j, p, cards) =>
                {
                    match cards.as_slice() {
                        [Object::Card(c)] => discarded = Some(c.name().to_string()),
                        _ => {
                            return Err(Stop::Unfollowed {
                                event: "Discards".into(),
                                card: None,
                            })
                        }
                    }
                }
                Event::Reveals {
                    player,
                    cards,
                    how: how @ (log::Reveal::HandTo(_) | log::Reveal::Many { .. }),
                } if self.seat(*player) == p && revealed.is_none() => {
                    // Printed before the discard, the hand is as it was
                    // revealed, the card discarded in it: in every cached
                    // log, Cabal Therapy's, Persecute's and Revealing
                    // Eye's alike.
                    whole = matches!(how, log::Reveal::Many { .. }) || discarded.is_none();
                    revealed = Some(cards.iter().map(|c| c.name().to_string()).collect())
                }
                // A hand of one card, which Magic Online prints without
                // its count: "reveals [Disenchant] with [Duress]."
                Event::Reveals {
                    player,
                    cards,
                    how: log::Reveal::With(log::Source::Card(s)),
                } if self.seat(*player) == p
                    && revealed.is_none()
                    && cards.len() == 1
                    && by.as_deref() == Some(s.name()) =>
                {
                    whole = true;
                    revealed = Some(cards.iter().map(|c| c.name().to_string()).collect())
                }
                Event::Chat { .. } | Event::Watching { .. } => {}
                _ => break,
            }
            j += 1;
            if revealed.is_some() && discarded.is_some() {
                break;
            }
        }
        let Some(revealed) = revealed else {
            return Err(Stop::Unfollowed {
                event: "Discards without the hand revealed".into(),
                card: discarded,
            });
        };
        // A player who concedes with the choice to make leaves it unmade.
        let conceded = g.entries[j..]
            .iter()
            .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }))
            .is_some_and(|e| {
                matches!(
                    e.event,
                    Event::Concedes(_) | Event::LosesToInaction(_) | Event::OutOfTime(_)
                )
            });
        let names: Vec<String> = match (&discarded, whole) {
            (Some(d), true) => {
                // The discarded card first, so it is the one picked.
                let Some(at) = revealed.iter().position(|n| n == d) else {
                    return Err(Stop::Diverged(Divergence::NotInHand { card: d.clone() }));
                };
                let mut rest = revealed.clone();
                rest.remove(at);
                std::iter::once(d.clone()).chain(rest).collect()
            }
            _ => discarded.iter().cloned().chain(revealed).collect(),
        };
        let names = split_halves_once(names);
        let hand = self.game().player(p).hand().clone();
        if names.len() != hand.len() {
            return Err(Stop::Diverged(Divergence::HandSize {
                log: names.len(),
                engine: hand.len(),
            }));
        }
        let mut named: Vec<CardId> = Vec::new();
        for n in &names {
            let text = self.text(n)?;
            let game = self.game();
            let known = hand.iter().find(|c| {
                !named.contains(*c) && game.card(**c).is_some_and(|t| t.name == text.name)
            });
            let c = match known {
                Some(c) => *c,
                None => {
                    let Some(c) = hand
                        .iter()
                        .find(|c| !named.contains(*c) && game.card(**c).is_none())
                    else {
                        return Err(Stop::Diverged(Divergence::NotInHand { card: n.clone() }));
                    };
                    name_hidden(game, *c, text)?;
                    *c
                }
            };
            named.push(c);
        }
        let pick = discarded.as_ref().map(|_| named[0]);
        if pick.is_some() || !conceded {
            self.act(Answer::Pick(pick))?;
        }
        for k in i..j {
            self.did(
                k,
                "the hand revealed, and the card chosen from it (CR 701.20a)",
            );
        }
        Ok(Next::Line(j))
    }

    /// Line `i` reveals `p`'s hand to an instruction that exiles a card of
    /// it (Cruelclaw's Heist): the log lists the hand after the exile and
    /// never names the card, so the card exiled is the one of the hand the
    /// list leaves out (CR 701.20a, 701.13a), none if it lists them all.
    /// The listed cards are matched to the hand known cards first. Where a
    /// hidden card is left out, a known card of a listed name exiled
    /// instead would leave the same cards in hand, and the hidden card
    /// exiled may still be named anything a later line casts from exile,
    /// so that reading is no way back. Brain Maggot's and Kitesail
    /// Freebooter's exile "until" it leaves (CR 610.3) are logged
    /// otherwise: the list is the whole hand before the exile, so it must
    /// be as long as the hand, and with a card to choose it names none,
    /// which stops by name, unless the source has left already and nothing
    /// moves (CR 610.3b).
    fn hand_exile(&mut self, g: &log::Game, i: usize, p: PlayerId) -> Result<Next, Stop> {
        let mut j = i;
        let mut revealed = None;
        while j < g.entries.len() {
            match &g.entries[j].event {
                Event::Reveals {
                    player,
                    cards,
                    how: log::Reveal::HandTo(_),
                } if self.seat(*player) == p && revealed.is_none() => {
                    revealed = Some(cards.iter().map(|c| c.name().to_string()).collect());
                }
                Event::Chat { .. } | Event::Watching { .. } => {}
                _ => break,
            }
            j += 1;
        }
        let Some(revealed) = revealed else {
            return Err(Stop::Unfollowed {
                event: "Exiles from a hand never revealed".into(),
                card: None,
            });
        };
        let conceded = g.entries[j..]
            .iter()
            .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }))
            .is_some_and(|e| {
                matches!(
                    e.event,
                    Event::Concedes(_) | Event::LosesToInaction(_) | Event::OutOfTime(_)
                )
            });
        let names = split_halves_once(revealed);
        let hand = self.game().player(p).hand().clone();
        let until = matches!(
            self.game().decision(),
            Decision::ChooseFromHand {
                then: lower::HandChoice::ExileUntilLeaves,
                ..
            }
        );
        let after = !until && names.len() + 1 == hand.len();
        if names.len() != hand.len() && !after {
            return Err(Stop::Diverged(Divergence::HandSize {
                log: names.len(),
                engine: hand.len(),
            }));
        }
        let mut texts = Vec::new();
        for n in &names {
            texts.push(self.text(n)?);
        }
        // The listed names matched to the hand: each to a known card of
        // its name not yet matched, else to a hidden card, named as it.
        let matched = |game: &Game| -> Option<Vec<(CardId, Option<CardText>)>> {
            let mut out: Vec<(CardId, Option<CardText>)> = Vec::new();
            let taken =
                |out: &[(CardId, Option<CardText>)], c: &CardId| out.iter().any(|(x, _)| x == c);
            for t in &texts {
                let known = hand
                    .iter()
                    .find(|c| !taken(&out, c) && game.card(**c).is_some_and(|k| k.name == t.name));
                match known {
                    Some(c) => out.push((*c, None)),
                    None => {
                        let c = hand
                            .iter()
                            .find(|c| !taken(&out, c) && game.card(**c).is_none())?;
                        out.push((*c, Some(t.clone())));
                    }
                }
            }
            Some(out)
        };
        let Some(first) = matched(self.game()) else {
            let missing = names
                .iter()
                .find(|n| {
                    let game = self.game();
                    !hand
                        .iter()
                        .any(|c| game.card(*c).is_some_and(|k| &k.name == *n))
                })
                .cloned()
                .unwrap_or_else(|| names[0].clone());
            return Err(Stop::Diverged(Divergence::NotInHand { card: missing }));
        };
        let left = |m: &[(CardId, Option<CardText>)]| {
            hand.iter()
                .copied()
                .find(|c| !m.iter().any(|(x, _)| x == c))
        };
        let out = left(&first);
        for (c, t) in first {
            if let Some(t) = t {
                name_hidden(self.game(), c, t)?;
            }
        }
        // What the engine may exile: the card left out must be one, and
        // none left out means there was none (CR 608.2d).
        let Decision::ChooseFromHand { legal, .. } = self.game().decision() else {
            unreachable!("waiting on a card chosen from a hand")
        };
        if until && !legal.is_empty() {
            if !self.game().exile_until_source_left() {
                return Err(Stop::Unfollowed {
                    event: "a card exiled until its source leaves from a hand listed whole, \
                            which no line names"
                        .into(),
                    card: None,
                });
            }
            // CR 610.3b: the source gone, the card chosen doesn't move,
            // so which one it was is nothing the game keeps.
            if !conceded {
                self.act(Answer::Pick(Some(legal[0])))?;
            }
            for k in i..j {
                self.did(
                    k,
                    "the hand revealed, its source gone, nothing exiled (CR 610.3b)",
                );
            }
            return Ok(Next::Line(j));
        }
        match out {
            Some(c) if self.game().card(c).is_some() && !legal.contains(&c) => {
                return Err(Stop::Diverged(Divergence::LeftOut {
                    card: Some(self.name_of(c)),
                }));
            }
            None if !legal.is_empty() => {
                return Err(Stop::Diverged(Divergence::LeftOut { card: None }));
            }
            _ => {}
        }
        if !conceded {
            self.act(Answer::Pick(out))?;
        }
        let what = match out {
            Some(c) if self.game().card(c).is_some() => self.name_of(c),
            Some(_) => "a hidden card".into(),
            None => "nothing".into(),
        };
        for k in i..j {
            self.did(
                k,
                format!("the hand revealed, the card left out of it exiled: {what} (CR 701.13a)"),
            );
        }
        Ok(Next::Line(j))
    }

    /// Line `i` casts a card face down (CR 702.37c): which is the log's to
    /// hide, and a later line names it, as it is revealed leaving the
    /// battlefield or the stack (CR 708.9) or once it is turned face up.
    /// That card of the hand is cast, a hidden one named as it; with no
    /// line naming it, a hidden card stays hidden, the 2/2 being the same
    /// whatever it is.
    fn cast_face_down(&mut self, i: usize, p: PlayerId) -> Result<String, Stop> {
        let n = self.entries[..=i]
            .iter()
            .filter(|e| matches!(e.event, Event::CastsFaceDown { .. }))
            .count() as u32;
        let name = self.face_down_name(i, n)?;
        let what = name.clone().unwrap_or_else(|| "a hidden card".into());
        let turn = self.game().turn();
        while !self.game().stack().is_empty() && !self.resolves_later() {
            self.pass()?;
            if self.game().turn() != turn {
                break;
            }
        }
        // The card is looked for in the hand as the player gets priority,
        // not at the line: the line may come in their upkeep, before the
        // draw that brings it (an opponent's Rishadan Port activated then).
        let mut card = None;
        loop {
            if self.game().turn() != turn {
                return Err(Stop::Diverged(match card {
                    None => Divergence::NotInHand {
                        card: name.unwrap_or_else(|| "a card to cast face down".into()),
                    },
                    Some(_) => Divergence::NeverOffered {
                        what: format!("cast {what} face down"),
                    },
                }));
            }
            if let Decision::Priority { player, .. } = self.game().decision() {
                if player == p && card.is_none() {
                    card = match &name {
                        Some(name) => self.in_hand(p, name)?,
                        None => {
                            let game = self.game();
                            let hand = game.player(p).hand();
                            hand.iter().find(|c| game.card(**c).is_none()).copied()
                        }
                    };
                }
            }
            let game = self.game();
            if let (Decision::Priority { player, actions }, Some(c)) = (game.decision(), card) {
                if player == p && actions.contains(&Action::CastFaceDown(c)) {
                    break;
                }
                // One the engine runs no morph of is never offered.
                if player == p && game.card(c).is_some() {
                    if let Some(r) = game.refusal(c) {
                        return Err(Stop::Refused {
                            card: what,
                            node: r.node,
                            why: r.why,
                        });
                    }
                }
            }
            self.pass()?;
        }
        let card = card.expect("found before breaking");
        self.act(Answer::Act(Action::CastFaceDown(card)))?;
        let paid = self.aim_and_pay(i, &[], &what)?;
        self.face_down.insert(n, card);
        Ok(format!(
            "cast {what} face down as face-down creature #{n} (CR 702.37c), {paid}"
        ))
    }

    /// The card a later line names "face-down creature #`n`", cast face
    /// down at line `i`: the one it is revealed as, or once a line turns
    /// it face up, the first card with morph a line after that names.
    fn face_down_name(&mut self, i: usize, n: u32) -> Result<Option<String>, Stop> {
        let it = log::Hidden::FaceDown(n);
        let mut up = None;
        for (j, e) in self.entries.iter().enumerate().skip(i + 1) {
            match &e.event {
                Event::RevealsHidden { object, card, .. } if *object == it => {
                    return Ok(Some(card.name().to_string()));
                }
                Event::TurnsFaceUp { object, .. } if *object == it => {
                    up = Some(j);
                    break;
                }
                _ => {}
            }
        }
        let Some(j) = up else {
            return Ok(None);
        };
        let named: Vec<String> = self.entries[j + 1..]
            .iter()
            .flat_map(|e| e.event.cards())
            .filter(|c| !c.is_token())
            .map(|c| c.name().to_string())
            .collect();
        for name in named {
            if self.text(&name).is_ok_and(|t| has_morph(&t)) {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    /// The face-down permanent cast as "face-down creature #`n`" is revealed
    /// as `name` (CR 708.9): it is leaving the battlefield, so the stack
    /// resolves until it has.
    fn reveal_face_down(&mut self, n: u32, name: &str) -> Result<String, Stop> {
        let text = self.text(name)?;
        let Some(&card) = self.face_down.get(&n) else {
            return Err(Stop::Unfollowed {
                event: "RevealsHidden of a card not cast face down".into(),
                card: Some(name.to_string()),
            });
        };
        let turn = self.game().turn();
        let face_down = |game: &Game| {
            game.permanents()
                .values()
                .any(|p| p.card == card && p.face_down)
        };
        while face_down(self.game()) && !self.game().stack().is_empty() {
            self.pass()?;
            if self.game().turn() != turn {
                break;
            }
        }
        let game = self.game();
        if face_down(game) {
            return Err(Stop::Unfollowed {
                event: "RevealsHidden of a permanent still face down".into(),
                card: Some(name.to_string()),
            });
        }
        if game.card(card).is_none() {
            game.reveal(card, text.clone())
                .map_err(|_| Stop::Diverged(Divergence::NotInHand { card: name.into() }))?;
        }
        if game.card(card).is_none_or(|t| t.name != text.name) {
            return Err(Stop::Diverged(Divergence::NotInHand {
                card: name.to_string(),
            }));
        }
        Ok(format!(
            "face-down creature #{n} revealed as {name} as it left (CR 708.9)"
        ))
    }

    /// `p` turns "face-down creature #`n`" face up, any time they have
    /// priority (CR 702.37e, 116.2b): in response to what is on the stack,
    /// since the log shows it before what it answers resolves.
    fn turn_face_up(&mut self, i: usize, p: PlayerId, n: u32) -> Result<String, Stop> {
        let Some(&card) = self.face_down.get(&n) else {
            return Err(Stop::Unfollowed {
                event: "TurnsFaceUp of a card not cast face down".into(),
                card: None,
            });
        };
        let name = self.name_of(card);
        if name.is_empty() {
            return Err(Stop::Unfollowed {
                event: "TurnsFaceUp of a card no line names".into(),
                card: None,
            });
        }
        let turn = self.game().turn();
        let id = loop {
            let game = self.game();
            let id = game
                .permanents()
                .iter()
                .find(|(_, perm)| perm.card == card && perm.face_down)
                .map(|(id, _)| *id);
            // Cast face down on the line before, it is still a spell, and
            // only a permanent is turned face up: it resolves first (CR
            // 702.37c, 702.37e).
            if id.is_none() && game.turn() == turn && !game.stack().is_empty() {
                self.pass()?;
                continue;
            }
            let Some(id) = id.filter(|_| game.turn() == turn) else {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("turn {name} face up"),
                }));
            };
            if let Decision::Priority { player, actions } = game.decision() {
                if player == p && actions.contains(&Action::TurnFaceUp(id)) {
                    break id;
                }
                if player == p {
                    if let Some(r) = game.refusal(card) {
                        return Err(Stop::Refused {
                            card: name,
                            node: r.node,
                            why: r.why,
                        });
                    }
                }
            }
            self.pass()?;
        };
        self.act(Answer::Act(Action::TurnFaceUp(id)))?;
        let paid = self.aim_and_pay(i, &[], &name)?;
        Ok(format!("turned {name} face up (CR 702.37e), {paid}"))
    }

    /// What a line calls a permanent: a name, or the card cast face down
    /// as a "face-down creature #N".
    fn called(&mut self, o: &Object) -> Result<Called, Stop> {
        match o {
            Object::Card(c) => Ok(Called::Name(self.permanent_name(c)?)),
            Object::Hidden(log::Hidden::FaceDown(n)) => match self.face_down.get(n) {
                Some(c) => Ok(Called::FaceDown(*c)),
                None => Err(Stop::Unfollowed {
                    event: format!("face-down creature #{n} not cast face down"),
                    card: None,
                }),
            },
            _ => Err(Stop::Unfollowed {
                event: short(o),
                card: None,
            }),
        }
    }

    /// The card in `p`'s hand that is `name`, naming a hidden one if none
    /// is known to be.
    fn in_hand(&mut self, p: PlayerId, name: &str) -> Result<Option<CardId>, Stop> {
        let text = self.text(name)?;
        let game = self.game();
        let hand = game.player(p).hand().clone();
        if let Some(c) = hand
            .iter()
            .find(|c| game.card(**c).is_some_and(|t| t.name == text.name))
        {
            return Ok(Some(*c));
        }
        let Some(c) = hand.iter().find(|c| game.card(**c).is_none()) else {
            return Ok(None);
        };
        name_hidden(game, *c, text)?;
        Ok(Some(*c))
    }

    /// The card of `p`'s named `name` played or cast from exile with a
    /// permission to (Escape to the Wilds's, CR 611.2a) or from their
    /// hand: the log never says which. A known card of the name is taken,
    /// from exile first; otherwise a hidden exiled card is named, its
    /// player playing what they would otherwise lose first, and a hidden
    /// card of their hand named instead is a way back. With a known one in
    /// hand, a hidden exiled card named is the way back. Each way back
    /// names a card that is taken by name when the line is followed again.
    /// A land is looked for only among cards it may be played from exile
    /// as (CR 116.2a, 601.3: a permission to cast plays none).
    fn exiled_or_in_hand(
        &mut self,
        p: PlayerId,
        name: &str,
        land: bool,
    ) -> Result<Option<CardId>, Stop> {
        let text = self.text(name)?;
        let game = self.game.as_ref().expect("set up");
        let exiled: Vec<CardId> = if land {
            game.may_play_lands(p).collect()
        } else {
            game.may_play(p).collect()
        };
        let hand: Vec<CardId> = game.player(p).hand().iter().copied().collect();
        let called = |c: &CardId| game.card(*c).is_some_and(|t| t.name == text.name);
        let hidden = |c: &CardId| game.card(*c).is_none();
        if let Some(c) = exiled.iter().find(|c| called(c)) {
            return Ok(Some(*c));
        }
        let (taken, other) = match (
            hand.iter().find(|c| called(c)),
            exiled.iter().find(|c| hidden(c)),
            hand.iter().find(|c| hidden(c)),
        ) {
            (Some(h), e, _) => (*h, e.map(|e| (*e, "exile"))),
            (None, Some(e), h) => (*e, h.map(|h| (*h, "their hand"))),
            (None, None, Some(h)) => (*h, None),
            (None, None, None) => return Ok(None),
        };
        if let Some((c, from)) = other {
            let mut game = self.game().clone();
            if name_hidden(&mut game, c, text.clone()).is_ok() {
                self.checkpoints.push(Checkpoint {
                    game,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: vec![Retry::Take(format!("took {name} from {from}"))],
                    knew: self.knew(),
                    // Which it was changes only what is left in the hand.
                    back: Back::Cards,
                });
            }
        }
        if self.game().card(taken).is_none() {
            name_hidden(self.game(), taken, text)?;
        }
        Ok(Some(taken))
    }

    /// Whether a later line this turn shows the top of the stack resolving:
    /// a draw or a reveal "with" its card. A play before that line was made
    /// in response to it.
    fn resolves_later(&self) -> bool {
        let game = self.game.as_ref().expect("set up");
        let Some(top) = game.stack().back() else {
            return false;
        };
        let card = match top {
            StackObject::Spell { card, .. }
            | StackObject::Ability { source: card, .. }
            | StackObject::Trigger { source: card, .. } => *card,
            // No card's, so no line shows it drawing or revealing.
            StackObject::Speed { .. } => return false,
        };
        let Some(text) = game.card(card) else {
            return false;
        };
        let is = |s: &log::Source| matches!(s, log::Source::Card(c) if text.is_called(c.name()));
        self.entries
            .iter()
            .skip(self.at + 1)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
            .any(|e| match &e.event {
                Event::Draws { with: Some(s), .. } => is(s) && game.top_may_draw(),
                Event::Reveals {
                    how:
                        log::Reveal::With(s)
                        | log::Reveal::HandTo(s)
                        | log::Reveal::Many { with: s, .. },
                    ..
                } => is(s),
                _ => false,
            })
    }

    /// Pass priority until `p` may play or cast `name` from their hand,
    /// or from their graveyard by an alternative cost that allows it,
    /// within this turn, and say how. The stack resolves first, down to
    /// what a later line shows resolving, unless the play targets a spell
    /// on it: the log doesn't say when a spell resolved, and a play that
    /// answers one targets it or comes before its result.
    fn offered(
        &mut self,
        p: PlayerId,
        name: &str,
        kind: Kind,
        respond: bool,
        answers: bool,
        mode: Option<Modes>,
    ) -> Result<Action, Stop> {
        // The face the line names, a two-faced card's back by its name;
        // a prepare spell's copy, cast for its mana cost, has that face
        // alone (CR 723.3c).
        let text = self.text(name)?;
        let side = match (text.layout(), kind) {
            (Some(TwoFaced::Prepare), Kind::Cast(Route::ManaCost)) => Side::Front,
            _ => text.side_named(name),
        };
        let turn = self.game().turn();
        // A card the engine runs that names a card on the stack targets
        // that spell if it can target spells, and otherwise names the
        // permanent the spell becomes.
        let respond = answers
            || respond
                && match self.find(p, name, kind)? {
                    Some(c) => {
                        self.game().refusal(c).is_some() || self.game().targets_the_stack(c, mode)
                    }
                    None => true,
                };
        if !respond {
            while !self.game().stack().is_empty() && !self.resolves_later() {
                self.pass()?;
                if self.game().turn() != turn {
                    break;
                }
            }
        }
        // A spell its caster casts in their own turn's beginning phase with
        // nothing to answer is cast in their main phase, where the log
        // never says the turn has got to: Dark Ritual's mana is gone by
        // then if cast in the draw step. Cast earlier only if what follows
        // needs it.
        let game = self.game.as_ref().expect("set up");
        if matches!(kind, Kind::Cast(_))
            && game.active() == p
            && game.step_now() < Step::PrecombatMain
            && game.stack().is_empty()
            && self.early != Some(self.at)
        {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Early],
                knew: self.knew(),
                back: Back::Unplayable,
            });
            while self.game().step_now() < Step::PrecombatMain && self.game().turn() == turn {
                self.pass()?;
            }
        }
        // Likewise one cast in combat with nothing to answer may have been
        // cast after it, the log never saying the turn got to its second
        // main phase: Dark Ritual for the Phyrexian Arena cast next.
        let game = self.game.as_ref().expect("set up");
        let fighting = (Step::BeginningOfCombat..=Step::EndOfCombat).contains(&game.step_now());
        if matches!(kind, Kind::Cast(_))
            && game.active() == p
            && fighting
            && game.stack().is_empty()
        {
            if self.late == Some(self.at) {
                while self.game().step_now() < Step::PostcombatMain && self.game().turn() == turn {
                    self.pass()?;
                }
            } else {
                let game = self.game().clone();
                self.checkpoints.push(Checkpoint {
                    game,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: vec![Retry::Late],
                    knew: self.knew(),
                    back: Back::Unplayable,
                });
            }
        }
        let mut seen = None;
        loop {
            let game = self.game();
            if game.turn() != turn {
                let Some(c) = seen else {
                    return Err(Stop::Diverged(Divergence::NotInHand {
                        card: name.to_string(),
                    }));
                };
                // A card the engine never offers may be one it refuses by
                // name, such as one with no mana cost (CR 118.6).
                if let Some(r) = game.refusal_of(c, side) {
                    return Err(Stop::Refused {
                        card: name.to_string(),
                        node: r.node,
                        why: r.why,
                    });
                }
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("{} {name}", kind.verb()),
                }));
            }
            if let Decision::Priority { player, .. } = game.decision() {
                if player == p {
                    if let Some(c) = self.find(p, name, kind)? {
                        seen = Some(c);
                        // Asked after naming it: a hidden card isn't offered.
                        let Decision::Priority { actions, .. } = self.game().decision() else {
                            unreachable!("naming a card changes no decision")
                        };
                        let wanted =
                            actions.iter().copied().find(|a| match (kind, side, a) {
                                (Kind::Land, Side::Front, Action::PlayLand(x))
                                | (Kind::Land, Side::Back, Action::PlayBack(x))
                                | (Kind::Cast(Route::ManaCost), Side::Front, Action::Cast(x))
                                | (Kind::Cast(Route::ManaCost), Side::Back, Action::CastBack(x))
                                | (
                                    Kind::Cast(Route::Alternative(_)),
                                    Side::Front,
                                    Action::CastAlternative(x, _),
                                )
                                | (
                                    Kind::Cast(Route::FromGraveyard),
                                    Side::Front,
                                    Action::Cast(x),
                                )
                                | (
                                    Kind::Cast(Route::Plotted),
                                    Side::Front,
                                    Action::CastPlotted(x),
                                )
                                | (
                                    Kind::Cast(Route::Permitted),
                                    Side::Front,
                                    Action::CastPermitted(x, ..),
                                )
                                | (
                                    Kind::Cast(Route::Escape),
                                    Side::Front,
                                    Action::CastEscape(x, ..),
                                ) => *x == c,
                                _ => false,
                            });
                        // Two permanents' permissions to cast it are a
                        // choice the log never shows: which one was used
                        // decides what the other still allows this turn.
                        let permissions = actions
                            .iter()
                            .filter(|a| matches!(a, Action::CastPermitted(x, ..) if *x == c))
                            .count();
                        if kind == Kind::Cast(Route::Permitted) && permissions > 1 {
                            return Err(Stop::Unfollowed {
                                event: "Casts from the graveyard by one of several permissions"
                                    .into(),
                                card: Some(name.to_string()),
                            });
                        }
                        // Two permanents' grants of escape are a choice the
                        // log never shows either, and their costs may differ.
                        let grants = actions
                            .iter()
                            .filter(|a| matches!(a, Action::CastEscape(x, ..) if *x == c))
                            .count();
                        if kind == Kind::Cast(Route::Escape) && grants > 1 {
                            return Err(Stop::Unfollowed {
                                event:
                                    "Casts from the graveyard by one of several grants of escape"
                                        .into(),
                                card: Some(name.to_string()),
                            });
                        }
                        if let Some(a) = wanted {
                            return Ok(a);
                        }
                        // One it refuses is never offered: no waiting for
                        // the turn to end.
                        if let Some(r) = self.game().refusal_of(c, side) {
                            return Err(Stop::Refused {
                                card: name.to_string(),
                                node: r.node,
                                why: r.why,
                            });
                        }
                        // Nor one it has no such alternative cost for.
                        if let Kind::Cast(Route::Alternative(from)) = kind {
                            if !self.game().alternatives(c).contains(&from) {
                                return Err(Stop::Unfollowed {
                                    event: "Casts other than from hand for its mana cost".into(),
                                    card: Some(name.to_string()),
                                });
                            }
                        }
                    }
                }
            }
            self.pass()?;
        }
    }

    /// Cast the line's spell by `route`: the card offered, its targets
    /// and its cost paid. What paid it, said.
    #[allow(clippy::too_many_arguments)]
    fn cast_by(
        &mut self,
        i: usize,
        cast: &log::Cast,
        name: &str,
        p: PlayerId,
        route: Route,
        optional: Optional,
        on_stack: bool,
        answers: bool,
    ) -> Result<String, Stop> {
        // CR 601.2b, 700.2a: the mode, which the line or the "Chosen
        // mode:" line after it says, and whose targets say whether it
        // answers a spell on the stack.
        let mode = self.mode_said(i, cast, name)?;
        let cast_it = self.offered(p, name, Kind::Cast(route), on_stack, answers, mode)?;
        self.alternative_beside = match cast_it {
            Action::Cast(c) => matches!(self.game().decision(), Decision::Priority { actions, .. }
                if actions.iter().any(|a| matches!(a, Action::CastAlternative(d, _) if *d == c))),
            _ => false,
        };
        self.act(Answer::Act(cast_it))?;
        if let Decision::Mode { modes, card, .. } = self.game().decision() {
            let k = mode.ok_or_else(|| {
                Stop::Diverged(Divergence::Unlogged {
                    what: format!("the mode of {name}"),
                })
            })?;
            // Every mode of a card whose entwine is carried and never
            // offered (CR 702.42a): that entwine, refused by name.
            let entwine = self
                .game()
                .dormant(card)
                .iter()
                .find(|d| d.starts_with("entwine"))
                .cloned();
            if let (false, Some(node)) = (modes.contains(&k), entwine) {
                return Err(Stop::Refused {
                    card: name.to_string(),
                    node,
                    why: "its modes are all chosen, by an entwine the game can't run yet".into(),
                });
            }
            if !modes.contains(&k) {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("{k} of {name}"),
                }));
            }
            self.act(Answer::Mode(k))?;
        }
        // CR 702.180b: which creature its harmonize tapped, if any, which
        // no line read yet says.
        if let Decision::Harmonize { .. } = self.game().decision() {
            return Err(Stop::Unfollowed {
                event: "a spell cast for its harmonize cost".into(),
                card: Some(name.to_string()),
            });
        }
        // CR 601.2b, 702.174a: the line says whether its gift was
        // promised, and to whom.
        let gift = cast.gift.map(|q| self.seat(q));
        match self.game().decision() {
            Decision::Gift { .. } => self.act(Answer::Gift(gift))?,
            _ if gift.is_some() => {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("promise the gift of {name}"),
                }))
            }
            _ => {}
        }
        // CR 702.194b: whether it was cast using teamwork, which no line
        // read yet says. A kicker or buyback the line says, of a card with
        // neither, still diverges first.
        if let d @ (Decision::Teamwork { .. } | Decision::PayOptional { .. }) =
            self.game().decision()
        {
            if optional.kicked || optional.bought_back {
                let paid = if optional.kicked { "kick" } else { "buy back" };
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("{paid} {name}"),
                }));
            }
            // CR 118.8b: nor whether its optional additional cost was
            // paid.
            let event = match d {
                Decision::Teamwork { .. } => "a spell with teamwork",
                _ => "a spell with an optional additional cost",
            };
            return Err(Stop::Unfollowed {
                event: event.into(),
                card: Some(name.to_string()),
            });
        }
        // CR 601.2b: the line says whether its kicker was paid. A kicker
        // whose cost the engine's state can't pay is as never offered.
        match self.game().decision() {
            Decision::Kicker { .. }
                if optional.kicked
                    && matches!(
                        self.game().clone().step(Answer::Kick(true)),
                        Err(Rejected::Illegal(_))
                    ) =>
            {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("kick {name}, whose kicker cost can't be paid"),
                }))
            }
            Decision::Kicker { .. } => self.act(Answer::Kick(optional.kicked))?,
            _ if optional.kicked => {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("kick {name}"),
                }))
            }
            _ => {}
        }
        // CR 601.2b, 702.27a: and whether its buyback was.
        match self.game().decision() {
            Decision::Buyback { .. } => self.act(Answer::Buyback(optional.bought_back))?,
            _ if optional.bought_back => {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("buy back {name}"),
                }))
            }
            _ => {}
        }
        // CR 601.2b: whether an additional cost was paid with the mana it
        // offers instead, which no line says: stopped by name rather than
        // guessed.
        if let Decision::Instead { .. } = self.game().decision() {
            return Err(Stop::Unfollowed {
                event: "an additional cost that may be paid with mana instead".into(),
                card: Some(name.to_string()),
            });
        }
        // CR 601.2b: X is announced after the optional costs.
        // CR 107.3a: an {X} in its mana cost, the X the line prints.
        if let Decision::AnnounceX { .. } = self.game().decision() {
            let Some(x) = cast.x else {
                return Err(Stop::Unfollowed {
                    event: "Casts without the X its cost announces".into(),
                    card: Some(name.to_string()),
                });
            };
            self.act(Answer::X(x))?;
        }
        let paid = self.aim_and_pay(i, &cast.targets, name)?;
        // Blazing Shoal's X, which the card its cost exiled set.
        let card = match cast_it {
            Action::Cast(c)
            | Action::CastAlternative(c, _)
            | Action::CastPermitted(c, ..)
            | Action::CastEscape(c, ..) => Some(c),
            _ => None,
        };
        let engine_x = self.game().stack().iter().find_map(|o| match o {
            StackObject::Spell { card: c, x, .. } if Some(*c) == card => *x,
            _ => None,
        });
        // A spell with no X set and the log printing one (an {X} spell
        // cast without paying it) is no disagreement: what reads its X
        // refuses (`Game::amount`).
        if let (Some(log), Some(engine)) = (cast.x, engine_x) {
            if log != engine {
                return Err(Stop::Diverged(Divergence::X { log, engine }));
            }
        }
        let paid = if optional.bought_back {
            format!("bought back (CR 702.27a), {paid}")
        } else {
            paid
        };
        Ok(if optional.kicked {
            format!("kicked (CR 702.33d), {paid}")
        } else {
            paid
        })
    }

    /// The mode of modal activated ability `activation`, of the card
    /// called `name`, that its line `a` says: the one text it quotes after
    /// "choosing", or, quoting none, its text, which must be one of the
    /// ability's bullets. A line saying none of them, or a mode the engine
    /// doesn't offer, stops the replay by name.
    fn ability_mode(
        &mut self,
        activation: &Activation,
        a: &log::Activation,
        modes: &[u8],
        name: &str,
    ) -> Followed {
        let game = self.game();
        let Ability::Unread(n) = activation.ability else {
            unreachable!("only an unread ability is activated")
        };
        let card = game.permanents()[&activation.source].card;
        let Some(text) = game.ability_text(card, n).map(str::to_string) else {
            return Err(Stop::Unfollowed {
                event: "a modal activated ability no Oracle line prints".into(),
                card: Some(name.to_string()),
            });
        };
        let k = match a.modes.as_slice() {
            [one] => bullet_said(&text, one),
            [] => bullet_said(&text, &a.ability),
            _ => None,
        }
        .ok_or_else(|| Stop::Unfollowed {
            event: "the mode of a modal activated ability no line says".into(),
            card: Some(name.to_string()),
        })?;
        let Some(k) = u8::try_from(k).ok().filter(|k| modes.contains(k)) else {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("mode {} of {name}'s activated ability", k + 1),
            }));
        };
        self.act(Answer::AbilityMode(k))
    }

    /// The modes of the card called `name` the log says were chosen, by
    /// their indexes among the card's "•" lines: quoted on the cast line,
    /// or on the "Chosen mode:" lines right after it that say one of its
    /// modes, which are then followed. The log may cut a mode's text short
    /// with "...", which must then begin exactly one. `None` if no mode is
    /// said or one said matches none; a mode said twice is no choice of
    /// modes (CR 700.2d).
    fn mode_said(&mut self, i: usize, cast: &log::Cast, name: &str) -> Result<Option<Modes>, Stop> {
        let text = self.text(name)?.rules_text();
        let which = |said: &str| bullet_said(&text, said);
        // A "Chosen mode:" line after the cast that says none of its modes
        // is another object's, left to be followed on its own.
        let after: Vec<usize> = self.entries[i + 1..]
            .iter()
            .map_while(|e| match &e.event {
                Event::ChosenMode(m) => which(m),
                _ => None,
            })
            .collect();
        let ks: Vec<usize> = if cast.modes.is_empty() {
            after.clone()
        } else {
            match cast
                .modes
                .iter()
                .map(|m| which(m))
                .collect::<Option<Vec<usize>>>()
            {
                Some(ks) => ks,
                None => return Ok(None),
            }
        };
        if ks.is_empty() {
            return Ok(None);
        }
        let distinct: BTreeSet<usize> = ks.iter().copied().collect();
        if distinct.len() != ks.len() {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("a mode of {name} chosen twice"),
            }));
        }
        if cast.modes.is_empty() {
            for j in i + 1..=i + after.len() {
                self.consumed.insert(j);
                self.did(j, "a mode chosen as the spell before it was cast");
            }
        }
        Ok(ks
            .into_iter()
            .map(u8::try_from)
            .collect::<Result<Vec<u8>, _>>()
            .ok()
            .and_then(Modes::of))
    }

    /// The card of `p`'s named `name` where `kind` casts or plays it from:
    /// their graveyard for flashback or a card's own permission, otherwise their hand, naming a
    /// hidden card of it if none is known to be.
    fn find(&mut self, p: PlayerId, name: &str, kind: Kind) -> Result<Option<CardId>, Stop> {
        // CR 903.8: a commander of theirs in the command zone is cast from
        // there, and no other card of a Commander deck shares its name
        // (CR 903.5b).
        if kind == Kind::Cast(Route::ManaCost) {
            let text = self.text(name)?;
            let game = self.game();
            if let Some(c) = game.command().iter().find(|c| {
                game.owner(**c) == p && game.card(**c).is_some_and(|t| t.name == text.name)
            }) {
                return Ok(Some(*c));
            }
        }
        if kind == Kind::Cast(Route::Plotted) {
            let text = self.text(name)?;
            let game = self.game();
            return Ok(game.plotted().map(|(c, _)| c).find(|c| {
                game.owner(*c) == p && game.card(*c).is_some_and(|t| t.name == text.name)
            }));
        }
        // A prepare spell is cast only as a prepared permanent's copy of
        // it in exile (CR 723.3, 723.3c). One named as a card of its own
        // too (Scheming Silvertongue's Sign in Blood) may be either, which
        // the log doesn't say: the copy first, and, going back, a card in
        // hand, since only what follows tells them apart (a hand of
        // another size, a "prepares" line the permanent prepared already
        // couldn't have, CR 723.3a).
        if kind == Kind::Cast(Route::ManaCost) {
            let text = self.text(name)?;
            let game = self.game();
            let copies: Vec<CardId> = game
                .prepared(p)
                .into_iter()
                .filter(|c| game.card(*c).is_some_and(|t| t.name == name))
                .collect();
            // Which permanent the cast unprepared is a choice the log
            // never shows, and decides which copy is left.
            if copies.len() > 1 {
                return Err(Stop::Unfollowed {
                    event: "Casts one of several prepared copies of a spell".into(),
                    card: Some(name.to_string()),
                });
            }
            let prepare_spell =
                text.layout() == Some(TwoFaced::Prepare) && text.side_named(name) == Side::Back;
            if prepare_spell {
                return Ok(copies.first().copied());
            }
            if let [copy] = copies.as_slice() {
                if self.from_hand != Some(self.at) {
                    let copy = *copy;
                    let game = self.game().clone();
                    self.checkpoints.push(Checkpoint {
                        game,
                        entry: self.at,
                        trace: self.trace.len(),
                        resume: self.at,
                        others: vec![Retry::FromHand],
                        knew: self.knew(),
                        back: Back::Any,
                    });
                    return Ok(Some(copy));
                }
            }
        }
        // An adventurer card on an adventure is cast from exile before one
        // in hand: the log doesn't say which, and a player who sent it on
        // one cast it from there (CR 716.3d).
        if kind == Kind::Cast(Route::ManaCost) {
            let text = self.text(name)?;
            let game = self.game();
            if text.side_named(name) == Side::Front {
                if let Some(c) = game
                    .adventuring(p)
                    .find(|c| game.card(*c).is_some_and(|t| t.name == text.name))
                {
                    return Ok(Some(c));
                }
            }
        }
        if matches!(kind, Kind::Land | Kind::Cast(Route::ManaCost))
            && self.game().may_play(p).next().is_some()
        {
            return self.exiled_or_in_hand(p, name, kind == Kind::Land);
        }
        if !matches!(
            kind,
            Kind::Cast(
                Route::Alternative(CastFrom::Graveyard)
                    | Route::FromGraveyard
                    | Route::Permitted
                    | Route::Escape
            )
        ) {
            return self.in_hand(p, name);
        }
        let text = self.text(name)?;
        let game = self.game();
        let graveyard = game.player(p).graveyard().clone();
        if let Some(c) = graveyard
            .iter()
            .find(|c| game.card(**c).is_some_and(|t| t.name == text.name))
        {
            return Ok(Some(*c));
        }
        // One no one named there, which the log names as it is cast.
        let Some(c) = graveyard.iter().find(|c| game.card(**c).is_none()) else {
            return Ok(None);
        };
        name_hidden(game, *c, text)?;
        Ok(Some(*c))
    }

    /// Pass priority until `p` may activate an ability of a permanent named
    /// `name` they control, within this turn, as `offered` does for a
    /// play. Which of its abilities is the one the engine offers: a card
    /// whose abilities it offers more than one of isn't followed yet.
    fn activation(
        &mut self,
        p: PlayerId,
        name: &str,
        said: &str,
        paid: Option<&str>,
        respond: bool,
    ) -> Result<Activation, Stop> {
        // A token has no card to look up: its text is the one the engine
        // made it with (CR 111.3), found by the name the log gives it, a
        // double-faced token's by the face up (an Incubator, CR 701.53b).
        let text = if log::Card::new(name).is_token() {
            let game = self.game();
            let Some(t) = game.permanents().values().find_map(|perm| {
                game.card(perm.card)
                    .filter(|t| t.name == name || game.face_name(perm.card) == Some(name))
            }) else {
                return Err(Stop::Unfollowed {
                    event: "Activates of a card not on the battlefield".into(),
                    card: Some(name.to_string()),
                });
            };
            t.clone()
        } else {
            self.text(name)?
        };
        let turn = self.game().turn();
        // An ability of a card in no zone the engine activates from yet: a
        // companion's put into a hand (CR 702.139c), a card's in a
        // graveyard.
        let game = self.game.as_ref().expect("set up");
        // A companion's is never a permanent's, whatever the stack holds.
        let companion = text
            .rules_text()
            .lines()
            .any(|l| l.starts_with("Companion"));
        // "discards [Sokenzan, Crucible of Defiance]." then "activates an
        // ability of [Sokenzan, Crucible of Defiance]": the card discarded
        // to pay for its own ability, which works from a hand (channel),
        // whatever the stack holds. Only a card whose own text has a cost
        // discarding "this card": one discarded for a "Discard a card:"
        // ability may be paying for a permanent of its name the engine
        // lost, and that is looked for.
        let discards_itself = text.rules_text().lines().any(|l| {
            l.split_once(':')
                .is_some_and(|(cost, _)| cost.contains("Discard this card"))
        });
        let discarded_itself = discards_itself
            && self.entries[..self.at]
                .iter()
                .rev()
                .find(|e| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }))
                .is_some_and(|e| {
                    matches!(&e.event, Event::Discards { player: q, cards }
                    if self.seat(*q) == p
                        && matches!(cards.as_slice(), [Object::Card(c)] if c.name() == name))
                });
        // Greater Gargadon's "Activate only if this card is suspended": a
        // card of its name the player has suspended in exile, its ability
        // there being one, whatever the stack holds (CR 702.62a).
        let suspended_itself =
            text.rules_text()
                .contains("Activate only if this card is suspended")
                && game.suspended().keys().any(|c| {
                    game.owner(*c) == p && game.card(*c).is_some_and(|t| t.name == text.name)
                });
        if !game
            .permanents()
            .values()
            .any(|perm| game.card(perm.card).is_some_and(|t| t.name == text.name))
            && (game.stack().is_empty() || companion || discarded_itself || suspended_itself)
        {
            return Err(Stop::Unfollowed {
                event: "Activates of a card not on the battlefield".into(),
                card: Some(name.to_string()),
            });
        }
        // A permanent spell of its name resolves first: its ability's
        // own later line ("draws a card with [Insolent Neonate]'s
        // ability") isn't the spell's.
        loop {
            let game = self.game();
            let cast = game.stack().iter().any(|o| {
                matches!(o, StackObject::Spell { card, .. }
                    if game.card(*card).is_some_and(|t| t.name == text.name))
            });
            if !cast || game.turn() != turn {
                break;
            }
            self.pass()?;
        }
        if !respond {
            while !self.game().stack().is_empty() && !self.resolves_later() {
                self.pass()?;
                if self.game().turn() != turn {
                    break;
                }
            }
        }
        loop {
            let game = self.game();
            let chars = game.characteristics();
            let named: Vec<CardId> = game
                .permanents()
                .iter()
                .filter(|(id, _)| chars[id].controller == p)
                .map(|(_, perm)| perm.card)
                .filter(|c| game.card(*c).is_some_and(|t| t.name == text.name))
                .collect();
            // An ability the engine never offers isn't waited for.
            let refused = named.iter().map(|c| game.activation_refusal(*c));
            let refused: Option<Vec<_>> = refused.collect();
            if let Some(r) = refused.and_then(|r| r.into_iter().next()) {
                return Err(Stop::Refused {
                    card: name.to_string(),
                    node: r.node,
                    why: r.why,
                });
            }
            if named.is_empty() || game.turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("activate {name}"),
                }));
            }
            if let Decision::Priority { player, actions } = game.decision() {
                if player == p {
                    let offered: Vec<Activation> = actions
                        .iter()
                        .filter_map(|a| match a {
                            Action::Activate(a)
                                if named.contains(&game.permanents()[&a.source].card) =>
                            {
                                Some(*a)
                            }
                            _ => None,
                        })
                        .collect();
                    // The line's text read more like one of the card's
                    // abilities the engine refuses than any it offers:
                    // that one, refused by name, never another of its
                    // abilities in its place (Blast Zone's "Destroy each
                    // nonland permanent" beside its "{X}{X}" one).
                    let text_of = |a: &Activation| match a.ability {
                        Ability::Unread(n) => {
                            game.ability_text(game.permanents()[&a.source].card, n)
                        }
                        _ => None,
                    };
                    let offered_best = offered
                        .iter()
                        .filter_map(text_of)
                        .map(|t| shared_words(said, t))
                        .max()
                        .unwrap_or(0);
                    if let Some(&c) = named.first() {
                        // Or at least as much like the card's ability that
                        // functions only in a graveyard as like any other
                        // of its activated abilities, offered now or not, of
                        // a card with more abilities than that
                        // (`activates_from_graveyard`): never another of
                        // its abilities in its place.
                        let best = |texts: Vec<&str>| {
                            texts
                                .into_iter()
                                .map(|t| shared_words(said, t))
                                .max()
                                // zero: a card with no such ability shares no words with the line.
                                .unwrap_or(0)
                        };
                        let from_graveyard = best(game.graveyard_ability_texts(c));
                        let elsewhere = best(game.elsewhere_ability_texts(c));
                        if from_graveyard > 0 && from_graveyard >= elsewhere {
                            return Err(Stop::Unfollowed {
                                event: "Activates an ability from a graveyard of a card with \
                                        abilities elsewhere"
                                    .into(),
                                card: Some(name.to_string()),
                            });
                        }
                        let refused = game
                            .refused_activations(c)
                            .into_iter()
                            .filter_map(|(n, r)| {
                                Some((shared_words(said, game.ability_text(c, n)?), r))
                            })
                            .max_by_key(|(score, _)| *score);
                        if let Some((score, r)) = refused {
                            if score > offered_best {
                                return Err(Stop::Refused {
                                    card: name.to_string(),
                                    node: r.node,
                                    why: r.why,
                                });
                            }
                        }
                    }
                    // A granted ability's text is the granter's, which no
                    // Oracle line of the card prints, so the line can't be
                    // told from it: never another in its place, offered or
                    // not (a station row or max speed the log's game has
                    // and the engine's doesn't yet).
                    if offered
                        .iter()
                        .any(|a| matches!(a.ability, Ability::Granted { .. }))
                        || named.iter().any(|c| game.grants_activated(*c))
                    {
                        return Err(Stop::Unfollowed {
                            event: "Activates an ability beside one granted".into(),
                            card: Some(name.to_string()),
                        });
                    }
                    if let Some(first) = offered.first() {
                        if offered.iter().all(|a| a.ability == first.ability) {
                            let first = *first;
                            return Ok(self.which_source(&offered, first.ability));
                        }
                        // Which of its abilities: the one whose text has
                        // the most of the words the log prints of it.
                        let score = |a: &Activation| {
                            let Ability::Unread(n) = a.ability else {
                                return 0;
                            };
                            let card = game.permanents()[&a.source].card;
                            game.ability_text(card, n)
                                .map_or(0, |t| shared_words(said, t))
                        };
                        let best = offered.iter().map(score).max().unwrap_or(0);
                        let mut top: Vec<&Activation> =
                            offered.iter().filter(|a| score(a) == best).collect();
                        // Of those, the one whose cost is the one paid.
                        if let Some(paid) = paid {
                            let costs = |a: &&Activation| {
                                let Ability::Unread(n) = a.ability else {
                                    return 0;
                                };
                                let card = game.permanents()[&a.source].card;
                                game.ability_text(card, n)
                                    .and_then(|t| t.split_once(": "))
                                    .map_or(0, |(cost, _)| shared_words(paid, cost))
                            };
                            let most = top.iter().map(costs).max().unwrap_or(0);
                            top.retain(|a| costs(a) == most);
                        }
                        if best == 0 || top.iter().any(|a| a.ability != top[0].ability) {
                            return Err(Stop::Unfollowed {
                                event: "Activates one of several abilities".into(),
                                card: Some(name.to_string()),
                            });
                        }
                        let ability = top[0].ability;
                        return Ok(self.which_source(&offered, ability));
                    }
                }
            }
            self.pass()?;
        }
    }

    /// The permanent of the name a counters line names with at least as
    /// many of those counters more than the log has shown on it, and the
    /// key it is counted by.
    fn counters_on_named(
        &mut self,
        counted: &log::Counted,
    ) -> Result<Option<(ObjectId, Counter)>, Stop> {
        let log::Target::Object(Object::Card(c)) = &counted.on else {
            return Err(Stop::Unfollowed {
                event: "PutsCounters".into(),
                card: None,
            });
        };
        let name = self.permanent_name(c)?;
        let kind = counter_kind(&counted.kind);
        let game = self.game.as_ref().expect("set up");
        Ok(game
            .permanents()
            .iter()
            .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.is_called(&name)))
            .map(|(id, _)| (*id, kind.clone()))
            .find(|key| {
                let shown = self.counted.get(key).copied().unwrap_or(0);
                game.counters_on(key.0, &key.1) >= shown + counted.count
            }))
    }

    /// Loyalty counters a line shows put by a spell or ability are that
    /// many more than its permanents have now, less those spells and
    /// abilities put this turn that no line has shown yet, not than
    /// earlier lines showed: a planeswalker enters with loyalty no line
    /// prints (CR 306.5b), and loyalty leaves as a loyalty ability's cost
    /// (CR 606.4) and as damage (CR 120.3c), so a count kept from earlier
    /// lines would find a line's counters there before what puts them
    /// resolved, or miss them after loyalty was spent. Those not shown
    /// yet are there when an earlier line resolved what put them, as
    /// "creates a Jace Token" resolves the ability that then puts
    /// loyalty counters on it, its next line.
    fn loyalty_from_now(&mut self, counters: &[log::Counted]) -> Result<(), Stop> {
        for counted in counters {
            let log::Target::Object(Object::Card(c)) = &counted.on else {
                continue;
            };
            if counter_kind(&counted.kind) != Counter::loyalty() {
                continue;
            }
            let name = self.permanent_name(c)?;
            let game = self.game.as_ref().expect("set up");
            let now: Vec<((ObjectId, Counter), u32)> = game
                .permanents()
                .iter()
                .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.is_called(&name)))
                .map(|(id, _)| {
                    let key = (*id, Counter::loyalty());
                    let now = game.counters_on(*id, &Counter::loyalty());
                    (key, now.saturating_sub(self.unshown_loyalty(*id)))
                })
                .collect();
            self.counted.extend(now);
        }
        Ok(())
    }

    /// The loyalty counters spells and abilities put on `o` since the
    /// last line that began an action that no line has shown: those this
    /// line may report. Counters put before it that no line showed aren't
    /// this line's to explain.
    fn unshown_loyalty(&self, o: ObjectId) -> u32 {
        let game = self.game.as_ref().expect("set up");
        let (turn, shown) = &self.loyalty_shown;
        let shown = match *turn == game.turn() {
            // zero: an entry is made as a line first shows one.
            true => shown.get(&o).copied().unwrap_or(0),
            // zero: no line this turn has shown any.
            false => 0,
        };
        let put = game.loyalty_put(o);
        let LoyaltyLines { turn, since, .. } = &self.loyalty_lines;
        let since = match *turn == game.turn() {
            // zero: an entry is made as the first counter is put this turn.
            true => since.get(&o).copied().unwrap_or(0),
            // zero: the action began in an earlier turn, and the counts
            // start again each turn.
            false => 0,
        };
        put.saturating_sub(since).min(put.saturating_sub(shown))
    }

    /// As line `i` begins, if it begins an action.
    fn loyalty_line(&mut self, i: usize, entry: &Entry) {
        use Event::*;
        let action = matches!(
            entry.event,
            TurnBegins(_)
                | Casts(_)
                | CastsFaceDown { .. }
                | Activates(_)
                | Trigger(_)
                | PlaysLand { .. }
                | Attacked { .. }
                | Blocks { .. }
                | Cycles { .. }
        );
        if !action || self.loyalty_lines.line == Some(i) {
            return;
        }
        let Some(game) = self.game.as_ref() else {
            return;
        };
        self.loyalty_lines = LoyaltyLines {
            line: Some(i),
            turn: game.turn(),
            since: game.loyalty_put_all(),
        };
    }

    fn loyalty_shown(&mut self, o: ObjectId, n: u32) {
        let turn = self.game().turn();
        if self.loyalty_shown.0 != turn {
            self.loyalty_shown = (turn, BTreeMap::new());
        }
        *self.loyalty_shown.1.entry(o).or_default() += n;
    }

    /// The permanents a counters line names, for `died_with`.
    fn named_permanents(&mut self, counters: &[log::Counted]) -> Result<Vec<ObjectId>, Stop> {
        let mut out = Vec::new();
        for counted in counters {
            let log::Target::Object(Object::Card(c)) = &counted.on else {
                continue;
            };
            let name = self.permanent_name(c)?;
            let game = self.game();
            out.extend(
                game.permanents()
                    .iter()
                    .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.is_called(&name)))
                    .map(|(id, _)| *id),
            );
        }
        Ok(out)
    }

    /// Whether each of the line's counters is on one of the `named`
    /// permanents that has since left the battlefield, as it last existed
    /// (CR 608.2h).
    fn died_with(&mut self, counters: &[log::Counted], named: &[ObjectId]) -> Result<bool, Stop> {
        let game = self.game();
        let gone: Vec<ObjectId> = named
            .iter()
            .copied()
            .filter(|o| !game.permanents().contains_key(o))
            .collect();
        if gone.is_empty() {
            return Ok(false);
        }
        for counted in counters {
            let kind = counter_kind(&counted.kind);
            let had = gone.iter().any(|o| {
                // zero: no line has shown counters of this kind on it yet.
                let shown = self.counted.get(&(*o, kind.clone())).copied().unwrap_or(0);
                self.game().counters_on(*o, &kind) >= shown + counted.count
            });
            if !had {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The permanent whose ability on top of the stack removes counters
    /// of the line's one kind from it, if the line's counters are on a
    /// card of its name.
    fn own_ability_on_top(&self, counters: &[log::Counted]) -> Option<ObjectId> {
        let [log::Counted {
            on: log::Target::Object(Object::Card(c)),
            kind,
            ..
        }] = counters
        else {
            return None;
        };
        let game = self.game.as_ref().expect("set up");
        let object = game.top_removes_its_own_counters(&counter_kind(kind))?;
        let perm = game.permanents().get(&object)?;
        game.card(perm.card)
            .is_some_and(|t| t.is_called(c.name()))
            .then_some(object)
    }

    /// That ability resolved, and the permanent with that many fewer
    /// counters of the kind, or gone with them (CR 608.2h): the counters
    /// the engine took off are the line's.
    fn removed_by_own_ability(&mut self, counters: &[log::Counted]) -> Followed {
        let object = self
            .own_ability_on_top(counters)
            .expect("matched in the guard");
        let [counted] = counters else {
            unreachable!("one count, matched in the guard")
        };
        let kind = counter_kind(&counted.kind);
        let before = self.game().counters_on(object, &kind);
        // Until that object has left the stack: what its resolving puts
        // on it (Awoken Horror's trigger, as Thing in the Ice transforms)
        // is the next line's.
        let height = self.game().stack().len();
        let top = self.game().stack().back().cloned();
        let turn = self.game().turn();
        // A choice it asks as it resolves (Lattice-Blade Mantis's "you
        // may remove") is answered as `pass` answers it, before the
        // counters are looked at.
        while self.game().stack().get(height - 1) == top.as_ref()
            || !matches!(self.game().decision(), Decision::Priority { .. })
        {
            if self.game().turn() != turn {
                break;
            }
            self.pass()?;
        }
        let after = self.game().counters_on(object, &kind);
        if before < counted.count || before - counted.count != after {
            let name = match &counted.on {
                log::Target::Object(Object::Card(c)) => c.name().to_string(),
                _ => unreachable!("a card, matched in the guard"),
            };
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!(
                    "{} {} counter(s) off {name}, from {before} to {after}",
                    counted.count, counted.kind
                ),
            }));
        }
        Ok(())
    }

    /// Line `i`, "P1 puts a poison counter on P2.": each player named
    /// has as many more poison counters as the line puts than the lines
    /// before it showed, once the combat damage of `by`'s attack this turn
    /// is dealt (CR 702.164c, 510.2). The turn goes on through its combat
    /// until they do, and never past it: poison the engine never gave, or
    /// more than this turn's lines show, is a divergence. A line of
    /// counters of another kind on a player is no line the engine follows.
    fn poison_line(&mut self, i: usize, by: log::Player, counters: &[log::Counted]) -> Followed {
        let mut wanted: BTreeMap<PlayerId, u32> = BTreeMap::new();
        for c in counters {
            let log::Target::Player(q) = &c.on else {
                unreachable!("only lines of counters on players")
            };
            if c.kind != "poison" {
                return Err(Stop::Unfollowed {
                    event: format!("{} counters on a player", c.kind),
                    card: None,
                });
            }
            *wanted.entry(self.seat(*q)).or_default() += c.count;
        }
        // The poison each line shows on `p`.
        let shown = |e: &Entry, p: PlayerId| -> u32 {
            let Event::PutsCounters { counters, .. } = &e.event else {
                // zero: a line putting no counters shows no poison.
                return 0;
            };
            counters
                .iter()
                .filter(|c| c.kind == "poison")
                .filter(|c| matches!(c.on, log::Target::Player(q) if self.seat(q) == p))
                .map(|c| c.count)
                .sum()
        };
        // What the lines before showed, all followed in order, and what
        // those after it this turn will.
        let mut most: BTreeMap<PlayerId, u32> = BTreeMap::new();
        for (p, n) in wanted.iter_mut() {
            *n += self.entries[..i].iter().map(|e| shown(e, *p)).sum::<u32>();
            let after: u32 = self.entries[i + 1..]
                .iter()
                .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
                .map(|e| shown(e, *p))
                .sum();
            most.insert(*p, *n + after);
        }
        let diverged = |what: String| Err(Stop::Diverged(Divergence::NeverOffered { what }));
        let by = self.seat(by);
        let game = self.game();
        if by != game.active() || game.attacks().is_empty() {
            return diverged(
                "poison counters but from the attacking player's combat damage".into(),
            );
        }
        let turn = game.turn();
        while let Some((q, n)) = wanted
            .iter()
            .find(|(q, n)| self.game().player(**q).poison() < **n)
            .map(|(q, n)| (*q, *n))
        {
            let game = self.game();
            if game.turn() != turn || game.step_now() >= Step::EndOfCombat {
                return diverged(format!(
                    "{n} poison counters on player {} (it has {})",
                    q.0,
                    game.player(q).poison()
                ));
            }
            self.pass()?;
        }
        for (q, n) in &most {
            let has = self.game().player(*q).poison();
            if has > *n {
                return diverged(format!(
                    "no more than {n} poison counters on player {} this turn (it has {has})",
                    q.0
                ));
            }
        }
        self.did(i, "the poison counters are on them");
        Ok(())
    }

    /// Line `i`, "P1 puts two energy counters on P1.": each player named
    /// has gotten as much energy this game as the lines up to it show,
    /// once what is on the stack this turn resolves that far (CR 107.14).
    /// Energy the engine gave and no line shows, or more than they show,
    /// is a divergence.
    fn energy_line(&mut self, i: usize, counters: &[log::Counted]) -> Followed {
        let mut wanted: BTreeMap<PlayerId, u32> = BTreeMap::new();
        for c in counters {
            let log::Target::Player(q) = &c.on else {
                unreachable!("only lines of counters on players")
            };
            wanted.insert(self.seat(*q), 0);
        }
        // Only these lines: the other ways a log shows energy
        // (`GainsEnergy`, `ReturnsForEnergy`) stop the replay by name, and
        // any that comes to be followed must be counted here too.
        for e in &self.entries[..=i] {
            let Event::PutsCounters { counters, .. } = &e.event else {
                continue;
            };
            for c in counters.iter().filter(|c| c.kind == "energy") {
                if let log::Target::Player(q) = &c.on {
                    if let Some(n) = wanted.get_mut(&self.seat(*q)) {
                        *n += c.count;
                    }
                }
            }
        }
        self.until_made(|g| {
            wanted
                .iter()
                .all(|(q, n)| g.player(*q).energy_gotten() >= *n)
        })?;
        for (q, n) in &wanted {
            let has = self.game().player(*q).energy_gotten();
            if has != *n {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!(
                        "{n} energy counters gotten by player {} this game (it has {has})",
                        q.0
                    ),
                }));
            }
        }
        self.did(i, "the energy counters are on them (CR 107.14)");
        Ok(())
    }

    /// What of a counters line isn't on the battlefield yet, if anything.
    fn counters_missing(&mut self, counters: &[log::Counted]) -> Result<Option<String>, Stop> {
        for counted in counters {
            if self.counters_on_named(counted)?.is_none() {
                let name = match &counted.on {
                    log::Target::Object(Object::Card(c)) => c.name().to_string(),
                    _ => String::new(),
                };
                return Ok(Some(format!(
                    "{} {} counters on {name}",
                    counted.count, counted.kind
                )));
            }
        }
        Ok(None)
    }

    /// Whether line `i`, a counter line no permanent of `player`'s can
    /// pay a mana ability with any more this turn (Wall of Roots's
    /// "Activate only once each turn."), comes right after the same line
    /// followed as such a mana ability, by the same player, with nothing
    /// but chat between. Real logs show it (two Walls of Roots and three
    /// lines, then the spell they paid for), and the replay can't tell
    /// why: MTGO says it lets no Wall of Roots be activated while a cost
    /// is paid, so it is no mana ability reversed with an abandoned spell
    /// (CR 734.1). It may also be the engine missing a permanent the game
    /// had. So the replay stops there by name, not as a divergence of the
    /// engine's rules, and never follows it.
    fn counter_mana_repeated(
        &self,
        i: usize,
        player: log::Player,
        counters: &[log::Counted],
    ) -> bool {
        let [counted] = counters else {
            return false;
        };
        if counted.count != 1 {
            return false;
        }
        let last = self.entries[..i]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, e)| !matches!(e.event, Event::Chat { .. } | Event::Watching { .. }));
        matches!(
            last,
            Some((k, Entry { event: Event::PutsCounters { player: q, counters: c }, .. }))
                if *q == player && c == counters && self.counter_mana_lines.contains(&k)
        )
    }

    /// A line putting one counter on a permanent of `p`'s whose mana
    /// ability costs that counter: the ability activated now, if `p` has
    /// priority, the first mana it offers taken. The permanent whose it
    /// was, if it was.
    fn counter_mana(
        &mut self,
        p: PlayerId,
        counters: &[log::Counted],
    ) -> Result<Option<ObjectId>, Stop> {
        self.counter_cost_mana(p, counters, false)
    }

    /// As `counter_mana`, for a counter put on (`removes` false) or taken
    /// off (Gemstone Mine's mining counter) as a mana ability's cost.
    fn counter_cost_mana(
        &mut self,
        p: PlayerId,
        counters: &[log::Counted],
        removes: bool,
    ) -> Result<Option<ObjectId>, Stop> {
        let [counted] = counters else {
            return Ok(None);
        };
        let log::Target::Object(Object::Card(c)) = &counted.on else {
            return Ok(None);
        };
        if counted.count != 1 {
            return Ok(None);
        }
        let name = self.permanent_name(c)?;
        let kind = counter_kind(&counted.kind);
        let offered = |game: &Game| -> Vec<ManaActivation> {
            let Decision::Priority { player, actions } = game.decision() else {
                return Vec::new();
            };
            if player != p {
                return Vec::new();
            }
            actions
                .into_iter()
                .filter_map(|a| match a {
                    Action::Mana(m) => {
                        let cost = if removes {
                            game.mana_removes(&m)
                        } else {
                            game.mana_counter(&m)
                        };
                        (cost.as_ref() == Some(&kind)
                            && game
                                .card(game.permanents()[&m.source].card)
                                .is_some_and(|t| t.is_called(&name)))
                        .then_some(m)
                    }
                    _ => None,
                })
                .collect()
        };
        // In another's turn, or with them to act, they pass to `p` first:
        // a mana ability is activated with priority (CR 605.3a).
        let game = self.game.as_ref().expect("set up");
        if offered(game).is_empty() {
            let theirs =
                matches!(game.decision(), Decision::Priority { player, .. } if player != p);
            let mut passed = game.clone();
            if !theirs
                || passed.step(Answer::Act(Action::Pass)).is_err()
                || offered(&passed).is_empty()
            {
                return Ok(None);
            }
            self.act(Answer::Act(Action::Pass))?;
        }
        self.pass_to_main_for_next_cast(p)?;
        let mut mana = offered(self.game.as_ref().expect("set up"));
        if mana.is_empty() {
            return Ok(None);
        }
        // Which mana it made the log doesn't say: what the next spell
        // asks first, the rest gone back to.
        self.by_colour(p, &mut mana, |m| m.adds);
        if mana.len() > 1 {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                // A line of a counter put on is followed again, to count
                // it; one taken off is done, or another would be.
                resume: self.at + usize::from(removes),
                others: mana[1..]
                    .iter()
                    .map(|m| {
                        Retry::Answer(
                            Answer::Act(Action::Mana(*m)),
                            format!("made {} instead", m.adds),
                        )
                    })
                    .collect(),
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        self.act(Answer::Act(Action::Mana(mana[0])))?;
        self.counter_mana_lines.insert(self.at);
        Ok(Some(mana[0].source))
    }

    /// Which of the permanents of one name the line activates `ability`
    /// of, which the log can't say: one not activated this turn first,
    /// the others gone back to when a later play can't be made (a second
    /// Mishra's Factory animated, not the first again).
    fn which_source(&mut self, offered: &[Activation], ability: Ability) -> Activation {
        let turn = self.game().turn();
        let mut sources: Vec<Activation> = offered
            .iter()
            .filter(|a| a.ability == ability)
            .copied()
            .collect();
        let activated = if self.activated.0 == turn {
            self.activated.1.clone()
        } else {
            Vec::new()
        };
        sources.sort_by_key(|a| activated.contains(&a.source));
        let k = match self.pick {
            Some((at, k)) if at == self.at && k < sources.len() => k,
            _ => {
                if sources.len() > 1 {
                    let game = self.game().clone();
                    self.checkpoints.push(Checkpoint {
                        game,
                        entry: self.at,
                        trace: self.trace.len(),
                        resume: self.at,
                        others: (1..sources.len()).map(Retry::Pick).collect(),
                        knew: self.knew(),
                        back: Back::Unplayable,
                    });
                }
                0
            }
        };
        let chosen = sources[k];
        if self.activated.0 != turn {
            self.activated = (turn, Vec::new());
        }
        self.activated.1.push(chosen.source);
        chosen
    }

    /// Which colours the lands the log shows `p` playing this match make:
    /// each basic land type's (CR 305.6: a Taiga makes {R} and {G}), and
    /// the mana symbols in its text, as Scryfall's colour identity has
    /// them (CR 903.4).
    fn colours_made(&mut self, p: PlayerId) -> [bool; 5] {
        let colours = [
            crate::model::Color::White,
            crate::model::Color::Blue,
            crate::model::Color::Black,
            crate::model::Color::Red,
            crate::model::Color::Green,
        ];
        let mut made = [false; 5];
        for land in self.lands[p.0 as usize].clone() {
            if let Ok(text) = self.text(&land) {
                let subtypes = text.type_line.split('—').nth(1).unwrap_or("");
                for (k, c) in colours.iter().enumerate() {
                    let basic = BASIC_LAND_TYPES[k];
                    made[k] |= text.identity.contains(c)
                        || subtypes.split_whitespace().any(|t| t == basic);
                }
            }
        }
        made
    }

    /// Answer a search the log doesn't show the result of. The log says
    /// when a search fails (`FailsToFind`), so this one found a card; which
    /// card isn't said, so the replay chooses, as it chooses a payment, and
    /// goes back to choose again if a later spell can't be paid for. The
    /// candidates are the library's known cards, then a hidden card named
    /// as each basic land, the colours the player's spells this game need
    /// most first, then each land the log shows the player playing in the
    /// match, then each card it shows them casting or playing later this
    /// game, or a permanent of theirs triggering or activated. Last, as a hypothesis, a real land the log never names that
    /// the filter matches, of those legal in the game's format
    /// (`UnseenLand`), the ones making the colours the player's spells
    /// need most first, at most `UNSEEN_TRIES` of them. The engine checks
    /// each matches what was searched for.
    fn search(
        &mut self,
        p: PlayerId,
        filter: &crate::lower::CardFilter,
        goes: crate::lower::Goes,
        known: Vec<CardId>,
        hidden: usize,
    ) -> Followed {
        let enters = goes.enters();
        let mut tries: Vec<(Answer, String)> = Vec::new();
        for c in known {
            let name = self
                .game()
                .card(c)
                .map(|t| t.name.clone())
                .unwrap_or_default();
            tries.push((Answer::Find(Found::Card(c)), format!("found {name}")));
        }
        let game = self.game.as_ref().expect("set up");
        let hidden_card = game
            .player(p)
            .library()
            .iter()
            .copied()
            .find(|c| game.card(*c).is_none());
        // A permanent of theirs a later line shows triggering or
        // activated that no line ever casts or plays came from somewhere
        // the log doesn't show, a search among the ways: one the engine
        // won't let this search find is reason to doubt the search, not
        // to say no line names what it found.
        let mut unexplained = BTreeSet::new();
        if let Some(c) = hidden_card.filter(|_| hidden > 0) {
            let demand = self.demand[p.0 as usize];
            let mut basics: Vec<(usize, &str)> = BASIC_LAND_TYPES.into_iter().enumerate().collect();
            // A colour the player's spells need that no land the log shows
            // them playing makes was most likely fetched: Goblins casting
            // Tranquil Domain off Mountains, Rishadan Port and a Wooded
            // Foothills found its Forest. Going back to the search later
            // instead can take more retries than the replay has.
            let made = self.colours_made(p);
            basics
                .sort_by_key(|(k, _)| (demand[*k] == 0 || made[*k], std::cmp::Reverse(demand[*k])));
            // Then what the player casts or plays later this game, which
            // came from their library if a tutor found it.
            let later: Vec<String> = self
                .entries
                .iter()
                .skip(self.at)
                .filter_map(|e| match &e.event {
                    Event::Casts(c) if self.seat(c.player) == p => match &c.card {
                        Object::Card(c) => Some(c.name().to_string()),
                        _ => None,
                    },
                    Event::PlaysLand {
                        player,
                        card: Object::Card(c),
                    } if self.seat(*player) == p => Some(c.name().to_string()),
                    // A permanent of theirs that triggers or is activated
                    // later and was never cast or played: Valakut, found
                    // by Hour of Promise, shown only by its triggers.
                    Event::Trigger(t) if self.seat(t.player) == p => match &t.source {
                        log::Source::Card(c) => Some(c.name().to_string()),
                        log::Source::Named(_) => None,
                    },
                    // A companion's put names a card from outside the
                    // game (CR 702.139a).
                    Event::Activates(a)
                        if self.seat(a.player) == p && companion_put(a).is_none() =>
                    {
                        match &a.card {
                            Object::Card(c) => Some(c.name().to_string()),
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .collect();
            let mut names: Vec<String> = Vec::new();
            // The lands seen played in the match: theirs, then their
            // opponent's.
            let others = (0..self.lands.len())
                .filter(|q| *q != p.0 as usize)
                .flat_map(|q| &self.lands[q]);
            let seen = self.lands[p.0 as usize].iter().chain(others).cloned();
            for n in basics
                .into_iter()
                .map(|(_, n)| n.to_string())
                .chain(std::iter::once("Wastes".to_string()))
                .chain(seen)
                .chain(later)
            {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            let mut unseen: Vec<&UnseenLand> = self
                .unseen_lands
                .iter()
                .filter(|l| !self.mentioned.contains(&l.name) && !names.contains(&l.name))
                .collect();
            unseen.sort_by_key(|l| {
                let need: u32 = (0..5).filter(|k| l.makes[*k]).map(|k| demand[k]).sum();
                (std::cmp::Reverse(need), l.name.clone())
            });
            let mut tried = 0;
            for l in unseen {
                if tried == UNSEEN_TRIES {
                    break;
                }
                let Ok(text) = self.text(&l.name) else {
                    continue;
                };
                // Only one the filter matches is worth asking the engine,
                // which checks it again.
                if crate::lower::printed(&text).is_ok_and(|c| filter.matches(&c)) {
                    names.push(l.name.clone());
                    tried += 1;
                }
            }
            let arrived: BTreeSet<&str> = self
                .entries
                .iter()
                .filter_map(|e| match &e.event {
                    Event::Casts(c) if self.seat(c.player) == p => match &c.card {
                        Object::Card(c) => Some(c.name()),
                        _ => None,
                    },
                    Event::PlaysLand {
                        player,
                        card: Object::Card(c),
                    } if self.seat(*player) == p => Some(c.name()),
                    _ => None,
                })
                .collect();
            unexplained.extend(
                self.entries
                    .iter()
                    .skip(self.at)
                    .filter_map(|e| match &e.event {
                        Event::Trigger(t) if self.seat(t.player) == p => match &t.source {
                            log::Source::Card(c) => Some(c.name()),
                            log::Source::Named(_) => None,
                        },
                        Event::Activates(a) if self.seat(a.player) == p => match &a.card {
                            Object::Card(c) => Some(c.name()),
                            _ => None,
                        },
                        _ => None,
                    })
                    .filter(|n| !arrived.contains(n))
                    .map(str::to_string),
            );
            // A permanent later lines show acting that no line casts or
            // plays is most likely what a search putting its find onto
            // the battlefield found, so it is tried first, the rest in
            // their order behind it: Hour of Promise finding a second
            // Valakut, shown only by six triggers where one would have
            // made four. So is a search putting it into a graveyard,
            // whose card something can return from there unseen: Goblin
            // Engineer's Chainsaw, never cast and later triggering. A card
            // found into a hand would still have to be cast or played to
            // act there.
            //
            // Then, for a find that enters, any permanent of theirs later
            // lines show triggering: how many triggers a land's entering
            // makes is how many of them there are, as two Valakuts each
            // triggering for one Cinder Glade show Hour of Promise found
            // both. And a find that enters with more of the basic land
            // types those permanents' text names comes first (a find into
            // a hand is named when a line plays it): Valakut's "five other
            // Mountains" is a Fabled Passage's Mountain, a Nature's Lore's
            // Stomping Ground. Going back through every earlier find for
            // the one combination that makes the count runs out of tries.
            let triggering: BTreeSet<String> = self
                .entries
                .iter()
                .skip(self.at)
                .filter_map(|e| match &e.event {
                    Event::Trigger(t) if self.seat(t.player) == p => match &t.source {
                        log::Source::Card(c) => Some(c.name().to_string()),
                        log::Source::Named(_) => None,
                    },
                    _ => None,
                })
                .collect();
            let mut counted: Vec<&str> = Vec::new();
            for n in &triggering {
                let Ok(text) = self.text(n) else { continue };
                let rules = text.rules_text();
                for t in BASIC_LAND_TYPES {
                    if names_land_type(&rules, t) && !counted.contains(&t) {
                        counted.push(t);
                    }
                }
            }
            let mut has: BTreeMap<String, usize> = BTreeMap::new();
            for n in &names {
                let Ok(text) = self.text(n) else { continue };
                let subtypes = text.type_line.split('—').nth(1).unwrap_or("");
                let k = counted
                    .iter()
                    .filter(|t| subtypes.split_whitespace().any(|s| s == **t))
                    .count();
                has.insert(n.clone(), k);
            }
            // A land the log never names stays the last explanation,
            // however it would count.
            names.sort_by_key(|n| {
                (
                    self.hypothesis(n),
                    goes != crate::lower::Goes::Elsewhere && !unexplained.contains(n),
                    enters && !triggering.contains(n),
                    std::cmp::Reverse(has.get(n).copied().filter(|_| enters)),
                )
            });
            for n in names {
                let Ok(text) = self.text(&n) else { continue };
                let did = if !self.hypothesis(&text.name) {
                    format!("found {n}, from the hidden library")
                } else {
                    format!("found {n}, from the hidden library, a land the log never names")
                };
                tries.push((Answer::Find(Found::Hidden(c, Box::new(text))), did));
            }
        }
        let mut legal = Vec::new();
        let mut refused = None;
        let mut unexplained_rejected = false;
        for (answer, did) in tries {
            match self.game().clone().step(answer.clone()) {
                Ok(_) => legal.push((answer, did)),
                Err(Rejected::Refused { card, refusal }) => {
                    refused.get_or_insert(Stop::Refused {
                        card,
                        node: refusal.node,
                        why: refusal.why,
                    });
                }
                Err(Rejected::Illegal(_)) => {
                    if let Answer::Find(Found::Hidden(_, text)) = &answer {
                        unexplained_rejected |= unexplained.contains(&text.name);
                    }
                }
            }
        }
        let Some(((first, did), rest)) = legal.split_first() else {
            if let Some(refused) = refused {
                return Err(refused);
            }
            // A hidden card no line names may be what it found (Ramosian
            // Sergeant's Rebel, never cast or activated after): the replay
            // has no name for it, and stops there by name. With every
            // card of the library known, none of them is; and with a
            // permanent later lines show unexplained refused as no match,
            // the engine's description may be what is wrong: either way
            // the engine disagrees with the log.
            if hidden_card.is_some() && hidden > 0 && !unexplained_rejected {
                let game = self.game();
                return Err(Stop::Unfollowed {
                    event: "a card found by a search that no line names".into(),
                    card: game
                        .resolving()
                        .and_then(|c| game.card(c))
                        .map(|t| t.name.clone()),
                });
            }
            return Err(Stop::Diverged(Divergence::Unfound));
        };
        // A land the log never names is the last explanation: tried only
        // once every other choice this turn has been, a spell or ability
        // made in response among them (Bloodstained Mire's Mountain, Grim
        // Lavamancer activated while Rishadan Port's ability waits).
        let is_hypothesis =
            |a: &Answer| matches!(a, Answer::Find(Found::Hidden(_, t)) if self.hypothesis(&t.name));
        let (named, unnamed): (Vec<_>, Vec<_>) = rest.iter().partition(|(a, _)| !is_hypothesis(a));
        let retries = |r: Vec<&(Answer, String)>| -> Vec<Retry> {
            r.into_iter()
                .map(|(a, d)| Retry::Answer(a.clone(), d.clone()))
                .collect()
        };
        if !unnamed.is_empty() {
            let turn_began = self.entries[..self.at]
                .iter()
                .rposition(|e| matches!(e.event, Event::TurnBegins(_)))
                .unwrap_or(0);
            let below = self
                .checkpoints
                .iter()
                .position(|cp| cp.entry >= turn_began)
                .unwrap_or(self.checkpoints.len());
            let game = self.game().clone();
            self.checkpoints.insert(
                below,
                Checkpoint {
                    game,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: retries(unnamed),
                    knew: self.knew(),
                    back: Back::Unplayable,
                },
            );
        }
        if !named.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: retries(named),
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        self.note_unseen(first);
        self.act(first.clone())?;
        let at = self.at;
        self.did(at, did.clone());
        Ok(())
    }

    /// Piles an opponent separates (Fact or Fiction's), which the log
    /// never shows, nor which one went to the hand: the first pile, which
    /// `Decision::ChoosePile`'s answer takes, is the first so many of the
    /// cards, two first, and a checkpoint goes back to try each other
    /// size if a later line shows the hand or graveyard otherwise
    /// (`Back::Cards`).
    /// Only the size is tried, so cards whose names are known are told
    /// apart only by their order.
    fn separate_piles(&mut self, cards: Vec<CardId>) -> Followed {
        let sizes: Vec<usize> = [2, 3, 1, 4, 5, 0]
            .into_iter()
            .filter(|k| *k <= cards.len())
            .collect();
        let others: Vec<Retry> = sizes[1..]
            .iter()
            .map(|k| {
                Retry::Answer(
                    Answer::Piles(cards[..*k].to_vec()),
                    format!("separated {k} of the {} into the pile taken", cards.len()),
                )
            })
            .collect();
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game,
            entry: self.at,
            trace: self.trace.len(),
            resume: self.at,
            others,
            knew: self.knew(),
            back: Back::Cards,
        });
        let first = sizes[0];
        self.act(Answer::Piles(cards[..first].to_vec()))?;
        let at = self.at;
        self.did(
            at,
            format!(
                "separated {first} of the {} into the pile taken",
                cards.len()
            ),
        );
        Ok(())
    }

    /// A choice among cards the log never shows (Impulse's look, Flare of
    /// Cultivation's land put onto the battlefield): the first, and when
    /// one is chosen and the cards' names differ, a checkpoint to go back
    /// and choose each other one if a later line can't be followed. Hidden
    /// cards are alike, so there is nothing to go back to among them.
    fn choose_among(&mut self, player: PlayerId, cards: Vec<CardId>, n: usize) -> Followed {
        // Stock Up's "Put two of them into your hand": which two of the
        // cards looked at (in any library, or exiled), the replay would
        // take first and never take back, so a later line showing
        // another would stop the game somewhere else than here. Sylvan
        // Library's two of its player's hand are left as they were: the
        // cards drawn are hidden, and hidden cards are alike to the log.
        // A stop for only a choice among named cards would be narrower.
        let hand = self.game().player(player).hand();
        if n > 1 && cards.len() > n && !cards.iter().all(|c| hand.contains(c)) {
            return Err(Stop::Unfollowed {
                event: format!("a choice of {n} of the cards looked at"),
                card: None,
            });
        }
        let names: Vec<Option<String>> = {
            let game = self.game();
            cards
                .iter()
                .map(|c| game.card(*c).map(|t| t.name.clone()))
                .collect()
        };
        let others: Vec<Retry> = cards
            .iter()
            .zip(&names)
            .skip(1)
            .filter_map(|(c, name)| match name {
                Some(name) if n == 1 && Some(name) != names[0].as_ref() => Some(Retry::Answer(
                    Answer::Choose(vec![*c]),
                    format!("chose {name}"),
                )),
                _ => None,
            })
            .collect();
        if !others.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others,
                knew: self.knew(),
                back: Back::Unplayable,
            });
        }
        self.act(Answer::Choose(cards[..n].to_vec()))
    }

    /// A search's card the log never names, found as a hypothesis, is
    /// recorded as one the replay relies on.
    fn note_unseen(&mut self, answer: &Answer) {
        if let Answer::Find(Found::Hidden(_, text)) = answer {
            if self.hypothesis(&text.name) {
                self.unseen.push(text.name.clone());
            }
        }
    }

    /// Whether a card is one of the lands the log never names, found only
    /// as a hypothesis.
    fn hypothesis(&self, name: &str) -> bool {
        !self.mentioned.contains(name) && self.unseen_lands.iter().any(|l| l.name == name)
    }

    /// A shock land's choice, which the log never shows: no line says
    /// life was paid, and life totals aren't printed. The replay doesn't
    /// pay, so the land enters tapped, unless that leaves a later spell
    /// that can't be paid for; then it goes back and pays. Paying is only
    /// ever chosen because something that follows needs it.
    fn pay_or_tap(&mut self, card: CardId, life: u32) -> Followed {
        let name = self
            .game()
            .card(card)
            .map(|t| t.name.clone())
            .unwrap_or_default();
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game,
            entry: self.at,
            trace: self.trace.len(),
            resume: self.at,
            others: vec![Retry::Answer(
                Answer::PayLife(true),
                format!("paid {life} life for {name} to enter untapped"),
            )],
            knew: self.knew(),
            back: Back::Unplayable,
        });
        self.act(Answer::PayLife(false))?;
        let at = self.at;
        self.did(at, format!("{name} enters tapped, no life paid"));
        Ok(())
    }

    /// The line after `p`'s next turn, from the line being followed, which
    /// may be the turn's that a choice resolves before (a trigger resolved
    /// lazily): how far a choice of theirs no line shows may explain a
    /// line of theirs that can't be followed (`Retry::Stop`).
    fn their_next_turn_ends(&self, p: PlayerId) -> usize {
        let mut p_turns = 0;
        self.entries
            .iter()
            .enumerate()
            .skip(self.at)
            .find(|(_, e)| match &e.event {
                Event::TurnBegins(t) if self.seat(t.active) == p => {
                    p_turns += 1;
                    false
                }
                Event::TurnBegins(_) => p_turns > 0,
                _ => false,
            })
            .map_or(self.entries.len(), |(k, _)| k)
    }

    /// Fortified Village's choice, which the log never shows: no line says
    /// a card was revealed. As for a shock land's, nothing is revealed,
    /// so it enters tapped, unless that leaves a later spell or play that
    /// can't be made; then it goes back and reveals. Any card the hand
    /// shows it may reveal makes the same game, since revealing moves and
    /// records nothing (CR 701.20b), so the first of them. With none, a
    /// card hidden in the hand is named as one it may reveal: each land
    /// the log shows its player playing in the match that the engine lets
    /// it reveal, every one a way back of its own, gone back to from any
    /// line that can't be followed, since the name decides what is left in
    /// the hand. The card may be one no line ever names, so a spell or
    /// play of theirs that can't be made by the end of their next turn
    /// stops at the Village by name once every way has failed there.
    fn reveal_or_tap(
        &mut self,
        p: PlayerId,
        card: CardId,
        legal: &[CardId],
        unsure: usize,
    ) -> Followed {
        let name = self.name_of(card);
        if let Some(c) = legal.first() {
            let shown = self.name_of(*c);
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Answer(
                    Answer::Pick(Some(*c)),
                    format!("revealed {shown} for {name} to enter untapped"),
                )],
                knew: self.knew(),
                back: Back::Unplayable,
            });
        } else if unsure > 0 {
            let until = self.their_next_turn_ends(p);
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Stop {
                    stop: Stop::Unfollowed {
                        event: "a card revealed from a hand that no line names".into(),
                        card: Some(name.clone()),
                    },
                    chooser: p,
                    // Made before the line being followed does what it
                    // says: a land play is answered as the next line is
                    // followed, which it may explain.
                    after: self.at.saturating_sub(1),
                    until,
                }],
                knew: self.knew(),
                back: Back::Any,
            });
            let lands = self.lands[p.0 as usize].clone();
            let game = self.game.as_ref().expect("set up");
            let hidden = game
                .player(p)
                .hand()
                .iter()
                .copied()
                .find(|c| game.card(*c).is_none())
                .expect("a hidden card in hand");
            for shown in lands {
                let text = self.text(&shown)?;
                let mut game = self.game().clone();
                if name_hidden(&mut game, hidden, text).is_err()
                    || game.step(Answer::Pick(Some(hidden))).is_err()
                {
                    continue;
                }
                self.checkpoints.push(Checkpoint {
                    game,
                    entry: self.at,
                    trace: self.trace.len(),
                    resume: self.at,
                    others: vec![Retry::Take(format!(
                        "revealed {shown}, a card the hand hid, for {name} to enter untapped"
                    ))],
                    knew: self.knew(),
                    back: Back::Any,
                });
            }
        }
        self.act(Answer::Pick(None))?;
        let at = self.at;
        self.did(at, format!("{name} enters tapped, no card revealed"));
        Ok(())
    }

    /// Which permanent a card entering as a copy copies (Vesuva's "You may
    /// have this land enter tapped as a copy of any land on the
    /// battlefield"), which the log never says: it shows only what the
    /// copy does after, by the name it then has, so one of each name is
    /// tried, the names a later line of the game shows first, then the
    /// player's own permanents first, and entering as itself last, each
    /// gone back to if a later line can't be followed.
    fn enter_as_copy(&mut self, p: PlayerId, card: CardId, of: &[ObjectId], may: bool) -> Followed {
        let game = self.game().clone();
        let chars = game.characteristics();
        let later: HashSet<&str> = self
            .entries
            .iter()
            .skip(self.at + 1)
            .flat_map(|e| e.event.cards())
            .map(|c| c.name())
            .collect();
        // A line saying a permanent of a name became prepared, the one
        // being followed (which resolved the copy) or the next, is this
        // one entering prepared as a copy of that name (CR 723.3a): that
        // name first, the rest still ways back.
        let prepared = self.entries[self.at..]
            .iter()
            .take(2)
            .find_map(|e| match &e.event {
                Event::Prepares { card, .. } => Some(card.name()),
                _ => None,
            });
        let mut seen = HashSet::new();
        let mut options: Vec<(bool, bool, bool, ObjectId, String)> = of
            .iter()
            .filter_map(|o| {
                let name = game.card(game.permanents()[o].card)?.name.clone();
                let theirs = chars[o].controller != p;
                let named = prepared.is_some_and(|n| {
                    game.card(game.permanents()[o].card)
                        .is_some_and(|t| t.is_called(n))
                });
                Some((!named, !later.contains(name.as_str()), theirs, *o, name))
            })
            .collect();
        options.sort();
        options.retain(|(.., name)| seen.insert(name.clone()));
        let own = self.name_of(card);
        let mut answers: Vec<(Answer, String)> = options
            .into_iter()
            .map(|(.., o, name)| {
                (
                    Answer::Copy(Some(o)),
                    format!("{own} entered as a copy of {name} (CR 707.5)"),
                )
            })
            .collect();
        if may || answers.is_empty() {
            answers.push((Answer::Copy(None), format!("{own} entered as itself")));
        }
        let (first, said) = answers.remove(0);
        if !answers.is_empty() {
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: answers
                    .into_iter()
                    .map(|(a, why)| Retry::Answer(a, why))
                    .collect(),
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(first)?;
        let at = self.at;
        self.did(at, said);
        Ok(())
    }

    /// "Pay 4 life or put the card on top of your library": the next line
    /// of `p`'s this turn not yet read that answers one, "kept a card."
    /// for the life paid or "put a card on top of …'s library." for not.
    fn pay_life_or(&mut self, p: PlayerId, card: CardId, ward: bool) -> Followed {
        let name = self.name_of(card);
        // A ward's life paid is never printed, only the spell or ability
        // countered when it isn't: not paid, with a checkpoint to go back
        // and pay if a later line can't be followed then (CR 702.21a), as
        // for a ward of mana.
        if ward {
            let mut paid = self.game().clone();
            paid.step(Answer::PayLife(true))
                .map_err(|_| Stop::Illegal {
                    what: "paying life for a ward".into(),
                })?;
            self.checkpoints.push(Checkpoint {
                game: paid,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Take(format!("paid life for {name}'s ward"))],
                knew: self.knew(),
                back: Back::Any,
            });
            self.act(Answer::PayLife(false))?;
            let at = self.at;
            self.did(
                at,
                format!("didn't pay life for {name}'s ward (CR 118.12a)"),
            );
            return Ok(());
        }
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| {
                if self.consumed.contains(&k) {
                    return None;
                }
                match &e.event {
                    Event::KeepsCards { player, count: 1 } if self.seat(*player) == p => {
                        Some((k, true))
                    }
                    Event::PutsInLibrary {
                        player,
                        cards: log::Moved::Unseen(1),
                        end: log::End::Top,
                        by: None,
                        ..
                    } if self.seat(*player) == p => Some((k, false)),
                    _ => None,
                }
            });
        let Some((k, pay)) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("whether life was paid for {name}"),
            }));
        };
        self.consumed.insert(k);
        self.act(Answer::PayLife(pay))
    }

    /// A "may" of `card`'s (CR 608.2d, 603.5). A "chooses to use" or
    /// "declines to use" line for it, from the line being followed to the
    /// end of the turn, says which; with none, the replay follows it and
    /// goes back to decline it if a later line can't then be followed, as
    /// it does for a payment: the log shows what the instruction did, or
    /// nothing at all (Goblin Lackey's).
    fn may(&mut self, card: CardId) -> Followed {
        let name = self.name_of(card);
        // CR 702.62a: a suspended card is cast if a line this turn casts
        // it, its targets that line's; otherwise it stays exiled.
        if self.game().may_cast_suspended() {
            let p = self.game().owner(card);
            let q = self.player_of(p);
            let cast = self
                .entries
                .iter()
                .enumerate()
                .skip(self.at)
                .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
                .find_map(|(k, e)| match &e.event {
                    Event::Casts(c)
                        if Some(c.player) == q
                            && !self.consumed.contains(&k)
                            && matches!(&c.card, Object::Card(x) if x.name() == name) =>
                    {
                        Some((k, c.targets.clone()))
                    }
                    _ => None,
                });
            let Some((k, targets)) = cast else {
                self.act(Answer::May(false))?;
                let at = self.at;
                self.did(at, format!("left {name} exiled, which no line casts"));
                return Ok(());
            };
            self.consumed.insert(k);
            self.act(Answer::May(true))?;
            let paid = self.aim_and_pay(k, &targets, &name)?;
            self.did(k, format!("cast {name} by suspend, {paid}"));
            return Ok(());
        }
        // CR 702.35a, 608.2g: a card madness exiled is cast as its
        // trigger resolves, so only by the line the replay resolved the
        // trigger to follow. Another card of its name in the hand could
        // be the one that line casts, so declining is a way back: the
        // card then in the graveyard, the line is followed as a cast from
        // the hand.
        if self.game().may_cast_madness() {
            let owner = self.game().owner(card);
            let q = self.player_of(owner);
            let at = self.at;
            let cast = match &self.entries[at].event {
                Event::Casts(c)
                    if Some(c.player) == q
                        && !self.consumed.contains(&at)
                        && matches!(&c.card, Object::Card(x) if x.name() == name) =>
                {
                    Some(c.targets.clone())
                }
                _ => None,
            };
            let Some(targets) = cast else {
                self.act(Answer::May(false))?;
                self.did(
                    at,
                    format!("put {name} into the graveyard from madness's exile, which this line doesn't cast"),
                );
                return Ok(());
            };
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: at,
                trace: self.trace.len(),
                resume: at,
                others: vec![Retry::Answer(
                    Answer::May(false),
                    format!("put {name} into the graveyard from madness's exile"),
                )],
                knew: self.knew(),
                back: Back::Any,
            });
            self.consumed.insert(at);
            self.act(Answer::May(true))?;
            // Gone from exile, or with no legal target, it isn't cast.
            if !self
                .game()
                .stack()
                .iter()
                .any(|o| matches!(o, StackObject::Spell { card: c, .. } if *c == card))
            {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: format!("casting {name} by madness"),
                }));
            }
            let paid = self.aim_and_pay(at, &targets, &name)?;
            self.did(at, format!("cast {name} by madness, {paid}"));
            return Ok(());
        }
        match self.game().waiting_may() {
            Some([lower::Effect::SacrificeChosen { .. }, ..]) => return self.may_sacrifice(card),
            Some([lower::Effect::CopySelf]) => return self.may_copy(card),
            _ => {}
        }
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                Event::UsesAbility { card: c, uses, .. }
                    if c.name() == name && !self.consumed.contains(&k) =>
                {
                    Some((k, *uses))
                }
                _ => None,
            });
        if let Some((k, uses)) = said {
            self.consumed.insert(k);
            return self.act(Answer::May(uses));
        }
        let game = self.game().clone();
        self.checkpoints.push(Checkpoint {
            game,
            entry: self.at,
            trace: self.trace.len(),
            resume: self.at,
            others: vec![Retry::Answer(
                Answer::May(false),
                format!("declined {name}'s \"may\""),
            )],
            knew: self.knew(),
            back: Back::Any,
        });
        self.act(Answer::May(true))?;
        let at = self.at;
        self.did(
            at,
            format!("followed {name}'s \"may\", which no line declines"),
        );
        Ok(())
    }

    /// "changes targets of [Chain of Vapor] to [Glowrider].", or "'s
    /// [Chain of Vapor] is removed from the stack because it has no legal
    /// targets." for a copy whose target was kept (CR 707.10c, 608.2b):
    /// the line the log prints for a copy of a spell `p` made, the only
    /// trace of the copy and of the price paid for it. Read from the line
    /// being followed until the next cast of a spell of that name, whose
    /// own copies its lines are, or the turn's end.
    fn copied_line(&self, p: PlayerId, name: &str) -> Option<usize> {
        let is = |s: &log::Source| match s {
            log::Source::Card(c) => c.name() == name,
            log::Source::Named(n) => n == name,
        };
        self.entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| {
                (*k == self.at || !matches!(&e.event, Event::TurnBegins(_)))
                    && !matches!(&e.event, Event::Casts(c)
                        if matches!(&c.card, Object::Card(x) if x.name() == name))
            })
            .find_map(|(k, e)| match &e.event {
                Event::ChangesTargets { player, spell, .. }
                    if self.seat(*player) == p
                        && spell.name() == name
                        && !self.consumed.contains(&k) =>
                {
                    Some(k)
                }
                Event::RemovedForNoTargets { player, spell }
                    if self.seat(*player) == p && is(spell) && !self.consumed.contains(&k) =>
                {
                    Some(k)
                }
                _ => None,
            })
    }

    /// Chain of Vapor's "may sacrifice a land of their choice. If the
    /// player does, they may copy this spell": the log prints neither the
    /// sacrifice nor the choice, only the copy's new target. A copy line
    /// shows it paid. Without one, it is declined: a land sacrificed for
    /// no copy shows only in lines after it that need the land gone,
    /// which then diverge and stop by name.
    fn may_sacrifice(&mut self, card: CardId) -> Followed {
        let name = self.name_of(card);
        let Decision::May { player, .. } = self.game().decision() else {
            unreachable!("waiting on a \"may\"")
        };
        // Springbloom Druid's "you may sacrifice a land. If you do,
        // search …", a sacrifice the log doesn't print either (Reactor
        // Raid's, 961756974): paid first, what follows "if you do" the
        // lines after it, and declining the way back; which permanent,
        // what those lines show.
        let copies = self
            .game()
            .waiting_may()
            .is_some_and(|then| then.iter().any(|e| matches!(e, lower::Effect::May(_, inner) if inner.as_slice() == [lower::Effect::CopySelf])));
        if !copies {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Answer(
                    Answer::May(false),
                    format!("declined {name}'s sacrifice"),
                )],
                knew: self.knew(),
                back: Back::Any,
            });
            self.act(Answer::May(true))?;
            let at = self.at;
            self.did(at, format!("paid {name}'s \"may\", which no line declines"));
            if let Decision::Sacrifice { .. } = self.game().decision() {
                self.sacrifice_unprinted(at, &format!("for {name}'s \"may\""))?;
            }
            return Ok(());
        }
        if self.copied_line(player, &name).is_some() {
            self.act(Answer::May(true))?;
            let at = self.at;
            self.did(
                at,
                format!("paid {name}'s \"may\", which its copy line shows"),
            );
            // The land and the copy are chosen now, before the copy's
            // line is read.
            if let Decision::Sacrifice { .. } = self.game().decision() {
                self.sacrifice_unprinted(at, &format!("for {name}'s copy"))?;
            }
            if let Some([lower::Effect::CopySelf]) = self.game().waiting_may() {
                return self.may_copy(card);
            }
            return Ok(());
        }
        self.act(Answer::May(false))?;
        let at = self.at;
        self.did(
            at,
            format!("declined {name}'s sacrifice, which no copy line shows"),
        );
        Ok(())
    }

    /// "they may copy this spell": copied only if a line shows the copy.
    /// Kept with its target unchanged, a copy of a spell whose only
    /// target has gone does nothing (CR 608.2b), as declining does.
    fn may_copy(&mut self, card: CardId) -> Followed {
        let name = self.name_of(card);
        let Decision::May { player, .. } = self.game().decision() else {
            unreachable!("waiting on a \"may\"")
        };
        match self.copied_line(player, &name) {
            Some(k) => {
                self.consumed.insert(k);
                self.act(Answer::May(true))
            }
            None => {
                self.act(Answer::May(false))?;
                let at = self.at;
                self.did(at, format!("didn't copy {name}, which no line shows"));
                Ok(())
            }
        }
    }

    /// Pass, answering what `pass` answers, until line `i` has been read
    /// ahead for a choice, within the turn: whether it was.
    fn until_consumed(&mut self, i: usize) -> Result<bool, Stop> {
        let turn = self.game().turn();
        while !self.consumed.contains(&i) {
            let game = self.game();
            let passing = game.turn() == turn
                && match game.decision() {
                    Decision::Priority { .. } => !game.stack().is_empty(),
                    d @ Decision::Sacrifice { .. } => self.each_sacrifice_unprinted(&d),
                    Decision::May { .. }
                    | Decision::ChooseName { .. }
                    | Decision::FromOutside { .. }
                    | Decision::ChooseCreatureType { .. }
                    | Decision::ChooseMana { .. }
                    | Decision::ChooseColor { .. }
                    | Decision::ChooseDamageSource { .. }
                    | Decision::CollectEvidence { .. }
                    | Decision::ChangeTarget { .. }
                    | Decision::PayUnless { .. }
                    | Decision::MayPayX { .. }
                    | Decision::PayEnergy { .. }
                    | Decision::FlipCoin { .. }
                    | Decision::PayLifeOr { .. }
                    | Decision::Surveil { .. }
                    | Decision::Reveal { .. }
                    | Decision::RevealUntil { .. }
                    | Decision::ChooseAmong { .. }
                    | Decision::ChooseMatching { .. }
                    | Decision::ExileOnePerType { .. }
                    | Decision::SeparatePiles { .. }
                    | Decision::ChoosePile { .. }
                    | Decision::ExileFromHand { .. }
                    | Decision::CastFromHand { .. }
                    | Decision::UntapUpTo { .. }
                    | Decision::Blight { .. }
                    | Decision::TopOrBottom { .. }
                    | Decision::Arrange { .. }
                    | Decision::Targets { .. }
                    | Decision::Order { .. }
                    | Decision::TriggerMode { .. }
                    | Decision::Search { .. }
                    | Decision::DiscardToEnter { .. }
                    | Decision::DiscardUnless { .. }
                    | Decision::SacrificeUnless { .. }
                    | Decision::ReturnUnless { .. }
                    | Decision::PayOrEnterTapped { .. }
                    | Decision::RevealOrEnterTapped { .. }
                    | Decision::EnterAsCopy { .. } => true,
                    _ => false,
                };
            if !passing {
                return Ok(false);
            }
            self.pass()?;
        }
        Ok(true)
    }

    /// Cards of `p`'s library a resolving instruction reveals, which no
    /// one had named: the log's "reveals [X] with [Dark Confidant]'s
    /// ability" lines, from the line being followed to the end of the
    /// turn, name them in order.
    fn reveal(&mut self, p: PlayerId, cards: &[CardId], blind: bool) -> Followed {
        let count = cards.len();
        let game = self.game.as_ref().expect("set up");
        if cards.iter().all(|c| game.player(p).hand().contains(c)) {
            return self.reveal_hand(p, blind);
        }
        let by = game
            .resolving()
            .map(|c| self.name_of(c))
            .unwrap_or_default();
        let looked = game.looked_at_revealed();
        let mut names = Vec::new();
        for (k, e) in self.entries.iter().enumerate().skip(self.at) {
            if names.len() == count || k > self.at && matches!(e.event, Event::TurnBegins(_)) {
                break;
            }
            if let Event::Reveals {
                player,
                cards,
                how:
                    log::Reveal::With(log::Source::Card(s))
                    | log::Reveal::Many {
                        with: log::Source::Card(s),
                        ..
                    },
            } = &e.event
            {
                if self.seat(*player) == p && s.name() == by && !self.consumed.contains(&k) {
                    self.consumed.insert(k);
                    names.extend(cards.iter().map(|c| c.name().to_string()));
                }
            }
            // "reveals [Remand].": a card looked at and then revealed,
            // which the log doesn't say what by (Delver of Secrets's).
            if let Event::Reveals {
                player,
                cards,
                how: log::Reveal::Plain,
            } = &e.event
            {
                if self.seat(*player) == p && looked && !self.consumed.contains(&k) {
                    self.consumed.insert(k);
                    names.extend(cards.iter().map(|c| c.name().to_string()));
                }
            }
        }
        // Fact or Fiction's five are revealed and never printed: when
        // nothing after reads what they are, they stay hidden.
        if names.is_empty() && blind {
            return self.act(Answer::Unsaid);
        }
        if names.len() != count {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("the cards {by} reveals"),
            }));
        }
        let texts = names
            .iter()
            .map(|n| self.text(n))
            .collect::<Result<Vec<_>, _>>()?;
        self.act(Answer::Reveal(texts))
    }

    /// `p`'s library revealed from the top until a card is found (Gamekeeper's
    /// "reveal cards from the top of your library until you reveal a
    /// creature card"): the log prints the cards revealed, known ones too,
    /// from the line being followed (chat aside), as a "reveals [X]."
    /// line a card (Gamekeeper's, Hermit Druid's) or as "reveals 3 cards with
    /// [Spinner of Souls]: …" and "reveals [X] with [Spinner of Souls]." of
    /// the resolving card's (Spinner of Souls's, Evolutionary Leap's), and
    /// anything else ends them. Each card named is the next of the library,
    /// a known one by its own name; the hidden ones' names are the answer,
    /// which the game judges as stopping at the first card found.
    fn reveal_until(&mut self, p: PlayerId, cards: &[CardId]) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let by = game
            .resolving()
            .map(|c| self.name_of(c))
            // zero: only names the source in a stop's message, never read as a card
            .unwrap_or_default();
        let mut lines = Vec::new();
        for (k, e) in self.entries.iter().enumerate().skip(self.at) {
            match &e.event {
                Event::Chat { .. } | Event::Watching { .. } => {}
                Event::Reveals {
                    player,
                    how:
                        log::Reveal::Plain
                        | log::Reveal::With(log::Source::Card(_))
                        | log::Reveal::Many {
                            with: log::Source::Card(_),
                            ..
                        },
                    ..
                } if self.seat(*player) == p
                    && !self.consumed.contains(&k)
                    && match &e.event {
                        Event::Reveals {
                            how:
                                log::Reveal::With(log::Source::Card(s))
                                | log::Reveal::Many {
                                    with: log::Source::Card(s),
                                    ..
                                },
                            ..
                        } => s.name() == by,
                        _ => true,
                    } =>
                {
                    lines.push(k)
                }
                // The reveals are printed together, from the line being
                // followed: anything else ends them, and a reveal after
                // another line isn't these.
                _ => break,
            }
        }
        let mut names = Vec::new();
        for k in &lines {
            if let Event::Reveals { cards: shown, .. } = &self.entries[*k].event {
                names.extend(shown.iter().map(|c| c.name().to_string()));
            }
        }
        if names.is_empty() || names.len() > cards.len() {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("the cards {by} reveals until one is found"),
            }));
        }
        let mut hidden = Vec::new();
        for (c, name) in cards.iter().zip(&names) {
            let known = self.game().card(*c).map(|t| t.name.clone());
            match known {
                // A two-faced card is printed by its front face.
                Some(known) if self.text(name).is_ok_and(|t| t.name == known) => {}
                Some(known) => {
                    return Err(Stop::Diverged(Divergence::Unlogged {
                        what: format!(
                            "{by} revealing {name} where the library's next card is {known}"
                        ),
                    }))
                }
                None => hidden.push(name.clone()),
            }
        }
        for k in lines {
            self.consumed.insert(k);
        }
        let texts = hidden
            .iter()
            .map(|n| self.text(n))
            .collect::<Result<Vec<_>, _>>()?;
        // The game rejects a reveal past the first card found, or one
        // stopping short of it with library left: the log disagrees with
        // the engine on what was found, a divergence.
        self.act(Answer::Reveal(texts)).map_err(|stop| match stop {
            Stop::Illegal { .. } => Stop::Diverged(Divergence::Unlogged {
                what: format!("the cards {by} reveals, past or short of the one found"),
            }),
            other => other,
        })
    }

    /// `p`'s hand, revealed or looked at by a resolving instruction with
    /// hidden cards in it (CR 701.20a, 701.20e): the log's "reveals their
    /// hand to [Cabal Therapy], containing …" line, or "reveals 5 cards
    /// with [Gitaxian Probe]: …", from the line being followed to the end of the
    /// turn, names all of it, the hidden cards the names no known card
    /// takes, and the engine's hand must have as many cards.
    fn reveal_hand(&mut self, p: PlayerId, blind: bool) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let by = game
            .resolving()
            .map(|c| self.name_of(c))
            .unwrap_or_default();
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .take_while(|(k, e)| *k == self.at || !matches!(e.event, Event::TurnBegins(_)))
            .find_map(|(k, e)| match &e.event {
                // A hand looked at (Gitaxian Probe's) is shown by its
                // owner "revealing" all of it "with" the card: "reveals 5
                // cards with [X]: …".
                Event::Reveals {
                    player,
                    cards,
                    how:
                        log::Reveal::HandTo(log::Source::Card(s))
                        | log::Reveal::Many {
                            with: log::Source::Card(s),
                            ..
                        },
                } if self.seat(*player) == p && s.name() == by && !self.consumed.contains(&k) => {
                    Some((
                        k,
                        cards
                            .iter()
                            .map(|c| c.name().to_string())
                            .collect::<Vec<_>>(),
                    ))
                }
                _ => None,
            });
        let Some((k, names)) = said else {
            // A hand looked at, which a log may not print: nothing after
            // reads it, so it stays hidden.
            if blind {
                return self.act(Answer::Unsaid);
            }
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: format!("the hand revealed to {by}"),
            }));
        };
        let names = split_halves_once(names);
        let hand = game.player(p).hand().clone();
        if names.len() != hand.len() {
            return Err(Stop::Diverged(Divergence::HandSize {
                log: names.len(),
                engine: hand.len(),
            }));
        }
        // The known cards take their names first; the rest name the
        // hidden ones, in order.
        let mut left: Vec<CardId> = hand.iter().copied().collect();
        let mut unnamed = Vec::new();
        for n in &names {
            let text = self.text(n)?;
            let game = self.game.as_ref().expect("set up");
            match left
                .iter()
                .position(|c| game.card(*c).is_some_and(|t| t.name == text.name))
            {
                Some(at) => {
                    left.remove(at);
                }
                None => unnamed.push(text),
            }
        }
        let game = self.game.as_ref().expect("set up");
        if left.iter().any(|c| game.card(*c).is_some()) {
            let card = left
                .iter()
                .find_map(|c| game.card(*c))
                .map(|t| t.name.clone())
                .unwrap_or_default();
            return Err(Stop::Diverged(Divergence::NotInHand { card }));
        }
        self.consumed.insert(k);
        self.act(Answer::Reveal(unnamed))
    }

    /// Whether every card of `p`'s choice is a known one in `p`'s
    /// graveyard, as cards `p` milled are: public, so a line names the card
    /// chosen, and cards of one name there are alike.
    fn all_in_graveyards(&self, p: PlayerId, cards: &[CardId]) -> bool {
        let game = self.game.as_ref().expect("set up");
        !cards.is_empty()
            && cards.iter().all(|c| {
                game.card(*c).is_some()
                    && game.owner(*c) == p
                    && game.player(p).graveyard().contains(c)
            })
    }

    /// Cards chosen from among cards in a graveyard (Dredger's Insight's
    /// "You may put an artifact, creature, or land card from among the
    /// milled cards into your hand"): Magic Online names them on a line
    /// of their own, "chooses [X] with [Y]'s ability", after the "chooses
    /// to use" of the ability's "may", and prints none chosen as "chooses
    /// with [Y]'s ability", the choice empty, or "declines to use". With
    /// no such line, none is chosen only if none of the cards matches;
    /// otherwise which was is unlogged, and the replay stops by name,
    /// unless they `enter` the battlefield (`put_public`).
    fn choose_public(
        &mut self,
        p: PlayerId,
        cards: Vec<CardId>,
        up_to: u32,
        enters: bool,
    ) -> Followed {
        let mut uses = Vec::new();
        let mut declined = false;
        let mut said = None;
        for (k, e) in self.entries.iter().enumerate().skip(self.at) {
            // Asked as the mill line is followed, the lines after it.
            if self.consumed.contains(&k)
                || matches!(e.event, Event::Chat { .. } | Event::Watching { .. })
                || k == self.at && matches!(e.event, Event::Mills { .. })
            {
                continue;
            }
            match &e.event {
                Event::UsesAbility {
                    player: q, uses: u, ..
                } if self.seat(*q) == p => {
                    uses.push(k);
                    declined |= !u;
                }
                Event::Chooses {
                    player: q,
                    choice: log::Choice::Word(w),
                    by: None,
                } if self.seat(*q) == p => {
                    said = w
                        .rsplit_once(" with ")
                        .filter(|(_, by)| by.ends_with("'s ability"))
                        .map(|(what, _)| (k, what.trim().to_string()));
                    break;
                }
                _ => break,
            }
        }
        let chosen = match said {
            Some((k, what)) if !what.is_empty() => {
                let names: Vec<String> = cards.iter().map(|c| self.name_of(*c)).collect();
                let Some(reading) = listed_names(&what, &names)
                    .into_iter()
                    .find(|r| r.len() <= up_to as usize)
                else {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: format!("choosing {what}, of the cards in a graveyard"),
                    }));
                };
                self.consumed.insert(k);
                // Cards of one name in one graveyard are alike: which of
                // them is taken, nothing after can tell.
                let mut left = cards;
                let mut chosen = Vec::new();
                for n in &reading {
                    let at = left
                        .iter()
                        .position(|c| self.name_of(*c) == *n)
                        .expect("a reading names cards among them");
                    chosen.push(Found::Card(left.remove(at)));
                }
                chosen
            }
            Some((k, _)) => {
                self.consumed.insert(k);
                Vec::new()
            }
            None if declined => Vec::new(),
            None => match self.game().matching_offered() {
                Some(Ok(matching)) if matching.is_empty() => Vec::new(),
                Some(Ok(matching)) if enters && up_to == 1 => {
                    self.consumed.extend(uses);
                    return self.put_public(matching);
                }
                Some(Ok(_)) | None => {
                    return Err(Stop::Diverged(Divergence::Unlogged {
                        what: "the cards chosen from among cards in a graveyard".into(),
                    }))
                }
                Some(Err(refusal)) => {
                    return Err(Stop::Refused {
                        card: self.name_of(cards[0]),
                        node: refusal.node,
                        why: refusal.why,
                    })
                }
            },
        };
        self.consumed.extend(uses);
        self.act(Answer::Finds(chosen))
    }

    /// One card `p` puts onto the battlefield from among cards in their
    /// graveyard (Bind to Life's "put a creature card from among them
    /// onto the battlefield"), which Magic Online prints no line naming:
    /// each name among the `matching` cards is a way, and none is one
    /// where the engine allows it. The names a later line shows come
    /// first, in the order they show, any player's line, so a creature that attacks or taps
    /// is tried before one no line names; the first way is taken and the
    /// rest gone back to, as a library's are (`choose_matching`). Cards of
    /// one name in one graveyard are alike, so one of each is tried.
    fn put_public(&mut self, matching: Vec<CardId>) -> Followed {
        let mut names: Vec<(String, CardId)> = Vec::new();
        for c in matching {
            let n = self.name_of(c);
            if !names.iter().any(|(m, _)| *m == n) {
                names.push((n, c));
            }
        }
        // The lines after this one: the mill's names them all.
        let shown: Vec<String> = self
            .entries
            .iter()
            .skip(self.at + 1)
            .flat_map(|e| e.event.cards().into_iter().map(|c| c.name().to_string()))
            .collect();
        names.sort_by_key(|(n, _)| {
            let at = shown.iter().position(|m| m == n);
            (at.is_none(), at)
        });
        let mut ways: Vec<(Answer, String)> = names
            .into_iter()
            .map(|(n, c)| {
                (
                    Answer::Finds(vec![Found::Card(c)]),
                    format!("put {n} onto the battlefield from among the cards in a graveyard"),
                )
            })
            .collect();
        ways.push((
            Answer::Finds(Vec::new()),
            "put none onto the battlefield from among the cards in a graveyard".into(),
        ));
        let mut answers: Vec<(Answer, String)> = Vec::new();
        for (answer, said) in ways {
            let mut tried = self.game().clone();
            match tried.step(answer.clone()) {
                // "Put a creature card", no "may": none while one matches
                // is no way (CR 609.3).
                Err(Rejected::Illegal(_)) => continue,
                Ok(_) => answers.push((answer, said)),
                // A way the engine refuses may be the game's, and no line
                // can show it isn't: the replay stops there by name.
                Err(Rejected::Refused { card, refusal }) => {
                    return Err(Stop::Refused {
                        card,
                        node: refusal.node,
                        why: refusal.why,
                    })
                }
            }
        }
        // `matching` is no card short, and none is illegal only while one
        // matches, whose put is a way or refused above.
        let mut answers = answers.into_iter();
        let (answer, said) = answers.next().expect("a way");
        let others: Vec<Retry> = answers.map(|(a, said)| Retry::Answer(a, said)).collect();
        if !others.is_empty() {
            let at = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game: at,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others,
                knew: self.knew(),
                back: Back::Any,
            });
        }
        self.act(answer)?;
        let at = self.at;
        self.did(at, said);
        Ok(())
    }

    /// Cards chosen from among those looked at and then revealed: the
    /// log's "reveals [Stomping Ground] with [Commune with Dinosaurs]."
    /// names them, read ahead to the end of the turn, a hidden card taken
    /// for one as a known card of its name isn't there. With no such line,
    /// none is chosen: its "may" declined, or none matched.
    fn choose_revealed(&mut self, p: PlayerId, cards: Vec<CardId>, up_to: u32) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let Some(by) = game.resolving().map(|c| self.name_of(c)) else {
            return Err(Stop::Unfollowed {
                event: "a choice of cards looked at, with nothing resolving".into(),
                card: None,
            });
        };
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            // Not past another cast of the card, whose line it would be,
            // the line being followed too: this one resolved before it.
            .take_while(|(k, e)| {
                (*k == self.at || !matches!(&e.event, Event::TurnBegins(_)))
                    && !matches!(&e.event, Event::Casts(c)
                        if matches!(&c.card, Object::Card(x) if x.name() == by))
            })
            .find_map(|(k, e)| match &e.event {
                Event::Reveals {
                    player,
                    cards,
                    how: log::Reveal::With(log::Source::Card(s)),
                } if self.seat(*player) == p && s.name() == by && !self.consumed.contains(&k) => {
                    Some((
                        k,
                        cards
                            .iter()
                            .map(|c| c.name().to_string())
                            .collect::<Vec<_>>(),
                    ))
                }
                _ => None,
            });
        let at = self.at;
        // Cards of a hand (Invasion of Tarkir's "reveal any number of
        // Dragon cards from your hand"), not cards looked at: Magic Online
        // prints no line for that reveal, so none shown is no evidence that
        // none was revealed, and how many were changes what follows (its
        // X).
        let hand = self.game().player(p).hand();
        let from_hand = !cards.is_empty() && cards.iter().all(|c| hand.contains(c));
        let Some((k, names)) = said else {
            if from_hand {
                return Err(Stop::Unfollowed {
                    event: "a reveal from a hand, which no line shows".into(),
                    card: Some(by),
                });
            }
            self.act(Answer::Finds(Vec::new()))?;
            self.did(
                at,
                format!("chose none of the cards {by} looked at, which no line reveals"),
            );
            return Ok(());
        };
        if names.len() > up_to as usize {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("{} cards {by} reveals, of up to {up_to}", names.len()),
            }));
        }
        let mut found = Vec::new();
        let mut taken: Vec<CardId> = Vec::new();
        for name in &names {
            let game = self.game.as_ref().expect("set up");
            let known = cards
                .iter()
                .find(|c| !taken.contains(c) && game.card(**c).is_some_and(|t| &t.name == name));
            let hidden = cards
                .iter()
                .find(|c| !taken.contains(c) && game.card(**c).is_none());
            match (known, hidden) {
                (Some(c), _) => {
                    taken.push(*c);
                    found.push(Found::Card(*c));
                }
                (None, Some(c)) => {
                    let c = *c;
                    let text = self.text(name)?;
                    taken.push(c);
                    found.push(Found::Hidden(c, Box::new(text)));
                }
                (None, None) => {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: format!("{name} from among the cards {by} looked at"),
                    }))
                }
            }
        }
        // One the filter doesn't match is the log's, not the engine's.
        if let Err(Rejected::Illegal(_)) = self.game().clone().step(Answer::Finds(found.clone())) {
            return Err(Stop::Diverged(Divergence::NeverOffered {
                what: format!("{} from among the cards {by} looked at", names.join(", ")),
            }));
        }
        self.consumed.insert(k);
        self.act(Answer::Finds(found))?;
        self.did(
            k,
            format!(
                "chose {} from among the cards {by} looked at",
                names.join(", ")
            ),
        );
        Ok(())
    }

    /// "Put up to two creature cards with total mana value 6 or less from
    /// among them onto the battlefield" (Michelangelo's Technique): the
    /// log never names the cards chosen. The replay takes the names a line
    /// shows: the sources of `p`'s triggers on the lines right after it
    /// (an enters trigger's, so a card taken for one only of those must
    /// trigger itself), then, as for Goblin Lackey, each card of
    /// `p`'s a later line shows on the battlefield (a trigger's source, an
    /// ability activated, an attacker) more times than they have
    /// permanents of it and lines have cast or played it since, the first
    /// `CHOSEN_NAMES` in the order they show. It tries as many of them as
    /// it may choose first, two of one name too, then fewer, then none,
    /// and only choices whose triggers are those the lines right after
    /// show: the engine says which the filter and the total allow, and the
    /// rest are gone back to when a later line can't be followed. With no
    /// such choice it stops, since a card no line names entered. With no
    /// name shown and no trigger, none is put: a card no line ever shows
    /// is nothing the log can tell, as for Goblin Lackey's declined "may".
    /// But a line after it that no way can follow may be such a card's (a
    /// power-4 creature making Devastating Onslaught cheaper under Temur
    /// Battlecrier), so the replay stops there by name once every other
    /// way has diverged (`Retry::Stop`).
    /// With a name a line shows by the end of `p`'s next turn, none is
    /// tried last, and not at all if a refused choice explains it.
    /// The cards chosen among may be `p`'s hand: Tempting Wurm's "each
    /// opponent may put any number of … cards from their hand", whose
    /// enters triggers are the lines after it.
    /// Portent of Calamity's cards exiled one per card type, as the line
    /// after its reveal names them: "chooses Swamp and Nature's Lore.",
    /// unbracketed, so read as a list of the revealed cards' names, which
    /// may hold commas of their own ("Nissa, Who Shakes the World"). It
    /// is the first line not yet followed, past chat: one later is
    /// another's. No such line stops by name, since what Magic Online
    /// prints for none exiled is unseen, as does a line that reads as
    /// more than one choice, and one naming a card not revealed diverges.
    fn exile_one_per_type(&mut self, p: PlayerId, cards: Vec<CardId>) -> Followed {
        let said = self
            .entries
            .iter()
            .enumerate()
            .skip(self.at)
            .filter(|(k, e)| {
                !self.consumed.contains(k)
                    && !matches!(e.event, Event::Chat { .. } | Event::Watching { .. })
            })
            .map(|(k, e)| match &e.event {
                Event::Chooses {
                    player: q,
                    choice: log::Choice::Word(w),
                    by: None,
                } if self.seat(*q) == p => Some((k, w.clone())),
                _ => None,
            })
            .next()
            .flatten();
        let Some((k, w)) = said else {
            return Err(Stop::Diverged(Divergence::Unlogged {
                what: "the cards exiled one per card type".into(),
            }));
        };
        let never = || {
            Stop::Diverged(Divergence::NeverOffered {
                what: format!("exiling {w}, of the cards revealed"),
            })
        };
        let names: Vec<String> = cards.iter().map(|c| self.name_of(*c)).collect();
        let mut readings: Vec<Vec<String>> = listed_names(&w, &names)
            .into_iter()
            .map(|mut r| {
                r.sort();
                r
            })
            .collect();
        readings.sort();
        readings.dedup();
        let reading = match readings.as_slice() {
            [] => return Err(never()),
            [reading] => reading,
            _ => {
                return Err(Stop::Unfollowed {
                    event: "a list of cards exiled one per card type read more than one way".into(),
                    card: None,
                })
            }
        };
        // Cards of one name are alike to the rules here: each is taken
        // once, any of them for its name.
        let mut chosen: Vec<CardId> = Vec::new();
        for n in reading {
            let Some(c) = cards
                .iter()
                .zip(&names)
                .find(|(c, m)| *m == n && !chosen.contains(c))
                .map(|(c, _)| *c)
            else {
                unreachable!("a reading takes each name at most as often as it is revealed")
            };
            chosen.push(c);
        }
        self.consumed.insert(k);
        self.act(Answer::Choose(chosen))?;
        self.did(k, format!("exiled {w}, as the log says"));
        Ok(())
    }

    fn choose_matching(&mut self, p: PlayerId, cards: Vec<CardId>, up_to: u32) -> Followed {
        const CHOSEN_NAMES: usize = 6;
        let among = if !cards.is_empty()
            && cards.iter().all(|c| {
                self.game
                    .as_ref()
                    .expect("set up")
                    .player(p)
                    .hand()
                    .contains(c)
            }) {
            "from their hand"
        } else {
            "from among the cards looked at"
        };
        // The triggers of `p`'s the lines from this one on show, by
        // source: the line being followed is the first after the spell.
        // Another player's trigger lines among them are skipped: an
        // earlier chooser of Show and Tell's, whose cards entered with
        // these (CR 101.4) and whose triggers went on the stack first (CR
        // 603.3b).
        let mut logged: BTreeMap<String, usize> = BTreeMap::new();
        let mut candidates: Vec<String> = Vec::new();
        // Names only the trigger lines show: a card taken for one has to
        // be the source of a trigger itself, not a permanent already
        // there that saw something else enter (Soul Warden's).
        let mut by_trigger: BTreeSet<String> = BTreeSet::new();
        // The cards of each name the lines show: as many as trigger, or as
        // a line shows more of than its player can account for. Choices
        // taking no more are tried first, so a hand of hidden cards isn't
        // all taken for the one name a line shows (Tempting Wurm's
        // opponent) while fewer will do.
        let mut most: BTreeMap<String, usize> = BTreeMap::new();
        for e in self.entries.iter().skip(self.at) {
            match &e.event {
                Event::Chat { .. } | Event::Watching { .. } => {}
                Event::Trigger(t) if self.seat(t.player) == p => {
                    if let Some(n) = source_name(t) {
                        *logged.entry(n.to_string()).or_default() += 1;
                        *most.entry(n.to_string()).or_default() += 1;
                        if !candidates.iter().any(|c| c == n) {
                            candidates.push(n.to_string());
                            by_trigger.insert(n.to_string());
                        }
                    }
                }
                Event::Trigger(_) => {}
                _ => break,
            }
        }
        let game = self.game.as_ref().expect("set up");
        let chars = game.characteristics();
        let on_battlefield = |n: &str| {
            game.permanents()
                .iter()
                .filter(|(id, perm)| {
                    chars[id].controller == p && game.card(perm.card).is_some_and(|t| t.name == n)
                })
                .count()
        };
        let mut explained: BTreeMap<String, usize> = BTreeMap::new();
        // The names a line shows by the end of `p`'s next turn, or of this
        // one if it is theirs: soon enough that none put is no way.
        let mut soon: BTreeSet<String> = BTreeSet::new();
        let mut theirs_begun = game.active() == p;
        let mut in_window = true;
        for e in self.entries.iter().skip(self.at) {
            if candidates.len() >= CHOSEN_NAMES {
                break;
            }
            let mine = |q: &log::Player| self.seat(*q) == p;
            let named: Vec<String> = match &e.event {
                Event::TurnBegins(t) => {
                    if mine(&t.active) {
                        theirs_begun = true;
                    } else if theirs_begun {
                        in_window = false;
                    }
                    continue;
                }
                Event::Casts(c) if mine(&c.player) => {
                    if let Object::Card(c) = &c.card {
                        *explained.entry(c.name().to_string()).or_default() += 1;
                    }
                    continue;
                }
                Event::PlaysLand {
                    player,
                    card: Object::Card(c),
                } if mine(player) => {
                    *explained.entry(c.name().to_string()).or_default() += 1;
                    continue;
                }
                Event::Trigger(t) if mine(&t.player) => {
                    source_name(t).map(str::to_string).into_iter().collect()
                }
                // A companion's put names a card from outside the game
                // (CR 702.139a).
                Event::Activates(a) if mine(&a.player) && companion_put(a).is_none() => {
                    match &a.card {
                        Object::Card(c) => vec![c.name().to_string()],
                        _ => vec![],
                    }
                }
                Event::Attacked {
                    defender: log::Defender::Player(d),
                    attackers: log::Attackers::Seen(xs),
                } if !mine(d) => xs
                    .iter()
                    .filter_map(|x| match x {
                        Object::Card(c) => Some(c.name().to_string()),
                        _ => None,
                    })
                    .collect(),
                _ => vec![],
            };
            for n in &named {
                let shown = named.iter().filter(|m| *m == n).count();
                let had = on_battlefield(n) + explained.get(n).copied().unwrap_or(0);
                if shown > had {
                    let more = most.entry(n.clone()).or_default();
                    *more = (*more).max(shown - had);
                    by_trigger.remove(n);
                    if in_window {
                        soon.insert(n.clone());
                    }
                    if !candidates.contains(n) {
                        candidates.push(n.clone());
                    }
                }
            }
        }
        candidates.truncate(CHOSEN_NAMES);
        // Then, behind every name a line shows acting, a card a spell of
        // theirs aims at by the end of their next turn whose name no
        // public zone holds and no line names before: most likely a
        // permanent of theirs that entered unseen (Devastating Onslaught
        // copying a Temur Battlecrier no line casts). It is weaker than
        // a line showing the permanent act, since the target may be a
        // spell, a hidden card or a token, so it neither drops none nor
        // stands in for a name when the replay would stop by name.
        let mut aimed: BTreeSet<String> = BTreeSet::new();
        {
            let in_public_zone = |n: &str| {
                let is = |c: &CardId| game.card(*c).is_some_and(|t| t.name == n);
                game.permanents().values().any(|perm| is(&perm.card))
                    || game.exile().iter().any(is)
                    || game.players().iter().any(|q| q.graveyard().iter().any(is))
                    || game.stack().iter().any(|o| match o {
                        StackObject::Spell { card, .. } => is(card),
                        _ => false,
                    })
            };
            // A card no one named in a public zone, a face-down permanent
            // or a hidden card in a graveyard, may be of any name.
            let unnamed_public = game
                .permanents()
                .values()
                .any(|perm| game.card(perm.card).is_none())
                || game.exile().iter().any(|c| game.card(*c).is_none())
                || game
                    .players()
                    .iter()
                    .any(|q| q.graveyard().iter().any(|c| game.card(*c).is_none()));
            let mut mentioned: BTreeSet<&str> = BTreeSet::new();
            let mut theirs_begun = game.active() == p;
            for e in self.entries.iter().skip(self.at) {
                if let Event::TurnBegins(t) = &e.event {
                    if self.seat(t.active) == p {
                        theirs_begun = true;
                    } else if theirs_begun {
                        break;
                    }
                }
                if let Event::Casts(c) = &e.event {
                    if self.seat(c.player) == p && !unnamed_public {
                        for a in &c.targets {
                            let log::Target::Object(Object::Card(x)) = &a.target else {
                                continue;
                            };
                            let n = x.name();
                            if !x.is_token()
                                && !mentioned.contains(n)
                                && !in_public_zone(n)
                                && !candidates.iter().any(|c| c == n)
                                && candidates.len() < CHOSEN_NAMES
                            {
                                candidates.push(n.to_string());
                                most.insert(n.to_string(), 1);
                                aimed.insert(n.to_string());
                            }
                        }
                    }
                }
                mentioned.extend(e.event.cards().into_iter().map(|c| c.name()));
            }
        }
        // Each choice of names, the most cards first, a name taken twice
        // only for two cards of it.
        let mut choices: Vec<Vec<usize>> = Vec::new();
        let at_most = |k: usize| most[&candidates[k]];
        // Those within what the lines show first, then those beyond it:
        // a line shows at least so many of a name, never at most, since
        // copies may show on lines of their own.
        let mut beyond: Vec<Vec<usize>> = Vec::new();
        if !candidates.is_empty() {
            for k in (1..=up_to as usize).rev() {
                let mut pick = vec![0; k];
                'next: loop {
                    if (0..candidates.len())
                        .all(|c| pick.iter().filter(|x| **x == c).count() <= at_most(c))
                    {
                        choices.push(pick.clone());
                    } else {
                        beyond.push(pick.clone());
                    }
                    for j in (0..k).rev() {
                        if pick[j] + 1 < candidates.len() {
                            pick[j] += 1;
                            for l in j + 1..k {
                                pick[l] = pick[j];
                            }
                            continue 'next;
                        }
                    }
                    break;
                }
            }
        }
        choices.extend(beyond);
        // A choice taking a name only a target shows comes after every one
        // that takes none, so it never stands before what lines show acting.
        choices.sort_by_key(|c| c.iter().any(|k| aimed.contains(&candidates[*k])));
        // None put leaves a card a line soon after shows on the
        // battlefield with nothing to explain it (Tempting Wurm's opponent
        // attacking with a Phyrexian Negator no line casts in their next
        // turn), but it may have come some other way (Aether Vial,
        // reanimation, a later Show and Tell): none is still tried, last.
        let none_last = candidates
            .iter()
            .any(|c| soon.contains(c) && !by_trigger.contains(c));
        choices.push(Vec::new());
        let before = self.game().clone();
        let mut answers: Vec<(Answer, String, Option<Game>)> = Vec::new();
        let mut refused: Vec<(Answer, String, Option<Game>)> = Vec::new();
        for choice in choices {
            let mut found: Vec<Found> = Vec::new();
            let mut used: Vec<CardId> = Vec::new();
            for &k in &choice {
                let Ok(text) = self.text(&candidates[k]) else {
                    break;
                };
                let game = self.game.as_ref().expect("set up");
                let free = |c: &CardId| !used.contains(c);
                let known = cards
                    .iter()
                    .copied()
                    .filter(free)
                    .find(|c| game.card(*c).is_some_and(|t| t.name == text.name));
                let hidden = cards
                    .iter()
                    .copied()
                    .filter(free)
                    .find(|c| game.card(*c).is_none());
                match (known, hidden) {
                    (Some(c), _) => {
                        used.push(c);
                        found.push(Found::Card(c));
                    }
                    (None, Some(c)) => {
                        used.push(c);
                        found.push(Found::Hidden(c, Box::new(text)));
                    }
                    (None, None) => break,
                }
            }
            if found.len() != choice.len() {
                continue;
            }
            let mut tried = self.game().clone();
            let answer = Answer::Finds(found);
            let said = if choice.is_empty() {
                format!("put none onto the battlefield {among}")
            } else {
                let names: Vec<&str> = choice.iter().map(|k| candidates[*k].as_str()).collect();
                format!("put {} onto the battlefield {among}", names.join(" and "))
            };
            // An illegal choice the filter or the total doesn't allow is
            // no way at all, and nor is one whose triggers aren't those
            // the lines show; a refused one is, and stops if it is taken.
            match tried.step(answer.clone()) {
                Err(Rejected::Illegal(_)) => continue,
                // Another player chooses next, and nothing has entered
                // yet (CR 101.4): what this one chose is read from the
                // lines after, and gone back to when one can't be
                // followed.
                Ok(Decision::ChooseMatching { player, .. }) if player != p => {
                    answers.push((answer, said, Some(tried)));
                }
                Ok(_) => {
                    let (counted, sources) = triggered_since(&before, &tried, p);
                    let unseen = choice
                        .iter()
                        .zip(&used)
                        .any(|(k, c)| by_trigger.contains(&candidates[*k]) && !sources.contains(c));
                    if counted == logged && !unseen {
                        answers.push((answer, said, Some(tried)));
                    }
                }
                Err(Rejected::Refused { .. }) => refused.push((answer, said, None)),
            }
        }
        // A refused choice may be what happened, but one whose triggers
        // the lines show comes first. None is no way when a refused one
        // explains a card a line soon after shows that none leaves
        // unexplained: the engine can't follow what may be the game's,
        // and that refusal stops it, not a divergence further on that
        // none would run into (Tempting Wurm's opponent attacking with
        // Phyrexian Negator). Only the first refused is kept: going back
        // to another would be refused again.
        if none_last && !refused.is_empty() {
            answers.retain(|(a, ..)| !matches!(a, Answer::Finds(f) if f.is_empty()));
        }
        answers.extend(refused.into_iter().take(1));
        let unnamed = Stop::Unfollowed {
            event: format!("a card put onto the battlefield {among} that no line names"),
            card: before
                .stack()
                .last()
                .and_then(|o| match o {
                    StackObject::Spell { card, .. } => before.card(*card),
                    _ => None,
                })
                .map(|t| t.name.clone()),
        };
        if answers.is_empty() {
            return Err(unnamed);
        }
        let (answer, said, first) = answers.remove(0);
        let mut others: Vec<Retry> = answers
            .into_iter()
            .map(|(a, said, _)| Retry::Answer(a, said))
            .collect();
        // None put with no name shown is a guess the lines after can
        // undo: a line of `p`'s by the end of their next turn that can't
        // be followed may be a hidden card put that no line ever names (a
        // power-4 creature making Devastating Onslaught cheaper under Temur
        // Battlecrier), and the replay stops there by name, the spell or
        // the trigger's source that put it, rather than diverge.
        let hidden = cards.iter().any(|c| before.card(*c).is_none());
        if candidates.iter().all(|c| aimed.contains(c)) && up_to > 0 && hidden {
            let until = self.their_next_turn_ends(p);
            let card = before
                .resolving()
                .and_then(|c| before.card(c))
                .map(|t| t.name.clone());
            let Stop::Unfollowed { event, .. } = unnamed else {
                unreachable!("made above")
            };
            others.push(Retry::Stop {
                stop: Stop::Unfollowed { event, card },
                chooser: p,
                after: self.at,
                until,
            });
        }
        if !others.is_empty() {
            let game = self.game().clone();
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others,
                knew: self.knew(),
                back: Back::Any,
            });
        }
        match first {
            Some(game) => *self.game() = game,
            None => self.act(answer)?,
        }
        let at = self.at;
        self.did(at, said);
        Ok(())
    }

    /// A card `p` puts onto the battlefield from their hand, which the log
    /// never names as it happens: a card of theirs a later line shows on
    /// the battlefield (a trigger's source, an ability activated, an
    /// attacker or blocker) more times than they have permanents of it
    /// already and lines have cast or played it since: a second Goblin
    /// Warchief attacking beside the one cast after the trigger. The first
    /// shown is tried first and the others after it. None is an error, so
    /// a "may" that put it goes back and declines.
    fn put_from_hand(&mut self, p: PlayerId) -> Followed {
        let game = self.game.as_ref().expect("set up");
        let chars = game.characteristics();
        let on_battlefield = |n: &str| {
            game.permanents()
                .iter()
                .filter(|(id, perm)| {
                    chars[id].controller == p && game.card(perm.card).is_some_and(|t| t.name == n)
                })
                .count()
        };
        let mut explained: BTreeMap<String, usize> = BTreeMap::new();
        let mut candidates: Vec<String> = Vec::new();
        // The line being followed naming the card put ("puts [Serra
        // Ascendant] onto the battlefield attacking") says which, and no
        // other is tried.
        let named = match self.entries.get(self.at).map(|e| &e.event) {
            Some(Event::PutsOntoBattlefield { player, card, .. }) if self.seat(*player) == p => {
                Some(card.name().to_string())
            }
            _ => None,
        };
        candidates.extend(named.clone());
        for e in self
            .entries
            .iter()
            .skip(self.at)
            .filter(|_| named.is_none())
        {
            let mine = |q: &log::Player| self.seat(*q) == p;
            let named: Vec<String> = match &e.event {
                Event::Casts(c) if mine(&c.player) => {
                    if let Object::Card(c) = &c.card {
                        *explained.entry(c.name().to_string()).or_default() += 1;
                    }
                    continue;
                }
                Event::PlaysLand {
                    player,
                    card: Object::Card(c),
                } if mine(player) => {
                    *explained.entry(c.name().to_string()).or_default() += 1;
                    continue;
                }
                Event::Trigger(t) if mine(&t.player) => {
                    source_name(t).map(str::to_string).into_iter().collect()
                }
                // A companion's put names a card from outside the game
                // (CR 702.139a).
                Event::Activates(a) if mine(&a.player) && companion_put(a).is_none() => {
                    match &a.card {
                        Object::Card(c) => vec![c.name().to_string()],
                        _ => vec![],
                    }
                }
                Event::Attacked {
                    defender: log::Defender::Player(d),
                    attackers: log::Attackers::Seen(xs),
                } if !mine(d) => xs
                    .iter()
                    .filter_map(|x| match x {
                        Object::Card(c) => Some(c.name().to_string()),
                        _ => None,
                    })
                    .collect(),
                _ => vec![],
            };
            for n in &named {
                let shown = named.iter().filter(|m| *m == n).count();
                let had = on_battlefield(n) + explained.get(n).copied().unwrap_or(0);
                if shown > had && !candidates.contains(n) {
                    candidates.push(n.clone());
                }
            }
        }
        let mut refused = None;
        // Every candidate that can be put is a way: the first a line shows
        // acting may be another card's (Gempalm Incinerator's cycling
        // trigger from the hand before the Goblin Piledriver that was put
        // attacks), so the rest are gone back to, in order, before the
        // "may" is declined.
        let mut ways: Vec<(Game, String)> = Vec::new();
        for n in candidates {
            let Ok(text) = self.text(&n) else { continue };
            let mut tried = self.game().clone();
            let hand = tried.player(p).hand().clone();
            let c = match hand
                .iter()
                .find(|c| tried.card(**c).is_some_and(|t| t.name == text.name))
            {
                Some(c) => *c,
                None => {
                    let Some(c) = hand.iter().find(|c| tried.card(**c).is_none()) else {
                        continue;
                    };
                    if name_hidden(&mut tried, *c, text).is_err() {
                        continue;
                    }
                    *c
                }
            };
            if let Some(r) = tried.refusal(c) {
                refused.get_or_insert(Stop::Refused {
                    card: n.clone(),
                    node: r.node,
                    why: r.why,
                });
                continue;
            }
            match tried.step(Answer::Pick(Some(c))) {
                Ok(_) => ways.push((tried, format!("put {n} onto the battlefield from the hand"))),
                // A card the engine can't run there is refused by name,
                // never taken for the engine disagreeing.
                Err(Rejected::Refused { card, refusal }) => {
                    refused.get_or_insert(Stop::Refused {
                        card,
                        node: refusal.node,
                        why: refusal.why,
                    });
                }
                Err(Rejected::Illegal(_)) => {}
            }
        }
        if ways.is_empty() {
            return Err(refused.unwrap_or(Stop::Diverged(Divergence::Unlogged {
                what: "a card put onto the battlefield from a hand".into(),
            })));
        }
        let (first, said) = ways.remove(0);
        // The last checkpoint is gone back to first, so the second way is
        // pushed last.
        for (game, did) in ways.into_iter().rev() {
            self.checkpoints.push(Checkpoint {
                game,
                entry: self.at,
                trace: self.trace.len(),
                resume: self.at,
                others: vec![Retry::Take(did)],
                knew: self.knew(),
                back: Back::Any,
            });
        }
        *self.game() = first;
        let at = self.at;
        self.did(at, said);
        Ok(())
    }

    /// The payments the solver finds for the spell being cast, best first.
    fn payments(&mut self) -> Result<Vec<Paid>, Stop> {
        let game = self.game();
        let (Decision::Pay { player, owed, .. } | Decision::PayX { player, owed, .. }) =
            game.decision()
        else {
            unreachable!("a cast waits for its payment")
        };
        // The log never says which creatures convoked a spell (CR
        // 702.51a), and paying with mana alone where some did would tap
        // what a later line uses: refused by name, not guessed.
        if let Decision::Pay { spell, actions, .. } = game.decision() {
            if actions.iter().any(|a| matches!(a, Payment::Convoke(..))) {
                return Err(Stop::Refused {
                    card: self.name_of(spell),
                    node: "convoke in a replay".into(),
                    why: "is cast with convoke and creatures to tap for it, and the log \
                          doesn't show which, if any, did"
                        .into(),
                });
            }
        }
        let game = self.game();
        let pool = game.spendable(player);
        let life = game.player(player).life();
        let mut found = solve(&owed, pool, life, &unlogged_mana(game, player));
        // A permanent a later line this turn attacks, blocks or activates
        // with is tapped for mana last: tapped, it couldn't.
        let used: BTreeSet<String> = self
            .entries
            .iter()
            .skip(self.at + 1)
            .take_while(|e| !matches!(e.event, Event::TurnBegins(_)))
            .flat_map(|e| match &e.event {
                Event::Attacked {
                    attackers: log::Attackers::Seen(xs),
                    ..
                } => xs.iter().collect::<Vec<_>>(),
                Event::Blocks { blocker, .. } => vec![blocker],
                Event::Activates(a) if companion_put(a).is_none() => vec![&a.card],
                _ => Vec::new(),
            })
            .filter_map(|o| match o {
                Object::Card(c) => Some(c.name().to_string()),
                _ => None,
            })
            .collect();
        let game = self.game.as_ref().expect("set up");
        let named = |o: &ObjectId| {
            game.permanents()
                .get(o)
                .and_then(|p| game.card(p.card))
                .is_some_and(|t| used.contains(&t.name))
        };
        // And a permanent sacrificed for mana is the last resort, all
        // after paying no more life than the fewest (`solve`). Last of
        // all, a source whose mana counts permanents (Gaea's Cradle):
        // tapped later, it may count more (CR 608.2h).
        found.sort_by_key(|p| {
            (
                p.life,
                p.mana.iter().filter(|a| a.sacrifices.is_some()).count(),
                p.mana
                    .iter()
                    .filter(|a| named(&a.source) || a.sacrifices.as_ref().is_some_and(named))
                    .count(),
                p.mana.iter().filter(|a| game.mana_counts_any(a)).count(),
            )
        });
        Ok(found)
    }

    /// The discard to hand size in cleanup (CR 514.1), or one an
    /// instruction asks for, of the cards the log names over its next
    /// lines.
    fn discard(&mut self, g: &log::Game, i: usize, p: PlayerId) -> Result<Next, Stop> {
        let turn = self.game().turn();
        let mut read_ahead = false;
        let count = loop {
            if self.game().turn() != turn {
                return Err(Stop::Diverged(Divergence::NeverOffered {
                    what: "a discard".into(),
                }));
            }
            match self.game().decision() {
                Decision::Discard { player, count, .. } if player == p => break count,
                // Past another's discard read ahead, only p's is theirs.
                _ if read_ahead => {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: "a discard".into(),
                    }))
                }
                // "Each player discards a card" asks in APNAP order (CR
                // 101.4), but the log prints the discards in any order:
                // another player's asked first is theirs later in this
                // run of discards, or no line shows it.
                Decision::Discard {
                    player: q, count, ..
                } if self
                    .game()
                    .each_discarding()
                    .is_some_and(|c| c.contains(&p)) =>
                {
                    let Some(k) = self.discard_line_of(g, i, q) else {
                        return Err(Stop::Diverged(Divergence::NeverOffered {
                            what: "a discard".into(),
                        }));
                    };
                    let end = self.discard_named(g, k, q, count)?;
                    for l in k..end {
                        if matches!(g.entries[l].event, Event::Discards { .. }) {
                            self.consumed.insert(l);
                            self.did(l, "discarded as the instruction asks (CR 101.4, 701.9a)");
                        }
                    }
                    read_ahead = true;
                }
                Decision::Priority { .. }
                | Decision::Search { .. }
                | Decision::PayOrEnterTapped { .. }
                | Decision::RevealOrEnterTapped { .. }
                | Decision::EnterAsCopy { .. }
                // An attack no line after it blocks or deals damage
                // from: its blocks and damage are read as anywhere else.
                | Decision::Blockers { .. }
                | Decision::Assign { .. } => self.pass()?,
                _ => {
                    return Err(Stop::Diverged(Divergence::NeverOffered {
                        what: "a discard".into(),
                    }))
                }
            }
        };
        let j = self.discard_named(g, i, p, count)?;
        let why = if self.game().resolving().is_some() {
            "discarded as the instruction asks (CR 701.9a)"
        } else {
            "discarded to hand size (CR 514.1)"
        };
        for k in i..j {
            self.did(k, why);
        }
        Ok(Next::Line(j))
    }

    /// The first line after `i`, in the run of discards and chat `i`
    /// begins, where `q` discards and no earlier reading took it.
    fn discard_line_of(&self, g: &log::Game, i: usize, q: PlayerId) -> Option<usize> {
        for (k, e) in g.entries.iter().enumerate().skip(i + 1) {
            match &e.event {
                Event::Discards { player, .. }
                    if self.seat(*player) == q && !self.consumed.contains(&k) =>
                {
                    return Some(k)
                }
                Event::Discards { .. } | Event::Chat { .. } | Event::Watching { .. } => {}
                _ => return None,
            }
        }
        None
    }

    /// `p` discards the `count` cards the log names from line `i` on,
    /// answered to the engine's `Decision::Discard`; the line after them.
    fn discard_named(
        &mut self,
        g: &log::Game,
        i: usize,
        p: PlayerId,
        count: usize,
    ) -> Result<usize, Stop> {
        // The discards and the chat between them.
        let mut names = Vec::new();
        let mut j = i;
        while j < g.entries.len() && names.len() < count {
            match &g.entries[j].event {
                Event::Discards { player, cards } if self.seat(*player) == p => {
                    for c in cards {
                        match c {
                            Object::Card(c) => names.push(c.name().to_string()),
                            _ => {
                                return Err(Stop::Unfollowed {
                                    event: "Discards".into(),
                                    card: None,
                                })
                            }
                        }
                    }
                }
                Event::Chat { .. } | Event::Watching { .. } => {}
                _ => break,
            }
            j += 1;
        }
        if names.len() != count {
            return Err(Stop::Diverged(Divergence::Discards {
                log: names.len(),
                engine: count,
            }));
        }
        let mut chosen = Vec::new();
        for n in &names {
            // A card discarded twice over is two cards of that name.
            let text = self.text(n)?;
            let game = self.game();
            let hand = game.player(p).hand().clone();
            let known = hand.iter().find(|c| {
                !chosen.contains(*c) && game.card(**c).is_some_and(|t| t.name == text.name)
            });
            let c = match known {
                Some(c) => *c,
                None => {
                    let Some(c) = hand
                        .iter()
                        .find(|c| !chosen.contains(*c) && game.card(**c).is_none())
                    else {
                        return Err(Stop::Diverged(Divergence::NotInHand { card: n.clone() }));
                    };
                    name_hidden(game, *c, text)?;
                    *c
                }
            };
            chosen.push(c);
        }
        self.act(Answer::Discard(chosen))?;
        Ok(j)
    }
}

enum Next {
    Line(usize),
    Done,
}

/// The triggered abilities of `p`'s waiting to be put on the stack in
/// `after`, or put there since `before`, counted by their source's name,
/// and their source cards.
fn triggered_since(
    before: &Game,
    after: &Game,
    p: PlayerId,
) -> (BTreeMap<String, usize>, BTreeSet<CardId>) {
    let seen = |g: &Game| -> Option<u32> {
        g.stack()
            .iter()
            .filter_map(|o| match o {
                StackObject::Trigger { seq, .. } => Some(*seq),
                _ => None,
            })
            .max()
    };
    let last = seen(before);
    let mut counted: BTreeMap<String, usize> = BTreeMap::new();
    let mut sources: BTreeSet<CardId> = BTreeSet::new();
    let mut count = |c: CardId| {
        sources.insert(c);
        if let Some(t) = after.card(c) {
            *counted.entry(t.name.clone()).or_default() += 1;
        }
    };
    for t in after.pending().iter().filter(|t| t.controller == p) {
        count(t.source);
    }
    // Waiting to be ordered, or for a target, they are out of `pending`.
    match after.decision() {
        Decision::Order { player, triggers } if player == p => {
            triggers.into_iter().for_each(&mut count);
        }
        Decision::Targets { player, card, .. } if player == p => count(card),
        _ => {}
    }
    for o in after.stack() {
        if let StackObject::Trigger {
            source,
            controller,
            seq,
            ..
        } = o
        {
            if *controller == p && last.is_none_or(|l| *seq > l) {
                count(*source);
            }
        }
    }
    (counted, sources)
}

/// A cast line's words for an alternative cost that returns permanents to
/// hand: Gush's "by return two Islands", sneak's "by paying {3G} and
/// returning an unblocked attacking creature you control to its owner's
/// hand with sneak".
fn returns_to_pay(via: &str) -> bool {
    via.starts_with("by return ")
        || via.starts_with("by paying ") && via.contains(" and returning ")
}

/// Whether a trigger line's text reads at least as much like this
/// triggered ability of its source as like any other of the same printed
/// object's: a Phyrexian Metamorph copying Outcaster Trailblazer adds mana
/// as it enters, and a line drawing a card for "Outcaster Trailblazer" is
/// another's. A line that prints no text (older logs), or an ability no
/// line was read from (a delayed trigger's), is told by its source's name
/// alone, as before there was text to tell it by.
fn reads_as(game: &Game, source: CardId, ability: TriggerOf, said: Option<&str>) -> bool {
    let (Some(said), Some((this, all))) = (said, game.trigger_texts(source, ability)) else {
        return true;
    };
    reads_best(said, this, &all)
}

/// Whether `said` has at least as many words in common with `this` as with
/// any of `all`.
fn reads_best(said: &str, this: &str, all: &[&str]) -> bool {
    let mine = words_in_common(said, this);
    all.iter().all(|t| words_in_common(said, t) <= mine)
}

/// Every way `said` reads as a list of some of `names`, each name taken
/// at most as often as it is there, joined by ", ", " and " or ", and ":
/// "A", "A and B", "A, B, and C".
fn listed_names(said: &str, names: &[String]) -> Vec<Vec<String>> {
    fn go(rest: &str, left: &mut Vec<&str>, seq: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        for k in 0..left.len() {
            let n = left[k];
            let Some(after) = rest.strip_prefix(n) else {
                continue;
            };
            left.remove(k);
            seq.push(n.to_string());
            if after.is_empty() {
                out.push(seq.clone());
            }
            for sep in [", and ", ", ", " and "] {
                if let Some(next) = after.strip_prefix(sep) {
                    go(next, left, seq, out);
                }
            }
            seq.pop();
            left.insert(k, n);
        }
    }
    let mut out = Vec::new();
    let mut left: Vec<&str> = names.iter().map(String::as_str).collect();
    go(said, &mut left, &mut Vec::new(), &mut out);
    out
}

fn source_name(t: &log::Trigger) -> Option<&str> {
    match &t.source {
        log::Source::Card(c) => Some(c.name()),
        log::Source::Named(_) => None,
    }
}

/// A permanent as a line calls it: by its name, or a face-down one by the
/// card the replay cast face down as it, since it has no name (CR 708.2a).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Called {
    Name(String),
    FaceDown(CardId),
}

impl fmt::Display for Called {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Called::Name(n) => f.write_str(n),
            Called::FaceDown(_) => f.write_str("a face-down creature"),
        }
    }
}

/// Every way to take `k` of `of`, in order.
fn combinations(of: &[ObjectId], k: usize) -> Vec<Vec<ObjectId>> {
    if k == 0 {
        return vec![Vec::new()];
    }
    if of.len() < k {
        return Vec::new();
    }
    let mut out: Vec<Vec<ObjectId>> = combinations(&of[1..], k - 1)
        .into_iter()
        .map(|mut rest| {
            rest.insert(0, of[0]);
            rest
        })
        .collect();
    out.extend(combinations(&of[1..], k));
    out
}

/// Whether the permanent is the one a line calls so.
fn is_called(game: &Game, id: &ObjectId, called: &Called) -> bool {
    let Some(perm) = game.permanents().get(id) else {
        return false;
    };
    match called {
        // A card is called by its whole name (`permanent_name`), a token
        // by the log's, a double-faced one's the face up (an Incubator's).
        Called::Name(n) => {
            !perm.face_down
                && (game.card(perm.card).is_some_and(|t| &t.name == n)
                    || log::Card::new(n).is_token() && game.face_name(perm.card) == Some(n))
        }
        Called::FaceDown(c) => perm.face_down && perm.card == *c,
    }
}

/// The basic land types (CR 205.3i).
const BASIC_LAND_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// Whether rules text names a basic land type as a word, singular or
/// plural: Valakut's "a Mountain" and "five other Mountains", never the
/// "Mountainwalk" or "Forestcycling" that carries none.
fn names_land_type(rules: &str, t: &str) -> bool {
    rules
        .split(|c: char| !c.is_alphabetic())
        .any(|w| w == t || w.strip_suffix('s') == Some(t))
}

/// "Morph {2}{W}{W}": a card that can be cast face down.
fn has_morph(text: &CardText) -> bool {
    matches!(&text.oracle, crate::deck::Oracle::OneFace(t)
        if t.lines().any(|l| l.starts_with("Morph {") || l.starts_with("Morph\u{2014}")))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Land,
    Cast(Route),
}

/// How a cast line says a card was cast for its escape cost, the cards
/// that cost exiled on the line before (CR 702.138a).
const ESCAPED: &str = "from the graveyard for its escape cost";

/// The most ways a cost's tapped permanents are tried: Battle Screech's
/// three of nine white creatures is 84.
const TAP_CHOICES: usize = 128;

/// The most permanents a cost of a total power is tried among: its sets
/// are all looked at, 2^12 of them.
const TOTAL_POWER_TAPPABLE: usize = 12;

/// How many ways there are to take `k` of `n`, saturating.
fn ways(n: usize, k: usize) -> usize {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    (0..k).fold(1usize, |acc, i| acc.saturating_mul(n - i) / (i + 1))
}

/// How a line's spell is cast: for its mana cost, from a hand, or for an
/// alternative cost from the zone it allows (CR 118.9).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    ManaCost,
    Alternative(CastFrom),
    /// From its owner's graveyard for its mana cost, by its own
    /// permission (CR 601.3, 113.6f: Gravecrawler).
    FromGraveyard,
    /// From its owner's graveyard for its mana cost, by a permanent's
    /// permission (CR 601.3: Lurrus of the Dream-Den).
    Permitted,
    /// From its owner's graveyard for the escape a permanent grants it
    /// (CR 702.138a: Underworld Breach).
    Escape,
    /// From exile as a plotted card (CR 702.170d).
    Plotted,
}

impl Kind {
    fn verb(self) -> &'static str {
        match self {
            Kind::Land => "play",
            Kind::Cast(_) => "cast",
        }
    }
}

/// Activate these mana abilities, then spend from the pool what pays the
/// cost, paying the life the payment pays.
fn pay_with(game: &mut Game, payment: &Paid) -> Followed {
    let illegal = |a: Answer| Stop::Illegal {
        what: format!("{a:?}"),
    };
    for a in &payment.mana {
        game.step(Answer::Pay(Payment::Mana(*a)))
            .map_err(|_| illegal(Answer::Pay(Payment::Mana(*a))))?;
    }
    let (Decision::Pay { actions, .. }
    | Decision::PayUnless { actions, .. }
    | Decision::PayX { actions, .. }
    | Decision::PayAttack { actions, .. }) = game.decision()
    else {
        unreachable!("still paying")
    };
    let spend = actions
        .iter()
        .find(|a| match (a, payment.life) {
            (Payment::Spend(_), 0) => true,
            (Payment::SpendPayingLife(_, life), paid) => *life == paid,
            _ => false,
        })
        .copied()
        .ok_or_else(|| Stop::Illegal {
            what: "a payment the solver found doesn't pay".into(),
        })?;
    match game.step(Answer::Pay(spend)) {
        Ok(_) => Ok(()),
        // Paid, what follows is something the engine refuses: that, by
        // name, not the payment called illegal.
        Err(Rejected::Refused { card, refusal }) => Err(Stop::Refused {
            card,
            node: refusal.node,
            why: refusal.why,
        }),
        Err(Rejected::Illegal(_)) => Err(illegal(Answer::Pay(spend))),
    }
}

/// The mana abilities a payment may activate without a line saying so:
/// not one that puts a counter on its source, whose line the log prints as
/// it is activated (Wall of Roots, `counter_mana`).
fn unlogged_mana(game: &Game, p: PlayerId) -> Vec<ManaActivation> {
    game.mana_options(p)
        .into_iter()
        .filter(|a| {
            game.mana_counter(a).is_none()
                && game.mana_removes(a).is_none()
                && game.mana_spends_here(a)
        })
        .collect()
}

/// A revealed hand as the log lists it, with a split card's halves, which
/// some logs list beside it ("[Ice], [Fire], [Fire // Ice]"), dropped: one
/// card, not three.
fn split_halves_once(names: Vec<String>) -> Vec<String> {
    let mut out = names.clone();
    for n in &names {
        if let Some((a, b)) = n.split_once(" // ") {
            for half in [a, b] {
                if let Some(k) = out.iter().position(|x| x == half) {
                    out.remove(k);
                }
            }
        }
    }
    out
}

/// A counter as the log names its kind: "+1/+1", "-0/-1", or a name.
/// A line of loyalty counters put on or removed from one card: its name,
/// and how many.
fn loyalty_line(counters: &[log::Counted]) -> Option<(&str, u32)> {
    let [counted] = counters else {
        return None;
    };
    let log::Target::Object(Object::Card(c)) = &counted.on else {
        return None;
    };
    (counter_kind(&counted.kind) == Counter::loyalty()).then_some((c.name(), counted.count))
}

fn counter_kind(kind: &str) -> Counter {
    Counter::named(kind)
}

/// How many of the words a log prints of an ability, cut off at "...",
/// its Oracle text has after its cost.
fn shared_words(said: &str, oracle: &str) -> usize {
    let effect = oracle.split_once(": ").map_or(oracle, |(_, e)| e);
    words_in_common(said, effect)
}

/// How many of the words a line prints, cut short with "..." or not, are
/// among `oracle`'s, all of it: a triggered ability's line has no cost to
/// leave out, and a colon in it is a granted ability's or reminder text's
/// (Glaring Fleshraker's "Sacrifice this token: Add {C}").
fn words_in_common(said: &str, oracle: &str) -> usize {
    let words = |t: &str| -> Vec<String> {
        t.split(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '(' | ')'))
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let theirs = words(oracle);
    words(said.trim_end_matches("..."))
        .iter()
        .filter(|w| theirs.contains(w))
        .count()
}

fn describe(payment: &Paid) -> String {
    let mana = if payment.mana.is_empty() {
        "paid from the pool".into()
    } else {
        let mana: Vec<String> = payment
            .mana
            .iter()
            .map(|a| {
                let taps: Vec<String> = a.taps.ids().iter().map(|o| format!("#{}", o.0)).collect();
                match taps.as_slice() {
                    [] => format!("#{} for {}", a.source.0, a.adds),
                    _ => format!("#{} for {} tapping {}", a.source.0, a.adds, taps.join(" ")),
                }
            })
            .collect();
        format!("tapping {}", mana.join(", "))
    };
    match payment.life {
        0 => mana,
        life => format!("{mana}, paying {life} life (CR 107.4f)"),
    }
}

/// A payment the solver found: the mana abilities activated, and the life
/// paid for the cost's Phyrexian symbols (CR 107.4f).
#[derive(Clone, Debug)]
struct Paid {
    mana: Vec<ManaActivation>,
    life: u32,
}

/// What a choice among these payments is gone back to for: `Back::Paid`
/// if they differ only in which permanents tap, otherwise
/// `Back::Unplayable`, since life paid (a Phyrexian symbol), damage, a
/// counter or a sacrifice can trigger too.
fn paid_back(game: &Game, payments: &[Paid]) -> Back {
    if payments
        .iter()
        .all(|p| p.life == 0 && p.mana.iter().all(|a| game.mana_activation_only_taps(a)))
    {
        Back::Paid
    } else {
        Back::Unplayable
    }
}

/// The payments of `owed`, those paying the least life for its Phyrexian
/// symbols first (CR 107.4f), each way of paying the rest with mana as
/// `solve_mana` orders them: the log never says that life was paid, and
/// life totals aren't printed, so as with a shock land, a spell's cost is
/// paid with life only once paying it with mana left a later line
/// unfollowed (`aim_and_pay` keeps the others to go back to; an unless or
/// an attack's cost takes the first). Life the player doesn't have isn't
/// paid (CR 119.4), nor all they have, which would lose them the game (CR
/// 704.5a) where the log plays on.
fn solve(owed: &ManaCost, pool: ManaPool, life: i32, options: &[ManaActivation]) -> Vec<Paid> {
    owed.life_options()
        .into_iter()
        .filter(|(_, paid)| *paid == 0 || life > *paid as i32)
        .flat_map(|(cost, paid)| {
            solve_mana(&cost, pool, options)
                .into_iter()
                .map(move |mana| Paid { mana, life: paid })
        })
        .collect()
}

/// How many nodes the payment search visits before it settles for what it
/// has found.
const SEARCH: usize = 20_000;

/// Every set of mana abilities, at most one per source, whose mana with
/// the pool's pays `owed` and none of which is needed, the fewest
/// activations first, then those leaving the most flexible sources
/// untapped. The log never says which lands paid, so the replay tries
/// these in order.
fn solve_mana(
    owed: &ManaCost,
    pool: ManaPool,
    options: &[ManaActivation],
) -> Vec<Vec<ManaActivation>> {
    // An ability that sacrifices another permanent can be activated again
    // for another (Skirk Prospector's "Sacrifice a Goblin"), as one that
    // taps others can for others (Birchlore Rangers's two Elves): each
    // choice of what it sacrifices or taps is a source of its own.
    type Key = (ObjectId, Option<ObjectId>, crate::game::Taps);
    let mut sources: BTreeMap<Key, Vec<ManaActivation>> = BTreeMap::new();
    for m in options {
        let other = m.sacrifices.filter(|o| *o != m.source);
        sources
            .entry((m.source, other, m.taps))
            .or_default()
            .push(*m);
    }
    // Sources that cost mana last, so the mana they spend is made first;
    // before them, those that tap others, each of which could have made
    // mana of its own.
    let mut sources: Vec<Vec<ManaActivation>> = sources.into_values().collect();
    sources.sort_by_key(|v| {
        (
            v.iter().any(|a| !a.pays.is_empty()),
            v.iter().any(|a| !a.taps.is_empty()),
        )
    });
    let filters = sources
        .iter()
        .filter(|v| v.iter().any(|a| !a.pays.is_empty()))
        .count();
    let first_filter = sources.len() - filters;
    let most = owed.generic
        + owed
            .shards
            .iter()
            .map(|s| match s {
                crate::mana::Shard::TwoOr(_) => 2,
                _ => 1,
            })
            .sum::<u32>();
    struct Search<'a> {
        owed: &'a ManaCost,
        sources: &'a [Vec<ManaActivation>],
        most: u32,
        first_filter: usize,
        visited: usize,
        out: Vec<Vec<ManaActivation>>,
    }
    impl Search<'_> {
        fn go(&mut self, i: usize, pool: ManaPool, chosen: &mut Vec<ManaActivation>) {
            self.visited += 1;
            if self.visited > SEARCH {
                return;
            }
            if !self.owed.payments(&pool).is_empty() {
                self.out.push(chosen.clone());
                return;
            }
            if i == self.sources.len() {
                return;
            }
            // Enough sources need no more, though the wrong kind of mana
            // can still be filtered: each source spends at least one mana
            // of a payment, so one needs no more sources than its mana
            // symbols, however much each makes (Wild Growth's Forest).
            if chosen.len() as u32 >= self.most && i < self.first_filter {
                if self.first_filter < self.sources.len() {
                    self.go(self.first_filter, pool, chosen);
                }
                return;
            }
            for a in &self.sources[i] {
                if !pool.contains(&a.pays) || chosen.iter().any(|b| taps_what(a, b)) {
                    continue;
                }
                let mut more = pool.minus(&a.pays);
                more.add_all(&a.adds);
                chosen.push(*a);
                self.go(i + 1, more, chosen);
                chosen.pop();
            }
            self.go(i + 1, pool, chosen);
        }
    }
    let mut s = Search {
        owed,
        sources: &sources,
        most,
        first_filter,
        visited: 0,
        out: Vec::new(),
    };
    s.go(0, pool, &mut Vec::new());
    let per_source: HashMap<ObjectId, usize> = sources
        .iter()
        .filter_map(|v| Some((v.first()?.source, v.len())))
        .collect();
    let mut out = s.out;
    out.sort_by_key(|p| {
        (
            p.len(),
            p.iter().map(|a| per_source[&a.source]).sum::<usize>(),
        )
    });
    // Then each with a filter land run on mana it leaves, the more mana
    // floating for a later spell this step (Flooded Grove's {G}{G} from
    // one {G}, paying two Fyndhorn Elves): never the first tried, as
    // nothing so far needs it.
    let filters: Vec<&ManaActivation> = options.iter().filter(|a| !a.pays.is_empty()).collect();
    let mut floated = Vec::new();
    for p in out.iter().take(8) {
        let mut after = pool;
        for a in p {
            after = after.minus(&a.pays);
            after.add_all(&a.adds);
        }
        for f in &filters {
            if p.iter().any(|a| a.source == f.source || taps_what(a, f)) || !after.contains(&f.pays)
            {
                continue;
            }
            let mut more = after.minus(&f.pays);
            more.add_all(&f.adds);
            if more.total() > after.total() && !owed.payments(&more).is_empty() {
                let mut with = p.clone();
                with.push(**f);
                floated.push(with);
            }
        }
    }
    out.extend(floated);
    // Sacrifices last, a source's of itself after any of another, so
    // nothing sacrificed is needed for a later activation.
    for p in &mut out {
        p.sort_by_key(|a| match a.sacrifices {
            None => 0,
            Some(o) if o != a.source => 1,
            Some(_) => 2,
        });
    }
    out
}

/// Whether two activations' costs tap the same permanent, which can be
/// tapped once (CR 701.26a). A source whose ability has no {T} can still
/// be tapped by another's cost (Heritage Druid, by Birchlore Rangers).
fn taps_what(a: &ManaActivation, b: &ManaActivation) -> bool {
    let tapped = |x: &ManaActivation| {
        x.taps
            .ids()
            .iter()
            .copied()
            .chain(x.taps_source.then_some(x.source))
            .collect::<Vec<_>>()
    };
    let b = tapped(b);
    tapped(a).iter().any(|o| b.contains(o))
}

/// The index of the one "•" line of `text` that `said` is, its numbers
/// as digits: whole, or cut short with "..." and beginning exactly one.
/// `None` if it is none of them, or begins more than one.
fn bullet_said(text: &str, said: &str) -> Option<usize> {
    let said = digits(said.trim());
    let mut matching = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix('•'))
        .map(|m| digits(m.trim()))
        .enumerate()
        .filter(|(_, m)| match said.strip_suffix("...") {
            Some(cut) => m.starts_with(cut.trim_end()),
            None => *m == said,
        });
    match (matching.next(), matching.next()) {
        (Some((k, _)), None) => Some(k),
        _ => None,
    }
}

/// A mode's text as the log prints it: numbers as digits ("Draw 2 cards,
/// then discard 2 cards." for Izzet Charm's "Draw two cards, then discard
/// two cards.").
fn digits(text: &str) -> String {
    const WORDS: [&str; 10] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    text.split(' ')
        .map(|w| {
            let bare = w.trim_end_matches(|c: char| !c.is_alphanumeric());
            match WORDS.iter().position(|n| bare.eq_ignore_ascii_case(n)) {
                Some(k) => format!("{}{}", k + 1, &w[bare.len()..]),
                None => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The companion a line puts into its owner's hand: "casts ability from
/// [X] ( Put X into your hand.)." (CR 116.2g).
fn companion_put(a: &log::Activation) -> Option<&str> {
    let Object::Card(card) = &a.card else {
        return None;
    };
    let name = card.name();
    (a.targets.is_empty() && a.ability.trim() == format!("Put {name} into your hand."))
        .then_some(name)
}

/// The card one stun counter comes off, as a log line names it.
fn stun_counter(counters: &[log::Counted]) -> Option<&str> {
    match counters {
        [log::Counted {
            count: 1,
            kind,
            on: log::Target::Object(Object::Card(card)),
        }] if kind == "stun" => Some(card.name()),
        _ => None,
    }
}

/// A coin's side called, "heads" or "'heads'" as newer logs quote it:
/// `Some(true)` for heads.
fn coin_side(w: &str) -> Option<bool> {
    match w.trim_matches('\'') {
        "heads" => Some(true),
        "tails" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Mana, Taps};

    /// Valakut's "a Mountain" and "five other Mountains" name the type;
    /// landwalk and landcycling, one word with it, don't.
    #[test]
    fn rules_text_names_a_land_type_as_a_word() {
        let valakut = "Whenever a Mountain you control enters, if you control at least five other Mountains, you may have this land deal 3 damage to any target.";
        assert!(names_land_type(valakut, "Mountain"));
        assert!(names_land_type("five other Mountains", "Mountain"));
        assert!(!names_land_type(valakut, "Forest"));
        assert!(!names_land_type("Mountainwalk", "Mountain"));
        assert!(!names_land_type("Forestcycling {2}", "Forest"));
        assert!(names_land_type("Plains you control", "Plains"));
    }

    /// Glaring Fleshraker's two triggers: the first's text holds a colon,
    /// in the ability its token has, which is no cost to leave out.
    #[test]
    fn a_trigger_line_reads_as_the_whole_of_its_ability() {
        let spawn = "Whenever you cast a colorless spell, create a 0/1 colorless Eldrazi Spawn creature token with \"Sacrifice this token: Add {C}.\"";
        let damage = "Whenever another colorless creature you control enters, this creature deals 1 damage to each opponent.";
        let all = [spawn, damage];
        assert!(reads_best(spawn, spawn, &all));
        assert!(!reads_best(spawn, damage, &all));
        assert!(reads_best(damage, damage, &all));
        assert!(!reads_best(damage, spawn, &all));
    }

    fn activation(source: u32, adds: Mana, taps_source: bool, taps: &[u32]) -> ManaActivation {
        let taps: Vec<ObjectId> = taps.iter().map(|o| ObjectId(*o)).collect();
        ManaActivation {
            source: ObjectId(source),
            ability: Ability::Unread(0),
            adds: ManaPool::of([adds]),
            pays: ManaPool::default(),
            sacrifices: None,
            taps_source,
            taps: Taps::of(&taps),
        }
    }

    /// Llanowar Elves (1) taps itself for {G}; Birchlore Rangers (2) taps
    /// two Elves for {U}, itself and Llanowar, or itself and Elvish
    /// Visionary (3), which makes no mana. {G}{U} is paid only with the
    /// Visionary tapped: Llanowar can't be tapped twice (CR 701.26a).
    #[test]
    fn no_permanent_is_tapped_by_two_activations() {
        let cost = ManaCost::parse("{G}{U}").unwrap().unwrap();
        let llanowar = activation(1, Mana::Green, true, &[]);
        let with_llanowar = activation(2, Mana::Blue, false, &[1, 2]);
        let with_visionary = activation(2, Mana::Blue, false, &[2, 3]);
        let found = solve_mana(&cost, ManaPool::default(), &[llanowar, with_llanowar]);
        assert!(found.is_empty(), "{found:?}");
        let found = solve_mana(
            &cost,
            ManaPool::default(),
            &[llanowar, with_llanowar, with_visionary],
        );
        assert_eq!(found, vec![vec![llanowar, with_visionary]]);
    }

    /// Birchlore Rangers (1) has no {T}: with three more Elves it taps
    /// itself and one, then the other two, for {U}{U}; and it taps Heritage
    /// Druid (5), whose own ability tapped three others for {G}.
    #[test]
    fn a_source_without_its_tap_is_activated_again_and_tapped_by_another() {
        let uu = ManaCost::parse("{U}{U}").unwrap().unwrap();
        let first = activation(1, Mana::Blue, false, &[1, 2]);
        let second = activation(1, Mana::Blue, false, &[3, 4]);
        let found = solve_mana(&uu, ManaPool::default(), &[first, second]);
        assert_eq!(found, vec![vec![first, second]]);
        let gu = ManaCost::parse("{G}{U}").unwrap().unwrap();
        let druid = activation(5, Mana::Green, false, &[2, 3, 4]);
        let birchlore = activation(1, Mana::Blue, false, &[1, 5]);
        let found = solve_mana(&gu, ManaPool::default(), &[druid, birchlore]);
        assert_eq!(found, vec![vec![birchlore, druid]]);
    }
}
