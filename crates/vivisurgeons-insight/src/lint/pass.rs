//! `pass-binder-outside`: a binder a loop's pass decides, bound outside
//! the loop ([dig-per-pass]).
//!
//! "For each opponent, gain control of up to one target creature that
//! player controls" (Mass Mutiny) is a target per opponent, and "For each
//! card type, you may put a card of that type from among the revealed
//! cards into your hand" (Atraxa, Grand Unifier) a card per type: "that
//! player" is the pass's player, "that type" the pass's type. A `With` or
//! `Let` around the loop binds one object for every pass, and its "that
//! player" or "that type" names no pass at all. A binder outside a loop
//! whose words don't say the pass ("for each opponent, target creature you
//! control deals 1 damage to that player") is chosen once, and is not
//! flagged; one that is no target and that the pass first says
//! (Nihiloor's "for each opponent, tap up to one untapped creature you
//! control") is the pass's own choice, and is.

use std::collections::BTreeSet;

use crate::ast::*;
use crate::binders::{bindings, count_objects, Bindings, SiteKind};
use crate::walk::{Visitor, Walk};

/// What a loop's pass is, as a binder's description can say it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    /// A player: "that player", "their".
    Player,
    /// A card type: "of that type".
    CardType,
    /// A color: "of that color".
    Color,
    /// One object of the set a binder holds: "For each creature you
    /// control, you may search your library for a creature card with the
    /// same name as that creature" (Doubling Chant) goes over the
    /// creatures' binder, and "that creature" is the pass's.
    Of(usize),
}

/// How many `With` and `Let` binders of a bound tree are a pass's own
/// object but bound outside the loop: their description says the pass of
/// a loop in their scope and they are referred to inside it, or they are
/// no target and no pile and first said inside it.
pub fn count(a: &Ability) -> usize {
    let b = bindings(a);
    let says: Vec<BTreeSet<Pass>> = b
        .binders
        .iter()
        .map(|i| match i.site {
            SiteKind::With | SiteKind::Let => {
                let mut p = passes_said(&i.what);
                let span = i.decl + 1..i.decl + count_objects(&i.what);
                p.extend(
                    b.refs
                        .range(span)
                        .flat_map(|(_, ks)| ks.iter().flatten())
                        .map(|&k| Pass::Of(k)),
                );
                p
            }
            _ => BTreeSet::new(),
        })
        .collect();
    if b.binders.is_empty() {
        return 0;
    }
    let mut v = Find {
        b: &b,
        says: &says,
        decl: 0,
        loops: Vec::new(),
        at: vec![None; b.binders.len()],
        flagged: BTreeSet::new(),
    };
    a.clone().walk(&mut v);
    v.flagged.len()
}

/// The passes a binder's description says by word: "that player" or
/// "their" a player's, "of that type" a card type's, "of that color" a
/// color's.
fn passes_said(o: &Objects) -> BTreeSet<Pass> {
    struct Said(BTreeSet<Pass>);
    impl Visitor for Said {
        fn enter(&mut self, o: &mut Objects) -> bool {
            for p in &o.filter.posts {
                match p {
                    Post::OfThatType => {
                        self.0.insert(Pass::CardType);
                    }
                    Post::OfThatColor => {
                        self.0.insert(Pass::Color);
                    }
                    _ => {}
                }
            }
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            false
        }
        fn player(&mut self, p: &mut Player) {
            if *p == Player::That {
                self.0.insert(Pass::Player);
            }
        }
    }
    let mut s = Said(BTreeSet::new());
    o.clone().walk(&mut s);
    s.0
}

struct Find<'a> {
    b: &'a Bindings,
    /// By binder: the passes its description says.
    says: &'a [BTreeSet<Pass>],
    /// Objects met so far in walk order, as `bindings` counts them.
    decl: usize,
    /// The loops the walk is in, outermost first: what each one's pass is,
    /// and the first object of its body (its `each` is said once, before
    /// any pass).
    loops: Vec<(Vec<Pass>, usize)>,
    /// By binder: how many loops were open where it is bound.
    at: Vec<Option<usize>>,
    flagged: BTreeSet<usize>,
}

impl Find<'_> {
    /// What a loop's each pass is; `None` if `e` is no loop.
    fn passes(&self, e: &Effect) -> Option<Vec<Pass>> {
        match e {
            Effect::ForEach { each, .. } => {
                let mut p: Vec<Pass> = self
                    .b
                    .refs
                    .get(&self.decl)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|&k| Pass::Of(k))
                    .collect();
                if matches!(each.filter.kind, Some(Noun::Player | Noun::Opponent)) {
                    p.push(Pass::Player);
                }
                Some(p)
            }
            Effect::ForEachCardType(_) => Some(vec![Pass::CardType]),
            Effect::ForEachColor { .. } => Some(vec![Pass::Color]),
            _ => None,
        }
    }
}

impl Visitor for Find<'_> {
    fn enter(&mut self, _: &mut Objects) -> bool {
        let d = self.decl;
        self.decl += 1;
        if let Some(k) = self.b.binders.iter().position(|i| i.decl == d) {
            self.at[k] = Some(self.loops.len());
        }
        for &k in self.b.refs.get(&d).into_iter().flatten().flatten() {
            let Some(outer) = self.at[k] else { continue };
            // Only the loops opened inside the binder's scope: one it is
            // bound inside already binds it once per pass.
            let inside = self.loops.get(outer..).unwrap_or_default();
            let in_body = |body: usize| d >= body;
            let says_pass = inside
                .iter()
                .any(|(ps, body)| in_body(*body) && ps.iter().any(|p| self.says[k].contains(p)));
            // "For each opponent, tap up to one untapped creature you
            // control" (Nihiloor): what a pass chooses or finds, first said
            // in the pass, is the pass's own whatever its words say. A
            // target is chosen as the ability is put on the stack (CR
            // 601.2c), and a `Made` pile is what every pass made
            // ([pass-pile]).
            let found_in_pass = self.b.binders[k].site == SiteKind::With
                && !matches!(
                    self.b.binders[k].what.quant,
                    Quant::Made | Quant::Target { .. } | Quant::OtherTarget { .. }
                )
                && matches!(
                    self.b.words.get(&d).map(|o| &o.quant),
                    Some(Quant::Introduced(_))
                )
                && inside.iter().any(|(_, body)| in_body(*body));
            if says_pass || found_in_pass {
                self.flagged.insert(k);
            }
        }
        true
    }
    fn ability(&mut self, _: &mut Ability) -> bool {
        true
    }
    fn effect(&mut self, e: &mut Effect) {
        let Some(ps) = self.passes(e) else { return };
        let each = match e {
            Effect::ForEach { each, .. } => count_objects(each),
            Effect::ForEachColor { among, .. } => count_objects(among),
            _ => 0,
        };
        self.loops.push((ps, self.decl + each));
    }
    fn effect_done(&mut self, e: &mut Effect) {
        if matches!(
            e,
            Effect::ForEach { .. } | Effect::ForEachCardType(_) | Effect::ForEachColor { .. }
        ) {
            self.loops.pop();
        }
    }
}
