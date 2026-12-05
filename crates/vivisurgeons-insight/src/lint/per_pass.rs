//! `per-pass-event`: a trailing `ForEach`, or a `Repeat`, whose one clause
//! is a life gain, a life loss, a token creation, a counter placement or
//! removal, damage, a mill or a discard ([for-each-is-the-amount]).
//!
//! "You gain 1 life for each creature you control" is one life gain of
//! that many (the Ajani's Pridemate ruling: life gained "for each" of
//! something is one event), and the parser folds the count into the
//! verb's own amount. A loop around one such verb would say one event per
//! thing counted, so a lifegain or counter trigger would see many. What is
//! left in that shape is a verb whose amount the fold can't scale.

use crate::ast::*;
use crate::walk::{Visitor, Walk};

/// How many trailing `ForEach`s and `Repeat`s of an ability loop over one
/// event-making verb.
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
    fn ability(&mut self, _: &mut Ability) -> bool {
        true
    }
    fn effect(&mut self, e: &mut Effect) {
        if let Effect::ForEach {
            order: ClauseOrder::Trailing,
            then,
            ..
        }
        | Effect::Repeat { then, .. } = e
        {
            if matches!(
                then.as_slice(),
                [Effect::GainLife { .. }
                    | Effect::LoseLife { .. }
                    | Effect::Create { .. }
                    | Effect::CreateNamed { .. }
                    | Effect::PutCounters { .. }
                    | Effect::RemoveCounters { .. }
                    | Effect::Damage { .. }
                    | Effect::Mill { .. }
                    | Effect::Discard { .. }]
            ) {
                self.0 += 1;
            }
        }
    }
}
