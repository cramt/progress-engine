//! The turn's structure: the phases and steps still to come in it, the
//! extra turns waiting to be taken, and the skips owed (CR 500.1,
//! 500.7–500.11, 614.10). Effects insert into it; nothing walks a fixed
//! sequence.

use super::Step;
use crate::lower::Skippable;
use crate::model::PlayerId;
use imbl::Vector;

/// CR 500.1: the five kinds of phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseKind {
    Beginning,
    PrecombatMain,
    Combat,
    PostcombatMain,
    Ending,
}

impl PhaseKind {
    /// Its steps in order (CR 501.1, 506.1, 512.1), the main phases having
    /// none but themselves. The combat steps CR 508.8 and 510.4 leave out
    /// are left out as each would begin, by what the combat holds then.
    fn steps(self) -> Vector<Step> {
        match self {
            PhaseKind::Beginning => [Step::Untap, Step::Upkeep, Step::Draw]
                .into_iter()
                .collect(),
            PhaseKind::PrecombatMain => Vector::unit(Step::PrecombatMain),
            PhaseKind::Combat => [
                Step::BeginningOfCombat,
                Step::DeclareAttackers,
                Step::DeclareBlockers,
                Step::FirstStrikeDamage,
                Step::CombatDamage,
                Step::EndOfCombat,
            ]
            .into_iter()
            .collect(),
            PhaseKind::PostcombatMain => Vector::unit(Step::PostcombatMain),
            PhaseKind::Ending => [Step::End, Step::Cleanup].into_iter().collect(),
        }
    }

    pub fn is_main(self) -> bool {
        matches!(self, PhaseKind::PrecombatMain | PhaseKind::PostcombatMain)
    }
}

/// A phase to come and the steps it will have.
#[derive(Clone, Debug)]
struct Planned {
    kind: PhaseKind,
    steps: Vector<Step>,
}

/// Why a step is left out as it would begin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// A rule leaves it out: no attackers, no first strike (CR 508.8,
    /// 510.4), the starting player's first draw (CR 103.8a).
    ByRule,
    /// A skip effect does, a replacement (CR 614.10).
    BySkip,
}

/// The skip that a step can be skipped by.
fn skippable(s: Step) -> Option<Skippable> {
    match s {
        Step::Untap => Some(Skippable::UntapStep),
        Step::Upkeep => Some(Skippable::UpkeepStep),
        Step::Draw => Some(Skippable::DrawStep),
        _ => None,
    }
}

/// The current turn and those after it, as far as effects have said.
#[derive(Clone, Debug)]
pub struct Turns {
    /// The kind of phase the current step is in.
    current: PhaseKind,
    /// The rest of the current phase's steps, the front next.
    rest: Vector<Step>,
    /// The phases still to come this turn after the current one, the front
    /// next.
    later: Vector<Planned>,
    /// The main phases begun this turn, which "second main phase" counts
    /// (CR 505.1b).
    mains: u32,
    /// The extra turns to be taken before the turn order resumes, the
    /// front next (CR 500.7).
    extra: Vector<PlayerId>,
    /// Whose regular turn the current one is, or follows: the turn order
    /// resumes after them once the extra turns are taken.
    regular: PlayerId,
    /// Each skip effect still waiting, by the player it makes skip and
    /// what (CR 614.10a): two effects skip two occurrences.
    skips: Vector<(PlayerId, Skippable)>,
}

impl Turns {
    /// Before the first turn, the starting player's next.
    pub fn new(starting: PlayerId) -> Turns {
        Turns {
            current: PhaseKind::Ending,
            rest: Vector::new(),
            later: Vector::new(),
            mains: 0,
            extra: Vector::new(),
            regular: starting,
            skips: Vector::new(),
        }
    }

    fn planned(kind: PhaseKind) -> Planned {
        Planned {
            kind,
            steps: kind.steps(),
        }
    }

