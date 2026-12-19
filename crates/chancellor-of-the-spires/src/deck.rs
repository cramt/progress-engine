//! A `.deck.toml` read into the cards a game starts with: each card's
//! Oracle facts from the card index, the commander apart from the library.

use chip_decklist::deck::{CardRef, Deck, DeckError};
use chip_scryfall::index::{Card, IndexError, IndexFile};
use thiserror::Error;

use crate::lower;
use crate::model::{pt, Color, Pt};

/// One card as the index knows it: what `lower::card` reads. Its
/// characteristics are the card's in a zone other than the stack and the
/// battlefield: a two-faced card's front face's (CR 712.8a), an adventurer
/// card's normal ones (CR 715.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CardText {
    /// The card's name, a two-faced card's both faces' ("Delver of Secrets
    /// // Insectile Aberration").
    pub name: String,
    pub type_line: String,
    /// As printed, `{1}{G}{G}`; empty for a card with none (CR 202.1b).
    pub mana_cost: String,
    pub oracle: Oracle,
    pub mana_value: u32,
    pub colors: Vec<Color>,
    pub pt: Option<Pt>,
    /// A battle's printed defense (CR 310.4a), the defense counters it
    /// enters with (CR 310.4b).
    pub defense: Option<u32>,
    /// A planeswalker's printed loyalty (CR 306.5a), the loyalty counters
    /// it enters with (CR 306.5b). `None` for one printed "X", which no
    /// number is.
    pub loyalty: Option<u32>,
    /// Its colour identity (CR 903.4), which a commander gives its deck.
    pub identity: Vec<Color>,
}

/// A card's rules text, as far as the index keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Oracle {
    OneFace(String),
    /// A card with two faces the engine plays (CR 709, 712, 715), each
    /// face whole, the card's own characteristics being the front's but a
    /// split card's (CR 709.4).
    TwoFaces {
        layout: TwoFaced,
        front: Box<CardText>,
        back: Box<CardText>,
    },
    /// More than one face, of a layout the engine doesn't play yet (flip,
    /// a Room …), or from an index that keeps only their text
    /// joined: Scryfall's layout and the joined text.
    Faces {
        layout: String,
        joined: String,
    },
}

/// The kinds of two-faced card the engine plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TwoFaced {
    /// A modal double-faced card: either face may be cast or played, and
    /// the face chosen is up on the stack and the battlefield (CR 712.3,
    /// 712.11b, 712.12).
    Modal,
    /// A nonmodal double-faced card: cast and put onto the battlefield
    /// front face up, its back face up only once it transforms (CR 712.2,
    /// 712.11, 712.14, 701.27a).
    Transforming,
    /// An adventurer card: its back is the Adventure, whose alternative
    /// characteristics it has only on the stack cast as one (CR 715.2,
    /// 715.3b).
    Adventure,
    /// A preparation card: its back is the prepare spell, never cast
    /// itself, whose characteristics a copy of the prepared permanent in
    /// exile has (CR 722.2, 722.3, 722.3c).
    Prepare,
    /// A split card of two spell halves, its front the left: either half
    /// is cast, and on the stack only that half's characteristics exist
    /// (CR 709.3, 709.3b); in every other zone it has both halves'
    /// together (CR 709.4). A split card with a shared type line, a
    /// permanent's, isn't one (CR 709.5).
    Split,
}

impl TwoFaced {
    /// Whether the card may be cast by its back face from where it is
    /// (CR 712.11b, 715.3); a transforming card's back is turned up by
    /// transforming (CR 701.27a) and a prepare spell only cast as a copy
    /// (CR 722.3).
    pub fn casts_back(self) -> bool {
        match self {
            TwoFaced::Modal | TwoFaced::Adventure | TwoFaced::Split => true,
            TwoFaced::Transforming | TwoFaced::Prepare => false,
        }
    }
}

/// Which face of a two-faced card (`Oracle::TwoFaces`): an adventurer
/// card's front is its normal characteristics and its back the Adventure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Front,
    Back,
}

