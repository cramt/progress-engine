//! Checks a tree can fail without a reader: a reference back with nothing
//! to refer to, a comparison of a thing with itself, a filter no object can
//! pass, an X nothing defines. Each is a complete parse that the round trip
//! cannot catch, because its words all come back, under the wrong node.
//! `insight lint` runs them over the corpus; `tests/lint.rs` holds the
//! pinned trees to none and the rest to a ratchet.

use std::fmt;

use crate::ast::*;
use crate::golden::Entry;
use crate::walk::{Visitor, Walk};

pub mod pass;
pub mod per_pass;
pub mod plural;
pub mod restates;
pub mod sorts;
pub mod where_x;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// "it", "that creature" that no object said before it fits, so it
    /// points at nothing: `Quant::Unresolved` of an object ([backref]).
    UnresolvedReference,
    /// "that player" with no player said before it in the ability.
    DanglingThatPlayer,
    /// Both sides of a comparison are the same expression, or an object a
    /// filter tests related to itself: "a card that shares a card type
    /// with the cycled card" read `SharesType { with: Itself }`, "cards with
    /// the same name as the exiled card" read `SameNameAs(Itself)`, which
    /// every object passes ([each-itself]: `Itself` in a filter is the
    /// object tested).
    SelfComparison,
    /// A spell in a zone other than the stack: a spell is a card on the
    /// stack (CR 112.1), so where it was is `CastFrom`.
    SpellInZone,
    /// A spell or card that is tapped, attacking, enchanted or equipped:
    /// only permanents have those states (CR 110.5, 506.4, 303.4, 301.5).
    PermanentStateOffBattlefield,
    /// A permanent's state tested of a triggering spell.
    StateOfTriggeringSpell,
    /// An equipped Equipment: an Equipment can't equip an Equipment
    /// (CR 301.5c).
    EquippedEquipment,
    /// "other" with no kind of object after it.
    BareOther,
    /// An X no cost, "where X is" or triggering spell defines (CR 107.3).
    UnboundX,
    /// A fight between one object and itself (CR 701.14b).
    FightOneObject,
    /// A type-setting effect whose types are no card type: "is a black
    /// Dragon" sets the color and subtype only (CR 205.1).
    TypesWithoutCardType,
    /// A reference bound to an object its words can't name ("the nonland
    /// card" bound to any target), or one effect whose two sides are the
    /// same binder (an Equipment attached to itself) ([sorts]).
    SortMismatch,
    /// A `With` binding an object that only one mode of a `Modal`, or only
    /// one `May`, `IfYouDo`, `IfYouDont` or `If` branch inside it says,
    /// bound outside that branch: described before the choice that decides
    /// whether it exists ([branch-binds]). The `With`s
    /// `binders::into_branch` would still split, by its own decision.
    BranchBinderOutside,
    /// A property of one object (its owner, controller, mana cost, mana
    /// value, power, toughness, base power, X) read off a binder that holds
    /// a set: "return those cards under their owner's control" is each
    /// card's own owner, `OwnerOf(Itself)`, not one for all ([each-itself]).
    PluralBoundProperty,
    /// A `With` or `Let` binder whose description says a loop's pass
    /// ("that player" of a loop over players, "of that type" of
    /// `ForEachCardType`, "of that color" of `ForEachColor`), said inside
    /// that loop but bound outside it: one object for every pass, where
    /// the text chooses one per pass ([dig-per-pass]).
    PassBinderOutside,
    /// An `Instead` whose replacement says again, in order, the verbs of
    /// two or more instructions just before it in its list, standing after
    /// them as a sibling, so it replaces only the last: "draws four cards,
    /// then discards three cards. If …, instead that player draws four
    /// cards, then discards two cards" (Careful Consideration) draws eight
    /// ([instead-restates]).
    InsteadRestatesPartial,
    /// A trailing `ForEach` whose one clause is a life gain, life loss,
    /// token creation, counter placement, damage, mill or discard: one
    /// event per thing counted, where "for each" is the verb's own amount,
    /// one event ([for-each-is-the-amount]).
    PerPassEvent,
    /// A `With` or `Let` binder whose own words say an X a `Where` defines,
    /// bound outside every `Where`: chosen before X has a value
    /// ([where-x-binds]).
    WhereXBinderOutside,
}

impl Kind {
    pub const ALL: [Kind; 18] = [
        Kind::UnresolvedReference,
        Kind::DanglingThatPlayer,
        Kind::SelfComparison,
        Kind::SpellInZone,
        Kind::PermanentStateOffBattlefield,
        Kind::StateOfTriggeringSpell,
        Kind::EquippedEquipment,
        Kind::BareOther,
        Kind::UnboundX,
        Kind::FightOneObject,
        Kind::TypesWithoutCardType,
        Kind::SortMismatch,
        Kind::BranchBinderOutside,
        Kind::PluralBoundProperty,
        Kind::PassBinderOutside,
        Kind::InsteadRestatesPartial,
        Kind::PerPassEvent,
        Kind::WhereXBinderOutside,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::UnresolvedReference => "unresolved-reference",
            Kind::DanglingThatPlayer => "dangling-that-player",
            Kind::SelfComparison => "self-comparison",
            Kind::SpellInZone => "spell-in-zone",
            Kind::PermanentStateOffBattlefield => "permanent-state-off-battlefield",
            Kind::StateOfTriggeringSpell => "state-of-triggering-spell",
            Kind::EquippedEquipment => "equipped-equipment",
            Kind::BareOther => "bare-other",
            Kind::UnboundX => "unbound-x",
            Kind::FightOneObject => "fight-one-object",
            Kind::TypesWithoutCardType => "types-without-card-type",
            Kind::SortMismatch => "sort-mismatch",
            Kind::BranchBinderOutside => "branch-binder-outside",
            Kind::PluralBoundProperty => "plural-bound-property",
            Kind::PassBinderOutside => "pass-binder-outside",
            Kind::InsteadRestatesPartial => "instead-restates-partial",
            Kind::PerPassEvent => "per-pass-event",
            Kind::WhereXBinderOutside => "where-x-binder-outside",
        }
    }

    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What the rest of the face says that one ability's words lean on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    /// The face's mana cost, an additional cost or a keyword cost on it
    /// has an X (CR 107.3a), so every X in its text is that one.
    pub x_defined: bool,
    /// The line continues a spell whose paragraphs before it named
    /// something, which its references back may reach (CR 608.2c).
    pub prior: bool,
}

/// Each line's context on one face, in order: `lines` are the face's lines
/// as `read_face` gives them, `mana_cost` as Scryfall prints it.
pub fn face_context(lines: &[crate::Line], mana_cost: &str) -> Vec<Context> {
    let x_defined = mana_cost.contains("{X}")
        || lines.iter().any(|l| match &l.parsed {
            Ok(a) => defines_x(&crate::binders::inline(a)),
            // An unread line may be the one that defines it: a d20 table's
            // "1—9 | X is one", an additional cost the grammar can't read.
            Err(_) => l.text.contains('X'),
        });
    let mut named = false;
    lines
        .iter()
        .map(|l| {
            // A die's result row continues the roll above it (CR 706.3a),
            // on a permanent as in a spell.
            let row = matches!(l.parsed, Ok(Ability::DieRow { .. }));
            if !l.continues && !row {
                named = false;
            }
            let c = Context {
                x_defined,
                prior: named,
            };
            // An unread paragraph may have named anything: a d20 table's
            // rows lean on the roll above them.
            named |= l.parsed.as_ref().map_or(true, names_anything);
            c
        })
        .collect()
}

