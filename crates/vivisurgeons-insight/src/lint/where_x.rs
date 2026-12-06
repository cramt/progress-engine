//! `where-x-binder-outside`: a binder whose own words say an X that a
//! `Where` defines, bound outside every such `Where` ([where-x-binds]).
//!
//! "If you do, exile the top X cards of your library, where X is the number
//! of skewer counters on this creature. You may play those cards this turn"
//! (Rotisserie Elemental): the cards are chosen by X, so the `With` that
//! binds them stands inside the `Where` that says what X is. Bound outside
//! it, the binder's X has no value where the object is fixed. `unbound-x`
//! reads the inlined tree, where each binder is back in place, so it never
//! sees one hoisted out.

use crate::ast::*;
use crate::walk::{Visitor, Walk};

/// How many `With` and `Let` binders of a bound tree say X outside every
/// `Where` of an ability that has one.
pub fn count(a: &Ability) -> usize {
    let mut v = Find {
        wheres: 0,
        any_where: has_where(a),
        flagged: 0,
    };
    a.clone().walk(&mut v);
    v.flagged
}

fn has_where(a: &Ability) -> bool {
    struct Has(bool);
    impl Visitor for Has {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, a: &mut Ability) -> bool {
            self.0 |= matches!(a, Ability::Where { .. });
            true
        }
        fn effect(&mut self, e: &mut Effect) {
            self.0 |= matches!(e, Effect::Where { .. });
        }
        fn statik(&mut self, s: &mut Static) {
            self.0 |= matches!(s, Static::Where { .. });
        }
    }
    let mut h = Has(false);
    a.clone().walk(&mut h);
    h.0
}

struct Find {
    wheres: u32,
    any_where: bool,
    flagged: usize,
}

impl Find {
    fn check(&mut self, bind: &[Objects]) {
        if self.any_where && self.wheres == 0 && bind.iter().any(says_x) {
            self.flagged += 1;
        }
    }
}

impl Visitor for Find {
    fn enter(&mut self, _: &mut Objects) -> bool {
        true
    }
    fn ability(&mut self, a: &mut Ability) -> bool {
        match a {
            Ability::Let { bind, .. } => self.check(bind),
            Ability::Where { .. } => self.wheres += 1,
            _ => {}
        }
        true
    }
    fn ability_done(&mut self, a: &mut Ability) {
        if matches!(a, Ability::Where { .. }) {
            self.wheres -= 1;
        }
    }
    fn effect(&mut self, e: &mut Effect) {
        match e {
            Effect::Where { .. } => self.wheres += 1,
            Effect::With { bind, .. } => self.check(bind),
            _ => {}
        }
    }
    fn effect_done(&mut self, e: &mut Effect) {
        if matches!(e, Effect::Where { .. }) {
            self.wheres -= 1;
        }
    }
    fn statik(&mut self, s: &mut Static) {
        if matches!(s, Static::Where { .. }) {
            self.wheres += 1;
        }
    }
    fn statik_done(&mut self, s: &mut Static) {
        if matches!(s, Static::Where { .. }) {
            self.wheres -= 1;
        }
    }
}
