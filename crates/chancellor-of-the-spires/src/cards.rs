//! The card milestone: what the engine makes of each card of a list
//! before any game, as `chancellor-logs cards --json` writes it, and what
//! a change may not do to one (README, "Post-rotation Standard").
//! `chancellor-logs gate-cards` reads two runs and fails, card by card,
//! on any that got worse, so a rule that runs twenty cards can't pass by
//! stopping one that ran.

use std::collections::BTreeMap;
use std::fmt;

use facet::Facet;

use crate::deck::CardText;
use crate::game::{Game, Whose};

/// One run over a list: each card's status, in the list's order.
#[derive(Facet, Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub list: String,
    pub cards: Vec<CardEnd>,
}

#[derive(Facet, Clone, Debug, PartialEq, Eq)]
pub struct CardEnd {
    pub card: String,
    pub status: Status,
}

/// What the engine makes of a card, worst first.
#[derive(Facet, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
    /// Not in the bulk file under that name: nothing ran, nothing was
    /// refused.
    Missing,
    /// Insight can't read a line of it (or of a token it makes), so the
    /// engine never sees the card: Insight's queue, not the engine's.
    InsightBreaks { detail: String },
    /// The engine refuses it at `reason`, the node `Unrunnable::node`
    /// names: what the worklist ranks by.
    Refused { reason: String, detail: String },
    /// `Game::reads` refuses nothing: it can be played or cast, and every
    /// ability it has that the engine can't run is `carried`, refused only
    /// when something activates it.
    Runs { carried: Vec<String> },
}

impl Status {
    /// What `Game::reads` makes of a card's text, or of none.
    pub fn of(text: Option<&CardText>) -> Status {
        let Some(text) = text else {
            return Status::Missing;
        };
        let (refused, carried) = Game::reads(text);
        match refused {
            None => Status::Runs { carried },
            Some(r) => match r.whose {
                Whose::Insight => Status::InsightBreaks { detail: r.why },
                Whose::Engine => Status::Refused {
                    reason: r.node,
                    detail: r.why,
                },
            },
        }
    }

    pub fn runs(&self) -> bool {
        matches!(self, Status::Runs { .. })
    }

    /// Worse is lower. Refused at one node and then another is the same
    /// rank: a rule that gets a card past its first stop shows the next.
    fn rank(&self) -> u8 {
        match self {
            Status::Missing => 0,
            Status::InsightBreaks { .. } => 1,
            Status::Refused { .. } => 2,
            Status::Runs { .. } => 3,
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Status::Missing => write!(f, "not in the bulk file"),
            Status::InsightBreaks { detail } => write!(f, "{detail}"),
            Status::Refused { reason, detail } => write!(f, "refused at {reason}: {detail}"),
            Status::Runs { carried } if carried.is_empty() => write!(f, "runs"),
            Status::Runs { carried } => {
                write!(f, "runs, carrying {}", carried.join("; "))
            }
        }
    }
}

/// Something a change did to a card of the list that the gate fails on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Breach {
    /// The baseline's run had it and this one doesn't.
    Gone { card: String },
    /// It ran and doesn't.
    StopsRunning { card: String, now: Status },
    /// It still runs, carrying more abilities nothing offers: one that ran
    /// is now refused when activated.
    CarriesMore {
        card: String,
        was: Vec<String>,
        now: Vec<String>,
    },
    /// Its status is worse than the baseline's otherwise.
    Worse {
        card: String,
        was: Status,
        now: Status,
    },
}

impl fmt::Display for Breach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Breach::Gone { card } => write!(f, "{card}: no longer in the run"),
            Breach::StopsRunning { card, now } => write!(f, "{card}: ran, now {now}"),
            Breach::CarriesMore { card, was, now } => write!(
                f,
                "{card}: carries {} abilities never offered, from {} ({})",
                now.len(),
                was.len(),
                now.join("; ")
            ),
            Breach::Worse { card, was, now } => write!(f, "{card}: was {was}, now {now}"),
        }
    }
}

/// The gate's verdict: every breach, and the cards that run now and
/// didn't in the baseline, new cards of a grown list among them.
#[derive(Debug, Default)]
pub struct Verdict {
    pub breaches: Vec<Breach>,
    pub gained: Vec<String>,
}

