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
use crate::ratchet::Allowances;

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

    /// It runs carrying nothing: every ability it has is one a game
    /// offers.
    pub fn whole(&self) -> bool {
        matches!(self, Status::Runs { carried } if carried.is_empty())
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
    /// It ran whole and now runs carrying an ability nothing offers.
    NoLongerWhole { card: String, now: Vec<String> },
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
            Breach::NoLongerWhole { card, now } => {
                write!(f, "{card}: ran whole, now carries {}", now.join("; "))
            }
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

impl Breach {
    pub fn card(&self) -> &str {
        match self {
            Breach::Gone { card }
            | Breach::StopsRunning { card, .. }
            | Breach::NoLongerWhole { card, .. }
            | Breach::CarriesMore { card, .. }
            | Breach::Worse { card, .. } => card,
        }
    }

    /// The allowance that lets it pass, if the allow file can. A card gone
    /// from the run, or from the bulk file, is the list's or the bulk
    /// file's to explain, never a batch's.
    fn allowed_by(&self) -> Option<Allow> {
        let now = match self {
            Breach::NoLongerWhole { .. } | Breach::CarriesMore { .. } => {
                return Some(Allow::Refusal)
            }
            Breach::StopsRunning { now, .. } | Breach::Worse { now, .. } => now,
            Breach::Gone { .. } => return None,
        };
        match now {
            Status::Refused { .. } => Some(Allow::Refusal),
            Status::InsightBreaks { .. } => Some(Allow::Insight),
            Status::Missing | Status::Runs { .. } => None,
        }
    }
}

/// What a batch names it did on purpose, card by card, in the allow file
/// `gate-cards --allow` reads: `<kind> <card> | <why>` a line. Never a way
/// to raise the baseline: each says why the card was wrong before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Allow {
    /// A silent guess turned into a named refusal: a card that ran may now
    /// be refused, or carry an ability it used to run by the guess.
    Refusal,
    /// Insight now breaks on a line it used to read wrong, so the engine
    /// no longer sees a card it ran or refused on that reading.
    Insight,
}

impl Allow {
    fn word(self) -> &'static str {
        match self {
            Allow::Refusal => "refusal",
            Allow::Insight => "insight",
        }
    }
}

/// The card gate's allow file: each card's allowances, with why.
#[derive(Clone, Debug, Default)]
pub struct Allowed(Allowances<(String, Allow)>);

impl Allowed {
    /// Each line is `<kind> <card> | <why>`, kind `refusal` or `insight`:
    /// a card's name has spaces, and none has a `|`.
    pub fn parse(text: &str) -> Result<Self, String> {
        Allowances::parse(text, |line| {
            let (kind, rest) = line
                .split_once(char::is_whitespace)
                .ok_or("no card named")?;
            let kind = match kind {
                "refusal" => Allow::Refusal,
                "insight" => Allow::Insight,
                _ => return Err("not refusal or insight"),
            };
            let (card, why) = rest.split_once('|').ok_or("no `|` after the card")?;
            let card = card.trim();
            if card.is_empty() {
                return Err("no card named");
            }
            Ok(((card.to_string(), kind), why))
        })
        .map(Allowed)
    }
}

/// The gate's verdict: the breaches nothing allows, those the allow file
/// does with its reason, the allowances no breach used, and the cards
/// that run now and didn't in the baseline, new cards of a grown list
/// among them.
#[derive(Debug, Default)]
pub struct Verdict {
    pub breaches: Vec<Breach>,
    pub allowed: Vec<(Breach, String)>,
    pub unused: Vec<String>,
    pub gained: Vec<String>,
}