    /// The turn after this one: the most recently added extra turn, or
    /// else the regular turn after the last regular one, `next_in_order`
    /// naming who that is and passing over players who have left (CR
    /// 500.7, 800.4k). A turn skipped is proceeded past as though it
    /// didn't exist (CR 500.11, 614.10), and so is an extra turn of a
    /// player who has left since it was added, whom `left` names.
    pub fn next_turn(
        &mut self,
        mut next_in_order: impl FnMut(PlayerId) -> PlayerId,
        left: impl Fn(PlayerId) -> bool,
    ) -> PlayerId {
        // Each pass but the last takes an extra turn or a skip away, so
        // this ends.
        loop {
            let p = match self.extra.pop_front() {
                Some(p) if left(p) => continue,
                Some(p) => p,
                None => {
                    self.regular = next_in_order(self.regular);
                    self.regular
                }
            };
            if !self.skip(p, Skippable::Turn) {
                return p;
            }
        }
    }

    /// Begin a turn of the five phases (CR 500.1).
    pub fn begin_turn(&mut self) {
        self.mains = 0;
        self.rest = Vector::new();
        self.later = [
            PhaseKind::Beginning,
            PhaseKind::PrecombatMain,
            PhaseKind::Combat,
            PhaseKind::PostcombatMain,
            PhaseKind::Ending,
        ]
        .into_iter()
        .map(Turns::planned)
        .collect();
    }

    /// The next step of the turn, in the next phase once this one's are
    /// done; `Ok(None)` once the turn's are. `left_out` says why a step is
    /// left out as it would begin, if it is. A skip `active` owes is spent
    /// on the first occurrence it names that isn't left out already (CR
    /// 614.10a); where another skip effect leaves it out, which of the two
    /// applies is `active`'s choice (CR 616.1e), which isn't asked, so
    /// that step is the error.
    pub fn next_step(
        &mut self,
        active: PlayerId,
        mut left_out: impl FnMut(Step) -> Option<LeftOut>,
    ) -> Result<Option<Step>, Step> {
        loop {
            match self.rest.pop_front() {
                Some(s) => {
                    let owes = skippable(s).filter(|k| self.skips.contains(&(active, *k)));
                    match (left_out(s), owes) {
                        (Some(LeftOut::BySkip), Some(_)) => return Err(s),
                        (Some(_), _) => continue,
                        (None, Some(k)) => {
                            self.skip(active, k);
                            continue;
                        }
                        (None, None) => return Ok(Some(s)),
                    }
                }
                None => {
                    let Some(phase) = self.later.pop_front() else {
                        return Ok(None);
                    };
                    if phase.kind == PhaseKind::Combat && self.skip(active, Skippable::CombatPhase)
                    {
                        continue;
                    }
                    if phase.kind.is_main() {
                        self.mains += 1;
                    }
                    self.current = phase.kind;
                    self.rest = phase.steps;
                }
            }
        }
    }

    /// Spend a skip `p` owes of `what`, if they owe one.
    fn skip(&mut self, p: PlayerId, what: Skippable) -> bool {
        match self.skips.iter().position(|s| *s == (p, what)) {
            Some(k) => {
                self.skips.remove(k);
                true
            }
            None => false,
        }
    }

    /// CR 500.7: `p` takes an extra turn directly after this one, taken
    /// before any added earlier.
    pub fn add_turn(&mut self, p: PlayerId) {
        self.extra.push_front(p);
    }

    /// CR 500.8: phases added directly after the current one, in the order
    /// given, before any added after it earlier. An added main phase is a
    /// postcombat one (CR 505.1a).
    pub fn add_phases(&mut self, kinds: &[PhaseKind]) {
        for k in kinds.iter().rev() {
            self.later.push_front(Turns::planned(*k));
        }
    }

    /// CR 500.10, Obeka's "you get that many additional upkeep steps
    /// after this phase": a phase of the kind that holds `step` added
    /// after the current one, its other steps skipped (CR 500.11), for
    /// each of `n`; none in a turn not `you`'s, whom "you get" names (CR
    /// 500.10a).
    // Obeka's is the only such text, and Insight doesn't read it yet.
    #[cfg_attr(not(test), expect(dead_code))]
    pub fn add_steps_after_phase(&mut self, step: Step, n: u32, you: PlayerId, active: PlayerId) {
        if you != active {
            return;
        }
        let kind = phase_of(step);
        for _ in 0..n {
            self.later.push_front(Planned {
                kind,
                steps: Vector::unit(step),
            });
        }
    }