impl CardText {
    /// The card as `lower::card` reads it, or why it can't: a card with
    /// two faces is read a face at a time (`face`).
    pub fn as_card(&self) -> Result<lower::Card<'_>, String> {
        let text = match &self.oracle {
            Oracle::OneFace(text) => text,
            Oracle::TwoFaces { .. } => {
                return Err(format!("{} has two faces, read one at a time", self.name))
            }
            Oracle::Faces { layout, .. } => {
                return Err(format!(
                    "{} is a {layout} card, a layout whose faces the engine doesn't read yet",
                    self.name
                ))
            }
        };
        Ok(lower::Card {
            name: &self.name,
            type_line: &self.type_line,
            oracle_text: text,
            mana_value: self.mana_value,
            colors: &self.colors,
            pt: self.pt,
        })
    }

    /// A card of two faces, each a card of one face: `name` the card's,
    /// its characteristics outside the stack and battlefield the front's.
    /// `None` if either face has more than one itself.
    pub fn two_faced(
        name: String,
        layout: TwoFaced,
        front: CardText,
        back: CardText,
    ) -> Option<CardText> {
        let (Oracle::OneFace(_), Oracle::OneFace(_)) = (&front.oracle, &back.oracle) else {
            return None;
        };
        Some(CardText {
            name,
            oracle: Oracle::TwoFaces {
                layout,
                front: Box::new(front.clone()),
                back: Box::new(back),
            },
            ..front
        })
    }

    /// One face of a two-faced card as a card of its own, the face's name
    /// and characteristics; `None` for any other card.
    pub fn face(&self, side: Side) -> Option<CardText> {
        let Oracle::TwoFaces { front, back, .. } = &self.oracle else {
            return None;
        };
        Some(match side {
            Side::Front => (**front).clone(),
            Side::Back => (**back).clone(),
        })
    }

    /// The layout of a card with two faces the engine plays.
    pub fn layout(&self) -> Option<TwoFaced> {
        match &self.oracle {
            Oracle::TwoFaces { layout, .. } => Some(*layout),
            _ => None,
        }
    }

    /// Which face of it a log's name for it names: the back's name names
    /// the back, and any other name the front (a log prints the face it
    /// shows).
    pub fn side_named(&self, name: &str) -> Side {
        match &self.oracle {
            Oracle::TwoFaces { back, .. } if back.name == name => Side::Back,
            _ => Side::Front,
        }
    }

    /// Whether a log's name names this card: its own, or a face's, as a
    /// log prints the face it shows.
    pub fn is_called(&self, name: &str) -> bool {
        self.name == name
            || match &self.oracle {
                Oracle::TwoFaces { front, back, .. } => front.name == name || back.name == name,
                _ => false,
            }
    }

    /// Whether the card has the name a player chose, outside the stack: a
    /// split card has each half's and is called by either (CR 709.4a).
    pub fn has_name(&self, name: &str) -> bool {
        match &self.oracle {
            Oracle::TwoFaces {
                layout: TwoFaced::Split,
                front,
                back,
            } => front.name == name || back.name == name,
            _ => self.name == name,
        }
    }

    /// Its text, each face's in turn.
    pub fn rules_text(&self) -> String {
        match &self.oracle {
            Oracle::OneFace(t) => t.clone(),
            Oracle::TwoFaces { front, back, .. } => {
                format!("{}\n{}", front.rules_text(), back.rules_text())
            }
            Oracle::Faces { joined, .. } => joined.clone(),
        }
    }

    /// A basic land with its reminder text, for decks built by hand.
    pub fn basic(name: &str) -> CardText {
        let symbol = match name {
            "Plains" => "W",
            "Island" => "U",
            "Swamp" => "B",
            "Mountain" => "R",
            "Forest" => "G",
            other => panic!("{other} is not a basic land type"),
        };
        CardText {
            name: name.to_string(),
            type_line: format!("Basic Land — {name}"),
            mana_cost: String::new(),
            oracle: Oracle::OneFace(format!("({{T}}: Add {{{symbol}}}.)")),
            mana_value: 0,
            colors: Vec::new(),
            pt: None,
            defense: None,
            loyalty: None,
            identity: Vec::new(),
        }
    }
}