pub fn check(baseline: &Run, after: &Run) -> Verdict {
    let now: BTreeMap<&str, &Status> = after
        .cards
        .iter()
        .map(|c| (c.card.as_str(), &c.status))
        .collect();
    let was: BTreeMap<&str, &Status> = baseline
        .cards
        .iter()
        .map(|c| (c.card.as_str(), &c.status))
        .collect();
    let mut verdict = Verdict::default();
    for (&card, &before) in &was {
        let Some(&now) = now.get(card) else {
            verdict.breaches.push(Breach::Gone { card: card.into() });
            continue;
        };
        let breach = match (before, now) {
            (Status::Runs { carried: c0 }, Status::Runs { carried: c1 }) if c1.len() > c0.len() => {
                Some(Breach::CarriesMore {
                    card: card.into(),
                    was: c0.clone(),
                    now: c1.clone(),
                })
            }
            (Status::Runs { .. }, now) if !now.runs() => Some(Breach::StopsRunning {
                card: card.into(),
                now: now.clone(),
            }),
            (before, now) if now.rank() < before.rank() => Some(Breach::Worse {
                card: card.into(),
                was: before.clone(),
                now: now.clone(),
            }),
            _ => None,
        };
        verdict.breaches.extend(breach);
    }
    verdict.gained = now
        .iter()
        .filter(|(card, s)| s.runs() && !was.get(*card).is_some_and(|b| b.runs()))
        .map(|(card, _)| card.to_string())
        .collect();
    verdict
}

/// The engine's refusals of a run ranked by how many cards each blocks,
/// most first, the reason's name breaking ties: each with its cards, in
/// the list's order.
pub fn worklist(run: &Run) -> Vec<(&str, Vec<&str>)> {
    let mut by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for c in &run.cards {
        if let Status::Refused { reason, .. } = &c.status {
            by.entry(reason.as_str()).or_default().push(c.card.as_str());
        }
    }
    let mut ranked: Vec<_> = by.into_iter().collect();
    ranked.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(cards: &[(&str, Status)]) -> Run {
        Run {
            list: "test".into(),
            cards: cards
                .iter()
                .map(|(card, status)| CardEnd {
                    card: card.to_string(),
                    status: status.clone(),
                })
                .collect(),
        }
    }

    fn runs() -> Status {
        Status::Runs {
            carried: Vec::new(),
        }
    }

    fn refused(reason: &str) -> Status {
        Status::Refused {
            reason: reason.into(),
            detail: format!("no lowering for {reason}"),
        }
    }

    fn insight() -> Status {
        Status::InsightBreaks {
            detail: "Insight breaks".into(),
        }
    }

    #[test]
    fn a_card_that_stops_running_is_named() {
        let before = run(&[("A", runs()), ("B", refused("With"))]);
        let after = run(&[("A", refused("With")), ("B", runs())]);
        let v = check(&before, &after);
        assert_eq!(
            v.breaches,
            vec![Breach::StopsRunning {
                card: "A".into(),
                now: refused("With")
            }]
        );
        assert_eq!(v.gained, vec!["B".to_string()]);
    }

    #[test]
    fn worse_is_refused_to_insight_to_missing() {
        let before = run(&[("A", refused("With")), ("B", insight())]);
        let after = run(&[("A", insight()), ("B", Status::Missing)]);
        assert_eq!(check(&before, &after).breaches.len(), 2);
    }

    #[test]
    fn a_new_refusal_after_the_first_is_no_breach() {
        let before = run(&[("A", refused("With")), ("B", Status::Missing)]);
        let after = run(&[("A", refused("Effect::If")), ("B", insight())]);
        let v = check(&before, &after);
        assert!(v.breaches.is_empty(), "{:?}", v.breaches);
        assert!(v.gained.is_empty());
    }

    #[test]
    fn a_running_card_that_carries_more_is_a_breach() {
        let before = run(&[("A", runs())]);
        let after = run(&[(
            "A",
            Status::Runs {
                carried: vec!["an activated ability: With".into()],
            },
        )]);
        assert!(matches!(
            check(&before, &after).breaches.as_slice(),
            [Breach::CarriesMore { .. }]
        ));
    }

    #[test]
    fn a_card_dropped_from_the_run_is_a_breach() {
        let before = run(&[("A", refused("With"))]);
        let after = run(&[]);
        assert_eq!(
            check(&before, &after).breaches,
            vec![Breach::Gone { card: "A".into() }]
        );
    }

    #[test]
    fn the_worklist_ranks_reasons_by_cards_blocked() {
        let r = run(&[
            ("A", refused("With")),
            ("B", refused("Station")),
            ("C", refused("With")),
            ("D", insight()),
            ("E", runs()),
        ]);
        assert_eq!(
            worklist(&r),
            vec![("With", vec!["A", "C"]), ("Station", vec!["B"])]
        );
    }
}