pub fn check(baseline: &Run, after: &Run, allowed: &Allowed) -> Verdict {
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
    let mut used = Vec::new();
    for (&card, &before) in &was {
        let Some(&now) = now.get(card) else {
            verdict.breaches.push(Breach::Gone { card: card.into() });
            continue;
        };
        let breach = match (before, now) {
            (Status::Runs { carried: c0 }, Status::Runs { carried: c1 })
                if c0.is_empty() && !c1.is_empty() =>
            {
                Some(Breach::NoLongerWhole {
                    card: card.into(),
                    now: c1.clone(),
                })
            }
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
        let Some(breach) = breach else { continue };
        let key = breach.allowed_by().map(|kind| (card.to_string(), kind));
        match key
            .as_ref()
            .and_then(|k| allowed.0.get(k).map(|why| (k, why)))
        {
            Some((k, why)) => {
                used.push(k.clone());
                verdict.allowed.push((breach, why.to_string()));
            }
            None => verdict.breaches.push(breach),
        }
    }
    verdict.unused = allowed
        .0
        .unused(&used)
        .map(|(card, kind)| format!("{} {card}", kind.word()))
        .collect();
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
    ranked(run, |s| match s {
        Status::Refused { reason, .. } => vec![reason.as_str()],
        _ => Vec::new(),
    })
}

/// The kinds of ability the cards that run carry and nothing offers,
/// ranked as `worklist` ranks refusals: what keeps a card from running
/// whole. A card carrying two of a kind counts once.
pub fn carried_worklist(run: &Run) -> Vec<(&str, Vec<&str>)> {
    ranked(run, |s| match s {
        Status::Runs { carried } => {
            let mut kinds: Vec<&str> = carried.iter().map(|c| carried_kind(c)).collect();
            kinds.sort_unstable();
            kinds.dedup();
            kinds
        }
        _ => Vec::new(),
    })
}

/// A carried ability's kind: what `Game::reads` names it by, before the
/// node it stopped at ("a loyalty ability: Effect::Move", "kicker: With")
/// or the whole of it when it names none ("crew", "warp").
pub fn carried_kind(carried: &str) -> &str {
    carried.split_once(": ").map_or(carried, |(kind, _)| kind)
}

fn ranked<'a>(
    run: &'a Run,
    keys: impl Fn(&'a Status) -> Vec<&'a str>,
) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for c in &run.cards {
        for key in keys(&c.status) {
            by.entry(key).or_default().push(c.card.as_str());
        }
    }
    let mut ranked: Vec<_> = by.into_iter().collect();
    ranked.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    ranked
}

/// A run's totals, as `cards` prints them and writes them beside the
/// cards in its JSON.
#[derive(Facet, Clone, Debug, PartialEq, Eq)]
pub struct Counts {
    pub cards: usize,
    pub runs: usize,
    pub runs_whole: usize,
    pub refused: usize,
    pub insight_breaks: usize,
    pub missing: usize,
}

impl Counts {
    pub fn of(run: &Run) -> Counts {
        let count = |f: &dyn Fn(&Status) -> bool| run.cards.iter().filter(|c| f(&c.status)).count();
        Counts {
            cards: run.cards.len(),
            runs: count(&Status::runs),
            runs_whole: count(&Status::whole),
            refused: count(&|s| matches!(s, Status::Refused { .. })),
            insight_breaks: count(&|s| matches!(s, Status::InsightBreaks { .. })),
            missing: count(&|s| *s == Status::Missing),
        }
    }
}

/// What `cards --json` writes: the run, and its counts for a reader that
/// wants them without counting. `gate-cards` reads it back as a `Run`,
/// which counts from its cards, so the two can't disagree.
#[derive(Facet)]
pub struct Written<'a> {
    pub list: &'a str,
    pub counts: Counts,
    pub cards: &'a [CardEnd],
}

impl<'a> Written<'a> {
    pub fn of(run: &'a Run) -> Written<'a> {
        Written {
            list: &run.list,
            counts: Counts::of(run),
            cards: &run.cards,
        }
    }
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
        let v = check(&before, &after, &Allowed::default());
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
        assert_eq!(
            check(&before, &after, &Allowed::default()).breaches.len(),
            2
        );
    }

    #[test]
    fn a_new_refusal_after_the_first_is_no_breach() {
        let before = run(&[("A", refused("With")), ("B", Status::Missing)]);
        let after = run(&[("A", refused("Effect::If")), ("B", insight())]);
        let v = check(&before, &after, &Allowed::default());
        assert!(v.breaches.is_empty(), "{:?}", v.breaches);
        assert!(v.gained.is_empty());
    }

    fn carrying(carried: &[&str]) -> Status {
        Status::Runs {
            carried: carried.iter().map(|c| c.to_string()).collect(),
        }
    }