/// What a player brings: the commander (CR 903.3) and the rest, which
/// becomes the library (CR 903.6), of which `hidden` cards no one has
/// named yet (`game`'s "Hidden cards").
#[derive(Clone, Debug, Default)]
pub struct DeckCards {
    pub commander: Vec<CardText>,
    pub library: Vec<CardText>,
    pub hidden: usize,
    /// The card with a companion ability revealed from outside the game
    /// before it begins (CR 702.139a), which stays outside it until its
    /// owner puts it into their hand (CR 116.2g).
    pub companion: Option<CardText>,
}

#[derive(Debug, Error)]
pub enum LoadError {
    #[error(transparent)]
    Deck(#[from] DeckError),
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error("{0} is not in the card index")]
    Unknown(String),
}

/// The deck file's cards counted in the deck, each looked up by name or
/// printing. A card outside the deck (sideboard, maybeboard) is left out.
pub fn read(text: &str, index: &IndexFile) -> Result<DeckCards, LoadError> {
    let deck = Deck::parse(text)?;
    let mut cards = DeckCards::default();
    for line in deck.cards.iter().filter(|c| c.in_deck()) {
        let name = match &line.card {
            CardRef::Name(n) => n.clone(),
            CardRef::Printing(p) => index
                .printing(&p.set, &p.num)?
                .ok_or_else(|| LoadError::Unknown(p.to_string()))?,
        };
        let text = card(&name, index)?;
        let into = if line.is_commander() {
            &mut cards.commander
        } else {
            &mut cards.library
        };
        for _ in 0..line.qty.get() {
            into.push(text.clone());
        }
    }
    Ok(cards)
}

/// One card by its name, as the index knows it.
pub fn card(name: &str, index: &IndexFile) -> Result<CardText, LoadError> {
    let card = index
        .get(name)?
        .ok_or_else(|| LoadError::Unknown(name.to_string()))?;
    Ok(text(&card))
}

