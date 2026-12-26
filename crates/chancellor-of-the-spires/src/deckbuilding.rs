//! Which cards a Commander deck may hold by colour identity (CR 903.5c),
//! and how many it may hold (CR 903.5a), under the rules its commanders
//! change for it. Rulebreaker is the only way a commander changes them:
//! its sentence is read by Insight, and its rules are lowered here, so a
//! new Rulebreaker either reads or is named as unread. Nothing about a
//! Rulebreaker is kept by hand.
//!
//! A Rulebreaker changes what the deck may hold, never the commander's
//! colour identity (CR 903.4): Arcane Signet still makes only the
//! commander's colours.

use std::collections::BTreeSet;

use vivisurgeons_insight::ast::{self as i, Ability, Static};
use vivisurgeons_insight::{read_face, Face};

use crate::deck::CardText;
use crate::lower::{self, CardFilter};
use crate::model::Color;

/// One rule of deck construction a commander changes, lowered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The cards it matches may be in the deck whatever their colour
    /// identity (an exception to CR 903.5c and 903.5d).
    AnyIdentity(CardFilter),
    /// The cards it matches may have one colour outside the commander's
    /// identity, the same colour for all of them.
    OneMoreColor(CardFilter),
    /// The deck has at least 100 cards rather than exactly 100 (CR 903.5a).
    NoMaximumSize,
}

/// What a commander's Rulebreaker says, if it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rulebreaker {
    Rules(Vec<Rule>),
    /// A Rulebreaker line Insight can't read, or reads into rules this
    /// module can't lower: Alesha's "trans characters", The Mystery
    /// Booster's sets. What it lets in is unknown, not nothing.
    Unread(String),
}

/// A commander's Rulebreaker: `None` for a commander with none.
pub fn rulebreaker(card: &CardText) -> Option<Rulebreaker> {
    let text = card.rules_text();
    let face = Face {
        name: &card.name,
        type_line: &card.type_line,
        text: &text,
    };
    let mut rules = Vec::new();
    let mut found = false;
    for line in read_face(&face, &card.name) {
        // Every Rulebreaker is printed after its keyword, "Rulebreaker —"
        // or "Rulebreaker companion —", so a line that fails to read is
        // still known to be one.
        if !line.text.to_lowercase().starts_with("rulebreaker") {
            continue;
        }
        found = true;
        match line.parsed {
            Ok(Ability::Labelled { ability, .. }) => match lowered(&ability) {
                Ok(r) => rules.extend(r),
                Err(why) => return Some(Rulebreaker::Unread(format!("{why} in {:?}", line.text))),
            },
            Ok(_) => {
                return Some(Rulebreaker::Unread(format!(
                    "{:?} reads as no Rulebreaker",
                    line.text
                )))
            }
            Err(b) => {
                return Some(Rulebreaker::Unread(format!(
                    "Insight breaks at {:?} in {:?}",
                    b.at, line.text
                )))
            }
        }
    }
    found.then_some(Rulebreaker::Rules(rules))
}

fn lowered(ability: &Ability) -> Result<Vec<Rule>, String> {
    let Ability::Static(statics) = ability else {
        return Err("an ability that is not a rule of deck construction".into());
    };
    let mut out = Vec::new();
    for s in statics {
        let Static::DeckWith { rules, .. } = s else {
            return Err("a static that is not a rule of deck construction".into());
        };
        for r in rules {
            out.push(match r {
                i::DeckRule::AnyIdentity { cards, .. } => {
                    Rule::AnyIdentity(lower::deck_cards(cards)?)
                }
                i::DeckRule::OneMoreColor { cards } => {
                    Rule::OneMoreColor(lower::deck_cards(cards)?)
                }
                i::DeckRule::NoMaximumSize => Rule::NoMaximumSize,
            });
        }
    }
    Ok(out)
}

/// Where one card stands against its deck's commanders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Every colour of its identity is the commanders' (CR 903.5c).
    InIdentity,
    /// Outside the identity, and a commander's Rulebreaker lets it in.
    AnyIdentity { by: String },
    /// Outside the identity by the one colour a commander lets cards like
    /// it have; every such card in the deck shares it.
    ChosenColor { by: String, color: Color },
    /// Outside the identity, and nothing lets it in.
    Outside,
    /// Outside the identity, and whether it may be in the deck can't be
    /// told: a commander's Rulebreaker is unread, or the card's type line
    /// is.
    Unjudged { why: String },
}