/// An X said in an additional cost or a keyword's cost is chosen as the
/// spell is cast or the cost paid (CR 107.3a, 107.3d), for the whole face.
fn defines_x(a: &Ability) -> bool {
    let x = |s: String| s.contains("\"X\"") || s.contains("(X)") || s.contains(": X");
    match a {
        Ability::Keywords(k) => x(format!("{k:?}")),
        Ability::Static(s) => s.iter().any(|s| {
            matches!(
                s,
                Static::AdditionalCost(_) | Static::OptionalAdditionalCost(_)
            ) && x(format!("{s:?}"))
        }),
        // "{X}{X}{G}: Monstrosity X": the card's other abilities may refer
        // to X, its value as the permanent became monstrous (CR 701.37c).
        Ability::Activated { effect, .. } => {
            format!("{effect:?}").contains("Action { by: None, name: \"monstrosity\", n: Some(X) }")
        }
        _ => false,
    }
}

/// Whether an ability names an object, or a player other than "you".
fn names_anything(a: &Ability) -> bool {
    struct Any(bool);
    impl Visitor for Any {
        fn enter(&mut self, _: &mut Objects) -> bool {
            self.0 = true;
            false
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            !self.0
        }
        fn player(&mut self, p: &mut Player) {
            self.0 |= !matches!(p, Player::You);
        }
        // "Create two 1/1 white Human creature tokens. … create five of
        // those tokens instead": objects no `Objects` names.
        fn effect(&mut self, e: &mut Effect) {
            self.0 |= matches!(
                e,
                Effect::Create { .. }
                    | Effect::Draw { .. }
                    | Effect::Mill { .. }
                    | Effect::LookAtTop { .. }
                    | Effect::RevealTop { .. }
            );
        }
    }
    let mut v = Any(false);
    a.clone().walk(&mut v);
    v.0
}

/// Every violation in one ability, once per place it occurs.
pub fn lint(a: &Ability, cx: Context) -> Vec<Kind> {
    let mut out = Vec::new();
    scope(a.clone(), cx, &mut out);
    // Read once over the bound tree, granted abilities and all, as it
    // reads the binders where they stand rather than where the text says.
    for _ in 0..crate::binders::branch_binders_outside(a) {
        out.push(Kind::BranchBinderOutside);
    }
    for _ in 0..plural::count(a) {
        out.push(Kind::PluralBoundProperty);
    }
    for _ in 0..pass::count(a) {
        out.push(Kind::PassBinderOutside);
    }
    for _ in 0..restates::count(a) {
        out.push(Kind::InsteadRestatesPartial);
    }
    for _ in 0..per_pass::count(a) {
        out.push(Kind::PerPassEvent);
    }
    for _ in 0..where_x::count(a) {
        out.push(Kind::WhereXBinderOutside);
    }
    out
}

/// One ability as its own scope; an ability granted inside it is another,
/// which can lean on nothing the granting ability said.
fn scope(a: Ability, cx: Context, out: &mut Vec<Kind>) {
    // The checks read the tree in the shape the text has, each binder
    // where the text says it ([binders]); which object a reference names
    // is read from the bound tree.
    let bound = a;
    let mut a = crate::binders::inline(&bound);
    let mut v = Lint {
        top: true,
        nested: Vec::new(),
        out: Vec::new(),
        objects: usize::from(cx.prior),
        players: usize::from(cx.prior),
        triggering_spell: false,
        at_trigger: Default::default(),
        decl: 0,
        is_state: false,
        wheres: 0,
        x_chosen: false,
        x_used: false,
        effects: 0,
        amounts: 0,
        pending: Vec::new(),
    };
    match core(&a) {
        Ability::Triggered { trigger, .. } => {
            v.triggering_spell = trigger_event(trigger).is_some_and(event_is_spell);
            if v.triggering_spell {
                for _ in 0..crate::binders::trigger_state_refs(&bound, permanent_state) {
                    v.out.push(Kind::StateOfTriggeringSpell);
                }
            }
            // "At the beginning of each player's upkeep, that player …":
            // the step's player, whom no `Player` names.
            if trigger_step(trigger).is_some_and(|w| {
                matches!(
                    w,
                    Whose::Each
                        | Whose::EachOpponent
                        | Whose::EachOther
                        | Whose::EnchantedPlayers
                        | Whose::ChosenPlayers
                        | Whose::ControllersOf(_)
                )
            }) || trigger_event(trigger).is_some_and(event_names_player)
            {
                v.players += 1;
            }
        }
        Ability::Static(s) => {
            // "If this creature would deal combat damage to a player, it
            // deals double that damage to that player instead": the player
            // the replaced event names ([combat-damage-would]).
            if s.iter().any(
                |s| matches!(s, Static::Replacement { event, .. } if event_names_player(event)),
            ) {
                v.players += 1;
            }
            statics(s, &mut v.out)
        }
        _ => {}
    }
    a.walk(&mut v);
    out.append(&mut v.out);
    out.extend(v.pending.iter().map(|_| Kind::DanglingThatPlayer));
    if v.x_used && !cx.x_defined && !x_bound(core(&a)) && !where_around(&a) {
        out.push(Kind::UnboundX);
    }
    for n in v.nested {
        scope(n, Context { prior: false, ..cx }, out);
    }
}

struct Lint {
    top: bool,
    nested: Vec<Ability>,
    out: Vec<Kind>,
    /// Objects said so far, and cards said by none: those a draw, a mill
    /// or a look at the top of a library names.
    objects: usize,
    /// Players other than "you" and "that player" said so far.
    players: usize,
    triggering_spell: bool,
    /// The objects (by walk order, nested abilities counted) that point
    /// at the trigger's object ([backref]).
    at_trigger: std::collections::BTreeSet<usize>,
    /// Objects met so far, nested abilities counted.
    decl: usize,
    /// A `Condition::Is` of a permanent's state is open: its object is the
    /// next one met.
    is_state: bool,
    /// How deep in "where X is" the walk is.
    wheres: u32,
    /// "You may pay {X}": the controller chose X (CR 107.3f).
    x_chosen: bool,
    x_used: bool,
    /// How deep in effects the walk is.
    effects: u32,
    /// How deep in amounts the walk is: an object counted inside one may
    /// say `Itself` of the object the amount is worked out for ("for each
    /// other creature with the same name as that creature").
    amounts: u32,
    /// The depth of each "that player" said before any player: "deals
    /// damage to target player equal to the number of cards in that
    /// player's hand", "Each player loses 1 life for each creature they
    /// control" hold the amount or the trailing "for each" first. The
    /// player the same effect names is theirs, so one is a violation only
    /// if its effect ends naming none.
    pending: Vec<(u32, usize)>,
}

impl Visitor for Lint {
    fn ability(&mut self, a: &mut Ability) -> bool {
        if self.top {
            // "Infusion — …", a harnessed or station ability: a label on
            // the one ability, not another inside it.
            self.top = matches!(
                a,
                Ability::Labelled { .. }
                    | Ability::Harnessed(_)
                    | Ability::KeywordOn { .. }
                    | Ability::Station { .. }
                    | Ability::Let { .. }
                    | Ability::Where { .. }
            );
            return true;
        }
        // Its objects count in walk order, as the resolver counts them.
        struct Count(usize);
        impl Visitor for Count {
            fn enter(&mut self, _: &mut Objects) -> bool {
                self.0 += 1;
                true
            }
            fn ability(&mut self, _: &mut Ability) -> bool {
                true
            }
        }
        let mut n = Count(0);
        a.clone().walk(&mut n);
        self.decl += n.0;
        self.nested.push(a.clone());
        false
    }