    /// A skip effect: `p` skips their next `what` not already skipped (CR
    /// 614.10a).
    pub fn owe_skip(&mut self, p: PlayerId, what: Skippable) {
        self.skips.push_back((p, what));
    }

    /// The steps still to come this turn as planned now, before any is
    /// left out as it would begin.
    pub fn to_come(&self) -> impl Iterator<Item = Step> + '_ {
        self.rest
            .iter()
            .chain(self.later.iter().flat_map(|p| p.steps.iter()))
            .copied()
    }

    pub fn phase(&self) -> PhaseKind {
        self.current
    }

    /// How many main phases have begun this turn (CR 505.1b).
    pub fn mains(&self) -> u32 {
        self.mains
    }
}

/// The kind of phase that normally holds `step`.
fn phase_of(step: Step) -> PhaseKind {
    match step {
        Step::Untap | Step::Upkeep | Step::Draw => PhaseKind::Beginning,
        Step::PrecombatMain => PhaseKind::PrecombatMain,
        Step::BeginningOfCombat
        | Step::DeclareAttackers
        | Step::DeclareBlockers
        | Step::FirstStrikeDamage
        | Step::CombatDamage
        | Step::EndOfCombat => PhaseKind::Combat,
        Step::PostcombatMain => PhaseKind::PostcombatMain,
        Step::End | Step::Cleanup => PhaseKind::Ending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PlayerId = PlayerId(0);
    const B: PlayerId = PlayerId(1);
    const C: PlayerId = PlayerId(2);

    fn order(p: PlayerId) -> PlayerId {
        PlayerId((p.0 + 1) % 3)
    }

    fn steps(t: &mut Turns) -> Vec<Step> {
        std::iter::from_fn(|| t.next_step(A, |_| None).unwrap()).collect()
    }

    fn turns(t: &mut Turns, n: usize) -> Vec<PlayerId> {
        (0..n).map(|_| t.next_turn(order, |_| false)).collect()
    }

    #[test]
    fn a_turn_is_its_five_phases_steps() {
        let mut t = Turns::new(A);
        t.begin_turn();
        assert_eq!(
            steps(&mut t),
            [
                Step::Untap,
                Step::Upkeep,
                Step::Draw,
                Step::PrecombatMain,
                Step::BeginningOfCombat,
                Step::DeclareAttackers,
                Step::DeclareBlockers,
                Step::FirstStrikeDamage,
                Step::CombatDamage,
                Step::EndOfCombat,
                Step::PostcombatMain,
                Step::End,
                Step::Cleanup,
            ]
        );
        assert_eq!(t.mains(), 2);
    }

    /// CR 500.7: the most recently created turn is taken first, and the
    /// turn order resumes after the regular turn they followed.
    #[test]
    fn extra_turns_latest_first_then_the_order_resumes() {
        let mut t = Turns::new(C);
        assert_eq!(turns(&mut t, 1), [A]);
        t.add_turn(B);
        t.add_turn(C);
        assert_eq!(turns(&mut t, 4), [C, B, B, C]);
    }

    /// CR 500.8: phases added after the current one, the latest first.
    #[test]
    fn added_phases_come_after_the_current_one_latest_first() {
        let mut t = Turns::new(A);
        t.begin_turn();
        while t.next_step(A, |_| None).unwrap() != Some(Step::PrecombatMain) {}
        t.add_phases(&[PhaseKind::Combat, PhaseKind::PostcombatMain]);
        t.add_phases(&[PhaseKind::PostcombatMain]);
        let mut kinds = Vec::new();
        while let Some(s) = t.next_step(A, |_| None).unwrap() {
            if s == Step::BeginningOfCombat || s.is_main() || s == Step::End {
                kinds.push(t.phase());
            }
        }
        assert_eq!(
            kinds,
            [
                PhaseKind::PostcombatMain,
                PhaseKind::Combat,
                PhaseKind::PostcombatMain,
                PhaseKind::Combat,
                PhaseKind::PostcombatMain,
                PhaseKind::Ending,
            ]
        );
        assert_eq!(t.mains(), 4);
    }

    /// CR 500.10: Obeka's upkeep steps, each in a beginning phase of its
    /// own whose untap and draw steps are skipped.
    #[test]
    fn steps_after_a_phase_come_in_phases_of_their_own() {
        let mut t = Turns::new(A);
        t.begin_turn();
        while t.next_step(A, |_| None).unwrap() != Some(Step::CombatDamage) {}
        t.add_steps_after_phase(Step::Upkeep, 2, B, A);
        t.add_steps_after_phase(Step::Upkeep, 2, A, A);
        assert_eq!(
            steps(&mut t),
            [
                Step::EndOfCombat,
                Step::Upkeep,
                Step::Upkeep,
                Step::PostcombatMain,
                Step::End,
                Step::Cleanup,
            ]
        );
    }

    /// CR 614.10a: two skips of a next turn skip the next two, and a skip
    /// of a step or phase waits for the skipping player's own.
    #[test]
    fn each_skip_is_spent_on_one_occurrence() {
        let mut t = Turns::new(C);
        t.owe_skip(A, Skippable::Turn);
        t.owe_skip(A, Skippable::Turn);
        assert_eq!(turns(&mut t, 4), [B, C, B, C]);
        assert_eq!(turns(&mut t, 1), [A]);
        t.owe_skip(B, Skippable::CombatPhase);
        t.owe_skip(A, Skippable::DrawStep);
        t.begin_turn();
        let b: Vec<Step> = std::iter::from_fn(|| t.next_step(B, |_| None).unwrap()).collect();
        assert!(!b.contains(&Step::BeginningOfCombat), "{b:?}");
        assert!(b.contains(&Step::Draw), "A's skip isn't B's");
        t.begin_turn();
        let a: Vec<Step> = std::iter::from_fn(|| t.next_step(A, |_| None).unwrap()).collect();
        assert!(!a.contains(&Step::Draw) && a.contains(&Step::BeginningOfCombat));
    }

    /// CR 614.10a: a skip owed waits past a step a rule leaves out; where
    /// a skip effect leaves it out too, the choice between them is the
    /// error (CR 616.1e).
    #[test]
    fn an_owed_skip_waits_for_a_step_not_left_out() {
        let mut t = Turns::new(A);
        t.owe_skip(A, Skippable::DrawStep);
        t.begin_turn();
        let by_rule = |s| (s == Step::Draw).then_some(LeftOut::ByRule);
        let first: Vec<Step> = std::iter::from_fn(|| t.next_step(A, by_rule).unwrap()).collect();
        assert!(!first.contains(&Step::Draw));
        t.begin_turn();
        let second: Vec<Step> = std::iter::from_fn(|| t.next_step(A, |_| None).unwrap()).collect();
        assert!(
            !second.contains(&Step::Draw),
            "the skip waited for this one"
        );
        t.begin_turn();
        assert!(std::iter::from_fn(|| t.next_step(A, |_| None).unwrap()).any(|s| s == Step::Draw));
        t.owe_skip(A, Skippable::DrawStep);
        t.begin_turn();
        let by_skip = |s| (s == Step::Draw).then_some(LeftOut::BySkip);
        assert_eq!(t.next_step(A, by_skip), Ok(Some(Step::Untap)));
        assert_eq!(t.next_step(A, by_skip), Ok(Some(Step::Upkeep)));
        assert_eq!(t.next_step(A, by_skip), Err(Step::Draw));
    }

    /// CR 800.4k: a player who has left begins no turn, extra or not.
    #[test]
    fn a_player_who_left_takes_no_turn() {
        let mut t = Turns::new(C);
        t.add_turn(B);
        let got: Vec<PlayerId> = (0..3)
            .map(|_| {
                // The turn order passes over them, as `next_in_game` does.
                let in_order = |p| match order(p) {
                    B => order(B),
                    q => q,
                };
                t.next_turn(in_order, |p| p == B)
            })
            .collect();
        assert_eq!(got, [A, C, A]);
    }
}
