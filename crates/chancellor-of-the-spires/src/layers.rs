//! CR 613: what every object on the battlefield is, after every continuous
//! effect and counter.
//!
//! Within a layer the effects apply one at a time, each to what the effects
//! before it left, and after each the order of the rest is decided again
//! (CR 613.8c). That fold is Rust: as one Datalog program, an effect that
//! removes what a later effect's filter reads is negation through
//! recursion, which ascent can't stratify. What applies next is ascent:
//! dependency (CR 613.8a), loops (CR 613.8b) and timestamps (CR 613.7).

use std::collections::{BTreeMap, BTreeSet};

use ascent::aggregators::min;
use ascent::ascent_run;

use crate::model::{
    pt, Ability, CardType, Chars, Condition, Counter, Defined, DefinedCount, Layer, ObjectId, Op,
    Seen, State, StaticAbility, StaticId, Subtype, Timestamp,
};

/// A continuous effect: a static ability of one object (CR 611.3), or what
/// a resolved spell or ability left (CR 611.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    Static(ObjectId, StaticId),
    Resolved(usize),
}

/// Every object's characteristics after the layers. A noncreature has no
/// power and toughness, whatever is printed on it (CR 208.3).
///
/// Memoized on the whole state's hash, not a version the game bumps, so no
/// mutation can forget to invalidate it: the game reads the layers dozens
/// of times between changes, and a tap changes the key without changing the
/// answer only at the cost of one recompute.
pub fn characteristics(state: &State) -> BTreeMap<ObjectId, Chars> {
    memoized(state.clone())
}

#[comemo::memoize]
fn memoized(state: State) -> BTreeMap<ObjectId, Chars> {
    let state = &state;
    let mut run = Run {
        state,
        now: state
            .objects
            .iter()
            .map(|(id, o)| (*id, o.printed.clone()))
            .collect(),
        started: BTreeMap::new(),
    };
    for layer in Layer::ALL {
        let mut pending = run.candidates(layer);
        // CR 613.1f, 613.7c: keyword counters are layer 6, each kind in the
        // order of its last counter's timestamp among the effects there, so
        // a double strike counter put on after an effect removing all
        // abilities still grants double strike.
        let mut counted = BTreeSet::new();
        while let Some(next) = run.next(layer, &pending) {
            pending.remove(&next);
            if layer == Layer::Ability {
                run.keyword_counters(Some(run.timestamp(next)), &mut counted);
            }
            run.apply(layer, next);
        }
        if layer == Layer::Ability {
            run.keyword_counters(None, &mut counted);
        }
        if layer == Layer::Type {
            run.intrinsic();
        }
        if layer == Layer::ModifyPt {
            run.counters();
        }
    }
    for c in run.now.values_mut() {
        if !c.is(CardType::Creature) {
            c.pt = None;
        }
    }
    run.now
}

struct Run<'a> {
    state: &'a State,
    now: BTreeMap<ObjectId, Chars>,
    /// Each effect that has begun to apply, and the set it applies to from
    /// then on, in every later layer, even if the ability generating it is
    /// removed (CR 613.6).
    started: BTreeMap<Effect, BTreeSet<ObjectId>>,
}