    fn enter(&mut self, o: &mut Objects) -> bool {
        // A reference back no introducer fits ([backref]); "those players",
        // "those counters" are no objects and point at none yet.
        if matches!(o.quant, Quant::Unresolved(_))
            && !matches!(
                o.filter.kind,
                Some(Noun::Player | Noun::Opponent | Noun::Counter(_) | Noun::ManaSymbol)
            )
        {
            self.out.push(Kind::UnresolvedReference);
        }
        let at_trigger = self.triggering_spell && self.at_trigger.contains(&self.decl);
        self.decl += 1;
        if std::mem::take(&mut self.is_state) && at_trigger {
            self.out.push(Kind::StateOfTriggeringSpell);
        }
        self.objects += 1;
        if matches!(o.filter.kind, Some(Noun::Player | Noun::Opponent)) {
            self.players += 1;
        }
        filter(&o.filter, &mut self.out);
        if self.amounts == 0 && related_to_itself(&o.filter) {
            self.out.push(Kind::SelfComparison);
        }
        if (o.quant == Quant::Unresolved(Hint::Triggering) || at_trigger)
            && self.triggering_spell
            && permanent_state(&o.filter)
        {
            self.out.push(Kind::StateOfTriggeringSpell);
        }
        true
    }

    fn player(&mut self, p: &mut Player) {
        match p {
            Player::That if self.players == 0 => self.pending.push((self.effects, self.players)),
            Player::You | Player::That => {}
            _ => self.players += 1,
        }
    }

    fn effect(&mut self, e: &mut Effect) {
        self.effects += 1;
        // A delayed trigger's "deals combat damage to a player".
        if let Effect::DelayedWhen { event, .. }
        | Effect::DelayedWhenever { event, .. }
        | Effect::DelayedNext { event, .. } = e
        {
            if event_names_player(event) {
                self.players += 1;
            }
        }
        // "Return target permanent to its owner's hand. Then that player
        // discards a card": the owner, whom a zone names.
        if let Effect::Move { to, .. } = e {
            if matches!(
                to,
                Zone::OwnersHand
                    | Zone::OwnersGraveyard
                    | Zone::OwnersLibraryTop
                    | Zone::OwnersLibraryBottom
                    | Zone::OwnersLibraryNthFromTop(_)
            ) {
                self.players += 1;
            }
        }
        match e {
            Effect::Draw { .. }
            | Effect::Mill { .. }
            | Effect::LookAtTop { .. }
            | Effect::RevealTop { .. }
            | Effect::Scry(_)
            | Effect::Surveil(_) => self.objects += 1,
            Effect::Choose(
                Choice::Player(_)
                | Choice::Opponent(_)
                | Choice::TargetOpponent
                | Choice::TargetPlayer,
            ) => self.players += 1,
            Effect::Where { .. } => self.wheres += 1,
            // "You may pay {X}. If you do", "you may sacrifice X Foods":
            // a cost the effect asks for, whose X the controller picks as
            // they pay it (CR 107.3f).
            Effect::May { then, .. } if !self.x_used => {
                if then.first().is_some_and(|f| {
                    matches!(
                        f,
                        Effect::Pay { .. }
                            | Effect::Sacrifice { .. }
                            | Effect::Tap(_)
                            | Effect::Reveal { .. }
                            | Effect::Discard { .. }
                            | Effect::Action { .. }
                    ) && format!("{f:?}").contains('X')
                }) {
                    self.x_chosen = true;
                }
            }
            Effect::Fight { a, b } if a == b => self.out.push(Kind::FightOneObject),
            Effect::FightEachOther(o) if singular(o) => self.out.push(Kind::FightOneObject),
            Effect::Becomes {
                types,
                keeps: Keeps::Supertypes,
                ..
            }
            | Effect::IsNow {
                types,
                keeps: Keeps::Supertypes,
                ..
            } if no_card_type(types) => self.out.push(Kind::TypesWithoutCardType),
            Effect::AlsoIs {
                types: TypeSet::Listed(types),
                ..
            } if no_card_type(types) => self.out.push(Kind::TypesWithoutCardType),
            _ => {}
        }
    }
    fn effect_done(&mut self, e: &mut Effect) {
        let depth = self.effects;
        let players = self.players;
        self.pending
            .retain(|&(d, before)| d < depth || players == before);
        self.effects -= 1;
        if let Effect::Where { .. } = e {
            self.wheres -= 1;
        }
    }

    fn condition(&mut self, c: &mut Condition) {
        let same = match c {
            Condition::AmountIs { n, value, .. } => n == value,
            Condition::Has { what, cmp } => stat_of(cmp.stat, &cmp.value) == Some(what),
            Condition::ControlsMore { who, than, .. } | Condition::HasMore { who, than, .. } => {
                who == than
            }
            _ => false,
        };
        if same {
            self.out.push(Kind::SelfComparison);
        }
        if let Condition::Is { what, filter: f } = c {
            if what.quant == Quant::Unresolved(Hint::Triggering)
                && self.triggering_spell
                && permanent_state(f)
            {
                self.out.push(Kind::StateOfTriggeringSpell);
            }
            self.is_state = permanent_state(f);
        }
    }

    fn amount_done(&mut self, _: &mut Amount) {
        self.amounts -= 1;
    }

    fn amount(&mut self, a: &mut Amount) {
        self.amounts += 1;
        if *a == Amount::X && self.wheres == 0 && !self.x_chosen {
            self.x_used = true;
        }
    }
}

/// The object a stat of an amount is read from, if the amount is one.
fn stat_of(stat: Stat, a: &Amount) -> Option<&Objects> {
    match (stat, a) {
        (Stat::Power, Amount::PowerOf(o))
        | (Stat::Toughness, Amount::ToughnessOf(o))
        | (Stat::ManaValue, Amount::ManaValueOf(o)) => Some(o),
        _ => None,
    }
}

/// A filter that relates the object it tests to that same object, so
/// every object passes it (or, for "other than", none does).
fn related_to_itself(f: &Filter) -> bool {
    let itself = |o: &Objects| o.quant == Quant::Itself;
    let mut g = Some(f);
    while let Some(h) = g {
        let post = h.posts.iter().any(|p| match p {
            Post::SameNameAs(o) | Post::SharesColor(Some(o)) => itself(o),
            Post::SharesType { with: Some(o), .. } => itself(o),
            _ => false,
        });
        let adj = h
            .alts
            .iter()
            .flatten()
            .any(|a| matches!(a, Adj::OtherThan(o) if itself(o)));
        if post || adj {
            return true;
        }
        g = h.or.as_deref();
    }
    false
}

fn singular(o: &Objects) -> bool {
    matches!(
        o.quant,
        Quant::SelfRef
            | Quant::Granter
            | Quant::Unresolved(Hint::Triggering)
            | Quant::Enchanted
            | Quant::Equipped
            | Quant::Haunted
    ) || o.quant
        == (Quant::Target {
            n: Amount::N(1),
            up_to: false,
        })
}

/// Subtypes set with no card type: "is a black Dragon". A color or a
/// supertype alone ("is black", "is legendary") sets no type.
fn no_card_type(types: &[Adj]) -> bool {
    types.iter().any(|t| matches!(t, Adj::Subtype(_)))
        && !types.iter().any(|t| matches!(t, Adj::Type(_)))
}

const PERMANENT_ONLY: &[State] = &[
    State::Tapped,
    State::Untapped,
    State::Attacking,
    State::Blocking,
    State::AttackingOrBlocking,
    State::AttackingAlone,
    State::Blocked,
    State::Unblocked,
    State::Nonattacking,
    State::Nonblocking,
    State::Enchanted,
    State::Equipped,
];

fn permanent_state(f: &Filter) -> bool {
    f.alts
        .iter()
        .flatten()
        .any(|a| matches!(a, Adj::State(s) if PERMANENT_ONLY.contains(s)))
        || f.posts
            .iter()
            .any(|p| matches!(p, Post::Attacking | Post::Blocking))
}