/// A card of the index, or of an index built from Scryfall's bulk file.
pub fn text(card: &Card) -> CardText {
    let number = |v: &Option<String>| v.as_deref().and_then(|s| s.parse::<i32>().ok());
    let colors = |c: &[String]| c.iter().filter_map(|c| color(c)).collect::<Vec<_>>();
    let identity: Vec<Color> = colors(&card.ci);
    // CR 208.2a: a value with a star is a characteristic-defining
    // ability's, which sets it in layer 7a (CR 613.4a), so Adeline's "*/4"
    // keeps its 4 and its star starts at 0.
    let printed = |v: &Option<String>| match v.as_deref() {
        Some(s) if s.contains('*') => Some(0),
        _ => number(v),
    };
    let pt_of =
        |f: &chip_scryfall::index::Face| Some(pt(printed(&f.power)?, printed(&f.toughness)?));
    let defense_of =
        |f: &chip_scryfall::index::Face| f.defense.as_deref().and_then(|s| s.parse::<u32>().ok());
    let loyalty_of =
        |f: &chip_scryfall::index::Face| f.loyalty.as_deref().and_then(|s| s.parse::<u32>().ok());
    let one = |oracle| CardText {
        name: card.name.clone(),
        type_line: card.type_line.clone(),
        mana_cost: card.mana_cost.clone(),
        oracle,
        mana_value: card.cmc as u32,
        colors: colors(&card.colors),
        pt: card.faces.first().and_then(pt_of),
        defense: card.faces.first().and_then(defense_of),
        loyalty: card.faces.first().and_then(loyalty_of),
        identity: identity.clone(),
    };
    let [front, back] = card.faces.as_slice() else {
        return match card.faces.len() {
            0 | 1 => one(Oracle::OneFace(card.oracle.clone())),
            _ => one(Oracle::Faces {
                layout: card.layout.clone(),
                joined: card.oracle.clone(),
            }),
        };
    };
    let layout = match card.layout.as_str() {
        "modal_dfc" => TwoFaced::Modal,
        "transform" => TwoFaced::Transforming,
        "adventure" => TwoFaced::Adventure,
        "prepare" => TwoFaced::Prepare,
        // A Room's halves share a permanent's type line (CR 709.5),
        // which the engine doesn't play.
        "split" if !is_permanent(&card.type_line) => TwoFaced::Split,
        _ => {
            return one(Oracle::Faces {
                layout: card.layout.clone(),
                joined: card.oracle.clone(),
            })
        }
    };
    // An index from before faces kept their text joins it, and either
    // face's can't be told from it.
    let (Some(front_text), Some(back_text)) = (&front.oracle, &back.oracle) else {
        return one(Oracle::Faces {
            layout: card.layout.clone(),
            joined: card.oracle.clone(),
        });
    };
    // Scryfall gives colours face by face where each face is an object of
    // its own (a double-faced card's), a colour indicator folded in (CR
    // 202.2e). An adventurer's, a prepare card's and a split card's faces
    // share one, and theirs it gives on the card alone, its main face's
    // or its halves' together; a face's own are then its mana cost's (CR
    // 202.2), or Stomp is red because Bonecrusher Giant is.
    let face_colors = |f: &chip_scryfall::index::Face| match layout {
        TwoFaced::Modal | TwoFaced::Transforming => Some(colors(&f.colors)),
        TwoFaced::Adventure | TwoFaced::Prepare | TwoFaced::Split if f.colors.is_empty() => {
            cost_colors(&f.mana_cost)
        }
        TwoFaced::Adventure | TwoFaced::Prepare | TwoFaced::Split => Some(colors(&f.colors)),
    };
    let (Some(front_colors), Some(back_colors)) = (face_colors(front), face_colors(back)) else {
        // A mana symbol whose colour the engine can't read ({L}, an
        // Un-card's half mana) isn't taken for none.
        return one(Oracle::Faces {
            layout: card.layout.clone(),
            joined: card.oracle.clone(),
        });
    };
    let face = |f: &chip_scryfall::index::Face, text: &String, colors: Vec<Color>| CardText {
        name: f.name.clone(),
        type_line: f.type_line.clone(),
        mana_cost: f.mana_cost.clone(),
        oracle: Oracle::OneFace(text.clone()),
        // Each face of a modal card, an Adventure and a prepare spell has
        // its own mana cost (CR 712.8f, 715.3b, 722.3c).
        mana_value: mana_value(&f.mana_cost),
        colors,
        pt: pt_of(f),
        defense: defense_of(f),
        loyalty: loyalty_of(f),
        identity: identity.clone(),
    };
    let back = match layout {
        // Its back face's mana value is its front's (CR 712.8e, 202.3b).
        TwoFaced::Transforming => CardText {
            mana_value: mana_value(&front.mana_cost),
            ..face(back, back_text, back_colors)
        },
        _ => face(back, back_text, back_colors),
    };
    let two = CardText::two_faced(
        card.name.clone(),
        layout,
        face(front, front_text, front_colors),
        back,
    )
    .expect("faces of one face each");
    match layout {
        // Both halves' characteristics together, not its left's (CR
        // 709.4): Scryfall gives them whole, its mana value the halves'
        // mana costs' together (CR 709.4b).
        TwoFaced::Split => CardText {
            type_line: card.type_line.clone(),
            mana_cost: card.mana_cost.clone(),
            mana_value: card.cmc as u32,
            colors: colors(&card.colors),
            pt: None,
            defense: None,
            loyalty: None,
            ..two
        },
        _ => two,
    }
}

/// Whether either half of a type line names a permanent type (CR 110.4).
fn is_permanent(type_line: &str) -> bool {
    type_line.split("//").any(|half| {
        let types = half.split('—').next().unwrap_or("");
        [
            "Artifact",
            "Battle",
            "Creature",
            "Enchantment",
            "Land",
            "Planeswalker",
        ]
        .iter()
        .any(|t| types.split_whitespace().any(|w| w == *t))
    })
}

/// The mana value of a printed mana cost (CR 202.3): each symbol 1, a
/// number its amount, X 0 (CR 202.3e), a monocoloured hybrid symbol 2 (CR
/// 202.3f).
fn mana_value(cost: &str) -> u32 {
    cost.split('}')
        .filter_map(|s| s.strip_prefix('{'))
        .map(|s| match s.parse::<u32>() {
            Ok(n) => n,
            Err(_) if matches!(s, "X" | "Y" | "Z") => 0,
            Err(_) if s.starts_with("2/") => 2,
            Err(_) => 1,
        })
        .sum()
}

