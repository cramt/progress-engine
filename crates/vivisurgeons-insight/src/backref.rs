//! References back as pointers ([backref] in semantics/).
//!
//! A reference ("it", "that creature", "the exiled card", "those cards")
//! means an object some earlier part of the text introduced. This module
//! says which: [`introduces`] is the one definition of what introduces an
//! object, a walk lists every introducer and reference of a face in reading
//! order, and the resolver picks, for each reference, the introducers it
//! can mean and the one it does (the nearest that fits).
//!
//! Reading order is the walk's order (fields in declaration order, which is
//! reading order for almost every node) with three changes: an object is
//! introduced after its own parts, so "enchantments with the same name as
//! that enchantment" cannot point at the set it sits in; an effect's made
//! objects (tokens, the cards a draw or mill moves) are introduced after the
//! effect's parts; and an `If` or `ForEach` whose clause trails
//! (`ClauseOrder::Trailing`) is read effects first.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use crate::ast::*;
use crate::walk::{Visitor, Walk};

// ---------------------------------------------------------------- introducers

/// A node of a tree that may introduce objects.
pub enum Node<'a> {
    Object(&'a Objects),
    /// An effect, which may make objects no `Objects` names.
    Effect(&'a Effect),
    /// A keyword whose ability exiles a card a linked ability names
    /// (hideaway, CR 702.75a).
    Keyword(&'a Keyword),
}

/// Where a node is said, as far as introducing goes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    /// Inside an amount: "equal to the number of creatures you control"
    /// counts objects and names none.
    pub in_amount: bool,
    /// Inside a condition that only asks whether such objects exist ("if
    /// you control a Human").
    pub in_existence: bool,
}

/// Whether `node`, said at `at`, introduces an object a later reference
/// may point back at. Every pointer counts introducers by this, so it is
/// the one definition ([backref]):
///
/// - an object introduces unless it is itself a reference (a pointer,
///   `Itself`, the card, the granting card, the ability), a player or a
///   counter, or is said inside an amount or an existence condition; the
///   counters a `CountersPut` event puts do introduce, for "those kinds of
///   counters" (`Collect` decides that, since only it sees the event);
/// - a target always introduces, wherever it is said: it is chosen as the
///   spell or ability is put on the stack (CR 601.2c);
/// - an effect that makes, moves or picks objects no `Objects` names
///   introduces them: tokens, the cards a draw, mill, look or reveal moves,
///   a copy of a spell, the cards of a zone exiled or discarded whole, the
///   pile a dig reveals, a manifested or cloaked card, one of each kind
///   chosen;
/// - hideaway introduces the card it exiles;
/// - the objects of a keyword an effect grants, removes or sets ("enchant
///   creature you control", "protection from creatures") are a quality and
///   introduce nothing, as a static's keywords don't (`Collect` skips them).
pub fn introduces(node: Node, at: Place) -> bool {
    match node {
        Node::Object(o) => {
            if reference(o).is_some() || not_object(&o.filter) {
                return false;
            }
            if matches!(
                o.quant,
                Quant::SelfRef | Quant::Granter | Quant::ThisAbility | Quant::Itself | Quant::Made
            ) {
                return false;
            }
            targeted(o) || !(at.in_amount || at.in_existence)
        }
        Node::Effect(e) => made(e).is_some(),
        Node::Keyword(k) => k.name == "hideaway",
    }
}

/// What kind of reference back an object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// Not yet a pointer: what its words say it may mean.
    Text(Hint),
    /// Each one of a set in turn, said inside its filter or amount: a
    /// bound variable, never a pointer.
    Itself,
    // Pointers, which the resolver checks rather than resolves.
    BackRef,
    LinkedBackRef,
    BackRefs,
    Rest,
    /// A reference to a binder ([binders]), which `binders` reads.
    Bound,
}

/// Whether an object is a reference back, and what kind.
pub fn reference(o: &Objects) -> Option<Kind> {
    Some(match o.quant {
        Quant::Unresolved(h) => Kind::Text(h),
        Quant::Itself => Kind::Itself,
        Quant::BackRef { .. } => Kind::BackRef,
        Quant::LinkedBackRef { .. } => Kind::LinkedBackRef,
        Quant::BackRefs(_) => Kind::BackRefs,
        Quant::Rest { .. } | Quant::RestOfEither(_) => Kind::Rest,
        Quant::Bound(_) | Quant::Introduced(_) | Quant::LinkedBound { .. } | Quant::Bounds(_) => {
            Kind::Bound
        }
        _ => return None,
    })
}

/// A target, chosen as the spell or ability is put on the stack.
/// Reflexive triggers' effects, by `verb_of`.
const REFLEXIVE: [&str; 3] = ["WhenYouDo", "WhenYouDoIf", "WhenThisWay"];

/// Whether an object's words say "that player" ("that player controls",
/// "from that player's graveyard"): a pass's player, inside a loop over
/// players.
pub(crate) fn says_that_player(o: &Objects) -> bool {
    struct Says(bool);
    impl Visitor for Says {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            false
        }
        fn player(&mut self, p: &mut Player) {
            self.0 |= *p == Player::That;
        }
    }
    let mut s = Says(false);
    o.clone().walk(&mut s);
    s.0
}

pub(crate) fn targeted(o: &Objects) -> bool {
    matches!(
        o.quant,
        Quant::Target { .. }
            | Quant::AnyTarget { .. }
            | Quant::AnyOtherTarget { .. }
            | Quant::AnyNumberOfTarget
            | Quant::AnyNumberOfOtherTarget
            | Quant::OtherTarget { .. }
    )
}

fn is_counter(f: &Filter) -> bool {
    matches!(f.kind, Some(Noun::Counter(_)))
}

fn not_object(f: &Filter) -> bool {
    // "any number of target players or planeswalkers" (Kaboom!): objects
    // too, which "for each of them" goes over.
    let or_object = f.or.as_ref().is_some_and(|o| !not_object(o));
    matches!(
        f.kind,
        Some(Noun::Player | Noun::Opponent | Noun::Counter(_) | Noun::ManaSymbol)
    ) && !or_object
}

/// The verb of the objects an effect makes that no `Objects` names.
pub(crate) fn made(e: &Effect) -> Option<String> {
    Some(match e {
        Effect::Create { .. }
        | Effect::CreateNamed { .. }
        | Effect::CreateAttached { .. }
        | Effect::CreateThose { .. }
        | Effect::CreateThosePlus { .. }
        | Effect::CreateThoseAs { .. }
        | Effect::CreateCopy { .. }
        | Effect::Amass { .. } => TOKEN.into(),
        Effect::RevealTop { .. } => "RevealTop".into(),
        Effect::LookAtTop { .. } => "LookAtTop".into(),
        Effect::Mill { .. } => "Mill".into(),
        Effect::Draw { .. } => "Draw".into(),
        Effect::Copy { .. } => "Copy".into(),
        Effect::ExileZone(_) => "ExileZone".into(),
        // "chooses an artifact, a creature, an enchantment, and a
        // planeswalker from among …": the picks, which only filters name.
        Effect::Choose(Choice::OneOfEach { .. }) => "Choose".into(),
        Effect::DiscardHand(_) => "DiscardHand".into(),
        Effect::RevealHand(_) => "RevealHand".into(),
        Effect::UntilFound { verb, .. } | Effect::DigUntilTotal { verb, .. } => {
            format!("UntilFound>{verb:?}+Reveal")
        }
        Effect::Action { name, .. } => match name.as_str() {
            "investigate" | "incubate" | "populate" | "amass" => TOKEN.into(),
            // "bolster 2. The chosen creature gains trample" (Optimus
            // Prime, Hero): the creature bolster chose (CR 701.39a,
            // [bolster-chooses]).
            "manifest" | "manifest dread" | "cloak" | "venture into the dungeon" | "bolster" => {
                format!("Action>{name}")
            }
            _ => return None,
        },
        _ => return None,
    })
}

const TOKEN: &str = "@token";

fn token_of(e: &Effect) -> Option<Token> {
    match e {
        Effect::Create { token, .. }
        | Effect::CreateNamed { token, .. }
        | Effect::CreateAttached { token, .. }
        | Effect::CreateThosePlus { token, .. }
        | Effect::CreateThoseAs { token, .. } => Some(token.clone()),
        _ => None,
    }
}

// ---------------------------------------------------------------- the walk

/// The name of a node's variant, from its `Debug`, without formatting the
/// rest of it.
fn head(x: &dyn fmt::Debug) -> String {
    struct Head(String, bool);
    impl fmt::Write for Head {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            if self.1 {
                return Err(fmt::Error);
            }
            for c in s.chars() {
                if c == ' ' || c == '(' || c == '{' {
                    self.1 = true;
                    return Err(fmt::Error);
                }
                self.0.push(c);
            }
            Ok(())
        }
    }
    let mut h = Head(String::new(), false);
    let _ = write!(h, "{x:?}");
    h.0
}

