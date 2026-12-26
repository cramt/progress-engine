//! `gauntlet identity`: each card of a deck against its commanders' colour
//! identity, under their Rulebreakers, for `scryfall check` to read rather
//! than work out. The judgement is Chancellor's; this only finds the cards
//! and says it as JSON.

use std::path::Path;

use anyhow::{Context, Result};
use chancellor_of_the_spires::deck::{self, CardText};
use chancellor_of_the_spires::deckbuilding::{judge, Standing};
use chancellor_of_the_spires::model::Color;
use chip_scryfall::index::{Index, IndexFile};
use facet::Facet;

#[derive(Facet)]
pub struct Report {
    /// The commanders' identity, WUBRG letters, "" for colourless.
    pub identity: String,
    /// The colours the deck's cards may need mana of: the identity and
    /// every colour a Rulebreaker let in.
    pub colors: String,
    /// The most cards the deck may hold, `null` with no maximum.
    pub max_size: Option<u32>,
    pub unread: Vec<Unread>,
    /// Each line counted in the deck, commanders included, in file order.
    pub cards: Vec<Line>,
}

#[derive(Facet)]
pub struct Unread {
    pub commander: String,
    pub why: String,
}

#[derive(Facet)]
pub struct Line {
    pub name: String,
    pub qty: u32,
    /// `in_identity`, `rulebreaker`, `chosen_color`, `outside`, `unjudged`,
    /// or `unknown` for a card the index lacks.
    pub standing: String,
    /// The commander whose Rulebreaker let it in.
    pub by: Option<String>,
    /// For `chosen_color`, the colour chosen.
    pub color: Option<String>,
    /// For `unjudged`, why.
    pub why: Option<String>,
}

pub fn report(file: &Path, text: &str, index_path: Option<&Path>) -> Result<Report> {
    let text = crate::archidekt_text(file, text, index_path)?;
    let index_path = index_path
        .map(Path::to_path_buf)
        .unwrap_or_else(Index::default_path);
    let index = IndexFile::open(&index_path)
        .with_context(|| format!("opening the card index {}", index_path.display()))?;
    let entries: Vec<_> = chip_decklist::parse(&text)?
        .into_iter()
        .filter(|e| !e.is_outside())
        .collect();
    let mut known = Vec::new();
    for e in &entries {
        known.push(match deck::card(&e.name, &index) {
            Ok(c) => Some(c),
            Err(deck::LoadError::Unknown(_)) => None,
            Err(other) => return Err(other.into()),
        });
    }
    let commanders: Vec<CardText> = entries
        .iter()
        .zip(&known)
        .filter(|(e, _)| e.is_commander())
        .filter_map(|(_, c)| c.clone())
        .collect();
    let judged: Vec<CardText> = known.iter().flatten().cloned().collect();
    let j = judge(&commanders, &judged);
    let mut standings = j.standings.into_iter();
    let cards = entries
        .iter()
        .zip(&known)
        .map(|(e, c)| {
            let mut line = Line {
                name: c
                    .as_ref()
                    .map_or_else(|| e.name.clone(), |c| c.name.clone()),
                qty: e.qty.get(),
                standing: "unknown".into(),
                by: None,
                color: None,
                why: None,
            };
            if c.is_some() {
                let s = standings.next().expect("a standing per known card");
                line.standing = match s {
                    Standing::InIdentity => "in_identity",
                    Standing::AnyIdentity { by } => {
                        line.by = Some(by);
                        "rulebreaker"
                    }
                    Standing::ChosenColor { by, color } => {
                        line.by = Some(by);
                        line.color = Some(letters([color]));
                        "chosen_color"
                    }
                    Standing::Outside => "outside",
                    Standing::Unjudged { why } => {
                        line.why = Some(why);
                        "unjudged"
                    }
                }
                .into();
            }
            line
        })
        .collect();
    Ok(Report {
        identity: letters(j.identity),
        colors: letters(j.colors),
        max_size: j.max_size,
        unread: j
            .unread
            .into_iter()
            .map(|(commander, why)| Unread { commander, why })
            .collect(),
        cards,
    })
}

/// WUBRG order, as Scryfall writes an identity. `Color`'s own order is
/// that too.
fn letters(colors: impl IntoIterator<Item = Color>) -> String {
    let mut v: Vec<Color> = colors.into_iter().collect();
    v.sort();
    v.dedup();
    v.into_iter()
        .map(|c| match c {
            Color::White => 'W',
            Color::Blue => 'U',
            Color::Black => 'B',
            Color::Red => 'R',
            Color::Green => 'G',
        })
        .collect()
}