    #[test]
    fn a_running_card_that_carries_more_is_a_breach() {
        let before = run(&[("A", carrying(&["crew"]))]);
        let after = run(&[("A", carrying(&["crew", "an activated ability: With"]))]);
        assert!(matches!(
            check(&before, &after, &Allowed::default())
                .breaches
                .as_slice(),
            [Breach::CarriesMore { .. }]
        ));
    }

    #[test]
    fn a_whole_card_that_carries_one_is_a_breach() {
        let before = run(&[("A", runs()), ("B", carrying(&["crew"]))]);
        let after = run(&[("A", carrying(&["crew"])), ("B", runs())]);
        let v = check(&before, &after, &Allowed::default());
        assert_eq!(
            v.breaches,
            vec![Breach::NoLongerWhole {
                card: "A".into(),
                now: vec!["crew".into()]
            }]
        );
        // B was running already: whole now, but not gained.
        assert!(v.gained.is_empty());
        let c = Counts::of(&after);
        assert_eq!((c.runs, c.runs_whole), (2, 1));
    }

    #[test]
    fn an_allow_line_lets_its_card_get_worse_and_no_other() {
        let before = run(&[
            ("Circle of Protection: Red", runs()),
            ("B", runs()),
            ("C", refused("With")),
        ]);
        let after = run(&[
            ("Circle of Protection: Red", refused("Effect::If")),
            ("B", carrying(&["crew"])),
            ("C", insight()),
        ]);
        let allowed = Allowed::parse(
            "# why each was a guess\n\
             refusal Circle of Protection: Red | read its color as any color\n\
             insight B | not the breach B has\n\
             refusal C | C is Insight's now, not a refusal\n\
             refusal Z | no card Z got worse\n",
        )
        .unwrap();
        let v = check(&before, &after, &allowed);
        assert_eq!(
            v.allowed.iter().map(|(b, _)| b.card()).collect::<Vec<_>>(),
            vec!["Circle of Protection: Red"]
        );
        assert_eq!(
            v.breaches.iter().map(Breach::card).collect::<Vec<_>>(),
            vec!["B", "C"]
        );
        assert_eq!(v.unused, vec!["insight B", "refusal C", "refusal Z"]);
    }

    #[test]
    fn no_allow_line_lets_a_card_leave_the_run_or_the_bulk_file() {
        let before = run(&[("A", runs()), ("B", refused("With"))]);
        let after = run(&[("A", Status::Missing)]);
        let allowed = Allowed::parse("refusal A | gone\ninsight B | gone").unwrap();
        let v = check(&before, &after, &allowed);
        assert_eq!(v.breaches.len(), 2, "{:?}", v.breaches);
        assert!(v.allowed.is_empty());
    }

    #[test]
    fn an_allow_line_names_a_kind_a_card_and_why() {
        assert!(Allowed::parse("refusal A").is_err(), "no |");
        assert!(Allowed::parse("refusal A |").is_err(), "no reason");
        assert!(Allowed::parse("refusal  | why").is_err(), "no card");
        assert!(Allowed::parse("masked A | why").is_err(), "a replay kind");
        assert!(Allowed::parse("insight A | why").is_ok());
    }

    #[test]
    fn the_carried_worklist_ranks_kinds_by_cards_carrying_them() {
        let r = run(&[
            ("A", carrying(&["crew", "kicker: With"])),
            ("B", carrying(&["kicker: Effect::If", "kicker: With"])),
            ("C", runs()),
            ("D", refused("With")),
        ]);
        assert_eq!(
            carried_worklist(&r),
            vec![("kicker", vec!["A", "B"]), ("crew", vec!["A"])]
        );
    }

    #[test]
    fn the_json_carries_counts_and_reads_back_as_the_run() {
        let r = run(&[("A", runs()), ("B", carrying(&["crew"]))]);
        let json = facet_json::to_string(&Written::of(&r)).unwrap();
        assert!(json.contains("\"runs_whole\":1"), "{json}");
        let back: Run = facet_json::from_str(&json).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn a_card_dropped_from_the_run_is_a_breach() {
        let before = run(&[("A", refused("With"))]);
        let after = run(&[]);
        assert_eq!(
            check(&before, &after, &Allowed::default()).breaches,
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
