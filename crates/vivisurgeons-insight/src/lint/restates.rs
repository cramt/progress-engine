//! `instead-restates-partial`: an `Instead` that says several instructions
//! again but stands as a sibling after them, so it replaces only the last
//! ([instead-restates]).
//!
//! "Target player draws four cards, then discards three cards. If you cast
//! this spell during your main phase, instead that player draws four
//! cards, then discards two cards" (Careful Consideration) restates the
//! whole sentence, so the whole sentence is what never happens (CR 614.6).
//! Read `[Draw, Discard, Instead { then: [Draw, Discard] }]`, the `Instead`
//! replaces the `Discard` alone and the player draws eight. A restating
//! `Instead` after a `With` that holds every instruction it says again
//! replaces that `With` whole, which is what `binders` makes of the `With`
//! case, and one after instructions no binder wraps goes after the `Run`
//! the parser puts them in (`parse::restated_run`). What is left is this
//! lint's.
//!
//! "The same instructions" is the same verbs in the same order, each
//! effect's variant, never its arguments: the replacement exists to change
//! them. An `Instead` that says one instruction again (k = 1) is the
//! ordinary "… instead" of the effect before it, and is not flagged.

use std::mem::{discriminant, Discriminant};

use crate::ast::*;
use crate::walk::{Visitor, Walk};

/// How many `Instead`s of an ability restate two or more instructions said
/// just before them in their own list, past the one instruction they
/// replace.
pub fn count(a: &Ability) -> usize {
    let mut v = Find(0);
    a.clone().walk(&mut v);
    v.0
}

struct Find(usize);

impl Visitor for Find {
    fn enter(&mut self, _: &mut Objects) -> bool {
        true
    }
    fn ability(&mut self, a: &mut Ability) -> bool {
        match a {
            Ability::Spell(es)
            | Ability::Activated { effect: es, .. }
            | Ability::Loyalty { effect: es, .. }
            | Ability::Triggered { effect: es, .. }
            | Ability::Spree { effect: es, .. }
            | Ability::PawprintMode { effect: es, .. }
            | Ability::Chapter { effect: es, .. }
            | Ability::DieRow { effect: es, .. } => self.0 += partial(es),
            Ability::Tiered(modes) => {
                self.0 += modes.iter().map(|m| partial(&m.effect)).sum::<usize>()
            }
            _ => {}
        }
        true
    }
    fn effect(&mut self, e: &mut Effect) {
        match e {
            Effect::Modal { modes, .. } => {
                self.0 += modes.iter().map(|m| partial(m)).sum::<usize>();
            }
            // Alternatives, not a sequence: no member comes before another.
            Effect::Or(_) | Effect::PermissionRules { .. } => {}
            Effect::May { then, .. }
            | Effect::IfYouDont(then)
            | Effect::Otherwise(then)
            | Effect::During { then, .. }
            | Effect::Prevent { then, .. }
            | Effect::Delayed { then, .. }
            | Effect::Simultaneously(then)
            | Effect::StartingWith { then, .. }
            | Effect::AnyTime { then, .. }
            | Effect::Where { then, .. }
            | Effect::IfYouDo(then)
            | Effect::With { then, .. }
            | Effect::If { then, .. }
            | Effect::ForEach { then, .. }
            | Effect::ForEachColor { then, .. }
            | Effect::Instead { then, .. }
            | Effect::DelayedWhen { then, .. }
            | Effect::DelayedNext { then, .. }
            | Effect::WhenYouDo(then)
            | Effect::WhenYouDoIf { then, .. }
            | Effect::Labelled { then, .. }
            | Effect::Repeat { then, .. }
            | Effect::Process(then)
            | Effect::Replacement { instead: then, .. }
            | Effect::DelayedWhenever { then, .. }
            | Effect::ForEachCardType(then)
            | Effect::WhenThisWay { then, .. }
            | Effect::NextTime { then, .. }
            | Effect::OnSpend { then, .. } => self.0 += partial(then),
            _ => {}
        }
    }
    fn statik(&mut self, s: &mut Static) {
        if let Static::Replacement { instead, .. } = s {
            self.0 += partial(instead);
        }
    }
}

/// The instruction an effect says, for whether a replacement says it again.
/// Two variants are one verb with another amount: discarding a hand is a
/// discard ("discard a card, then draw a card … instead discard your hand,
/// then draw three cards", Rix Maadi Reveler), and creating "X of those
/// tokens" is a creation the card-level pass makes a `Create` of
/// ([those-tokens-described]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Discard,
    Create,
    Other(Discriminant<Effect>),
}

pub fn verb(e: &Effect) -> Verb {
    match e {
        Effect::Discard { .. } | Effect::DiscardHand(_) => Verb::Discard,
        Effect::Create { .. } | Effect::CreateThose { .. } => Verb::Create,
        e => Verb::Other(discriminant(e)),
    }
}

/// The verbs a list says, in order, a `With` by the verbs it wraps: the
/// binder is no instruction.
fn verbs(es: &[Effect], out: &mut Vec<Verb>) {
    for e in es {
        match e {
            Effect::With { then, .. } => verbs(then, out),
            e => out.push(verb(e)),
        }
    }
}

/// The `Instead`s of one list whose replacement begins by saying again, in
/// order, the verbs of more than the one effect before it: the
/// instructions before it end with its first k >= 2 verbs, and the effect
/// it stands after says fewer than k of them. What the replacement adds
/// after them ("instead destroy all creatures, then create two 1/1 …")
/// is its own.
fn partial(es: &[Effect]) -> usize {
    (1..es.len())
        .filter(|&i| {
            let Effect::Instead { then, .. } = &es[i] else {
                return false;
            };
            let mut again = Vec::new();
            verbs(then, &mut again);
            if again.len() < 2 {
                return false;
            }
            let (mut before, mut last) = (Vec::new(), Vec::new());
            verbs(&es[..i], &mut before);
            verbs(&es[i - 1..i], &mut last);
            (last.len() + 1..=again.len()).any(|k| k >= 2 && before.ends_with(&again[..k]))
        })
        .count()
}