fn filter(f: &Filter, out: &mut Vec<Kind>) {
    let mut f = Some(f);
    while let Some(g) = f {
        if g.kind == Some(Noun::Spell)
            && g.posts
                .iter()
                .any(|p| matches!(p, Post::In(z) if *z != Zone::Stack))
        {
            out.push(Kind::SpellInZone);
        }
        if matches!(g.kind, Some(Noun::Spell | Noun::Card)) && permanent_state(g) {
            out.push(Kind::PermanentStateOffBattlefield);
        }
        for alt in &g.alts {
            if alt.contains(&Adj::State(State::Equipped))
                && alt.contains(&Adj::Subtype("equipment".into()))
            {
                out.push(Kind::EquippedEquipment);
            }
        }
        if g.kind.is_none() && g.alts == vec![vec![Adj::State(State::Other)]] {
            out.push(Kind::BareOther);
        }
        f = g.or.as_deref();
    }
}

fn event_is_spell(e: &Event) -> bool {
    match e {
        Event::Casts { .. }
        | Event::Copies { .. }
        | Event::WasCast(_)
        | Event::CastFrom { .. }
        | Event::CastUsing { .. }
        | Event::Countered(_) => true,
        Event::While { event, .. } | Event::AndIf { event, .. } => event_is_spell(event),
        Event::FirstTimeEachTurn(event) => event_is_spell(event),
        _ => false,
    }
}

/// Whether something in the ability, rather than the card's mana cost,
/// defines X: an activation, loyalty or keyword cost with an X (CR 107.3a,
/// 606.4), or a "where X is" (CR 107.3c) said anywhere in it.
/// An X the whole ability defines, around its targets ([where-x-binds]).
fn where_around(a: &Ability) -> bool {
    match a {
        Ability::Where { .. } => true,
        Ability::Labelled { ability, .. }
        | Ability::KeywordOn { ability, .. }
        | Ability::Station { ability, .. }
        | Ability::Let { ability, .. } => where_around(ability),
        Ability::Harnessed(ability) => where_around(ability),
        _ => false,
    }
}

fn x_bound(a: &Ability) -> bool {
    let has_x = |s: String| s.contains("\"X\"") || s.contains(": X") || s.contains("(X)");
    match a {
        Ability::Activated { cost, .. } => has_x(format!("{cost:?}")),
        Ability::Loyalty { change, .. } => {
            matches!(
                change,
                crate::lex::Signed::PlusX | crate::lex::Signed::MinusX
            )
        }
        Ability::Spree { cost, .. } => cost.0.iter().any(|s| s == "X"),
        Ability::Keywords(_) | Ability::KeywordOn { .. } | Ability::KeywordLimits { .. } => true,
        Ability::Static(s) => format!("{s:?}").contains("Where {"),
        _ => false,
    }
}

fn trigger_event(t: &Trigger) -> Option<&Event> {
    match t {
        Trigger::When(e) | Trigger::WhenAndAt(e, _) => Some(e),
        Trigger::InterveningIf(t, _) => trigger_event(t),
        _ => None,
    }
}

fn trigger_step(t: &Trigger) -> Option<&Whose> {
    match t {
        Trigger::At(s) | Trigger::WhenAndAt(_, s) => Some(match s {
            Step::Upkeep(w)
            | Step::DrawStep(w)
            | Step::PrecombatMain(w)
            | Step::Combat(w)
            | Step::EndStep(w)
            | Step::EndOfCombat(w)
            | Step::SecondMain(w)
            | Step::PostcombatMain(w)
            | Step::Main(w)
            | Step::Untap(w)
            | Step::DeclareAttackers(w)
            | Step::DeclareBlockers(w)
            | Step::Cleanup(w) => w,
        }),
        Trigger::InterveningIf(t, _) => trigger_step(t),
        _ => None,
    }
}

/// An event that names a player with no `Player` node: "deals combat
/// damage to a player".
fn event_names_player(e: &Event) -> bool {
    match e {
        Event::DealsCombatDamageToPlayer(_) | Event::DealsCombatDamageTo { .. } => true,
        Event::While { event, .. } | Event::AndIf { event, .. } => event_names_player(event),
        Event::FirstTimeEachTurn(event) | Event::DamageAtLeast { event, .. } => {
            event_names_player(event)
        }
        Event::Or(v) => v.iter().all(event_names_player),
        _ => false,
    }
}

/// The ability a label or a keyword is said of: "Delirium — At the
/// beginning of …" is the triggered ability.
fn core(a: &Ability) -> &Ability {
    match a {
        Ability::Labelled { ability, .. }
        | Ability::KeywordOn { ability, .. }
        | Ability::Station { ability, .. }
        | Ability::Let { ability, .. }
        | Ability::Where { ability, .. } => core(ability),
        Ability::Harnessed(ability) => core(ability),
        _ => a,
    }
}

/// Every violation on one face, with the line it is on.
pub fn face(e: &Entry) -> Vec<(Kind, String)> {
    let lines = e.lines();
    let cx = face_context(&lines, &e.mana_cost);
    let mut out: Vec<(Kind, String)> = lines
        .iter()
        .zip(cx)
        .filter_map(|(l, cx)| Some((l.parsed.as_ref().ok()?, cx, &l.text)))
        .flat_map(|(a, cx, text)| lint(a, cx).into_iter().map(|k| (k, text.clone())))
        .collect();
    // A reference may name another line's binder, so these read the face.
    let bound: Vec<Option<crate::binders::Bindings>> = lines
        .iter()
        .map(|l| l.parsed.as_ref().ok().map(crate::binders::bindings))
        .collect();
    for l in &lines {
        if let Ok(a) = &l.parsed {
            for _ in 0..plural::count_linked(a, &bound) {
                out.push((Kind::PluralBoundProperty, l.text.clone()));
            }
        }
    }
    out.extend(
        sorts::face(&lines)
            .into_iter()
            .map(|f| (Kind::SortMismatch, lines[f.line].text.clone())),
    );
    out
}

/// Every violation on the faces, each with its card and line, in the
/// faces' order: read on every core, as the corpus takes a while.
pub fn faces(entries: &[Entry]) -> Vec<(Kind, String, String)> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let chunk = entries.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let parts: Vec<_> = entries
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .flat_map(|e| {
                            face(e)
                                .into_iter()
                                .map(|(k, text)| (k, e.card.clone(), text))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().expect("a lint thread panicked"))
            .collect()
    })
}