/// The colours of the mana symbols in a printed mana cost (CR 202.2), a
/// hybrid or Phyrexian symbol's each (CR 202.2d, 107.4e, 107.4f), in
/// WUBRG order; `None` if a symbol is none the rules name (CR 107.4).
fn cost_colors(cost: &str) -> Option<Vec<Color>> {
    let mut out: Vec<Color> = Vec::new();
    for symbol in cost.split('}').filter_map(|s| s.trim().strip_prefix('{')) {
        for part in symbol.split('/') {
            match part {
                "X" | "Y" | "Z" | "C" | "S" | "P" => {}
                n if n.parse::<u32>().is_ok() => {}
                l => {
                    let c = color(l)?;
                    if !out.contains(&c) {
                        out.push(c);
                    }
                }
            }
        }
    }
    out.sort_by_key(|c| {
        [
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ]
        .iter()
        .position(|w| w == c)
    });
    Some(out)
}

fn color(letter: &str) -> Option<Color> {
    Some(match letter {
        "W" => Color::White,
        "U" => Color::Blue,
        "B" => Color::Black,
        "R" => Color::Red,
        "G" => Color::Green,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card as the index stores it, from its JSON.
    fn indexed(json: &str) -> Card {
        facet_json::from_str(json).expect("an index card")
    }

    /// Scryfall gives an adventurer card's colours whole and none on its
    /// faces; each face is its own mana cost's colour (CR 202.2).
    #[test]
    fn an_adventurer_cards_faces_are_their_mana_costs_colours() {
        let card = text(&indexed(
            r#"{"name":"Bonecrusher Giant // Stomp","layout":"adventure","colors":["R"],
            "type_line":"Creature — Giant // Instant — Adventure","mana_cost":"{2}{R} // {1}{R}",
            "cmc":3.0,"faces":[
              {"name":"Bonecrusher Giant","type_line":"Creature — Giant","mana_cost":"{2}{R}",
               "power":"4","toughness":"3",
               "oracle":"Whenever this creature becomes the target of a spell, this creature deals 2 damage to that spell's controller."},
              {"name":"Stomp","type_line":"Instant — Adventure","mana_cost":"{1}{R}",
               "oracle":"Damage can't be prevented this turn. Stomp deals 2 damage to any target."}]}"#,
        ));
        assert_eq!(card.colors, vec![Color::Red]);
        assert_eq!(card.face(Side::Front).unwrap().colors, vec![Color::Red]);
        assert_eq!(card.face(Side::Back).unwrap().colors, vec![Color::Red]);
    }

    #[test]
    fn a_hybrid_or_phyrexian_symbol_is_each_of_its_colours() {
        assert_eq!(
            cost_colors("{2/W}{R/G}{U/P}{1}{X}{C}{S}"),
            Some(vec![Color::White, Color::Blue, Color::Red, Color::Green])
        );
        assert_eq!(
            cost_colors("{G/U/P}"),
            Some(vec![Color::Blue, Color::Green])
        );
        assert_eq!(cost_colors("{3}"), Some(Vec::new()));
        assert_eq!(cost_colors(""), Some(Vec::new()));
        // Keeper of the Crown's {L} is no mana symbol of the rules'.
        assert_eq!(cost_colors("{2}{L}"), None);
    }

    /// A face whose colour Scryfall gives, a colour indicator folded in
    /// (CR 202.2e), keeps it: Keeper of the Crown's {2}{L} says nothing.
    #[test]
    fn a_face_s_colour_indicator_is_its_colour() {
        let card = text(&indexed(
            r#"{"name":"Keeper of the Crown // Coronation of the Wilds","layout":"adventure",
            "colors":["G"],"type_line":"Creature — Human Noble // Sorcery — Adventure",
            "mana_cost":"{2}{L} // {2}{G}","cmc":3.0,"faces":[
              {"name":"Keeper of the Crown","type_line":"Creature — Human Noble",
               "mana_cost":"{2}{L}","colors":["G"],"power":"3","toughness":"4",
               "oracle":"Other legendary creatures you control get +1/+1 and have indestructible."},
              {"name":"Coronation of the Wilds","type_line":"Sorcery — Adventure",
               "mana_cost":"{2}{G}",
               "oracle":"Target creature you control becomes a legendary Noble in addition to its other types and gains \"{T}: Add one mana of any color.\"\nDraw a card."}]}"#,
        ));
        assert_eq!(card.face(Side::Front).unwrap().colors, vec![Color::Green]);
        assert_eq!(card.face(Side::Back).unwrap().colors, vec![Color::Green]);
    }

    /// The same card as an index that lost the indicator would have it:
    /// a symbol the rules don't name, and no colour given, is no card the
    /// engine reads, not a colourless one.
    #[test]
    fn a_face_of_an_unknown_mana_symbol_is_refused() {
        let card = text(&indexed(
            r#"{"name":"Keeper of the Crown // Coronation of the Wilds","layout":"adventure",
            "colors":["G"],"type_line":"Creature — Human Noble // Sorcery — Adventure",
            "mana_cost":"{2}{L} // {2}{G}","cmc":3.0,"faces":[
              {"name":"Keeper of the Crown","type_line":"Creature — Human Noble",
               "mana_cost":"{2}{L}","power":"3","toughness":"4",
               "oracle":"Other legendary creatures you control get +1/+1 and have indestructible."},
              {"name":"Coronation of the Wilds","type_line":"Sorcery — Adventure",
               "mana_cost":"{2}{G}",
               "oracle":"Target creature you control becomes a legendary Noble in addition to its other types and gains \"{T}: Add one mana of any color.\"\nDraw a card."}]}"#,
        ));
        assert!(
            matches!(card.oracle, Oracle::Faces { .. }),
            "{:?}",
            card.oracle
        );
    }
    /// CR 709.4c: a split card has each half's card types, Thrash //
    /// Threat an instant and a sorcery off the stack.
    #[test]
    fn a_split_card_has_both_halves_types() {
        let card = text(&indexed(
            r#"{"name":"Thrash // Threat","layout":"split","colors":["G","R"],
            "type_line":"Instant // Sorcery","mana_cost":"{R/G}{R/G} // {2}{R}{G}","cmc":6.0,
            "faces":[
              {"name":"Thrash","type_line":"Instant","mana_cost":"{R/G}{R/G}",
               "oracle":"Target creature you control deals damage equal to its power to target creature or planeswalker you don't control."},
              {"name":"Threat","type_line":"Sorcery","mana_cost":"{2}{R}{G}",
               "oracle":"Create a 4/4 red and green Beast creature token with trample."}]}"#,
        ));
        let chars = lower::printed(&card).expect("read");
        assert!(
            chars.is(crate::model::CardType::Instant) && chars.is(crate::model::CardType::Sorcery)
        );
        assert_eq!(chars.mana_value, 6);
        assert_eq!(
            card.face(Side::Front).unwrap().colors,
            vec![Color::Red, Color::Green]
        );
        let threat = card.face(Side::Back).unwrap();
        assert_eq!(
            (threat.type_line.as_str(), threat.mana_value),
            ("Sorcery", 4)
        );
    }

    /// A Room is a split card with a shared type line, a permanent's (CR
    /// 709.5), and not one the engine plays.
    #[test]
    fn a_split_permanent_is_refused() {
        let card = text(&indexed(
            r#"{"name":"Bottomless Pool // Locker Room","layout":"split","colors":["U"],
            "type_line":"Enchantment — Room // Enchantment — Room","mana_cost":"{U} // {4}{U}",
            "cmc":6.0,"faces":[
              {"name":"Bottomless Pool","type_line":"Enchantment — Room","mana_cost":"{U}",
               "oracle":"When you unlock this door, return up to one target creature to its owner's hand."},
              {"name":"Locker Room","type_line":"Enchantment — Room","mana_cost":"{4}{U}",
               "oracle":"Whenever one or more creatures you control deal combat damage to a player, draw a card."}]}"#,
        ));
        assert!(
            matches!(card.oracle, Oracle::Faces { .. }),
            "{:?}",
            card.oracle
        );
    }
}