fn verb_of(e: &Effect) -> String {
    match e {
        Effect::Move { to, .. } => format!("Move>{}", head(to)),
        Effect::UntilFound { verb, .. } => format!("UntilFound>{verb:?}"),
        Effect::Action { name, .. } => format!("Action>{name}"),
        // The attacker a creature must block is never that creature
        // ([blocks-this-turn]).
        Effect::Restrict {
            rule: Restriction::BlocksThisTurn(Some(_)) | Restriction::BlocksThisCombat(Some(_)),
            ..
        } => "Restrict>Blocks".into(),
        Effect::Sacrifice {
            who: Player::You, ..
        } => "Sacrifice>You".into(),
        _ => head(e),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Role {
    Intro,
    /// Objects an effect made that no `Objects` names.
    Made,
    SelfMention,
    Ref(Kind),
    /// A reference to a player or a counter: no object.
    OutOfScope,
    /// An object that introduces nothing ([`introduces`]).
    Skip,
}

#[derive(Clone, Debug)]
struct Ev {
    /// The object's index in walk order, if the event is one.
    decl: Option<usize>,
    role: Role,
    obj: Option<Objects>,
    token: Option<Token>,
    verb: String,
    in_trigger: bool,
    /// Ancestor frames, outermost first.
    frames: Vec<usize>,
    /// Ancestor objects (event ids), outermost first.
    anc: Vec<usize>,
    effect_frame: Option<usize>,
    /// The ability (no wrapper) it is said in, by walk order.
    scope_root: usize,
    /// The index of the effect it is said in within that ability's own
    /// list of effects, if any.
    top_effect: Option<usize>,
    /// It is a `ForEach`'s loop object.
    each_of_loop: bool,
    /// It is the source of a `Damage`, the subject of "deals".
    subject: bool,
    /// It is the object of a `ControllerOf`: "its controller".
    controller_of: bool,
    /// It is the object of a `ControllerOf` that repeats one already said in
    /// this ability: the tree says the player again where the text doesn't.
    repeated: bool,
    /// It is itself what a `Damage` is dealt to, or what a `DamageDivided`
    /// divides among: not an object said inside the recipient ("its
    /// controller", "the player it's attacking").
    recipient: bool,
    /// It is what an `Attach` attaches, the object before "to".
    attached: bool,
    /// It is said in an attack event: the event's number, and whether it is
    /// what is attacked rather than the attacker ([attack-recipient]).
    attack: Option<(usize, bool)>,
    /// It is said in one option of a trigger event's `Or`: the `Or`'s number
    /// and the option's ([or-either-object]).
    trigger_option: Option<(usize, usize)>,
    /// It is the cards a draw or a mill of more than one card made, or the
    /// tokens a creation of more than one made ([property-of-one]).
    many: bool,
    /// For each `Modal` it is said in, outermost first: the Modal's frame
    /// and the mode ([mode-scope]).
    modes: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fk {
    Root,
    Effect,
    Cond,
    Amount,
    Cost,
    /// A static ability, which may hold a condition said after it.
    Static,
    Ability,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Trail {
    No,
    /// A trailing "if": its effects, then its condition.
    CondLast,
    /// A trailing "for each": its effects, then its object.
    EachLast,
}

#[derive(Clone, Copy, Debug)]
enum Item {
    Ev(usize),
    Fr(usize),
}

#[derive(Debug)]
struct Frame {
    kind: Fk,
    trail: Trail,
    items: Vec<Item>,
    verb: String,
}

/// The events of one line, in a tree of frames.
struct Collect {
    evs: Vec<Ev>,
    frames: Vec<Frame>,
    stack: Vec<usize>,
    obj_stack: Vec<usize>,
    decl: usize,
    /// Whether each `ability()` call pushed a frame.
    ab_stack: Vec<bool>,
    top: bool,
    /// Effects open at the top ability's level: 0 means trigger or cost.
    effects_open: usize,
    top_kind: &'static str,
    /// Each nested ability open: its kind and how many effects it began.
    nested: Vec<(&'static str, usize)>,
    /// Keywords of a `Keywords` line that introduce.
    keywords: usize,
    /// The abilities (no wrappers) open, by walk order, and the index of
    /// the effect each is in within its own list.
    roots: Vec<(usize, Option<usize>)>,
    next_root: usize,
    /// The `Damage` frame whose source is the next object entered.
    subject_of: Option<usize>,
    /// The `Attach` frame whose attached object is the next one entered.
    attach_of: Option<usize>,
    /// The next object entered is a `ControllerOf`'s.
    controller_next: bool,
    /// The recipients of the `Damage` being read, in walk order.
    recipient_next: Vec<Objects>,
    /// The objects of the keywords the effect being read grants, removes
    /// or sets ("enchant creature you control"): a quality, which
    /// introduces nothing ([`introduces`]).
    keyword_objects_next: Vec<Objects>,
    /// The objects of the attack event being read, in walk order: its
    /// number and whether each is a recipient.
    attack_next: Vec<(Objects, usize, bool)>,
    attacks: usize,
    /// The objects of each option of a trigger event's `Or`, by walk order:
    /// (first, past the last, the `Or`'s number, the option).
    trigger_options: Vec<(usize, usize, usize, usize)>,
    trigger_ors: usize,
    /// The counters of the `CountersPut` event being read, which introduce
    /// ([backref]: Aragorn, Company Leader's "those kinds of counters").
    counters_next: Option<Objects>,
    /// Each `Modal` open: its frame, where each mode's effects end (counted
    /// over all its modes), and how many of its effects have begun.
    modals: Vec<(usize, Vec<usize>, usize)>,
}

const EXISTENTIAL: [&str; 16] = [
    // "If you revealed a Dragon card or controlled a Dragon as you cast
    // this spell" (Silumgar's Scorn): what was so as it was cast is a
    // description, never an object a later "that spell" names.
    "AsYouCastIt",
    "YouControl",
    "YouDontControl",
    "PlayerControls",
    "ControlsMore",
    "AmountIs",
    "DidThisTurn",
    "DidThisGame",
    "ThereAre",
    "HasMore",
    "Total",
    "PlayerHas",
    "ZoneHasCards",
    "NthSpellThisTurn",
    "AttackedWithThisTurn",
    "AttackedWithThisCombat",
];

impl Collect {
    fn new() -> Self {
        Collect {
            evs: Vec::new(),
            frames: vec![Frame {
                kind: Fk::Root,
                trail: Trail::No,
                items: Vec::new(),
                verb: String::new(),
            }],
            stack: vec![0],
            obj_stack: Vec::new(),
            decl: 0,
            ab_stack: Vec::new(),
            top: true,
            effects_open: 0,
            top_kind: "",
            nested: Vec::new(),
            keywords: 0,
            roots: Vec::new(),
            next_root: 0,
            subject_of: None,
            attach_of: None,
            controller_next: false,
            recipient_next: Vec::new(),
            keyword_objects_next: Vec::new(),
            attack_next: Vec::new(),
            attacks: 0,
            trigger_options: Vec::new(),
            trigger_ors: 0,
            modals: Vec::new(),
            counters_next: None,
        }
    }

    fn push_frame(&mut self, kind: Fk, verb: String) {
        let id = self.frames.len();
        self.frames.push(Frame {
            kind,
            trail: Trail::No,
            items: Vec::new(),
            verb,
        });
        self.stack.push(id);
    }

    fn pop_frame(&mut self) -> usize {
        let id = self.stack.pop().expect("a frame is open");
        let parent = self.here();
        self.frames[parent].items.push(Item::Fr(id));
        id
    }

    fn here(&self) -> usize {
        *self.stack.last().expect("the root frame")
    }

    fn in_kind(&self, k: Fk) -> bool {
        self.stack.iter().any(|&f| self.frames[f].kind == k)
    }

    fn place(&self) -> Place {
        // "Roll a d20 and add the number of creature cards in your
        // graveyard …" (Revivify): the cards the roll counts are said, and
        // a row's "those cards" is them ([die-roll-add]).
        let roll_counts = |w: &[usize]| {
            self.frames[w[0]].kind == Fk::Effect
                && self.frames[w[0]].verb == "RollDie"
                && self.frames[w[1]].kind == Fk::Amount
                && self.frames[w[1]].verb == "CountOf"
        };
        let amounts = self
            .stack
            .iter()
            .filter(|&&f| self.frames[f].kind == Fk::Amount)
            .count();
        Place {
            in_amount: self.in_kind(Fk::Amount)
                && !(amounts == 1 && self.stack.windows(2).any(roll_counts)),
            in_existence: self.stack.iter().any(|&f| {
                self.frames[f].kind == Fk::Cond
                    && EXISTENTIAL.contains(&self.frames[f].verb.as_str())
            }),
        }
    }

    /// The verb an object said here is the object of.
    fn cur_verb(&self) -> String {
        for &f in self.stack.iter().rev() {
            match self.frames[f].kind {
                Fk::Effect | Fk::Cost => return self.frames[f].verb.clone(),
                Fk::Ability => break,
                _ => {}
            }
        }
        if let Some((k, n)) = self.nested.last() {
            return if *k == "Triggered" && *n == 0 {
                "@trigger".into()
            } else {
                "@granted".into()
            };
        }
        match self.top_kind {
            "Triggered" if self.effects_open == 0 => "@trigger".into(),
            k => format!("@{k}"),
        }
    }

    fn effect_in_ability(&self) -> bool {
        for &f in self.stack.iter().rev() {
            match self.frames[f].kind {
                Fk::Effect => return true,
                Fk::Ability => return false,
                _ => {}
            }
        }
        false
    }

    /// "Whenever a creature attacks you or a planeswalker you control":
    /// the attacker and the objects attacked, in the order they are walked.
    fn attack_said(&mut self, e: Option<&Event>) {
        // "Whenever enchanted creature attacks and isn't blocked": an
        // attacker with nothing attacked said ([attacking-is-the-attacker]).
        if let Some(Event::Attacks(what) | Event::AttacksUnblocked { what, .. }) =
            e.map(attack_event)
        {
            let n = self.attacks;
            self.attacks += 1;
            self.attack_next = vec![(what.clone(), n, false)];
            return;
        }
        let Some(Event::AttacksAnyOf { what, to }) = e.map(attack_event) else {
            return;
        };
        fn recipients(r: &Recipient, out: &mut Vec<Objects>) {
            match r {
                Recipient::Objects(o) => out.push(o.clone()),
                Recipient::Or(v) => v.iter().for_each(|r| recipients(r, out)),
                _ => {}
            }
        }
        let mut to_objs = Vec::new();
        to.iter().for_each(|r| recipients(r, &mut to_objs));
        let n = self.attacks;
        self.attacks += 1;
        self.attack_next = std::iter::once((what.clone(), n, false))
            .chain(to_objs.into_iter().map(|o| (o, n, true)))
            .collect();
    }

    /// "Whenever you cast an instant or sorcery spell … or activate an
    /// ability …" (Bill Potts): the trigger event is an `Or`, walked option
    /// by option from the next object on, so each option's objects are a
    /// run of walk order.
    fn trigger_or_said(&mut self, e: Option<&Event>) {
        let Some(Event::Or(opts)) = e.map(attack_event) else {
            return;
        };
        let n = self.trigger_ors;
        self.trigger_ors += 1;
        let mut at = self.decl;
        for (k, opt) in opts.iter().enumerate() {
            let len = crate::binders::count_objects(opt);
            self.trigger_options.push((at, at + len, n, k));
            at += len;
        }
    }

    /// "For each creature exiled this way, its controller searches …. Those
    /// players put those cards onto the battlefield" (Winds of Abandon):
    /// "those players" says the exiled creatures again only to name their
    /// controllers, so it introduces nothing a later "those cards" could
    /// mean ([controller-said-again]).
    fn said_before(&self, o: &Objects) -> bool {
        let root = self.roots.last().map_or(0, |r| r.0);
        self.evs
            .iter()
            .any(|x| x.role == Role::Intro && x.scope_root == root && x.obj.as_ref() == Some(o))
    }

    fn trigger_option(&self, decl: Option<usize>) -> Option<(usize, usize)> {
        let d = decl?;
        self.trigger_options
            .iter()
            .find(|(a, b, ..)| (*a..*b).contains(&d))
            .map(|&(.., n, k)| (n, k))
    }

    /// The mode of each open `Modal` the next object is said in.
    fn modes(&self) -> Vec<(usize, usize)> {
        self.modals
            .iter()
            .filter(|m| m.2 > 0)
            .map(|(f, ends, begun)| (*f, ends.iter().filter(|&&e| e < *begun).count()))
            .collect()
    }

    fn effect_frame(&self) -> Option<usize> {
        self.stack
            .iter()
            .rev()
            .find(|&&f| self.frames[f].kind == Fk::Effect)
            .copied()
    }

    fn new_ev(&mut self, decl: Option<usize>, role: Role, obj: Option<Objects>) -> usize {
        let verb = self.cur_verb();
        let in_trigger = match self.nested.last() {
            Some((k, n)) => *k == "Triggered" && *n == 0 && !self.effect_in_ability(),
            None => {
                self.top_kind == "Triggered"
                    && self.effects_open == 0
                    && self.effect_frame().is_none()
            }
        };
        let id = self.evs.len();
        let (scope_root, top_effect) = self.roots.last().copied().unwrap_or((0, None));
        let here = &self.frames[self.here()];
        let each_of_loop = here.kind == Fk::Effect
            && decl.is_some()
            && (here.verb == "ForEach" && here.items.is_empty()
                || crate::binders::DELAYED.contains(&here.verb.as_str())
                    && obj.as_ref().is_some_and(crate::binders::delayed_binds));
        self.evs.push(Ev {
            decl,
            role,
            obj,
            token: None,
            verb,
            in_trigger,
            frames: self.stack.clone(),
            anc: self.obj_stack.clone(),
            effect_frame: self.effect_frame(),
            scope_root,
            top_effect,
            each_of_loop,
            subject: false,
            controller_of: false,
            repeated: false,
            recipient: false,
            attached: false,
            attack: None,
            trigger_option: self.trigger_option(decl),
            many: false,
            modes: self.modes(),
        });
        id
    }
}

fn trigger_event(t: &Trigger) -> Option<&Event> {
    match t {
        Trigger::When(e) | Trigger::WhenAndAt(e, _) => Some(e),
        Trigger::InterveningIf(t, _) => trigger_event(t),
        Trigger::At(_) | Trigger::State(_) => None,
    }
}

/// The attack an event is, through what only qualifies it.
fn attack_event(e: &Event) -> &Event {
    match e {
        Event::While { event, .. }
        | Event::AndIf { event, .. }
        | Event::InterveningIf { event, .. }
        | Event::CausedBy { event, .. }
        | Event::FirstTimeEachTurn(event) => attack_event(event),
        e => e,
    }
}

fn marked_how(f: &Filter) -> Option<Marked> {
    f.posts.iter().find_map(|p| match p {
        Post::Marked(h) | Post::MarkedBy { how: h, .. } | Post::MarkedFrom { how: h, .. } => {
            Some(*h)
        }
        _ => None,
    })
}

/// A link post on a reference: "the exiled card" said with
/// `ExiledWith(SelfRef)`, the verb of the linked ability it names.
fn linked_post(f: &Filter) -> Option<&'static str> {
    f.posts.iter().find_map(|p| match p {
        Post::ExiledWith(o) if o.quant == Quant::SelfRef => Some("Exile"),
        Post::CreatedWith(o) if o.quant == Quant::SelfRef => Some(TOKEN),
        Post::PutOntoBattlefieldWith(o) if o.quant == Quant::SelfRef => Some("Move>Battlefield"),
        _ => None,
    })
}

impl Visitor for Collect {
    fn enter(&mut self, o: &mut Objects) -> bool {
        let decl = self.decl;
        self.decl += 1;
        let place = self.place();
        let role = if let Some(k) = reference(o) {
            // A counter said again ("those kinds of counters") points at
            // the counters an event put; a player is out of scope.
            if not_object(&o.filter) && !is_counter(&o.filter) {
                Role::OutOfScope
            } else {
                Role::Ref(k)
            }
        } else if o.quant == Quant::SelfRef {
            Role::SelfMention
        } else if self.counters_next.as_ref() == Some(o) {
            self.counters_next = None;
            Role::Intro
        } else if let Some(i) = self.keyword_objects_next.iter().position(|x| x == o) {
            self.keyword_objects_next.remove(i);
            Role::Skip
        } else if introduces(Node::Object(o), place)
            && !(self.controller_next && self.said_before(o))
        {
            Role::Intro
        } else {
            Role::Skip
        };
        let id = self.new_ev(Some(decl), role.clone(), Some(o.clone()));
        if let Some(d) = self.subject_of.take() {
            self.evs[id].subject = d == self.here();
        }
        if let Some(d) = self.attach_of.take() {
            self.evs[id].attached = d == self.here();
        }
        self.evs[id].controller_of = std::mem::take(&mut self.controller_next);
        let root = self.evs[id].scope_root;
        self.evs[id].repeated = self.evs[id].controller_of
            && self.evs[..id]
                .iter()
                .any(|x| x.controller_of && x.scope_root == root && x.obj.as_ref() == Some(o));
        if !self.evs[id].subject && !self.evs[id].controller_of {
            if let Some(i) = self.recipient_next.iter().position(|x| x == o) {
                self.recipient_next.remove(i);
                self.evs[id].recipient = true;
            }
        }
        if self.attack_next.first().is_some_and(|(x, ..)| x == o) {
            let (_, n, recipient) = self.attack_next.remove(0);
            self.evs[id].attack = Some((n, recipient));
        }
        if matches!(role, Role::Ref(_) | Role::SelfMention | Role::OutOfScope) {
            let parent = self.here();
            self.frames[parent].items.push(Item::Ev(id));
        }
        self.push_frame(Fk::Body, String::new());
        self.obj_stack.push(id);
        true
    }

    fn leave(&mut self, _o: &mut Objects) {
        let id = self.obj_stack.pop().expect("entered");
        self.pop_frame();
        if matches!(self.evs[id].role, Role::Intro | Role::Skip) {
            let parent = self.here();
            self.frames[parent].items.push(Item::Ev(id));
        }
    }

    fn ability(&mut self, a: &mut Ability) -> bool {
        if let Ability::Triggered { trigger, .. } = a {
            self.attack_said(trigger_event(trigger));
            self.trigger_or_said(trigger_event(trigger));
        }
        if self.top {
            self.top = matches!(
                a,
                Ability::Labelled { .. }
                    | Ability::Harnessed(_)
                    | Ability::KeywordOn { .. }
                    | Ability::Station { .. }
                    | Ability::Let { .. }
                    | Ability::Where { .. }
            );
            if !self.top {
                self.roots.push((self.next_root, None));
                self.next_root += 1;
                self.top_kind = match a {
                    Ability::Triggered { .. } => "Triggered",
                    Ability::Activated { .. } => "Activated",
                    Ability::Static(_) => "Static",
                    Ability::Spell(_) => "Spell",
                    Ability::Keywords(_) => "Keywords",
                    _ => "Other",
                };
                if let Ability::Keywords(ks) = a {
                    for k in ks.iter() {
                        if introduces(Node::Keyword(k), Place::default()) {
                            self.keywords += 1;
                        }
                    }
                }
            }
            self.ab_stack.push(false);
            return true;
        }
        self.push_frame(Fk::Ability, String::new());
        self.ab_stack.push(true);
        self.roots.push((self.next_root, None));
        self.next_root += 1;
        let k = match a {
            Ability::Triggered { .. } => "Triggered",
            _ => "Other",
        };
        self.nested.push((k, 0));
        true
    }

    fn ability_done(&mut self, _a: &mut Ability) {
        if self.ab_stack.pop() == Some(true) {
            self.pop_frame();
            self.nested.pop();
            self.roots.pop();
        }
    }

    fn event(&mut self, e: &mut Event) {
        if let Event::CountersPut { counters, .. } = e {
            self.counters_next = Some(counters.clone());
        }
    }
    fn event_done(&mut self, e: &mut Event) {
        if matches!(e, Event::CountersPut { .. }) {
            self.counters_next = None;
        }
    }
    fn effect(&mut self, e: &mut Effect) {
        // An effect said straight in a `Modal` begins the next of its effects.
        let here = self.here();
        if let Some(m) = self.modals.last_mut().filter(|m| m.0 == here) {
            m.2 += 1;
        }
        if !self.effect_in_ability() {
            let n = match self.nested.last_mut() {
                Some((_, n)) => {
                    *n += 1;
                    *n
                }
                None => {
                    self.effects_open += 1;
                    self.effects_open
                }
            };
            if let Some(r) = self.roots.last_mut() {
                // "Spend this mana only to cast a legendary spell, and that
                // spell can't be countered" (Delighted Halfling): the spell
                // is none the ability finds as it resolves, so the ability's
                // `Let` binds it, as it did when the rule was a limit
                // ([spend-this-mana]).
                r.1 = (!matches!(e, Effect::SpendOnly { .. })).then_some(n - 1);
            }
        }
        self.push_frame(Fk::Effect, verb_of(e));
        if let Effect::Modal { modes, .. } = e {
            let ends = modes
                .iter()
                .scan(0, |n, m| {
                    *n += m.len();
                    Some(*n)
                })
                .collect();
            self.modals.push((self.here(), ends, 0));
        }
        self.subject_of = matches!(
            e,
            Effect::Damage {
                source: Some(_),
                ..
            } | Effect::DamageDivided {
                source: Some(_),
                ..
            }
        )
        .then(|| self.here());
        self.attach_of = matches!(e, Effect::Attach { .. }).then(|| self.here());
        self.recipient_next = match e {
            Effect::Damage { to, .. } => to
                .iter()
                .filter_map(|r| match r {
                    Recipient::Objects(o) => Some(o.clone()),
                    _ => None,
                })
                .collect(),
            Effect::DamageDivided { among, .. } => vec![among.clone()],
            _ => Vec::new(),
        };
        if let Effect::DelayedWhen { event, .. }
        | Effect::DelayedWhenever { event, .. }
        | Effect::DelayedNext { event, .. } = e
        {
            self.attack_said(Some(event));
        }
        // Bronzehide Lion's "It's an Aura enchantment with enchant creature
        // you control …, and it loses all other abilities": "it" is the
        // Lion, never the creatures its enchant keyword describes.
        self.keyword_objects_next = match e {
            Effect::IsNow { gains: ks, .. }
            | Effect::Modify { gains: ks, .. }
            | Effect::Becomes { gains: ks, .. }
            | Effect::LoseKeywords { keywords: ks, .. }
            | Effect::GainsChoiceOf { keywords: ks, .. } => ks
                .iter()
                .filter_map(|k| match &k.param {
                    Some(KeywordParam::Objects(o)) => Some((**o).clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
    }

    fn effect_done(&mut self, e: &mut Effect) {
        // The objects it made are said in it.
        let top = self.roots.last().and_then(|r| r.1);
        let id = self.pop_frame();
        if self.modals.last().is_some_and(|m| m.0 == id) {
            self.modals.pop();
        }
        if !self.effect_in_ability() {
            if let Some(r) = self.roots.last_mut() {
                r.1 = None;
            }
        }
        self.frames[id].trail = match e {
            Effect::If {
                order: ClauseOrder::Trailing,
                ..
            } => Trail::CondLast,
            Effect::ForEach {
                order: ClauseOrder::Trailing,
                ..
            } => Trail::EachLast,
            _ => Trail::No,
        };
        if introduces(Node::Effect(e), self.place()) {
            let ev = self.new_ev(None, Role::Made, None);
            self.evs[ev].verb = made(e).expect("introduces");
            self.evs[ev].token = token_of(e);
            self.evs[ev].top_effect = top;
            self.evs[ev].many = matches!(e, Effect::Draw { n, .. } | Effect::Mill { n, .. } | Effect::Create { n, .. } if *n != Amount::N(1));
            let parent = self.here();
            self.frames[parent].items.push(Item::Ev(ev));
        }
    }

    fn condition(&mut self, c: &mut Condition) {
        self.push_frame(Fk::Cond, head(c));
    }
    fn condition_done(&mut self, _c: &mut Condition) {
        self.pop_frame();
    }
    fn amount(&mut self, a: &mut Amount) {
        self.push_frame(Fk::Amount, head(a));
    }
    fn amount_done(&mut self, _a: &mut Amount) {
        self.pop_frame();
    }
    fn statik(&mut self, s: &mut Static) {
        self.push_frame(Fk::Static, format!("@static:{}", head(s)));
    }
    fn statik_done(&mut self, s: &mut Static) {
        let id = self.pop_frame();
        if let Static::If {
            order: ClauseOrder::Trailing,
            ..
        }
        | Static::AsLongAs {
            order: ClauseOrder::Trailing,
            ..
        } = s
        {
            self.frames[id].trail = Trail::CondLast;
        }
    }
    fn cost(&mut self, c: &mut Cost) {
        // A cost's objects are said before the effect, and "the sacrificed
        // creature" after it means the one the cost took.
        self.push_frame(Fk::Cost, format!("@cost:{}", head(c)));
    }
    fn cost_done(&mut self, _c: &mut Cost) {
        self.pop_frame();
    }
    fn player(&mut self, p: &mut Player) {
        self.controller_next = matches!(p, Player::ControllerOf(_));
        // "each player who discarded a card this way" (Borderland
        // Explorer): the card says which players, and is no object a later
        // "it" can mean ([who-did-this-way]).
        if let Player::Who { posts, .. } = p {
            for q in posts.iter() {
                let e = match q {
                    Post::DidThisWay(e) => e,
                    Post::Not(n) => match &**n {
                        Post::DidThisWay(e) => e,
                        _ => continue,
                    },
                    _ => continue,
                };
                if let Event::Discards { what, .. } = &**e {
                    self.keyword_objects_next.push(what.clone());
                }
            }
        }
    }
}

/// One scope's events in reading order, and the scopes nested in it.
fn flatten(c: &Collect, f: usize, out: &mut Vec<usize>, nested: &mut Vec<Vec<usize>>) {
    let fr = &c.frames[f];
    let mut items: Vec<Item> = fr.items.clone();
    let is_effect_frame = |it: &Item| matches!(it, Item::Fr(x) if c.frames[*x].kind == Fk::Effect);
    let is_cond = |it: &Item| matches!(it, Item::Fr(x) if c.frames[*x].kind == Fk::Cond);
    let move_last = |items: &mut Vec<Item>, pred: &dyn Fn(&Item) -> bool| {
        let (a, b): (Vec<Item>, Vec<Item>) = items.iter().partition(|i| !pred(i));
        *items = a.into_iter().chain(b).collect();
    };
    match fr.trail {
        // "Create a 1/1 blue Fish creature token if you revealed it this
        // way" (Fisher's Talent): the condition is asked before the effect
        // is done, so it can't mean what the effect makes ([trailing-if]).
        Trail::CondLast => {
            let made = |it: &Item| matches!(it, Item::Ev(e) if c.evs[*e].role == Role::Made);
            move_last(&mut items, &is_cond);
            move_last(&mut items, &made);
        }
        Trail::EachLast => move_last(&mut items, &|i| !is_effect_frame(i)),
        Trail::No => {}
    }
    for it in items {
        match it {
            Item::Ev(e) => out.push(e),
            Item::Fr(x) if c.frames[x].kind == Fk::Ability => {
                let mut inner = Vec::new();
                flatten(c, x, &mut inner, nested);
                nested.push(inner);
            }
            Item::Fr(x) => flatten(c, x, out, nested),
        }
    }
}

// ---------------------------------------------------------------- fitting

const CARD_TYPES: [&str; 10] = [
    "artifact",
    "creature",
    "enchantment",
    "land",
    "planeswalker",
    "battle",
    "instant",
    "sorcery",
    "kindred",
    "tribal",
];

fn type_words(f: &Filter) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut t, mut s) = (BTreeSet::new(), BTreeSet::new());
    for alt in &f.alts {
        for a in alt {
            match a {
                Adj::Type(x) => {
                    t.insert(x.to_lowercase());
                }
                Adj::Subtype(x) => {
                    s.insert(x.to_lowercase());
                }
                _ => {}
            }
        }
    }
    if let Some(o) = &f.or {
        let (t2, s2) = type_words(o);
        t.extend(t2);
        s.extend(s2);
    }
    (t, s)
}

fn token_words(t: &Token) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut ty, mut sub) = (BTreeSet::new(), BTreeSet::new());
    for w in &t.types {
        let l = w.to_lowercase();
        if CARD_TYPES.contains(&l.as_str()) {
            ty.insert(l);
        } else {
            sub.insert(l);
        }
    }
    if let Some(n) = &t.named {
        sub.insert(n.to_lowercase());
        ty.insert("artifact".into());
    }
    (ty, sub)
}

fn verb_matches(how: Marked, verb: &str) -> bool {
    let has = |s: &str| verb.contains(s);
    match how {
        Marked::Exiled => has("Exile"),
        // A search's cards are chosen as they are found: Doomsday's "Search
        // your library and graveyard for five cards and exile the rest. Put
        // the chosen cards on top of your library" ([search-chosen]).
        // Bolster chooses the creature it puts counters on (CR 701.39a).
        Marked::Chosen => {
            has("Choose")
                || has("Choice")
                || has("Pile")
                || has("Vote")
                || has("Search")
                || has("bolster")
        }
        Marked::Revealed => has("Reveal"),
        Marked::Sacrificed => has("Sacrifice"),
        Marked::Copied => has("Copy"),
        Marked::Returned => has("Move"),
        Marked::Destroyed => has("Destroy"),
        Marked::Found => has("Search") || has("UntilFound"),
        Marked::Tapped => has("Tap"),
        Marked::Milled => has("Mill"),
        Marked::Discarded => has("Discard"),
        Marked::Removed => has("RemoveCounters"),
        Marked::PutOntoBattlefield => has("Move>Battlefield") || has("PutOnto"),
        Marked::Manifested => has("manifest") || has("cloak"),
        Marked::Drawn => has("Draw"),
        // `Counter` alone: `PutCounters` and `RemoveCounters` counter nothing.
        Marked::Countered => verb == "Counter",
        // A land is played through the same `Cast { verb: Play }`.
        Marked::Cast | Marked::Played => has("Cast"),
        // The card a trigger's or a static replacement's event cycled
        // ("a cycling ability of another nonland card would cause you to
        // draw", Unpredictable Cyclone).
        Marked::Cycled => has("@trigger") || verb == "@Static",
    }
}

fn is_tokenish(e: &Ev) -> bool {
    if e.role == Role::Made {
        return e.verb == TOKEN;
    }
    e.obj.as_ref().is_some_and(|o| {
        matches!(o.filter.kind, Some(Noun::Token | Noun::Copy))
            || o.filter
                .alts
                .iter()
                .any(|a| a.contains(&Adj::State(State::Token)))
    })
}

/// Whether a reference said with `r`'s filter can mean the introducer `e`.
fn compat(r: &Objects, e: &Ev) -> bool {
    let rf = &r.filter;
    // Counters are said again only as counters, and nothing else is.
    if is_counter(rf) != e.obj.as_ref().is_some_and(|o| is_counter(&o.filter)) {
        return false;
    }
    if let Some(how) = marked_how(rf) {
        if !verb_matches(how, &e.verb) {
            return false;
        }
    }
    // The pile a dig revealed is said "the revealed cards", "the rest",
    // never a bare "it" or "that card" (which is the card found); a dig
    // that exiles says it "the exiled cards" ([dig-pile]: Chaos Wand).
    if e.role == Role::Made
        && e.verb.starts_with("UntilFound")
        && marked_how(rf) != Some(Marked::Revealed)
        // A bare reference ("it", "the exiled card") is resolved as the
        // found card; a plural one as the pile, and a pointer to the pile
        // is checked against the words that made it one.
        && !(marked_how(rf) == Some(Marked::Exiled)
            && matches!(
                r.quant,
                Quant::Unresolved(Hint::Pile) | Quant::BackRef { .. } | Quant::Bound(_)
            ))
    {
        return false;
    }
    let ek = e.obj.as_ref().and_then(|o| o.filter.kind.clone());
    // "Whenever you cast a spell, put the cards in your hand on the bottom
    // of your library" (Mindmoil, Arjun): the cards in a hand are never the
    // spell just cast, which is on the stack ([cards-in-hand]).
    if rf.kind == Some(Noun::Card)
        && rf.alts.is_empty()
        && matches!(&rf.posts[..], [Post::In(Zone::Hand(_))])
        && (matches!(
            ek,
            Some(Noun::Spell | Noun::SpellOrAbility | Noun::Ability | Noun::Permanent)
        ) || e.verb.contains("Cast"))
    {
        return false;
    }
    match &rf.kind {
        Some(Noun::Token) if !is_tokenish(e) => return false,
        Some(Noun::Copy)
            if !(e.role == Role::Made && (e.verb == "Copy" || e.verb == TOKEN)
                || matches!(ek, Some(Noun::Copy))) =>
        {
            return false
        }
        // "copy it, then exile the spell you cast" (Taigam): a copy of a
        // spell isn't cast (CR 707.10), so "the spell you cast" is never
        // the copy ([cast-not-copy]).
        Some(Noun::Spell)
            if e.role == Role::Made
                && e.verb == "Copy"
                && rf.posts.iter().any(|p| matches!(p, Post::Cast(_))) =>
        {
            return false
        }
        Some(Noun::Spell) => {
            let ok = e.role == Role::Made && e.verb == "Copy"
                || matches!(
                    ek,
                    Some(Noun::Spell | Noun::Card | Noun::SpellOrAbility | Noun::Copy)
                )
                || e.verb.contains("Cast")
                // "look at the top card …, exile it face down. … mana of
                // any type can be spent to cast that spell" (Dream-Thief's
                // Bandana, Gonti): a card looked at or exiled from among
                // them, said with no noun, is a card, and cast it is the
                // spell.
                // Not a milled card: it is in a graveyard, never on the
                // stack, so "that spell" after "mills that many cards" is
                // the spell named before it (Tibalt's Trickery).
                || ek.is_none() && (e.role == Role::Made && e.verb != "Mill" || e.verb.contains("Exile"))
                // "Exile target nonland permanent. You may cast that card
                // …, and you may spend colorless mana … to cast that spell"
                // (Abstruse Appropriation): the permanent exiled is a card
                // in exile (CR 400.7), and cast it is the spell.
                || ek == Some(Noun::Permanent) && e.verb.contains("Exile");
            if !ok {
                return false;
            }
        }
        Some(Noun::Ability) if !matches!(ek, Some(Noun::Ability | Noun::SpellOrAbility)) => {
            return false
        }
        Some(Noun::Player | Noun::Opponent | Noun::ManaSymbol) => return false,
        // Only counters are left here (checked above), and counters of
        // any kind fit: "those kinds of counters" names the kinds put.
        Some(Noun::Counter(_)) => {}
        _ => {}
    }
    if matches!(ek, Some(Noun::Ability))
        && !matches!(rf.kind, Some(Noun::Ability | Noun::SpellOrAbility))
        && !rf.alts.is_empty()
    {
        return false;
    }
    // "becomes the target of a spell or ability an opponent controls, …
    // that creature" (Pawpatch Recruit, [spell-or-ability-not-permanent]):
    // a spell or ability is never the permanent a typed reference names.
    if matches!(ek, Some(Noun::SpellOrAbility))
        && (matches!(rf.kind, Some(Noun::Permanent)) || rf.kind.is_none() && !rf.alts.is_empty())
    {
        return false;
    }
    // The other way round: "you or a permanent you control becomes the
    // target of a spell or ability an opponent controls, counter that spell
    // or ability" (Unsettled Mariner): a permanent is never "that spell or
    // ability" ([you-or-permanent-targeted]).
    if matches!(rf.kind, Some(Noun::SpellOrAbility)) && matches!(ek, Some(Noun::Permanent)) {
        return false;
    }
    // "Whenever you cast a spell that targets one or more permanents, gain
    // control of those permanents" (Dack Fayden's emblem): a spell is on
    // the stack and an ability is no object at all, so neither is ever
    // "those permanents" ([targeted-subject-it]).
    if matches!(ek, Some(Noun::Spell | Noun::Ability)) && matches!(rf.kind, Some(Noun::Permanent)) {
        return false;
    }
    let ctl = |f: &Filter| {
        f.posts.iter().find_map(|p| match p {
            Post::Controller(x) => Some(x.clone()),
            _ => None,
        })
    };
    if let (Some(a), Some(Some(b))) = (ctl(rf), e.obj.as_ref().map(|o| ctl(&o.filter))) {
        if a != b {
            return false;
        }
    }
    // "the creature you control" is never "target creature you don't
    // control" (Outmuscle's adamant line): the one controller the words
    // say is the one the object's words rule out ([controller-contradicts]).
    let not_ctl = |f: &Filter| {
        f.posts.iter().find_map(|p| match p {
            Post::NotControlledBy(x) => Some(x.clone()),
            _ => None,
        })
    };
    if let Some(o) = &e.obj {
        let clash = |a: &Filter, b: &Filter| ctl(a).is_some_and(|x| not_ctl(b) == Some(x));
        if clash(rf, &o.filter) || clash(&o.filter, rf) {
            return false;
        }
    }
    let (rt, rs) = type_words(rf);
    let (et, es) = match (&e.token, &e.obj) {
        (Some(t), _) => token_words(t),
        (None, Some(o)) => type_words(&o.filter),
        _ => Default::default(),
    };
    if !rt.is_empty() && !et.is_empty() && rt.is_disjoint(&et) {
        return false;
    }
    // "Exile up to one target Equipment attached to that creature. If that
    // creature would die this turn, exile it instead" (Fiery Annihilation):
    // an object said by a subtype alone has that subtype's card type (CR
    // 205.3d), so an Equipment is no "that creature" ([subtype-implies-type]).
    let implied = |s: &BTreeSet<String>| -> BTreeSet<String> {
        s.iter()
            .flat_map(|x| crate::vocab::card_types_of(x))
            .map(String::from)
            .collect()
    };
    if !rt.is_empty() && et.is_empty() && !es.is_empty() {
        let et = implied(&es);
        if !et.is_empty() && rt.is_disjoint(&et) {
            return false;
        }
    }
    rs.is_empty() || es.is_empty() || !rs.is_disjoint(&es)
}

/// "That permanent or player", "that creature": a reference whose words
/// name what is on the battlefield (or a player), not a card.
fn names_permanent(r: &Objects) -> bool {
    const PERMANENT_TYPES: [&str; 6] = [
        "artifact",
        "battle",
        "creature",
        "enchantment",
        "land",
        "planeswalker",
    ];
    let rf = &r.filter;
    if marked_how(rf).is_some() {
        return false;
    }
    match rf.kind {
        Some(Noun::Permanent) => true,
        None => {
            let (t, _) = type_words(rf);
            !t.is_empty() && t.iter().all(|w| PERMANENT_TYPES.contains(&w.as_str()))
        }
        _ => false,
    }
}

/// Whether a reference said with `r` takes up what an earlier reference
/// said with `prev` settled on. "Put the nonland card into your hand"
/// after "that permanent or player" (Explosive Revelation) and "from among
/// them" after "that creature" (Conjurer's Mantle) do not: a card is not
/// what names a permanent, and a pool is never one object said again.
fn chain_agrees(k: Kind, r: &Objects, prev: &Objects) -> bool {
    if matches!(k, Kind::Text(Hint::Pool | Hint::Rest)) {
        return false;
    }
    let card = |o: &Objects| o.filter.kind == Some(Noun::Card);
    !(card(r) && names_permanent(prev) || card(prev) && names_permanent(r))
}

/// A card an effect found, revealed, drew, exiled or discarded, or one
/// said as a card: in a library, hand, graveyard or exile, unless the
/// effect put it onto the battlefield.
fn card_off_battlefield(x: &Ev) -> bool {
    if x.verb.contains("Battlefield") || x.verb.contains("PutOnto") {
        return false;
    }
    match x.role {
        Role::Made => {
            matches!(
                x.verb.as_str(),
                "RevealTop"
                    | "LookAtTop"
                    | "Mill"
                    | "Draw"
                    | "ExileZone"
                    | "DiscardHand"
                    | "RevealHand"
            ) || x.verb.starts_with("UntilFound")
        }
        _ => x
            .obj
            .as_ref()
            .is_some_and(|o| o.filter.kind == Some(Noun::Card)),
    }
}

/// Whether a reference can be the card itself: only a bare "it"/"its"
/// (Oracle calls the card "this creature", "~", CR 700.7), whose types the
/// type line has.
fn self_compat(r: &Objects, type_line: &str) -> bool {
    let rf = &r.filter;
    if matches!(
        rf.kind,
        Some(
            Noun::Token
                | Noun::Player
                | Noun::Opponent
                | Noun::Counter(_)
                | Noun::ManaSymbol
                | Noun::Ability
        )
    ) {
        return false;
    }
    if marked_how(rf).is_some() || linked_post(rf).is_some() {
        return false;
    }
    if !rf.alts.is_empty() || rf.kind.is_some() {
        return false;
    }
    let tl = type_line.to_lowercase();
    let words: BTreeSet<&str> = tl
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .collect();
    let (rt, rs) = type_words(rf);
    let types_ok = rt.is_empty() || rt.iter().any(|t| words.contains(t.as_str()));
    let subs_ok = rs.is_empty() || rs.iter().any(|t| words.contains(t.as_str()));
    types_ok && subs_ok
}

// ---------------------------------------------------------------- resolving

/// What a reference may mean.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    /// (line, event) of an introducer.
    Intro(usize, usize),
    /// The card itself.
    SelfCard,
    /// (line, event) of an introducer in another line: a linked ability.
    Linked(usize, usize),
    /// The object whose filter the reference sits in (a bound variable).
    Enclosing(usize),
    /// Several objects at once.
    Set(Vec<Target>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// One candidate.
    Determined,
    /// Several; the nearest is picked.
    Ambiguous,
    /// None.
    None,
}

/// One reference of a face, and what it resolved to.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub line: usize,
    pub ev: usize,
    pub kind: Kind,
    pub class: Class,
    pub cands: Vec<Target>,
    pub pick: Option<Target>,
    pub note: String,
    /// The pick is in an earlier paragraph of the same spell.
    pub cross_line: bool,
    /// The pick as pointers counted from where the reference is: one, or
    /// several for a set. `None` where it has no pick, or is a bound
    /// variable.
    pub pointer: Option<Vec<Pointer>>,
    /// "Return the other to the battlefield. It gains haste" (Wake to
    /// Slaughter): an "it" whose nearest mention is a rest names that
    /// rest, not the choice the rest is of ([it-after-the-other]).
    pub as_rest: bool,
}

struct LineData {
    c: Collect,
    /// The top scope then the nested scopes, each in reading order.
    scopes: Vec<Vec<usize>>,
    continues: bool,
    die_row: bool,
    /// The line parsed. An unparsed line between a roll and its rows can
    /// only be another row, so it leaves the roll's objects in place.
    parsed: bool,
}

/// A face's lines read for references.
pub struct Analysis {
    lines: Vec<LineData>,
    pub resolved: Vec<Resolved>,
}

fn counts_as_intro(e: &Ev) -> bool {
    matches!(e.role, Role::Intro | Role::Made)
}

/// The introducers of a line's top scope in reading order, its keyword
/// ones first.
fn line_intros(ld: &LineData) -> Vec<usize> {
    ld.scopes[0]
        .iter()
        .copied()
        .filter(|&e| counts_as_intro(&ld.c.evs[e]))
        .collect()
}

/// Reads each line (`continues`: a spell's later paragraph) and resolves
/// every reference in it. A line that did not parse is `None` and keeps its
/// place, so a line number is the face's.
pub fn analyse(lines: &[(Option<&Ability>, bool)], type_line: &str) -> Analysis {
    let lds: Vec<LineData> = lines
        .iter()
        .map(|(a, continues)| {
            let mut c = Collect::new();
            if let Some(a) = a {
                (*a).clone().walk(&mut c);
            }
            // A keyword that introduces: its card, before anything else.
            for _ in 0..c.keywords {
                let ev = c.new_ev(None, Role::Made, None);
                c.evs[ev].verb = "Exile".into();
                c.frames[0].items.insert(0, Item::Ev(ev));
            }
            let mut top = Vec::new();
            let mut nested = Vec::new();
            flatten(&c, 0, &mut top, &mut nested);
            let mut scopes = vec![top];
            scopes.extend(nested);
            LineData {
                c,
                scopes,
                continues: *continues,
                die_row: matches!(a, Some(Ability::DieRow { .. })),
                parsed: a.is_some(),
            }
        })
        .collect();
    let resolved = resolve_face(&lds, type_line);
    Analysis {
        lines: lds,
        resolved,
    }
}

fn resolve_face(lds: &[LineData], type_line: &str) -> Vec<Resolved> {
    let mut out = resolve_pass(lds, type_line);
    let intros_per_line: Vec<Vec<usize>> = lds.iter().map(line_intros).collect();
    // A linked reference whose object the other ability names by a
    // reference of its own (Wormfang Crab: "an opponent chooses a
    // permanent … and exiles it"): that reference's pick.
    let picks: Vec<(usize, String, Target)> = out
        .iter()
        .filter_map(|q| match &q.pick {
            Some(t @ Target::Intro(..)) => {
                Some((q.line, lds[q.line].c.evs[q.ev].verb.clone(), t.clone()))
            }
            _ => None,
        })
        .collect();
    let mut linked_here: Vec<(usize, usize, Target)> = Vec::new();
    for r in out.iter_mut().filter(|r| r.class == Class::None) {
        let o = lds[r.line].c.evs[r.ev].obj.clone().expect("a reference");
        let lp = linked_post(&o.filter);
        let mh = marked_how(&o.filter);
        let want = |x: &str| match (lp, mh) {
            (Some(v), _) => x.contains(v),
            (None, Some(h)) => verb_matches(h, x),
            _ => false,
        };
        for (l, verb, t) in &picks {
            if *l != r.line && want(verb) {
                if let Target::Intro(a, b) = t {
                    let t = Target::Linked(*a, *b);
                    if !r.cands.contains(&t) {
                        r.cands.push(t);
                    }
                }
            }
        }
        if !r.cands.is_empty() {
            r.class = if r.cands.len() == 1 {
                Class::Determined
            } else {
                Class::Ambiguous
            };
            r.pick = Some(r.cands[0].clone());
            r.pointer = pointer_of(&r.cands[0], &[], &intros_per_line);
            r.note = "linked through the other ability's reference".into();
            linked_here.push((r.line, r.ev, r.cands[0].clone()));
        }
    }
    // "II — Turn the exiled card face up. If it's a creature card, you lose
    // life equal to its mana value." (The Creation of Avacyn): a bare "it"
    // after a reference linked just above is that object, as a reference
    // back to a reference is, unless the card is said between them; the
    // first pass, before the link, had only the card to offer
    // ([linked-it]). A trailing condition's "it" is the clause's object
    // whichever the tree holds first.
    for (line, at, t) in &linked_here {
        let Target::Linked(a, b) = t else { continue };
        // "the exiled card" is said "card exiled with ~": that "~" is the
        // reference's own words, not a mention of the card.
        let self_between = |from: usize, to: usize| {
            lds[*line].c.evs[from.min(to)..from.max(to)]
                .iter()
                .any(|x| {
                    !x.anc.contains(at) && x.obj.as_ref().is_some_and(|o| o.quant == Quant::SelfRef)
                })
        };
        for r in out
            .iter_mut()
            .filter(|r| r.line == *line && r.ev != *at && r.pick == Some(Target::SelfCard))
        {
            let o = lds[r.line].c.evs[r.ev].obj.as_ref().expect("a reference");
            let ok = match r.kind {
                Kind::Text(Hint::Antecedent) => r.ev > *at,
                Kind::Text(Hint::ClauseObject) => true,
                _ => false,
            };
            if !ok
                || o.filter != Filter::default()
                || self_between(*at, r.ev)
                || !compat(o, &lds[*a].c.evs[*b])
            {
                continue;
            }
            r.cands = vec![t.clone()];
            r.class = Class::Determined;
            r.pick = Some(t.clone());
            r.pointer = pointer_of(t, &[], &intros_per_line);
            r.note = "the linked object said just before".into();
        }
    }
    // A pointer to such an object fits "the exiled card" though the
    // object was introduced by another verb: the other ability exiled it
    // by a reference of its own.
    for r in out
        .iter_mut()
        .filter(|r| r.kind == Kind::LinkedBackRef && !r.note.is_empty())
    {
        let Some(Target::Linked(l, i)) = r.pick.clone() else {
            continue;
        };
        let mut o = lds[r.line].c.evs[r.ev].obj.clone().expect("a reference");
        let Some(how) = marked_how(&o.filter) else {
            continue;
        };
        o.filter.posts.retain(|p| !matches!(p, Post::Marked(_)));
        let named = picks
            .iter()
            .any(|(pl, verb, t)| *pl == l && *t == Target::Intro(l, i) && verb_matches(how, verb));
        if named && compat(&o, &lds[l].c.evs[i]) {
            r.note.clear();
        }
    }
    out
}

/// Objects said, each as the event it was said at and what it settled on.
type Mentions = Vec<((usize, usize), Target)>;

fn resolve_pass(lds: &[LineData], type_line: &str) -> Vec<Resolved> {
    let mut out = Vec::new();
    let intros_per_line: Vec<Vec<usize>> = lds.iter().map(line_intros).collect();
    // Earlier paragraphs of the same spell (CR 608.2c).
    let mut prior: Vec<(usize, usize)> = Vec::new();
    let mut prior_self = false;
    // What those paragraphs did to their objects: Pick the Brain's "the
    // exiled card" is the card the first paragraph chose and exiled.
    let mut prior_mentions: Vec<((usize, usize), Target)> = Vec::new();
    // A die's rows are alternatives: each continues the roll above them
    // (CR 706.3a), none the row before it.
    let mut roll: (Vec<(usize, usize)>, bool) = (Vec::new(), false);
    for (li, ld) in lds.iter().enumerate() {
        if ld.die_row {
            (prior, prior_self) = roll.clone();
            prior_mentions.clear();
        } else if !ld.continues {
            prior.clear();
            prior_self = false;
            prior_mentions.clear();
        }
        // What the line's own scope introduced and said, by event, which a
        // quoted ability inside it may name ([quoted-sees-out]).
        let mut outer: (Vec<(usize, usize)>, Mentions) = (Vec::new(), Vec::new());
        for (si, scope) in ld.scopes.iter().enumerate() {
            // The outer objects said before this quoted ability: only a
            // reference nothing in the quote fits reads them.
            let start = scope.iter().min().copied().unwrap_or(0);
            let before = |&(l, i): &(usize, usize)| l != li || i < start;
            let (mut intros, mut mentions): (Vec<(usize, usize)>, Mentions) = if si == 0 {
                (prior.clone(), prior_mentions.clone())
            } else {
                (
                    outer.0.iter().copied().filter(before).collect(),
                    outer.1.iter().filter(|(m, _)| before(m)).cloned().collect(),
                )
            };
            let out_n = (intros.len(), mentions.len());
            let mut self_at: Option<f64> = if si == 0 && prior_self {
                Some(-0.5)
            } else {
                None
            };
            // References said so far, at their position, with their pick.
            let mut earlier: Vec<(f64, Vec<Target>, Objects)> = Vec::new();
            // Every object said so far as what it settled on: `mentions`.
            // Of those, the ones said as the rest of a choice.
            let mut rests: Vec<(usize, usize)> = Vec::new();
            let out_n = if si == 0 { (0, 0) } else { out_n };
            for &ei in scope {
                let e = &ld.c.evs[ei];
                // Between two introducers, the later of two mentions is the
                // nearer: Hostage Taker's "that card" after "this creature
                // leaves", Tellah's "sacrifice ~ and it" after "that spell".
                let at = intros.len() as f64 - 0.5 + ei as f64 * 1e-6;
                if counts_as_intro(e) {
                    intros.push((li, ei));
                    mentions.push(((li, ei), Target::Intro(li, ei)));
                    continue;
                }
                match &e.role {
                    // "If it's a creature card with power less than or equal
                    // to ~'s power, put it onto the battlefield" (Grenzo,
                    // Dungeon Warden): the card's power, toughness or mana
                    // value said as a measure in a condition about an object
                    // already said is no candidate for the "it" after it
                    // ([measure-not-candidate]).
                    Role::SelfMention
                        if intros.len() > out_n.0
                            && e.frames.iter().any(|&f| ld.c.frames[f].kind == Fk::Cond)
                            && e.frames.iter().any(|&f| {
                                ld.c.frames[f].kind == Fk::Amount
                                    && matches!(
                                        ld.c.frames[f].verb.as_str(),
                                        "PowerOf" | "ToughnessOf" | "ManaValueOf"
                                    )
                            }) => {}
                    // "If it shares a creature type with this creature, you
                    // may reveal it" (Kinship): the card said only as what
                    // the condition's object is compared with, after that
                    // object, is no candidate either ([shares-type-if]).
                    Role::SelfMention
                        if e.frames.iter().any(|&f| {
                            let fr = &ld.c.frames[f];
                            fr.kind == Fk::Cond
                                && fr.verb == "Is"
                                && matches!(fr.items.first(), Some(Item::Ev(s)) if *s != ei)
                        }) => {}
                    Role::SelfMention => {
                        self_at = Some(at);
                        mentions.push(((li, ei), Target::SelfCard));
                    }
                    Role::Ref(k) => {
                        let r = e.obj.clone().expect("a reference is an object");
                        // `out_n` slices both lists, so they are filtered
                        // only where it slices nothing off.
                        let skip = redirect_skips(ld, ei, *k).filter(|_| out_n == (0, 0));
                        // Only the event's recipients are passed over: its
                        // source, the first object the replacement says, may
                        // take the damage back. A source said only as "a
                        // source" is named again only as "that source", so
                        // Ascent's "that creature" still passes over it.
                        let in_rep = |i: usize, rep: usize| {
                            let x = &ld.c.evs[i];
                            x.role == Role::Intro && x.frames.last() == Some(&rep)
                        };
                        let bare_source = |i: usize| {
                            ld.c.evs[i].obj.as_ref().is_some_and(|o| {
                                o.filter.kind == Some(Noun::Source)
                                    && o.filter.alts.is_empty()
                                    && r.filter.kind != Some(Noun::Source)
                            })
                        };
                        let source = skip
                            .and_then(|rep| (0..ei).find(|&i| in_rep(i, rep)))
                            .filter(|&i| !bare_source(i));
                        let kept = |&(l, i): &(usize, usize)| {
                            !skip.is_some_and(|rep| l == li && in_rep(i, rep) && Some(i) != source)
                        };
                        let filtered: (Vec<_>, Vec<_>);
                        let (r_intros, r_mentions) = if skip.is_some() {
                            filtered = (
                                intros.iter().filter(|t| kept(t)).cloned().collect(),
                                mentions.iter().filter(|(t, _)| kept(t)).cloned().collect(),
                            );
                            (&filtered.0[..], &filtered.1[..])
                        } else {
                            (&intros[..], &mentions[..])
                        };
                        let (pick, class, cands, note) = resolve_one(
                            lds,
                            li,
                            ei,
                            *k,
                            &r,
                            scope,
                            r_intros,
                            self_at,
                            &earlier,
                            r_mentions,
                            out_n,
                            &intros_per_line,
                            type_line,
                        );
                        let cross_line = matches!(&pick, Some(Target::Intro(l, _)) if *l != li);
                        // The last object said was "the other" of this
                        // pick's choice: "it" is that other object.
                        let as_rest = *k == Kind::Text(Hint::Antecedent)
                            && r.filter == Filter::default()
                            && matches!(&pick, Some(Target::Intro(..)))
                            && mentions.last().is_some_and(|(m, t)| {
                                Some(t) == pick.as_ref() && rests.contains(m)
                            });
                        if as_rest || *k == Kind::Text(Hint::Rest) {
                            rests.push((li, ei));
                        }
                        let pointer = pick
                            .as_ref()
                            .and_then(|t| pointer_of(t, &intros, &intros_per_line));
                        if *k != Kind::Text(Hint::Pool) {
                            // Only what it settled on chains on: "its owner"
                            // after "the exiled card" is that card.
                            // "its controller … puts that card onto the
                            // battlefield" (Divergent Transformations): a
                            // controller named after a bare "it" leaves the
                            // nearest object where it was; "the spell's
                            // controller … for it" names the spell again.
                            // "That land's controller may search … put it
                            // onto the battlefield" (Demolition Field): the
                            // player said again for the put (`Performed`)
                            // is not said in the text, so "it" stays the
                            // searched card.
                            // "Search your library for a creature card with
                            // mana value X or less, where X is 2 plus the
                            // sacrificed creature's mana value. Put that card
                            // onto the battlefield" (Eldritch Evolution): the
                            // definition of X is said after its sentence's
                            // objects but defines it before they are found
                            // (CR 107.3c), so what it names is said where the
                            // `Where` starts, never nearer than what the
                            // sentence found ([where-x-not-nearer]).
                            let where_frame = e.frames.windows(2).rev().find_map(|w| {
                                (ld.c.frames[w[0]].verb == "Where"
                                    && ld.c.frames[w[1]].kind == Fk::Amount)
                                    .then_some(w[0])
                            });
                            let at = match where_frame {
                                Some(w) => {
                                    intros
                                        .iter()
                                        .take_while(|&&(l, i)| {
                                            !(l == li && ld.c.evs[i].frames.contains(&w))
                                        })
                                        .count() as f64
                                        - 0.5
                                        + ei as f64 * 1e-6
                                }
                                None => at,
                            };
                            if !(e.controller_of && (r.filter == Filter::default() || e.repeated)) {
                                earlier.push((at, pick.iter().cloned().collect(), r.clone()));
                            }
                            if let Some(p) = &pick {
                                mentions.push(((li, ei), p.clone()));
                            }
                        }
                        out.push(Resolved {
                            line: li,
                            ev: ei,
                            kind: *k,
                            class,
                            cands,
                            pick,
                            note,
                            cross_line,
                            pointer,
                            as_rest,
                        });
                    }
                    _ => {}
                }
            }
            if si == 0 {
                outer = (intros.clone(), mentions.clone());
                prior = intros.clone();
                prior_mentions = mentions.clone();
                prior_self |= self_at.is_some();
                if !ld.die_row && ld.parsed {
                    roll = (prior.clone(), prior_self);
                }
            }
        }
    }
    out
}

/// `t` as pointers from the end of `intros`, where the reference is.
fn pointer_of(
    t: &Target,
    intros: &[(usize, usize)],
    intros_per_line: &[Vec<usize>],
) -> Option<Vec<Pointer>> {
    Some(match t {
        Target::Intro(l, i) => {
            let at = intros.iter().rposition(|x| *x == (*l, *i))?;
            vec![Pointer::Back(u8::try_from(intros.len() - at).ok()?)]
        }
        Target::SelfCard => vec![Pointer::ThisCard],
        Target::Linked(l, i) => {
            let nth = intros_per_line[*l].iter().position(|x| x == i)? + 1;
            vec![Pointer::Linked {
                line: u8::try_from(*l).ok()?,
                nth: u8::try_from(nth).ok()?,
            }]
        }
        Target::Set(v) => {
            let mut out = Vec::new();
            for t in v {
                out.extend(pointer_of(t, intros, intros_per_line)?);
            }
            out
        }
        Target::Enclosing(_) => return None,
    })
}

/// What the bare "it" of the condition before this one settled on, when `e`
/// is the bare "it" a leading "If it's …" tests and the effect just before
/// its `If` is another leading `If` testing one ([parallel-ifs]).
fn parallel_if_subject(
    ld: &LineData,
    li: usize,
    e: &Ev,
    mentions: &[((usize, usize), Target)],
) -> Option<Target> {
    let frame = &ld.c.frames;
    let ci = e.frames.iter().rposition(|&f| frame[f].kind == Fk::Cond)?;
    // The reference is the condition's own object, not one inside it.
    if ci + 1 != e.frames.len() || frame[e.frames[ci]].verb != "Is" {
        return None;
    }
    // "If it was a creature card, … If it was a land card, …" (Misfortune
    // Teller): a past tense wraps the same test, and asks it of the same
    // object.
    let past = |f: usize| frame[f].kind == Fk::Cond && frame[f].verb == "Past";
    let ci = if ci > 0 && past(e.frames[ci - 1]) {
        ci - 1
    } else {
        ci
    };
    let (parent, holder) = (*e.frames.get(ci.checked_sub(2)?)?, e.frames[ci - 1]);
    let leading_if = |f: usize| frame[f].verb == "If" && frame[f].trail == Trail::No;
    if !leading_if(holder) {
        return None;
    }
    let items = &frame[parent].items;
    let here = items
        .iter()
        .position(|it| matches!(it, Item::Fr(f) if *f == holder))?;
    let before = items[..here].iter().rev().find_map(|it| match it {
        Item::Fr(f) if frame[*f].kind == Fk::Effect => Some(*f),
        _ => None,
    })?;
    if !leading_if(before) {
        return None;
    }
    let is_cond = |f: usize| frame[f].kind == Fk::Cond && frame[f].verb == "Is";
    let cond = frame[before].items.iter().find_map(|it| match it {
        Item::Fr(f) if is_cond(*f) => Some(*f),
        Item::Fr(f) if past(*f) => frame[*f].items.iter().find_map(|it| match it {
            Item::Fr(g) if is_cond(*g) => Some(*g),
            _ => None,
        }),
        _ => None,
    })?;
    mentions.iter().find_map(|((l, i), t)| {
        let x = &ld.c.evs[*i];
        (*l == li
            && x.frames.last() == Some(&cond)
            && x.obj
                .as_ref()
                .is_some_and(|o| o.filter == Filter::default()))
        .then(|| t.clone())
    })
}

/// What the source of the effect an `Instead` replaces settled on, when
/// `e` is the source of that `Instead`'s own effect.
fn replaced_subject(
    lds: &[LineData],
    li: usize,
    e: &Ev,
    mentions: &[((usize, usize), Target)],
) -> Option<Target> {
    let ld = &lds[li];
    if !e.subject {
        return None;
    }
    let d = e.effect_frame?;
    let at = e.frames.iter().position(|&f| f == d)?;
    let instead = e.frames[at.checked_sub(1)?];
    let frame = &ld.c.frames;
    if frame[instead].kind != Fk::Effect || frame[instead].verb != "Instead" {
        return None;
    }
    // "~ deals 5 damage to target creature. If this spell was kicked, it
    // deals 10 damage divided as you choose among any number of targets
    // instead" (Fight with Fire): dividing it is still dealing damage.
    fn deals(v: &str) -> &str {
        if v == "DamageDivided" {
            "Damage"
        } else {
            v
        }
    }
    let replaced = at.checked_sub(2).and_then(|p| {
        let items = &frame[e.frames[p]].items;
        let here = items
            .iter()
            .position(|it| matches!(it, Item::Fr(f) if *f == instead))?;
        items[..here].iter().rev().find_map(|it| match it {
            Item::Fr(f) if frame[*f].kind == Fk::Effect => Some(*f),
            _ => None,
        })
    });
    let Some(replaced) = replaced else {
        // "~ deals 3 damage to target tapped creature. / Addendum — If you
        // cast this spell during your main phase, it deals 5 damage
        // instead." (Summary Judgment): an `Instead` that opens its own
        // line, with no effect before it, restates the line before's effect
        // of the same verb ([instead-subject]).
        let prev = li.checked_sub(1)?;
        let pf = &lds[prev].c.frames;
        return mentions.iter().rev().find_map(|((l, i), t)| {
            let x = &lds[*l].c.evs[*i];
            (*l == prev
                && x.subject
                && x.effect_frame
                    .is_some_and(|f| deals(&pf[f].verb) == deals(&frame[d].verb)))
            .then(|| t.clone())
        });
    };
    if deals(&frame[replaced].verb) != deals(&frame[d].verb) {
        return None;
    }
    mentions.iter().find_map(|((l, i), t)| {
        let x = &ld.c.evs[*i];
        (*l == li && x.subject && x.effect_frame == Some(replaced)).then(|| t.clone())
    })
}

/// "If a source you control would deal damage to a permanent or player, it
/// deals double that damage to that permanent or player instead" (Fiery
/// Emancipation, Torbran, Obosh): the "it" that deals the replacing damage
/// is the source the replaced event names first, never its recipient,
/// which is nearer, and "that permanent or player" is the recipient
/// ([replacement-source]; CR 614.1a, the replacement changes how much that
/// source deals to that recipient). A resolving ability's replacement for
/// the turn is the same (Quest for Pure Flame). So is a replacement that
/// says how much it deals instead: "If a source would deal 4 or more
/// damage to a permanent or player, that source deals 3 damage to that
/// permanent or player instead" (Divine Presence, Equal Treatment), where
/// the source may be said "that source".
fn replaced_damage(ld: &LineData, li: usize, ei: usize, r: &Objects) -> Option<Target> {
    let e = &ld.c.evs[ei];
    let d = e.effect_frame?;
    let frame = &ld.c.frames;
    if !matches!(frame[d].verb.as_str(), "ThatDamage" | "Damage") || *e.frames.last()? != d {
        return None;
    }
    let that_source = Filter {
        kind: Some(Noun::Source),
        ..Filter::default()
    };
    let rep = *e.frames.iter().rev().find(|&&f| {
        matches!(
            frame[f].verb.as_str(),
            "@static:Replacement" | "Replacement"
        )
    })?;
    let said: Vec<usize> = (0..ei)
        .filter(|&i| {
            let x = &ld.c.evs[i];
            x.role == Role::Intro && x.frames.last() == Some(&rep)
        })
        .collect();
    let (&source, recipients) = said.split_first()?;
    // Its source, said first of the effect's objects.
    let i = if matches!(frame[d].items.first(), Some(Item::Ev(i)) if *i == ei) {
        if r.filter != Filter::default() && r.filter != that_source {
            return None;
        }
        source
    } else {
        *recipients.iter().find(|&&i| compat(r, &ld.c.evs[i]))?
    };
    Some(Target::Intro(li, i))
}

/// "Choose a creature you control. Until your next turn, all damage that
/// would be dealt to creatures you control is dealt to that creature
/// instead" (Ascent of the Worthy): the object a redirection deals the
/// damage to is another one than the replaced event's recipient (CR
/// 614.9: "the same damage dealt to another … creature"), so the
/// replacement frame whose recipients the reference passes over; the
/// event's source, said first, stays a candidate ([redirect-not-replaced]).
fn redirect_skips(ld: &LineData, ei: usize, k: Kind) -> Option<usize> {
    if !matches!(k, Kind::Text(_)) {
        return None;
    }
    let e = &ld.c.evs[ei];
    let d = e.effect_frame?;
    let frame = &ld.c.frames;
    // "is dealt to its controller instead" (Treacherous Link, Mirror
    // Strike): the player is another recipient, and "its" is the event's
    // object.
    if frame[d].verb != "RedirectDamage" || *e.frames.last()? != d || e.controller_of {
        return None;
    }
    e.frames.iter().rev().copied().find(|&f| {
        matches!(
            frame[f].verb.as_str(),
            "@static:Replacement" | "Replacement"
        )
    })
}

/// The line, and within the reference's own line the effect, a listed
/// object was said in.
type Group = (usize, Option<usize>);

#[allow(clippy::too_many_arguments)]
fn resolve_one(
    lds: &[LineData],
    li: usize,
    ei: usize,
    k: Kind,
    r: &Objects,
    scope: &[usize],
    intros: &[(usize, usize)],
    self_at: Option<f64>,
    earlier: &[(f64, Vec<Target>, Objects)],
    mentions: &[((usize, usize), Target)],
    out_n: (usize, usize),
    intros_per_line: &[Vec<usize>],
    type_line: &str,
) -> (Option<Target>, Class, Vec<Target>, String) {
    // A quoted ability's own objects; the outer ones before them are read
    // only where nothing of its own fits ([quoted-sees-out]).
    let (all_intros, all_mentions) = (intros, mentions);
    let (intros, mentions) = (&intros[out_n.0..], &mentions[out_n.1..]);
    let ld = &lds[li];
    let e = &ld.c.evs[ei];
    let get = |(l, i): (usize, usize)| &lds[l].c.evs[i];
    // What an "other" is other than is never the card: an "other" that
    // excludes the card itself stays `State::Other`, and an instant or
    // sorcery is never the creature, card or permanent its "other"
    // excludes ([other-than-named-before]). Moment of Glory's "If this
    // spell was cast from a graveyard, also put a +1/+1 counter on each
    // other creature you control" is other than the target, not the spell
    // its condition said last ([other-never-the-card]).
    let not_self = e.anc.last().is_some_and(|&p| {
        ld.c.evs[p].obj.as_ref().is_some_and(|o| {
            o.filter
                .alts
                .iter()
                .flatten()
                .any(|a| matches!(a, Adj::OtherThan(b) if **b == *r))
        })
    });
    let self_at = if not_self { None } else { self_at };
    let mut cands: Vec<Target> = Vec::new();
    let mut note = String::new();
    // "create X tokens, where X is its power": X is worked out before the
    // tokens exist (CR 107.3, 608.2h), so the X of a `Where` cannot mean
    // what its effect makes.
    let where_frame = e.frames.windows(2).rev().find_map(|w| {
        (ld.c.frames[w[0]].verb == "Where" && ld.c.frames[w[1]].kind == Fk::Amount).then_some(w[0])
    });
    // Nor the targets X counts: "it deals X damage divided as you choose
    // among up to X target creatures, where X is its power" (Ravenous
    // Gigantotherium) chooses its targets by X, so "its" is the card
    // ([x-not-what-it-counts]).
    // Nor an object its own words choose by X: "look at the top X cards
    // …, where X is its power. You may put a permanent card with mana
    // value X or less from among them" (Emergent Woodwurm) finds that card
    // by X, so "its" is this creature ([x-not-what-it-counts]).
    let counted_by_x = |x: &Ev| {
        x.obj.as_ref().is_some_and(|o| {
            !matches!(
                o.quant,
                Quant::Unresolved(_) | Quant::SelfRef | Quant::Itself
            ) && crate::ast::says_x(o)
        })
    };
    // And what is said inside such an object's words: "a spell with mana
    // value X or less from among cards revealed this way" (Sunbird's
    // Invocation) names the cards an X revealed.
    let made_by_where = |(l, i): (usize, usize)| {
        let x = get((l, i));
        where_frame.is_some_and(|w| {
            x.frames.contains(&w)
                && (x.role == Role::Made
                    || counted_by_x(x)
                    || x.anc.iter().any(|&a| counted_by_x(&lds[l].c.evs[a])))
        })
    };
    // "Choose two — • Dash Attack — Put two +1/+1 counters on target
    // attacking or blocking creature you control. • Foot Toss — Target
    // creature you control deals damage equal to its power to any other
    // target. Then sacrifice it." (Special Move): each option is a mode (CR
    // 700.2), chosen or not on its own, so a reference in one never means
    // an object said in another ([mode-scope]).
    let other_mode = |(l, i): (usize, usize)| {
        l == li
            && get((l, i))
                .modes
                .iter()
                .any(|(f, m)| e.modes.iter().any(|(g, n)| f == g && m != n))
    };
    // "If it's a creature card that shares a creature type with a creature
    // you control, you may cast it" (Descendants' Path): an object said
    // only as what an `Is` condition's subject is compared with is no
    // candidate, whether it is this card (Kinship) or a new object
    // ([shares-type-if]).
    let compared_only = |(l, i): (usize, usize)| {
        get((l, i)).frames.iter().any(|&f| {
            let fr = &lds[l].c.frames[f];
            fr.kind == Fk::Cond
                && fr.verb == "Is"
                && matches!(fr.items.first(), Some(Item::Ev(s)) if *s != i)
        })
    };
    let push_pool = |cands: &mut Vec<Target>, pred: &dyn Fn(&Ev) -> bool| {
        for &(l, i) in intros.iter().rev() {
            if pred(get((l, i)))
                && compat(r, get((l, i)))
                && !made_by_where((l, i))
                && !other_mode((l, i))
                && !compared_only((l, i))
            {
                cands.push(Target::Intro(l, i));
            }
        }
    };
    let fits = |t: &Target, x: &Ev| match t {
        Target::Intro(..) => compat(r, x),
        Target::SelfCard => !not_self && self_compat(r, type_line),
        Target::Linked(a, b) => compat(r, get((*a, *b))),
        _ => true,
    };
    // "Search your library for a card, exile it …. You may cast the exiled
    // card": an object one verb introduced and a reference exiled fits
    // "the exiled card" too.
    let unmarked = {
        let mut u = r.clone();
        u.filter.posts.retain(|p| !matches!(p, Post::Marked(_)));
        u
    };
    let named_so = |t: (usize, usize)| {
        marked_how(&r.filter).is_some_and(|how| {
            compat(&unmarked, get(t))
                && all_mentions.iter().any(|((l, i), m)| {
                    *m == Target::Intro(t.0, t.1) && verb_matches(how, &get((*l, *i)).verb)
                })
        })
    };
    // A pointer is checked, not resolved: it lands where it says, on an
    // introducer its words fit.
    let back = |b: u8, cands: &mut Vec<Target>, note: &mut String, check: bool| {
        let b = usize::from(b);
        if b == 0 || b > all_intros.len() {
            *note = format!(
                "back {b} out of range ({} introduced before)",
                all_intros.len()
            );
            return;
        }
        let t = all_intros[all_intros.len() - b];
        if check && !compat(r, get(t)) && !named_so(t) {
            *note = format!("back {b} lands on an object its words do not fit");
        }
        cands.push(Target::Intro(t.0, t.1));
    };
    let linked = |line: u8, nth: u8, cands: &mut Vec<Target>, note: &mut String| {
        let l = usize::from(line);
        match intros_per_line
            .get(l)
            .and_then(|v| v.get(usize::from(nth).wrapping_sub(1)))
        {
            Some(&i) => {
                if !compat(r, &lds[l].c.evs[i]) {
                    *note = format!(
                        "line {l} object {nth} does not fit its words (said with {})",
                        lds[l].c.evs[i].verb
                    );
                }
                cands.push(Target::Linked(l, i));
            }
            None => *note = format!("line {l} introduces no object {nth}"),
        }
    };
    match (&r.quant, k) {
        (Quant::BackRef { back: b }, _) => back(*b, &mut cands, &mut note, true),
        (Quant::Rest { of: b }, _) => back(*b, &mut cands, &mut note, false),
        (Quant::RestOfEither(ps), _) => {
            let mut set = Vec::new();
            for p in ps {
                if let Pointer::Back(b) = p {
                    back(*b, &mut set, &mut note, false);
                }
            }
            cands.push(Target::Set(set));
        }
        (Quant::LinkedBackRef { line, nth }, _) => linked(*line, *nth, &mut cands, &mut note),
        (Quant::BackRefs(ps), _) => {
            let mut set = Vec::new();
            for p in ps {
                match p {
                    Pointer::Back(b) => back(*b, &mut set, &mut note, true),
                    Pointer::ThisCard => set.push(Target::SelfCard),
                    Pointer::Linked { line, nth } => linked(*line, *nth, &mut set, &mut note),
                    // A binder is read by `binders`, not counted here.
                    Pointer::Bound(_) | Pointer::LinkedBound { .. } => {}
                }
            }
            cands.push(Target::Set(set));
        }
        _ => {}
    }
    if matches!(
        k,
        Kind::BackRef | Kind::Rest | Kind::LinkedBackRef | Kind::BackRefs
    ) {
        let class = if cands.is_empty() {
            Class::None
        } else {
            Class::Determined
        };
        return (cands.first().cloned(), class, cands, note);
    }
    // "~ deals 2 damage to any target. If this spell was kicked, it deals 4
    // damage instead": the subject of a replacement is the subject of the
    // effect it replaces, whatever was said between them ([instead-subject]).
    if let Some(t) = replaced_subject(lds, li, e, mentions) {
        return (
            Some(t.clone()),
            Class::Determined,
            vec![t],
            "the subject of the effect it replaces".into(),
        );
    }
    // "exile target card …. Search … for any number of cards with the same
    // name as that card and exile them. … you may play one of the exiled
    // cards" (Kotose, the Silent Spider): a pool said by what was done to
    // it is every object this ability did that to, not the last one
    // ([marked-pool]).
    if let Some(how) = marked_how(&r.filter) {
        let pool = e.anc.last().is_some_and(|&parent| {
            ld.c.evs[parent].obj.as_ref().is_some_and(|o| {
                o.filter
                    .posts
                    .iter()
                    .any(|p| matches!(p, Post::FromAmong(_)))
            })
        });
        // "Exile the chosen cards" after two choices (Dreams of Steel and
        // Oil): every card chosen, with or without a pool.
        let chosen = how == Marked::Chosen && k == Kind::Text(Hint::Pile);
        if pool && k == Kind::Text(Hint::Antecedent) || chosen {
            let set: Vec<Target> = intros
                .iter()
                .filter(|&&(l, i)| {
                    l == li
                        && (verb_matches(how, &get((l, i)).verb) && compat(r, get((l, i)))
                            || named_so((l, i)))
                        // Gifts Ungiven's "Put the chosen cards into your
                        // graveyard" after a search: the cards the opponent
                        // chose, not every card found ([search-chosen] is
                        // for a search alone).
                        && (!chosen || get((l, i)).verb.contains("Choose"))
                })
                .map(|&(l, i)| Target::Intro(l, i))
                .collect();
            if set.len() >= 2 {
                return (
                    Some(Target::Set(set.clone())),
                    Class::Determined,
                    vec![Target::Set(set)],
                    "every object the ability did that to".into(),
                );
            }
        }
    }
    if let Some(t) = replaced_damage(ld, li, ei, r) {
        return (
            Some(t.clone()),
            Class::Determined,
            vec![t],
            "the source or recipient of the damage it replaces".into(),
        );
    }
    match k {
        Kind::Text(Hint::Created) => push_pool(&mut cands, &is_tokenish),
        Kind::Text(Hint::Triggering) => push_pool(&mut cands, &|x| x.in_trigger),
        // The one object the clause the condition trails names: what the
        // frame holding the condition says outside it, an object or a
        // reference's pick ("counter that spell if its mana value …").
        Kind::Text(Hint::ClauseObject) => {
            let inner = e
                .frames
                .iter()
                .rposition(|&f| ld.c.frames[f].kind == Fk::Cond);
            // "unless it has the same name as …": the outermost condition
            // of the clause, where the innermost names nothing.
            let outer = e
                .frames
                .iter()
                .rposition(|&f| matches!(ld.c.frames[f].kind, Fk::Effect | Fk::Static))
                .and_then(|s| {
                    (s + 1..e.frames.len()).find(|&j| ld.c.frames[e.frames[j]].kind == Fk::Cond)
                });
            for ci in [inner, outer].into_iter().flatten() {
                if !cands.is_empty() || ci == 0 {
                    continue;
                }
                let (holder, cond) = (e.frames[ci - 1], e.frames[ci]);
                let inside = |x: &Ev| x.frames.contains(&holder) && !x.frames.contains(&cond);
                for ((l, i), t) in mentions.iter().rev() {
                    let x = get((*l, *i));
                    if *l == li && inside(x) && !cands.contains(t) && fits(t, x) {
                        cands.push(t.clone());
                    }
                }
                if cands.is_empty()
                    && scope.iter().any(|&j| {
                        let x = &ld.c.evs[j];
                        j != ei
                            && inside(x)
                            && matches!(x.role, Role::Intro | Role::Ref(_) | Role::SelfMention)
                    })
                {
                    note = "its clause comes after it in reading order".into();
                }
            }
        }
        Kind::Itself => {
            if let Some(&anc) = e
                .anc
                .iter()
                .rev()
                .find(|&&a| matches!(ld.c.evs[a].role, Role::Intro | Role::Skip))
            {
                cands.push(Target::Enclosing(anc));
                note = "in its set's own filter".into();
            } else {
                let ef = e.effect_frame;
                push_pool(&mut cands, &|x| ef.is_some_and(|f| x.frames.contains(&f)));
            }
        }
        Kind::Text(Hint::Listed) | Kind::Text(Hint::Both) => {
            // The latest effect with two or more objects, or (Both) the
            // last object of each of the two effects before.
            let mut groups: Vec<(Group, Vec<Target>)> = Vec::new();
            // A verb said once for two or more objects reads as one effect
            // per object ("exile up to one target artifact you control and
            // up to one target creature you control", Don & Leo), and Arm
            // the Cathars' three "gets" are three of one verb: for `Listed`
            // a run of effects with one verb is one group. The parser marks
            // `Listed` only after such a run ([listed-objects]).
            let verb_of = |x: &Ev| x.effect_frame.map(|f| ld.c.frames[f].verb.as_str());
            let mut last_verb: Option<(usize, Option<&str>)> = None;
            for ((l, i), t) in mentions.iter() {
                let x = get((*l, *i));
                if matches!(t, Target::Intro(..)) && !compat(r, x) {
                    continue;
                }
                // Once and Future's "those cards", a paragraph after "…
                // Exile ~": the card said in another line is no part of the
                // list, which is that line's targets.
                if k == Kind::Text(Hint::Listed) && *l != li && matches!(t, Target::SelfCard) {
                    continue;
                }
                let mut key = (*l, if *l == li { x.effect_frame } else { None });
                if k == Kind::Text(Hint::Listed) && *l == li {
                    let v = verb_of(x);
                    if let (Some((g, _)), Some((pl, pv))) = (groups.last(), last_verb) {
                        if pl == *l && pv.is_some() && pv == v {
                            key = *g;
                        }
                    }
                    last_verb = Some((*l, v));
                }
                match groups.last_mut() {
                    Some((g, v)) if *g == key => {
                        if !v.contains(t) {
                            v.push(t.clone())
                        }
                    }
                    _ => groups.push((key, vec![t.clone()])),
                }
            }
            if k == Kind::Text(Hint::Listed) {
                if let Some((_, v)) = groups.iter().rev().find(|(_, v)| v.len() >= 2) {
                    cands.push(Target::Set(v.clone()));
                }
            } else if let [(_, g)] = &groups[..] {
                // "When this creature blocks a creature, destroy both
                // creatures" (Alaborn Zealot), "Whenever equipped creature
                // blocks or becomes blocked by a creature, destroy both
                // creatures" (Dead-Iron Sledge): the two sides of the event,
                // one of them the card when only one other is named
                // ([both-sides]).
                match &g[..] {
                    [a, b] => cands.push(Target::Set(vec![a.clone(), b.clone()])),
                    [a] if self_at.is_some() && self_compat(r, type_line) => {
                        cands.push(Target::Set(vec![Target::SelfCard, a.clone()]))
                    }
                    _ => {}
                }
            }
            if k == Kind::Text(Hint::Both) && cands.is_empty() && groups.len() >= 2 {
                let n = groups.len();
                let last = |g: &Vec<Target>| g.last().expect("a group is never empty").clone();
                cands.push(Target::Set(vec![
                    last(&groups[n - 2].1),
                    last(&groups[n - 1].1),
                ]));
            }
        }
        _ if k == Kind::Text(Hint::Linked) || linked_post(&r.filter).is_some() => {
            let verb = linked_post(&r.filter).unwrap_or("?");
            let vm = |x: &Ev| {
                if verb == TOKEN {
                    is_tokenish(x)
                } else {
                    x.verb.contains(verb)
                }
            };
            push_pool(&mut cands, &vm);
            let pooled = cands.len();
            for (lj, ints) in intros_per_line.iter().enumerate() {
                if lj == li {
                    continue;
                }
                for &i in ints {
                    let x = &lds[lj].c.evs[i];
                    if vm(x) && compat(r, x) {
                        cands.push(Target::Linked(lj, i));
                    }
                }
            }
            // "When ~ enters, exile up to one target nonland permanent and up
            // to one target nonland permanent card from a graveyard. … When
            // ~ dies, … return the exiled cards" (The Spot, Living Portal):
            // the cards a linked ability exiled are every card it exiled
            // (CR 607.2a), so several on the one linked line are all of them
            // ([linked-exiled-all]).
            let linked = &cands[pooled..];
            // "exile target nonland permanent … and all other permanents
            // with the same name as that permanent" (Detention Sphere): one
            // object that holds the others is already all of them.
            let holds_the_rest = linked.iter().any(|t| {
                matches!(t, Target::Linked(l, i) if lds[*l].c.evs[*i].obj.as_ref().is_some_and(|o| matches!(o.quant, Quant::WithAllOthers(_))))
            });
            if pooled == 0
                && !holds_the_rest
                && (verb == "Exile" || marked_how(&r.filter) == Some(Marked::Exiled))
                && linked.len() > 1
                && linked.iter().all(|t| matches!((t, &linked[0]), (Target::Linked(l, _), Target::Linked(l0, _)) if l == l0))
            {
                cands = vec![Target::Set(std::mem::take(&mut cands))];
                note = "every card its linked line exiled".into();
            }
        }
        // "you may put a creature card that shares a creature type with
        // enchanted creature from among them" (Call to the Kindred): the
        // pool the card is chosen from is never part of that card's own
        // description, so an object said inside the same object as the
        // reference is no pool ([pool-not-own-words]).
        Kind::Text(Hint::Pool) => {
            let own = e.anc.last().copied();
            let inside: Vec<&Ev> =
                ld.c.evs
                    .iter()
                    .filter(|x| own.is_some_and(|a| x.anc.contains(&a)))
                    .collect();
            // "Then you may sacrifice a creature. If you do, you may put a
            // creature card … from among those cards" (Birthing Ritual): one
            // object chosen by "a" is nothing to choose from among, so a pool
            // is the look's pile before it ([pool-not-one]).
            // "Put one of those cards into your hand, one into your
            // graveyard" (Moment of Truth): "one of" is one object too, and
            // so is "up to one" ("up to one land card from among them … and
            // up to one Elf card from among them", Bounty of Skemfar).
            let one = |x: &Ev| {
                x.role != Role::Made
                    && x.obj.as_ref().is_some_and(|o| {
                        matches!(
                            o.quant,
                            Quant::One | Quant::N(Amount::N(1)) | Quant::UpTo(Amount::N(1))
                        ) || matches!(
                            o.quant,
                            Quant::Target {
                                n: Amount::N(1),
                                ..
                            }
                        )
                    })
            };
            // "If a land card was milled this way, create a Treasure token.
            // … you may cast a spell from among those cards" (Locke, Treasure
            // Hunter): a spell is cast from cards, and a token is no card
            // (CR 108.2b), so the pool a spell or a card is chosen from is
            // never the tokens an effect made ([cast-from-among-cards]).
            let card = own.is_some_and(|a| {
                ld.c.evs[a]
                    .obj
                    .as_ref()
                    .is_some_and(|o| matches!(o.filter.kind, Some(Noun::Spell | Noun::Card)))
            });
            let token = |x: &Ev| card && x.role == Role::Made && x.verb == TOKEN;
            // "you may play lands and cast spells from among those cards"
            // (Kheru Mind-Eater): the "from among" said once after the last
            // item is every item's, so an item of the same permissions is
            // never the pool another chooses from ([look-at-exiled-with]).
            let play_from = |x: &Ev| {
                x.frames
                    .iter()
                    .any(|&f| ld.c.frames[f].verb.starts_with("@static:PlayFrom"))
            };
            let item = |x: &Ev| {
                play_from(e)
                    && play_from(x)
                    && x.obj
                        .as_ref()
                        .is_some_and(|o| o.filter.posts.iter().any(Post::is_pool))
            };
            push_pool(&mut cands, &|x| {
                !one(x) && !token(x) && !item(x) && !inside.iter().any(|y| std::ptr::eq(*y, x))
            });
            if cands.is_empty() {
                push_pool(&mut cands, &|x| !inside.iter().any(|y| std::ptr::eq(*y, x)));
            }
            if cands.is_empty() {
                push_pool(&mut cands, &|_| true);
            }
        }
        // "the rest": what the nearest choice left, of the pool it chose
        // from.
        Kind::Text(Hint::Rest) => {
            let chose = |x: &Ev| {
                // A dig's pile is the pool its found card was chosen from,
                // not a choice (Curse of Unbinding's "the rest of the
                // revealed cards" is what the found card left).
                x.role == Role::Made && x.verb != TOKEN && !x.verb.starts_with("UntilFound")
                    || x.obj.as_ref().is_some_and(|o| {
                        o.filter
                            .posts
                            .iter()
                            .any(|p| matches!(p, Post::FromAmong(_)))
                            || matches!(
                                o.quant,
                                Quant::One
                                    | Quant::N(_)
                                    | Quant::UpTo(_)
                                    | Quant::UpToFromEach(_)
                                    | Quant::AnyNumber
                                    | Quant::Target { .. }
                            )
                    })
            };
            // "you may attach it to a creature you control. Put the rest of
            // those cards on the bottom" (Armored Skyhunter), "if it has the
            // same name as a permanent. Put the rest" (Mitotic
            // Manipulation): one object chosen where it already is, with no
            // pool it was chosen from among, leaves no rest, so an earlier
            // choice from a pool or a pile wins ([dig-pile], [the-other]).
            // Several chosen where they are still leave a rest ("chooses a
            // number of lands they control … sacrifices the rest",
            // Balance), and so does a pile picked from the piles ("Put one
            // pile into your hand and the other", Fact or Fiction).
            let pooled = |x: &Ev| {
                x.role == Role::Made
                    || x.verb.starts_with("UntilFound")
                    || x.obj.as_ref().is_some_and(|o| {
                        !matches!(
                            o.quant,
                            Quant::One
                                | Quant::N(Amount::N(1))
                                | Quant::UpTo(Amount::N(1))
                                | Quant::Target {
                                    n: Amount::N(1),
                                    ..
                                }
                        ) || o.filter.kind == Some(Noun::Pile)
                            || o.filter.posts.iter().any(|p| {
                                matches!(
                                    p,
                                    Post::FromAmong(_)
                                        | Post::FromHand(_)
                                        | Post::InPile(_)
                                        | Post::Marked(..)
                                        | Post::MarkedFrom { .. }
                                        | Post::From(_)
                                ) || matches!(p, Post::In(z) if *z != Zone::Battlefield)
                            })
                    })
            };
            let choice = intros
                .iter()
                .rev()
                .position(|&(l, i)| chose(get((l, i))) && pooled(get((l, i))))
                .or_else(|| intros.iter().rev().position(|&(l, i)| chose(get((l, i)))));
            if let Some(at) = choice {
                let (l, i) = intros[intros.len() - 1 - at];
                // "Put one of those cards into your hand. If this spell was
                // kicked, put two of those cards into your hand instead.
                // Put the rest …" (Consult the Star Charts): the choice an
                // `Instead` makes replaces the one before it, which is then
                // never made (CR 614.6), so the rest is of whichever was
                // made ([instead-either-object]). Not from inside the
                // `Instead` (Flow State's own "and the rest").
                let x = get((l, i));
                let frames = &ld.c.frames;
                let instead = x
                    .frames
                    .iter()
                    .rev()
                    .copied()
                    .find(|&f| frames[f].verb == "Instead")
                    .filter(|f| !e.frames.contains(f));
                let replaced = instead.and_then(|f| {
                    intros[..intros.len() - 1 - at]
                        .iter()
                        .rev()
                        .copied()
                        .find(|&(l2, i2)| {
                            let y = get((l2, i2));
                            l2 == l && !y.frames.contains(&f) && y.verb == x.verb && chose(y)
                        })
                });
                // "you may put a creature card with mana value X or less
                // from among those cards onto the battlefield, where X is
                // …. Put the rest on the bottom" (Birthing Ritual): a card
                // chosen by an X its `Where` defines is fixed only inside
                // that `Where`, so a rest said outside it is what the moves
                // left of the pile it was chosen from ([the-other],
                // [where-x-binds]).
                let in_where = x.obj.as_ref().is_some_and(crate::ast::says_x)
                    && x.frames
                        .iter()
                        .any(|&f| frames[f].verb == "Where" && !e.frames.contains(&f));
                let made_pile = intros[..intros.len() - 1 - at]
                    .iter()
                    .rev()
                    .position(|&(l2, i2)| {
                        let y = get((l2, i2));
                        y.role == Role::Made && y.verb != TOKEN && !y.verb.starts_with("UntilFound")
                    })
                    .map(|p| intros.len() - 2 - at - p);
                // "You may put up to one land card from among them onto the
                // battlefield tapped and up to one Elf card from among them
                // into your hand. Put the rest on the bottom" (Bounty of
                // Skemfar): two choices from among one pile, and the rest is
                // what both left of the pile, not what the last left of it.
                // An earlier choice something referred back to may be the
                // pool the last was chosen from, and is left alone, as is a
                // choice an `Instead` replaced, whose rest is of whichever
                // was made ([the-other], [instead-either-object]).
                let from_among = |y: &Ev| {
                    y.obj.as_ref().is_some_and(|o| {
                        o.filter
                            .posts
                            .iter()
                            .any(|p| matches!(p, Post::FromAmong(_)))
                    })
                };
                let twice = replaced.is_none()
                    && made_pile.is_some_and(|p| {
                        from_among(x)
                            && intros[p + 1..intros.len() - 1 - at]
                                .iter()
                                .any(|&(l2, i2)| {
                                    from_among(get((l2, i2)))
                                        && !earlier
                                            .iter()
                                            .any(|(_, ts, _)| ts.contains(&Target::Intro(l2, i2)))
                                })
                    });
                let pile = (in_where || twice)
                    .then(|| made_pile.map(|p| intros[p]))
                    .flatten();
                match (pile, replaced) {
                    (Some((l2, i2)), _) => {
                        cands.push(Target::Intro(l2, i2));
                        note = if in_where {
                            "the rest of the pile a card chosen by a Where's X was chosen from"
                        } else {
                            "the rest of the pile two choices were made from among"
                        }
                        .into();
                    }
                    (None, Some((l2, i2))) => {
                        cands.push(Target::Set(vec![
                            Target::Intro(l2, i2),
                            Target::Intro(l, i),
                        ]));
                        note = "the rest of whichever of the replaced choice and its replacement was made".into();
                    }
                    (None, None) => cands.push(Target::Intro(l, i)),
                }
            }
        }
        // Antecedent, OriginalAndCopies: any earlier object that fits.
        _ => {
            let copies = k == Kind::Text(Hint::OriginalAndCopies);
            // "the exiled cards" after a dig: the pile it moved, before the
            // card it found ([dig-pile]).
            let pile = |x: &Ev| x.role == Role::Made && x.verb.starts_with("UntilFound");
            let piles = k == Kind::Text(Hint::Pile);
            if piles {
                push_pool(&mut cands, &pile);
            }
            if cands.is_empty() {
                push_pool(&mut cands, &|x| !copies || x.verb.contains("Copy"));
            }
            // "you may copy it. If you do, those spells gain wither"
            // (Spinerock Tyrant): the spell copied and its copy
            // ([those-spells-cast]), not the copy alone.
            if copies {
                if let [Target::Intro(..)] = &cands[..] {
                    let copied = mentions.iter().rev().find_map(|((l, i), t)| {
                        let x = get((*l, *i));
                        (matches!(x.role, Role::Ref(_)) && x.verb == "Copy").then(|| t.clone())
                    });
                    if let Some(orig) = copied {
                        cands = vec![Target::Set(vec![orig, cands[0].clone()])];
                    }
                }
            }
            if self_at.is_some() && self_compat(r, type_line) {
                cands.push(Target::SelfCard);
            }
            // "Turn this creature face up. If you can't, exile it, then you
            // may cast the exiled card" (Etrata, Deadly Fugitive): the card
            // is what the ability itself exiled, and nothing else was
            // ([marked-self]).
            let self_marked = marked_how(&r.filter).is_some_and(|how| {
                all_mentions.iter().any(|((l, i), m)| {
                    *m == Target::SelfCard && verb_matches(how, &get((*l, *i)).verb)
                })
            });
            if cands.is_empty()
                && self_marked
                && r.filter.alts.is_empty()
                && matches!(r.filter.kind, None | Some(Noun::Card))
            {
                cands.push(Target::SelfCard);
            }
            // A reference back to a reference: the same object, when it
            // fits.
            for (_, ts, _) in earlier.iter() {
                for t in ts {
                    let ok = match t {
                        Target::Linked(l, i) => compat(r, &lds[*l].c.evs[*i]),
                        Target::SelfCard => !not_self && self_compat(r, type_line),
                        _ => false,
                    };
                    if ok && !cands.contains(t) {
                        cands.push(t.clone());
                    }
                }
            }
        }
    }
    // "The chosen creature" with no choice in the ability: a linked
    // ability's choice (CR 607.2d).
    if cands.is_empty() && !matches!(k, Kind::Itself | Kind::Text(Hint::Rest)) {
        if let Some(how) = marked_how(&r.filter) {
            for (lj, ints) in intros_per_line.iter().enumerate() {
                if lj == li {
                    continue;
                }
                for &i in ints {
                    let x = &lds[lj].c.evs[i];
                    if verb_matches(how, &x.verb) && compat(r, x) {
                        cands.push(Target::Linked(lj, i));
                    }
                }
            }
            if !cands.is_empty() {
                note = "linked by its Marked post".into();
            }
        }
    }
    // What no rule above found, read again more widely. Each is tried only
    // where nothing fit, so no reference that had a referent moves.
    if cands.is_empty() {
        match k {
            Kind::Text(Hint::Antecedent | Hint::Pile | Hint::ClauseObject | Hint::Linked)
                if marked_how(&r.filter).is_some() =>
            {
                // A quoted ability's "the exiled card" is the card the
                // ability that gave it exiled (Timothar, Baron of Bats).
                for &(l, i) in all_intros.iter().rev() {
                    if named_so((l, i)) {
                        cands.push(Target::Intro(l, i));
                    }
                }
                if !cands.is_empty() {
                    note = "a reference before it did what its words say".into();
                }
            }
            // "When you next cast a spell with {X} …, you draw a card and
            // gain half X life" (Brass Infiniscope): the object of a
            // delayed trigger's event, never what its effects make (the
            // drawn card).
            Kind::Text(Hint::Triggering) => {
                for &(l, i) in intros.iter().rev() {
                    let x = get((l, i));
                    let delayed = x
                        .effect_frame
                        .is_some_and(|f| lds[l].c.frames[f].verb.starts_with("Delayed"));
                    if delayed && x.role != Role::Made && compat(r, x) {
                        cands.push(Target::Intro(l, i));
                    }
                }
            }
            _ => {}
        }
    }
    // "permanents that had a counter put on them this way", "target spell
    // with mana value … the number of cards in its controller's
    // graveyard": a reference inside the filter of the set it describes,
    // with nothing before it, is each one of that set in turn.
    if cands.is_empty()
        && matches!(
            k,
            Kind::Text(Hint::Antecedent | Hint::Pile | Hint::ClauseObject)
        )
    {
        if let Some(&anc) = e
            .anc
            .iter()
            .rev()
            .find(|&&a| matches!(ld.c.evs[a].role, Role::Intro | Role::Skip))
        {
            cands.push(Target::Enclosing(anc));
            note = "in its set's own filter".into();
        }
    }
    // "Whenever a creature attacks you or a planeswalker you control, it
    // gets -5/-0" (Jace, Reality Sculptor; Crown of Doom): what is attacked
    // only says which attacks trigger it, so a reference the attacker fits
    // is the attacker ([attack-recipient]).
    let attackers: BTreeSet<usize> = cands
        .iter()
        .filter_map(|t| match t {
            Target::Intro(l, i) => match get((*l, *i)).attack {
                Some((n, false)) => Some(n),
                _ => None,
            },
            _ => None,
        })
        .collect();
    cands.retain(|t| match t {
        Target::Intro(l, i) => {
            !matches!(get((*l, *i)).attack, Some((n, true)) if attackers.contains(&n))
        }
        _ => true,
    });
    // "Whenever enchanted creature attacks and isn't blocked, its controller
    // may have it deal damage … to another target creature. If that player
    // does, the attacking creature assigns no combat damage this turn"
    // (Farrel's Mantle): a reference described as attacking is the
    // trigger's attacker, not another creature that may also be attacking
    // ([attacking-is-the-attacker]).
    let attacking = r
        .filter
        .alts
        .iter()
        .any(|a| a.contains(&Adj::State(State::Attacking)));
    if attacking && cands.len() > 1 {
        let is_attacker = |t: &Target| match t {
            Target::Intro(l, i) => matches!(get((*l, *i)).attack, Some((_, false))),
            _ => false,
        };
        if cands.iter().any(is_attacker) {
            cands.retain(is_attacker);
            note = "the trigger's attacker".into();
        }
    }
    // "each other token you control becomes a copy of that token"
    // (Brudiclad, Telchor Engineer): what becomes a copy is never what it
    // copies, so the reference in a copy's "of" leaves the copying object
    // said in its own clause to the one before it ([copy-of-not-itself]).
    if let Some(f) = e.effect_frame {
        if ld.c.frames[f].verb == "BecomesCopy" {
            let own = |t: &Target| match t {
                Target::Intro(l, i) => *l == li && get((*l, *i)).effect_frame == Some(f),
                _ => false,
            };
            if cands.iter().any(|t| !own(t)) {
                cands.retain(|t| !own(t));
            }
        }
    }
    let mut seen = BTreeSet::new();
    cands.retain(|t| seen.insert(t.clone()));
    // "Creatures can't attack you or planeswalkers you control unless their
    // controller pays {1} for each of those creatures": a reference inside a
    // restriction means the restricted subject, said first, before any
    // object of its rule ([restricted-subject]).
    if cands.len() > 1 {
        if let Some(&rf) = e.frames.iter().rev().find(|&&f| {
            matches!(
                ld.c.frames[f].verb.as_str(),
                "Restrict" | "@static:Restrict"
            )
        }) {
            let subject = cands
                .iter()
                .filter_map(|t| match t {
                    Target::Intro(l, i) if *l == li && ld.c.evs[*i].frames.contains(&rf) => {
                        Some(*i)
                    }
                    _ => None,
                })
                .min();
            if let Some(i) = subject {
                cands.retain(|t| *t == Target::Intro(li, i));
                note = "the restricted subject".into();
            }
        }
    }
    // "Another target creature blocks it this turn if able" (Feral
    // Contest): a creature never blocks itself (CR 509.1a: it blocks an
    // attacking creature, and it is the defending player's), so the
    // attacker said in the rule is any candidate but the restricted
    // subject ([blocks-this-turn]).
    if cands.len() > 1 {
        if let Some(&rf) = e
            .frames
            .iter()
            .rev()
            .find(|&&f| ld.c.frames[f].verb == "Restrict>Blocks")
        {
            let subject = cands
                .iter()
                .filter_map(|t| match t {
                    Target::Intro(l, i) if *l == li && ld.c.evs[*i].frames.contains(&rf) => {
                        Some(*i)
                    }
                    _ => None,
                })
                .min();
            if let Some(i) = subject {
                cands.retain(|t| *t != Target::Intro(li, i));
                note = "the attacker it blocks, not the blocker".into();
            }
        }
    }
    // "Choose any target. Reveal cards … until you reveal a nonland card.
    // ~ deals damage equal to that card's mana value to that permanent or
    // player" (Erratic Explosion): a reference that names a permanent or a
    // player is never a card still in a library, hand or graveyard, and
    // "each creature you control deals damage equal to its power to that
    // creature" (Moonlight Hunt) never deals it to itself, so neither is
    // picked over another candidate ([permanent-not-card]).
    if cands.len() > 1 && names_permanent(r) {
        // Its recipient, not "equal to its power": outside the amount.
        let recipient = !e.subject && !e.frames.iter().any(|&f| ld.c.frames[f].kind == Fk::Amount);
        // The source may itself be a reference: "then each of those
        // creatures deals damage equal to its power to that creature" (Alpha
        // Brawl) is dealt by the set a reference picked, so that set is the
        // source too.
        let source_by_reference = |t: &Target| {
            recipient
                && mentions.iter().any(|((l, i), m)| {
                    m == t
                        && *l == li
                        && ld.c.evs[*i].subject
                        && ld.c.evs[*i].effect_frame == e.effect_frame
                })
        };
        let keep = |t: &Target| match t {
            Target::Intro(l, i) => {
                let x = get((*l, *i));
                !(card_off_battlefield(x)
                    || recipient && x.subject && *l == li && x.effect_frame == e.effect_frame
                    || source_by_reference(t))
            }
            _ => true,
        };
        if cands.iter().any(keep) && !cands.iter().all(keep) {
            cands.retain(keep);
            note = "a permanent, not a card off the battlefield or the damage's source".into();
        }
    }
    // "~ deals 3 damage to target creature. If that creature has a +1/+1
    // counter on it, ~ deals 5 damage to it instead" (Bring Low): a
    // reference after "to" is never the same damage's source, which
    // English says as "itself", so with the card as the source "it" is the
    // other candidate ([recipient-not-source]). Only the recipient itself:
    // "that creature deals damage equal to its power to its controller"
    // (Ana Battlemage) is the creature's own controller.
    if cands.len() > 1 && e.recipient {
        let source = mentions.iter().find_map(|((l, i), t)| {
            let x = get((*l, *i));
            (*l == li && x.subject && x.effect_frame == e.effect_frame).then(|| t.clone())
        });
        if let Some(s) = source.filter(|s| cands.contains(s) && cands.iter().any(|t| t != s)) {
            cands.retain(|t| *t != s);
            note = "the damage's recipient, not its source".into();
        }
    }
    // "Target creature you control deals damage equal to its power to any
    // other target. Then sacrifice it." (Burn Together): a player can't
    // sacrifice a permanent they don't control (CR 701.21a), so what you
    // sacrifice is the candidate said to be yours, not a target that may be
    // anyone's ([sacrifice-yours]). Only against targets: tokens you made
    // are yours unsaid (Redoubled Stormsinger's "sacrifice those tokens").
    if cands.len() > 1
        && e.frames.last().is_some_and(|&f| {
            ld.c.frames[f].kind == Fk::Effect && ld.c.frames[f].verb == "Sacrifice>You"
        })
    {
        let obj = |t: &Target| match t {
            Target::Intro(l, i) => get((*l, *i)).obj.clone(),
            _ => None,
        };
        let yours = |t: &Target| {
            obj(t).is_some_and(|o| o.filter.posts.contains(&Post::Controller(Player::You)))
        };
        let anyones_target = |t: &Target| obj(t).is_some_and(|o| targeted(&o));
        if cands.iter().filter(|t| yours(t)).count() == 1
            && cands.iter().all(|t| yours(t) || anyones_target(t))
            && !cands.iter().all(yours)
        {
            cands.retain(yours);
            note = "what you sacrifice is yours".into();
        }
    }
    // "Sacrifice a creature. When you do, ~ deals X damage to any target,
    // "this enchantment deals X damage divided as you choose among any number
    // of target creatures, where X is the number of age counters on it"
    // (Magmatic Core): a bare "it" counted counters on is one object, so
    // not a set chosen or moved together while the card is there to be
    // meant ([counters-on-it]). A static's or a loop's subject is each object
    // in turn and stays (Spark Rupture's "loyalty counters on it").
    let counted_on = e.anc.last().is_some_and(|&a| {
        ld.c.evs[a]
            .obj
            .as_ref()
            .is_some_and(|o| matches!(o.filter.kind, Some(Noun::Counter(_))))
    });
    if cands.len() > 1
        && counted_on
        && r.filter == Filter::default()
        && cands.contains(&Target::SelfCard)
    {
        let set = |t: &Target| {
            matches!(t, Target::Intro(l, i) if get((*l, *i)).obj.as_ref().is_some_and(|o| {
                match &o.quant {
                    Quant::All
                    | Quant::AnyNumber
                    | Quant::AnyNumberOfTarget
                    | Quant::AnyNumberOfOtherTarget => true,
                    Quant::Target { n, .. } | Quant::OtherTarget { n, .. } => *n != Amount::N(1),
                    _ => false,
                }
            }))
        };
        if cands.iter().any(set) {
            cands.retain(|t| !set(t));
            note = "one object counters are on, not a set".into();
        }
    }
    // "reveal the top card of your library. If it's a creature card, you
    // draw cards equal to its power and you gain life equal to its
    // toughness" (Nissa's Revelation): a power, toughness or mana value is
    // one object's, so never the several cards a draw or a mill made
    // ([property-of-one]).
    let of_one = e
        .frames
        .iter()
        .rev()
        .find(|&&f| ld.c.frames[f].kind == Fk::Amount)
        .is_some_and(|&f| {
            matches!(
                ld.c.frames[f].verb.as_str(),
                "PowerOf" | "ToughnessOf" | "ManaValueOf"
            )
        });
    // "create three 1/1 red Hamster creature tokens, then it deals X
    // damage" (Rolling Hamsphere): what "deals" is one source, so never
    // the several tokens a creation made either.
    if cands.len() > 1 && (of_one || e.subject) {
        let many = |t: &Target| matches!(t, Target::Intro(l, i) if get((*l, *i)).many);
        if cands.iter().any(many) && !cands.iter().all(many) {
            cands.retain(|t| !many(t));
            note = "one object, not the several a draw or a creation made".into();
        }
    }
    // "Then destroy all other creatures if its power is exactly 20"
    // (Amalia Benavides Aguirre): a trailing "if" is asked once, before
    // its clause is done, so "its" is no one of all the creatures the
    // clause names ([trailing-if-not-all]).
    let cond_at = e
        .frames
        .iter()
        .rposition(|&f| ld.c.frames[f].kind == Fk::Cond);
    if let Some(ci) = cond_at.filter(|&ci| ci > 0) {
        let (holder, cond) = (e.frames[ci - 1], e.frames[ci]);
        let trailing_if =
            ld.c.frames[holder].verb == "If" && ld.c.frames[holder].trail == Trail::CondLast;
        let all_in_clause = |t: &Target| {
            matches!(t, Target::Intro(l, i) if *l == li && {
                let x = get((*l, *i));
                x.frames.contains(&holder)
                    && !x.frames.contains(&cond)
                    && x.obj.as_ref().is_some_and(|o| o.quant == Quant::All)
            })
        };
        if trailing_if && cands.iter().any(all_in_clause) {
            let others = cands.iter().any(|t| !all_in_clause(t));
            // With nothing else said, the card the ability said before it
            // ("~ explores").
            if others || self_at.is_some() {
                cands.retain(|t| !all_in_clause(t));
                if cands.is_empty() {
                    cands.push(Target::SelfCard);
                }
                note = "a trailing condition is asked once, not of each of a set".into();
            }
        }
    }
    // "Whenever an Archer you control deals damage to a creature, that
    // Archer deals that much damage …" (Greatbow Doyen): a reference that
    // names a subtype is the object said with that subtype, not a nearer one
    // that only might have it ([named-subtype]).
    let (_, rs) = type_words(&r.filter);
    if cands.len() > 1 && !rs.is_empty() {
        let says = |t: &Target| match t {
            Target::Intro(l, i) => {
                let x = get((*l, *i));
                let s = match (&x.token, &x.obj) {
                    (Some(tk), _) => token_words(tk).1,
                    (None, Some(o)) => type_words(&o.filter).1,
                    _ => BTreeSet::new(),
                };
                !s.is_disjoint(&rs)
            }
            _ => false,
        };
        if cands.iter().any(says) && !cands.iter().all(says) {
            cands.retain(says);
            note = "said with its subtype".into();
        }
    }
    // "Sacrifice a creature. When you do, ~ deals X damage to any target,
    // where X is that creature's power" (Minsc & Boo): "any target" may be a
    // player or a planeswalker, so "that creature" is the object said as a
    // creature, not the one whose words don't say what it is
    // ([named-not-any-target]).
    let (rt, _) = type_words(&r.filter);
    if cands.len() > 1 && !rt.is_empty() {
        let words_of = |t: &Target| match t {
            Target::Intro(l, i) => {
                let x = get((*l, *i));
                match (&x.token, &x.obj) {
                    (Some(tk), _) => token_words(tk).0,
                    (None, Some(o)) => type_words(&o.filter).0,
                    _ => BTreeSet::new(),
                }
            }
            _ => BTreeSet::new(),
        };
        let any_target = |t: &Target| {
            matches!(t, Target::Intro(l, i) if get((*l, *i)).obj.as_ref().is_some_and(|o| {
                matches!(o.quant, Quant::AnyTarget { .. } | Quant::AnyOtherTarget { .. })
                    && o.filter.alts.is_empty()
            }))
        };
        if cands.iter().any(any_target)
            && cands
                .iter()
                .any(|t| !any_target(t) && !words_of(t).is_disjoint(&rt))
        {
            cands.retain(|t| !any_target(t));
            note = "said as what it is, not any target".into();
        }
        // "Whenever you cast a spell that targets only a single creature,
        // gain control of that creature" (Loki, God of Lies): a spell whose
        // words give it no type is "that spell", so "that creature" is the
        // object the spell targets, said as a creature ([targets-only]).
        let untyped_spell = |t: &Target| {
            matches!(t, Target::Intro(l, i) if get((*l, *i)).obj.as_ref().is_some_and(|o| {
                o.filter.kind == Some(Noun::Spell) && type_words(&o.filter).0.is_empty()
            }))
        };
        // The object said as that type must not be a spell itself: "If you
        // cast a spell this way, that artifact enters tapped" (Edgar) is the
        // spell cast, not the permission's "artifact spell" description.
        let not_spell = |t: &Target| {
            matches!(t, Target::Intro(l, i) if get((*l, *i)).obj.as_ref().is_some_and(|o| {
                o.filter.kind != Some(Noun::Spell)
            }))
        };
        if cands.iter().any(untyped_spell)
            && cands
                .iter()
                .any(|t| not_spell(t) && !words_of(t).is_disjoint(&rt))
        {
            cands.retain(|t| !untyped_spell(t));
            note = "said as what it is, not the spell".into();
        }
    }
    // "Whenever this creature becomes blocked by a creature, it deals 2
    // damage to that creature" (Acolyte of the Inferno): a bare "it" dealing
    // damage to a reference said after it, which names the other object, is
    // the card; the creature isn't dealing damage to itself ([source-not-
    // recipient]).
    if cands.len() > 1
        && e.subject
        && r.filter == Filter::default()
        && cands.contains(&Target::SelfCard)
    {
        let recipient = ld.c.evs[ei + 1..].iter().find(|x| {
            !x.subject
                && x.effect_frame == e.effect_frame
                && x.obj
                    .as_ref()
                    .is_some_and(|o| reference(o).is_some() && o.filter != Filter::default())
        });
        if let Some(rx) = recipient.and_then(|x| x.obj.as_ref()) {
            let named = |t: &Target| matches!(t, Target::Intro(l, i) if compat(rx, get((*l, *i))));
            if cands.iter().any(named) {
                cands.retain(|t| !named(t));
                note = "the card, not the damage's recipient".into();
            }
        }
    }
    // "you may attach an Equipment you control to it" (Goldwardens'
    // Gambit, Nahiri), "return enchanted creature card to the battlefield
    // and attach this Aura to it" (Animate Dead): an Equipment or Aura can't
    // be attached to itself (CR 301.5c, 303.4d), so what an `Attach` says
    // after "to" is never what it attaches ([attach-not-itself]).
    if cands.len() > 1 && !e.attached {
        if let Some(f) = e.effect_frame.filter(|&f| ld.c.frames[f].verb == "Attach") {
            let attached = mentions.iter().find_map(|((l, i), t)| {
                let x = &ld.c.evs[*i];
                (*l == li && x.attached && x.effect_frame == Some(f)).then(|| t.clone())
            });
            if let Some(a) = attached {
                if cands.iter().any(|t| *t != a) && cands.contains(&a) {
                    cands.retain(|t| *t != a);
                    note = "where it is attached, not what it attaches".into();
                }
            }
        }
    }
    // "Destroy target artifact, enchantment, or land. If a land was
    // destroyed this way, its controller … Otherwise, its controller …"
    // (Dire-Strain Rampage): the other branch happens only where the `If`
    // didn't, so nothing its condition or its effects introduced exists
    // there ([otherwise-not-if]). "If you do, put one of those cards into
    // your hand. If you don't, put one of those cards on the bottom"
    // (Preferred Selection): an `IfYouDont` is the alternative to its
    // `IfYouDo` the same way ([branch-binds]).
    if cands.len() > 1 {
        let frames = &ld.c.frames;
        let alt_if = e.frames.windows(2).rev().find_map(|w| {
            let alt_of = match frames[w[1]].verb.as_str() {
                _ if frames[w[1]].kind != Fk::Effect => return None,
                "Otherwise" => "If",
                "IfYouDont" => "IfYouDo",
                _ => return None,
            };
            let items = &frames[w[0]].items;
            let at = items
                .iter()
                .position(|it| matches!(it, Item::Fr(f) if *f == w[1]))?;
            let before = items[..at].iter().rev().find_map(|it| match it {
                Item::Fr(f) if frames[*f].kind == Fk::Effect => Some(*f),
                _ => None,
            })?;
            (frames[before].verb == alt_of).then_some(before)
        });
        if let Some(f) = alt_if {
            let keep = |t: &Target| !matches!(t, Target::Intro(l, i) if *l == li && get((*l, *i)).frames.contains(&f));
            if cands.iter().any(keep) && !cands.iter().all(keep) {
                cands.retain(keep);
                note = "not what the branch it is the alternative to introduced".into();
            }
        }
    }
    // "You may reveal an Eldrazi card you own from outside the game or
    // choose a face-up Eldrazi card you own in exile. Put that card into
    // your hand" (Coax from the Blind Eternities): after an `Or` whose
    // options each introduce an object, a reference from outside it is
    // whichever was taken, the nearest that fits from each option
    // ([or-either-object]). A trigger event's `Or` is one too: "Whenever
    // you cast an instant or sorcery spell … or activate an ability …, copy
    // that spell or ability" (Bill Potts) copies whichever was put on the
    // stack, and so is the trigger's object said as such (Unbound Flourishing).
    let antecedent = k == Kind::Text(Hint::Antecedent);
    if antecedent || k == Kind::Text(Hint::Triggering) {
        let frames = &ld.c.frames;
        #[derive(Clone, Copy, PartialEq)]
        enum OrAt {
            Frame(usize),
            Trigger(usize),
        }
        let or = match cands.first() {
            Some(Target::Intro(l, i)) if *l == li => {
                let x = get((*l, *i));
                x.frames
                    .iter()
                    .rev()
                    .copied()
                    .find(|&f| frames[f].verb == "Or")
                    .filter(|f| antecedent && !e.frames.contains(f))
                    .map(OrAt::Frame)
                    .or_else(|| {
                        let (n, _) = x.trigger_option?;
                        (e.trigger_option.map(|t| t.0) != Some(n)).then_some(OrAt::Trigger(n))
                    })
            }
            _ => None,
        };
        if let Some(or) = or {
            let option = |x: &Ev| match or {
                OrAt::Frame(or) => {
                    let at = x.frames.iter().position(|&f| f == or)?;
                    x.frames.get(at + 1).copied()
                }
                OrAt::Trigger(n) => x.trigger_option.filter(|t| t.0 == n).map(|t| t.1),
            };
            let mut seen = Vec::new();
            let mut set = Vec::new();
            for t in &cands {
                if let Target::Intro(l, i) = t {
                    if *l != li {
                        continue;
                    }
                    if let Some(o) = option(get((*l, *i))) {
                        if !seen.contains(&o) {
                            seen.push(o);
                            set.push(t.clone());
                        }
                    }
                }
            }
            // "Exile ~ or up to one target creature. Return that card …"
            // (Kaya, Ghost Assassin): this card said in another option is
            // that option's object ([exile-self-or-target]).
            let could_be_me = !matches!(
                r.filter.kind,
                Some(
                    Noun::Token
                        | Noun::Player
                        | Noun::Opponent
                        | Noun::Counter(_)
                        | Noun::ManaSymbol
                        | Noun::Ability
                )
            );
            // Only an effect's `Or`: Scrap Trawler's trigger "dies or another
            // artifact … is put into a graveyard" would compare "lesser mana
            // value" with either, which lint `plural-bound-property` reads as
            // a set of two until it learns a pair of alternatives.
            if set.len() == 1 && could_be_me && matches!(or, OrAt::Frame(_)) {
                let mine = mentions.iter().find(|((l, i), t)| {
                    *t == Target::SelfCard
                        && *l == li
                        && option(get((*l, *i))).is_some_and(|o| !seen.contains(&o))
                });
                if mine.is_some() {
                    set.insert(0, Target::SelfCard);
                }
            }
            if set.len() >= 2 {
                cands.retain(|t| !set.contains(t));
                cands.insert(0, Target::Set(set));
                note = "whichever option was taken".into();
            }
        }
    }
    // "Search your library for up to two basic Forest cards. If you control
    // a Nissa planeswalker, instead search your library for up to three land
    // cards. Reveal those cards" (Nissa's Triumph): an effect "instead"
    // replaces never happens (CR 614.6), so a reference from after the
    // `Instead` is whichever of the two was done: what the replacement's
    // verb found and what the same verb found before it
    // ([instead-either-object]). "Put two of them into your hand" after
    // "look at the top eight cards … instead" (Farsight Ritual) picks
    // from whichever look was done the same way.
    if antecedent || k == Kind::Text(Hint::Pool) {
        let frames = &ld.c.frames;
        let first = match cands.first() {
            Some(t @ Target::Intro(l, i)) if *l == li => Some((t.clone(), get((*l, *i)))),
            _ => None,
        };
        let instead = first.as_ref().and_then(|(_, x)| {
            x.frames
                .iter()
                .rev()
                .copied()
                .find(|&f| frames[f].verb == "Instead")
                .filter(|f| !e.frames.contains(f))
        });
        // Aang's Journey's "instead search … for a basic land card and a
        // Shrine card" finds two objects: the set is the replaced find and
        // every object the replacement's same verb found.
        let inside: Vec<Target> = instead
            .map(|f| {
                cands
                    .iter()
                    .filter(|c| matches!(c, Target::Intro(l, i) if *l == li && {
                        let y = get((*l, *i));
                        y.frames.contains(&f) && first.as_ref().is_some_and(|(_, x)| y.verb == x.verb)
                    }))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let lone = !inside.is_empty();
        // A target "instead" chooses (Expel the Unworthy) is left: lint
        // `plural-bound-property` can't yet tell a pair of alternatives
        // from a set of two.
        let found = first
            .as_ref()
            .is_some_and(|(_, x)| !x.obj.as_ref().is_some_and(targeted));
        if let (Some((t, x)), Some(f), true, true) = (first, instead, lone, found) {
            let replaced = cands.iter().skip(1).find(|c| {
                matches!(c, Target::Intro(l, i) if *l == li && {
                    let y = get((*l, *i));
                    !y.frames.contains(&f) && y.verb == x.verb
                })
            });
            if let Some(y) = replaced.cloned() {
                cands.retain(|c| *c != t && *c != y && !inside.contains(c));
                let mut set = vec![y, t.clone()];
                set.extend(inside.into_iter().filter(|c| *c != t));
                cands.insert(0, Target::Set(set));
                note = "whichever of the replaced effect and its replacement was done".into();
            }
        }
    }
    // "Create a token that's a copy of target token you control. If that
    // token is a Squirrel, instead create two tokens that are copies of it"
    // (Hazel of the Rootbloom), "Put one of those cards into your hand ….
    // Put each of those cards into your hand instead" (Accumulate Wisdom):
    // the effect "instead" replaces never happens (CR 614.6), so what it
    // would have made or chosen is never there to be named inside the
    // `Instead`; the reference is to what it acted on. A target was chosen
    // at cast (CR 601.2c), before anything was replaced, and stays
    // ([instead-never-made]). Not a choice made again by another player
    // ("you choose the permanents for each player instead", Mythos of
    // Snapdax): that names what the replaced choice would have chosen.
    if let Some(f) = e
        .frames
        .iter()
        .rev()
        .copied()
        .find(|&f| ld.c.frames[f].verb == "Instead")
        .filter(|_| !e.verb.starts_with("Choose"))
    {
        let verbs: Vec<&str> =
            ld.c.evs
                .iter()
                .filter(|x| x.frames.contains(&f))
                .map(|x| x.verb.as_str())
                .collect();
        let never = |t: &Target| {
            matches!(t, Target::Intro(l, i) if *l == li && {
                let x = get((*l, *i));
                !x.frames.contains(&f)
                    && verbs.contains(&x.verb.as_str())
                    && (x.role == Role::Made
                        || x.obj.as_ref().is_some_and(|o| {
                            !targeted(o)
                                && matches!(o.quant, Quant::One | Quant::N(_) | Quant::UpTo(_) | Quant::AnyNumber)
                        }))
            })
        };
        if cands.iter().any(never) && cands.iter().any(|t| !never(t)) {
            cands.retain(|t| !never(t));
            note = "not what the replaced effect would have made or chosen".into();
        }
    }
    // "For each of those creatures, its controller reveals cards … until
    // they reveal a creature card, puts that card onto the battlefield,
    // then shuffles the rest" (Divergent Transformations): a card in a
    // library has no controller (CR 108.4), so "its controller" is not
    // that card's.
    if cands.len() > 1 && e.controller_of {
        let keep =
            |t: &Target| !matches!(t, Target::Intro(l, i) if card_off_battlefield(get((*l, *i))));
        if cands.iter().any(keep) && !cands.iter().all(keep) {
            cands.retain(keep);
            note = "a controller's object, not a card off the battlefield".into();
        }
    }
    // "… target artifact a player controls and target artifact card in that
    // player's graveyard. … sacrifices the artifact and returns the
    // artifact card" (Goblin Welder): said as a card, the card.
    if cands.len() > 1 && r.filter.kind == Some(Noun::Card) && marked_how(&r.filter).is_none() {
        let card =
            |t: &Target| matches!(t, Target::Intro(l, i) if card_off_battlefield(get((*l, *i))));
        // Only chosen so far: "exile target creature. … return that card"
        // is the creature, now a card in exile.
        let permanent_target = |t: &Target| match t {
            Target::Intro(l, i) => {
                let x = get((*l, *i));
                x.verb.starts_with("Choose")
                    && x.obj.as_ref().is_some_and(|o| {
                        targeted(o) && o.filter.kind.is_none() && names_permanent(o)
                    })
            }
            _ => false,
        };
        if cands.iter().any(card) && cands.iter().any(permanent_target) {
            cands.retain(|t| !permanent_target(t));
            note = "a card, not a permanent".into();
        }
        // "Exile target instant or sorcery card from your graveyard.
        // Creatures you control get +X/+0 …, where X is that card's mana
        // value" (Surge to Victory): permanents a clause only changes stay
        // permanents, never "that card".
        let staying = |t: &Target| match t {
            Target::Intro(l, i) => {
                let x = get((*l, *i));
                matches!(
                    x.verb.as_str(),
                    "Modify" | "Becomes" | "GainKeywords" | "Restrict" | "Restrict>Blocks"
                ) && x
                    .obj
                    .as_ref()
                    .is_some_and(|o| o.filter.kind.is_none() && names_permanent(o))
            }
            _ => false,
        };
        if cands.iter().any(card) && cands.iter().any(staying) {
            cands.retain(|t| !staying(t));
            note = "a card, not permanents that stay".into();
        }
    }
    // "If it's a creature, it becomes a copy of this creature. If it's a
    // land, it becomes an Island" (The Flood of Mars): leading conditions
    // said one after another, each testing a bare "it", ask the same
    // question of one object, so the later "it" is what the earlier one
    // picked, not the card the first branch's effects named since
    // ([parallel-ifs]).
    if cands.len() > 1 && k == Kind::Text(Hint::Antecedent) && r.filter == Filter::default() {
        if let Some(prev) = parallel_if_subject(ld, li, e, mentions) {
            if cands.contains(&prev) {
                cands.retain(|t| *t == prev);
                note = "what the condition said before it asked about".into();
            }
        }
    }
    // "Whenever a Cleric creature you control becomes the target of a spell
    // or ability, it gets +0/+2" (Daru Spiritualist): the trigger's subject
    // beats the spell or ability that targeted it ([targeted-subject-it]);
    // only "that spell" names the spell.
    if k == Kind::Text(Hint::Triggering) && r.filter.kind.is_none() && r.filter.alts.is_empty() {
        let targeting = |t: &Target| {
            matches!(t, Target::Intro(l, i) if {
                let x = get((*l, *i));
                x.in_trigger
                    && x.obj.as_ref().is_some_and(|o| {
                        matches!(o.filter.kind, Some(Noun::Spell | Noun::SpellOrAbility | Noun::Ability))
                    })
            })
        };
        let at = |t: &Target| match t {
            Target::Intro(l, i) => all_intros.iter().position(|x| *x == (*l, *i)),
            _ => None,
        };
        let subject = |t: &Target| matches!(t, Target::Intro(l, i) if get((*l, *i)).in_trigger);
        let first_targeting = cands.iter().filter(|t| targeting(t)).filter_map(at).min();
        let subject_before = cands
            .iter()
            .filter(|t| subject(t) && !targeting(t))
            .filter_map(at)
            .min();
        if matches!((subject_before, first_targeting), (Some(s), Some(t)) if s < t) {
            cands.retain(|t| !targeting(t));
            note = "the trigger's targeted subject, not what targeted it".into();
        }
    }
    // "Whenever you cast a spell that targets this creature, put a +1/+1
    // counter on it" (Fabled Hero): the verb decides, not the order.
    // Counters, a size or a tap only ever land on a permanent, so "it" is
    // the creature the spell targets; "copy it" and "counter it" stay the
    // spell ([targeted-subject-it]).
    if matches!(k, Kind::Text(Hint::Triggering | Hint::Antecedent))
        && r.filter == Filter::default()
        && matches!(e.verb.as_str(), "PutCounters" | "Modify" | "Tap" | "Untap")
        && cands.contains(&Target::SelfCard)
    {
        let spell_targeting_this = |t: &Target| {
            matches!(t, Target::Intro(l, i) if {
                let x = get((*l, *i));
                x.in_trigger
                    && x.obj.as_ref().is_some_and(|o| {
                        matches!(o.filter.kind, Some(Noun::Spell | Noun::SpellOrAbility | Noun::Ability))
                            && o.filter.posts.iter().any(|p| matches!(p, Post::Targets(x) if x.quant == Quant::SelfRef))
                    })
            })
        };
        if cands
            .iter()
            .all(|t| *t == Target::SelfCard || spell_targeting_this(t))
        {
            cands = vec![Target::SelfCard];
            note = "what the spell targets: counters never go on a spell".into();
        }
    }
    // "Copy target instant or sorcery spell, then return it to its owner's
    // hand" (Narset's Reversal): a copy of a spell that leaves the stack
    // ceases to exist (CR 707.10a), so a bare "it" that a move takes out
    // of the stack is the spell copied, never the copy ([move-not-copy]).
    if k == Kind::Text(Hint::Antecedent)
        && r.filter == Filter::default()
        && e.verb.starts_with("Move>")
    {
        let copy = |t: &Target| {
            matches!(t, Target::Intro(l, i) if {
                let x = get((*l, *i));
                x.role == Role::Made && x.verb == "Copy"
            })
        };
        if cands.iter().any(copy) && cands.iter().any(|t| !copy(t)) {
            cands.retain(|t| !copy(t));
            note = "the spell copied: a copy off the stack ceases to exist".into();
        }
    }
    // Nor a card off the battlefield, when what "other" is said of is no
    // card: Dark Dabbling's "also regenerate each other creature you
    // control" is other than line 0's target, not the card it drew.
    if not_self {
        let of_cards = e.anc.last().is_some_and(|&p| {
            ld.c.evs[p]
                .obj
                .as_ref()
                .is_some_and(|o| matches!(o.filter.kind, Some(Noun::Card | Noun::PermanentCard)))
        });
        let off = |t: &Target| match t {
            Target::Intro(l, i) | Target::Linked(l, i) => card_off_battlefield(get((*l, *i))),
            _ => false,
        };
        if !of_cards && cands.iter().any(|t| !off(t)) {
            cands.retain(|t| !off(t));
        }
    }
    let class = match cands.len() {
        0 => Class::None,
        1 => Class::Determined,
        _ => Class::Ambiguous,
    };
    // The nearest that fits: an introducer at its index, the card at its
    // last mention, a chained object at the reference that named it.
    let pick = match class {
        Class::None => None,
        Class::Determined => Some(cands[0].clone()),
        Class::Ambiguous => {
            let rec = |t: &Target| -> f64 {
                let chained = earlier
                    .iter()
                    .filter(|(_, ts, w)| ts.contains(t) && chain_agrees(k, r, w))
                    .map(|(p, _, _)| *p)
                    .fold(f64::MIN, f64::max);
                // Another line's object, said again here, as it always did:
                // ahead of the card at the same place (Oblivion Ring's "its
                // owner" after "the exiled card").
                let chained = if matches!(t, Target::Linked(..)) {
                    chained + 1e-3
                } else {
                    chained
                };
                let own = match t {
                    Target::Intro(l, i) => all_intros
                        .iter()
                        .position(|x| *x == (*l, *i))
                        .map_or(f64::MIN, |p| p as f64),
                    Target::SelfCard => self_at.unwrap_or(f64::MIN),
                    _ => -1e9,
                };
                own.max(chained)
            };
            cands
                .iter()
                .max_by(|a, b| rec(a).total_cmp(&rec(b)))
                .cloned()
        }
    };
    (pick, class, cands, note)
}

impl Analysis {
    /// A plain account of what `t` is, for a reader of a tree.
    pub fn describe(&self, t: &Target) -> String {
        let one = |l: usize, i: usize| -> String {
            let e = &self.lines[l].c.evs[i];
            let s = match (&e.obj, e.role == Role::Made) {
                (_, true) => match e.verb.as_str() {
                    TOKEN => "the token(s) created".to_string(),
                    "Exile" => "the card hideaway exiled".to_string(),
                    "RevealTop" => "the cards revealed".to_string(),
                    "LookAtTop" => "the cards looked at".to_string(),
                    "Mill" => "the cards milled".to_string(),
                    "Draw" => "the cards drawn".to_string(),
                    "Copy" => "the copy".to_string(),
                    "ExileZone" => "the cards exiled".to_string(),
                    "DiscardHand" => "the cards discarded".to_string(),
                    "RevealHand" => "the cards revealed".to_string(),
                    "Choose" => "the ones chosen".to_string(),
                    v if v.starts_with("UntilFound") => "the cards revealed".to_string(),
                    v => format!("the card of {}", v.trim_start_matches("Action>")),
                },
                (Some(o), _) => crate::unparse::objects_text(o),
                _ => "?".into(),
            };
            if e.in_trigger {
                format!("{s} [trigger]")
            } else {
                s
            }
        };
        match t {
            Target::Intro(l, i) => one(*l, *i),
            Target::SelfCard => "this card".into(),
            Target::Linked(l, i) => format!("line {l}: {}", one(*l, *i)),
            Target::Enclosing(_) => "the set it sits in".into(),
            Target::Set(v) => v
                .iter()
                .map(|t| self.describe(t))
                .collect::<Vec<_>>()
                .join(" + "),
        }
    }

    /// The reference an entry of `resolved` is, as its filter says it.
    pub fn reference_text(&self, r: &Resolved) -> String {
        self.lines[r.line].c.evs[r.ev]
            .obj
            .as_ref()
            .map(crate::unparse::objects_text)
            .unwrap_or_default()
    }

    /// The verb the reference is said with ("@granted" inside a quoted
    /// ability).
    pub fn verb(&self, r: &Resolved) -> &str {
        &self.lines[r.line].c.evs[r.ev].verb
    }

    /// The objects (by walk order) of line `line` that point at what its
    /// trigger's event names: "it" in "Whenever you cast a spell, if it's
    /// tapped".
    pub fn pointing_at_trigger(&self, line: usize) -> BTreeSet<usize> {
        self.resolved
            .iter()
            .filter(|r| r.line == line && r.kind == Kind::BackRef)
            .filter_map(|r| match r.pick {
                Some(Target::Intro(l, i)) if self.lines[l].c.evs[i].in_trigger => {
                    self.lines[r.line].c.evs[r.ev].decl
                }
                _ => None,
            })
            .collect()
    }

    /// The reference's filter kind.
    pub fn kind(&self, r: &Resolved) -> Option<Noun> {
        self.lines[r.line].c.evs[r.ev]
            .obj
            .as_ref()
            .and_then(|o| o.filter.kind.clone())
    }
}

// ---------------------------------------------------------------- rewriting

/// What one line's tree becomes once its references are pointers.
#[derive(Default, Debug)]
pub struct LinePlan {
    /// Object (in walk order) to its new quant.
    quants: std::collections::BTreeMap<usize, Quant>,
}

/// A reference's new quant, from what it resolved to.
fn new_quant(r: &Resolved, o: &Objects) -> Option<Quant> {
    let Kind::Text(h) = r.kind else {
        return None;
    };
    // "the exiled cards used to craft it" with nothing before it: every
    // card CR 702.167c says that of, which the face that crafted it (the
    // other one) exiled. A set by what was done to it, not a pointer.
    if r.pick.is_none()
        && o.filter
            .posts
            .iter()
            .any(|p| matches!(p, Post::UsedToCraft(x) if x.quant == Quant::SelfRef))
    {
        return Some(Quant::All);
    }
    // "shuffle the cards from your hand into your library" (Whirlpool
    // Rider), "puts the cards in their hand on the bottom of their library"
    // (Teferi's Puzzle Box) with no cards before them: every card in that
    // hand, a set by where it is, not a pointer ([cards-in-hand]).
    if r.pick.is_none()
        && h == Hint::Antecedent
        && o.filter.kind == Some(Noun::Card)
        && o.filter.alts.is_empty()
        && matches!(&o.filter.posts[..], [Post::In(Zone::Hand(_))])
    {
        return Some(Quant::All);
    }
    if matches!(r.pick, Some(Target::Enclosing(_))) {
        return Some(Quant::Itself);
    }
    Some(match (h, r.pointer.as_deref()) {
        (Hint::Rest, Some([Pointer::Back(b)])) => Quant::Rest { of: *b },
        (Hint::Antecedent, Some([Pointer::Back(b)])) if r.as_rest => Quant::Rest { of: *b },
        (Hint::Rest, Some(ps @ [Pointer::Back(_), Pointer::Back(_)])) => {
            Quant::RestOfEither(ps.to_vec())
        }
        (Hint::Rest, _) | (_, None | Some([])) => Quant::Unresolved(h),
        (_, Some([Pointer::Back(b)])) => Quant::BackRef { back: *b },
        (_, Some([Pointer::ThisCard])) => Quant::SelfRef,
        (_, Some([Pointer::Linked { line, nth }])) => Quant::LinkedBackRef {
            line: *line,
            nth: *nth,
        },
        (_, Some(v)) => Quant::BackRefs(v.to_vec()),
    })
}

impl Analysis {
    /// Each line's rewrite, in the order of the lines given.
    pub fn plan(&self) -> Vec<LinePlan> {
        let mut plans: Vec<LinePlan> = (0..self.lines.len()).map(|_| LinePlan::default()).collect();
        for r in &self.resolved {
            let e = &self.lines[r.line].c.evs[r.ev];
            let Some(o) = &e.obj else {
                continue;
            };
            let (Some(decl), Some(q)) = (e.decl, new_quant(r, o)) else {
                continue;
            };
            plans[r.line].quants.insert(decl, q);
        }
        plans
    }

    /// Every pointer that does not land where it says, and every
    /// reference with nothing to point at, as text: what `tests/backref.rs`
    /// checks.
    pub fn problems(&self) -> Vec<(Kind, String)> {
        self.resolved
            .iter()
            .filter(|r| {
                r.kind != Kind::Itself
                    && (r.class == Class::None
                        || matches!(
                            r.kind,
                            Kind::BackRef | Kind::Rest | Kind::LinkedBackRef | Kind::BackRefs
                        ) && !r.note.is_empty())
            })
            .map(|r| {
                (
                    r.kind,
                    format!("line {}: {} ({})", r.line, self.reference_text(r), r.note),
                )
            })
            .collect()
    }
}

impl LinePlan {
    pub fn apply(&self, a: &mut Ability) {
        struct Quants<'a>(usize, &'a LinePlan);
        impl Visitor for Quants<'_> {
            fn enter(&mut self, o: &mut Objects) -> bool {
                if let Some(q) = self.1.quants.get(&self.0) {
                    let pointer = !matches!(q, Quant::Unresolved(_));
                    o.quant = q.clone();
                    // This card is said by no noun ([marked-self]): "the
                    // exiled card" keeps only how the ability exiled it.
                    if *q == Quant::SelfRef {
                        o.filter.kind = None;
                    }
                    // A link post said which ability to look in; the
                    // pointer says that now, and the word is "exiled".
                    if pointer {
                        // Each link post held one object, `SelfRef`, which
                        // the walk no longer meets: count it as met.
                        let before = o.filter.posts.len();
                        o.filter.posts.retain(
                            |p| !matches!(p, Post::CreatedWith(x) if x.quant == Quant::SelfRef),
                        );
                        self.0 += before - o.filter.posts.len();
                        for p in &mut o.filter.posts {
                            if matches!(p, Post::ExiledWith(x) if x.quant == Quant::SelfRef) {
                                *p = Post::Marked(Marked::Exiled);
                                self.0 += 1;
                            }
                        }
                    }
                }
                self.0 += 1;
                true
            }
            fn ability(&mut self, _: &mut Ability) -> bool {
                true
            }
        }
        a.walk(&mut Quants(0, self));
    }
}

/// Makes every reference of a face's lines a pointer where an introducer
/// fits ([backref]): the parser's last step, in `read_face`. A second round
/// reads the pointers the first wrote, so "its owner" after "the exiled
/// card" of a linked ability points where that card does.
pub fn resolve(lines: &mut [crate::Line], type_line: &str) {
    rounds(lines, type_line, false);
    if lines.iter().any(|l| l.said.is_some()) {
        rounds(lines, type_line, true);
    }
}

/// Resolves the parsed trees, or (`said`) the trees as the lines' own
/// words say them, beside the others' parsed trees.
fn rounds(lines: &mut [crate::Line], type_line: &str, said: bool) {
    for _ in 0..2 {
        let plans = {
            let abs: Vec<(Option<&Ability>, bool)> = lines
                .iter()
                .map(|l| {
                    let parsed = l.parsed.as_ref().ok();
                    let a = if said {
                        l.said.as_ref().or(parsed)
                    } else {
                        parsed
                    };
                    (a, l.continues)
                })
                .collect();
            analyse(&abs, type_line).plan()
        };
        let mut left = false;
        for (l, p) in lines.iter_mut().zip(&plans) {
            let a = if said {
                l.said.as_mut()
            } else {
                l.parsed.as_mut().ok()
            };
            if let Some(a) = a {
                p.apply(a);
                left |= unresolved(a);
            }
        }
        if !left {
            return;
        }
    }
}

fn unresolved(a: &Ability) -> bool {
    struct Any(bool);
    impl Visitor for Any {
        fn enter(&mut self, o: &mut Objects) -> bool {
            self.0 |= matches!(o.quant, Quant::Unresolved(_));
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
    }
    let mut any = Any(false);
    a.clone().walk(&mut any);
    any.0
}

/// Each line's pointers in walk order (which is `Debug` order), with what
/// each points at in words: what `golden` writes beside them.
pub fn notes(lines: &[crate::Line], type_line: &str) -> Vec<Vec<String>> {
    let abs: Vec<(Option<&Ability>, bool)> = lines
        .iter()
        .map(|l| (l.parsed.as_ref().ok(), l.continues))
        .collect();
    let an = analyse(&abs, type_line);
    let mut by: Vec<Vec<(usize, String)>> = vec![Vec::new(); lines.len()];
    for r in &an.resolved {
        if !matches!(
            r.kind,
            Kind::BackRef | Kind::LinkedBackRef | Kind::BackRefs | Kind::Rest
        ) {
            continue;
        }
        let (Some(decl), Some(t)) = (an.lines[r.line].c.evs[r.ev].decl, &r.pick) else {
            continue;
        };
        by[r.line].push((decl, an.describe(t)));
    }
    by.into_iter()
        .map(|mut v| {
            v.sort_by_key(|x| x.0);
            v.into_iter().map(|x| x.1).collect()
        })
        .collect()
}

/// `dbg`, a tree's `Debug`, with `/* … */` after each pointer saying what
/// it points at. Unchanged where the pointers and notes do not pair up.
pub fn annotate(dbg: &str, notes: &[String]) -> String {
    const PATS: [&str; 4] = [
        "BackRefs([",
        "LinkedBackRef { ",
        "BackRef { back: ",
        "Rest { back: ",
    ];
    let mut out = String::new();
    let mut rest = dbg;
    let mut k = 0;
    while let Some((i, p)) = PATS
        .iter()
        .filter_map(|p| rest.find(p).map(|i| (i, *p)))
        .min_by_key(|x| x.0)
    {
        let close = if p == "BackRefs([" { "])" } else { "}" };
        let Some(j) = rest[i..].find(close).map(|j| i + j + close.len()) else {
            break;
        };
        out.push_str(&rest[..j]);
        let Some(n) = notes.get(k) else {
            return dbg.to_string();
        };
        out.push_str(" /* ");
        out.push_str(&n.replace("*/", "* /"));
        out.push_str(" */");
        k += 1;
        rest = &rest[j..];
    }
    if k != notes.len() {
        return dbg.to_string();
    }
    out.push_str(rest);
    out
}

/// What an introducer is, for `binders`.
#[derive(Clone, Copy, Debug)]
pub struct IntroInfo {
    /// The object in walk order; `None` for objects an effect made.
    pub decl: Option<usize>,
    /// The ability (no wrapper) it is said in, by walk order.
    pub scope_root: usize,
    /// The effect of that ability's own list it is said in.
    pub top_effect: Option<usize>,
    /// Fixed as the ability is put on the stack: a target (CR 601.2c).
    pub cast_time: bool,
    /// A `ForEach`'s loop object.
    pub each_of_loop: bool,
    /// A target said in a pass of a loop over players, whose words say
    /// that pass's player: "For each opponent, gain control of up to one
    /// target creature that player controls" (Mass Mutiny) is a target per
    /// opponent, chosen as the spell is cast (CR 601.2c), but bound in the
    /// pass like what the pass finds ([pass-target]).
    pub pass_target: bool,
}

impl Analysis {
    pub fn intro_info(&self, line: usize, ev: usize) -> IntroInfo {
        let e = &self.lines[line].c.evs[ev];
        IntroInfo {
            decl: e.decl,
            scope_root: e.scope_root,
            top_effect: e.top_effect,
            // A reflexive trigger's targets are chosen as it is put on the
            // stack (CR 603.12), not as the ability is: they are bound in
            // that trigger ([when-you-do-binds]).
            // A delayed trigger's body is the same: "Whenever you attack this
            // turn, target creature you control gets +1/+1" (Roads Go Ever,
            // Ever On) targets as each trigger is put on the stack (CR
            // 603.7a, 603.3d).
            cast_time: e.obj.as_ref().is_some_and(targeted)
                && self.trigger_body(line, ev).is_none(),
            each_of_loop: e.each_of_loop,
            pass_target: self.pass_target(line, ev),
        }
    }

    /// The position in the event's frames of the innermost reflexive
    /// trigger, or delayed trigger whose body (not its event) says it: a
    /// trigger that is put on the stack, and chooses its own targets then,
    /// after the ability that made it (CR 603.3d, 603.7a, 603.12). A
    /// delayed trigger's event is said directly in its frame ("When
    /// target creature dies this turn", Graceful Reprieve: chosen as the
    /// spell is cast), its body in the effect frames under it.
    fn trigger_body(&self, line: usize, ev: usize) -> Option<usize> {
        let c = &self.lines[line].c;
        let fs = &c.evs[ev].frames;
        fs.iter().enumerate().rev().find_map(|(i, &f)| {
            let fr = &c.frames[f];
            let delayed_body = crate::binders::DELAYED[..3].contains(&fr.verb.as_str())
                && fs[i + 1..].iter().any(|&g| c.frames[g].kind == Fk::Effect);
            (fr.kind == Fk::Effect && (REFLEXIVE.contains(&fr.verb.as_str()) || delayed_body))
                .then_some(i)
        })
    }

    /// See `IntroInfo::pass_target`.
    fn pass_target(&self, line: usize, ev: usize) -> bool {
        let c = &self.lines[line].c;
        let e = &c.evs[ev];
        if e.each_of_loop
            || !e
                .obj
                .as_ref()
                .is_some_and(|o| targeted(o) && says_that_player(o))
        {
            return false;
        }
        // The loop it is said in, innermost: one over players.
        e.frames.iter().rev().any(|&f| {
            c.frames[f].kind == Fk::Effect
                && c.frames[f].verb == "ForEach"
                && c.evs.iter().any(|l| {
                    l.each_of_loop
                        && l.frames.last() == Some(&f)
                        && l.obj.as_ref().is_some_and(|o| {
                            matches!(o.filter.kind, Some(Noun::Player | Noun::Opponent))
                        })
                })
        })
    }

    /// The targets of `line` said in the body of a trailing "for each" or
    /// a `Repeat`: "Target creature gets +1/+1 until end of turn for each
    /// creature you control" (Might of the Masses), "Copy target instant or
    /// sorcery spell twice" (Echo Mage). The loop says its body once per
    /// pass, but the target is chosen once, as the ability is put on the
    /// stack (CR 601.2c), so `binders` fixes it in the `Let` whether or
    /// not anything refers back to it ([loop-target]). Not a pass's own
    /// target ([pass-target]), nor a leading "For each X, … target" that
    /// says a target per X (Quarantine Field). Under a reflexive or
    /// delayed trigger the loop must be inside that trigger's body, and
    /// the target is chosen once per trigger and bound in it (Roads Go
    /// Ever, Ever On; Eastfarthing Farmer): a loop around the trigger
    /// makes a trigger, and its target, per pass.
    pub fn loop_targets(&self, line: usize) -> Vec<usize> {
        let c = &self.lines[line].c;
        (0..c.evs.len())
            .filter(|&ev| {
                let e = &c.evs[ev];
                let info = self.intro_info(line, ev);
                let after = self.trigger_body(line, ev).map_or(0, |i| i + 1);
                e.role == Role::Intro
                    && e.obj.as_ref().is_some_and(targeted)
                    && !info.pass_target
                    && !e.each_of_loop
                    && e.frames[after..].iter().any(|&f| {
                        let fr = &c.frames[f];
                        fr.kind == Fk::Effect
                            && (fr.verb == "Repeat"
                                || (fr.verb == "ForEach" && matches!(fr.trail, Trail::EachLast)))
                    })
            })
            .collect()
    }

    /// Whether the event `ev` of `line` is said inside the loop whose
    /// object is `each` (an event of the same line).
    pub fn inside_loop(&self, line: usize, ev: usize, each: usize) -> bool {
        let evs = &self.lines[line].c.evs;
        evs[each]
            .frames
            .last()
            .is_some_and(|f| evs[ev].frames.contains(f))
    }

    /// Whether the loop whose object is `each` is a delayed trigger or a
    /// one-shot replacement binding its event's object, not a `ForEach`.
    pub fn event_loop(&self, line: usize, each: usize) -> bool {
        let c = &self.lines[line].c;
        c.evs[each]
            .frames
            .last()
            .is_some_and(|&f| crate::binders::DELAYED.contains(&c.frames[f].verb.as_str()))
    }

    /// Whether the event `ev` of `line` is said inside the object `obj`.
    pub fn within(&self, line: usize, ev: usize, obj: usize) -> bool {
        self.lines[line].c.evs[ev].anc.contains(&obj)
    }

    /// An event's object in walk order.
    pub fn decl_of(&self, line: usize, ev: usize) -> Option<usize> {
        self.lines[line].c.evs[ev].decl
    }

    /// A reference's object in walk order.
    pub fn decl(&self, r: &Resolved) -> Option<usize> {
        self.lines[r.line].c.evs[r.ev].decl
    }

    /// The verb each object of `line` is said with, by walk order.
    pub fn verbs(&self, line: usize) -> BTreeMap<usize, String> {
        self.lines[line]
            .c
            .evs
            .iter()
            .filter_map(|e| e.decl.map(|d| (d, e.verb.clone())))
            .collect()
    }

    /// The references of `line` in reading order, by walk order.
    pub fn reading_order(&self, line: usize) -> Vec<usize> {
        self.lines[line]
            .scopes
            .iter()
            .flatten()
            .filter_map(|&e| {
                let ev = &self.lines[line].c.evs[e];
                matches!(ev.role, Role::Ref(_)).then_some(ev.decl).flatten()
            })
            .collect()
    }
}

/// Whether a reference said with `r`'s words can mean the object `b`
/// describes, by kind and type alone.
pub fn fits(r: &Objects, b: &Objects) -> bool {
    let mut r = r.clone();
    // What was done to it, and by whom ("the creature you sacrificed this
    // way", Danse Macabre), is the verb's, which this check has none of.
    r.filter
        .posts
        .retain(|p| !matches!(p, Post::Marked(_) | Post::MarkedBy { .. }));
    let e = Ev {
        decl: None,
        role: Role::Intro,
        obj: Some(b.clone()),
        token: None,
        verb: String::new(),
        in_trigger: false,
        frames: Vec::new(),
        anc: Vec::new(),
        effect_frame: None,
        scope_root: 0,
        top_effect: None,
        each_of_loop: false,
        subject: false,
        controller_of: false,
        repeated: false,
        recipient: false,
        attached: false,
        attack: None,
        trigger_option: None,
        many: false,
        modes: Vec::new(),
    };
    // "cast target nonland permanent card …, and mana … to cast that
    // spell": a card cast is the spell, and so is a permanent exiled and
    // cast from exile (Abstruse Appropriation).
    let card_cast = r.filter.kind == Some(Noun::Spell)
        && matches!(
            b.filter.kind,
            Some(Noun::Card | Noun::PermanentCard | Noun::Permanent) | None
        );
    // An `Introduced` site is the binder said where it comes to exist, with
    // its words moved into the binder: it is the binder, whatever it is
    // (the counters a counters-put event binds, which no bare word fits).
    let own_site = matches!(r.quant, Quant::Introduced(_));
    b.quant == Quant::Made || card_cast || own_site || compat(&r, &e)
}

/// One ability's events in reading order, with no resolving: what
/// `binders` reads the order and verbs of mentions from.
fn read_alone(a: &Ability) -> (Collect, Vec<usize>) {
    let mut c = Collect::new();
    a.clone().walk(&mut c);
    let mut top = Vec::new();
    let mut nested = Vec::new();
    flatten(&c, 0, &mut top, &mut nested);
    top.extend(nested.into_iter().flatten());
    (c, top)
}

/// The references of one ability in reading order, by walk order.
pub fn reading_order_of(a: &Ability) -> Vec<usize> {
    let (c, order) = read_alone(a);
    order
        .into_iter()
        .filter_map(|e| {
            let ev = &c.evs[e];
            matches!(ev.role, Role::Ref(_)).then_some(ev.decl).flatten()
        })
        .collect()
}

/// The verb each object of one ability is said with, by walk order.
pub fn verbs_of(a: &Ability) -> BTreeMap<usize, String> {
    let (c, _) = read_alone(a);
    c.evs
        .iter()
        .filter_map(|e| e.decl.map(|d| (d, e.verb.clone())))
        .collect()
}