impl Run<'_> {
    fn ops(&self, e: Effect) -> &[Op] {
        match e {
            Effect::Static(_, s) => &self.state.statics[&s].ops,
            Effect::Resolved(i) => &self.state.resolved[i].ops,
        }
    }

    fn has_part_in(&self, e: Effect, layer: Layer) -> bool {
        self.ops(e).iter().any(|op| op.layer() == layer)
    }

    fn timestamp(&self, e: Effect) -> Timestamp {
        match e {
            // CR 613.7a, without abilities granted by a later effect.
            Effect::Static(o, _) => match self.state.graveyard_sources.get(&o) {
                Some(g) => g.timestamp,
                None => self.state.objects[&o].timestamp,
            },
            Effect::Resolved(i) => self.state.resolved[i].timestamp,
        }
    }

    /// A static's source as its abilities read it: a permanent as the
    /// layers have made it so far, or a card in a graveyard as it is
    /// printed: the engine's continuous effects reach only the
    /// battlefield, so none changes it.
    fn source_chars<'b>(
        &'b self,
        source: ObjectId,
        now: &'b BTreeMap<ObjectId, Chars>,
    ) -> &'b Chars {
        match self.state.graveyard_sources.get(&source) {
            Some(g) => &g.printed,
            None => &now[&source],
        }
    }

    /// `id` as a static of `source` sees it. A card in a graveyard is
    /// attached to nothing and chose no type (CR 400.7: it is a new
    /// object there).
    fn seen<'b>(
        &'b self,
        id: ObjectId,
        chars: &'b Chars,
        source: ObjectId,
        source_chars: &'b Chars,
    ) -> Seen<'b> {
        let object = self.state.objects.get(&source);
        Seen {
            id,
            chars,
            source,
            source_chars,
            source_attached_to: object.and_then(|o| o.attached_to),
            source_chosen: object.and_then(|o| o.chosen_type.as_ref()),
            token: self.state.objects[&id].token,
            counters: &self.state.objects[&id].counters,
            tapped: None,
            attacking: self.state.attacking.contains(&id),
            blocking: self.state.blocking.contains(&id),
            // Whom an attacker attacks isn't kept beside the layers; only
            // provoke's target, which the game checks, says "defending
            // player".
            source_defending: None,
        }
    }

    /// The effects that may apply in this layer: those already applying,
    /// every resolved one, and the static abilities objects have now.
    fn candidates(&self, layer: Layer) -> BTreeSet<Effect> {
        let statics = self.now.iter().flat_map(|(o, c)| {
            c.abilities.iter().filter_map(move |a| match a {
                Ability::Static(s) => Some(Effect::Static(*o, *s)),
                Ability::Keyword(_)
                | Ability::Unread(_)
                | Ability::Intrinsic(_)
                | Ability::Granted { .. } => None,
            })
        });
        let in_graveyards = self.state.graveyard_sources.iter().flat_map(|(o, g)| {
            g.printed.abilities.iter().filter_map(move |a| match a {
                Ability::Static(s) => Some(Effect::Static(*o, *s)),
                Ability::Keyword(_)
                | Ability::Unread(_)
                | Ability::Intrinsic(_)
                | Ability::Granted { .. } => None,
            })
        });
        let resolved = (0..self.state.resolved.len()).map(Effect::Resolved);
        statics
            .chain(in_graveyards)
            .chain(resolved)
            .chain(self.started.keys().copied())
            .filter(|e| self.has_part_in(*e, layer))
            .collect()
    }

    /// A static ability's effect exists while its object has the ability
    /// and its condition holds, read from what the layers have made of
    /// the battlefield so far (CR 611.3a, 613).
    fn exists(&self, e: Effect, now: &BTreeMap<ObjectId, Chars>) -> bool {
        match e {
            Effect::Static(o, s) => {
                self.source_chars(o, now)
                    .abilities
                    .contains(&Ability::Static(s))
                    && self.state.statics[&s]
                        .condition
                        .as_ref()
                        .is_none_or(|c| self.holds(c, s, o, now))
            }
            Effect::Resolved(_) => true,
        }
    }

    /// "As long as you control a Mountain": counted among the permanents
    /// the source's controller controls.
    fn holds(
        &self,
        cond: &Condition,
        s: StaticId,
        source: ObjectId,
        now: &BTreeMap<ObjectId, Chars>,
    ) -> bool {
        let source_chars = self.source_chars(source, now);
        let cond = match cond {
            Condition::ThisTurn(_) => {
                return self
                    .state
                    .this_turn
                    .get(&(s, source))
                    .expect("the game reads every such static (`Game::read_this_turn`)")
                    .contains(&source_chars.controller)
            }
            Condition::YouControl(c) => c,
            Condition::OpponentControlsOne(any_of) => {
                return now.iter().any(|(id, c)| {
                    c.controller != source_chars.controller
                        && any_of
                            .iter()
                            .any(|f| f.matches(&self.seen(*id, c, source, source_chars)))
                })
            }
            Condition::YourTurn => return self.state.active == Some(source_chars.controller),
            Condition::EnteredThisTurn => return self.state.entered_this_turn.contains(&source),
            Condition::MaxSpeed => return self.state.max_speed.contains(&source_chars.controller),
            Condition::GainedLifeThisTurn => {
                return self
                    .state
                    .gained_life_this_turn
                    .contains(&source_chars.controller)
            }
            Condition::LifeAboveStart(n) => {
                return self
                    .state
                    .life_above_start
                    .get(&source_chars.controller)
                    .map(|d| *d >= i64::from(*n))
                    .expect("every player's life is set (`Game::layer_state`)")
            }
            // A life total may be below 0, and is compared as it is (CR
            // 107.1b, 704.5a).
            Condition::Life(count) => {
                let life = *self
                    .state
                    .life
                    .get(&source_chars.controller)
                    .expect("every player's life is set (`Game::layer_state`)");
                return match *count {
                    crate::model::Count::AtLeast(k) => life >= i64::from(k),
                    crate::model::Count::AtMost(k) => life <= i64::from(k),
                };
            }
            Condition::CountersOnItself(kind, count) => {
                return count.holds(
                    self.state.objects[&source]
                        .counters
                        .get(kind)
                        .copied()
                        .unwrap_or(0),
                )
            }
            Condition::ExiledWithItself(count) => {
                return count.holds(self.state.exiled_with.get(&source).copied().unwrap_or(0))
            }
            Condition::OpponentCardsInGraveyard(k) => {
                return self
                    .state
                    .graveyards
                    .iter()
                    .any(|(q, n)| *q != source_chars.controller && *n >= *k)
            }
            Condition::CardsInYourGraveyard(count) => {
                return count.holds(
                    self.state
                        .graveyards
                        .get(&source_chars.controller)
                        .copied()
                        .unwrap_or(0),
                )
            }
        };
        let n = now
            .iter()
            .filter(|(id, c)| {
                c.controller == source_chars.controller
                    && cond
                        .any_of
                        .iter()
                        .any(|f| f.matches(&self.seen(**id, c, source, source_chars)))
            })
            .count();
        cond.count.holds(n as u32)
    }

    fn matches(
        &self,
        ability: &StaticAbility,
        source: ObjectId,
        id: ObjectId,
        chars: &Chars,
        source_chars: &Chars,
    ) -> bool {
        ability
            .filter
            .matches(&self.seen(id, chars, source, source_chars))
    }

    /// What the effect applies to: the set it began with, or for one that
    /// hasn't begun, what its filter matches now.
    /// An object that has left the battlefield is gone, and a new object
    /// is never in a set fixed before it arrived (CR 400.7, 611.2c).
    fn affects(&self, e: Effect, now: &BTreeMap<ObjectId, Chars>) -> BTreeSet<ObjectId> {
        let here = |set: &BTreeSet<ObjectId>| -> BTreeSet<ObjectId> {
            set.iter()
                .copied()
                .filter(|o| now.contains_key(o))
                .collect()
        };
        if let Some(set) = self.started.get(&e) {
            return here(set);
        }
        if !self.exists(e, now) {
            return BTreeSet::new();
        }
        match e {
            Effect::Resolved(i) => here(&self.state.resolved[i].affects),
            Effect::Static(source, s) => now
                .iter()
                .filter(|(id, c)| {
                    self.matches(
                        &self.state.statics[&s],
                        source,
                        **id,
                        c,
                        self.source_chars(source, now),
                    )
                })
                .map(|(id, _)| *id)
                .collect(),
        }
    }

    /// The effect's parts in this layer applied alone to what it affects
    /// now: the objects it would change, as they would be.
    fn alone(&self, layer: Layer, e: Effect) -> BTreeMap<ObjectId, Chars> {
        self.affects(e, &self.now)
            .into_iter()
            .filter_map(|o| {
                let mut c = self.now[&o].clone();
                for op in self.ops(e).iter().filter(|op| op.layer() == layer) {
                    let source = match e {
                        Effect::Static(s, _) => {
                            Some((s, self.source_chars(s, &self.now).controller))
                        }
                        Effect::Resolved(_) => None,
                    };
                    op.apply(&mut c, &self.state.objects[&o].printed, source);
                }
                (c != self.now[&o]).then_some((o, c))
            })
            .collect()
    }

    /// CR 613.8a, for an effect `b` that hasn't begun: would applying `a`
    /// change `b`'s existence, whether `b` applies to `o`, or what it does? A resolved
    /// effect's set was fixed as it began, so only a static can depend.
    fn depends(&self, b: Effect, o: ObjectId, after_a: &Chars) -> bool {
        let Effect::Static(source, s) = b else {
            return false;
        };
        let before = &self.now[&o];
        if o == source
            && before.abilities.contains(&Ability::Static(s))
            && !after_a.abilities.contains(&Ability::Static(s))
        {
            return true;
        }
        let ability = &self.state.statics[&s];
        if let Some(cond) = &ability.condition {
            let mut after = self.now.clone();
            after.insert(o, after_a.clone());
            if self.holds(cond, s, source, &self.now) != self.holds(cond, s, source, &after) {
                return true;
            }
        }
        // Or what it does: "you control enchanted land" gives its source's
        // controller, which a change of the source's control changes.
        if o == source
            && before.controller != after_a.controller
            && ability.ops.contains(&Op::SourceControllerControls)
        {
            return true;
        }
        let source_before = self.source_chars(source, &self.now);
        let source_after = if o == source { after_a } else { source_before };
        self.matches(ability, source, o, before, source_before)
            != self.matches(ability, source, o, after_a, source_after)
    }

    /// Which pending effect applies next.
    fn next(&self, layer: Layer, pending: &BTreeSet<Effect>) -> Option<Effect> {
        if pending.is_empty() {
            return None;
        }
        let alone: BTreeMap<Effect, BTreeMap<ObjectId, Chars>> = pending
            .iter()
            .map(|e| match layer.has_dependencies() {
                true => (*e, self.alone(layer, *e)),
                false => (*e, BTreeMap::new()),
            })
            .collect();
        let changes: Vec<(Effect, ObjectId)> = alone
            .iter()
            .flat_map(|(e, objects)| objects.keys().map(move |o| (*e, *o)))
            .collect();
        let started = &self.started;
        let depends = |b: &Effect, a: &Effect, o: &ObjectId| self.depends(*b, *o, &alone[a][o]);
        let ordered = |e: &Effect| (self.timestamp(*e), *e);

        let program = ascent_run! {
            relation pending(Effect);
            relation unstarted(Effect);
            relation changes(Effect, ObjectId);
            relation dep(Effect, Effect);
            relation reach(Effect, Effect);
            relation waits(Effect);
            relation ready((Timestamp, Effect));
            relation first((Timestamp, Effect));

            pending(*e) <-- for e in pending.iter();
            unstarted(e) <-- pending(e), if !started.contains_key(e);
            changes(*a, *o) <-- for (a, o) in changes.iter();

            // CR 613.8a: b depends on a if applying a would change b's
            // existence or what b applies to. Both are in this layer.
            dep(b, a) <-- changes(a, o), unstarted(b), if a != b, if depends(b, a, o);

            reach(b, a) <-- dep(b, a);
            reach(c, a) <-- dep(c, b), reach(b, a);

            // CR 613.8b: a dependent effect waits for those it depends on,
            // unless they are in a loop, which applies in timestamp order.
            waits(b) <-- dep(b, a), !reach(a, b);

            ready(ordered(e)) <-- pending(e), !waits(e);
            first(m) <-- agg m = min(x) in ready(x);
        };
        program.first.into_iter().next().map(|((_, e),)| e)
    }

    fn apply(&mut self, layer: Layer, e: Effect) {
        let set = self.affects(e, &self.now);
        if !self.exists(e, &self.now) && !self.started.contains_key(&e) {
            return;
        }
        self.started.entry(e).or_insert_with(|| set.clone());
        let ops: Vec<Op> = self
            .ops(e)
            .iter()
            .filter(|op| op.layer() == layer)
            .cloned()
            .collect();
        let source = match e {
            Effect::Static(o, _) => Some(o),
            Effect::Resolved(_) => None,
        };
        // CR 109.5: a static's "you" is its object's controller now, as
        // the effects applied before this one left it.
        let source_controller = source.map(|s| (s, self.source_chars(s, &self.now).controller));
        for o in set {
            // An object that left the battlefield since the effect began
            // is gone, and a new object if it returns (CR 400.7).
            let Some(object) = self.state.objects.get(&o) else {
                continue;
            };
            let printed = &object.printed;
            // Layer 7a's numbers, counted before the object changes.
            let defined: Vec<(Option<i32>, Option<i32>)> = ops
                .iter()
                .filter_map(|op| match op {
                    Op::DefinePt { power, toughness } => {
                        let count = |d: &Option<Defined>| {
                            d.as_ref().map(|d| self.define(d, source.unwrap_or(o)))
                        };
                        Some((count(power), count(toughness)))
                    }
                    _ => None,
                })
                .collect();
            let mut defined = defined.into_iter();
            // Layer 7c's, counted as the layer is reached (CR 613.4c).
            let per: Vec<i32> = ops
                .iter()
                .filter_map(|op| match op {
                    Op::ModifyPtPer { count, .. } => Some(self.define(
                        &Defined {
                            count: count.clone(),
                            plus: 0,
                        },
                        source.unwrap_or(o),
                    )),
                    _ => None,
                })
                .collect();
            let mut per = per.into_iter();
            if let Some(c) = self.now.get_mut(&o) {
                for op in &ops {
                    match op {
                        Op::DefinePt { .. } => {
                            let (power, toughness) = defined.next().expect("counted above");
                            let mut p = c.pt.unwrap_or(pt(0, 0));
                            p.power = power.unwrap_or(p.power);
                            p.toughness = toughness.unwrap_or(p.toughness);
                            c.pt = Some(p);
                        }
                        Op::ModifyPtPer { each, .. } => {
                            let n = per.next().expect("counted above");
                            Op::ModifyPt(pt(each.power * n, each.toughness * n)).apply(
                                c,
                                printed,
                                source_controller,
                            );
                        }
                        _ => op.apply(c, printed, source_controller),
                    }
                }
            }
        }
    }

    /// CR 604.3, 613.4a: what a characteristic-defining ability of
    /// `source` counts, as the layers before 7a left the battlefield.
    fn define(&self, d: &Defined, source: ObjectId) -> i32 {
        let n = match &d.count {
            DefinedCount::Permanents(f) => {
                let Some(source_chars) = self.now.get(&source) else {
                    return d.plus;
                };
                self.now
                    .iter()
                    .filter(|(id, c)| {
                        f.matches(&Seen {
                            id: **id,
                            chars: c,
                            source,
                            source_chars,
                            source_attached_to: self.state.objects[&source].attached_to,
                            source_chosen: self.state.objects[&source].chosen_type.as_ref(),
                            token: self.state.objects[*id].token,
                            counters: &self.state.objects[*id].counters,
                            tapped: None,
                            attacking: self.state.attacking.contains(*id),
                            blocking: self.state.blocking.contains(*id),
                            source_defending: None,
                        })
                    })
                    .count()
            }
            DefinedCount::AttachedToSource(f) => {
                let Some(source_chars) = self.now.get(&source) else {
                    unreachable!("only a permanent's static counts what is attached to it")
                };
                self.now
                    .iter()
                    .filter(|(id, c)| {
                        self.state.objects[*id].attached_to == Some(source)
                            && f.matches(&self.seen(**id, c, source, source_chars))
                    })
                    .count()
            }
            DefinedCount::GraveyardCards(f) => self
                .state
                .graveyard_cards
                .iter()
                .filter(|(_, c)| f.matches_card(c))
                .count(),
            DefinedCount::YourGraveyardCards(f) => {
                // A source in a graveyard has its owner for "you" (CR
                // 109.5).
                let you = match (
                    self.now.get(&source),
                    self.state.graveyard_sources.get(&source),
                ) {
                    (Some(c), _) => c.controller,
                    (None, Some(g)) => g.printed.controller,
                    (None, None) => {
                        unreachable!("a static's source is a permanent or a graveyard card")
                    }
                };
                self.state
                    .graveyard_cards
                    .iter()
                    .filter(|(owner, c)| *owner == you && f.matches_card(c))
                    .count()
            }
            DefinedCount::YourHand => {
                let you = match (
                    self.now.get(&source),
                    self.state.graveyard_sources.get(&source),
                ) {
                    (Some(c), _) => c.controller,
                    (None, Some(g)) => g.printed.controller,
                    (None, None) => {
                        unreachable!("a static's source is a permanent or a graveyard card")
                    }
                };
                *self
                    .state
                    .hands
                    .get(&you)
                    .expect("the game sets every player's hand size as it reads the layers")
                    as usize
            }
            DefinedCount::CountersOnSource(kind) => {
                let Some(o) = self.state.objects.get(&source) else {
                    unreachable!(
                        "only a permanent's static counts counters on itself: a \
                         characteristic-defining one is refused, and so is a graveyard \
                         static's bonus for each"
                    )
                };
                // zero: a permanent with no counter of the kind has none of them
                o.counters.get(kind).copied().unwrap_or(0) as usize
            }
            DefinedCount::GraveyardCardTypes => self
                .state
                .graveyard_cards
                .iter()
                .flat_map(|(_, c)| c.types.iter().copied())
                .collect::<BTreeSet<CardType>>()
                .len(),
        };
        n as i32 + d.plus
    }

    /// A land has a mana ability for each basic land type it has once
    /// layer 4 is done, and none for a type it lost (CR 305.6, 305.7).
    fn intrinsic(&mut self) {
        for c in self.now.values_mut() {
            c.abilities.retain(|a| !matches!(a, Ability::Intrinsic(_)));
            if !c.is(CardType::Land) {
                continue;
            }
            let types: Vec<_> = c
                .subtypes
                .iter()
                .filter_map(|s| match s {
                    Subtype::BasicLand(t) => Some(Ability::Intrinsic(*t)),
                    _ => None,
                })
                .collect();
            c.abilities.extend(types);
        }
    }

    /// Each keyword counter gives its object that keyword (CR 122.1b).
    /// The keyword counters not applied yet whose timestamp is before
    /// `before`, every one left with none.
    fn keyword_counters(
        &mut self,
        before: Option<Timestamp>,
        counted: &mut BTreeSet<(ObjectId, Counter)>,
    ) {
        for (id, o) in &self.state.objects {
            for (kind, stamp) in &o.counter_stamps {
                let Counter::Keyword(k) = kind else { continue };
                if before.is_some_and(|b| *stamp >= b) || counted.contains(&(*id, kind.clone())) {
                    continue;
                }
                counted.insert((*id, kind.clone()));
                if let Some(c) = self.now.get_mut(id) {
                    c.abilities.insert(Ability::Keyword(*k));
                }
            }
        }
    }

    /// Counters are layer 7c too (CR 613.4c), and adding commutes, so
    /// where they fall among 7c's effects doesn't matter.
    fn counters(&mut self) {
        for (id, o) in &self.state.objects {
            let (mut power, mut toughness) = (0, 0);
            for (k, n) in &o.counters {
                let (dp, dt) = match k {
                    Counter::PlusOne => (1, 1),
                    Counter::MinusOne => (-1, -1),
                    Counter::Pt(p, t) => (*p, *t),
                    Counter::Keyword(_) | Counter::Stun | Counter::Named(_) => (0, 0),
                };
                power += dp * *n as i32;
                toughness += dt * *n as i32;
            }
            if let Some(p) = self.now.get_mut(id).and_then(|c| c.pt.as_mut()) {
                p.power += power;
                p.toughness += toughness;
            }
        }
        // CR 122.1j: each hone counter on an Equipment gives the creature
        // it is attached to +1/+0. Only Dwalin's and Sting's put one, both
        // on an Equipment, and nothing moves one, so what is attached is one.
        for o in self.state.objects.values() {
            let hone = o.counters.get(&Counter::named("hone")).copied();
            let (Some(n), Some(to)) = (hone, o.attached_to) else {
                continue;
            };
            if let Some(p) = self.now.get_mut(&to).and_then(|c| c.pt.as_mut()) {
                p.power += n as i32;
            }
        }
    }
}