/// The checks no walk reaches: a static's type list, through the statics
/// that hold others ("During your turn, this creature is a Bear").
fn statics(ss: &[Static], out: &mut Vec<Kind>) {
    for s in ss {
        match s {
            Static::Is {
                types: TypeSet::Listed(types),
                ..
            } if no_card_type(types) => out.push(Kind::TypesWithoutCardType),
            Static::AsLongAs { then, .. } | Static::If { then, .. } => statics(then, out),
            Static::PermissionRules {
                permissions, rules, ..
            } => {
                statics(permissions, out);
                statics(rules, out);
            }
            Static::Where { inner, .. } | Static::Reflexive { inner, .. } => {
                statics(std::slice::from_ref(inner), out)
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objects(quant: Quant, alts: Vec<Vec<Adj>>, kind: Option<Noun>, posts: Vec<Post>) -> Objects {
        Objects {
            quant,
            filter: Filter {
                alts,
                kind,
                posts,
                or: None,
            },
        }
    }

    fn target(alts: Vec<Vec<Adj>>, kind: Option<Noun>, posts: Vec<Post>) -> Objects {
        let quant = Quant::Target {
            n: Amount::N(1),
            up_to: false,
        };
        objects(quant, alts, kind, posts)
    }

    fn kinds(a: Ability) -> Vec<Kind> {
        lint(&a, Context::default())
    }

    #[test]
    fn each_check_fires_on_the_tree_it_names() {
        let creature = || vec![vec![Adj::Type("creature".into())]];
        // "Counter target spell in a graveyard."
        let spell_in_zone = Ability::Spell(vec![Effect::Counter {
            what: target(vec![], Some(Noun::Spell), vec![Post::In(Zone::AGraveyard)]),
            unless: None,
        }]);
        assert_eq!(kinds(spell_in_zone), [Kind::SpellInZone]);
        // "Exile target tapped creature card."
        let tapped_card = Ability::Spell(vec![Effect::Exile(target(
            vec![vec![
                Adj::State(State::Tapped),
                Adj::Type("creature".into()),
            ]],
            Some(Noun::Card),
            vec![],
        ))]);
        assert_eq!(kinds(tapped_card), [Kind::PermanentStateOffBattlefield]);
        // "Destroy target equipped Equipment."
        let equipped = Ability::Spell(vec![Effect::Destroy {
            what: target(
                vec![vec![
                    Adj::State(State::Equipped),
                    Adj::Subtype("equipment".into()),
                ]],
                None,
                vec![],
            ),
            no_regen: false,
        }]);
        assert_eq!(kinds(equipped), [Kind::EquippedEquipment]);
        // "Destroy another."
        let other = Ability::Spell(vec![Effect::Destroy {
            what: objects(
                Quant::One,
                vec![vec![Adj::State(State::Other)]],
                None,
                vec![],
            ),
            no_regen: false,
        }]);
        assert_eq!(kinds(other), [Kind::BareOther]);
        // "If target creature's power is greater than its power, …"
        let me = || target(creature(), None, vec![]);
        let compare = Ability::Spell(vec![Effect::If {
            order: ClauseOrder::Leading,
            cond: Condition::Has {
                what: me(),
                cmp: Compare {
                    stat: Stat::Power,
                    op: Op::Gt,
                    value: Amount::PowerOf(Box::new(me())),
                },
            },
            then: vec![],
        }]);
        assert_eq!(kinds(compare), [Kind::SelfComparison]);
        // "Whenever you cast a spell, if it's tapped, …": the spell bound
        // as the ability triggers, said in the trigger and tested after.
        let spell = Ability::Let {
            bind: vec![objects(Quant::One, vec![], Some(Noun::Spell), vec![])],
            ability: Box::new(Ability::Triggered {
                trigger: Trigger::When(Box::new(Event::Casts {
                    who: Player::You,
                    what: objects(Quant::Introduced(0), vec![], None, vec![]),
                })),
                effect: vec![Effect::If {
                    order: ClauseOrder::Leading,
                    cond: Condition::Is {
                        what: objects(Quant::Bound(0), vec![], None, vec![]),
                        filter: Filter {
                            alts: vec![vec![Adj::State(State::Tapped)]],
                            ..Filter::default()
                        },
                    },
                    then: vec![],
                }],
                limits: vec![],
            }),
        };
        assert_eq!(kinds(spell), [Kind::StateOfTriggeringSpell]);
        // "Target creature fights itself."
        let fight = Ability::Spell(vec![Effect::Fight { a: me(), b: me() }]);
        assert_eq!(kinds(fight), [Kind::FightOneObject]);
        // "Draw X cards." on a card with no X in its cost.
        let x = Ability::Spell(vec![Effect::Draw {
            who: Player::You,
            n: Amount::X,
        }]);
        assert_eq!(kinds(x.clone()), [Kind::UnboundX]);
        let cx = Context {
            x_defined: true,
            prior: false,
        };
        assert_eq!(lint(&x, cx), []);
        // "Destroy it." "That player loses 1 life."
        let it = Ability::Spell(vec![Effect::Destroy {
            what: objects(Quant::Unresolved(Hint::Antecedent), vec![], None, vec![]),
            no_regen: false,
        }]);
        assert_eq!(kinds(it), [Kind::UnresolvedReference]);
        let that = Ability::Spell(vec![Effect::LoseLife {
            who: Player::That,
            n: Amount::N(1),
        }]);
        assert_eq!(kinds(that), [Kind::DanglingThatPlayer]);
        // "You gain 1 life for each artifact that player controls" with no
        // player before: "that player" is never you, so the effect's own
        // player excuses nothing ([that-player-in-effect]).
        let each = |who: Player| {
            Ability::Spell(vec![Effect::GainLife {
                who,
                n: Amount::CountOf(Box::new(objects(
                    Quant::Plural,
                    vec![vec![Adj::Type("artifact".into())]],
                    None,
                    vec![Post::Controller(Player::That)],
                ))),
            }])
        };
        assert_eq!(kinds(each(Player::You)), [Kind::DanglingThatPlayer]);
        // "Target player gains 1 life for each artifact they control".
        assert_eq!(kinds(each(Player::Target)), []);
        // "Each player's end step" names the active player for "that
        // player"; "each end step" names nobody, so only the effect's own
        // player can answer it ([each-step-names-no-player]).
        let step = |whose: &str| {
            let text = format!(
                "At the beginning of {whose} end step, you gain 1 life for each artifact that player controls."
            );
            kinds(read("Test", "Enchantment", &text, 0))
        };
        assert_eq!(step("each player's"), []);
        assert_eq!(step("each"), [Kind::DanglingThatPlayer]);
        assert_eq!(step("the"), [Kind::DanglingThatPlayer]);
    }

    /// The face's `n`-th ability, read and bound.
    fn read(name: &str, type_line: &str, text: &str, n: usize) -> Ability {
        let face = crate::Face {
            name,
            type_line,
            text,
        };
        let mut lines = crate::read_face(&face, name);
        match lines.swap_remove(n).parsed {
            Ok(a) => a,
            Err(b) => panic!("{name} broke at {:?} after {}", b.at, b.read),
        }
    }

    fn effects(a: &mut Ability) -> &mut Vec<Effect> {
        match a {
            Ability::Let { ability, .. } => effects(ability),
            a => a.effects_mut().expect("a list of effects"),
        }
    }

    /// The tree as it was before [branch-binds]: the `With` that ends one
    /// branch's list bound around the ability's whole list instead. No
    /// binder stands between the two places, so no index moves.
    fn hoist(a: &mut Ability, at: Branch) {
        let es = effects(a);
        let Some(Effect::With { bind, then }) = branch(es, at).pop() else {
            panic!("the branch ends in no With");
        };
        branch(es, at).extend(then);
        let all = std::mem::take(es);
        es.push(Effect::With { bind, then: all });
    }

    #[derive(Clone, Copy)]
    enum Branch {
        /// The list of an `IfYouDo` at this place.
        IfYouDo(usize),
        /// The mode of the `Modal` first in the list.
        Mode(usize),
    }

    fn branch(es: &mut [Effect], at: Branch) -> &mut Vec<Effect> {
        match (at, es) {
            (Branch::IfYouDo(i), es) => match &mut es[i] {
                Effect::IfYouDo(then) => then,
                e => panic!("not IfYouDo: {e:?}"),
            },
            (Branch::Mode(k), es) => match &mut es[0] {
                Effect::Modal { modes, .. } => &mut modes[k],
                e => panic!("not Modal: {e:?}"),
            },
        }
    }

    fn outside(a: &Ability) -> usize {
        lint(a, Context::default())
            .into_iter()
            .filter(|k| *k == Kind::BranchBinderOutside)
            .count()
    }

    const THRASHER: &str = "Noncreature spells you cast from exile have convoke.\nAt the beginning of your first main phase, you may discard a card. If you do, exile the top two cards of your library, then choose one of them. You may play that card this turn.";
    const MARDU: &str = "Choose one —\n• Mardu Charm deals 4 damage to target creature.\n• Create two 1/1 white Warrior creature tokens. They gain first strike until end of turn.\n• Target opponent reveals their hand. You choose a noncreature, nonland card from it. That player discards that card.";

    #[test]
    fn a_binder_only_one_branch_says_bound_outside_it_is_flagged() {
        // Party Thrasher as b38 had it: the exiled cards and the one
        // chosen bound before "If you do".
        let mut a = read("Party Thrasher", "Creature — Lizard Wizard", THRASHER, 1);
        assert_eq!(outside(&a), 0);
        hoist(&mut a, Branch::IfYouDo(1));
        assert_eq!(outside(&a), 1);

        // Mardu Charm's chosen card bound around the modes, and its
        // Warriors: a token moves into the one mode that makes it.
        let charm = read("Mardu Charm", "Instant", MARDU, 0);
        assert_eq!(outside(&charm), 0);
        for k in [1, 2] {
            let mut a = charm.clone();
            hoist(&mut a, Branch::Mode(k));
            assert_eq!(outside(&a), 1, "mode {k}");
        }
    }

    #[test]
    fn a_binder_two_branches_say_or_a_may_looked_at_is_not_flagged() {
        // The chosen card said by two modes stays around both.
        let mut a = read("Mardu Charm", "Instant", MARDU, 0);
        hoist(&mut a, Branch::Mode(2));
        let Effect::With { then, .. } = &mut effects(&mut a)[0] else {
            panic!("hoisted");
        };
        let discard = branch(then, Branch::Mode(2))
            .last()
            .cloned()
            .expect("the discard");
        branch(then, Branch::Mode(0)).push(discard);
        assert_eq!(outside(&a), 0);

        // Call to the Kindred: what the "may" looked at stays around the
        // "If you do" that puts one from among them.
        let a = read(
            "Call to the Kindred",
            "Enchantment — Aura",
            "Enchant creature\nAt the beginning of your upkeep, you may look at the top five cards of your library. If you do, you may put a creature card that shares a creature type with enchanted creature from among them onto the battlefield, then you put the rest of those cards on the bottom of your library in any order.",
            1,
        );
        assert!(
            matches!(&effects(&mut a.clone())[0], Effect::With { .. }),
            "the looked-at cards are bound around the May: {a:?}"
        );
        assert_eq!(outside(&a), 0);

        // Halo Forager: the reflexive trigger's target is chosen as it is
        // put on the stack, before its "you may cast" is answered.
        let a = read(
            "Halo Forager",
            "Creature — Faerie Rogue",
            "Flying\nWhen this creature enters, you may pay {X}. When you do, you may cast target instant or sorcery card with mana value X from a graveyard without paying its mana cost. If that spell would be put into a graveyard, exile it instead.",
            1,
        );
        assert_eq!(outside(&a), 0);
    }

    fn count(kind: Kind, name: &str, type_line: &str, text: &str, n: usize) -> usize {
        lint(&read(name, type_line, text, n), Context::default())
            .into_iter()
            .filter(|k| *k == kind)
            .count()
    }

    fn plural(name: &str, type_line: &str, text: &str, n: usize) -> usize {
        count(Kind::PluralBoundProperty, name, type_line, text, n)
    }

    #[test]
    fn each_objects_own_property_read_off_the_whole_set_is_flagged() {
        // Binding rewrites each card's owner, each card's flashback cost and
        // each creature's controller to `Itself`, so none is left to flag.
        let said_itself = |a: &Ability| format!("{a:?}").contains("quant: Itself");
        let haven = "{2}, {T}: Exile target creature you control.\nAt the beginning of your upkeep, you may sacrifice this land. If you do, return each card exiled with this land to the battlefield under its owner's control.";
        assert_eq!(plural("Safe Haven", "Land", haven, 1), 0);
        assert!(said_itself(&read("Safe Haven", "Land", haven, 1)));
        let flames = "Each instant and sorcery card in your graveyard gains flashback until end of turn. The flashback cost is equal to its mana cost.\nFlashback {4}{R}";
        assert_eq!(plural("Past in Flames", "Sorcery", flames, 0), 0);
        assert!(said_itself(&read("Past in Flames", "Sorcery", flames, 0)));
        let propaganda = "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.";
        assert_eq!(plural("Propaganda", "Enchantment", propaganda, 0), 0);
        assert!(said_itself(&read(
            "Propaganda",
            "Enchantment",
            propaganda,
            0
        )));
        // Each artifact a spell's cost counts, said in a filter: `Itself`
        // there would be the artifact tested, so binding leaves it.
        let hum =
            "Each artifact spell costs {1} more to cast for each artifact its controller controls.";
        assert_eq!(plural("Hum of the Radix", "Enchantment", hum, 0), 1);
        // "The controller of each of those artifacts" is a loop over them
        // ([owner-of-each]), so each artifact's own controller.
        let seeds = "Destroy all artifacts. They can't be regenerated. The controller of each of those artifacts gains life equal to its mana value.";
        assert_eq!(plural("Seeds of Innocence", "Sorcery", seeds, 0), 0);
    }

    #[test]
    fn a_singular_binder_a_pass_of_for_each_or_a_total_is_not_flagged() {
        // One target: its owner is one player.
        let ephemerate = "Exile target creature you control, then return it to the battlefield under its owner's control.\nRebound";
        assert_eq!(plural("Ephemerate", "Instant", ephemerate, 0), 0);
        // "For each attacking creature, its owner": a `ForEach` binds one
        // creature at a time.
        let spouts = "For each attacking creature, its owner puts it on their choice of the top or bottom of their library.";
        assert_eq!(plural("Aetherspouts", "Instant", spouts, 0), 0);
        // "The total mana value of those cards" is the set's, one number.
        let dreadhorde = "Choose any number of target creature and/or planeswalker cards in graveyards. Command the Dreadhorde deals damage to you equal to the total mana value of those cards. Put them onto the battlefield under your control.";
        assert_eq!(
            plural("Command the Dreadhorde", "Sorcery", dreadhorde, 0),
            0
        );
        // "Those players": the controllers of a set are several players
        // ([those-players]).
        let winds = "Overload {4}{W}{W}\nExile target creature you don't control. For each creature exiled this way, its controller searches their library for a basic land card. Those players put those cards onto the battlefield tapped, then shuffle.";
        assert_eq!(plural("Winds of Abandon", "Sorcery", winds, 1), 0);
    }

    #[test]
    fn each_objects_own_owner_read_off_another_lines_set_is_flagged() {
        let owner = |a: &Ability| {
            let s = format!("{a:?}");
            s[s.find("under: Some(OwnerOf(").expect("an owner")..]
                .split_once("quant: ")
                .expect("a quant")
                .1
                .split([',', ' '])
                .next()
                .unwrap()
                .to_string()
        };
        let face = |name: &str, type_line: &str, text: &str| {
            let face = crate::Face {
                name,
                type_line,
                text,
            };
            crate::read_face(&face, name)
        };
        let linked = |lines: &[crate::Line], a: &Ability| {
            let b: Vec<_> = lines
                .iter()
                .map(|l| l.parsed.as_ref().ok().map(crate::binders::bindings))
                .collect();
            plural::count_linked(a, &b)
        };
        // The exiled cards are several, each returned under its own owner's
        // control ([each-itself]); binding rewrites the owner to `Itself`.
        let sphere = "When this enchantment enters, you may exile target nonland permanent not named Detention Sphere and all other permanents with the same name as that permanent.\nWhen this enchantment leaves the battlefield, return the exiled cards to the battlefield under their owner's control.";
        let lines = face("Detention Sphere", "Enchantment", sphere);
        let Ok(leave) = lines[1].parsed.as_ref().map(Ability::clone) else {
            panic!("the leave trigger parses")
        };
        assert_eq!(owner(&leave), "Itself");
        assert_eq!(linked(&lines, &leave), 0);
        // Left as one owner read off the whole linked set, the lint flags it.
        let mut wrong = leave.clone();
        let mut v = Unfix;
        wrong.walk(&mut v);
        assert_eq!(owner(&wrong), "LinkedBound");
        assert_eq!(linked(&lines, &wrong), 1);
        // Near miss: an exiled card linked to a line that happens once for
        // this object is one, so its owner stays the linked binder and nothing
        // is flagged. (A trigger's, as Oblivion Ring's, is every card exiled
        // with it since b125, [exiled-with-it].)
        let ring = "As this enchantment enters, you may exile a creature card from your graveyard.\nWhen this enchantment leaves the battlefield, return the exiled card to the battlefield under its owner's control.";
        let lines = face("Oblivion Ring", "Enchantment", ring);
        let Ok(leave) = lines[1].parsed.as_ref().map(Ability::clone) else {
            panic!("the leave trigger parses")
        };
        assert_eq!(owner(&leave), "LinkedBound");
        assert_eq!(linked(&lines, &leave), 0);
        // Two objects said apart ("exile it and up to one creature …, then
        // return those cards") are several, each under its own owner.
        let fortune = "Whenever Fortune, Loyal Steed attacks while saddled, at end of combat, exile it and up to one creature that saddled it this turn, then return those cards to the battlefield under their owner's control.";
        assert_eq!(
            owner(&read(
                "Fortune, Loyal Steed",
                "Legendary Creature — Horse Mount",
                fortune,
                0
            )),
            "Itself"
        );
        // Near miss: an "or" trigger binds the one object its event has in
        // each alternative, so "its controller" is one player.
        let bond = "Enchant creature\nWhenever enchanted creature attacks or blocks, its controller loses 3 life.";
        assert_eq!(
            plural("Contaminated Bond", "Enchantment — Aura", bond, 1),
            0
        );
        assert!(format!(
            "{:?}",
            read("Contaminated Bond", "Enchantment — Aura", bond, 1)
        )
        .contains("ControllerOf(Objects { quant: Bounds("));
    }

    /// Puts each `Itself` owner back to the linked binder it was read off.
    struct Unfix;
    impl Visitor for Unfix {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if o.quant == Quant::Itself {
                o.quant = Quant::LinkedBound { line: 0, binder: 1 };
            }
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
    }

    fn itself(name: &str, type_line: &str, text: &str, n: usize) -> usize {
        count(Kind::SelfComparison, name, type_line, text, n)
    }

    #[test]
    fn a_filter_relating_an_object_to_itself_is_flagged() {
        // "a card that shares a card type with the cycled card" read as the
        // card exiled, which every card passed, until b63 bound the cycled
        // card to the replacement's event ([replacement-instead-binds]).
        let cyclone = "If a cycling ability of another nonland card would cause you to draw a card, instead exile cards from the top of your library until you exile a card that shares a card type with the cycled card. You may cast that card without paying its mana cost. Then put the exiled cards that weren't cast this way on the bottom of your library in a random order.\nCycling {2} ({2}, Discard this card: Draw a card.)";
        assert_eq!(
            itself("Unpredictable Cyclone", "Enchantment", cyclone, 0),
            0
        );
        // "the same name as the exiled card" is the card the first paragraph
        // chose and exiled, not the card searched for.
        let brain = "Target opponent reveals their hand. You choose a nonland card from it and exile that card.\nDelirium — If there are four or more card types among cards in your graveyard, search that player's graveyard, hand, and library for any number of cards with the same name as the exiled card, exile those cards, then that player shuffles.";
        assert_eq!(itself("Pick the Brain", "Sorcery", brain, 1), 0);
        // Inside an amount `Itself` is the object the amount is worked out
        // for, so "each other creature with the same name as that creature"
        // and "each other creature that shares a creature type with it"
        // compare two objects.
        let mirror = "The \"legend rule\" doesn't apply to permanents you control.\nEach legendary creature you control gets +1/+1.\nEach nontoken creature you control gets +1/+1 for each other creature you control with the same name as that creature.";
        assert_eq!(itself("Mirror Box", "Artifact", mirror, 2), 0);
        let coat = "Each creature gets +1/+1 for each other creature on the battlefield that shares at least one creature type with it.";
        assert_eq!(itself("Coat of Arms", "Artifact", coat, 0), 0);
    }

    #[test]
    fn a_binder_chosen_by_x_outside_its_where_is_flagged() {
        let kind = Kind::WhereXBinderOutside;
        // Up to X targets are bound as the ability is put on the stack, so
        // the X is the whole ability's, around the `Let`.
        let giga = "When this creature enters, it deals X damage divided as you choose among up to X target creatures, where X is its power. Each of those creatures deals damage equal to its power to this creature.";
        assert_eq!(
            count(kind, "Ravenous Gigantotherium", "Creature", giga, 0),
            0
        );
        // The tree before b86: the `Where` defining X only inside its effect.
        let Ability::Where { x, ability } = read("Ravenous Gigantotherium", "Creature", giga, 0)
        else {
            panic!("an X around the ability");
        };
        let inside = crate::ast::where_inside(&x, &ability);
        let flagged = lint(&inside, Context::default());
        assert_eq!(flagged.iter().filter(|k| **k == kind).count(), 1);
        // Near miss: the binder chosen by X inside the `Where`.
        let rotisserie = "Whenever this creature deals combat damage to a player, put a skewer counter on this creature. Then you may sacrifice it. If you do, exile the top X cards of your library, where X is the number of skewer counters on this creature. You may play those cards this turn.";
        assert_eq!(
            count(kind, "Rotisserie Elemental", "Creature", rotisserie, 0),
            0
        );
        // Near miss: an X the mana cost defines, with no `Where`.
        let x = "Exile up to X target creatures. Return them to the battlefield at the beginning of the next end step.";
        assert_eq!(count(kind, "Some Card", "Sorcery", x, 0), 0);
    }

    fn pass_outside(a: &Ability) -> usize {
        lint(a, Context::default())
            .into_iter()
            .filter(|k| *k == Kind::PassBinderOutside)
            .count()
    }

    fn introduced(i: u8) -> Objects {
        objects(Quant::Introduced(i), vec![], None, vec![])
    }

    const METEOR: &str = "Ultimate Magic: Meteor deals 7 damage to each creature. If this spell was cast from exile, for each opponent, choose an artifact or land that player controls. Destroy the chosen permanents.\nForetell {5}{R} (During your turn, you may pay {2} and exile this card from your hand face down. Cast it on a later turn for its foretell cost.)";

    const NIHILOOR: &str = "When Nihiloor enters, for each opponent, tap up to one untapped creature you control. When you do, gain control of target creature that player controls with power less than or equal to the tapped creature's power for as long as you control Nihiloor.\nWhenever you attack with a creature an opponent owns, you gain 2 life and that player loses 2 life.";

    /// Meteor before 5ab8b303: the pass's "artifact or land that player
    /// controls" bound in place of the pile around the `If`, so one
    /// permanent is chosen for every opponent.
    fn meteor_before(mut a: Ability) -> Ability {
        let Some(Effect::With { bind, then }) = effects(&mut a).get_mut(1) else {
            panic!("Meteor's second effect is no With");
        };
        let Effect::If { then: inner, .. } = &mut then[0] else {
            panic!("the With starts with no If");
        };
        let Effect::ForEach { then: body, .. } = &mut inner[0] else {
            panic!("the If holds no ForEach");
        };
        let Effect::Choose(Choice::Objects(chosen)) = &mut body[0] else {
            panic!("the pass chooses nothing");
        };
        // Inside the pass the loop's own binder is 0, so the With's is 1.
        bind[0] = std::mem::replace(chosen, introduced(1));
        a
    }

    /// Nihiloor before 5ab8b303: the tapped creature bound around the
    /// loop, the "When you do" after it.
    fn nihiloor_before(mut a: Ability) -> Ability {
        let es = effects(&mut a);
        let Some(Effect::ForEach { order, each, then }) = es.pop() else {
            panic!("Nihiloor's trigger is no ForEach");
        };
        let [Effect::With { bind, then: inner }] = <[Effect; 1]>::try_from(then).ok().unwrap()
        else {
            panic!("the pass is no With");
        };
        let mut inner = inner.into_iter();
        let mut tap = inner.next().expect("the pass taps");
        let Effect::Tap(o) = &mut tap else {
            panic!("the pass's first effect is no Tap");
        };
        *o = introduced(1);
        let mut outer = vec![Effect::ForEach {
            order,
            each,
            then: vec![tap],
        }];
        outer.extend(inner);
        es.push(Effect::With { bind, then: outer });
        a
    }

    #[test]
    fn a_passs_own_object_bound_outside_the_loop_is_flagged() {
        let meteor = read("Ultimate Magic: Meteor", "Sorcery", METEOR, 0);
        assert_eq!(pass_outside(&meteor), 0, "{meteor:?}");
        let before = meteor_before(meteor);
        assert_eq!(pass_outside(&before), 1, "{before:?}");
        let nihiloor = read("Nihiloor", "Legendary Creature — Horror", NIHILOOR, 0);
        assert_eq!(pass_outside(&nihiloor), 0, "{nihiloor:?}");
        let before = nihiloor_before(nihiloor);
        assert_eq!(pass_outside(&before), 1, "{before:?}");
        // "that type" of each card type, read once for all of them.
        let atraxa = "When Atraxa enters, reveal the top ten cards of your library. For each card type, you may put a card of that type from among the revealed cards into your hand. Put the rest on the bottom of your library in a random order.";
        let atraxa = read(
            "Atraxa, Grand Unifier",
            "Legendary Creature — Phyrexian Angel",
            atraxa,
            0,
        );
        assert_eq!(pass_outside(&atraxa), 0, "{atraxa:?}");
        let before = atraxa_before(atraxa);
        assert_eq!(pass_outside(&before), 1, "{before:?}");
    }

    /// Atraxa before b72: one card bound around `ForEachCardType` for
    /// every card type, "the rest" that card's rest.
    fn atraxa_before(mut a: Ability) -> Ability {
        let Some(Effect::With { then, .. }) = effects(&mut a).get_mut(0) else {
            panic!("Atraxa's trigger is no With");
        };
        let Some(Effect::With { bind, then: inner }) = then.get_mut(1) else {
            panic!("the reveal is followed by no pile");
        };
        let Effect::ForEachCardType(body) = &mut inner[0] else {
            panic!("the pile holds no ForEachCardType");
        };
        let Effect::May { then: may, .. } = &mut body[0] else {
            panic!("the pass is no May");
        };
        let Effect::Move { what, .. } = &mut may[0] else {
            panic!("the pass moves nothing");
        };
        // No loop binder inside the pass, so the With's is 0.
        bind[0] = std::mem::replace(what, introduced(0));
        a
    }

    #[test]
    fn a_target_the_loop_uses_in_every_pass_is_not_flagged() {
        // The target is chosen once and deals damage in every pass: its
        // words say no pass.
        let a = read(
            "Test",
            "Sorcery",
            "For each opponent, target creature you control deals 1 damage to that player. Untap that creature.",
            0,
        );
        let sites: Vec<_> = crate::binders::bindings(&a)
            .binders
            .iter()
            .map(|i| i.site)
            .collect();
        assert_eq!(
            sites,
            [
                crate::binders::SiteKind::Let,
                crate::binders::SiteKind::Each
            ],
            "{a:?}"
        );
        assert_eq!(pass_outside(&a), 0, "{a:?}");
        // "that player" said in the pass of the loop the binder is inside.
        let a = read(
            "Test",
            "Sorcery",
            "For each opponent, search that player's library for a card and exile it. Then that player shuffles.",
            0,
        );
        assert_eq!(pass_outside(&a), 0, "{a:?}");
    }

    #[test]
    fn a_loop_around_one_life_gain_is_a_per_pass_event() {
        let per_pass = |text: &str| {
            lint(&read("Test", "Sorcery", text, 0), Context::default())
                .into_iter()
                .filter(|k| *k == Kind::PerPassEvent)
                .count()
        };
        // Five life has no product in the tree, so the loop stays.
        assert_eq!(
            per_pass("You gain 5 life for each creature you control."),
            1
        );
        assert_eq!(
            per_pass("You gain 2 life for each creature you control."),
            0
        );
        // Near miss: a draw is a card at a time, a loop by right.
        assert_eq!(per_pass("Draw a card for each creature you control."), 0);
    }

    fn restates_partial(a: &Ability) -> usize {
        lint(a, Context::default())
            .into_iter()
            .filter(|k| *k == Kind::InsteadRestatesPartial)
            .count()
    }

    const CAREFUL: &str = "Target player draws four cards, then discards three cards. If you cast this spell during your main phase, instead that player draws four cards, then discards two cards.";

    const GROW: &str = "Search your library for a basic land card, put it onto the battlefield, then shuffle. If this spell was kicked, instead search your library for two basic land cards, put them onto the battlefield, then shuffle.";

    /// Grow from the Ashes before b73: the restating `Instead` inside the
    /// first search's `With`, after its three instructions, where it
    /// replaced only the shuffle.
    fn grow_before(mut a: Ability) -> Ability {
        let es = effects(&mut a);
        let Some(Effect::Instead { cond, then: again }) = es.pop() else {
            panic!("Grow from the Ashes ends in no Instead");
        };
        let Some(Effect::With { then, .. }) = es.last_mut() else {
            panic!("the Instead follows no With");
        };
        then.push(Effect::Instead { cond, then: again });
        a
    }

    /// Careful Consideration before b75: the restated draw and discard
    /// siblings of the `Instead`, no `Run` around them.
    fn careful_before(mut a: Ability) -> Ability {
        let es = effects(&mut a);
        let Some(Effect::Run(run)) = es.first().cloned() else {
            panic!("Careful Consideration starts with no Run: {es:?}");
        };
        es.splice(0..1, run);
        a
    }

    /// [instead-restates]: an `Instead` that says the instructions before
    /// it again in their order replaces them together, through a `Run`.
    /// Said in another order it restates nothing, and stays after them.
    #[test]
    fn a_restated_run_goes_in_one_run_only_in_its_own_order() {
        let a = read("Careful Consideration", "Instant", CAREFUL, 0);
        assert!(
            matches!(&effects(&mut a.clone())[..], [Effect::Run(r), Effect::Instead { then, .. }] if r.len() == 2 && then.len() == 2),
            "{a:?}"
        );
        let a = read(
            "Test",
            "Instant",
            "Target player draws four cards, then discards three cards. If you cast this spell during your main phase, instead that player discards two cards, then draws four cards.",
            0,
        );
        assert!(!format!("{a:?}").contains("Run("), "{a:?}");
        assert!(format!("{a:?}").contains("Instead {"), "{a:?}");
    }

    #[test]
    fn an_instead_restating_two_instructions_it_stands_after_is_flagged() {
        let careful = read("Careful Consideration", "Instant", CAREFUL, 0);
        assert_eq!(restates_partial(&careful), 0, "{careful:?}");
        let before = careful_before(careful);
        assert_eq!(restates_partial(&before), 1, "{before:?}");
        let grow = read("Grow from the Ashes", "Sorcery", GROW, 0);
        assert_eq!(restates_partial(&grow), 0, "{grow:?}");
        let before = grow_before(grow);
        assert_eq!(restates_partial(&before), 1, "{before:?}");
    }

    #[test]
    fn an_instead_replacing_the_one_instruction_before_it_is_not_flagged() {
        // The ordinary "… instead": one verb said again.
        let a = read(
            "Test",
            "Sorcery",
            "Draw a card, then discard a card. If you control a Wizard, instead discard two cards.",
            0,
        );
        assert!(format!("{a:?}").contains("Instead {"), "{a:?}");
        assert_eq!(restates_partial(&a), 0, "{a:?}");
        // Kirtar's Wrath's shape in one ability: the replacement says the
        // destroy again and adds the tokens, so it restates only the one
        // instruction before it.
        let a = read(
            "Test",
            "Sorcery",
            "Destroy all creatures. If you control a Wizard, instead destroy all creatures, then create two 1/1 white Spirit creature tokens with flying.",
            0,
        );
        assert!(format!("{a:?}").contains("Instead {"), "{a:?}");
        assert_eq!(restates_partial(&a), 0, "{a:?}");
    }
}