/// A deck's cards judged against its commanders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judgement {
    /// The commanders' identities together (CR 903.4).
    pub identity: BTreeSet<Color>,
    /// One per card, in the order given.
    pub standings: Vec<Standing>,
    /// The most cards the deck may have, `None` with no maximum.
    pub max_size: Option<u32>,
    /// The colours the deck's cards may need mana of: the identity, and
    /// the identity of every card a Rulebreaker let in.
    pub colors: BTreeSet<Color>,
    /// Commanders whose Rulebreaker is unread, and why.
    pub unread: Vec<(String, String)>,
}

/// Judge `cards` against `commanders`. A card is judged by its printed
/// characteristics, which outside the battlefield are its front face's
/// (CR 712.8a); its identity is the whole card's (CR 903.4d).
pub fn judge(commanders: &[CardText], cards: &[CardText]) -> Judgement {
    let identity: BTreeSet<Color> = commanders
        .iter()
        .flat_map(|c| c.identity.iter().copied())
        .collect();
    let mut any = Vec::new();
    let mut one_more = Vec::new();
    let mut unread = Vec::new();
    let mut max_size = Some(100);
    for c in commanders {
        match rulebreaker(c) {
            None => {}
            Some(Rulebreaker::Unread(why)) => unread.push((c.name.clone(), why)),
            Some(Rulebreaker::Rules(rules)) => {
                for r in rules {
                    match r {
                        Rule::AnyIdentity(f) => any.push((c.name.clone(), f)),
                        Rule::OneMoreColor(f) => one_more.push((c.name.clone(), f)),
                        Rule::NoMaximumSize => max_size = None,
                    }
                }
            }
        }
    }

    // First, every card by itself; the colour a OneMoreColor rule lets in
    // is settled after, across the deck.
    enum First {
        Done(Standing),
        Candidate { by: String, color: Color },
    }
    let first: Vec<First> = cards
        .iter()
        .map(|card| {
            let outside: Vec<Color> = card
                .identity
                .iter()
                .copied()
                .filter(|c| !identity.contains(c))
                .collect();
            if outside.is_empty() {
                return First::Done(Standing::InIdentity);
            }
            let chars = match lower::printed(card) {
                Ok(c) => c,
                Err(e) => return First::Done(Standing::Unjudged { why: e.to_string() }),
            };
            if let Some((by, _)) = any.iter().find(|(_, f)| f.matches(&chars)) {
                return First::Done(Standing::AnyIdentity { by: by.clone() });
            }
            if let [color] = outside[..] {
                if let Some((by, _)) = one_more.iter().find(|(_, f)| f.matches(&chars)) {
                    return First::Candidate {
                        by: by.clone(),
                        color,
                    };
                }
            }
            First::Done(let_in_by_none(&unread))
        })
        .collect();

    // The colour is chosen once, for the whole deck:
    // the one that lets in the most cards, the first in WUBRG on a tie.
    let chosen = {
        let mut counts: Vec<(Color, usize)> = Vec::new();
        for f in &first {
            if let First::Candidate { color, .. } = f {
                match counts.iter_mut().find(|(c, _)| c == color) {
                    Some((_, n)) => *n += 1,
                    None => counts.push((*color, 1)),
                }
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        counts.first().map(|(c, _)| *c)
    };

    let standings: Vec<Standing> = first
        .into_iter()
        .map(|f| match f {
            First::Done(s) => s,
            First::Candidate { by, color } if Some(color) == chosen => {
                Standing::ChosenColor { by, color }
            }
            First::Candidate { .. } => let_in_by_none(&unread),
        })
        .collect();

    let mut colors = identity.clone();
    for (card, s) in cards.iter().zip(&standings) {
        if matches!(
            s,
            Standing::AnyIdentity { .. } | Standing::ChosenColor { .. }
        ) {
            colors.extend(card.identity.iter().copied());
        }
    }
    Judgement {
        identity,
        standings,
        max_size,
        colors,
        unread,
    }
}

/// A card outside the identity that no rule read lets in: outside, unless
/// an unread Rulebreaker might.
fn let_in_by_none(unread: &[(String, String)]) -> Standing {
    match unread.first() {
        Some((by, why)) => Standing::Unjudged {
            why: format!("{by}'s Rulebreaker is unread: {why}"),
        },
        None => Standing::Outside,
    }
}
