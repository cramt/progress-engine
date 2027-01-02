//! A card's Oracle text, read by Vivisurgeon's Insight, lowered into the
//! engine's own characteristics and continuous effects (ADR-0037).
//!
//! Lowering never drops what it can't read: it refuses, naming the line and
//! the node. What the layers don't interpret (triggered and activated
//! abilities) is still an ability the object has, which Humility can take
//! away, so it is kept, unread.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use vivisurgeons_insight::ast::{
    self as i, Adj, Characteristic, Lost, Objects, Post, Quant, TypeSet,
};
use vivisurgeons_insight::lex::{Pt as IPt, PtPart, Signed};
use vivisurgeons_insight::{read_face, Face};

use crate::model::*;

/// "If any source you control would deal damage to a permanent or player
/// this turn, it deals double that damage to that permanent or player
/// instead" (Quest for Pure Flame), as Insight binds it: the replacement
/// for the turn binds the source and the recipient of each event it
/// replaces ([replacement-binds-event]), the recipient innermost. `None`
/// when the tree isn't that shape; a refusal by name when it is but says
/// what the engine can't run.
fn damage_this_turn(then: &[i::Effect]) -> Option<Result<Effect, String>> {
    let [i::Effect::Replacement { event, instead }] = then else {
        return None;
    };
    let i::Event::DealsDamageTo {
        what: source_is,
        to,
    } = &**event
    else {
        return None;
    };
    let [i::Recipient::Objects(recipient_is)] = to.as_slice() else {
        return Some(Err(
            "damage replaced to a recipient other than any one".into()
        ));
    };
    // The event's binders in the order it says them: the source, then the
    // recipient, the innermost.
    let (source, recipient) = (1, 0);
    let you = i::Filter {
        kind: Some(i::Noun::Source),
        posts: vec![Post::Controller(i::Player::You)],
        ..i::Filter::default()
    };
    if source_is.quant != Quant::One || source_is.filter != you {
        return Some(Err(
            "damage replaced from a source other than one you control".into(),
        ));
    }
    let any = i::Filter {
        kind: Some(i::Noun::Permanent),
        or: Some(Box::new(i::Filter {
            kind: Some(i::Noun::Player),
            ..i::Filter::default()
        })),
        ..i::Filter::default()
    };
    if recipient_is.quant != Quant::One || recipient_is.filter != any {
        return Some(Err(
            "damage replaced to a recipient other than any permanent or player".into(),
        ));
    }
    let [i::Effect::ThatDamage {
        source: by,
        n,
        to: same,
    }] = instead.as_slice()
    else {
        return Some(Err(
            "a damage replacement doing more than dealing that damage".into(),
        ));
    };
    if by.quant != Quant::Bound(source) || by.filter != i::Filter::default() {
        return Some(Err("damage replaced by another source's".into()));
    }
    let same_recipient = match same.as_deref() {
        None => true,
        Some([i::Recipient::Objects(o)]) => o.quant == Quant::Bound(recipient),
        Some(_) => false,
    };
    if !same_recipient {
        return Some(Err("damage replaced to another recipient".into()));
    }
    let by = match n {
        i::Amount::Twice(a) if **a == i::Amount::ThatDamage => 2,
        i::Amount::Thrice(a) if **a == i::Amount::ThatDamage => 3,
        _ => {
            return Some(Err(
                "damage replaced by other than double or triple it".into()
            ))
        }
    };
    Some(Ok(Effect::MultiplyDamageThisTurn { by }))
}

/// A card as Scryfall gives it, the fields the layers read.
pub struct Card<'a> {
    pub name: &'a str,
    pub type_line: &'a str,
    pub oracle_text: &'a str,
    pub mana_value: u32,
    pub colors: &'a [Color],
    pub pt: Option<Pt>,
}

pub struct Lowered {
    pub chars: Chars,
    pub statics: Vec<StaticAbility>,
    /// "As long as this card is in your graveyard and you control an
    /// Island, creatures you control have flying": static abilities that
    /// function only while the card is in its owner's graveyard (CR
    /// 113.6b), never on the battlefield, so they never enter with it.
    pub graveyard_statics: Vec<StaticAbility>,
    /// The abilities the layers carry but don't read, in the order of
    /// `Ability::Unread`'s index, for the state machine to run.
    pub unread: Vec<i::Ability>,
    /// The Oracle line each unread ability was read from, by the same
    /// index, so a log line's ability text can say which it is.
    pub unread_text: Vec<String>,
    /// The face's ability line each unread ability was read from, by the
    /// same index, as Insight's `LinkedBound` numbers lines; `None` for a
    /// quoted ability a line grants.
    pub unread_line: Vec<Option<usize>>,
    /// The quoted abilities its statics grant other objects ("enchanted
    /// land has \"{T}: Add one mana of any color.\""), by
    /// `Ability::Granted`'s index, for the state machine to run on the
    /// object that has one.
    pub granted: Vec<i::Ability>,
    /// The quoted abilities its own instructions grant its permanent
    /// until end of turn (Hive of the Eye Tyrant's "Whenever this
    /// creature attacks, …"), each with its place among `unread`, past
    /// the printed ones: carried as its own, but in its characteristics
    /// only while the effect lasts (CR 113.10, 613.1f).
    pub quoted: Vec<(Quoted, u16)>,
}

/// A quoted ability as Insight reads it, which tells it from any other
/// the card's text quotes: what `Effect::GrantsItself` names, for the game
/// to find among the card's `Lowered::quoted`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quoted(String);

impl Quoted {
    fn of(a: &i::Ability) -> Quoted {
        Quoted(format!("{a:?}"))
    }
}

/// "Until end of turn, this land becomes … and \"Whenever this creature
/// attacks, …\"": the quoted abilities an ability's own instructions grant
/// its source, where `Scope::effect` lowers them (`Effect::GrantsItself`).
fn quoted_for_itself(a: &i::Ability) -> Vec<&i::Ability> {
    let effects = match a {
        i::Ability::Labelled { ability, .. } | i::Ability::Let { ability, .. } => {
            return quoted_for_itself(ability)
        }
        i::Ability::Activated { effect, .. } | i::Ability::Triggered { effect, .. } => effect,
        _ => return Vec::new(),
    };
    effects
        .iter()
        .filter_map(|e| match e {
            i::Effect::During {
                dur: i::Duration::UntilEndOfTurn,
                then,
            } => Some(then),
            _ => None,
        })
        .flatten()
        .filter_map(|e| match e {
            i::Effect::GrantAbility { what, ability, .. }
                if itself(what) && matches!(**ability, i::Ability::Triggered { .. }) =>
            {
                Some(&**ability)
            }
            _ => None,
        })
        .collect()
}

/// The quoted triggered abilities an ability of a card grants its own
/// permanent until end of turn, as `Lowered::quoted` names them.
pub fn quoted_grants(a: &i::Ability) -> Vec<Quoted> {
    quoted_for_itself(a).into_iter().map(Quoted::of).collect()
}

/// The quoted passages of an Oracle line, each a log's text of the
/// ability it quotes.
fn quoted_passages(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

#[derive(Debug)]
pub enum Refusal {
    TypeLine(String),
    /// Insight couldn't read the line.
    Unparsed {
        line: String,
        at: String,
    },
    /// Insight read it, and the engine has no lowering for this node yet.
    Unlowered {
        line: String,
        node: String,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::TypeLine(t) => write!(f, "can't read the type line {t:?}"),
            Refusal::Unparsed { line, at } => write!(f, "Insight breaks at {at:?} in {line:?}"),
            Refusal::Unlowered { line, node } => write!(f, "no lowering for {node} in {line:?}"),
        }
    }
}

/// A card's characteristics outside the battlefield as far as its type
/// line, mana value and colours say, without its text: what a card in a
/// hand or library is matched by when its text can't be lowered. A
/// multi-faced card is its front face (CR 712.6a); a split card has each
/// half's types and its mana value is theirs together (CR 709.4b, 709.4c).
pub fn printed(c: &crate::deck::CardText) -> Result<Chars, Refusal> {
    let halves: Vec<&str> = match c.layout() {
        Some(crate::deck::TwoFaced::Split) => c.type_line.split("//").map(str::trim).collect(),
        _ => vec![c.type_line.split("//").next().unwrap_or("").trim()],
    };
    let (mut types, mut supertypes, mut subtypes): Types = Default::default();
    for half in halves {
        let (t, sup, sub) = type_line(half)?;
        types.extend(t);
        supertypes.extend(sup);
        subtypes.extend(sub);
    }
    // CR 702.73a, 604.3: changeling works in every zone, so a card the
    // engine can't lower is still every creature type wherever a filter
    // reads it, read off its words where Insight can't.
    let changeling = match &c.oracle {
        crate::deck::Oracle::OneFace(text) => says_changeling(text),
        crate::deck::Oracle::TwoFaces { front, .. } => match &front.oracle {
            crate::deck::Oracle::OneFace(text) => says_changeling(text),
            _ => unreachable!("a face is one face"),
        },
        // Which face says it isn't known from joined text.
        crate::deck::Oracle::Faces { joined, .. } if says_changeling(joined) => {
            return Err(Refusal::Unlowered {
                line: "Changeling".into(),
                node: "changeling on a card of faces the engine doesn't play".into(),
            })
        }
        crate::deck::Oracle::Faces { .. } => false,
    };
    if changeling {
        subtypes.extend(every_creature_type(&types)?);
    }
    Ok(Chars {
        types,
        supertypes,
        subtypes,
        colors: c.colors.iter().copied().collect(),
        abilities: BTreeSet::new(),
        pt: c.pt,
        mana_value: c.mana_value,
        controller: PlayerId(0),
    })
}

/// One card, printed: its characteristics, the static abilities that
/// generate its continuous effects, and the rest of its abilities.
/// Whether an ability of the card says it works while the card is in a
/// graveyard ("As long as this card is in your graveyard", Anger's), so
/// it functions there (CR 113.6b) and a game with the card there runs it
/// or can't go on.
pub fn works_in_graveyard(card: &Card) -> bool {
    says_itself_in(
        card,
        |z| matches!(z, i::Zone::Graveyard(_) | i::Zone::OwnersGraveyard),
        says_graveyard_zone,
    )
}

/// Whether an event is, or has among its "or"s, a card's own going to a
/// graveyard.
fn goes_to_own_graveyard(e: &i::Event) -> bool {
    match e {
        i::Event::PutInto { what, to, from } => {
            what.quant == Quant::SelfRef
                && matches!(
                    to,
                    i::Zone::AGraveyard | i::Zone::Graveyard(_) | i::Zone::OwnersGraveyard
                )
                && !matches!(from, i::Zone::Battlefield)
        }
        i::Event::Or(es) => es.iter().any(goes_to_own_graveyard),
        _ => false,
    }
}

fn triggers_going_to_graveyard(t: &i::Trigger) -> bool {
    match t {
        i::Trigger::When(e) | i::Trigger::WhenAndAt(e, _) => goes_to_own_graveyard(e),
        i::Trigger::InterveningIf(t, _) => triggers_going_to_graveyard(t),
        i::Trigger::At(_) | i::Trigger::State(_) => false,
    }
}

/// Whether the card has an ability that triggers on its own going to a
/// graveyard (CR 113.6k: Emrakul, the Aeons Torn's "When Emrakul is put
/// into a graveyard from anywhere") or replaces it (CR 614.1a: Darksteel
/// Colossus's "would be put into a graveyard from anywhere"), which a card
/// the engine can't run would leave undone. Its words are read as well as
/// Insight's tree.
pub fn triggers_on_own_graveyard(card: &Card) -> bool {
    let face = Face {
        name: card.name,
        type_line: card.type_line,
        text: card.oracle_text,
    };
    read_face(&face, card.name).into_iter().any(|line| {
        // Darksteel Colossus's "If Darksteel Colossus would be put into
        // a graveyard from anywhere, ... instead" is a replacement, not
        // a trigger, but leaves the card just as wrong in a graveyard.
        says_goes_to_own_graveyard(&line.text)
            || matches!(&line.parsed, Ok(i::Ability::Triggered { trigger, .. })
                    if triggers_going_to_graveyard(trigger))
    })
}

/// Whether words say a card goes to a graveyard from somewhere: Kozilek's
/// "is put into a graveyard from anywhere", Darksteel Colossus's "would be
/// put into a graveyard from anywhere", Gaea's Blessing's "is put into
/// your graveyard from your library". Read of a card the engine can't run,
/// so it may say more than that.
pub fn says_goes_to_own_graveyard(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("into a graveyard from") || text.contains("into your graveyard from")
}

/// Whether an ability of the card says the card is exiled (Senu,
/// Keen-Eyed Protector's "if this card is exiled"), so it functions there
/// (CR 113.6b). A line Insight can't read is judged by its words.
pub fn works_in_exile(card: &Card) -> bool {
    says_itself_in(card, |z| matches!(z, i::Zone::Exile), says_exile_zone)
}

/// Whether a card's words say it is exiled, read without Insight.
pub fn says_exile_zone(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("is exiled") || text.contains("in exile")
}

/// Whether an ability of the card says the card itself is in a zone
/// `zone` matches, or a line Insight can't read `says` it.
fn says_itself_in(card: &Card, zone: fn(&i::Zone) -> bool, says: fn(&str) -> bool) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool, fn(&i::Zone) -> bool);
    impl Visitor for Finds {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut i::Ability) -> bool {
            true
        }
        fn condition(&mut self, c: &mut i::Condition) {
            if let i::Condition::In { what, zone } = c {
                self.0 |= what.quant == Quant::SelfRef && (self.1)(zone);
            }
        }
    }
    let face = Face {
        name: card.name,
        type_line: card.type_line,
        text: card.oracle_text,
    };
    let mut finds = Finds(false, zone);
    for line in read_face(&face, card.name) {
        match line.parsed {
            Ok(mut a) => a.walk(&mut finds),
            // A line Insight can't read may still say its zone: taken as
            // one that does, rather than as none.
            Err(_) => finds.0 |= says(&line.text),
        }
    }
    finds.0
}

/// Whether instructions name their ability's source anywhere in them,
/// "it", "this creature", its power.
///
/// Not "cards exiled with it" (`ExiledWith(SelfRef)`): that names the
/// source as what exiled them (CR 607.2a), which the engine follows by
/// the source object, not as an instruction on its card.
fn names_itself(effects: &[i::Effect]) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool, usize);
    impl Visitor for Finds {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if itself(o) && self.1 > 0 {
                self.1 -= 1;
            } else {
                self.0 |= o.quant == Quant::SelfRef;
            }
            self.1 += o
                .filter
                .posts
                .iter()
                .filter(|p| matches!(p, Post::ExiledWith(s) if itself(s)))
                .count();
            true
        }
    }
    let mut finds = Finds(false, 0);
    for e in effects {
        e.clone().walk(&mut finds);
    }
    finds.0
}

/// Whether instructions name "the cards exiled with" their source, which
/// the engine follows by the source object (CR 607.2a).
fn names_exiled_with_itself(effects: &[i::Effect]) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool);
    impl Visitor for Finds {
        fn enter(&mut self, o: &mut Objects) -> bool {
            self.0 |= o
                .filter
                .posts
                .iter()
                .any(|p| matches!(p, Post::ExiledWith(s) if itself(s)));
            true
        }
    }
    let mut finds = Finds(false);
    for e in effects {
        e.clone().walk(&mut finds);
    }
    finds.0
}

/// Whether instructions add mana anywhere in them, a nested ability's
/// aside.
fn adds_mana(effects: &[i::Effect]) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool);
    impl Visitor for Finds {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn effect(&mut self, e: &mut i::Effect) {
            self.0 |= matches!(e, i::Effect::AddMana(_));
        }
    }
    let mut finds = Finds(false);
    for e in effects {
        e.clone().walk(&mut finds);
    }
    finds.0
}

/// Whether an ability, or one it grants, attaches its own source.
fn attaches_itself(a: &i::Ability) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool);
    impl Visitor for Finds {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut i::Ability) -> bool {
            true
        }
        fn effect(&mut self, e: &mut i::Effect) {
            self.0 |= matches!(e, i::Effect::Attach { what, .. } if itself(what));
        }
    }
    let mut finds = Finds(false);
    a.clone().walk(&mut finds);
    finds.0
}

/// Whether an ability of the card adds mana and isn't a mana ability the
/// engine reads as one: Crumbling Vestige's "When this land enters, add
/// one mana of any color." What such a permanent could produce (CR 106.7)
/// is more than its mana abilities say. A line Insight can't read is
/// judged by its words.
pub fn adds_mana_otherwise(card: &Card) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool);
    impl Visitor for Finds {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        // A nested ability too: one it grants, the permanent may
        // have.
        fn ability(&mut self, _: &mut i::Ability) -> bool {
            true
        }
        fn effect(&mut self, e: &mut i::Effect) {
            self.0 |= matches!(e, i::Effect::AddMana(_));
        }
    }
    let face = Face {
        name: card.name,
        type_line: card.type_line,
        text: card.oracle_text,
    };
    read_face(&face, card.name)
        .into_iter()
        .any(|line| match line.parsed {
            Ok(a) if read_as_mana_ability(&a) => false,
            Ok(mut a) => {
                let mut finds = Finds(false);
                a.walk(&mut finds);
                finds.0
            }
            Err(_) => says_adds_mana(&line.text),
        })
}

/// Whether the engine reads this line as a mana ability, under the
/// ability words and `Let`s around it: Cavern of Souls's "a creature spell
/// of the chosen type" its mana is spent on is bound so.
fn read_as_mana_ability(mut a: &i::Ability) -> bool {
    let mut bind: &[Objects] = &[];
    loop {
        match a {
            i::Ability::Labelled { ability, .. } => a = ability,
            i::Ability::Let { ability, bind: b } => {
                bind = b;
                a = ability
            }
            _ => break,
        }
    }
    crate::mana::mana_ability(a, bind).is_some()
}

/// Whether a line of a card's words is its changeling keyword, read
/// without Insight: "Changeling", alone or before its reminder text.
pub fn says_changeling(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim();
        l == "Changeling" || l.starts_with("Changeling (")
    })
}

/// "This object is every creature type" (CR 702.73a), for an object of
/// these card types: only a creature or kindred has creature types (CR
/// 205.3d). Each read as a type line's word is, so a filter matches it.
fn every_creature_type(types: &BTreeSet<CardType>) -> Result<Vec<Subtype>, Refusal> {
    let refused = |node: String| Refusal::Unlowered {
        line: "Changeling".into(),
        node,
    };
    if !types.contains(&CardType::Creature) && !types.contains(&CardType::Kindred) {
        return Err(refused(
            "changeling on neither a creature nor a kindred".into(),
        ));
    }
    let every: Vec<Subtype> = vivisurgeons_insight::vocab::vocab()
        .creature_types
        .iter()
        .map(|t| subtype(t, types))
        .collect();
    if let Some(t) = every.iter().find(|t| !matches!(t, Subtype::Creature(_))) {
        return Err(refused(format!(
            "changeling's creature type {t:?} read as another kind"
        )));
    }
    Ok(every)
}

/// Whether words say mana is added, read without Insight.
pub fn says_adds_mana(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("add {") || text.contains("add one mana") || text.contains(" mana of ")
}

/// Whether a card's words say it is in a graveyard ("as long as ~ is in
/// your graveyard"), read without Insight, where Insight can't.
pub fn says_graveyard_zone(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("in your graveyard") || text.contains("in a graveyard")
}

pub fn card(card: &Card) -> Result<Lowered, Refusal> {
    let (types, supertypes, subtypes) = type_line(card.type_line)?;
    let mut lowered = Lowered {
        chars: Chars {
            types,
            supertypes,
            subtypes,
            colors: card.colors.iter().copied().collect(),
            abilities: BTreeSet::new(),
            pt: card.pt,
            mana_value: card.mana_value,
            controller: PlayerId(0),
        },
        statics: Vec::new(),
        graveyard_statics: Vec::new(),
        unread: Vec::new(),
        unread_text: Vec::new(),
        unread_line: Vec::new(),
        granted: Vec::new(),
        quoted: Vec::new(),
    };
    let face = Face {
        name: card.name,
        type_line: card.type_line,
        text: card.oracle_text,
    };
    // Each line of a station symbol's static ability, by its place among
    // the statics, its threshold and the line it was read from. Every
    // line of a striation is one (CR 722.2), its symbol's threshold on it
    // ([station-striation]).
    let mut rows: Vec<(usize, u32, String)> = Vec::new();
    for (k, line) in read_face(&face, card.name).into_iter().enumerate() {
        let ability = line.parsed.map_err(|b| Refusal::Unparsed {
            line: line.text.clone(),
            at: b.at,
        })?;
        let row = match ability {
            i::Ability::Station { at_least, .. } => Some(at_least),
            _ => None,
        };
        // An Aura or a Fortification attaching itself moves onto what it
        // could enchant or fortify (CR 701.3a, 303.4j, 301.6), which the
        // game doesn't check: refused by its type line here, and by what
        // it is as the instruction resolves too.
        if ["Aura", "Fortification"].iter().any(|s| {
            lowered
                .chars
                .subtypes
                .contains(&Subtype::Other((*s).into()))
        }) && attaches_itself(&ability)
        {
            return Err(Refusal::Unlowered {
                line: line.text.clone(),
                node: "Effect::Attach of an Aura or Fortification".into(),
            });
        }
        lowered
            .ability(ability)
            .map_err(|node| Refusal::Unlowered {
                line: line.text.clone(),
                node,
            })?;
        if let Some(at_least) = row {
            rows.push((lowered.statics.len() - 1, at_least, line.text.clone()));
        }
        let read = lowered.unread.len();
        lowered.unread_text.resize(read, line.text.clone());
        lowered.unread_line.resize(read, Some(k));
    }
    // CR 722.2b–c: a station card's power and toughness box is part of
    // the static ability of the striation it is printed in, making this
    // permanent a creature, whatever else that striation's abilities
    // apply to, and the card has none elsewhere. Only the reminder text
    // says which striation that is, and Insight doesn't read reminder
    // text, so only a card with one station symbol is read.
    if let (Some(pt), Some((k, first, text))) = (lowered.chars.pt, rows.first()) {
        if rows.iter().any(|(_, at_least, _)| at_least != first) {
            return Err(Refusal::Unlowered {
                line: text.clone(),
                node: "a station card's power and toughness among several thresholds".into(),
            });
        }
        let condition = lowered.statics[*k].condition.clone();
        lowered.statics.push(StaticAbility {
            filter: Filter(vec![Pred::Itself]),
            ops: vec![
                Op::AddTypes([CardType::Creature].into()),
                Op::SetBasePt(PtValue::Fixed(pt)),
            ],
            condition,
        });
        lowered.chars.pt = None;
    }
    // Past the printed abilities, so their places stay as they were. Only
    // a line whose quoted passages are those abilities, one each, tells
    // each its text; one that doesn't isn't carried, and granting it is
    // refused as it resolves.
    for n in 0..lowered.unread.len() {
        let quoted: Vec<i::Ability> = quoted_for_itself(&lowered.unread[n])
            .into_iter()
            .cloned()
            .collect();
        let passages = quoted_passages(&lowered.unread_text[n]);
        if passages.len() != quoted.len() {
            continue;
        }
        let passages: Vec<String> = passages.into_iter().map(str::to_string).collect();
        for (a, text) in quoted.into_iter().zip(passages) {
            let q = Quoted::of(&a);
            if lowered.quoted.iter().any(|(had, _)| *had == q) {
                continue;
            }
            let index = lowered.unread.len() as u16;
            lowered.unread.push(a);
            lowered.unread_text.push(text);
            lowered.unread_line.push(None);
            lowered.quoted.push((q, index));
        }
    }
    Ok(lowered)
}

impl Lowered {
    /// Carry an ability the layers don't read, so an effect can still
    /// remove it, and the state machine can run it.
    fn unread(&mut self, ability: i::Ability) {
        let index = self.unread.len() as u16;
        self.chars.abilities.insert(Ability::Unread(index));
        self.unread.push(ability);
    }

    /// One ability, or the name of the node it can't lower.
    fn ability(&mut self, ability: i::Ability) -> Result<(), String> {
        match ability {
            // An ability word adds no rules (CR 207.2c): what it labels is
            // the ability.
            i::Ability::Labelled { ability, .. } => self.ability(*ability)?,
            // An X the whole ability defines because it counts or describes
            // its targets (Insight's [where-x-binds]): run with the X
            // defined in its list, where the state machine reads it.
            i::Ability::Where { x, ability } => self.ability(i::where_inside(&x, &ability))?,
            // Carried with its binders, since the state machine resolves
            // them: the targets, the trigger's objects.
            a if carried(&a) => self.unread(a),
            i::Ability::Static(parts) => match graveyard_static(&parts)? {
                Some(s) => self.graveyard_statics.push(s),
                None => {
                    let s = static_ability(&parts, &[], &mut self.granted)?;
                    self.statics.push(s)
                }
            },
            // A static's objects, bound so another sentence of it can say
            // "its" ([binders] in Insight's semantics log).
            i::Ability::Let { bind, ability } => match *ability {
                i::Ability::Static(parts) => {
                    let s = static_ability(&parts, &bind, &mut self.granted)?;
                    self.statics.push(s)
                }
                // Hideaway's binder is the card it exiles, for the line that
                // plays it (CR 702.75a).
                i::Ability::Keywords(ks) if ks.iter().all(|k| keyword(k).is_none()) => {
                    self.unread(i::Ability::Let {
                        bind,
                        ability: Box::new(i::Ability::Keywords(ks)),
                    })
                }
                other => return Err(short(&other)),
            },
            i::Ability::Station { at_least, ability } => {
                let condition =
                    Condition::CountersOnItself(Counter::named("charge"), Count::AtLeast(at_least));
                let s = granted_while(condition, "a station symbol", *ability, &mut self.granted)?;
                self.statics.push(s)
            }
            // CR 702.178a: "Max speed — [Ability]" means "As long as your
            // speed is 4, this object has '[Ability].'"
            i::Ability::KeywordOn {
                keyword: i::Prefix::MaxSpeed,
                ability,
            } => {
                let s = granted_while(
                    Condition::MaxSpeed,
                    "max speed",
                    *ability,
                    &mut self.granted,
                )?;
                self.statics.push(s)
            }
            i::Ability::Keywords(keywords) => {
                for k in keywords {
                    // CR 702.73a: "Changeling" means "This object is every
                    // creature type", a characteristic-defining ability
                    // that works everywhere (CR 604.3), so it is applied
                    // first in layer 4 (CR 613.3) and no later effect
                    // removing the ability undoes it: the card's own
                    // characteristics, in every zone. Only an object with
                    // creature types to have (CR 205.3d).
                    if k.name.eq_ignore_ascii_case("changeling") && k.param.is_none() {
                        let every =
                            every_creature_type(&self.chars.types).map_err(|r| match r {
                                Refusal::Unlowered { node, .. } => node,
                                other => other.to_string(),
                            })?;
                        self.chars.subtypes.extend(every);
                        continue;
                    }
                    if let Some(n) = printed_toxic(&k) {
                        self.chars
                            .abilities
                            .insert(Ability::Keyword(Keyword::Toxic(n)));
                        continue;
                    }
                    match keyword(&k) {
                        Some(ks) => {
                            for k in ks {
                                self.chars.abilities.insert(Ability::Keyword(k));
                            }
                        }
                        // Ward, flash, reach: the layers carry what they don't
                        // grant or remove by name.
                        None => self.unread(i::Ability::Keywords(vec![k])),
                    }
                }
            }
            other => return Err(short(&other)),
        }
        Ok(())
    }
}

/// What the layers carry unread. A spell's instructions are an ability too
/// (CR 113.3a), run as it resolves; a loyalty ability is activated (CR
/// 606.1), a chapter ability triggered (CR 715.2b).
fn carried(a: &i::Ability) -> bool {
    match a {
        i::Ability::Triggered { .. }
        | i::Ability::Activated { .. }
        | i::Ability::Spell(_)
        | i::Ability::Loyalty { .. }
        | i::Ability::Chapter { .. }
        | i::Ability::DieRow { .. }
        | i::Ability::Spree { .. }
        | i::Ability::Tiered(_)
        | i::Ability::OpeningHandAction(_) => true,
        // A grant of escape gives cards in a graveyard an ability (CR
        // 613.1f), which the state machine offers as a cast from there:
        // no permanent's characteristics change.
        i::Ability::Static(parts) => {
            parts.iter().all(not_characteristics) || grants_escape(&[], parts).is_some()
        }
        i::Ability::Let { ability, .. } | i::Ability::Labelled { ability, .. } => carried(ability),
        // Power-up's and exhaust's rules ride on the activated ability (CR
        // 702.193a, 702.177a).
        i::Ability::KeywordOn {
            keyword: i::Prefix::PowerUp | i::Prefix::Exhaust,
            ability,
        } => carried(ability),
        _ => false,
    }
}

/// The binder a reference names, as an index into `scope` (a `Let`'s
/// `bind`, outermost first), counting de Bruijn from the innermost.
fn binder(o: &Objects, scope: &[Objects]) -> Option<usize> {
    match o.quant {
        Quant::Bound(i) | Quant::Introduced(i) => scope.len().checked_sub(1 + i as usize),
        _ => None,
    }
}

/// The objects a reference names, or the objects themselves.
fn resolve<'a>(o: &'a Objects, scope: &'a [Objects]) -> Result<&'a Objects, String> {
    match o.quant {
        Quant::Bound(_) | Quant::Introduced(_) => binder(o, scope)
            .map(|b| &scope[b])
            .ok_or_else(|| "a reference out of scope".into()),
        _ => Ok(o),
    }
}

/// Static abilities that change no characteristic of any object: rules,
/// costs, permissions, replacement and prevention effects, and effects on
/// players (CR 613.10–11, 614, 615, 601.2f). The layers carry them unread.
/// What isn't listed may change one, so lowering it is refused rather than
/// carried, and a characteristic is never dropped. "As this enters" is
/// here only as a shock land's choice: setting power and toughness as it
/// enters is a copiable effect, layer 1 (CR 613.2a).
fn not_characteristics(s: &i::Static) -> bool {
    use i::Static::*;
    match s {
        AsEnters { what, then } => {
            what.quant == Quant::SelfRef
                && (pays_life_or_tapped(then).is_some()
                    || reveals_or_tapped(then).is_some()
                    || chooses_creature_type(then)
                    || chooses_card_name(then)
                    || chooses_color(then).is_some())
        }
        // "You may have this land enter tapped as a copy of any land on
        // the battlefield": a replacement effect on its own entering (CR
        // 614.1c, 707.5), whose copy the state machine makes.
        EntersAsCopy { what, .. } => what.quant == Quant::SelfRef,
        // "If you control two or more other lands, this land enters
        // tapped."
        If { then, .. } => !then.is_empty() && then.iter().all(not_characteristics),
        // Kirtar's Desire's "Enchanted creature can't block as long as
        // there are seven or more cards in your graveyard": a rule while
        // it holds (CR 508.1c, 509.1b), whatever the condition, which
        // `combat_rule` reads or refuses.
        AsLongAs { then, .. } if combat_rule(std::slice::from_ref(s)).is_some() => !then.is_empty(),
        // Trinisphere's "As long as this artifact is untapped, each spell
        // that would cost less than three mana …": a cost (CR 601.2f),
        // which `cost_floor` reads or refuses.
        AsLongAs { .. } if cost_floor(std::slice::from_ref(s)).is_some() => true,
        // "During your turn, spells you cast cost {1} less": a rule while
        // it holds.
        AsLongAs {
            cond: i::Condition::ItsYourTurn,
            then,
            ..
        } => !then.is_empty() && then.iter().all(not_characteristics),
        // "You may cast this card from your graveyard as long as you
        // control a Zombie": a permission while it holds (CR 601.3).
        AsLongAs {
            cond: i::Condition::YouControl(_),
            then,
            ..
        } => !then.is_empty() && then.iter().all(|s| matches!(s, PlayFrom { .. })),
        // "Once during each of your turns, you may cast a permanent spell
        // with mana value 2 or less from your graveyard": a permission
        // (CR 601.3).
        Once { then, .. } => !then.is_empty() && then.iter().all(|s| matches!(s, PlayFrom { .. })),
        // "This spell costs {X} less to cast, where X is …": a cost (CR
        // 601.2f), which `own_cost_change` reads or refuses.
        Where { inner, .. } => matches!(&**inner, CostChange { .. }),
        _ => listed_not_characteristics(s),
    }
}

/// "As this enchantment enters, choose a creature type" (CR 614.12a).
pub fn chooses_creature_type(then: &[i::Effect]) -> bool {
    matches!(then, [i::Effect::Choose(i::Choice::CreatureType)])
}

/// Uncharted Haven's "As it enters, choose a color": any of the five
/// (CR 105.4); Thriving Bluff's "choose a color other than red": any but
/// those named. A word that names no color is refused by name.
pub fn chooses_color(then: &[i::Effect]) -> Option<Result<Vec<Color>, String>> {
    const ALL: [Color; 5] = [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ];
    match then {
        [i::Effect::Choose(i::Choice::Color)] => Some(Ok(ALL.to_vec())),
        [i::Effect::Choose(i::Choice::Except { of, but })] if **of == i::Choice::Color => {
            Some((|| {
                let mut but_colors = Vec::new();
                for word in but {
                    let c = ALL
                        .into_iter()
                        .find(|c| format!("{c:?}").eq_ignore_ascii_case(word))
                        .ok_or_else(|| format!("a color chosen other than {word}"))?;
                    but_colors.push(c);
                }
                Ok(ALL
                    .into_iter()
                    .filter(|c| !but_colors.contains(c))
                    .collect())
            })())
        }
        _ => None,
    }
}

/// Pithing Needle's "As this artifact enters, choose a card name": any
/// card's name (CR 614.12a, 201.4).
pub fn chooses_card_name(then: &[i::Effect]) -> bool {
    matches!(then, [i::Effect::Choose(i::Choice::CardName(f))]
        if *f == (i::Filter { kind: Some(i::Noun::Card), ..i::Filter::default() }))
}

/// A static on a permanent that closes the graveyards for every player
/// while it is there: a "can't" over what a rule or effect would do (CR
/// 101.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraveyardLock {
    /// Kunoros's "Creature cards in graveyards can't enter the
    /// battlefield": a card in any graveyard the filter matches, by its
    /// characteristics there, stays where it is.
    CantEnter(CardFilter),
    /// Kunoros's "Players can't cast spells from graveyards".
    CantCast,
}

/// A static closing the graveyards, as `GraveyardLock`, or `None` for any
/// other static. Said of libraries too (Grafdigger's Cage), it is refused.
pub fn graveyard_lock(parts: &[i::Static]) -> Option<Result<GraveyardLock, String>> {
    match parts {
        [i::Static::Restrict {
            what,
            rule: i::Restriction::CantEnterBattlefield,
        }] => Some((|| {
            if what.quant != Quant::Plural || what.filter.posts != [Post::In(i::Zone::AGraveyard)] {
                return Err(
                    "cards that can't enter the battlefield from other than graveyards".into(),
                );
            }
            card_filter(&Objects {
                quant: Quant::One,
                filter: i::Filter {
                    posts: Vec::new(),
                    ..what.filter.clone()
                },
            })
            .map(GraveyardLock::CantEnter)
        })()),
        [i::Static::PlayerRestrict {
            who: i::Player::Each,
            rules,
        }] => match rules.as_slice() {
            [i::PlayerRule::CantCast(o)] => Some(
                if o.quant == Quant::Plural
                    && o.filter
                        == (i::Filter {
                            kind: Some(i::Noun::Spell),
                            posts: vec![Post::CastFrom(i::Zone::AGraveyard)],
                            ..i::Filter::default()
                        })
                {
                    Ok(GraveyardLock::CantCast)
                } else {
                    Err("a cast restriction other than spells from graveyards".into())
                },
            ),
            _ => None,
        },
        _ => None,
    }
}

/// A static keeping players from casting spells or from activating the
/// abilities of permanents of some card types (CR 101.2, 602.5), mana
/// abilities among them (CR 605.1a). "Artifacts" with no zone said are
/// permanents (CR 109.2), so a card's cycling or an ability that works
/// from a graveyard is still theirs to activate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lockout {
    pub binds: Locked,
    /// Whether they can't cast spells either.
    pub spells: bool,
    pub sources: Vec<CardType>,
}

/// Whom a `Lockout` binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locked {
    /// Grand Abolisher's "During your turn, your opponents can't cast
    /// spells or activate abilities of artifacts, creatures, or
    /// enchantments.": each opponent of its controller, while that
    /// controller is the active player.
    OpponentsDuringYourTurn,
    /// Stony Silence's "Activated abilities of artifacts can't be
    /// activated.": every player, its controller too.
    Everyone,
}

/// A static as `Lockout`, or `None` for any other static. A restriction
/// of some spells, or of abilities by more than their permanent's card
/// type, is refused.
pub fn lockout(parts: &[i::Static]) -> Option<Result<Lockout, String>> {
    match parts {
        [i::Static::AsLongAs {
            cond: i::Condition::ItsYourTurn,
            then,
            ..
        }] => {
            let [i::Static::PlayerRestrict {
                who: i::Player::EachOpponent,
                rules,
            }] = then.as_slice()
            else {
                return None;
            };
            Some((|| {
                let [i::PlayerRule::CantCast(spells), i::PlayerRule::CantActivateAbilitiesOf(of)] =
                    rules.as_slice()
                else {
                    return Err(
                        "a restriction during your turn other than spells and abilities".into(),
                    );
                };
                if spells.quant != Quant::Plural
                    || spells.filter
                        != (i::Filter {
                            kind: Some(i::Noun::Spell),
                            ..i::Filter::default()
                        })
                {
                    return Err("a cast restriction during your turn to some spells".into());
                }
                Ok(Lockout {
                    binds: Locked::OpponentsDuringYourTurn,
                    spells: true,
                    sources: locked_types(of)?,
                })
            })())
        }
        [i::Static::Restrict {
            what,
            rule: i::Restriction::NoActivatedAbilities,
        }] if what.quant == Quant::Plural => Some(locked_types(what).map(|sources| Lockout {
            binds: Locked::Everyone,
            spells: false,
            sources,
        })),
        _ => None,
    }
}

/// "artifacts, creatures, or enchantments": permanents by card type alone.
fn locked_types(of: &Objects) -> Result<Vec<CardType>, String> {
    let unqualified = i::Filter {
        alts: of.filter.alts.clone(),
        ..i::Filter::default()
    };
    if of.quant != Quant::Plural || of.filter != unqualified || of.filter.alts.is_empty() {
        return Err("an activation restriction of other than permanents by type".into());
    }
    of.filter
        .alts
        .iter()
        .map(|alt| match alt.as_slice() {
            [i::Adj::Type(t)] => card_type(t),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| "an activation restriction of other than permanents by type".into())
}

/// Pithing Needle's "Activated abilities of sources with the chosen name
/// can't be activated unless they're mana abilities" (CR 602.5, 605.1a):
/// the name is the one its permanent chose as it entered.
pub fn bans_named_activations(parts: &[i::Static]) -> bool {
    matches!(parts, [i::Static::Restrict {
        what,
        rule: i::Restriction::NoNonManaActivatedAbilities,
    }] if what.quant == Quant::Plural
        && what.filter == (i::Filter {
            kind: Some(i::Noun::Source),
            posts: vec![Post::WithChosenName],
            ..i::Filter::default()
        }))
}

/// Authority of the Consuls' "Creatures your opponents control enter
/// tapped.": a static of one permanent replacing how others enter (CR
/// 614.1d), the filter they must match as they would exist on the
/// battlefield (CR 614.12). `None` for a card's "this enters tapped".
pub fn taps_entering(parts: &[i::Static]) -> Option<Result<Filter, String>> {
    match parts {
        [i::Static::EntersTapped(what)] if what.quant != Quant::SelfRef => Some(objects(what)),
        _ => None,
    }
}

/// "You may exert this creature as it attacks", an optional cost to attack
/// (CR 701.43d, 508.1g), and the "When you do, …" printed in the same
/// paragraph, a triggered ability linked to it (CR 607.2h), read
/// as a trigger on the permanent's own exerting. `None` if the static
/// isn't one.
pub fn exert(parts: &[i::Static]) -> Option<Result<Option<Triggered>, String>> {
    let [i::Static::ExertAsAttacks { what, then }] = parts else {
        return None;
    };
    if !itself(what) {
        return Some(Err("ExertAsAttacks of other than itself".into()));
    }
    Some(match then.as_slice() {
        [] => Ok(None),
        [i::Effect::WhenYouDo(effects)] => {
            let on = i::Trigger::When(Box::new(i::Event::Exerts {
                who: i::Player::You,
                what: what.clone(),
            }));
            triggered(&[], &on, effects, &[]).map(Some)
        }
        _ => Err(format!("ExertAsAttacks then {}", short(then))),
    })
}

/// Mox Diamond's "If this artifact would enter, you may discard a land
/// card instead. If you do, put this artifact onto the battlefield. If
/// you don't, put it into its owner's graveyard.": the card discarded.
pub fn discard_to_enter(event: &i::Event, instead: &[i::Effect]) -> Option<CardFilter> {
    let i::Event::Enters {
        what,
        under: None,
        state: None,
    } = event
    else {
        return None;
    };
    let me = |o: &Objects| o.quant == Quant::SelfRef && o.filter == i::Filter::default();
    let moved = |e: &[i::Effect], zone: i::Zone| {
        matches!(e, [i::Effect::Move { what, from: None, to, tapped: false, transformed: false, under: None, order: None }]
            if me(what) && *to == zone)
    };
    match instead {
        [i::Effect::May {
            who: i::Player::You,
            then,
        }, i::Effect::IfYouDo(enters), i::Effect::IfYouDont(not)]
            if me(what)
                && moved(enters, i::Zone::Battlefield)
                && moved(not, i::Zone::OwnersGraveyard) =>
        {
            match then.as_slice() {
                [i::Effect::Discard {
                    who: i::Player::You,
                    what,
                }] => card_filter(what).ok(),
                _ => None,
            }
        }
        _ => None,
    }
}

/// "As this land enters, you may reveal a Forest or Plains card from your
/// hand. If you don't, this land enters tapped": the cards it may reveal,
/// for a replacement effect whose choice is made before the permanent
/// enters (CR 614.1c, 614.12a). Revealing moves nothing (CR 701.20b).
pub fn reveals_or_tapped(then: &[i::Effect]) -> Option<CardFilter> {
    let [i::Effect::May {
        who: i::Player::You,
        then: reveal,
    }, i::Effect::IfYouDont(otherwise)] = then
    else {
        return None;
    };
    let (
        [i::Effect::Reveal {
            who: i::Player::You,
            what,
        }],
        [i::Effect::EntersTapped(o)],
    ) = (reveal.as_slice(), otherwise.as_slice())
    else {
        return None;
    };
    if o.quant != Quant::SelfRef || what.filter.posts != [Post::In(i::Zone::Hand(i::Player::You))] {
        return None;
    }
    // Only basic land types: a card's are read off its printed type line,
    // and changeling, a characteristic-defining ability that works in a
    // hand, makes a card every creature type (CR 702.73a, 205.3i), which
    // Gilt-Leaf Palace's "Elf card" would have to read.
    let basic = |alt: &Vec<Adj>| {
        matches!(alt.as_slice(), [Adj::Subtype(t)]
            if ["forest", "island", "mountain", "plains", "swamp"].contains(&t.as_str()))
    };
    if what.filter.alts.is_empty() || !what.filter.alts.iter().all(basic) {
        return None;
    }
    let mut card = what.clone();
    card.filter.posts.clear();
    card_filter(&card).ok()
}

/// "As this land enters, you may pay 2 life. If you don't, it enters
/// tapped": the life, for a replacement effect whose choice is made before
/// the permanent enters (CR 614.1c, 614.12a).
pub fn pays_life_or_tapped(then: &[i::Effect]) -> Option<u32> {
    match then {
        [i::Effect::May {
            who: i::Player::You,
            then: pay,
        }, i::Effect::IfYouDont(otherwise)] => match (pay.as_slice(), otherwise.as_slice()) {
            (
                [i::Effect::Pay {
                    who: i::Player::You,
                    cost,
                }],
                [i::Effect::EntersTapped(o)],
            ) if o.quant == Quant::SelfRef => match cost.as_slice() {
                [i::Cost::PayLife(i::Amount::N(n))] => Some(*n),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

fn listed_not_characteristics(s: &i::Static) -> bool {
    use i::Static::*;
    matches!(
        s,
        X(_) | Restrict { .. }
            | EntersTapped { .. }
            | EntersTappedUnless { .. }
            | EntersUntapped { .. }
            | EntersWithCounters { .. }
            | EscapesWithCounters { .. }
            | EntersPrepared { .. }
            | CostChange { .. }
            | CostFloor { .. }
            | CostChangePer { .. }
            | AbilityCostChange { .. }
            | AbilityAdditionalCost { .. }
            | ActivatedCostChange { .. }
            | AdditionalCost { .. }
            | AdditionalCostFor { .. }
            | OptionalAdditionalCost { .. }
            | AlternativeCost { .. }
            | PaysRather { .. }
            | CastPaying { .. }
            | CastWithoutPaying
            | CastFromUsing { .. }
            | CastAsThoughFlash { .. }
            | CastAsThoughFlashFor { .. }
            | CastOnlyAsSorcery { .. }
            | CastSpending { .. }
            | ActivateAsThoughHaste { .. }
            | ActivationsPerTurn { .. }
            | AssignAsThoughUnblocked { .. }
            | ExtraLand { .. }
            | PlayerRestrict { .. }
            | PermissionRules { .. }
            | PlayFrom { .. }
            | PlayWithTopRevealed { .. }
            | PlayWithHandRevealed { .. }
            | LookAtTopAnyTime
            | LookAt { .. }
            | UntapDuring { .. }
            | NoMaxHandSize(_)
            | MaxHandSizeIs { .. }
            | YouHave { .. }
            | SkipStep { .. }
            | CanBeCommander
            | LegendRuleDoesntApply(_)
            | KeepsMana { .. }
            | DeckCanHave { .. }
            | Replacement { .. }
            | AdditionalTrigger { .. }
            | EnteringDoesntTrigger { .. }
            | ProtectionDoesntRemove { .. }
            | PreventDamage { .. }
            | PreventNoncombat { .. }
            | CantCauseSearch { .. }
            | SpendAsAnyColor { .. }
            | SpendAsAnyType { .. }
            | ExertAsAttacks { .. }
            | Goaded { .. }
    )
}

/// What a resolving effect leaves on the objects it was told to affect: the
/// continuous effect, and counters put on them. Which objects is the state
/// machine's: the targets chosen, or the set an "all" matched as it
/// resolved (CR 611.2c). How long it lasts is the state machine's too.
pub struct Resolution {
    pub ops: Vec<Op>,
    pub counters: Vec<(Counter, u32)>,
}

/// CR 701.66a: what an earthbent land becomes, "a 0/0 land creature
/// with haste in addition to its other types".
fn earthbent() -> Vec<Op> {
    vec![
        Op::AddTypes([CardType::Land, CardType::Creature].into()),
        Op::SetBasePt(PtValue::Fixed(pt(0, 0))),
        Op::Grant(Ability::Keyword(Keyword::Haste)),
    ]
}

/// One effect of a spell or an ability, as it resolves.
pub fn resolution(effect: &i::Effect) -> Result<Resolution, Refusal> {
    let refuse = || Refusal::Unlowered {
        line: format!("{effect:?}"),
        node: short(effect),
    };
    match effect {
        // CR 701.66a: "Target land you control becomes a 0/0 land creature
        // with haste in addition to its other types. Put N +1/+1 counters
        // on it." Its return-to-the-battlefield trigger is the state
        // machine's.
        i::Effect::Action {
            name,
            n: Some(i::Amount::N(n)),
            ..
        } if name == "earthbend" => Ok(Resolution {
            ops: earthbent(),
            counters: vec![(Counter::PlusOne, *n)],
        }),
        // "Target creature gets +3/+3 until end of turn."
        i::Effect::Modify { pt: p, gains, .. } => {
            let mut ops = Vec::new();
            if let Some(p) = p {
                ops.push(Op::ModifyPt(
                    fixed(p).filter(|_| p.signed).ok_or_else(refuse)?,
                ));
            }
            for k in gains {
                for k in keyword(k).ok_or_else(refuse)? {
                    ops.push(Op::Grant(Ability::Keyword(k)));
                }
            }
            Ok(Resolution {
                ops,
                counters: vec![],
            })
        }
        // Mirkwood Meditator's "this creature's base power and toughness
        // become 4/2 until end of turn": both set in layer 7b (CR 613.4b),
        // under any modification of layer 7c. A size counted from the
        // game ("equal to Galion's power and toughness") is refused, and
        // so is one stat set alone.
        i::Effect::BaseBecomes {
            power: Some(i::Amount::N(p)),
            toughness: Some(i::Amount::N(t)),
            ..
        } => Ok(Resolution {
            ops: vec![Op::SetBasePt(PtValue::Fixed(pt(
                i32::try_from(*p).map_err(|_| refuse())?,
                i32::try_from(*t).map_err(|_| refuse())?,
            )))],
            counters: vec![],
        }),
        // Spectacular Pileup's "All creatures and Vehicles lose
        // indestructible until end of turn": each keyword removed in
        // layer 6 (CR 613.1f), after any granted before it by timestamp
        // (CR 613.7), as a static's "loses flying" is.
        i::Effect::LoseKeywords { keywords, .. } => {
            let mut ops = Vec::new();
            for k in keywords {
                for k in keyword(k).ok_or_else(refuse)? {
                    // CR 702.11e: losing hexproof loses each "hexproof
                    // from", which the layers carry unread.
                    if k == Keyword::Hexproof {
                        return Err(refuse());
                    }
                    ops.push(Op::Lose(Ability::Keyword(k)));
                }
            }
            Ok(Resolution {
                ops,
                counters: vec![],
            })
        }
        // "This land becomes a 2/2 Assembly-Worker artifact creature
        // until end of turn. It's still a land.": it keeps every prior
        // card type and subtype (CR 205.1b), and a colour it is given
        // replaces its others (CR 105.3).
        i::Effect::Becomes {
            pt: p,
            types: adjs,
            gains,
            keeps: i::Keeps::OtherTypes,
            ..
        }
        | i::Effect::Becomes {
            pt: p,
            types: adjs,
            gains,
            keeps: i::Keeps::Listed(_),
            ..
        } => {
            let mut types = BTreeSet::new();
            let mut colors = BTreeSet::new();
            for adj in adjs {
                match adj {
                    Adj::Type(t) => {
                        types.insert(card_type(t).ok_or_else(refuse)?);
                    }
                    Adj::Color(c) => {
                        colors.insert(color(c).ok_or_else(refuse)?);
                    }
                    Adj::Subtype(_) => {}
                    _ => return Err(refuse()),
                }
            }
            let subtypes: BTreeSet<Subtype> = adjs
                .iter()
                .filter_map(|a| match a {
                    Adj::Subtype(t) => Some(subtype(t, &types)),
                    _ => None,
                })
                .collect();
            let mut ops = vec![Op::AddTypes(types)];
            if !subtypes.is_empty() {
                ops.push(Op::AddSubtypes(subtypes));
            }
            if !colors.is_empty() {
                ops.push(Op::SetColors(colors));
            }
            for k in gains {
                for k in keyword(k).ok_or_else(refuse)? {
                    ops.push(Op::Grant(Ability::Keyword(k)));
                }
            }
            if let Some(p) = p {
                ops.push(Op::SetBasePt(PtValue::Fixed(
                    fixed(p).filter(|_| !p.signed).ok_or_else(refuse)?,
                )));
            }
            Ok(Resolution {
                ops,
                counters: vec![],
            })
        }
        // "It becomes a 4/4 Ape creature": its card types and subtypes set,
        // its supertypes kept (CR 205.1a, 205.4b).
        i::Effect::Becomes {
            pt: p,
            types: adjs,
            gains,
            keeps: i::Keeps::Supertypes,
            ..
        } => {
            let mut types = BTreeSet::new();
            for adj in adjs {
                match adj {
                    Adj::Type(t) => {
                        types.insert(card_type(t).ok_or_else(refuse)?);
                    }
                    Adj::Subtype(_) => {}
                    _ => return Err(refuse()),
                }
            }
            // CR 208.3: a noncreature has no power and toughness, which
            // another effect's may still set.
            if !gains.is_empty() || !types.contains(&CardType::Creature) {
                return Err(refuse());
            }
            let subtypes = adjs
                .iter()
                .filter_map(|a| match a {
                    Adj::Subtype(t) => Some(subtype(t, &types)),
                    _ => None,
                })
                .collect();
            let mut ops = vec![Op::SetTypes { types, subtypes }];
            if let Some(p) = p {
                ops.push(Op::SetBasePt(PtValue::Fixed(
                    fixed(p).filter(|_| !p.signed).ok_or_else(refuse)?,
                )));
            }
            Ok(Resolution {
                ops,
                counters: vec![],
            })
        }
        _ => Err(refuse()),
    }
}

/// The node an effect needs, for a refusal: "Effect::Draw", and through
/// `With` and `May` the first effect they hold, "Effect::May(Move)".
pub fn effect_node(e: &i::Effect) -> String {
    fn inner(e: &i::Effect) -> String {
        match e {
            i::Effect::With { then, .. } => then.first().map_or("With".into(), inner),
            i::Effect::May { then, .. } => {
                format!("May({})", then.first().map_or(String::new(), inner))
            }
            other => short(other),
        }
    }
    format!("Effect::{}", inner(e))
}

/// The node a trigger needs: "Trigger::When(Event::Enters)",
/// "Trigger::At(Step::Upkeep)".
pub fn trigger_node(t: &i::Trigger) -> String {
    match t {
        i::Trigger::When(e) => format!("Trigger::When(Event::{})", short(e)),
        i::Trigger::At(s) => format!("Trigger::At(Step::{})", short(s)),
        i::Trigger::InterveningIf(t, _) => format!("{} if", trigger_node(t)),
        i::Trigger::State(c) => format!("Trigger::State(Condition::{})", short(c)),
        i::Trigger::WhenAndAt(e, s) => {
            format!(
                "Trigger::WhenAndAt(Event::{}, Step::{})",
                short(e),
                short(s)
            )
        }
    }
}

fn short(node: &dyn fmt::Debug) -> String {
    let s = format!("{node:?}");
    let end = s.find(['(', '{', ' ']).unwrap_or(s.len());
    s[..end].to_string()
}

/// Card types, supertypes and subtypes, from the type line.
type Types = (BTreeSet<CardType>, BTreeSet<Supertype>, BTreeSet<Subtype>);

fn type_line(line: &str) -> Result<Types, Refusal> {
    let (before, after) = line.split_once(" — ").unwrap_or((line, ""));
    let mut types = BTreeSet::new();
    let mut supertypes = BTreeSet::new();
    // Scryfall writes a token's as "Token Artifact"; being a token is the
    // object's, not a type (CR 111.1).
    for word in before.split_whitespace().filter(|w| *w != "Token") {
        if let Some(t) = card_type(word) {
            types.insert(t);
        } else if let Some(t) = supertype(word) {
            supertypes.insert(t);
        } else {
            return Err(Refusal::TypeLine(line.to_string()));
        }
    }
    let subtypes = after
        .split_whitespace()
        .map(|w| subtype(w, &types))
        .collect();
    Ok((types, supertypes, subtypes))
}

pub(crate) fn card_type(word: &str) -> Option<CardType> {
    Some(match word.to_ascii_lowercase().as_str() {
        "artifact" => CardType::Artifact,
        "battle" => CardType::Battle,
        "creature" => CardType::Creature,
        "enchantment" => CardType::Enchantment,
        "instant" => CardType::Instant,
        "kindred" => CardType::Kindred,
        "land" => CardType::Land,
        "planeswalker" => CardType::Planeswalker,
        "sorcery" => CardType::Sorcery,
        _ => return None,
    })
}

pub(crate) fn supertype(word: &str) -> Option<Supertype> {
    Some(match word.to_ascii_lowercase().as_str() {
        "basic" => Supertype::Basic,
        "legendary" => Supertype::Legendary,
        "snow" => Supertype::Snow,
        "world" => Supertype::World,
        _ => return None,
    })
}

fn basic_land_type(word: &str) -> Option<BasicLandType> {
    Some(match word.to_ascii_lowercase().as_str() {
        "plains" => BasicLandType::Plains,
        "island" => BasicLandType::Island,
        "swamp" => BasicLandType::Swamp,
        "mountain" => BasicLandType::Mountain,
        "forest" => BasicLandType::Forest,
        _ => return None,
    })
}

/// A subtype one of a filter's alternatives says, read with the card
/// types its noun says, or `None` where the reading is unsure: a word no
/// creature type said of creatures (Brenard's "creature … that's a Food
/// or a Golem"), which read as one would match no creature that Food is
/// (CR 205.3g), or said with no noun a word no creature type (Champion of
/// the Flame's "each Aura and Equipment"), which an artifact creature's
/// type line files among its creature types.
fn creature_subtype(word: &str, types: &BTreeSet<CardType>) -> Option<Prop> {
    let creature_type = vivisurgeons_insight::vocab::vocab()
        .creature_types
        .contains(&word.to_lowercase());
    let sure = match types.is_empty() {
        true => creature_type,
        false => !types.contains(&CardType::Creature) || creature_type,
    };
    sure.then(|| Prop::Subtype(subtype(word, types)))
}

/// "Creatures and Vehicles": a subtype said alone that is no creature or
/// land type, an artifact's, enchantment's or spell's, read as the type
/// line of a card of it reads it (`subtype`).
fn other_subtype(word: &str, types: &BTreeSet<CardType>) -> Option<Prop> {
    (types.is_empty() && other_kind_of_subtype(word)).then(|| Prop::Subtype(subtype(word, types)))
}

/// A subtype of no creature or land, an artifact's, enchantment's,
/// spell's, planeswalker's or battle's (CR 205.3g–k): the lists share no
/// word with the creature and land types.
fn other_kind_of_subtype(word: &str) -> bool {
    let vocab = vivisurgeons_insight::vocab::vocab();
    let w = word.to_lowercase();
    vocab.subtypes.contains(&w)
        && !vocab.creature_types.contains(&w)
        && !vocab.land_types.contains(&w)
}

/// A subtype is a land type on a land, a creature type on a creature or
/// kindred (CR 205.3d), and otherwise kept as written.
pub(crate) fn subtype(word: &str, types: &BTreeSet<CardType>) -> Subtype {
    let word = capitalised(word);
    let said_alone =
        |kind: fn(&vivisurgeons_insight::vocab::Vocab) -> &std::collections::HashSet<String>| {
            types.is_empty()
                && kind(vivisurgeons_insight::vocab::vocab()).contains(&word.to_lowercase())
        };
    if let Some(b) = basic_land_type(&word) {
        Subtype::BasicLand(b)
    } else if types.contains(&CardType::Land)
        // "each Locus": a land type said alone is a land's (CR 205.3i).
        || said_alone(|v| &v.land_types)
    {
        Subtype::OtherLand(word)
    } else if other_kind_of_subtype(&word) {
        // CR 205.3g–h: "Kindred Enchantment — Rebel Aura", "Artifact
        // Creature — Equipment Lizard": an artifact's or enchantment's
        // type is its own whatever else the card is.
        Subtype::Other(word)
    } else if types.contains(&CardType::Creature)
        || types.contains(&CardType::Kindred)
        // "another Human you control": a creature type said alone is a
        // creature's (CR 205.3m).
        || said_alone(|v| &v.creature_types)
    {
        Subtype::Creature(word)
    } else {
        Subtype::Other(word)
    }
}

pub fn capitalised(word: &str) -> String {
    let mut c = word.chars();
    c.next()
        .map(|f| {
            f.to_uppercase()
                .chain(c.flat_map(|x| x.to_lowercase()))
                .collect()
        })
        .unwrap_or_default()
}

/// What an instruction gives protection from a colour of `palette` until
/// end of turn and nothing else, the colour one choice names.
fn protection_from_a_color<'e>(e: &'e i::Effect, palette: &i::Palette) -> Option<&'e Objects> {
    match e {
        i::Effect::Modify {
            what,
            pt: None,
            gains,
            dur: i::Duration::UntilEndOfTurn,
        } => match gains.as_slice() {
            [i::Keyword {
                name,
                param: Some(i::KeywordParam::Color(p)),
            }] if name.eq_ignore_ascii_case("protection") && p == palette => Some(what),
            _ => None,
        },
        _ => None,
    }
}

/// A card's own "Toxic 1" (CR 702.164a), read only where it is printed:
/// `keyword` reads what effects grant too, and a granted toxic is refused
/// (`Keyword::Toxic`).
fn printed_toxic(k: &i::Keyword) -> Option<u32> {
    if !k.name.eq_ignore_ascii_case("toxic") {
        return None;
    }
    match k.param.as_ref()? {
        i::KeywordParam::N(i::Amount::N(n)) if *n > 0 => Some(*n),
        _ => None,
    }
}

/// The keyword abilities a keyword is, by name: one, or several for
/// "protection from black and from red" (CR 702.16g). `None` for one the
/// layers don't name, which they carry unread.
fn keyword(k: &i::Keyword) -> Option<Vec<Keyword>> {
    let name = k.name.to_lowercase();
    if name == "protection" {
        return match k.param.as_ref()? {
            i::KeywordParam::Colors(cs) => cs
                .iter()
                .map(|c| match c {
                    i::Color::Multicolored => Some(Keyword::Protection(Quality::Multicolored)),
                    c => color(c).map(|c| Keyword::Protection(Quality::Color(c))),
                })
                .collect(),
            // "Protection from everything" (CR 702.16j).
            i::KeywordParam::Objects(o)
                if o.quant == Quant::All && o.filter == i::Filter::default() =>
            {
                Some(vec![Keyword::Protection(Quality::Everything)])
            }
            // "Protection from Vampires", "from Demons and from Dragons":
            // each a creature type alone (CR 702.16a, 702.16g).
            i::KeywordParam::Objects(o)
                if o.quant == Quant::Plural
                    && o.filter.kind.is_none()
                    && o.filter.posts.is_empty()
                    && o.filter.or.is_none()
                    && !o.filter.alts.is_empty() =>
            {
                o.filter
                    .alts
                    .iter()
                    .map(|alt| match alt.as_slice() {
                        [Adj::Subtype(t)] => CreatureType::named(t)
                            .map(|t| Keyword::Protection(Quality::CreatureType(t))),
                        _ => None,
                    })
                    .collect()
            }
            _ => None,
        };
    }
    // CR 702.21a: a ward of generic mana, of a number of life, of life
    // equal to its own power or of a card discarded; one of coloured mana
    // or of another cost isn't read.
    if name == "ward" {
        let i::KeywordParam::Cost(cost) = k.param.as_ref()? else {
            return None;
        };
        let ward = match cost.as_slice() {
            [i::Cost::Mana(m)] => {
                let cost = crate::mana::ManaCost::from_symbols(m).ok()?;
                if !cost.shards.is_empty() {
                    return None;
                }
                WardCost::Mana(cost.generic)
            }
            [i::Cost::PayLife(i::Amount::N(n))] => WardCost::Life(*n),
            [i::Cost::PayLife(i::Amount::PowerOf(o))] if itself(o) => WardCost::LifeEqualToPower,
            // Alpharael's "Discard a card at random" is a post, not read.
            [i::Cost::Discard(o)]
                if o.quant == Quant::One
                    && o.filter
                        == (i::Filter {
                            kind: Some(i::Noun::Card),
                            ..Default::default()
                        }) =>
            {
                WardCost::DiscardACard
            }
            _ => return None,
        };
        return Some(vec![Keyword::Ward(ward)]);
    }
    if k.param.is_some() {
        return None;
    }
    Some(vec![match name.as_str() {
        "deathtouch" => Keyword::Deathtouch,
        "defender" => Keyword::Defender,
        "double strike" => Keyword::DoubleStrike,
        "first strike" => Keyword::FirstStrike,
        "flying" => Keyword::Flying,
        "haste" => Keyword::Haste,
        "hexproof" => Keyword::Hexproof,
        "indestructible" => Keyword::Indestructible,
        "lifelink" => Keyword::Lifelink,
        "menace" => Keyword::Menace,
        "reach" => Keyword::Reach,
        "shadow" => Keyword::Shadow,
        "shroud" => Keyword::Shroud,
        "trample" => Keyword::Trample,
        "vigilance" => Keyword::Vigilance,
        "umbra armor" => Keyword::UmbraArmor,
        "plainswalk" => Keyword::Landwalk(BasicLandType::Plains),
        "islandwalk" => Keyword::Landwalk(BasicLandType::Island),
        "swampwalk" => Keyword::Landwalk(BasicLandType::Swamp),
        "mountainwalk" => Keyword::Landwalk(BasicLandType::Mountain),
        "forestwalk" => Keyword::Landwalk(BasicLandType::Forest),
        _ => return None,
    }])
}

/// A characteristic-defining ability's power and toughness (CR 604.3):
/// "~'s power is equal to the number of creatures you control", "~'s
/// power and toughness are each equal to …", "~'s power is equal to …
/// and its toughness is equal to that number plus 1". `None` if the
/// static isn't one.
fn defines_pt(parts: &[i::Static]) -> Option<Result<Op, String>> {
    let me = |o: &Objects| o.quant == Quant::SelfRef && o.filter == i::Filter::default();
    let (power, toughness) = match parts {
        [i::Static::SetPower { what, equal_to }] if me(what) => (Some(equal_to), None),
        [i::Static::SetToughness { what, equal_to }] if me(what) => (None, Some((equal_to, 0))),
        [i::Static::SetPt {
            what,
            each_equal_to,
        }] if me(what) => (Some(each_equal_to), Some((each_equal_to, 0))),
        [i::Static::SetPower { what, equal_to }, i::Static::SetToughness {
            what: same,
            equal_to: i::Amount::Plus(that, k),
        }] if me(what) && me(same) && **that == i::Amount::ThatNumber => {
            (Some(equal_to), Some((equal_to, *k as i32)))
        }
        _ => return None,
    };
    Some((|| {
        // A characteristic-defining ability works in every zone (CR
        // 604.3), and the engine keeps no counters on a card off the
        // battlefield, so one counting its own counters is refused.
        let define = |a: &i::Amount, plus: i32| match defined(a)? {
            DefinedCount::CountersOnSource(_) => {
                Err("a characteristic-defining ability counting counters on itself".to_string())
            }
            count => Ok(Defined { count, plus }),
        };
        Ok(Op::DefinePt {
            power: power.map(|a| define(a, 0)).transpose()?,
            toughness: toughness.map(|(a, k)| define(a, k)).transpose()?,
        })
    })())
}

/// What a characteristic-defining ability counts.
fn defined(a: &i::Amount) -> Result<DefinedCount, String> {
    let in_graveyard = |o: &Objects, whose: i::Player| {
        o.filter.kind == Some(i::Noun::Card)
            && o.filter.or.is_none()
            && matches!(
                o.filter.posts.as_slice(),
                [Post::In(i::Zone::Graveyard(p))] if *p == whose
            )
    };
    let in_all_graveyards = |o: &Objects| in_graveyard(o, i::Player::Each);
    // The cards' own characteristics, which a filter relative to a source
    // ("another", "you control") doesn't read.
    let card_preds = |o: &Objects| -> Result<Filter, String> {
        let filter = objects(&Objects {
            quant: Quant::All,
            filter: i::Filter {
                kind: None,
                posts: Vec::new(),
                ..o.filter.clone()
            },
        })?;
        if filter.0.iter().any(|p| !p.of_characteristics()) {
            return Err("counting cards in graveyards relative to a source".into());
        }
        Ok(filter)
    };
    match a {
        i::Amount::NumberOfCardTypes(o) if in_all_graveyards(o) && o.filter.alts.is_empty() => {
            Ok(DefinedCount::GraveyardCardTypes)
        }
        // "The number of cards in all graveyards".
        i::Amount::CountOf(o) if in_all_graveyards(o) && o.filter.alts.is_empty() => {
            Ok(DefinedCount::GraveyardCards(Filter::default()))
        }
        i::Amount::CountOf(o) if in_all_graveyards(o) => {
            Ok(DefinedCount::GraveyardCards(card_preds(o)?))
        }
        // "Each creature card in your graveyard".
        i::Amount::CountOf(o)
            if in_graveyard(o, i::Player::You) && matches!(o.quant, Quant::Plural | Quant::All) =>
        {
            Ok(DefinedCount::YourGraveyardCards(card_preds(o)?))
        }
        // Psychosis Crawler's "the number of cards in your hand".
        i::Amount::CountOf(o)
            if matches!(o.quant, Quant::Plural | Quant::All)
                && o.filter.kind == Some(i::Noun::Card)
                && o.filter.alts.is_empty()
                && o.filter.or.is_none()
                && o.filter.posts == [Post::In(i::Zone::Hand(i::Player::You))] =>
        {
            Ok(DefinedCount::YourHand)
        }
        // Chainsaw's "the number of rev counters on this Equipment".
        i::Amount::CountOf(o) if counters_on_itself(o).is_some() => Ok(
            DefinedCount::CountersOnSource(counters_on_itself(o).expect("matched in the guard")?),
        ),
        i::Amount::CountOf(o) => Ok(DefinedCount::Permanents(counted(o)?)),
        other => Err(format!("a power or toughness of {}", short(other))),
    }
}

fn cmp(op: i::Op) -> Cmp {
    match op {
        i::Op::Eq => Cmp::Eq,
        i::Op::Le => Cmp::AtMost,
        i::Op::Ge => Cmp::AtLeast,
        i::Op::Lt => Cmp::Below,
        i::Op::Gt => Cmp::Above,
    }
}

/// "Three or more": a comparison with a number as a count.
fn count_of(op: i::Op, v: u32) -> Result<Count, String> {
    Ok(match op {
        i::Op::Ge => Count::AtLeast(v),
        i::Op::Gt => Count::AtLeast(v + 1),
        i::Op::Le => Count::AtMost(v),
        i::Op::Lt if v > 0 => Count::AtMost(v - 1),
        _ => return Err("AsLongAs(AmountIs) of exactly a number".into()),
    })
}

/// "As long as this card is in your graveyard and you control an Island,
/// creatures you control have flying": a static that says it functions
/// in its owner's graveyard, so only there (CR 113.6b), where "you" is
/// its owner (CR 109.5), a card in a graveyard having no controller (CR
/// 109.4).
/// `None` if the ability doesn't say so. The card isn't a permanent
/// there, so what reads the source as one (itself, what it is attached
/// to, its chosen type, its counters, the cards it exiled) is refused
/// rather than read off a card that has none of them.
fn graveyard_static(parts: &[i::Static]) -> Result<Option<StaticAbility>, String> {
    let [i::Static::AsLongAs { order, cond, then }] = parts else {
        return Ok(None);
    };
    let in_graveyard = |c: &i::Condition| {
        matches!(c, i::Condition::In {
            what,
            zone: i::Zone::Graveyard(i::Player::You) | i::Zone::OwnersGraveyard,
        } if what.quant == Quant::SelfRef && what.filter == i::Filter::default())
    };
    let rest: Vec<&i::Condition> = match cond {
        c if in_graveyard(c) => Vec::new(),
        i::Condition::And(cs) if cs.iter().any(in_graveyard) => {
            cs.iter().filter(|c| !in_graveyard(c)).collect()
        }
        _ => return Ok(None),
    };
    // What it would grant is refused below (`Op::GrantQuoted`), so it
    // needs no place.
    let granted = &mut Vec::new();
    let ability = match rest.as_slice() {
        [] => static_ability(then, &[], granted)?,
        [c] => static_ability(
            &[i::Static::AsLongAs {
                order: *order,
                cond: (*c).clone(),
                then: then.clone(),
            }],
            &[],
            granted,
        )?,
        _ => return Err("a graveyard static with more than one other condition".into()),
    };
    if let Some(p) = ability.filter.0.iter().find(|p| {
        matches!(
            p,
            Pred::Itself
                | Pred::Other
                | Pred::AttachedTo
                | Pred::OfChosenType
                | Pred::DefendingControls
        )
    }) {
        return Err(format!("a graveyard static over {}", short(p)));
    }
    match &ability.condition {
        None => {}
        Some(Condition::YouControl(c))
            if !c.any_of.iter().flat_map(|f| &f.0).any(|p| {
                matches!(
                    p,
                    Pred::Itself
                        | Pred::Other
                        | Pred::AttachedTo
                        | Pred::OfChosenType
                        | Pred::DefendingControls
                )
            }) => {}
        Some(other) => return Err(format!("a graveyard static as long as {}", short(other))),
    }
    if let Some(op) = ability
        .ops
        .iter()
        .find(|op| !matches!(op, Op::Grant(_) | Op::Lose(_) | Op::ModifyPt(_)))
    {
        return Err(format!("a graveyard static that does {}", short(op)));
    }
    Ok(Some(ability))
}

/// "{N+}[abilities]": as long as the permanent has N or more charge
/// counters on it, it has those abilities (CR 722.2a); "Max speed —
/// [Ability]": as long as its controller's speed is 4 (CR 702.178a). A
/// static ability on itself, `what` naming the keyword in a refusal. Only
/// abilities the layers grant by name, or a static ability of its own
/// that changes characteristics, are read.
fn granted_while(
    condition: Condition,
    what: &str,
    ability: i::Ability,
    granted: &mut Vec<i::Ability>,
) -> Result<StaticAbility, String> {
    match ability {
        i::Ability::Keywords(ks) => {
            let mut ops = Vec::new();
            for k in &ks {
                let Some(kws) = keyword(k) else {
                    return Err(format!("{what} granting {}", k.name.to_lowercase()));
                };
                ops.extend(kws.into_iter().map(|k| Op::Grant(Ability::Keyword(k))));
            }
            Ok(StaticAbility {
                filter: Filter(vec![Pred::Itself]),
                ops,
                condition: Some(condition),
            })
        }
        i::Ability::Static(parts) => {
            if parts.iter().all(not_characteristics) {
                return Err(format!("{what} over a rule"));
            }
            if graveyard_static(&parts)?.is_some() {
                return Err(format!("{what} over a graveyard static"));
            }
            let s = static_ability(&parts, &[], granted)?;
            if s.condition.is_some() {
                return Err(format!("{what} over a static with a condition"));
            }
            Ok(StaticAbility {
                condition: Some(condition),
                ..s
            })
        }
        // "As long as your speed is 4, this object has '[Ability].'" (CR
        // 702.178a), and a station row's "it has [abilities]" (CR 722.2a):
        // granted to itself as a quoted ability is (CR 113.10), which the
        // state machine runs or refuses as it does any other. One that
        // functions from another zone is granted there too (CR 702.178b),
        // where the engine offers no granted ability: refused as it is
        // read (`game::reads`).
        a @ (i::Ability::Triggered { .. } | i::Ability::Activated { .. }) => {
            let n =
                u16::try_from(granted.len()).map_err(|_| format!("{what} over {}", short(&a)))?;
            granted.push(a);
            Ok(StaticAbility {
                filter: Filter(vec![Pred::Itself]),
                ops: vec![Op::GrantQuoted(n)],
                condition: Some(condition),
            })
        }
        other => Err(format!("{what} over {}", short(&other))),
    }
}

/// A static ability is one ability however many sentences it has: each
/// part is an `Op` over one filter. Parts over different objects would be
/// two effects, and nothing needs that yet.
fn static_ability(
    parts: &[i::Static],
    scope: &[Objects],
    granted: &mut Vec<i::Ability>,
) -> Result<StaticAbility, String> {
    if let Some(op) = defines_pt(parts) {
        return Ok(StaticAbility {
            filter: Filter(vec![Pred::Itself]),
            ops: vec![op?],
            condition: None,
        });
    }
    // "This creature gets +1/+1 as long as you control a Mountain": the
    // effect, and when it exists.
    if let [i::Static::AsLongAs { cond, then, .. }] = parts {
        let condition = as_long_as(cond)?;
        return Ok(StaticAbility {
            condition: Some(condition),
            ..static_ability(then, scope, granted)?
        });
    }
    let mut filter: Option<Filter> = None;
    let mut ops = Vec::new();
    let mut carried = false;
    for part in parts {
        // Name what changes a characteristic and can't be lowered first;
        // a part that changes none only makes the ability mixed.
        if not_characteristics(part) {
            carried = true;
            continue;
        }
        let (what, part_ops) = static_part(part, granted)?;
        let f = static_objects(resolve(what, scope)?)?;
        if filter.as_ref().is_some_and(|g| *g != f) {
            return Err("parts over different objects".into());
        }
        filter = Some(f);
        ops.extend(part_ops);
    }
    if carried {
        return Err("a characteristic and a rule in one ability".into());
    }
    let filter = filter.ok_or("an empty static ability")?;
    // Layer 7 changes power and toughness, so a static reading one would depend on
    // layer 7's effects, which `Layer::has_dependencies` says none does.
    if filter.0.iter().any(reads_pt) {
        return Err("a static over power".into());
    }
    Ok(StaticAbility {
        filter,
        ops,
        condition: None,
    })
}

/// The permanents a static ability's effect applies to (CR 611.3a), read
/// on the battlefield: "permanents" are any of them, and "tokens" those
/// that are tokens (CR 111.1), by whatever else the filter says. Badgermole's
/// "creatures you control with +1/+1 counters on them" reads each one's
/// counters as it applies, which `Seen` carries.
fn static_objects(o: &Objects) -> Result<Filter, String> {
    let (o, counted) = peel_counters(o)?;
    let o = &o;
    let token = of_tokens(&o.filter);
    let filter = match &token {
        Some(f) => f.clone(),
        None => of_permanents(&o.filter).ok_or("a filter over a kind of object")?,
    };
    let mut f = objects(&Objects {
        quant: o.quant.clone(),
        filter,
    })?;
    if token.is_some() {
        f.0.push(Pred::Token);
    }
    f.0.extend(counted.into_iter().map(Pred::Counter));
    Ok(f)
}

/// What an "as long as" says, read from the ability's source as it applies
/// (CR 611.3a): "as long as you control a Mountain", threshold's "seven or
/// more cards in your graveyard".
fn as_long_as(cond: &i::Condition) -> Result<Condition, String> {
    Ok(match cond {
        i::Condition::YouControl(o) => {
            let c = you_control(o)?;
            if c.any_of.iter().flat_map(|f| &f.0).any(reads_pt) {
                return Err("a static's condition over power".into());
            }
            Condition::YouControl(c)
        }
        i::Condition::ItsYourTurn => Condition::YourTurn,
        // "As long as an opponent controls a planeswalker".
        i::Condition::PlayerControls(i::Player::AnOpponent, o) if o.quant == Quant::One => {
            let c = you_control(o)?;
            if c.any_of.iter().flat_map(|f| &f.0).any(reads_pt) {
                return Err("a static's condition over power".into());
            }
            Condition::OpponentControlsOne(c.any_of)
        }
        // "As long as this Aura entered this turn".
        i::Condition::DidThisTurn(e)
            if matches!(&**e, i::Event::Enters { what, under: None, state: None }
                if what.quant == Quant::SelfRef && what.filter == i::Filter::default()) =>
        {
            Condition::EnteredThisTurn
        }
        // Infusion's "as long as you gained life this turn".
        i::Condition::DidThisTurn(e) if **e == i::Event::GainsLife(i::Player::You) => {
            Condition::GainedLifeThisTurn
        }
        // "As long as you have at least 7 life more than your starting
        // life total".
        i::Condition::AmountIs {
            n: i::Amount::LifeTotal(i::Player::You),
            op: i::Op::Ge,
            value: i::Amount::Plus(start, k),
        } if **start == i::Amount::StartingLifeTotal(i::Player::You) => {
            Condition::LifeAboveStart(*k)
        }
        // Serra Ascendant's "As long as you have 30 or more life".
        i::Condition::PlayerHas {
            who: i::Player::You,
            op,
            n,
            what: i::Holding::Life,
        } => Condition::Life(count_of(*op, *n)?),
        // Thieves' Guild Enforcer's "As long as an opponent has eight or
        // more cards in their graveyard": "or more" only, since "or
        // fewer" would hold of a player who left with none (CR 800.4a).
        i::Condition::PlayerHas {
            who: i::Player::AnOpponent,
            op,
            n,
            what: i::Holding::CardsInGraveyard,
        } => match count_of(*op, *n)? {
            Count::AtLeast(k) => Condition::OpponentCardsInGraveyard(k),
            Count::AtMost(_) => {
                return Err(
                    "AsLongAs(PlayerHas) of an opponent with few cards in a graveyard".into(),
                )
            }
        },
        // "As long as this creature has three or more +1/+1 counters
        // on it".
        i::Condition::AmountIs {
            n: i::Amount::CountOf(o),
            op,
            value: i::Amount::N(v),
        } if matches!(
            (&o.quant, &o.filter),
            (Quant::Plural, i::Filter { kind: Some(i::Noun::Counter(Some(_))), posts, alts, or: None })
                if alts.is_empty() && matches!(posts.as_slice(), [Post::On(on)] if itself(on))
        ) =>
        {
            let Some(i::Noun::Counter(Some(kind))) = &o.filter.kind else {
                unreachable!("matched above")
            };
            Condition::CountersOnItself(
                counter(kind).ok_or("AsLongAs(AmountIs) of a counter")?,
                count_of(*op, *v)?,
            )
        }
        // "As long as there are three or more cards exiled with this
        // creature": the cards its own abilities exiled (CR 607.2a).
        i::Condition::AmountIs {
            n: i::Amount::CountOf(o),
            op,
            value: i::Amount::N(v),
        } if o.quant == Quant::Plural
            && o.filter.kind == Some(i::Noun::Card)
            && o.filter.alts.is_empty()
            && o.filter.or.is_none()
            && matches!(o.filter.posts.as_slice(), [Post::ExiledWith(w)] if itself(w)) =>
        {
            Condition::ExiledWithItself(count_of(*op, *v)?)
        }
        // Threshold: "seven or more cards in your graveyard".
        i::Condition::AmountIs {
            n: i::Amount::CountOf(o),
            op,
            value: i::Amount::N(v),
        } => match cards_in_graveyards(o) {
            Some(Ok(Amount::CardsInGraveyards {
                whose: Whose::Yours,
                named: None,
                filter,
            })) if filter == CardFilter(vec![Filter::default()]) => {
                Condition::CardsInYourGraveyard(count_of(*op, *v)?)
            }
            Some(Err(node)) => return Err(node),
            _ => return Err("AsLongAs(AmountIs)".into()),
        },
        // "As long as you've cast two or more spells this turn": the
        // turn's record, as an intervening "if" reads it.
        cond if this_turn(cond).is_some() => {
            Condition::ThisTurn(this_turn(cond).expect("read above")?)
        }
        other => return Err(format!("AsLongAs({})", short(other))),
    })
}

fn static_part<'a>(
    part: &'a i::Static,
    granted: &mut Vec<i::Ability>,
) -> Result<(&'a Objects, Vec<Op>), String> {
    let unlowered = || short(part);
    Ok(match part {
        // "Enchanted land has \"{T}: Add one mana of any color.\"": the
        // quoted ability, kept with the source that grants it (CR 113.10,
        // 613.1f). The state machine says which it can run.
        i::Static::HasAbility { what, ability } => {
            let n = u16::try_from(granted.len()).map_err(|_| unlowered())?;
            granted.push((**ability).clone());
            (what, vec![Op::GrantQuoted(n)])
        }
        i::Static::Modify {
            what,
            pt: p,
            has,
            per: None,
        } => {
            let mut ops = Vec::new();
            if let Some(p) = p {
                ops.push(Op::ModifyPt(
                    fixed(p).filter(|_| p.signed).ok_or_else(unlowered)?,
                ));
            }
            for k in has {
                for k in keyword(k).ok_or_else(unlowered)? {
                    ops.push(Op::Grant(Ability::Keyword(k)));
                }
            }
            (what, ops)
        }
        // "This creature gets +1/+1 for each creature card in your
        // graveyard": the bonus once for each thing counted, as the
        // layers reach 7c (CR 613.4c). Ethereal Armor's "… and has first
        // strike" is a keyword beside it, granted in layer 6 (CR 613.1f),
        // which the count doesn't touch.
        i::Static::Modify {
            what,
            pt: Some(p),
            has,
            per: Some(per @ i::Amount::CountOf(_)),
        } => {
            let each = fixed(p).filter(|_| p.signed).ok_or_else(unlowered)?;
            let count = match per {
                // Kor Spiritdancer's "This creature gets +2/+2 for each Aura
                // attached to it": "it" is the creature the static
                // modifies, its own object. Said of another ("enchanted
                // creature gets … for each Aura attached to it") it isn't
                // the source, and stays refused.
                i::Amount::CountOf(o) if o.filter.posts == [Post::AttachedToIt] => {
                    if what.quant != Quant::SelfRef {
                        return Err("counting what is attached to another object".into());
                    }
                    DefinedCount::AttachedToSource(counted(&Objects {
                        quant: o.quant.clone(),
                        filter: i::Filter {
                            posts: Vec::new(),
                            ..o.filter.clone()
                        },
                    })?)
                }
                _ => defined(per)?,
            };
            // Counted inside layer 7c, a count of permanents by their power
            // or toughness would read it half applied.
            if let DefinedCount::Permanents(f) = &count {
                if f.0.iter().any(reads_pt) {
                    return Err("a bonus for each permanent with a power".into());
                }
            }
            let mut ops = vec![Op::ModifyPtPer { each, count }];
            for k in has {
                for k in keyword(k).ok_or_else(unlowered)? {
                    ops.push(Op::Grant(Ability::Keyword(k)));
                }
            }
            (what, ops)
        }
        // Katilda's Rising Dawn's "it gets +X/+X, where X is the number of
        // permanents you control that are Spirits and/or enchantments":
        // +1/+1 once for each thing counted, as the layers reach 7c, the
        // same as "for each" (CR 613.4c); Chainsaw's "+X/+0", +1/+0.
        i::Static::Where { inner, x } => {
            let i::Static::Modify {
                what,
                pt: Some(p),
                has,
                per: None,
            } = &**inner
            else {
                return Err(unlowered());
            };
            let each = match (&p.power, &p.toughness) {
                (PtPart::X, PtPart::X) => pt(1, 1),
                (PtPart::X, PtPart::N(0)) => pt(1, 0),
                _ => return Err(unlowered()),
            };
            if !(p.signed && has.is_empty()) || !matches!(x, i::Amount::CountOf(_)) {
                return Err(unlowered());
            }
            let count = defined(x)?;
            if let DefinedCount::Permanents(f) = &count {
                if f.0.iter().any(reads_pt) {
                    return Err("a bonus for each permanent with a power".into());
                }
            }
            (what, vec![Op::ModifyPtPer { each, count }])
        }
        i::Static::BasePt { what, pt: p } => {
            let p = fixed(p).filter(|_| !p.signed).ok_or_else(unlowered)?;
            (what, vec![Op::SetBasePt(PtValue::Fixed(p))])
        }
        i::Static::Loses { what, lost } => {
            let mut ops = Vec::new();
            for l in lost {
                match l {
                    Lost::All {
                        other: false,
                        of: Characteristic::Abilities,
                    } => ops.push(Op::LoseAll),
                    // Sky Tether's "loses flying": each keyword removed in
                    // layer 6 (CR 613.1f), after any granted before it by
                    // timestamp (CR 613.7).
                    Lost::Keywords(ks) => {
                        for k in ks {
                            for k in keyword(k).ok_or_else(unlowered)? {
                                // CR 702.11e: losing hexproof loses each
                                // "hexproof from", which the layers carry
                                // unread.
                                if k == Keyword::Hexproof {
                                    return Err("losing hexproof".into());
                                }
                                ops.push(Op::Lose(Ability::Keyword(k)));
                            }
                        }
                    }
                    _ => return Err(unlowered()),
                }
            }
            (what, ops)
        }
        i::Static::AlsoIs {
            what,
            types: TypeSet::Listed(adjs),
        } => {
            let mut types = BTreeSet::new();
            let mut subtypes = BTreeSet::new();
            for adj in adjs {
                match adj {
                    Adj::Type(t) => {
                        types.insert(card_type(t).ok_or_else(unlowered)?);
                    }
                    Adj::Subtype(s) => {
                        subtypes.insert(subtype(s, &types));
                    }
                    _ => return Err(unlowered()),
                }
            }
            let mut ops = Vec::new();
            if !types.is_empty() {
                ops.push(Op::AddTypes(types));
            }
            if !subtypes.is_empty() {
                ops.push(Op::AddSubtypes(subtypes));
            }
            (what, ops)
        }
        // "Lands you control are every basic land type in addition to
        // their other types": each has every basic land type's mana
        // ability too (CR 305.6).
        i::Static::AlsoIs {
            what,
            types: TypeSet::EveryBasicLandType,
        } => (
            what,
            vec![Op::AddSubtypes(
                [
                    BasicLandType::Plains,
                    BasicLandType::Island,
                    BasicLandType::Swamp,
                    BasicLandType::Mountain,
                    BasicLandType::Forest,
                ]
                .into_iter()
                .map(Subtype::BasicLand)
                .collect(),
            )],
        ),
        // "Nonbasic lands are Mountains" (CR 305.7).
        i::Static::Is {
            what,
            types: TypeSet::Subtypes(adjs),
        } => match adjs.as_slice() {
            [Adj::Subtype(s)] => (
                what,
                vec![Op::SetBasicLandType(
                    basic_land_type(s).ok_or_else(unlowered)?,
                )],
            ),
            _ => return Err(unlowered()),
        },
        // "You control enchanted land" (Annex, Control Magic's "enchanted
        // creature"): the static's "you" controls it, in layer 2 (CR 109.5,
        // 613.1b).
        i::Static::Control(what) => (what, vec![Op::SourceControllerControls]),
        // "each equal to its mana value": the object's own, `Itself` each in
        // turn ([each-itself]).
        i::Static::BasePtEqual {
            what,
            each_equal_to: i::Amount::ManaValueOf(of),
        } if of.quant == i::Quant::Itself => (what, vec![Op::SetBasePt(PtValue::ManaValue)]),
        _ => return Err(unlowered()),
    })
}

/// A colour a filter asks about: one of the five, or multicolored or
/// colorless (CR 105.2b–c).
fn color_prop(c: &i::Color) -> Option<Prop> {
    match c {
        i::Color::Multicolored => Some(Prop::Multicolored),
        i::Color::Colorless => Some(Prop::Colorless),
        c => color(c).map(Prop::Color),
    }
}

fn color(c: &i::Color) -> Option<Color> {
    Some(match c {
        i::Color::White => Color::White,
        i::Color::Blue => Color::Blue,
        i::Color::Black => Color::Black,
        i::Color::Red => Color::Red,
        i::Color::Green => Color::Green,
        _ => return None,
    })
}

fn fixed(p: &IPt) -> Option<Pt> {
    match (p.power, p.toughness) {
        (PtPart::N(a), PtPart::N(b)) => Some(pt(a, b)),
        _ => None,
    }
}

/// "a legendary green creature", "two or more basic lands", "a Mountain
/// or a Plains" in "unless you control …". Its source is the permanent
/// the condition is about, so "other" is relative to it; "this" and
/// "enchanted" are refused.
pub fn you_control(o: &Objects) -> Result<YouControl, String> {
    // Formation Breaker's "a creature with a counter on it": each
    // permanent's counters, which every reader of `YouControl` with a
    // permanent as its source reads from `Seen`. `Game::controls` reads
    // a card's own condition by characteristics alone, so
    // `card_you_control` refuses this there.
    let (o, counted) = peel_counters(o)?;
    let o = &o;
    let count = match o.quant {
        Quant::One | Quant::Another => Count::AtLeast(1),
        Quant::AtLeast(i::Amount::N(n)) => Count::AtLeast(n),
        Quant::AtMost(i::Amount::N(n)) => Count::AtMost(n),
        ref q => return Err(format!("a condition on {}", short(q))),
    };
    if o.filter.kind.is_some() || o.filter.or.is_some() {
        return Err("a filter over a kind of object".into());
    }
    let any_of = o
        .filter
        .alts
        .iter()
        .map(|alt| {
            objects(&Objects {
                quant: Quant::All,
                filter: i::Filter {
                    alts: vec![alt.clone()],
                    posts: o.filter.posts.clone(),
                    ..i::Filter::default()
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if any_of
        .iter()
        .flat_map(|f| &f.0)
        .any(|p| matches!(p, Pred::Itself | Pred::AttachedTo))
    {
        return Err("a condition relative to its source".into());
    }
    // Dreamcaller Siren's "if you control another Pirate": one other than
    // the source, read from it.
    let mut any_of = any_of;
    for f in &mut any_of {
        f.0.extend(counted.iter().cloned().map(Pred::Counter));
    }
    if o.quant == Quant::Another {
        for f in &mut any_of {
            f.0.push(Pred::Other);
        }
    }
    Ok(YouControl { any_of, count })
}

/// "for each creature you control": the permanents counted, read from the
/// ability's source, so "other" and "you" are relative to it.
pub fn counted(o: &Objects) -> Result<Filter, String> {
    match o.quant {
        // "The number of permanents you control that are …": any
        // permanent, by whatever else the filter says.
        Quant::Plural | Quant::All | Quant::Each if o.filter.kind == Some(i::Noun::Permanent) => {
            objects(&Objects {
                quant: o.quant.clone(),
                filter: of_permanents(&o.filter).ok_or("counting a kind of object")?,
            })
        }
        Quant::Plural | Quant::All | Quant::Each => objects(o),
        _ => Err(format!("counting {}", short(&o.quant))),
    }
}

/// Price of Progress's "equal to twice the number of nonbasic lands that
/// player controls", "that player" being each player dealt damage; a
/// number the same for each.
fn each_players_amount(k: &i::Amount) -> Result<Amount, String> {
    Ok(match k {
        i::Amount::N(n) => Amount::N(*n),
        i::Amount::Twice(k) => Amount::Times(2, Box::new(each_players_amount(k)?)),
        i::Amount::CountOf(o)
            if matches!(o.quant, Quant::Plural | Quant::All)
                && matches!(
                    o.filter.posts.as_slice(),
                    [Post::Controller(i::Player::That)]
                ) =>
        {
            Amount::ThatPlayerControls(objects(&Objects {
                quant: Quant::All,
                filter: i::Filter {
                    posts: Vec::new(),
                    ..o.filter.clone()
                },
            })?)
        }
        other => {
            return Err(format!(
                "damage to each player or opponent of {}",
                short(other)
            ))
        }
    })
}

/// The parts of "until end of turn, …", each saying "until end of turn"
/// itself: `None` unless every part states no duration of its own and is
/// of a kind `Scope::effect` lowers when it does, a modification, a
/// "becomes", a base size set or a keyword lost. Monoist Circuit-Feeder's
/// "…, where X is the number of artifacts you control" is one part around
/// them, which defines X for each and lasts no time itself. X is counted
/// once (CR 608.2h), but each part lowered apart counts it again as it
/// applies, after the parts before it: so of several parts, each must be a
/// modification or a keyword lost, and X must count permanents by their
/// types and controller alone, which neither changes.
fn until_end_of_turn_said_before(then: &[i::Effect]) -> Option<Vec<i::Effect>> {
    if let [i::Effect::Where { then, x }] = then {
        let parts = until_end_of_turn_said_before(then)?;
        let counted_once = parts.len() == 1
            || (parts
                .iter()
                .all(|e| matches!(e, i::Effect::Modify { .. } | i::Effect::LoseKeywords { .. }))
                && matches!(x, i::Amount::CountOf(o)
                if o.filter.kind.is_none()
                    && o.filter.or.is_none()
                    && o.filter.alts.iter().flatten().all(|a| matches!(a, Adj::Type(_)))
                    && o.filter.posts.iter().all(|p| matches!(p, Post::Controller(_)))));
        if !counted_once {
            return None;
        }
        return Some(vec![i::Effect::Where {
            then: parts,
            x: x.clone(),
        }]);
    }
    if then.is_empty() {
        return None;
    }
    then.iter()
        .map(|e| match e {
            i::Effect::Modify {
                dur: i::Duration::Permanent,
                ..
            }
            | i::Effect::Becomes {
                dur: i::Duration::Permanent,
                ..
            }
            | i::Effect::LoseKeywords {
                dur: i::Duration::Permanent,
                ..
            }
            | i::Effect::BaseBecomes {
                dur: i::Duration::Permanent,
                ..
            } => {
                let mut e = e.clone();
                *e.dur_mut()? = i::Duration::UntilEndOfTurn;
                Some(e)
            }
            _ => None,
        })
        .collect()
}

/// The actions before an "if you do" that the engine can tell were started
/// as a cost (CR 118.12): discarding a card, sacrificing the ability's own
/// permanent, or exiling a target or returning it to its owner's hand,
/// which lowering checks once it has read the action.
fn done_as_a_cost(e: &i::Effect) -> bool {
    match e {
        i::Effect::Discard { what, .. } => what.quant == Quant::One,
        i::Effect::Sacrifice {
            who: i::Player::You,
            what,
        } => what.quant == Quant::SelfRef,
        i::Effect::Exile(_) => true,
        i::Effect::Move {
            from: None,
            to: i::Zone::OwnersHand,
            tapped: false,
            transformed: false,
            under: None,
            order: None,
            ..
        } => true,
        _ => false,
    }
}

/// Pillar of Flame's "If a creature dealt damage this way would die this
/// turn, exile it instead.", exactly.
fn exiles_dealt_damage_this_way(e: &i::Effect) -> bool {
    let i::Effect::During {
        dur: i::Duration::ThisTurn,
        then,
    } = e
    else {
        return false;
    };
    let [i::Effect::Replacement { event, instead }] = then.as_slice() else {
        return false;
    };
    let i::Event::Dies(dies) = &**event else {
        return false;
    };
    dies.quant == Quant::One
        && dies.filter
            == (i::Filter {
                alts: vec![vec![Adj::Type("creature".into())]],
                posts: vec![Post::DealtDamageThisWay],
                ..i::Filter::default()
            })
        && matches!(instead.as_slice(), [i::Effect::Exile(o)]
            if o.quant == Quant::Bound(0) && o.filter == i::Filter::default())
}

/// "Cards named Accumulated Knowledge in all graveyards", "creature cards
/// in your graveyard": `None` if what is counted isn't cards in
/// graveyards.
pub fn cards_in_graveyards(o: &Objects) -> Option<Result<Amount, String>> {
    let f = &o.filter;
    let whose = f.posts.iter().find_map(|p| match p {
        Post::In(i::Zone::Graveyard(w)) => Some(w),
        _ => None,
    })?;
    Some((|| {
        if !matches!(o.quant, Quant::Plural | Quant::All | Quant::Each) {
            return Err(format!("counting {}", short(&o.quant)));
        }
        if f.kind != Some(i::Noun::Card) || f.or.is_some() || f.alts.len() > 1 {
            return Err("counting other than cards by their characteristics".into());
        }
        let whose = match whose {
            i::Player::You => Whose::Yours,
            i::Player::Each => Whose::Each,
            i::Player::EachOpponent => Whose::Opponents,
            other => {
                return Err(format!(
                    "cards in the graveyard of Player::{}",
                    short(other)
                ))
            }
        };
        let mut named = None;
        for post in &f.posts {
            match post {
                Post::In(i::Zone::Graveyard(_)) => {}
                Post::Named(i::PrintedName(n)) if named.is_none() => named = Some(n.clone()),
                other => return Err(format!("counting cards {}", short(other))),
            }
        }
        let filter = match f.alts.as_slice() {
            [] => Filter::default(),
            [alt] => objects(&Objects {
                quant: Quant::All,
                filter: i::Filter {
                    alts: vec![alt.clone()],
                    ..i::Filter::default()
                },
            })?,
            _ => unreachable!("one alternative at most"),
        };
        if filter.0.iter().any(|p| {
            !p.of_characteristics()
                && !matches!(
                    p,
                    Pred::Is(_) | Pred::IsNot(_) | Pred::IsAny(_) | Pred::ManaValue(..)
                )
        }) {
            return Err("a card filter relative to its source".into());
        }
        Ok(Amount::CardsInGraveyards {
            whose,
            named,
            filter: CardFilter(vec![filter]),
        })
    })())
}

/// "All creatures", "nontoken artifacts you control": a filter over the
/// battlefield, re-read as the layers go. Targets aren't a static's.
fn objects(o: &Objects) -> Result<Filter, String> {
    // "This creature gets +1/+1": the source alone.
    if o.quant == Quant::SelfRef && o.filter == i::Filter::default() {
        return Ok(Filter(vec![Pred::Itself]));
    }
    // "Enchanted creature", "equipped creature": what the source is
    // attached to, and only while it matches the rest of the filter.
    let mut preds = match o.quant {
        Quant::All | Quant::Each | Quant::Plural => Vec::new(),
        Quant::Enchanted | Quant::Equipped => vec![Pred::AttachedTo],
        _ => return Err(format!("quantity {}", short(&o.quant))),
    };
    let f = &o.filter;
    // "Artifact or enchantment": any of single types, supertypes or
    // colours; "other Squirrels, Bats, Lizards, and Rats": the words every
    // alternative says, and any of one more each.
    if f.alts.len() > 1 {
        let common: Vec<Adj> = f.alts[0]
            .iter()
            .filter(|a| f.alts.iter().all(|alt| alt.contains(a)))
            .cloned()
            .collect();
        let types: BTreeSet<CardType> = common
            .iter()
            .filter_map(|a| match a {
                Adj::Type(t) => card_type(t),
                _ => None,
            })
            .collect();
        let any: Option<Vec<Prop>> = f
            .alts
            .iter()
            .map(|alt| {
                let own: Vec<&Adj> = alt.iter().filter(|a| !common.contains(a)).collect();
                match own.as_slice() {
                    [Adj::Type(t)] => card_type(t).map(Prop::Type),
                    [Adj::Supertype(t)] => supertype(t).map(Prop::Supertype),
                    [Adj::Color(c)] => color_prop(c),
                    [Adj::Subtype(t)] => {
                        creature_subtype(t, &types).or_else(|| other_subtype(t, &types))
                    }
                    _ => None,
                }
            })
            .collect();
        preds.push(match any {
            Some(any) => Pred::IsAny(any),
            // Puppet Crafting's "artifact or non-Aura enchantment",
            // Essence Burn's "black or green creature or planeswalker":
            // each alternative's own words a whole filter, of
            // characteristics alone, since one of a source or of a player
            // would be read inside a disjunction no reader of those looks
            // into. The words they all say are read once, outside it.
            None => {
                let each = f
                    .alts
                    .iter()
                    .map(|alt| {
                        objects(&Objects {
                            quant: Quant::All,
                            filter: i::Filter {
                                alts: vec![alt
                                    .iter()
                                    .filter(|a| !common.contains(a))
                                    .cloned()
                                    .collect()],
                                ..i::Filter::default()
                            },
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let any = Pred::AnyOf(each);
                if !any.of_characteristics() {
                    return Err("a filter with alternatives beyond characteristics".into());
                }
                any
            }
        });
        let rest = Objects {
            quant: Quant::All,
            filter: i::Filter {
                alts: vec![common],
                ..f.clone()
            },
        };
        preds.extend(objects(&rest)?.0);
        return Ok(Filter(preds));
    }
    // "Enchanted permanent", "equipped permanent": whatever the source is
    // attached to (CR 303.4m, 301.5f), on the battlefield and so a
    // permanent.
    if f.alts.is_empty()
        && f.kind == Some(i::Noun::Permanent)
        && f.posts.is_empty()
        && f.or.is_none()
        && preds == [Pred::AttachedTo]
    {
        return Ok(Filter(preds));
    }
    // Several alternatives were read above, so here a filter has none: a
    // kind said with no adjective ("enchant permanent", "a spell",
    // "counters on it"), or neither kind nor adjective.
    let [alt] = f.alts.as_slice() else {
        return Err(match f.kind {
            Some(_) => "a filter over a kind of object",
            None => "a filter of no kind or adjective",
        }
        .into());
    };
    if f.kind.is_some() || f.or.is_some() {
        return Err("a filter over a kind of object".into());
    }
    // A subtype's set is the card type it is said with: "non-Aura
    // enchantment", "non-Human creature".
    let types: BTreeSet<CardType> = alt
        .iter()
        .filter_map(|a| match a {
            Adj::Type(t) => card_type(t),
            _ => None,
        })
        .collect();
    for adj in alt {
        preds.push(match adj {
            Adj::Type(t) => Pred::Is(Prop::Type(card_type(t).ok_or(format!("type {t}"))?)),
            Adj::Non(t) => Pred::IsNot(match (card_type(t), supertype(t)) {
                (Some(t), _) => Prop::Type(t),
                (None, Some(s)) => Prop::Supertype(s),
                (None, None) => Prop::Subtype(subtype(t, &types)),
            }),
            Adj::Supertype(t) => Pred::Is(Prop::Supertype(
                supertype(t).ok_or(format!("supertype {t}"))?,
            )),
            Adj::Subtype(t) => Pred::Is(Prop::Subtype(subtype(t, &types))),
            Adj::Color(c) => Pred::Is(color_prop(c).ok_or(short(c))?),
            Adj::NonColor(c) => Pred::IsNot(color_prop(c).ok_or(short(c))?),
            Adj::State(i::State::Nontoken) => Pred::Nontoken,
            Adj::State(i::State::Other) => Pred::Other,
            Adj::State(i::State::Attacking) => Pred::Attacking,
            Adj::State(i::State::AttackingOrBlocking) => Pred::AttackingOrBlocking,
            // "A permanent spell", "a permanent card": one of the permanent
            // types (CR 110.4a–b; a land is never a spell).
            Adj::Permanent => Pred::IsAny(PERMANENT_TYPES.iter().map(|t| Prop::Type(*t)).collect()),
            other => return Err(short(other)),
        });
    }
    for post in &f.posts {
        preds.push(match post {
            Post::Controller(i::Player::You) => Pred::YouControl,
            // "A permanent an opponent controls" is one any of them does.
            Post::Controller(i::Player::EachOpponent | i::Player::AnOpponent) => {
                Pred::OpponentsControl
            }
            Post::With(i::Compare {
                stat: stat @ (i::Stat::Power | i::Stat::Toughness | i::Stat::ManaValue),
                op,
                value: i::Amount::N(v),
            }) => {
                let cmp = cmp(*op);
                match stat {
                    i::Stat::Power => Pred::Pt(PtStat::Power, cmp, *v),
                    i::Stat::Toughness => Pred::Pt(PtStat::Toughness, cmp, *v),
                    _ => Pred::ManaValue(cmp, *v),
                }
            }
            // Tetsuko Umezawa, Pursuer's "with power or toughness 1 or
            // less": either one within the bound.
            Post::PowerOrToughness {
                op,
                value: i::Amount::N(v),
            } => Pred::AnyOf(vec![
                Filter(vec![Pred::Pt(PtStat::Power, cmp(*op), *v)]),
                Filter(vec![Pred::Pt(PtStat::Toughness, cmp(*op), *v)]),
            ]),
            // "each Locus on the battlefield": a filter over permanents
            // reads the battlefield already.
            Post::In(i::Zone::Battlefield) => continue,
            // "That's one or more colors": an object of one or more of the
            // five, not one with none (CR 105.2, 105.2c).
            Post::OneOrMoreColors => Pred::IsNot(Prop::Colorless),
            Post::OfChosenType => Pred::OfChosenType,
            // Kaheera's "creature you control that's a Cat, Elemental,
            // Nightmare, Dinosaur, or Beast": any one of them, each a
            // single subtype, said after the noun; or a card type among
            // them, Katilda's "permanents you control that are Spirits
            // and/or enchantments".
            Post::ThatIs(that)
                if !that.alts.is_empty()
                    && that.kind.is_none()
                    && that.posts.is_empty()
                    && that.or.is_none() =>
            {
                let any: Option<Vec<Prop>> = that
                    .alts
                    .iter()
                    .map(|alt| match alt.as_slice() {
                        [Adj::Subtype(t)] => creature_subtype(t, &types),
                        [Adj::Type(t)] => card_type(t).map(Prop::Type),
                        _ => None,
                    })
                    .collect();
                Pred::IsAny(any.ok_or_else(|| short(post))?)
            }
            // Only a keyword the layers name is one a filter can see; the
            // rest they carry unread (`keyword`).
            Post::WithKeyword(k) | Post::WithoutKeyword(k) => {
                let named = keyword(&i::Keyword {
                    name: k.clone(),
                    param: None,
                });
                let Some([k]) = named.as_deref() else {
                    return Err(short(post));
                };
                // CR 702.11e: what looks for hexproof finds "hexproof
                // from" too, which the layers carry unread.
                if *k == Keyword::Hexproof {
                    return Err(short(post));
                }
                match post {
                    Post::WithKeyword(_) => Pred::HasKeyword(*k),
                    _ => Pred::LacksKeyword(*k),
                }
            }
            other => return Err(short(other)),
        });
    }
    Ok(Filter(preds))
}

/// "Aura cards", "artifact creature and Equipment cards", "legendary
/// permanents", "artifacts and enchantments": the cards a rule of deck
/// construction is about, each matched by its own characteristics. A
/// permanent named outside the battlefield is a permanent card (CR
/// 110.4b).
pub fn deck_cards(f: &i::Filter) -> Result<CardFilter, String> {
    if f.or.is_some() {
        return Err("a deck rule over two kinds of object".into());
    }
    let permanent = match f.kind {
        None | Some(i::Noun::Card) => false,
        Some(i::Noun::Permanent | i::Noun::PermanentCard) => true,
        Some(ref other) => return Err(format!("a deck rule over {other:?}")),
    };
    let alts = f
        .alts
        .iter()
        .map(|alt| {
            objects(&Objects {
                quant: Quant::All,
                filter: i::Filter {
                    alts: vec![alt.clone()],
                    posts: f.posts.clone(),
                    ..i::Filter::default()
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if alts.iter().flat_map(|f| &f.0).any(|p| {
        !p.of_characteristics()
            && !matches!(
                p,
                Pred::Is(_) | Pred::IsNot(_) | Pred::IsAny(_) | Pred::ManaValue(..)
            )
    }) {
        return Err("a deck rule over more than a card's characteristics".into());
    }
    Ok(CardFilter(
        alts.into_iter()
            .map(|mut f| {
                if permanent {
                    f.0.push(Pred::IsAny(
                        PERMANENT_TYPES.iter().copied().map(Prop::Type).collect(),
                    ));
                }
                f
            })
            .collect(),
    ))
}

/// "Any land on the battlefield": what an object entering as a copy may
/// copy, a permanent the filter matches (CR 707.5).
pub fn copy_of(o: &Objects) -> Result<Filter, String> {
    if o.quant != Quant::One {
        return Err(format!("a copy of {}", short(&o.quant)));
    }
    objects(&Objects {
        quant: Quant::All,
        filter: o.filter.clone(),
    })
}

/// A copy effect's exception (CR 707.9), as far as the engine makes one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Except {
    /// "Except it has this ability": the ability making the copy is part
    /// of the copy's copiable values (CR 707.9a).
    HasThisAbility,
    /// "Except it's an Illusion in addition to its other types": card
    /// types and subtypes, as the type line spells them, added to the
    /// copy's (CR 707.9b).
    AlsoIs(Vec<TypeWord>),
    /// "And it has "When this creature becomes the target …"": the quoted
    /// abilities, in the copying ability's own words, added to the copy's
    /// rules text (CR 707.9a).
    Has(Vec<String>),
    /// Embalm's "except it's white", eternalize's "it's black": the copy's
    /// colors are these alone (CR 707.9b).
    Colors(Vec<Color>),
    /// Eternalize's "it's 4/4": the copy's printed power and toughness
    /// (CR 707.9b).
    Pt(Pt),
    /// "It has no mana cost" (CR 707.9b), so its mana value is 0 (CR
    /// 202.3a).
    NoManaCost,
}

/// A word a copy's type line gains.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeWord {
    /// "Artifact", a card type, before the type line's others.
    Type(String),
    /// "Illusion", a subtype, after the dash.
    Subtype(String),
}

/// A copy effect's exceptions, each one the engine makes or refused by
/// name. `line` is the copying ability's text, which a quoted ability the
/// copy gains is taken from: without it, or with its quotes not one for
/// each such ability, one is refused.
pub fn excepts(except: &[i::Exception], line: Option<&str>) -> Result<Vec<Except>, String> {
    except
        .iter()
        .map(|e| match e {
            i::Exception::HasThisAbility => Ok(Except::HasThisAbility),
            i::Exception::AlsoIs(adjs) => adjs
                .iter()
                .map(|a| match a {
                    i::Adj::Type(t) if card_type(t).is_some() => Ok(TypeWord::Type(capitalised(t))),
                    i::Adj::Subtype(t) => Ok(TypeWord::Subtype(capitalised(t))),
                    other => Err(format!("a copy that is also {}", short(other))),
                })
                .collect::<Result<_, _>>()
                .map(Except::AlsoIs),
            i::Exception::Has {
                keywords,
                abilities,
            } if keywords.is_empty() && !abilities.is_empty() => {
                let quoted: Vec<String> = line
                    .unwrap_or_default()
                    .split('"')
                    .skip(1)
                    .step_by(2)
                    .map(str::to_string)
                    .collect();
                if line.is_none() {
                    return Err("a copy that has abilities, outside an ability's own line".into());
                }
                if quoted.len() != abilities.len() {
                    return Err("a copy that has abilities not quoted one for one".into());
                }
                Ok(Except::Has(quoted))
            }
            other => Err(format!("a copy except {}", short(other))),
        })
        .collect()
}

/// "a Mountain or Forest card", "a basic land card": a card outside the
/// battlefield matched by its own characteristics, any one of the
/// alternatives (CR 701.23a).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CardFilter(pub Vec<Filter>);

impl CardFilter {
    pub fn matches(&self, c: &Chars) -> bool {
        self.0.iter().any(|f| f.matches_card(c))
    }
}

/// Something that happened this turn, which an instruction, an
/// intervening "if" or an "as long as" asks of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThisTurn {
    /// "A nonland permanent left the battlefield this turn": one the
    /// filter matches, by its characteristics as it last existed there
    /// (CR 608.2h), left for any zone. With `yours`, disappear's "a
    /// permanent left the battlefield under your control": its controller
    /// as it last existed was the asking ability's.
    /// With `or_warped`, void's "or a spell was warped this turn": or a
    /// spell, anyone's, was cast for its warp cost (CR 702.185c).
    PermanentLeft {
        left: Filter,
        yours: bool,
        or_warped: bool,
    },
    /// Morbid's "a creature died this turn" (CR 700.4): at least that many
    /// permanents put into a graveyard from the battlefield the filter
    /// matches, as each last existed there. With `yours`, "died under your
    /// control".
    Died {
        died: Filter,
        yours: bool,
        at_least: u32,
    },
    /// "If an artifact entered the battlefield under your control this
    /// turn": a permanent the filter matches entered, by its
    /// characteristics as it entered (CR 603.10), wherever it is now. With
    /// `yours`, its controller then was the asking ability's; with
    /// `another`, it isn't the ability's source (Wary Farmer's "another
    /// creature").
    Entered {
        entered: Filter,
        yours: bool,
        another: bool,
    },
    /// "If you've cast two or more spells this turn": at least that many
    /// spells the filter matches, cast by the asking ability's controller,
    /// by their characteristics as each became cast (CR 601.2i).
    YouCast { spells: CardFilter, at_least: u32 },
    /// Infusion's "if you gained life this turn": the asking ability's
    /// controller gained one or more life (CR 119.9: gaining 0 is no gain).
    GainedLife,
    /// "If an opponent lost life this turn": a player other than the
    /// asking ability's controller did (CR 119.3).
    OpponentLostLife,
    /// Raid's "if you attacked this turn" (an ability word, CR 207.2c):
    /// the asking ability's controller declared one or more attackers this
    /// turn, which only the active player does (CR 508.1).
    YouAttacked,
    /// "If you put a counter on a creature this turn": the asking
    /// ability's controller put one or more counters of `counter`'s kind,
    /// of any kind if none, on a permanent `on` names, on the battlefield
    /// or as it entered (CR 122.6, 122.6a).
    YouPutCounters {
        counter: Option<Counter>,
        on: CountersOn,
    },
    /// "If you've drawn two or more cards this turn": the asking ability's
    /// controller drew at least that many, each draw one card (CR 121.2),
    /// and a card put into their hand without "draw" none (CR 121.5).
    YouDrew { at_least: u32 },
    /// "If a card left your graveyard this turn" (Primary Research): one
    /// or more cards left the asking ability's controller's graveyard,
    /// for any zone, however it left.
    CardLeftYourGraveyard,
}

/// The permanent a `ThisTurn::YouPutCounters` asks of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CountersOn {
    /// "On this creature": the asking ability's own object, and no
    /// earlier one of its card (CR 400.7).
    Itself,
    /// "On a creature": one the filter matches, by its characteristics as
    /// the counters were put.
    Matching(Filter),
}

/// What an "instead", or an "if" said of the instructions after it, asks
/// of the game as its spell or ability resolves, other than kicker and
/// what happened this turn: the instruction before an "instead" is
/// replaced when it holds (CR 614.1a, 608.2c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// Fateful hour's "If you have 5 or less life" (an ability word, CR
    /// 207.2c): the controller's life total compared with the number.
    YourLife(Cmp, u32),
    /// "If this spell was cast from a graveyard": the resolving spell was
    /// put on the stack from one (CR 601.2a).
    CastFromGraveyard,
    /// Threshold's "if there are seven or more cards in your graveyard"
    /// (an ability word, CR 207.2c): the cards in its controller's
    /// graveyard counted, a hidden one a card all the same.
    CardsInYourGraveyard(Count),
    /// Rapier Wit's "If it's your turn": its controller is the active
    /// player, the player whose turn it is (CR 102.1, 109.5).
    YourTurn,
    /// Dose of Dawnglow's "if it isn't your main phase", negated: its
    /// controller is the active player, whose turn it is (CR 102.1,
    /// 109.5), and the step is a main phase, precombat or postcombat, each
    /// "the main phase", an added one postcombat (CR 505.1, 505.1a).
    YourMainPhase,
    /// Opus's "If five or more mana was spent to cast that spell": the
    /// mana spent on the spell whose casting triggered the ability, the
    /// trigger's amount, fixed once its total cost was paid (CR 601.2h).
    ManaSpent(Count),
    /// Shadow of the Goblin's "discard a card. If you do": the player has
    /// a card in hand to start discarding (CR 118.12); a target player
    /// gone discards none (CR 608.2b).
    HasACardInHand(Who),
    /// The Misty Mountains Cold's "sacrifice this Saga. If you do": a
    /// permanent `on` names is still there under the controller's control,
    /// the only one they can sacrifice (CR 701.21a, 118.12).
    Controls(On),
    /// Mirkwood Nurturer's "return up to one other target permanent you
    /// control to its owner's hand. If you do": the target is still there
    /// to move, none for an empty "up to" slot (CR 115.6) or an illegal
    /// target (CR 608.2b).
    OnTheBattlefield(On),
}

/// An end of a library a card is put on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The end a draw takes first (CR 121.1).
    Top,
    Bottom,
}

/// Where a countered spell's card goes in place of its owner's graveyard
/// (CR 701.6a, 614.1a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Countered {
    /// Memory Lapse's "on top of its owner's library".
    LibraryTop,
    /// Remand's "into its owner's hand".
    OwnersHand,
    /// Dissipate's "exile it".
    Exile,
}

/// What "if that spell is countered this way, put it … instead of into
/// that player's graveyard" says of the spell countered just before:
/// where its card goes in place of the graveyard the counter would put it
/// into, and the objects the words name, each to be that spell.
fn countered_instead<'a>(
    countered: &'a Objects,
    then: &'a [i::Effect],
) -> Result<(Countered, [&'a Objects; 3]), String> {
    let that = |o: &Objects| {
        o.filter.alts.is_empty() && o.filter.posts.is_empty() && o.filter.or.is_none()
    };
    let [i::Effect::InsteadOf { then: instead, of }] = then else {
        return Err("an \"if countered this way\" other than an instead".into());
    };
    let i::Effect::Move {
        what: from,
        from: None,
        to: i::Zone::Graveyard(_) | i::Zone::OwnersGraveyard,
        tapped: false,
        transformed: false,
        under: None,
        order: None,
    } = &**of
    else {
        return Err("a countered card put elsewhere instead of other than a graveyard".into());
    };
    let (what, to) = match &**instead {
        i::Effect::Move {
            what,
            from: None,
            to,
            tapped: false,
            transformed: false,
            under: None,
            order: None,
        } => match to {
            i::Zone::OwnersLibraryTop => (what, Countered::LibraryTop),
            i::Zone::OwnersHand => (what, Countered::OwnersHand),
            _ => return Err("a countered card put into another zone instead".into()),
        },
        i::Effect::Exile(what) => (what, Countered::Exile),
        _ => return Err("a countered card moved otherwise instead".into()),
    };
    if !(that(countered) && that(what) && that(from)) {
        return Err("a countered card other than the spell countered".into());
    }
    Ok((to, [countered, what, from]))
}

/// Whether, and whom, the tokens an `Effect::Create` makes attack as they
/// enter (CR 508.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attacks {
    No,
    /// Adeline's "for each opponent, … attacking that player": `n` for
    /// each opponent still in the game, each attacking that one.
    EachOpponent,
    /// "Create … tapped and attacking": attacking what its controller
    /// chooses as it enters, of the defending players, the planeswalkers
    /// they control and the battles they protect.
    Chosen,
}

/// One instruction of a spell or an ability, as it resolves (CR 608.2c).
/// Each names what it acts on through the ability's own [`Who`] and
/// [`Obj`], never a guess: a target by its slot, chosen as the ability
/// was put on the stack (CR 601.2c, 603.3d).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// "Take an extra turn after this one", "target player takes an extra
    /// turn after this one": `who` takes `n` extra turns directly after
    /// this one, added one at a time (CR 500.7).
    ExtraTurns {
        who: Who,
        n: u32,
    },
    /// "After this main phase, there is an additional combat phase
    /// followed by an additional main phase": `phases`, in order, added
    /// directly after the phase `after` names (CR 500.8).
    AdditionalPhases {
        after: AfterPhase,
        phases: Vec<AddedPhase>,
    },
    /// "You skip your next turn", "target player skips their next draw
    /// step": `who` skips their next `n` occurrences of `what` not
    /// skipped already (CR 614.10, 614.10a).
    Skip {
        who: Who,
        what: Skippable,
        n: u32,
    },
    /// Suspend's "remove a time counter from it", of the suspended card
    /// whose ability this is (CR 702.62a).
    RemoveTimeCounter,
    /// Suspend's "you may play it without paying its mana cost": the
    /// exiled card whose ability this is is cast (CR 702.62a, 702.62d).
    CastSuspended,
    /// Electrodominance's "You may cast a spell with mana value X or less
    /// from your hand without paying its mana cost.": as the instruction
    /// resolves, its controller may cast a nonland card of their hand
    /// whose mana value is at most `max`, by an alternative cost of none,
    /// and the spell or ability goes on resolving (CR 608.2g, 118.9).
    CastFromHand {
        max: Amount,
    },
    /// "You may cast the discarded card without paying its mana cost":
    /// the card bound to the slot cast as the instruction resolves, by an
    /// alternative cost of none (CR 608.2g, 118.9). Read, but not run:
    /// reaching it refuses by name.
    CastWithoutPaying(Slot),
    /// Storm's "copy it for each other spell that was cast before it this
    /// turn" (CR 702.40a), of the spell whose trigger this is, the count
    /// the trigger's `amount`, taken as it triggered: none copies nothing,
    /// and any copy refuses by name, since the engine makes no copy of a
    /// spell yet (CR 707.10).
    Storm,
    /// Chain of Vapor's "they may copy this spell and may choose a new
    /// target for that copy": a copy of the resolving spell put onto the
    /// stack (CR 707.10, 707.10c). Read, but not run: reaching it refuses
    /// by name.
    CopySelf,
    /// Madness's "its owner may cast it by paying [cost] rather than
    /// paying its mana cost", of the card whose trigger this is, if it is
    /// still the card madness exiled (CR 702.35a, 608.2g).
    CastMadness,
    /// Madness's "If that player doesn't, they put this card into their
    /// graveyard" (CR 702.35a).
    MadnessToGraveyard,
    /// "Search your library for a Mountain or Forest card": `who`
    /// searches their library and may find a card the filter matches (CR
    /// 701.23a–b), bound to `into`. `goes` where an instruction after
    /// puts it: onto the battlefield, only a card the engine runs is found.
    Search {
        who: Who,
        filter: CardFilter,
        into: Slot,
        goes: Goes,
        /// "Reveal it", "reveal those cards": an instruction after shows
        /// the card found (CR 701.23a, 701.20a).
        reveals: bool,
        /// "Search your library for up to X basic land cards": `Some(n)`
        /// finds up to n cards, n counted once as the search starts (CR
        /// 608.2h), as one search for each (CR 701.23h), none finding a
        /// card one before found (CR 701.23a). `None` finds one.
        up_to: Option<Amount>,
    },
    /// "Search target opponent's graveyard, hand, and library for up to
    /// four cards with that name and exile them. That player shuffles,
    /// then draws a card for each card exiled from their hand this way."
    /// (Unmoored Ego): the resolving instruction's controller finds up to
    /// `up_to` cards of the name chosen before among `whose`'s three zones
    /// (CR 701.23a–b), they're exiled, `whose` shuffles, and draws one for
    /// each found in their hand.
    SearchNamed {
        whose: Who,
        up_to: u32,
    },
    /// "Search your library for up to two basic land cards": the cards
    /// each search of one found, bound together to `into`.
    Gather {
        from: Vec<Slot>,
        into: Slot,
    },
    /// Felidar Retreat's "Put a +1/+1 counter on each creature you
    /// control. Those creatures gain vigilance until end of turn": the
    /// permanents `on` matches as the instruction is followed, bound to
    /// `into` as those objects, which every instruction after it names
    /// (CR 608.2c, 608.2h), one that left no longer among them (CR 400.7).
    BindEach {
        on: On,
        into: Slot,
    },
    /// "Put it onto the battlefield (tapped)", under `who`'s control,
    /// "with a stun counter on it" entering with those counters (CR
    /// 122.6).
    ToBattlefield {
        cards: Cards,
        tapped: bool,
        who: Who,
        counters: Option<(Counter, u32)>,
    },
    /// Reanimate's "Put target creature card from a graveyard onto the
    /// battlefield under your control", Pull Through the Weft's "up to two
    /// target land cards", Bind to Life's "put a creature card from among
    /// them onto the battlefield" of cards milled: the cards `from` names,
    /// each if it is still there (CR 608.2b, 400.7), bound to `into` and
    /// put onto the battlefield together under the controller of the
    /// spell or ability (CR 110.2a).
    FromGraveyardToBattlefield {
        from: GraveyardCards,
        tapped: bool,
        into: Slot,
    },
    /// Replenish's "Return all enchantment cards from your graveyard to
    /// the battlefield": every card of those graveyards with the name, if
    /// one is given, that the filter matches as it resolves, bound to
    /// `into` and put onto the battlefield together under the control of
    /// the player following the instruction (CR 110.2a).
    AllFromGraveyardToBattlefield {
        whose: Whose,
        named: Option<String>,
        filter: CardFilter,
        tapped: bool,
        into: Slot,
    },
    /// Raise Dead's "Return target creature card from your graveyard to
    /// your hand", Fight On!'s "up to two target creature cards": the
    /// cards targeted in those slots of one word "target", each if it is
    /// still there (CR 608.2b), put into its owner's hand, who is the one
    /// following the instruction. They leave the graveyard together (CR
    /// 603.2c).
    FromGraveyardToHand(Vec<usize>),
    /// Chrome Companion's "Put target card from a graveyard on the bottom
    /// of its owner's library": the card targeted in that slot, if it is
    /// still in a graveyard (CR 608.2b), put into its owner's library (CR
    /// 400.3) at that end.
    FromGraveyardToLibrary(usize, End),
    /// Inspiration from Beyond's "return an instant or sorcery card from
    /// your graveyard to your hand", no target: the controller chooses
    /// one of the cards of their graveyard the filter matches as it
    /// resolves (CR 608.2d, 115.10), bound to `into`, none if there is
    /// none.
    ChooseFromGraveyard {
        filter: CardFilter,
        into: Slot,
    },
    /// The cards bound to that slot still in their owner's graveyard (CR
    /// 400.7), put into their owner's hand.
    ChosenFromGraveyardToHand(Slot),
    /// "Then shuffle": a player's library (CR 701.24a).
    Shuffle(Who),
    /// "Shuffles their graveyard into their library": every card of the
    /// player's graveyard put into their library, which is then shuffled
    /// (CR 701.24a).
    ShuffleGraveyardIntoLibrary(Who),
    /// Gaea's Blessing's "Target player shuffles up to three target cards
    /// from their graveyard into their library": the cards targeted in
    /// those slots still in that player's graveyard put into their
    /// library, which is shuffled even if none are (CR 701.24c, 608.2b).
    ShuffleTargetsIntoLibrary {
        who: Who,
        slots: Vec<usize>,
    },
    /// "Draw two cards" (CR 121.2), the number worked out as it is
    /// followed (CR 608.2h).
    Draw {
        who: Who,
        n: Amount,
    },
    /// "Each player draws a card" (Scrawling Crawler): each player still
    /// in the game, the active player's draws first, then each other's in
    /// turn order (CR 121.2c).
    EachDraws {
        n: u32,
    },
    /// "Mill two cards" (CR 701.17a): the top `n` of `who`'s library into
    /// their graveyard, as many as there are (CR 701.17b), bound to
    /// `into` if an instruction after reads them ("from among them").
    Mill {
        who: Who,
        n: Amount,
        into: Option<Slot>,
    },
    /// "Exile target player's graveyard": every card in it moved to exile
    /// (CR 701.13a, 406.2), bound to `into`, "exiled this way".
    ExileGraveyard {
        who: Who,
        into: Slot,
    },
    /// "Exile all opponents' graveyards": every card in the graveyards of
    /// the players `whose` names, relative to the controller, moved to
    /// exile (CR 701.13a, 406.2), bound to `into`.
    ExileGraveyards {
        whose: Whose,
        into: Slot,
    },
    /// "Each opponent sacrifices a creature of their choice": each of the
    /// players `whose` names, relative to the controller, sacrifices `n`
    /// of their own the filter matches, as many as they can (CR 701.21a,
    /// 101.3), each choosing in APNAP order and all sacrificing at once
    /// (CR 101.4).
    EachSacrifices {
        whose: Whose,
        n: Amount,
        filter: Filter,
    },
    /// "Each opponent exiles a card from their hand": each of those
    /// players, in APNAP order, chooses one card of their own hand, and
    /// then the chosen cards are exiled at once (CR 101.4, 701.13a).
    ExileFromHand(Whose),
    /// "Discard two cards": the player chooses which (CR 701.9a), bound
    /// to `into` for "each land card discarded this way"; "at random",
    /// chance does (CR 701.9b).
    Discard {
        who: Who,
        n: u32,
        into: Slot,
        random: bool,
    },
    /// Burglar Rat's "each opponent discards a card", Liliana of the
    /// Veil's "each player discards a card": those players still in the
    /// game choose in APNAP order, each as `Discard` does, and then the
    /// chosen cards are discarded at once (CR 101.4, 701.9a, 800.4a).
    /// `into` holds every card discarded.
    EachDiscards {
        whose: Discarding,
        n: u32,
        into: Slot,
        random: bool,
    },
    /// Revealing Eye's "that player discards that card": the card chosen
    /// from `who`'s hand and bound to `card`, discarded if it is still
    /// there (CR 701.9a).
    DiscardFound {
        who: Who,
        card: Slot,
    },
    /// "Target player reveals their hand. You choose a nonland card from
    /// it. That player discards that card." (CR 701.20a, 701.9a), or
    /// "Exile that card." (CR 701.13a): the controller chooses a card the
    /// filter matches, if there is one, and `then` says where it goes.
    RevealChoose {
        who: Who,
        filter: CardFilter,
        /// "You may choose": none is a legal answer even where a card
        /// matches (CR 608.2d).
        may: bool,
        then: HandChoice,
    },
    /// CR 119.3.
    LoseLife {
        who: Who,
        n: Amount,
    },
    /// Thieves' Guild Enforcer's "each opponent mills two cards": the
    /// instruction's controller's opponent still in the game mills that
    /// many (CR 701.17a, 800.4a). Among several, refused by name as it
    /// resolves: a log prints each player's milling on a line of its own,
    /// which the replay doesn't read as one instruction's.
    EachOpponentMills(u32),
    /// "Each opponent loses 1 life": each of those players still in the
    /// game, relative to the instruction's controller, the amount worked
    /// out once (CR 119.3, 608.2h, 800.4a).
    EachLosesLife {
        whose: Whose,
        n: Amount,
    },
    GainLife {
        who: Who,
        n: Amount,
    },
    /// Aria of Flame's "each opponent gains 10 life": each of those
    /// players still in the game, relative to the instruction's
    /// controller, the amount worked out once (CR 119.3, 608.2h, 800.4a).
    EachGainsLife {
        whose: Whose,
        n: Amount,
    },
    /// "You get {E}{E}": that many energy counters on the player (CR
    /// 107.14, 122.1).
    GetEnergy {
        who: Who,
        n: Amount,
    },
    /// Invert Polarity's "flip a coin": `who` calls it and flips it, and
    /// wins if the call matches the side up (CR 705.2), which
    /// `Effect::IfWonFlip` reads after.
    FlipCoin {
        who: Who,
    },
    /// "If you win the flip, …" (`won`), "if you lose the flip, …": these
    /// instructions, only if the flip before came out so (CR 705.2).
    IfWonFlip {
        won: bool,
        then: Vec<Effect>,
    },
    /// Invert Polarity's "gain control of that spell": the target spell
    /// in the slot is controlled from now on by this one's controller (CR
    /// 112.2), and a permanent spell enters under their control (CR
    /// 608.3a).
    GainControlOfSpell(usize),
    /// "You may choose new targets for it": nothing for a spell with no
    /// targets; one with targets is refused as this resolves.
    MayChooseNewTargets(usize),
    /// Galvanic Discharge's "you may pay any amount of {E}": `who`
    /// chooses how many of their energy counters to remove, each {E}
    /// one (CR 107.14), none declining the "may"; `Amount::EnergyPaid`
    /// reads how many after.
    PayEnergy {
        who: Who,
    },
    /// Providence's "your life total becomes 26", Blessed Wind's "Target
    /// player's life total becomes 20": the player gains or loses what
    /// makes it that (CR 119.5).
    LifeTotalBecomes {
        who: Who,
        n: u32,
    },
    /// Biorhythm's "Each player's life total becomes the number of
    /// creatures they control": each player still in the game gains or
    /// loses what makes theirs that, the amount counted for each of them
    /// (CR 119.5).
    EachLifeTotalBecomes(Amount),
    /// "Destroy target creature" (CR 701.8a): to its owner's graveyard.
    Destroy(On),
    /// "Exile target creature" (CR 701.13a). With `into`, the target card
    /// a graveyard held, bound there once it is in exile, which "if a
    /// creature card is exiled this way" reads (CR 608.2c); bound to none
    /// when the target was illegal, which is not exiled (CR 608.2b).
    Exile {
        on: On,
        into: Option<Slot>,
    },
    /// "Exile the top five cards of your library": the top `n` of
    /// `whose` library go to exile, face up (CR 406.3), bound to `into`,
    /// which "cards exiled this way" reads. Bomat Courier's "exile the top
    /// card of your library face down" is `face_down`: no player may look
    /// at it, and it has no characteristics there (CR 406.3, 406.3a).
    ExileTop {
        whose: Who,
        n: Amount,
        into: Slot,
        face_down: bool,
    },
    /// Bomat Courier's "Put all cards exiled with this creature into their
    /// owners' hands": the cards in exile that an ability of the same
    /// object exiled, which its abilities are linked to (CR 607.2a).
    ExiledWithToHands,
    /// "You may play cards exiled this way until the end of your next
    /// turn", or Count on Luck's "You may play that card this turn": the
    /// controller may play the cards bound to `cards` while
    /// they stay in exile (CR 400.7), a land as a land play (CR 305.2a)
    /// and a spell as its type allows (CR 117.1a), for as long as `until`
    /// says. "You may cast that card for as long as it remains exiled, and
    /// mana of any type can be spent to cast it" is one too: `lands` false,
    /// since a land is played and never cast (CR 116.2a, 601.3), and `any_type`
    /// changing only how its cost may be paid (CR 118.14, 609.4b).
    MayPlayExiled {
        cards: Slot,
        lands: bool,
        until: ExiledFor,
        any_type: bool,
    },
    /// "You may play an additional land this turn": the controller's
    /// lands this turn go up by `n` (CR 305.2), ending in cleanup (CR
    /// 514.2).
    ExtraLandsThisTurn(u32),
    /// "Exile target nonland permanent an opponent controls until this
    /// Aura leaves the battlefield": exiled only while the ability's
    /// source is still on the battlefield, and returned under its owner's
    /// control as the source leaves (CR 610.3, 610.3b–c).
    ExileUntilLeaves(On),
    /// "Return target permanent to its owner's hand".
    ToOwnersHand(On),
    /// Condemn's "Put target attacking creature on the bottom of its
    /// owner's library" and Azorius Charm's "on top of its owner's
    /// library" (CR 400.3): one target permanent.
    ToOwnersLibrary(On, End),
    /// Trip Up's "Target nonland permanent's owner puts it on their
    /// choice of the top or bottom of their library": one target
    /// permanent, the end its owner chooses as it resolves (CR 608.2d,
    /// 400.3).
    ToOwnersLibraryOwnersChoice(On),
    /// "Return this card from your graveyard to your hand": the
    /// ability's source, if it is still in its owner's graveyard. Such an
    /// ability functions only there (CR 113.6m, `Triggered::from_graveyard`).
    SelfFromGraveyardToHand,
    /// Reassembling Skeleton's "Return this card from your graveyard to the
    /// battlefield tapped": the ability's source, if it is still in its
    /// owner's graveyard, entering under the control of the player
    /// following the instruction (CR 110.2a). It too functions only there
    /// (CR 113.6m).
    SelfFromGraveyardToBattlefield {
        tapped: bool,
    },
    /// "This creature becomes prepared": the ability's source, if it is
    /// still the permanent it was, gets the designation, as long as it has
    /// a prepare spell and hasn't it already (CR 723.3a).
    BecomesPrepared,
    /// "This Mount becomes saddled until end of turn" (CR 702.171b): a
    /// designation each permanent keeps until the turn ends or it leaves.
    BecomesSaddled(On),
    /// "Put this card onto the battlefield attacking", of an ability that
    /// functions only in exile (`Triggered::from_exile`): the card, if it
    /// is still in exile, enters under its owner's control (CR 108.4a)
    /// attacking the defending player (CR 508.4).
    SelfFromExileAttacking,
    /// Undying's and persist's "return it to the battlefield under its
    /// owner's control with a +1/+1 counter on it" (CR 702.93a, 702.79a):
    /// the card the ability's source became in its owner's graveyard as it
    /// died, if it is still that object there (CR 400.7e), entering with
    /// the counter (CR 122.6) under its owner's control. Enduring
    /// Curiosity's "return it to the battlefield under its owner's control.
    /// It's an enchantment.", and any own dies trigger's bare "return it",
    /// is the same return with no counter, `ops` applying to the permanent
    /// as it enters (CR 611.2e) until the game ends (CR 611.2a).
    ReturnDied {
        counter: Option<Counter>,
        ops: Vec<Op>,
    },
    /// "Tap target land", "untap it" (CR 701.26a).
    Tap(On),
    Untap(On),
    /// Provoke's "block this creature this combat if able": a requirement
    /// on `blocker` (CR 509.1c, 702.39a) for this combat.
    MustBlock {
        blocker: Obj,
        attacker: Obj,
    },
    /// Fog's "Prevent all combat damage that would be dealt this turn"
    /// (CR 615.1): every source's combat damage to anything, until the
    /// turn ends (CR 514.2).
    PreventAllCombatDamageThisTurn,
    /// Tangle's "Each attacking creature doesn't untap during its
    /// controller's next untap step": each object as it is now (CR 400.7)
    /// is kept from untapping (CR 502.3) in the next untap step of
    /// whoever controls it then, the effect ending with that step whether
    /// it was tapped or not (Spore Cloud's rulings).
    DoesntUntapNext(On),
    /// "Prevent all combat damage that would be dealt to and dealt by this
    /// creature this turn" (CR 615.1): a shield around `of` until the
    /// turn ends, on the combat damage dealt to it if `to`, by it if `by`.
    PreventCombatDamage {
        of: Obj,
        to: bool,
        by: bool,
    },
    /// Heroic's "prevent all damage that would be dealt to it this turn"
    /// (CR 615.1): a shield around one object until the turn ends, on all
    /// the damage dealt to it, combat or not.
    PreventDamageTo(Obj),
    /// Circle of Protection: Red's "The next time a red source of your
    /// choice would deal damage to you this turn, prevent that damage":
    /// its controller chooses a source `of` matches as it resolves (CR
    /// 609.7a), and the next damage that source would deal them this turn
    /// is prevented, if it still matches then (CR 609.7b, 615.9).
    PreventNextDamageFromChosen {
        of: Filter,
    },
    /// "Collect evidence 4": its controller exiles any number of cards
    /// from their graveyard with total mana value 4 or greater (CR
    /// 701.59a), chosen as it resolves. Only in a "may", which is offered
    /// only to a player able to (CR 701.59b).
    CollectEvidence(u32),
    /// A dies trigger's "exile it": the card its source became in its
    /// owner's graveyard, if it is still there (CR 400.7e).
    ExileDied,
    /// "Return this card to the battlefield tapped" after `ExileDied`:
    /// the card it exiled, from exile, under the control of the ability's
    /// controller (CR 110.2a).
    ReturnExiledDied {
        tapped: bool,
    },
    /// Personify's "then return that card to the battlefield under its
    /// owner's control": the card a target permanent (or the source
    /// itself) became as an instruction before exiled it, bound to
    /// `cards`, if it is still that card in exile (CR 400.7j), entering
    /// under `under`'s control, back face up if `transformed` (CR
    /// 712.11a). A token exiled stays there (CR 111.8).
    ExiledToBattlefield {
        cards: Slot,
        tapped: bool,
        transformed: bool,
        under: Under,
    },
    /// Misdirection's "Change the target of target spell with a single
    /// target": the spell in the slot has its target changed, as this
    /// resolves, to another target legal for it, chosen by this one's
    /// controller, or left as it is with none (CR 115.7a).
    ChangeTarget(usize),
    /// "Untap up to three lands": its controller chooses as it resolves
    /// up to `n` of the tapped permanents `on` matches, and untaps them
    /// (CR 608.2d, 701.26b).
    UntapUpTo {
        n: u32,
        on: On,
    },
    /// "Sacrifice this creature", "sacrifice them" (CR 701.21a): only a
    /// permanent its controller controls.
    Sacrifice(On),
    /// "Sacrifice that many permanents", annihilator's "defending player
    /// sacrifices a permanent of their choice" (CR 701.21a, 702.86a): `n`
    /// of the permanents `who` controls that `filter` matches, `n` counted
    /// as it is followed, chosen by that player as it resolves.
    SacrificeChosen {
        who: Who,
        n: Amount,
        filter: Filter,
        /// Rhovanion Rampager's "the sacrificed creature": the permanents
        /// sacrificed, bound here, none if none was.
        into: Option<Slot>,
    },
    /// Wayward Guide-Beast's "return a land you control to its owner's
    /// hand": `n` of the permanents the controller controls that `filter`
    /// matches, chosen by them as it resolves (CR 608.2d), each to its
    /// owner's hand (CR 400.3), as many as there are (CR 609.3).
    ReturnChosen {
        n: Amount,
        filter: Filter,
    },
    /// "Blight 2": the controller puts that many -1/-1 counters on a
    /// creature they control (CR 701.68a), chosen as it resolves (CR
    /// 608.2d). One who controls none puts them on none (CR 609.3); in a
    /// "may", they can't choose to (CR 701.68b).
    Blight(u32),
    /// "Counter target spell", "counter target activated or triggered
    /// ability" (CR 701.6a): the spell or ability in this target slot.
    Counter(usize),
    /// Memory Lapse's "Counter target spell. If that spell is countered
    /// this way, put it on top of its owner's library instead": the spell
    /// in this target slot countered (CR 701.6a), its card put `to` in
    /// place of its owner's graveyard (CR 614.1a).
    CounterInstead {
        slot: usize,
        to: Countered,
    },
    /// "Create a 0/1 green Plant creature token", "create X … tokens,
    /// where X is the number of creatures you control": `n` tokens with
    /// this text, its controller's, `n` counted as it is followed (CR
    /// 111.1–111.3, 608.2h).
    /// "For each opponent, create a 1/1 … token that's tapped and
    /// attacking that player": with `attacking`, `n` tokens for each
    /// opponent still in the game, each attacking that opponent (CR
    /// 508.4).
    /// Shark Typhoon's "create an X/X blue Shark creature token": with
    /// `size`, the token's power and toughness are each that amount,
    /// counted once as the instruction is followed (CR 608.2h), and its
    /// text says none.
    Create {
        /// Who creates the tokens, and so owns and controls them (CR
        /// 111.2).
        who: Who,
        n: Amount,
        token: Box<crate::deck::CardText>,
        size: Option<Amount>,
        /// The +1/+1 counters each enters with (an Incubator's, CR
        /// 701.53a, 122.6).
        counters: Option<Amount>,
        tapped: bool,
        attacking: Attacks,
        /// "Create a 2/2 red Dwarf creature token, then attach this
        /// Equipment to it": the tokens made, bound for the instructions
        /// after it as those objects (CR 608.2c, 400.7), if one names
        /// them.
        into: Option<Slot>,
    },
    /// CR 701.71a: "To empower Jace N means 'If you don't control a Jace
    /// planeswalker token, create a blue Jace planeswalker token with 0
    /// loyalty, ‘[−1]: Surveil 1,’ and ‘[−3]: Draw a card.’ Choose a
    /// Jace planeswalker token you control. Put N loyalty counters on
    /// it.'" The token is `token`.
    EmpowerJace {
        n: Amount,
        token: Box<crate::deck::CardText>,
    },
    /// CR 701.14a: "Target creature you control fights target creature
    /// an opponent controls": each deals damage equal to its power to
    /// the other, both at once.
    Fight {
        a: Obj,
        b: Obj,
    },
    /// CR 701.47a: "To amass [subtype] N means “If you don't control an
    /// Army creature, create a 0/0 black [subtype] Army creature token.
    /// Choose an Army creature you control. Put N +1/+1 counters on that
    /// creature. If it isn't a [subtype], it becomes a [subtype] in
    /// addition to its other types.”" The token is `token`, `of` the
    /// creature type.
    Amass {
        of: Subtype,
        n: Amount,
        token: Box<crate::deck::CardText>,
    },
    /// "Create X tokens that are copies of target artifact or creature
    /// you control": `n` tokens, its controller's, each with the copiable
    /// values of the object as it is now (CR 111.1, 707.2), bound in
    /// `into` for the instructions after it. One gone is no copy (CR
    /// 111.12).
    CreateCopy {
        n: Amount,
        of: Obj,
        tapped: bool,
        into: Slot,
    },
    /// Embalm's and eternalize's "Create a token that's a copy of this
    /// card, except …" (CR 702.128a, 702.129a): one token, its
    /// controller's, with the copiable values of the ability's source card
    /// wherever it now is, and the exceptions (CR 707.9b).
    CreateCopyOfCard(Vec<Except>),
    /// "That artifact deals damage equal to its mana value to this
    /// creature" (Goblin Tinkerer): the source is a target permanent, as it
    /// is now or last existed (CR 120.2b, 608.2h).
    DamageFrom {
        from: Obj,
        to: DamageTo,
        n: Amount,
    },
    /// "~ deals 3 damage to any target": the source is the spell or the
    /// ability's source (CR 120.1).
    Damage {
        to: DamageTo,
        n: Amount,
    },
    /// Pyrokinesis's "deals 4 damage divided as you choose among any
    /// number of target creatures": `n` damage from the spell, divided as
    /// it was cast among the targets chosen in `slots`, each at least 1
    /// (CR 601.2d), all dealt at once (CR 120.3), none to a target
    /// illegal as it resolves (CR 608.2b).
    DamageDivided {
        slots: Vec<usize>,
        n: u32,
    },
    /// "If any source you control would deal damage to a permanent or
    /// player this turn, it deals double that damage to that permanent or
    /// player instead" (Quest for Pure Flame): a replacement effect (CR
    /// 614.1a) on all damage a source its controller controls deals, until
    /// it ends in cleanup (CR 514.2), multiplying it by `by`.
    MultiplyDamageThisTurn {
        by: u32,
    },
    /// "Damage can't be prevented this turn" (Stomp): until cleanup (CR
    /// 514.2), prevention effects prevent no damage (CR 615.12).
    DamageCantBePreventedThisTurn,
    /// Skullcrack's "Players can't gain life this turn.": until cleanup
    /// (CR 514.2), no player gains life, by any effect (CR 119.7).
    PlayersCantGainLifeThisTurn,
    /// "Defending player can't cast spells this turn": the player casts
    /// no spell until cleanup, by any permission (CR 101.2, 514.2).
    CantCastThisTurn(Who),
    /// "If that creature would die this turn, exile it instead" (Magma
    /// Spray): a replacement effect (CR 614.1a) on the object as it is now
    /// (CR 400.7), until cleanup (CR 514.2), putting it into exile where it
    /// would be put into a graveyard from the battlefield (CR 700.4).
    ExileIfDiesThisTurn(Obj),
    /// Warp's delayed trigger: "exile the permanent this spell becomes",
    /// the object it was created for, which does nothing once that has
    /// left (CR 400.7); then "its owner may cast this card after the
    /// current turn has ended for as long as it remains exiled", a warped
    /// card (CR 702.185a–b).
    ExileWarped,
    /// Pillar of Flame's "If a creature dealt damage this way would die
    /// this turn, exile it instead": `ExileIfDiesThisTurn` on each object
    /// the damage instruction just before dealt damage to, each a
    /// creature.
    ExileIfDealtDamageDiesThisTurn,
    /// Creeping Tar Pit's "It can't be blocked this turn": a restriction
    /// on the object as it is now (CR 400.7, 509.1b), until cleanup (CR
    /// 514.2).
    CantBeBlockedThisTurn(Obj),
    /// Summit Intimidator's "target creature can't block this turn": a
    /// restriction on the object as it is now (CR 400.7, 509.1b), until
    /// cleanup (CR 514.2).
    CantBlockThisTurn(Obj),
    /// The controller scries (CR 701.22a).
    Scry(u32),
    /// The controller surveils (CR 701.25a).
    Surveil(u32),
    /// "Draw a card at the beginning of the next turn's upkeep": a
    /// delayed triggered ability created as this resolves (CR 603.7a),
    /// triggering once at the next such step of a later turn (CR
    /// 603.7b). Its instructions name nothing of the spell's but its
    /// controller.
    /// "Sacrifice them at the beginning of the next end step": with
    /// `next`, at the first such step to begin after it is created, this
    /// turn's if it hasn't begun yet (CR 513.2). Its instructions name the
    /// objects made before it as those objects (CR 603.7c).
    Delayed {
        step: TurnStep,
        next: bool,
        effects: Vec<Effect>,
        /// Sneak Attack's "Sacrifice the creature": for each pair, the
        /// permanents the cards in the first slot are as the trigger is
        /// created, bound as objects in the second (CR 603.7c, 400.7).
        entered: Vec<(Slot, Slot)>,
    },
    /// Earthbend's "When that land dies or is put into exile, return it to
    /// the battlefield tapped under your control" (CR 701.66a): a delayed
    /// triggered ability created as this resolves (CR 603.7a), waiting for
    /// the object `on` names to leave the battlefield for its owner's
    /// graveyard or exile, once (CR 603.7b). It names that object (CR
    /// 603.7c) and its controller is this one's (CR 603.7d–e).
    WhenDiesOrExiled {
        on: On,
        effects: Vec<Effect>,
    },
    /// A Good Day to Die's "When that creature dies this turn, you draw a
    /// card": a delayed triggered ability created as this resolves (CR
    /// 603.7a), waiting for the object `of` names to be put into a
    /// graveyard from the battlefield (CR 700.4) this turn, a duration
    /// that object meets at most once (CR 603.7b, 400.7). Its
    /// instructions name nothing of this one's, and its controller is
    /// this one's (CR 603.7d).
    WhenDiesThisTurn {
        of: Obj,
        effects: Vec<Effect>,
    },
    /// Earthbend's "return it to the battlefield tapped under your
    /// control": the card the delayed trigger's object became where it
    /// went, if it is still that object there (CR 603.6c, 400.7), entering
    /// tapped under the trigger's controller's control. Only
    /// `WhenDiesOrExiled`'s instructions hold it.
    ReturnWhatLeftTapped,
    /// Ill-Timed Explosion's "When you do, …" after "you may discard two
    /// cards": a reflexive triggered ability (CR 603.12), created as the
    /// discard is made and triggering on it at once, put on the stack the
    /// next time a player would receive priority (CR 603.3), once the
    /// spell has resolved. It reads only the cards the spell bound before
    /// it, and its targets are its own, chosen as it is put on the stack
    /// (CR 603.3d): Invasion of Tarkir's "When you do, this Siege deals X
    /// plus 2 damage to any other target".
    Reflexive(Program),
    /// Dark Ritual's "Add {B}{B}{B}": mana in its controller's pool (CR
    /// 106.3).
    AddMana(crate::mana::ManaPool),
    /// "Add one mana of any color": the one its controller chooses of
    /// these, as it resolves (CR 106.3, 608.2d).
    AddManaOf(Vec<crate::mana::ManaPool>),
    /// Firebending X's "add X {R}": `each` once for each of `n`, counted
    /// as it resolves (CR 608.2h).
    AddManaTimes {
        each: crate::mana::ManaPool,
        n: Amount,
    },
    /// Firebending's "add {R}. Until end of combat, you don't lose this
    /// mana as steps and phases end": the mana the add before it added,
    /// `each` once for each of `n`, stays in its controller's pool as each
    /// combat step ends, until the effect expires as the combat phase does
    /// (CR 500.5, 500.5a).
    KeepManaUntilEndOfCombat {
        each: crate::mana::ManaPool,
        n: Amount,
    },
    /// CR 122.1, 122.6: Blast Zone's X counted as it resolves.
    PutCounters {
        on: On,
        counter: Counter,
        n: Amount,
    },
    /// "Put a +1/+1 counter and a double strike counter on ~": counters
    /// of several kinds put on each at once, one event for each permanent
    /// (CR 122.6, 603.2c).
    PutCountersEach {
        on: On,
        counters: Vec<(Counter, u32)>,
    },
    /// Endure N (CR 701.63a): the controller of `on` chooses to put `n`
    /// +1/+1 counters on it, and if they don't, `otherwise` makes the
    /// N/N Spirit. Endure 0 does nothing (CR 701.63b), and a permanent
    /// that has left the battlefield can take no counters, so the token is
    /// made with no choice.
    Endure {
        on: Obj,
        n: Amount,
        otherwise: Vec<Effect>,
    },
    /// "Remove all fate counters from all permanents": every counter of
    /// the kind on each.
    RemoveAllCounters {
        on: On,
        counter: Counter,
    },
    /// Thing in the Ice's "remove an ice counter from this creature": as
    /// many of the kind as `n`, or as it has (CR 609.3).
    RemoveCounters {
        on: On,
        counter: Counter,
        n: u32,
    },
    /// "Target creature gets +3/+3 until end of turn": a continuous effect
    /// on the object as it resolves (CR 611.2c), ending in cleanup (CR
    /// 514.2).
    UntilEndOfTurn {
        on: On,
        ops: Vec<Op>,
        /// The modification as many times as `Per` says.
        per: Option<Per>,
    },
    /// "Until end of turn, this land becomes a 3/3 black Beholder creature
    /// with menace and \"Whenever this creature attacks, …\"": one
    /// continuous effect on the ability's source as it resolves (CR
    /// 611.2c), ending in cleanup (CR 514.2), that also gives it the quoted
    /// abilities (CR 113.10, 613.1f), each one of the card's own
    /// (`Lowered::quoted`).
    GrantsItself {
        ops: Vec<Op>,
        quoted: Vec<Quoted>,
    },
    /// "It becomes a 4/4 Ape creature", with no duration: a continuous
    /// effect on the object as it resolves (CR 611.2c) that lasts until
    /// the end of the game (CR 611.2a).
    Indefinitely {
        on: On,
        ops: Vec<Op>,
    },
    /// "Target opponent gains control of it": from now on, `who` controls
    /// the permanent (CR 613.1b), a control change that removes it from
    /// combat (CR 506.4).
    GainControl {
        who: Who,
        of: Obj,
    },
    /// "You may …": the controller chooses, as the instruction is
    /// reached, whether to follow these (CR 608.2d; a triggered ability's
    /// "may" is chosen as it resolves, CR 603.5).
    May(Who, Vec<Effect>),
    /// "Put a Goblin permanent card from your hand onto the battlefield":
    /// the controller chooses one the filter matches, if they have one.
    PutFromHand {
        filter: CardFilter,
        tapped: bool,
        /// Aether Vial's "with mana value equal to the number of charge
        /// counters on this artifact", Anticausal Vestige's "less than or
        /// equal to the number of lands you control": the amount counted
        /// as the instruction is followed (CR 608.2h).
        mana_value: Option<(Cmp, Amount)>,
        /// Kinscaer Sentry's "onto the battlefield tapped and attacking"
        /// (CR 508.4): attacking the player its controller attacks, never
        /// declared an attacker.
        attacking: bool,
        /// Sneak Attack's "That creature gains haste": the card put, or
        /// none, bound here for what follows.
        into: Option<Slot>,
    },
    /// "Each opponent may put any number of artifact, creature,
    /// enchantment, and/or land cards from their hand": each player
    /// `whose` names, relative to the controller, chooses any number of
    /// the cards of their own hand that `filter` matches, zero included
    /// (CR 107.1c), or up to `up_to` ("each player may put a … card",
    /// Show and Tell), in APNAP order (CR 101.4), all bound to `into`.
    PutFromHands {
        whose: Whose,
        filter: CardFilter,
        up_to: Option<u32>,
        into: Slot,
    },
    /// "…onto the battlefield", after `PutFromHands`: each of the cards
    /// still in its owner's hand enters under that owner's control, the
    /// player who put it (CR 110.2a), all at once (CR 101.4).
    HandsToBattlefield {
        cards: Cards,
        tapped: bool,
    },
    /// "Reveal the top card of your library": the top `n` cards of
    /// `whose` library are revealed (CR 701.20a), and bound to `into`.
    /// `blind` if nothing the instruction goes on to do reads what they
    /// are, only where they go (Fact or Fiction's piles), so a hidden
    /// card among them may stay hidden when no one says what it is.
    RevealTop {
        whose: Who,
        n: Amount,
        into: Slot,
        blind: bool,
    },
    /// "Reveal cards from the top of your library until you reveal a land
    /// card": `whose` library's cards are revealed (CR 701.20a) one at a
    /// time from the top, as the card's text says, stopping at the first
    /// the filter matches (discover's and cascade's, CR 701.57a, 702.85a,
    /// spell the same out), or at
    /// none once the library is all revealed. That card is bound to
    /// `into`, and every card revealed, it too, to `all`, which "the rest"
    /// reads. With `exile`, "exile cards from the top of your library
    /// until you exile a nonland card": each is exiled face up instead
    /// (CR 406.3). `enters` if an instruction after puts the card found
    /// onto the battlefield.
    RevealUntil {
        whose: Who,
        filter: CardFilter,
        exile: bool,
        enters: bool,
        into: Slot,
        all: Slot,
    },
    /// "Look at the top four cards of your library": bound to `into`,
    /// seen by the controller alone, so to everyone else they stay
    /// hidden (CR 400.2).
    LookAtTop {
        whose: Who,
        n: Amount,
        into: Slot,
    },
    /// "Put one of them into your hand": the controller chooses `n` of
    /// the cards bound to `from`, bound to `into`.
    ChooseAmong {
        from: Slot,
        n: u32,
        into: Slot,
    },
    /// Feldon's "Choose one of them.", of cards exiled this way: as
    /// `ChooseAmong`, of those of `from` still in exile (CR 400.7).
    ChooseAmongExiled {
        from: Slot,
        n: u32,
        into: Slot,
    },
    /// "Put up to two creature cards with total mana value 6 or less from
    /// among them": the controller chooses up to `up_to` of the cards
    /// bound to `from` that `filter` matches, whose mana values add up to
    /// no more than `total_mana_value` if it is said, bound to `into`;
    /// `enters` if an instruction after puts them onto the battlefield.
    ChooseMatching {
        from: Slot,
        /// Where `from`'s cards are: a library, or a graveyard they
        /// were milled into.
        found_in: FoundIn,
        /// One must be chosen if any matches ("put a land card from
        /// among them", no "may").
        must: bool,
        up_to: u32,
        filter: CardFilter,
        total_mana_value: Option<u32>,
        enters: bool,
        /// An instruction after reveals the cards chosen ("You may reveal
        /// a Dinosaur or land card from among them").
        reveals: bool,
        into: Slot,
    },
    /// Portent of Calamity's "For each card type, you may exile a card of
    /// that type from among them": the controller chooses cards bound to
    /// `from` still in the library, each of a card type no other chosen
    /// card was chosen for (CR 205.2a), none too, and they are exiled face
    /// up (CR 406.3), bound to `into`.
    ExileOnePerType {
        from: Slot,
        into: Slot,
    },
    /// "An opponent separates those cards into two piles": an opponent
    /// of the controller puts each card bound to `from` into one of two
    /// piles (CR 700.3a), the first bound to `into`, the second the rest.
    /// Either may be empty (CR 700.3d), and the cards stay where they are
    /// (CR 700.3c).
    SeparatePiles {
        from: Slot,
        into: Slot,
    },
    /// "Put one pile into your hand": the controller chooses one of the
    /// two piles `SeparatePiles` made of `from`, the first bound to
    /// `first`, and it is bound to `into`; the other pile is the rest.
    ChoosePile {
        from: Slot,
        first: Slot,
        into: Slot,
    },
    /// "Put that card into your hand": into `who`'s hand, from the zone
    /// `from` they were found in.
    ToHand {
        cards: Cards,
        who: Who,
        from: FoundIn,
    },
    /// "Put them back in any order", "the rest on the bottom of your
    /// library in any order": the controller orders them (CR 401.4), or
    /// chance does, "in a random order".
    ToLibrary {
        cards: Cards,
        top: bool,
        from: FoundIn,
        order: Arranged,
    },
    /// "The rest into your graveyard": each card found goes to its
    /// owner's graveyard (CR 400.3), Strategic Planning's two.
    ToGraveyard {
        cards: Cards,
        from: FoundIn,
    },
    /// "You may reveal that card": the cards bound to `cards`, looked at
    /// by their controller alone, are revealed to everyone (CR 701.20a)
    /// and bound to `into`, which a "revealed this way" reads.
    Reveal {
        cards: Slot,
        into: Slot,
    },
    /// "Reveal any number of Dragon cards from your hand": the controller
    /// chooses any number of the cards of their hand the filter matches,
    /// none too, and they are revealed where they are (CR 701.20a–b),
    /// bound to `into`, "revealed this way".
    RevealFromHand {
        filter: CardFilter,
        into: Slot,
    },
    /// "Transform this creature": the ability's own permanent turns over
    /// to its other face (CR 701.27a).
    Transform,
    /// Thespian's Stage's "This land becomes a copy of target land, except
    /// it has this ability": the ability's own permanent takes the copiable
    /// values of `of` for as long as it stays (CR 707.2, 707.4, 613.2a).
    BecomeCopy {
        of: Obj,
        except: Vec<Except>,
    },
    /// "If it's a land card, …": these instructions, only if the card
    /// bound to `card` matches. `otherwise` is the "Otherwise, …" right
    /// after one (Archdruid's Charm): only if that one's card didn't.
    IfCard {
        card: Slot,
        filter: CardFilter,
        otherwise: bool,
        then: Vec<Effect>,
    },
    /// "If you don't, …" right after an `Effect::May`: these instructions
    /// only if its player answered no, or couldn't choose to (CR 118.12,
    /// 608.2d).
    IfDeclined {
        then: Vec<Effect>,
    },
    /// "You may choose a nonland card from it. If you do, …": these
    /// instructions only if a card was chosen and bound to `card` (CR
    /// 608.2c).
    IfChosen {
        card: Slot,
        then: Vec<Effect>,
    },
    /// Pyroblast's "Counter target spell if it's blue": these instructions
    /// only if the target in the slot still matches the filter as they
    /// are followed, a spell by its card's characteristics and a
    /// permanent by what the layers make it. With `past`, Choking Sands'
    /// "If that land was nonbasic": a target permanent an instruction
    /// before moved is read as it last existed (CR 608.2h).
    IfTarget {
        target: usize,
        filter: Filter,
        past: bool,
        then: Vec<Effect>,
    },
    /// Aunt May's "If it's a Spider, put a +1/+1 counter on it": these
    /// instructions only if the object the trigger event names matches the
    /// filter as they are followed, what the layers make it, or as it last
    /// existed once it has left the battlefield (CR 608.2h).
    IfTriggering {
        filter: Filter,
        then: Vec<Effect>,
    },
    /// Void's "~ deals 3 damage instead if a nonland permanent left the
    /// battlefield this turn": these instructions only if what happened
    /// this turn holds as they are followed, or with `holds` false only if
    /// it doesn't, as the instruction an "instead" replaces is.
    IfThisTurn {
        cond: ThisTurn,
        holds: bool,
        then: Vec<Effect>,
    },
    /// "If this is the second time this ability has resolved this turn":
    /// these instructions only if, counting this resolution, the ability
    /// has resolved that many times this turn, of its permanent as the
    /// object it is (CR 400.7). The engine copies no ability yet; a copy
    /// would count as the ability (CR 707.10b).
    IfNthResolution {
        n: u32,
        then: Vec<Effect>,
    },
    /// "If this spell was kicked, …" (CR 702.33d), "if this spell was
    /// cast using teamwork, …" (CR 702.194b): these instructions only if
    /// the spell resolving was cast paying that optional cost, or with
    /// `was` false only if it wasn't, as the instruction an "instead"
    /// replaces is.
    Kicked {
        by: Paid,
        was: bool,
        then: Vec<Effect>,
    },
    /// "If the gift was promised, …" (CR 702.174k): these instructions
    /// only if the spell resolving was cast with an opponent chosen for its
    /// gift.
    Gifted {
        then: Vec<Effect>,
    },
    /// "If you have 5 or less life, create five of those tokens
    /// instead": these instructions only if the check holds as they are
    /// followed, or with `holds` false only if it doesn't, as the
    /// instruction an "instead" replaces is.
    IfCheck {
        check: Check,
        holds: bool,
        then: Vec<Effect>,
    },
    /// "If there are four or more chorus counters on ~, …", "if its
    /// mana value is 2 or less": these instructions, only if `n` compares
    /// with `than` as `cmp` says, both worked out as they are followed,
    /// of an object gone as it last existed (CR 608.2h). A negative power
    /// is compared as it is (CR 107.1b), and an amount of an illegal
    /// target can't be found, so the instructions aren't followed (CR
    /// 608.2b).
    IfAmount {
        n: Amount,
        cmp: Cmp,
        than: Amount,
        then: Vec<Effect>,
    },
    /// "Then if you control four or more lands, …": these instructions,
    /// only if the controller controls as many permanents as the condition
    /// counts as it is followed.
    IfControl {
        control: YouControl,
        then: Vec<Effect>,
    },
    /// "Sacrifice it unless you pay {R}", "Counter target spell unless its
    /// controller pays {3}", "sacrifice this creature unless you discard a
    /// card": `who` may pay the cost, and if they don't, these
    /// instructions are followed (CR 118.12a).
    Unless {
        who: Who,
        cost: UnlessCost,
        otherwise: Vec<Effect>,
    },
    /// Decree of Justice's "you may pay {X}. If you do, create X 1/1
    /// white Soldier creature tokens": `who` chooses X as it resolves (CR
    /// 107.3f) and may pay `symbols` {X} of that much and `base` besides;
    /// if they do, these are followed, their X the one paid (CR 118.12).
    MayPayX {
        who: Who,
        symbols: u32,
        base: crate::mana::ManaCost,
        then: Vec<Effect>,
    },
    /// Genesis's "you may pay {2}{G}. If you do, return target creature
    /// card from your graveyard to your hand": `who` may pay `owed` as it
    /// resolves, and these are followed only if they do (CR 118.12).
    MayPayMana {
        who: Who,
        owed: crate::mana::ManaCost,
        then: Vec<Effect>,
    },
    /// "Attach this permanent to target creature you control", "attach up
    /// to one target Equipment you control to target attacking creature":
    /// the Equipment `what` names becomes attached to `to`, unless it
    /// already is or couldn't equip it (CR 701.3a–b, 301.5c).
    Attach {
        what: Obj,
        to: Obj,
    },
    /// "Choose two cards in your hand drawn this turn": the controller
    /// chooses `n` of the cards in their hand drawn this turn, all of them
    /// if they have no more, bound to `into`.
    ChooseDrawn {
        n: u32,
        into: Slot,
    },
    /// "For each of those cards, …" said once for each card of a set of
    /// at most `k + 1`: the `k`-th card bound to `from`, if there is one,
    /// bound to `into` (Insight's `ForEach`, unrolled).
    Nth {
        from: Slot,
        k: usize,
        into: Slot,
    },
    /// "Pay 4 life or put the card on top of your library": `who` may pay
    /// `life` if they have that much (CR 119.4), and if they don't, these
    /// instructions are followed.
    UnlessLife {
        who: Who,
        life: Amount,
        otherwise: Vec<Effect>,
    },
    /// Crossway Troublemakers's "you may pay 2 life. If you do, draw a
    /// card": `who` may pay `life` if they have that much (CR 119.4), and
    /// these instructions are followed only if they do (CR 118.12).
    MayPayLife {
        who: Who,
        life: Amount,
        then: Vec<Effect>,
    },
    /// "Choose a nonland card name": the controller names a card of the
    /// Oracle card reference the filter matches (CR 201.4, 201.4a), for
    /// the instructions after to read.
    ChooseName(CardFilter),
    /// A wish's "reveal a creature or land card you own from outside the
    /// game and put it into your hand": the controller brings a card the
    /// filter matches into the game, into their hand, or none if they own
    /// none (CR 400.11b, 108.3).
    FromOutside(CardFilter),
    /// A spell's "Exile ~" (Living Wish's): it is exiled as it finishes
    /// resolving, not put into its owner's graveyard (CR 608.2m, 608.2n).
    ExileItself,
    /// Spell Queller's "exile target spell with mana value 4 or less": the
    /// spell in that slot moved from the stack to exile (CR 701.13a),
    /// never resolving, the card linked to the permanent whose ability
    /// exiled it (CR 607.2a).
    ExileSpell(usize),
    /// Spell Queller's "the exiled card's owner may cast that card without
    /// paying its mana cost": of the cards exiled with the ability's
    /// source (CR 607.2a), a spell cast as the ability resolves (CR
    /// 608.2g), which the engine refuses by name if there is one.
    OwnerMayCastExiledWith,
    /// "Target creature you control gains protection from the color of
    /// your choice until end of turn": as it resolves, the controller
    /// chooses one of the five colours (CR 105.4, 608.2d), and the set fixed
    /// then (CR 611.2c) gains protection from it (CR 702.16a) until end of
    /// turn (CR 514.2).
    ProtectionFromAColor {
        on: On,
    },
    /// "Target player reveals their hand" (CR 701.20a): every card of it
    /// seen, so a hidden one is named.
    RevealHand(Who),
    /// "Look at target player's hand": its controller looks, so every card
    /// of it is seen, by them alone (CR 701.20e), and a hidden one is
    /// named as a revealed one is.
    LookAtHand(Who),
    /// "Discards all cards with that name": each card of the player's
    /// hand with the name chosen (CR 701.9a).
    DiscardNamed(Who),
}

/// What an "unless" asks of the player it names (CR 118.12a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnlessCost {
    /// "Unless you pay {R}", "unless its controller pays {3}".
    Mana(crate::mana::ManaCost),
    /// "Unless you discard a card": one card of their hand the filter
    /// matches (CR 701.9a).
    Discard(CardFilter),
    /// "Unless you sacrifice any number of creatures with total power 12
    /// or greater": any number of permanents of theirs the filter
    /// matches, their powers adding up to at least `power` (CR 701.21a).
    SacrificePower { filter: Filter, power: u32 },
    /// "Pays {1} for each card in your graveyard", cumulative upkeep's
    /// "pay [cost] for each age counter on it": the cost once for each of
    /// what the amount counts as the instruction resolves (CR 702.24a).
    ManaTimes {
        each: crate::mana::ManaCost,
        times: Amount,
    },
    /// "Unless you return a non-Lair land you control to its owner's
    /// hand": one permanent of theirs the filter matches.
    Return(Returned),
}

impl Effect {
    /// The instructions this one holds, which a resolution may enter.
    pub fn inner(&self) -> Option<&[Effect]> {
        match self {
            Effect::May(_, then)
            | Effect::MayPayX { then, .. }
            | Effect::MayPayMana { then, .. }
            | Effect::MayPayLife { then, .. }
            | Effect::IfCard { then, .. }
            | Effect::IfChosen { then, .. }
            | Effect::IfDeclined { then }
            | Effect::IfTarget { then, .. }
            | Effect::IfTriggering { then, .. }
            | Effect::IfControl { then, .. }
            | Effect::IfAmount { then, .. }
            | Effect::IfWonFlip { then, .. }
            | Effect::Kicked { then, .. }
            | Effect::Gifted { then }
            | Effect::IfThisTurn { then, .. }
            | Effect::IfNthResolution { then, .. }
            | Effect::IfCheck { then, .. }
            | Effect::Unless {
                otherwise: then, ..
            }
            | Effect::UnlessLife {
                otherwise: then, ..
            }
            | Effect::Endure {
                otherwise: then, ..
            } => Some(then),
            _ => None,
        }
    }
}

/// A card an instruction found as it resolves, bound for those after it
/// (`Effect::With` in Insight's [binders]): its place in the resolution's
/// record of what it found, one per binder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot(pub usize);

/// The graveyard cards `Effect::FromGraveyardToBattlefield` puts onto
/// the battlefield.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraveyardCards {
    /// The cards targeted in these target slots.
    Targets(Vec<usize>),
    /// The cards found in this slot, milled there and chosen from among
    /// (CR 701.17c).
    Found(Slot),
}

/// Where the cards an instruction moves were found: only those still
/// there are its own, one moved since being a new object (CR 400.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundIn {
    /// Revealed, looked at or searched for in a library.
    Library,
    /// Chosen from a hand ("choose two cards in your hand drawn this
    /// turn").
    Hand,
    /// Exiled by an instruction before ("put the rest of the exiled
    /// cards into your hand").
    Exile,
    /// Milled by an instruction before ("put a land card from among them
    /// into your hand").
    Graveyard,
}

/// What becomes of the card chosen from a revealed hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandChoice {
    /// Its owner discards it (CR 701.9a).
    Discard,
    /// It is exiled (CR 701.13a), and bound to this slot for what follows.
    Exile(Slot),
    /// Brain Maggot's "Exile that card until this creature leaves the
    /// battlefield": exiled, and returned to its owner's hand as the
    /// ability's source leaves (CR 610.3).
    ExileUntilLeaves,
    /// It stays where it is, bound to this slot for what follows ("If you
    /// do, that player reveals the chosen card, puts it on the bottom of
    /// their library"), and none chosen leaves the slot empty.
    Chosen(Slot),
}

/// How long a card exiled may be played from exile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExiledFor {
    /// "Until the end of your next turn": through the cleanup of a turn of
    /// theirs after the one it was given in (CR 514.2, 611.2a).
    EndOfYourNextTurn,
    /// "For as long as it remains exiled": until it leaves, which makes it
    /// a new object (CR 400.7, 611.2b).
    AsLongAs,
    /// "You may play that card this turn": through the cleanup of the turn
    /// it was given in (CR 514.2).
    ThisTurn,
    /// "For as long as you control ~": while the permanent whose ability
    /// gave it stays on the battlefield under its controller's control,
    /// ending once it doesn't, for good (CR 611.2b, 400.7).
    WhileYouControlSource,
}

/// How long "you may play that card …" lasts, for the durations a
/// permission to play an exiled card is given for.
fn permission_lasts(dur: &i::Duration) -> Option<ExiledFor> {
    match dur {
        i::Duration::ThisTurn => Some(ExiledFor::ThisTurn),
        i::Duration::UntilEndOfYourNextTurn => Some(ExiledFor::EndOfYourNextTurn),
        i::Duration::ForAsLongAs(c)
            if matches!(&**c, i::Condition::YouControl(o)
                if o.quant == Quant::SelfRef && o.filter == i::Filter::default()) =>
        {
            Some(ExiledFor::WhileYouControlSource)
        }
        _ => None,
    }
}

/// Cards a resolution found, as an instruction names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cards {
    /// "that card", "them".
    Bound(Slot),
    /// "all Goblin cards revealed this way": those bound to the slot that
    /// the filter matches.
    Matching { from: Slot, filter: CardFilter },
    /// "the rest": those bound to `from` that aren't bound to `of`.
    Rest { of: Slot, from: Slot },
}

/// A player an instruction names: its controller ("you", CR 109.5) or a
/// target player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    You,
    Target(usize),
    /// "defending player": the player the ability's source is attacking.
    Defending,
    /// "Its controller": of the object, or as it last existed (CR
    /// 608.2h).
    ControllerOf(Obj),
    /// "That player": the one the trigger event names, the caster of the
    /// spell cast.
    EventPlayer,
    /// "Its controller" of the spell in this target slot.
    SpellController(usize),
    /// The opponent chosen for the resolving spell's gift (CR 702.174a,
    /// 702.174e), none if it wasn't promised.
    Gifted,
    /// "Its owner": of the card whose ability it is (CR 108.3).
    OwnerOfSource,
    /// "An opponent", untargeted: the one opponent of the ability's
    /// controller still in the game (CR 102.2, 800.4a). Among several, a
    /// choice the engine doesn't ask, refused by name as it resolves.
    AnOpponent,
}

/// Whose control a card put onto the battlefield enters under: its
/// owner's, or the instruction's controller's ("under your control", and
/// by default, CR 110.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    Owner,
    You,
}

/// Where an instruction after a search puts the card it finds, as far as
/// the search needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    /// Onto the battlefield, so only a card the engine runs may be found.
    Battlefield,
    /// Into a graveyard, Entomb's.
    Graveyard,
    /// Anywhere else: a hand, the top of a library.
    Elsewhere,
}

impl Goes {
    pub fn enters(self) -> bool {
        self == Goes::Battlefield
    }
}

/// An object an instruction names: the ability's own source ("this
/// creature") or a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obj {
    Itself,
    Target(usize),
    /// The object the trigger event names: exalted's "that creature".
    Triggering,
    /// The permanent a card an instruction found became: Fabled Passage's
    /// "untap that land", put onto the battlefield.
    Found(Slot),
    /// The one permanent the activated ability's cost sacrificed, Altar
    /// of Dementia's "the sacrificed creature" (CR 601.2h, 602.2b).
    Sacrificed,
    /// The one permanent the activated ability's cost tapped, station's
    /// "the tapped creature" (CR 601.2h, 602.2b, 702.184a).
    Tapped,
    /// Fire-Rim Form's "When this Aura enters, enchanted creature gains
    /// first strike until end of turn": whatever the ability's source is
    /// attached to as the ability resolves (CR 303.4m, 301.5f), or was
    /// attached to as it last existed on the battlefield once it has left
    /// (CR 608.2h). Only a permanent's ability.
    Attached,
    /// Dwarven Shortsword's "attach this Equipment to it": the one
    /// permanent an instruction made and bound here. Lowered only for an
    /// Attach, which refuses as it resolves where it made several.
    Made(Slot),
    /// Tribute to Hunger's "that creature's toughness", Rhovanion
    /// Rampager's "the sacrificed creature's power": the one permanent an
    /// instruction sacrificed and bound here, as it last existed (CR
    /// 608.2h).
    SacrificedBy(Slot),
}

/// What an instruction acts on: one object, or each permanent a filter
/// matches as it is followed, "each other Human you control", "all
/// creatures", read from the ability's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    One(Obj),
    /// "Tap up to four target creatures": each legal target the slots of
    /// one word "target" hold (CR 115.3, 115.6, 608.2b).
    Targets(Vec<usize>),
    Each(Filter),
    /// "Each artifact and creature with mana value equal to the number of
    /// fuse counters on this artifact": each the filter matches whose mana
    /// value compares so with the amount, counted as the instruction is
    /// followed (CR 608.2h).
    EachWithManaValue {
        filter: Filter,
        cmp: Cmp,
        n: Box<Amount>,
    },
    /// "Those tokens gain haste", "sacrifice them at the beginning of the
    /// next end step": the permanents an instruction made and bound here,
    /// as those objects, so one that left is no longer among them (CR
    /// 400.7, 603.7c).
    Made(Slot),
    /// Relentless Assault's "all creatures that attacked this turn": those
    /// of `each` declared as attackers this turn, which no characteristic
    /// says (CR 508.1a, 508.4).
    EachThatAttacked(Box<On>),
    /// "Each nonland permanent without a fate counter on it": those of
    /// `each` with or without the counters, read from the battlefield
    /// (CR 109.3).
    EachCounted {
        each: Box<On>,
        counters: Vec<HasCounter>,
    },
}

/// How much: a number, or "that much", the amount of the event that
/// triggered the ability (Jackal Pup's "it deals that much damage to
/// you").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Amount {
    N(u32),
    ThatMuch,
    /// Shark Typhoon's "where X is that spell's mana value": of the spell
    /// whose casting triggered the ability, as it was cast.
    CastSpellManaValue,
    /// Aberrant Manawurm's "where X is the amount of mana spent to cast
    /// that spell": of the spell whose casting triggered the ability, the
    /// trigger's amount (CR 601.2h).
    CastSpellManaSpent,
    /// Shark Typhoon's "When you cycle this card, create an X/X …": the X
    /// announced for the {X} in the cycling cost it triggered from (CR
    /// 107.3e).
    CycledX,
    /// Decree of Justice's "you may pay {X}. If you do, create X …": the X
    /// chosen and paid as the instruction resolved (CR 107.3f).
    PaidX,
    /// Morlun, Devourer of Spiders's "When Morlun enters, he deals X
    /// damage": in its own enters trigger, the X of the spell that became
    /// the permanent (CR 107.3m), 0 if no spell did (CR 107.3g).
    SpellX,
    /// Molten Note's "the amount of mana spent to cast this spell", and
    /// converge's "the number of colors of mana spent to cast this spell"
    /// when `colors`: of the resolving spell, as its total cost was paid
    /// (CR 601.2h, 106.1a), converge an ability word (CR 207.2c).
    SpentOnThisSpell {
        colors: bool,
    },
    /// "Its mana value": of the card bound there.
    ManaValueOf(Slot),
    /// "The greatest mana value among cards discarded this way": of the
    /// cards bound there, 0 if there are none.
    GreatestManaValueOf(Slot),
    /// "That card's mana value": of the card in a graveyard targeted in
    /// that slot, as it last existed there (CR 608.2h).
    TargetCardManaValue(usize),
    /// "Equal to its power": of the object, or as it last existed (CR
    /// 608.2h).
    PowerOf(Obj),
    /// "Equal to its toughness", the same way.
    ToughnessOf(Obj),
    /// "If its mana value is 2 or less": of the object, or as it last
    /// existed (CR 608.2h).
    ManaValueOfObj(Obj),
    /// "Gain 3 life for each land card discarded this way": `each` for
    /// each card bound to `slot` that `filter` matches.
    PerFound {
        each: u32,
        slot: Slot,
        filter: CardFilter,
    },
    /// "You gain 1 life for each card exiled this way": `each` for each
    /// card bound to `slot`, whatever it is.
    PerBound {
        each: u32,
        slot: Slot,
    },
    /// "The number of Goblins on the battlefield": the permanents the
    /// filter matches as it is followed, read from the ability's source
    /// (CR 608.2h).
    CountOf(Filter),
    /// "The number of cards named Accumulated Knowledge in all
    /// graveyards": the cards in the graveyards of the players `whose`
    /// names, relative to the ability's controller, that have the name if
    /// one is given and that the filter matches, as it is followed.
    CardsInGraveyards {
        whose: Whose,
        named: Option<String>,
        filter: CardFilter,
    },
    /// "The number of fuse counters on this artifact": on the ability's
    /// source, or as it last existed if it is gone, sacrificed to pay for
    /// the ability (CR 608.2h).
    CountersOnItself(Counter),
    /// Dual-Sun Technique's "If it has a +1/+1 counter on it", of its
    /// target permanent: the counters of the kind on it, or as it last
    /// existed (CR 122.1, 608.2h). An "if" comparing it of a target
    /// illegal now fails to determine it, and isn't followed (CR 608.2b).
    CountersOn(Obj, Counter),
    /// "The number of counters on this creature": every counter on the
    /// ability's source whatever its kind, or as it last existed (CR
    /// 122.1, 608.2h).
    AllCountersOnItself,
    /// "That much" after "you may pay any amount of {E}": the energy
    /// `Effect::PayEnergy` removed as this resolves.
    EnergyPaid,
    /// "Twice the number of …".
    Times(u32, Box<Amount>),
    /// "X plus 2": the amount and that many more.
    Plus(Box<Amount>, u32),
    /// "The number of nonbasic lands that player controls", of damage
    /// dealt to each player: the permanents the filter matches that the
    /// player being dealt damage controls.
    ThatPlayerControls(Filter),
    /// The spell's X, the value announced or set as it was cast, while it
    /// is on the stack (CR 107.3a).
    X,
    /// "Your life total": the resolving spell's or ability's controller's
    /// (CR 109.5), read as the instruction is followed (CR 608.2h), 0 for
    /// one below 0 (CR 107.1b). A comparison is refused (`unfloored`).
    YourLife,
}

/// How many times a modification until end of turn applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Per {
    /// "+2/+0 … for each other attacking Goblin": once per permanent the
    /// filter matches, read from the ability's source and counted as it
    /// resolves (CR 608.2h).
    Each(Filter),
    /// Blazing Shoal's "+X/+0": the spell's X (CR 107.3a). Marshal of the
    /// Lost's "+X/+X …, where X is the number of attacking creatures": the
    /// count, determined once as the effect is applied (CR 608.2h).
    Amount(Amount),
}

/// What damage is dealt to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DamageTo {
    /// A target, a player or a permanent as its slot allows.
    Target(usize),
    You,
    /// "the player or planeswalker it's attacking": whom the ability's
    /// source attacks as it resolves, if it still does.
    Attacked,
    /// "That player": the one the trigger event names.
    EventPlayer,
    /// Choking Sands' "to the land's controller": the player who controls
    /// the object, or did as it last existed (CR 608.2h).
    ControllerOf(Obj),
    /// "To this creature", said of damage another object deals: the
    /// ability's source, if it is still on the battlefield (CR 400.7).
    Itself,
    /// "To each creature": each permanent the filter matches, dealt
    /// damage at once (CR 120.3).
    Each(Filter),
    /// "To each of up to two target creatures and/or planeswalkers": each
    /// legal target the slots of one word "target" hold, dealt damage at
    /// once (CR 115.3, 608.2b, 608.2f).
    Targets(Vec<usize>),
    /// "To each player": every player still in the game, at once, each
    /// the amount counted for them.
    EachPlayer,
    /// "To each opponent": each of its controller's opponents still in
    /// the game (CR 102.2, 806.1), as `EachPlayer` deals each player.
    EachOpponent,
    /// Earthquake's "to each creature without flying and each player":
    /// each permanent the filter matches and each of those players, all
    /// dealt the same amount at once (CR 120.2b, 608.2f).
    EachAnd {
        permanents: Filter,
        players: Players,
    },
}

/// The players an instruction to each of them reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Players {
    /// Every player still in the game.
    Every,
    /// Its controller's opponents still in the game (CR 102.2).
    Opponents,
}

/// What a target slot may be (CR 115.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetSpec {
    /// "target player", "target opponent".
    Player { opponent: bool },
    /// "target creature": a permanent the filter matches, "you control"
    /// read from the controller.
    Permanent(Filter),
    /// "any target": a creature, player, planeswalker or battle (CR 115.4).
    Any,
    /// "any other target": one `Any` holds, but the source of the ability
    /// it is of (CR 115.4).
    AnyOther,
    /// "target player or planeswalker".
    PlayerOrPlaneswalker,
    /// "target nonland permanent with mana value X": a permanent the
    /// filter matches whose mana value compares so with the X announced
    /// for its spell or ability (CR 107.3a, 202.3).
    PermanentManaValueX { filter: Filter, cmp: Cmp },
    /// "target spell with mana value 2": a spell on the stack the filter
    /// matches, by its card's characteristics, other than itself (CR
    /// 115.5).
    Spell(CardFilter),
    /// Misdirection's "target spell with a single target": as `Spell`, of
    /// a spell with one target slot that holds a target.
    SpellWithSingleTarget(CardFilter),
    /// "target activated or triggered ability": an ability on the stack of
    /// the kinds named (CR 113.1c), never a mana ability, which doesn't go
    /// on the stack (CR 605.3b).
    Ability { activated: bool, triggered: bool },
    /// "target card from a graveyard", "target creature card in your
    /// graveyard": a card in the graveyards `whose` names, the filter
    /// matching its own characteristics (CR 115.2: an object in another
    /// zone, as it says).
    GraveyardCard {
        filter: CardFilter,
        whose: Graveyards,
    },
    /// "up to three target cards from their graveyard": a card in the
    /// graveyard of the player targeted in slot `player`. Which player
    /// that is, is chosen with it (CR 601.2c), so the legal ones listed
    /// are the cards of every graveyard, and the answer is checked whole
    /// (`Program::coheres`). Slots made from one word "target" share
    /// `word`, and can't hold the same card (CR 601.2c).
    GraveyardCardOf {
        filter: CardFilter,
        player: usize,
        word: usize,
    },
    /// "up to one target …": the slot's own kind of target, or none (CR
    /// 115.6, 601.2c). `Scope::slot_up_to_one` makes it, never around
    /// another.
    UpToOne(Box<TargetSpec>),
    /// One of several slots made from one word "target", `word` the
    /// first of them, the slot's own kind of target, an object no other
    /// slot of that word holds (CR 601.2c): Pyrokinesis's "any number of
    /// target creatures".
    OfWord { spec: Box<TargetSpec>, word: usize },
}

impl TargetSpec {
    /// Whether the slot holds a card in a graveyard, if any.
    pub fn of_graveyard(&self) -> bool {
        match self {
            TargetSpec::GraveyardCard { .. } | TargetSpec::GraveyardCardOf { .. } => true,
            TargetSpec::UpToOne(t) | TargetSpec::OfWord { spec: t, .. } => t.of_graveyard(),
            _ => false,
        }
    }

    /// The slot of the target player whose graveyard it is of
    /// (`GraveyardCardOf`'s), if it is.
    pub fn theirs(&self) -> Option<usize> {
        match self {
            TargetSpec::GraveyardCardOf { player, .. } => Some(*player),
            TargetSpec::UpToOne(t) | TargetSpec::OfWord { spec: t, .. } => t.theirs(),
            _ => None,
        }
    }

    /// The first slot of the word "target" it shares with other slots
    /// (`GraveyardCardOf`'s), if it does.
    pub fn word(&self) -> Option<usize> {
        match self {
            TargetSpec::GraveyardCardOf { word, .. } | TargetSpec::OfWord { word, .. } => {
                Some(*word)
            }
            TargetSpec::UpToOne(t) => t.word(),
            _ => None,
        }
    }

    /// Whether it is a card in a graveyard, or none.
    pub fn in_graveyard(&self) -> bool {
        match self {
            TargetSpec::GraveyardCard { .. } | TargetSpec::GraveyardCardOf { .. } => true,
            TargetSpec::UpToOne(t) | TargetSpec::OfWord { spec: t, .. } => t.in_graveyard(),
            _ => false,
        }
    }
}

/// How many a word "target" names when it names more than one, and
/// whether up to that many: "up to two target creatures".
fn several(o: &Objects) -> Option<(u32, bool)> {
    match o.quant {
        Quant::Target {
            n: i::Amount::N(k),
            up_to,
        } if k > 1 => Some((k, up_to)),
        _ => None,
    }
}

/// A spell's or ability's instructions and the targets they name, by slot.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Program {
    pub targets: Vec<TargetSpec>,
    pub effects: Vec<Effect>,
}

/// What a triggered ability waits for (CR 603.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerEvent {
    /// "When this creature enters", "Whenever another Human you control
    /// enters": a permanent the filter matches, read from the trigger's
    /// source, enters the battlefield (CR 603.6a).
    Enters(Filter),
    /// Chainsaw's "Whenever one or more creatures die": once for each
    /// event in which permanents the filter matches die, however many
    /// (CR 603.2c, 700.4).
    DiesAtOnce(Filter),
    /// Pirate Peddlers's "Whenever you sacrifice another permanent": a
    /// permanent the filter matches, as it last existed, is sacrificed by
    /// its controller, whom `by` names (CR 701.21a, 603.10a).
    Sacrificed { by: CastBy, what: Filter },
    /// "Whenever this creature attacks": a creature the filter matches is
    /// declared as an attacker (CR 508.3a).
    Attacks(Filter),
    /// "Whenever you attack with one or more Lizards": its controller
    /// declares at least `n` attackers the filter matches, once however
    /// many (CR 508.3a).
    AttacksWith { filter: Filter, n: u32 },
    /// Battalion's "Whenever this creature and at least two other creatures
    /// attack": the source is declared as an attacker beside at least `n`
    /// others the filter matches (CR 508.3a).
    AttacksBeside { filter: Filter, n: u32 },
    /// Training's "Whenever this creature and at least one other creature
    /// with power greater than this creature's power attack" (CR
    /// 702.149a).
    Trains,
    /// Exalted's "Whenever a creature you control attacks alone": the only
    /// creature declared as an attacker is one the filter matches (CR
    /// 506.5, 702.83a).
    AttacksAlone(Filter),
    /// "Whenever a player casts a spell with mana value 3 or less",
    /// prowess's "Whenever you cast a noncreature spell": a player `by`
    /// names, relative to its controller, casts a spell the filter
    /// matches, by its card's characteristics (CR 601.2i, 702.108a).
    /// Heroic's "a spell that targets this creature": with `targeting`,
    /// only a spell one of whose targets, chosen as it was cast (CR
    /// 601.2c), is a permanent that filter matches, read from the
    /// trigger's source, once however many of its slots name one (CR
    /// 603.2c). With `from_graveyard`, Ash Zealot's "a spell from a
    /// graveyard": only one put on the stack from a graveyard as it was
    /// cast (CR 601.2a).
    /// With `nth`, Howling Moon's "their second spell each turn": only the
    /// spell that is its caster's `n`th this turn that `spells` matches.
    /// With `spent`, the event's amount is the mana spent to cast the
    /// spell (CR 601.2h), which its instructions read, and not its mana
    /// value.
    Casts {
        by: CastBy,
        spells: CardFilter,
        targeting: Option<Filter>,
        from_graveyard: bool,
        nth: Option<NthSpell>,
        spent: bool,
    },
    /// "Whenever a source you control deals damage to an opponent": a
    /// spell or permanent its controller controls deals damage to a
    /// player, an opponent if `opponent`, once for each player dealt
    /// damage at once (CR 120.3).
    YourSourceDamages { opponent: bool },
    /// "When you cycle this card": its owner cycles it (CR 702.29a), the
    /// ability triggering from wherever the card has gone.
    CyclesItself,
    /// "Whenever you discard a card": a player `by` names, relative to its
    /// controller, discards a card the filter matches, by the card's own
    /// characteristics, once for each card (CR 701.9a, 603.2c), "that
    /// player" the one who discarded. Cycling discards too (CR 702.29a).
    Discards { by: CastBy, cards: CardFilter },
    /// Ark of Hunger's "Whenever one or more cards leave your graveyard",
    /// Along the Crooked Way's "Whenever a creature card leaves your
    /// graveyard": cards the filter matches, by their own characteristics,
    /// leave the graveyard of the ability's controller. Once for the event
    /// if `at_once` ("one or more"), else once for each card (CR 603.2c),
    /// looking back in time (CR 603.10a).
    LeftGraveyard { cards: CardFilter, at_once: bool },
    /// "Whenever you cycle another card": a player `by` names cycles a
    /// card the filter matches, the discard paying the cost. With
    /// `Discards` in an "or" it is the one event (CR 702.29d).
    Cycles { by: CastBy, cards: CardFilter },
    /// "When you cast this spell": its controller casts it, the ability
    /// triggering from the stack (CR 113.6k, 601.2i).
    CastsItself,
    /// Madness's "When this card is exiled this way": its owner discarded
    /// it and madness exiled it instead (CR 702.35a), the ability
    /// triggering from exile. Only that discard fires it.
    ExiledByMadness,
    /// "Whenever this land becomes tapped": a permanent the filter
    /// matches becomes tapped, for mana, a cost or anything else.
    BecomesTapped(Filter),
    /// "Whenever you tap this land for mana": a mana ability of a
    /// permanent the filter matches, with {T} in its cost, is activated
    /// and makes mana (CR 106.12, 106.12a). Its controller is the one who
    /// taps it, the only player who may activate it (CR 602.2).
    TappedForMana(Filter),
    /// "Whenever an opponent draws a card": a player `by` names, relative
    /// to its controller, draws a card, once for each (CR 121.2), "that
    /// player" the one who drew. With `nth`, "whenever you draw your
    /// second card each turn": only the draw that is that player's `nth`
    /// this turn (CR 121.1, 500.1).
    Draws { by: CastBy, nth: Option<u32> },
    /// "Whenever you scry or surveil" (Matoya, Archon Elder), an "or" of
    /// one each: a player `by` names, relative to its controller, scries
    /// or surveils some number above zero (CR 701.22b, 701.25c).
    Looks { by: CastBy, how: Looked },
    /// "Whenever you activate an exhaust ability" (Rangers' Refueler),
    /// "a loyalty ability" (Ajani Unrelenting): a player `by` names,
    /// relative to its controller, activates an ability of that kind,
    /// triggering once it is activated (CR 602.2b, 601.2i).
    Activates { by: CastBy, kind: ActivatedKind },
    /// "Whenever an opponent loses life": a player `by` names, relative to
    /// its controller, loses life, the amount the event's, "that much"
    /// (CR 119.3, 120.3a); once for combat damage dealt at once, its total
    /// (CR 510.2).
    LosesLife(CastBy),
    /// "Whenever you gain life": a player `by` names, relative to its
    /// controller, gains life, the amount the event's, "that much"; once
    /// for each source that causes a gain (CR 119.9), none for a gain of
    /// 0.
    GainsLife(CastBy),
    /// "Whenever this creature is dealt damage": a permanent the filter
    /// matches is dealt damage, the amount the event's (CR 120.3).
    DealtDamage(Filter),
    /// "Whenever a source deals damage to this creature": a permanent the
    /// filter matches is dealt damage by a source, once for each source
    /// that deals it damage at once (CR 603.2c, 510.2), the amount that
    /// source's, "that source's controller" the event's player.
    DamagedBySource(Filter),
    /// "Whenever this creature deals damage to a player", "… deals combat
    /// damage to a player": a permanent the filter matches deals damage to
    /// a player, once for each player dealt damage at once (CR 120.3,
    /// 510.2), only combat damage if `combat`, only to an opponent of its
    /// controller if `opponent` ("… to an opponent"). That player is the
    /// event's.
    DealsDamageToPlayer {
        what: Filter,
        combat: bool,
        opponent: bool,
    },
    /// "Whenever one or more creatures you control deal combat damage to a
    /// player": a permanent the filter matches among those that dealt
    /// combat damage to a player in one combat damage step, once for the
    /// step however many did (CR 510.2, 603.2c). The event names no
    /// player, so "that player" is refused.
    OneOrMoreDealCombatDamageToPlayer(Filter),
    /// "Whenever this creature deals damage": a permanent the filter
    /// matches deals damage to anything, the amount all it dealt at once
    /// (CR 120.3, 510.2); with `combat`, "deals combat damage", only
    /// combat damage (CR 120.2a).
    DealsDamage { filter: Filter, combat: bool },
    /// "When this creature is turned face up": a permanent the filter
    /// matches is turned face up (CR 702.37e).
    TurnedFaceUp(Filter),
    /// "When this creature becomes the target of a spell or ability": a
    /// permanent the filter matches becomes a target of a spell or
    /// ability anyone controls, once however many of its slots name it
    /// (CR 603.2c); `spell`, of a spell only (Bonecrusher Giant), whose
    /// controller the event names; `by_opponent`, "of a spell or ability
    /// an opponent controls" (Old Fat Spider), one whose controller isn't
    /// the trigger's (CR 102.2–102.3).
    BecomesTarget {
        filter: Filter,
        spell: bool,
        by_opponent: bool,
    },
    /// "When this creature transforms into ~": a permanent the filter
    /// matches transforms, the ability on the face it transformed into
    /// (CR 701.27f).
    TransformsInto(Filter),
    /// "At the beginning of your upkeep": a step begins in a turn whose
    /// active player `whose` names, relative to the ability's controller
    /// (CR 503.1a, 504.2, 513.1a).
    Begins { step: TurnStep, whose: Whose },
    /// "When this creature dies", "Whenever another artifact you control
    /// is put into a graveyard from the battlefield": a permanent the
    /// filter matches, as it last existed, is put into a graveyard from the
    /// battlefield (CR 700.4, 603.6c, 603.10a).
    Dies(Filter),
    /// "When this creature leaves the battlefield": the ability's source
    /// leaves the battlefield for any zone, the ability looking back at it
    /// as it last existed (CR 603.6c, 603.10a). Another permanent's
    /// leaving isn't lowered.
    LeavesItself,
    /// "Whenever this creature blocks": a creature the filter matches is
    /// declared as a blocker, once however many it blocks (CR 509.3a).
    Blocks(Filter),
    /// "Whenever this creature becomes blocked": an attacking creature the
    /// filter matches becomes blocked as blockers are declared, once
    /// however many block it (CR 509.1h, 509.3c).
    BecomesBlocked(Filter),
    /// "Whenever a legendary creature you control attacks and isn't
    /// blocked": an attacking creature the filter matches has no creature
    /// declared as its blocker once every defending player has declared
    /// them, whether it was declared as an attacker or entered attacking
    /// (CR 509.1h, 509.3g).
    AttacksUnblocked(Filter),
    /// "When this card is put into a graveyard from anywhere": its card is
    /// put into a graveyard from any zone, the battlefield too, the
    /// ability triggering from the graveyard it went to, never looking
    /// back (CR 113.6k, 603.6c). Gaea's Blessing's "put into your
    /// graveyard from your library" is from its owner's library only: a
    /// card there has no controller, so "your" is its owner's (CR 109.5),
    /// and it goes to no graveyard but its owner's (CR 400.3).
    PutIntoGraveyardItself(GoneFrom),
    /// "You may exert this creature as it attacks. When you do, …": a
    /// permanent the filter matches is exerted as it attacks (CR 701.43d),
    /// the "when you do" a triggered ability linked to that choice (CR
    /// 607.2h).
    Exerted(Filter),
    /// "When this creature enters or dies": any of these, once for an
    /// event that is more than one of them (CR 603.2c).
    Or(Vec<TriggerEvent>),
    /// A chapter ability, "{rN1}, {rN2}—[Effect]": one or more lore
    /// counters are put onto its source, the number on it less than a
    /// chapter's N before and at least N after (CR 715.2b), once for each
    /// N it crossed, being one ability per chapter symbol (CR 715.2c).
    Chapters(Vec<u32>),
    /// "Whenever one or more +1/+1 counters are put on this creature",
    /// Knight of Wundagore's "Whenever you put a +1/+1 counter on another
    /// creature": counters of `counter`'s kind, of any kind if none, are
    /// put on a permanent the filter matches, on the battlefield or as it
    /// enters (CR 122.6), by a player `by` names relative to its
    /// controller, the object's controller putting those it enters with
    /// (CR 122.6a). Once for the event however many if `at_once` ("one or
    /// more"), else once for each counter (CR 603.2c).
    CountersPut {
        by: CastBy,
        counter: Option<Counter>,
        on: Filter,
        at_once: bool,
    },
}

/// Where a card's own trigger on going to a graveyard looks for it to
/// come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoneFrom {
    Anywhere,
    Library,
}

impl TriggerEvent {
    /// The events it triggers on, each of an "or".
    pub fn parts(&self) -> Vec<&TriggerEvent> {
        match self {
            TriggerEvent::Or(v) => v.iter().flat_map(|e| e.parts()).collect(),
            e => vec![e],
        }
    }
}

/// The steps a triggered ability can wait for the beginning of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnStep {
    Upkeep,
    Draw,
    BeginningOfCombat,
    /// "At the beginning of your first main phase", or "precombat main
    /// phase": the turn's first main phase, its only precombat one (CR
    /// 505.1a).
    FirstMain,
    /// "At the beginning of your second main phase": the turn's second
    /// main phase, counted (CR 505.1b).
    SecondMain,
    /// "At the beginning of your postcombat main phase": each main phase
    /// after the first (CR 505.1a).
    PostcombatMain,
    End,
}

/// Whose turn a step is in, for "at the beginning of your upkeep", and
/// whose graveyards are counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Yours,
    Each,
    Opponents,
}

/// Who an "each … discards" instruction has discard: every player, or
/// the instruction's controller's opponents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Discarding {
    Each,
    Opponents,
}

/// The graveyards a target card may be in: those `Whose` names, relative
/// to the controller, or the defending player's, "exile target card from
/// defending player's graveyard", the player the ability's source is
/// attacking, or was before it left combat (CR 508.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Graveyards {
    Of(Whose),
    Defending,
}

/// A triggered ability, lowered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Triggered {
    pub event: TriggerEvent,
    pub program: Program,
    /// An "intervening if" clause (CR 603.4): checked as the event
    /// happens, the ability triggering only if it holds, and again as it
    /// resolves, doing nothing if it doesn't.
    pub condition: Option<Intervening>,
    /// "Whenever you cast a spell during an opponent's turn": whose turn the
    /// event must happen in. Part of the trigger event (CR 603.2), checked
    /// as it happens and never again, unlike an intervening "if" (CR 603.4).
    pub during: Option<During>,
    /// A modal one's "choose one —" (CR 700.2b): each mode by its index
    /// among the bullets, its instructions lowered apart with targets of
    /// their own. `program` is then empty: the mode chosen as it goes on
    /// the stack is what it follows (CR 603.3c).
    pub modes: Option<Vec<(u8, Program)>>,
}

/// What a trigger event says holds as it happens (CR 603.2): whose turn
/// it is, its source's designation, or what its controller controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum During {
    /// "Whenever this creature attacks while saddled": its source is
    /// saddled (CR 702.171b).
    Saddled,
    /// Ravening Warg's "Whenever this creature attacks while you control a
    /// creature with power 4 or greater": as many permanents its source's
    /// controller controls as the event happens, not as it resolves.
    Control(YouControl),
    /// "during your turn".
    YourTurn,
    /// "during an opponent's turn", "while it's not your turn": the active
    /// player isn't you (CR 102.1). The engine plays no game between teams,
    /// so every other player is an opponent (CR 102.2, and 102.3 once there
    /// are teams, which would make the two different).
    NotYourTurn,
}

impl Triggered {
    /// Whether it functions only in its card's owner's graveyard, its
    /// effect moving the card out of there (CR 113.6m: Squee's "you may
    /// return this card from your graveyard to your hand"), or its event
    /// the card's going there (CR 113.6k: Kozilek, Butcher of Truth), and
    /// never on the battlefield.
    pub fn from_graveyard(&self) -> bool {
        self.condition == Some(Intervening::InGraveyard)
            || self
                .programs()
                .any(|p| moves_itself_from_graveyard(&p.effects))
            || self
                .event
                .parts()
                .iter()
                .any(|e| matches!(e, TriggerEvent::PutIntoGraveyardItself(_)))
    }

    /// Whether it functions only while its card is in exile: its
    /// intervening "if" says the card is exiled, which states the zone it
    /// functions in (CR 113.6b, 603.4: Senu, Keen-Eyed Protector's "if
    /// this card is exiled").
    pub fn from_exile(&self) -> bool {
        self.condition == Some(Intervening::Exiled)
    }

    /// Every instruction list it could follow: its one, or each mode the
    /// engine runs.
    pub fn programs(&self) -> impl Iterator<Item = &Program> {
        std::iter::once(&self.program).chain(self.modes.iter().flatten().map(|(_, p)| p))
    }

    /// The instructions of mode `k` of a modal one; `None` if it isn't
    /// modal or has no such mode.
    pub fn mode(&self, k: u8) -> Option<&Program> {
        self.modes
            .as_ref()?
            .iter()
            .find(|(m, _)| *m == k)
            .map(|(_, p)| p)
    }
}

/// Whether instructions move their own card out of its owner's graveyard,
/// so the ability functions only there (CR 113.6m).
fn moves_itself_from_graveyard(effects: &[Effect]) -> bool {
    effects.iter().any(|e| match e {
        Effect::SelfFromGraveyardToHand | Effect::SelfFromGraveyardToBattlefield { .. } => true,
        Effect::May(_, then)
        | Effect::MayPayMana { then, .. }
        | Effect::MayPayLife { then, .. } => moves_itself_from_graveyard(then),
        _ => false,
    })
}

/// An intervening "if" (CR 603.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intervening {
    /// "If you control at least five other Mountains": as many permanents
    /// its controller controls as the condition counts, read from the
    /// ability's source, and "other" than the object its event names when
    /// `excluding` (Valakut's "a Mountain … enters, if you control five
    /// other Mountains").
    Control {
        control: YouControl,
        excluding: bool,
        /// Field of the Dead's "if you control seven or more lands with
        /// different names": the count is of the names among them, each
        /// with one, none shared (CR 201.2b).
        different_names: bool,
    },
    /// Echo's "if this permanent came under your control since the
    /// beginning of your last upkeep" (CR 702.30a).
    ArrivedSinceLastUpkeep,
    /// Increment's "if this permanent is a creature and the amount of mana
    /// spent to cast that spell is greater than this creature's power or
    /// this creature's toughness" (CR 702.191a): the mana spent the
    /// event's amount, as `ManaSpent`'s is.
    Increment,
    /// Cumulative upkeep's "if this permanent is on the battlefield" (CR
    /// 702.24a).
    OnBattlefield,
    /// "If this creature is tapped": its source is a permanent, tapped
    /// (CR 110.5).
    Tapped,
    /// Evoke's "if its evoke cost was paid": the permanent was the spell
    /// cast for it (CR 702.74a).
    Evoked,
    /// "If it was kicked", of its own entering: the permanent was a spell
    /// that was kicked (CR 702.33d), which a permanent's ability can read
    /// of the spell it was (CR 400.7d).
    Kicked,
    /// "If this card is exiled": the ability's own card is in exile, the
    /// zone the ability functions in (CR 113.6b).
    Exiled,
    /// Genesis's "if this creature is in your graveyard": the ability's own
    /// card is in its owner's graveyard, the zone the ability functions in
    /// (CR 113.6b), its controller that owner (CR 108.4a, 603.3a).
    InGraveyard,
    /// "If this permanent is an enchantment": its source has the card type,
    /// as it is now or as it last existed if it has left (CR 603.4,
    /// 608.2h).
    IsType(CardType),
    /// "If you gained 2 or more life this turn" (CR 603.4): the life the
    /// ability's controller has gained this turn (CR 109.5, 119.3),
    /// compared with the number. Not of a trigger that works from a
    /// graveyard, which `Game::begin_step` never looks for with it.
    LifeGained(Cmp, u32),
    /// "If an opponent lost life this turn" (CR 603.4, 119.3): some player
    /// other than the ability's controller has.
    OpponentLostLife,
    /// Edgar, Moonlit Sovereign's "if you didn't cast a spell this turn":
    /// the condition doesn't hold. Only of one read as it triggers and as
    /// it resolves alike, of the game then (`intervening`'s `Not`).
    Not(Box<Intervening>),
    /// "If it's their turn", as Adrenaline Jockey's "if it's not their
    /// turn" negates: the player the event names, a spell's caster, is the
    /// active player (CR 102.1).
    TheirTurn,
    /// Morbid's "if a creature died this turn", disappear's "if a permanent
    /// left the battlefield under your control this turn" (CR 603.4): of
    /// the ability's controller (CR 109.5).
    ThisTurn(ThisTurn),
    /// Threshold's "if there are seven or more cards in your graveyard"
    /// (an ability word, CR 207.2c): the cards the filter matches in the
    /// graveyard of the ability's controller (CR 109.5), a hidden card a
    /// card all the same when the filter asks nothing of it.
    CardsInYourGraveyard { count: Count, filter: CardFilter },
    /// Lavaborn Muse's "if that player has two or fewer cards in hand":
    /// the cards in the hand of the player the event names, the one whose
    /// step began (CR 603.4, 102.1). Only of a step's beginning.
    HandOf(Count),
    /// "Whenever you cast a noncreature spell, if at least four mana was
    /// spent to cast it": the mana spent on the spell cast, the event's
    /// amount (CR 601.2h, 603.4). Only of a `TriggerEvent::Casts` whose
    /// `spent` is set.
    ManaSpent(Count),
    /// The Elementals' "if {W}{W} was spent to cast it", of its own
    /// entering: at least this much of each type was spent on the spell
    /// the permanent was (CR 601.2h, 603.4), and none on one that was no
    /// spell.
    SpentToCast(crate::mana::ManaPool),
    /// "If you cast it": the permanent was a spell the ability's
    /// controller cast (CR 601.2, 603.4), as it is or last existed (CR
    /// 608.2h). Of its own entering, or of the creature whose entering
    /// triggered it.
    YouCast(CastOf),
    /// Undying's "if it had no +1/+1 counters on it": its source, which
    /// has died, had none of that counter as it last existed on the
    /// battlefield (CR 702.93a, 603.10a).
    HadNo(Counter),
}

/// Which permanent "if you cast it" asks of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastOf {
    /// Crystalline Entity's "When this creature enters, if you cast it".
    Itself,
    /// The Sibsig Ceremony's "Whenever a creature you control enters, if
    /// you cast it": the one that entered.
    Triggering,
}

/// A spell's instructions, its paragraphs in order (CR 608.2c), with the
/// `Let` that binds its targets, if any.
pub fn spell(bind: &[Objects], effects: &[i::Effect]) -> Result<Program, String> {
    let mut scope = Scope::new(bind);
    scope.cost_x = true;
    scope.spell = true;
    let lowered = scope.effects(effects)?;
    scope.program.effects = lowered;
    Ok(scope.program)
}

/// Whether instructions refer to another line's binder anywhere in them
/// (Insight's `LinkedBound`).
pub fn links_back(effects: &[i::Effect]) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool);
    impl Visitor for Finds {
        fn enter(&mut self, o: &mut Objects) -> bool {
            self.0 |= matches!(o.quant, Quant::LinkedBound { .. });
            true
        }
    }
    let mut finds = Finds(false);
    for e in effects {
        e.clone().walk(&mut finds);
    }
    finds.0
}

/// Infusion's "If you gained life this turn, that creature's controller
/// loses 3 life", a paragraph of its own after "Destroy target
/// creature.": a spell's paragraphs, followed in order (CR 608.2c), where
/// the later one, `then`, names the earlier one's targets. Lowered as one,
/// with each of the later one's `LinkedBound`s of line `line` rewritten to
/// the earlier one's `Let` binder it names. Only a later paragraph that
/// binds nothing of its own, so that each rewritten index counts the
/// `Let`'s binders alone, and only of a binder that is the `Let`'s.
pub fn spell_with_linked(
    bind: &[Objects],
    first: &[i::Effect],
    line: usize,
    then: &[i::Effect],
) -> Result<Program, String> {
    use vivisurgeons_insight::binders::{bindings, SiteKind};
    use vivisurgeons_insight::walk::{Visitor, Walk};
    let own = bindings(&i::Ability::Spell(then.to_vec()));
    if !own.binders.is_empty() {
        return Err("a later paragraph naming an earlier one's binder, binding its own".into());
    }
    let earlier = bindings(&i::Ability::Let {
        bind: bind.to_vec(),
        ability: Box::new(i::Ability::Spell(first.to_vec())),
    });
    struct Relink<'a> {
        line: usize,
        bind: &'a [Objects],
        earlier: &'a [vivisurgeons_insight::binders::BinderInfo],
        refused: Option<String>,
    }
    impl Visitor for Relink<'_> {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if let Quant::LinkedBound { line, binder } = o.quant {
                let b = usize::from(binder);
                let lets = self.earlier.get(b).is_some_and(|info| {
                    info.site == SiteKind::Let && self.bind.get(b) == Some(&info.what)
                });
                if usize::from(line) != self.line || !lets {
                    self.refused =
                        Some("a reference to a binder of other than the paragraph before".into());
                } else {
                    // `Bound(0)` is the innermost, the `Let`'s last.
                    o.quant = Quant::Bound((self.bind.len() - 1 - b) as u8);
                }
            }
            true
        }
    }
    let mut relink = Relink {
        line,
        bind,
        earlier: &earlier.binders,
        refused: None,
    };
    let mut joined = first.to_vec();
    for e in then {
        let mut e = e.clone();
        e.walk(&mut relink);
        joined.push(e);
    }
    if let Some(node) = relink.refused {
        return Err(node);
    }
    spell(bind, &joined)
}

/// A modal spell's choices (CR 700.2): each set of modes its "Choose one
/// —", "Choose two —", "Choose one or both —" or "Choose one or more —"
/// lets its caster choose, by their indexes in its
/// text, and their instructions, lowered apart with targets of their own
/// (CR 700.2c), or the node they can't be lowered at, so a spell can be
/// cast with the modes the engine runs. Several modes are their
/// instructions in the order written (CR 608.2c), and none is chosen twice
/// (CR 700.2d). `None` if the spell isn't modal.
#[allow(clippy::type_complexity)]
pub fn modes(
    bind: &[Objects],
    effects: &[i::Effect],
) -> Option<Result<Vec<(Vec<u8>, Result<Program, String>)>, String>> {
    // Archdruid's Charm's "Search your library for a creature or land
    // card": Insight binds what a mode finds in a `With` around the whole
    // `Modal`, the effect it is said in. A `With` does nothing itself, so
    // it is that `With` around each mode that refers to it; in the others
    // its binder is in scope bound to nothing, which no instruction reads.
    let (found, modal) = match effects {
        [i::Effect::With { bind: found, then }] => (Some(found), then.as_slice()),
        _ => (None, effects),
    };
    let [i::Effect::Modal { choose, modes }] = modal else {
        return None;
    };
    // How many modes a choice may hold.
    let sizes = match choose {
        i::Choose::One => 1..=1,
        // Kolaghan's Command's "Choose two —".
        i::Choose::N(n) if found.is_none() && (2..=modes.len()).contains(&(*n as usize)) => {
            *n as usize..=*n as usize
        }
        // Decoy Ploy's "Choose one or both —": either mode alone, or the
        // two, each once (CR 700.2d).
        i::Choose::OneOrBoth if found.is_none() && modes.len() == 2 => 1..=2,
        // "Choose one or more —": any of the modes but none, each once.
        i::Choose::OneOrMore if found.is_none() => 1..=modes.len(),
        // "Choose one. If this spell was cast using teamwork, choose both
        // instead.": one mode, or both, which `upgraded_by` says only that
        // optional cost allows and requires.
        i::Choose::Upgrade { .. }
            if found.is_none() && upgraded_by(choose, modes.len()).is_some() =>
        {
            1..=2
        }
        _ => return Some(Err(format!("a modal spell choosing {}", short(choose)))),
    };
    // The engine holds a choice of modes as 16 bits (`game::Modes`).
    if modes.len() > 16 {
        return Some(Err("a modal spell of more than 16 modes".to_string()));
    }
    let Some(found) = found else {
        let apart: Vec<Result<Program, String>> = modes.iter().map(|m| spell(bind, m)).collect();
        return Some(Ok(sizes
            .flat_map(|n| combinations(modes.len(), n))
            .map(|chosen| {
                let lowered = joined(bind, modes, &apart, &chosen);
                (chosen, lowered)
            })
            .collect()));
    };
    let with_found = |m: &Vec<i::Effect>| -> Result<Program, String> {
        let wrapped = vec![i::Effect::With {
            bind: found.clone(),
            then: m.clone(),
        }];
        let tree = i::Ability::Let {
            bind: bind.to_vec(),
            ability: Box::new(i::Ability::Spell(wrapped.clone())),
        };
        let ours = bind.len()..bind.len() + found.len();
        let reads = vivisurgeons_insight::binders::bindings(&tree)
            .refs
            .values()
            .flatten()
            .any(|b| b.is_some_and(|b| ours.contains(&b)));
        if reads {
            return spell(bind, &wrapped);
        }
        let mut scope = Scope::new(bind);
        scope.cost_x = true;
        scope.spell = true;
        scope.withs.extend(std::iter::repeat_n(None, found.len()));
        let lowered = scope.effects(m)?;
        scope.program.effects = lowered;
        Ok(scope.program)
    };
    Some(Ok(modes
        .iter()
        .enumerate()
        .map(|(k, m)| (vec![k as u8], with_found(m)))
        .collect()))
}

/// Every mode of a modal spell chosen at once, as an entwined one is (CR
/// 702.42a), its modes' instructions in the order written (CR 702.42b),
/// lowered as `modes` lowers any choice of them. `None` if the spell
/// isn't modal; the node it can't be lowered at otherwise.
#[allow(clippy::type_complexity)]
pub fn all_modes(
    bind: &[Objects],
    effects: &[i::Effect],
) -> Option<Result<(Vec<u8>, Result<Program, String>), String>> {
    let (found, modal) = match effects {
        [i::Effect::With { then, .. }] => (true, then.as_slice()),
        _ => (false, effects),
    };
    let [i::Effect::Modal { modes, .. }] = modal else {
        return None;
    };
    if found {
        return Some(Err("every mode of a spell binding what a mode finds".into()));
    }
    if modes.len() > 16 {
        return Some(Err("a modal spell of more than 16 modes".to_string()));
    }
    let apart: Vec<Result<Program, String>> = modes.iter().map(|m| spell(bind, m)).collect();
    let all: Vec<u8> = (0..modes.len() as u8).collect();
    let lowered = joined(bind, modes, &apart, &all);
    Some(Ok((all, lowered)))
}

/// The modes `chosen` of a modal spell lowered as one spell, their
/// instructions in the order written (CR 608.2c). Each mode is lowered
/// apart first, refused as it is alone; and since one scope numbers the
/// pair's target slots, each mode must keep targets of its own (CR
/// 700.2d's "different targets may be chosen"): two modes that each say
/// "target player" sharing one slot are refused by name.
fn joined(
    bind: &[Objects],
    modes: &[Vec<i::Effect>],
    apart: &[Result<Program, String>],
    chosen: &[u8],
) -> Result<Program, String> {
    let mut targets = Vec::new();
    for k in chosen {
        targets.extend(apart[*k as usize].clone()?.targets);
    }
    let effects: Vec<i::Effect> = chosen
        .iter()
        .flat_map(|k| modes[*k as usize].iter().cloned())
        .collect();
    let program = spell(bind, &effects)?;
    if program.targets != targets {
        return Err("a modal spell's modes sharing a target".to_string());
    }
    Ok(program)
}

/// Every set of `k` of the indexes below `n`, each in increasing order,
/// the sets in lexicographic order.
fn combinations(n: usize, k: usize) -> Vec<Vec<u8>> {
    fn from(start: usize, n: usize, k: usize, chosen: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        if chosen.len() == k {
            out.push(chosen.clone());
            return;
        }
        for next in start..n {
            chosen.push(next as u8);
            from(next + 1, n, k, chosen, out);
            chosen.pop();
        }
    }
    let mut out = Vec::new();
    from(0, n, k, &mut Vec::new(), &mut out);
    out
}

/// A triggered ability (CR 603), with the `Let` that binds its targets and
/// its event's objects.
pub fn triggered(
    bind: &[Objects],
    trigger: &i::Trigger,
    effect: &[i::Effect],
    limits: &[i::Limit],
) -> Result<Triggered, String> {
    if let Some(l) = limits.first() {
        return Err(format!("a triggered ability limited by {}", short(l)));
    }
    // Dread Presence's "Whenever a Swamp you control enters, choose one
    // —": each mode lowered as the trigger's whole instructions would be,
    // in the scope its event gives them; the event, from no instructions
    // at all. Only "choose one": the engine holds a trigger's mode as one
    // index. A mode it can't lower refuses the whole ability, since what
    // that mode does (return its card from a graveyard, say) can decide
    // where the ability works (`Triggered::from_graveyard`).
    if let [i::Effect::Modal { choose, modes }] = effect {
        if !matches!(choose, i::Choose::One) {
            return Err(format!(
                "a modal triggered ability choosing {}",
                short(choose)
            ));
        }
        if modes.len() > 16 {
            return Err("a modal triggered ability of more than 16 modes".into());
        }
        let mut base = triggered(bind, trigger, &[], limits)?;
        base.modes = Some(
            modes
                .iter()
                .enumerate()
                .map(|(k, m)| {
                    let k = u8::try_from(k).expect("at most 16 modes");
                    let mode = triggered(bind, trigger, m, limits)?;
                    // The event's amount is the one the base records.
                    if mode.event != base.event {
                        return Err("a mode reading the mana spent on the spell cast".into());
                    }
                    Ok((k, mode.program))
                })
                .collect::<Result<_, String>>()?,
        );
        return Ok(base);
    }
    let past =
        matches!(trigger, i::Trigger::InterveningIf(_, c) if matches!(**c, i::Condition::Past(_)));
    let (trigger, condition, intervening_if) = match trigger {
        i::Trigger::InterveningIf(t, cond) => (&**t, Some(intervening(cond, bind)?), Some(&**cond)),
        t => (t, None, None),
    };
    // "Whenever a Mountain you control enters": the object a `Let` binds.
    let bound = |o: &Objects| -> Objects {
        match o.quant {
            Quant::Introduced(k) | Quant::Bound(k) if o.filter == i::Filter::default() => bind
                .len()
                .checked_sub(1 + k as usize)
                .map_or_else(|| o.clone(), |b| bind[b].clone()),
            _ => o.clone(),
        }
    };
    // "Whenever you cast a spell during an opponent's turn".
    let (trigger, during) = match trigger {
        i::Trigger::When(e) => match &**e {
            i::Event::While { event, cond } => {
                let during = match &**cond {
                    i::Condition::ItsYourTurn => During::YourTurn,
                    i::Condition::OpponentsTurn | i::Condition::NotYourTurn => During::NotYourTurn,
                    i::Condition::Is { what, filter }
                        if itself(what)
                            && filter.kind.is_none()
                            && filter.posts.is_empty()
                            && filter.or.is_none()
                            && filter.alts == [vec![Adj::State(i::State::Saddled)]] =>
                    {
                        During::Saddled
                    }
                    i::Condition::YouControl(o) => During::Control(you_control_now(o)?),
                    c => return Err(format!("Trigger::When(Event::While({}))", short(c))),
                };
                (i::Trigger::When(event.clone()), Some(during))
            }
            _ => (trigger.clone(), None),
        },
        t => (t.clone(), None),
    };
    let trigger = &trigger;
    // "Each player's upkeep" names its player, "each upkeep" none
    // ([each-step-names-no-player]); both begin on every turn.
    let mut step_names_player = false;
    let event = match trigger {
        i::Trigger::When(e) => when(e, &bound)?,
        i::Trigger::At(step) => {
            let (step, whose) = match step {
                i::Step::Upkeep(w) => (TurnStep::Upkeep, w),
                i::Step::DrawStep(w) => (TurnStep::Draw, w),
                i::Step::Combat(w) => (TurnStep::BeginningOfCombat, w),
                i::Step::PrecombatMain(w) => (TurnStep::FirstMain, w),
                i::Step::SecondMain(w) => (TurnStep::SecondMain, w),
                i::Step::PostcombatMain(w) => (TurnStep::PostcombatMain, w),
                i::Step::EndStep(w) => (TurnStep::End, w),
                _ => return Err(trigger_node(trigger)),
            };
            step_names_player = matches!(whose, i::Whose::Each | i::Whose::EachOpponent);
            let whose = match whose {
                i::Whose::Yours => Whose::Yours,
                i::Whose::Each | i::Whose::EachTurns => Whose::Each,
                i::Whose::EachOpponent => Whose::Opponents,
                _ => return Err(trigger_node(trigger)),
            };
            TriggerEvent::Begins { step, whose }
        }
        _ => return Err(trigger_node(trigger)),
    };
    // CR 605.1b, 605.4a: "Whenever you tap a land for mana, add {G}" is a
    // mana ability, which resolves with the one that triggered it and
    // never goes on the stack. Only "is tapped for mana" is lowered so
    // (`mana_trigger`).
    if event
        .parts()
        .iter()
        .any(|e| matches!(e, TriggerEvent::TappedForMana(_)))
        && adds_mana(effect)
    {
        return Err("a triggered mana ability on tapping for mana".into());
    }
    // A creature's own death and a card's own cycling trigger off the
    // battlefield, where nothing reads whose turn it is yet.
    if during.is_some()
        && event.parts().iter().any(|e| {
            matches!(
                e,
                TriggerEvent::Dies(_)
                    | TriggerEvent::DiesAtOnce(_)
                    | TriggerEvent::LeavesItself
                    | TriggerEvent::CyclesItself
                    | TriggerEvent::CastsItself
                    | TriggerEvent::PutIntoGraveyardItself(_)
                    // A source sacrificed beside what it waits for looks
                    // back from off the battlefield too (CR 603.10a).
                    | TriggerEvent::Sacrificed { .. }
            )
        })
    {
        return Err("Trigger::When(Event::While) of a trigger off the battlefield".into());
    }
    // A spell's own cast trigger is looked for apart from the
    // battlefield's, where its intervening "if" isn't read.
    if condition.is_some()
        && event
            .parts()
            .iter()
            .any(|e| matches!(e, TriggerEvent::CastsItself))
    {
        return Err("an intervening if of a trigger on casting this spell".into());
    }
    // A card's own trigger on going to a graveyard works only from the
    // graveyard (`Triggered::from_graveyard`), where the battlefield's
    // events beside it in an "or" would never be looked for.
    if event.parts().len() > 1
        && event
            .parts()
            .iter()
            .any(|e| matches!(e, TriggerEvent::PutIntoGraveyardItself(_)))
    {
        return Err("a trigger on going to a graveyard or another event".into());
    }
    // CR 603.6c: what its own leaving does to its card checks for it only
    // in the zone it went to, which the engine doesn't follow it into: an
    // instruction naming the card, or the permanent it was, is refused.
    if event
        .parts()
        .iter()
        .any(|e| matches!(e, TriggerEvent::LeavesItself))
        && names_itself(effect)
    {
        return Err("a trigger on leaving the battlefield naming itself".into());
    }
    // Its own leaving is looked for apart from the battlefield's, as it
    // last existed, where its intervening "if" isn't read.
    if condition.is_some()
        && event
            .parts()
            .iter()
            .any(|e| matches!(e, TriggerEvent::LeavesItself))
    {
        return Err("an intervening if of a trigger on leaving the battlefield".into());
    }
    // So is a card's own trigger on going to a graveyard looked for apart.
    if condition.is_some()
        && event
            .parts()
            .iter()
            .any(|e| matches!(e, TriggerEvent::PutIntoGraveyardItself(_)))
    {
        return Err("an intervening if of a trigger on going to a graveyard".into());
    }
    // Only its own entering is sure to see the permanent as the spell it
    // was: its dying or leaving would read it as it last existed, which
    // keeps no kicker.
    if matches!(
        condition,
        Some(
            Intervening::Kicked
                | Intervening::SpentToCast(_)
                | Intervening::YouCast(CastOf::Itself)
        )
    ) && event
        .parts()
        .iter()
        .any(|e| **e != TriggerEvent::Enters(Filter(vec![Pred::Itself])))
    {
        return Err(format!(
            "an intervening if of {} of other than its own entering",
            match condition {
                Some(Intervening::Kicked) => "WasKicked",
                Some(Intervening::SpentToCast(_)) => "SpentToCast",
                _ => "YouCastIt",
            }
        ));
    }
    // "That player" is the event's: a step's beginning names the player
    // whose turn it is, and the engine reads no other's here.
    // "If you cast it" of the creature that entered: only an entering
    // names the one object the condition asks of as the trigger's.
    if condition == Some(Intervening::YouCast(CastOf::Triggering))
        && event
            .parts()
            .iter()
            .any(|e| !matches!(e, TriggerEvent::Enters(_)))
    {
        return Err("an intervening if of YouCastIt of other than an entering".into());
    }
    if matches!(condition, Some(Intervening::HandOf(_)))
        && !matches!(event, TriggerEvent::Begins { .. })
    {
        return Err("an intervening if of that player's hand of other than a step".into());
    }
    // "Their turn" is the caster's, the one player a spell cast names.
    let their_turn = |c: &Intervening| match c {
        Intervening::TheirTurn => true,
        Intervening::Not(c) => **c == Intervening::TheirTurn,
        _ => false,
    };
    if condition.as_ref().is_some_and(their_turn) && !matches!(event, TriggerEvent::Casts { .. }) {
        return Err("an intervening if of their turn of other than a spell cast".into());
    }
    let own_death = event == TriggerEvent::Dies(Filter(vec![Pred::Itself]));
    if past && !own_death {
        return Err("an intervening if of Past of other than its own dying".into());
    }
    let mut scope = Scope::new(bind);
    scope.cycled_x = event
        .parts()
        .iter()
        .all(|e| **e == TriggerEvent::CyclesItself);
    scope.spell_x = event == TriggerEvent::Enters(Filter(vec![Pred::Itself]));
    scope.amount = matches!(
        event,
        TriggerEvent::LosesLife(_)
            | TriggerEvent::GainsLife(_)
            | TriggerEvent::DealtDamage(_)
            | TriggerEvent::DealsDamage { .. }
            | TriggerEvent::DealsDamageToPlayer { .. }
            | TriggerEvent::DamagedBySource(_)
    );
    // "At the beginning of each player's upkeep, that player …": the
    // player whose turn it is (CR 102.1, 603.2b), in a step of each
    // player's or each opponent's. Not in a step of yours, whose player is
    // "you", nor in "each upkeep", which names no player, nor beside a player the instructions name for each of
    // several, whom "that player" is (Archfiend of Despair's "each opponent
    // loses life equal to the life that player lost this turn"), which
    // `who` then refuses.
    // Any "each" in their text: the players' (`Each`, `EachOpponent`,
    // `EachOf`, …) and, conservatively, every other.
    let names_each = || format!("{effect:?}").contains("Each");
    let step_player = step_names_player && !names_each();
    scope.caster = step_player
        || matches!(
            event,
            TriggerEvent::Casts { .. }
                | TriggerEvent::Draws { .. }
                | TriggerEvent::Discards { .. }
                | TriggerEvent::Cycles { .. }
                | TriggerEvent::DealsDamageToPlayer { .. }
                | TriggerEvent::BecomesTarget { spell: true, .. }
        )
        // Massacre Wurm's "Whenever a creature an opponent controls dies,
        // that player loses 2 life": its controller as it last existed
        // (CR 603.10). Not "one or more", whose creatures may be several
        // players', nor beside players named for each, as a step's.
        || (matches!(&event, TriggerEvent::Dies(f) if f.0.contains(&Pred::OpponentsControl))
            && !names_each());
    // "That spell's controller": the spell whose target it became, which
    // the event names with its controller.
    if let (TriggerEvent::BecomesTarget { spell: true, .. }, i::Trigger::When(e)) =
        (&event, trigger)
    {
        if let i::Event::BecomesTarget { of: Some(of), .. } = &**e {
            scope.event_object = binder(of, bind);
        }
    }
    // "That source's controller": the source that dealt the damage.
    if let (TriggerEvent::DamagedBySource(_), i::Trigger::When(e)) = (&event, trigger) {
        if let i::Event::DealsDamageTo { what, .. } = &**e {
            scope.event_object = binder(what, bind);
        }
    }
    // The one permanent the event is of, which the engine records as the
    // trigger's object as it triggers, so a `Let`'s "it" is that object,
    // read as it is or last existed (CR 608.2h); a dying is below.
    if let i::Trigger::When(e) = trigger {
        if let Some(what) = triggering_binder(&event, e, bind) {
            scope.triggering = Some(what);
        }
        // The Sibsig Ceremony's "if you cast it" names the creature that
        // entered, the trigger's object, and no other bound one.
        if condition == Some(Intervening::YouCast(CastOf::Triggering)) {
            let Some(i::Condition::YouCastIt(o)) = intervening_if else {
                unreachable!("lowered only of YouCastIt")
            };
            if scope.triggering.is_none() || binder(o, bind) != scope.triggering {
                return Err("an intervening if of YouCastIt of other than what entered".into());
            }
        }
        // One creature's dying, which the engine records as the trigger's
        // object too, but as it last existed (CR 603.10a): not "one or
        // more" (`DiesAtOnce`), nor an "or".
        if let (TriggerEvent::Dies(_), i::Event::Dies(what)) = (&event, &**e) {
            scope.died = binder(what, bind);
        }
    }
    if let (TriggerEvent::Casts { .. }, i::Trigger::When(e)) = (&event, trigger) {
        if let i::Event::Casts { what, .. } = &**e {
            scope.cast_spell = binder(what, bind);
        }
    }
    if let Some(i::Condition::AmountIs {
        n: i::Amount::ManaSpentToCast(o),
        ..
    }) = intervening_if
    {
        if !scope.is_cast_spell(o) {
            return Err("an intervening if of the mana spent on other than the spell cast".into());
        }
        scope.reads_spent.set(true);
    }
    scope.in_exile = condition == Some(Intervening::Exiled);
    scope.own_death = own_death;
    // A card in exile is no permanent, so what its filter would read of
    // its source ("another", "enchanted", the type it chose) isn't there.
    if scope.in_exile {
        let TriggerEvent::AttacksUnblocked(f) = &event else {
            return Err(format!("a trigger in exile on {}", trigger_node(trigger)));
        };
        if let Some(p) = f.0.iter().find(|p| {
            !p.of_characteristics()
                && !matches!(
                    p,
                    Pred::Is(_)
                        | Pred::IsNot(_)
                        | Pred::IsAny(_)
                        | Pred::YouControl
                        | Pred::OpponentsControl
                )
        }) {
            return Err(format!("a trigger in exile on a creature {p:?}"));
        }
    }
    let lowered = match returns_itself(effect) {
        Some(ops) if own_death => vec![Effect::ReturnDied {
            counter: None,
            ops: ops?,
        }],
        _ => scope.effects(effect)?,
    };
    // What else it does would be read of a permanent it isn't yet.
    if scope.in_exile && lowered != [Effect::SelfFromExileAttacking] {
        return Err("a trigger in exile doing other than entering attacking".into());
    }
    scope.program.effects = lowered;
    // The trigger holds one amount of its event, so "that spell's mana
    // value" and "the mana spent to cast it" can't both be read.
    let mut event = event;
    if scope.reads_spent.get() {
        if scope.reads_mana_value.get() {
            return Err("a cast trigger reading both the mana value and the mana spent".into());
        }
        let TriggerEvent::Casts { spent, .. } = &mut event else {
            unreachable!("only a cast trigger has a spell cast whose mana spent is read");
        };
        *spent = true;
    }
    let triggered = Triggered {
        event,
        program: scope.program,
        condition,
        during,
        modes: None,
    };
    // One that works from its owner's graveyard is looked for there only
    // as a step begins (`Game::begin_step`'s graveyard scan) or as its own
    // card goes there: on any other event it would never trigger (Masked
    // Admirers' "Whenever you cast a creature spell, you may pay {G}{G}.
    // If you do, return this card from your graveyard to your hand").
    if triggered.from_graveyard()
        && !matches!(
            triggered.event,
            TriggerEvent::Begins { .. } | TriggerEvent::PutIntoGraveyardItself(_)
        )
    {
        return Err(format!(
            "a trigger in a graveyard on {}",
            trigger_node(trigger)
        ));
    }
    // The graveyard's scan reads no other intervening "if" there.
    if triggered.from_graveyard()
        && !matches!(triggered.condition, None | Some(Intervening::InGraveyard))
    {
        return Err("an intervening if of a trigger in a graveyard".into());
    }
    Ok(triggered)
}

/// A Saga's chapter ability, "{rN}—[Effect]" (CR 715.2b), or a modal one,
/// "II — Choose one —", each mode lowered apart as a modal triggered
/// ability's is.
pub fn chapter(
    bind: &[Objects],
    chapters: &[u32],
    effect: &[i::Effect],
) -> Result<Triggered, String> {
    if chapters.is_empty() || chapters.contains(&0) {
        return Err("a chapter ability of no chapter".into());
    }
    let event = TriggerEvent::Chapters(chapters.to_vec());
    let program = |effect: &[i::Effect]| -> Result<Program, String> {
        let mut scope = Scope::new(bind);
        let lowered = scope.effects(effect)?;
        scope.program.effects = lowered;
        Ok(scope.program)
    };
    let modes = match effect {
        [i::Effect::Modal { choose, modes }] => {
            if !matches!(choose, i::Choose::One) {
                return Err(format!(
                    "a modal chapter ability choosing {}",
                    short(choose)
                ));
            }
            if modes.len() > 16 {
                return Err("a modal chapter ability of more than 16 modes".into());
            }
            Some(
                modes
                    .iter()
                    .enumerate()
                    .map(|(k, m)| {
                        let k = u8::try_from(k).expect("at most 16 modes");
                        Ok((k, program(m)?))
                    })
                    .collect::<Result<_, String>>()?,
            )
        }
        _ => None,
    };
    let triggered = Triggered {
        event,
        program: match modes {
            Some(_) => program(&[])?,
            None => program(effect)?,
        },
        condition: None,
        during: None,
        modes,
    };
    // One returning its own card from a graveyard would work only there
    // (`Triggered::from_graveyard`), where no lore counter is put.
    if triggered.from_graveyard() {
        return Err("a chapter ability in a graveyard".into());
    }
    Ok(triggered)
}

/// The `Let` binder of the one object a trigger event is of, when the
/// engine records that object as the trigger's (`Game::triggers`): the
/// permanent that entered, attacked, blocked, was dealt damage, dealt it,
/// became tapped or the target of a spell or ability, and so on. Not an
/// "or", whose parts may bind apart.
fn triggering_binder(event: &TriggerEvent, e: &i::Event, bind: &[Objects]) -> Option<usize> {
    let what = match (event, e) {
        (TriggerEvent::AttacksAlone(_), i::Event::AttacksAlone { what, .. })
        | (TriggerEvent::Enters(_), i::Event::Enters { what, .. })
        | (TriggerEvent::Attacks(_), i::Event::Attacks(what))
        | (TriggerEvent::BecomesBlocked(_), i::Event::BecomesBlocked(what))
        | (TriggerEvent::Blocks(_), i::Event::Blocks(what))
        | (TriggerEvent::AttacksUnblocked(_), i::Event::AttacksUnblocked { what, .. })
        | (TriggerEvent::DealtDamage(_), i::Event::IsDealtDamage(what))
        | (
            TriggerEvent::DealsDamage { .. },
            i::Event::DealsDamage(what) | i::Event::DealsCombatDamage(what),
        )
        | (
            TriggerEvent::DealsDamageToPlayer { .. },
            i::Event::DealsCombatDamageToPlayer(what) | i::Event::DealsDamageTo { what, .. },
        )
        | (TriggerEvent::TurnedFaceUp(_), i::Event::TurnedFaceUp(what))
        | (TriggerEvent::TransformsInto(_), i::Event::TransformsInto { what, .. })
        | (TriggerEvent::BecomesTapped(_), i::Event::BecomesTapped(what))
        | (TriggerEvent::TappedForMana(_), i::Event::TapsForMana { what, .. })
        | (TriggerEvent::BecomesTarget { .. }, i::Event::BecomesTarget { what, .. }) => what,
        _ => return None,
    };
    binder(what, bind)
}

/// "A source", unqualified.
fn a_source() -> Objects {
    Objects {
        quant: Quant::One,
        filter: i::Filter {
            kind: Some(i::Noun::Source),
            ..i::Filter::default()
        },
    }
}

/// "A spell", unqualified.
fn any_spell() -> Objects {
    Objects {
        quant: Quant::One,
        filter: i::Filter {
            kind: Some(i::Noun::Spell),
            ..Default::default()
        },
    }
}

/// Which of the two ways of looking at the top of a library and moving
/// those cards a player did (CR 701.22a, 701.25a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Looked {
    Scried,
    Surveilled,
}

/// The kinds of activated ability a trigger on activating one names:
/// one with exhaust (CR 702.177a), one with a loyalty symbol in its cost
/// (CR 606.2). Neither is a mana ability: an exhaust mana ability is
/// refused (`Game::reads`), and a loyalty ability never is one (CR
/// 605.1a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActivatedKind {
    Exhaust,
    Loyalty,
}

/// What a "when" trigger's event lowers to, an "or" to each of its
/// events (CR 603.2).
fn when(e: &i::Event, bound: &dyn Fn(&Objects) -> Objects) -> Result<TriggerEvent, String> {
    Ok(match e {
        // "Whenever this creature blocks or becomes blocked": one ability
        // that triggers on either event, once if both happen at once.
        i::Event::Or(events) => TriggerEvent::Or(
            events
                .iter()
                .map(|e| when(e, bound))
                .collect::<Result<_, _>>()?,
        ),
        // Ayara's "Whenever this or another black creature you control
        // enters": one ability that triggers on either, once for an event
        // that is one of them (CR 603.2, 603.2c).
        i::Event::Enters {
            what:
                what @ Objects {
                    quant: Quant::SelfOrAnother(this),
                    ..
                },
            under: None,
            state: None,
        } if this.quant == Quant::SelfRef && this.filter == i::Filter::default() => {
            TriggerEvent::Or(vec![
                TriggerEvent::Enters(Filter(vec![Pred::Itself])),
                TriggerEvent::Enters(entering(&Objects {
                    quant: Quant::Another,
                    filter: what.filter.clone(),
                })?),
            ])
        }
        i::Event::Enters {
            what,
            under: None,
            state: None,
        } => TriggerEvent::Enters(entering(&bound(what))?),
        i::Event::Attacks(what)
        | i::Event::AttacksWith {
            who: i::Player::You,
            what,
            at: None,
        } if beside(what).is_some() => beside(what).expect("checked")?,
        // Ancestor Dragon's "Whenever one or more creatures you control
        // attack": the declaration, once however many (CR 603.2c), as
        // "whenever you attack with one or more" reads it. Only of its
        // controller's: `AttacksWith` counts no one else's attackers.
        i::Event::Attacks(what)
            if matches!(what.quant, Quant::AtLeast(i::Amount::N(_)))
                && what
                    .filter
                    .posts
                    .contains(&Post::Controller(i::Player::You)) =>
        {
            let Quant::AtLeast(i::Amount::N(n)) = what.quant else {
                unreachable!("matched above")
            };
            TriggerEvent::AttacksWith {
                filter: objects(&Objects {
                    quant: Quant::All,
                    filter: what.filter.clone(),
                })?,
                n,
            }
        }
        i::Event::Attacks(what) => TriggerEvent::Attacks(watched(&bound(what))?),
        // Only a permanent's own exerting: its exerter is the one who
        // attacks with it, which a filter read of another doesn't say.
        i::Event::Exerts {
            who: i::Player::You,
            what,
        } if itself(what) => TriggerEvent::Exerted(Filter(vec![Pred::Itself])),
        i::Event::AttacksWith {
            who: i::Player::You,
            what,
            at: None,
        } => TriggerEvent::AttacksWith {
            filter: objects(&Objects {
                quant: Quant::All,
                filter: what.filter.clone(),
            })?,
            n: match what.quant {
                Quant::One => 1,
                Quant::AtLeast(i::Amount::N(n)) => n,
                ref q => return Err(format!("attacking with {}", short(q))),
            },
        },
        // CR 508.3d: "whenever you attack" is one or more of its
        // controller's creatures declared as attackers.
        i::Event::YouAttack => TriggerEvent::AttacksWith {
            filter: Filter(Vec::new()),
            n: 1,
        },
        i::Event::IsDealtDamage(what) => TriggerEvent::DealtDamage(watched(&bound(what))?),
        // Armadillo Cloak's "Whenever enchanted creature deals damage":
        // the creature the Aura is attached to just after the damage is
        // dealt (CR 603.10), which it still is, as for "deals combat damage
        // to a player" below.
        i::Event::DealsDamage(what) => TriggerEvent::DealsDamage {
            filter: match bound(what) {
                what @ Objects {
                    quant: Quant::Enchanted,
                    ..
                } => objects(&what)?,
                what => entering(&what)?,
            },
            combat: false,
        },
        // Drinker of Sorrow's "Whenever this creature deals combat
        // damage": to a player, a creature or a planeswalker, all at once.
        i::Event::DealsCombatDamage(what) => TriggerEvent::DealsDamage {
            filter: entering(&bound(what))?,
            combat: true,
        },
        i::Event::TurnedFaceUp(what) => TriggerEvent::TurnedFaceUp(entering(&bound(what))?),
        i::Event::TransformsInto { what, into }
            if into.quant == Quant::SelfRef && into.filter == i::Filter::default() =>
        {
            TriggerEvent::TransformsInto(entering(&bound(what))?)
        }
        i::Event::BecomesTapped(what) => TriggerEvent::BecomesTapped(watched(&bound(what))?),
        // "you tap": only a permanent's controller activates its mana
        // abilities (CR 602.2), so the permanent is one you control.
        i::Event::TapsForMana {
            who: i::Player::You,
            what,
        } => {
            let mut f = entering(&bound(what))?;
            f.0.push(Pred::YouControl);
            TriggerEvent::TappedForMana(f)
        }
        i::Event::BecomesTarget {
            what,
            of:
                Some(Objects {
                    quant: Quant::One,
                    filter,
                }),
        } if filter.kind == Some(i::Noun::SpellOrAbility)
            && filter.alts.is_empty()
            && filter.or.is_none()
            && matches!(
                filter.posts.as_slice(),
                [] | [Post::Controller(
                    i::Player::AnOpponent | i::Player::EachOpponent
                )]
            ) =>
        {
            TriggerEvent::BecomesTarget {
                filter: entering(&bound(what))?,
                spell: false,
                by_opponent: !filter.posts.is_empty(),
            }
        }
        // "Whenever this creature becomes the target of a spell": the
        // spell a `Let` binds, of any kind.
        i::Event::BecomesTarget { what, of: Some(of) } if bound(of) == any_spell() => {
            TriggerEvent::BecomesTarget {
                filter: entering(&bound(what))?,
                spell: true,
                by_opponent: false,
            }
        }
        i::Event::Cycles {
            who: i::Player::You,
            what: Some(o),
        } if itself(o) => TriggerEvent::CyclesItself,
        // Curator of Mysteries's "Whenever you cycle or discard another
        // card": a card in a hand is never the permanent whose ability it
        // is, so "another" holds of each.
        i::Event::Cycles { who, what } => TriggerEvent::Cycles {
            by: discarder(who).ok_or_else(|| format!("Trigger::When(Event::{})", short(e)))?,
            cards: match what {
                Some(o) => discarded_one(o)?,
                None => CardFilter(vec![Filter::default()]),
            },
        },
        i::Event::Sacrifices { who, what } => TriggerEvent::Sacrificed {
            by: match who {
                i::Player::You => CastBy::You,
                i::Player::APlayer | i::Player::Each => CastBy::Anyone,
                i::Player::AnOpponent | i::Player::EachOpponent => CastBy::Opponents,
                _ => return Err(format!("Trigger::When(Event::{})", short(e))),
            },
            // "Another permanent": any, as it last existed, by whatever
            // else the filter says; only a permanent is sacrificed.
            what: dying(&Objects {
                quant: what.quant.clone(),
                filter: of_permanents(&what.filter).ok_or("sacrificing a kind of object")?,
            })?,
        },
        i::Event::Discards { who, what } => TriggerEvent::Discards {
            by: discarder(who).ok_or_else(|| format!("Trigger::When(Event::{})", short(e)))?,
            cards: discarded_one(what)?,
        },
        i::Event::Draws(who) | i::Event::DrawsNth { who, .. } => TriggerEvent::Draws {
            by: match who {
                i::Player::You => CastBy::You,
                i::Player::APlayer | i::Player::Each => CastBy::Anyone,
                i::Player::AnOpponent | i::Player::EachOpponent => CastBy::Opponents,
                _ => return Err(format!("Trigger::When(Event::{})", short(e))),
            },
            nth: match e {
                i::Event::DrawsNth { n, .. } => Some(*n),
                _ => None,
            },
        },
        i::Event::Performs { who, action } => TriggerEvent::Looks {
            by: match who {
                i::Player::You => CastBy::You,
                i::Player::APlayer | i::Player::Each => CastBy::Anyone,
                i::Player::AnOpponent | i::Player::EachOpponent => CastBy::Opponents,
                _ => return Err(format!("Trigger::When(Event::{})", short(e))),
            },
            how: match action.as_str() {
                "scry" => Looked::Scried,
                "surveil" => Looked::Surveilled,
                _ => return Err(format!("Trigger::When(Event::{})", short(e))),
            },
        },
        // "Whenever you activate an exhaust ability": one ability of the
        // kind, its filter saying nothing else (Elrond's "an ability of a
        // creature" and Keral Keep Disciples' "of a Chandra planeswalker"
        // are refused).
        i::Event::Activates {
            who,
            what: Objects {
                quant: Quant::One,
                filter,
            },
        } if filter.kind == Some(i::Noun::Ability)
            && filter.posts.is_empty()
            && filter.or.is_none() =>
        {
            TriggerEvent::Activates {
                by: match who {
                    i::Player::You => CastBy::You,
                    i::Player::APlayer | i::Player::Each => CastBy::Anyone,
                    i::Player::AnOpponent | i::Player::EachOpponent => CastBy::Opponents,
                    _ => return Err(format!("Trigger::When(Event::{})", short(e))),
                },
                kind: match filter.alts.as_slice() {
                    [a] if a.as_slice() == [i::Adj::Ability(i::AbilityKind::Exhaust)] => {
                        ActivatedKind::Exhaust
                    }
                    [a] if a.as_slice() == [i::Adj::Ability(i::AbilityKind::Loyalty)] => {
                        ActivatedKind::Loyalty
                    }
                    _ => return Err(format!("Trigger::When(Event::{})", short(e))),
                },
            }
        }
        i::Event::GainsLife(who) => TriggerEvent::GainsLife(match who {
            i::Player::You => CastBy::You,
            i::Player::APlayer | i::Player::Each => CastBy::Anyone,
            i::Player::AnOpponent | i::Player::EachOpponent => CastBy::Opponents,
            _ => return Err(format!("Trigger::When(Event::{})", short(e))),
        }),
        i::Event::LosesLife(who) => TriggerEvent::LosesLife(match who {
            i::Player::You => CastBy::You,
            i::Player::APlayer | i::Player::Each => CastBy::Anyone,
            i::Player::AnOpponent | i::Player::EachOpponent => CastBy::Opponents,
            _ => return Err(format!("Trigger::When(Event::{})", short(e))),
        }),
        // "One or more creatures die": the event, once however many.
        i::Event::Dies(what) if what.quant == Quant::AtLeast(i::Amount::N(1)) => {
            TriggerEvent::DiesAtOnce(dying(&Objects {
                quant: Quant::One,
                filter: what.filter.clone(),
            })?)
        }
        // Headless Rider's "Whenever this creature or another nontoken
        // Zombie you control dies": as Ayara's enters above, one ability
        // on either event (CR 603.2, 603.2c), each looking back to the
        // object as it last existed (CR 603.10a).
        i::Event::Dies(
            what @ Objects {
                quant: Quant::SelfOrAnother(this),
                ..
            },
        ) if this.quant == Quant::SelfRef && this.filter == i::Filter::default() => {
            TriggerEvent::Or(vec![
                TriggerEvent::Dies(Filter(vec![Pred::Itself])),
                TriggerEvent::Dies(dying(&Objects {
                    quant: Quant::Another,
                    filter: what.filter.clone(),
                })?),
            ])
        }
        // South Wind Avatar's "whenever another creature you control dies":
        // the object a `Let` binds.
        i::Event::Dies(what) => TriggerEvent::Dies(dying(&bound(what))?),
        i::Event::Leaves {
            what,
            from: i::Zone::Battlefield,
        } if itself(what) => TriggerEvent::LeavesItself,
        i::Event::Leaves {
            what,
            from: i::Zone::Graveyard(i::Player::You),
        } => {
            let at_once = match &what.quant {
                Quant::AtLeast(i::Amount::N(1)) => true,
                Quant::One => false,
                other => return Err(format!("a trigger on {} leaving a graveyard", short(other))),
            };
            // `hand_card` reads no post.
            if !what.filter.posts.is_empty() {
                return Err(
                    "a trigger on cards leaving a graveyard by more than their kind".into(),
                );
            }
            TriggerEvent::LeftGraveyard {
                cards: hand_card(&Objects {
                    quant: Quant::One,
                    filter: what.filter.clone(),
                })?,
                at_once,
            }
        }
        // "Whenever another artifact you control is put into a graveyard
        // from the battlefield": it dies (CR 700.4).
        i::Event::PutInto {
            what,
            to: i::Zone::AGraveyard,
            from: i::Zone::Battlefield,
        } => TriggerEvent::Dies(dying(what)?),
        i::Event::PutInto {
            what,
            to: i::Zone::AGraveyard,
            from: i::Zone::Anywhere,
        } if itself(what) => TriggerEvent::PutIntoGraveyardItself(GoneFrom::Anywhere),
        i::Event::PutInto {
            what,
            to: i::Zone::Graveyard(i::Player::You),
            from: i::Zone::Library(i::Player::You),
        } if itself(what) => TriggerEvent::PutIntoGraveyardItself(GoneFrom::Library),
        // Tetsuko Umezawa, Pursuer's "Whenever a creature an opponent
        // controls with power or toughness 1 or less blocks": the object a
        // `Let` binds.
        i::Event::Blocks(what) => TriggerEvent::Blocks(entering(&bound(what))?),
        i::Event::BecomesBlocked(what) => TriggerEvent::BecomesBlocked(entering(&bound(what))?),
        // CR 506.5: "attacks alone" is the only creature declared as an
        // attacker, as exalted reads it. "Attacks a player alone" (`at`)
        // allows others attacking anything but that player (CR 506.6),
        // which isn't read.
        i::Event::AttacksAlone { what, at: None } => {
            TriggerEvent::AttacksAlone(watched(&bound(what))?)
        }
        i::Event::AttacksUnblocked { what, at: None } => {
            TriggerEvent::AttacksUnblocked(entering(&bound(what))?)
        }
        // "A source", the bare word: any object that deals damage (CR
        // 120.2), a spell or an ability's source as much as a creature.
        i::Event::DealsDamageTo { what, to }
            if matches!(to.as_slice(), [i::Recipient::Objects(_)]) && bound(what) == a_source() =>
        {
            let [i::Recipient::Objects(o)] = to.as_slice() else {
                unreachable!("matched above")
            };
            TriggerEvent::DamagedBySource(entering(o)?)
        }
        i::Event::DealsDamageTo { what, to }
            if matches!(
                to.as_slice(),
                [i::Recipient::Player(
                    i::Player::APlayer | i::Player::AnOpponent
                )]
            ) && bound(what).filter.kind != Some(i::Noun::Source) =>
        {
            TriggerEvent::DealsDamageToPlayer {
                what: entering(&bound(what))?,
                combat: false,
                opponent: matches!(to.as_slice(), [i::Recipient::Player(i::Player::AnOpponent)]),
            }
        }
        i::Event::DealsDamageTo { what, to }
            if what.quant == Quant::One
                && what.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Source),
                        posts: vec![Post::Controller(i::Player::You)],
                        ..i::Filter::default()
                    }) =>
        {
            TriggerEvent::YourSourceDamages {
                opponent: match to.as_slice() {
                    [i::Recipient::Player(i::Player::AnOpponent)] => true,
                    [i::Recipient::Player(i::Player::APlayer)] => false,
                    _ => return Err(format!("Trigger::When(Event::{})", short(e))),
                },
            }
        }
        // "Whenever equipped creature deals combat damage to a player"
        // (Sword of Fire and Ice): the creature the source is attached to
        // just after the damage is dealt (CR 510.2, 603.10), which it
        // still is. Not as it dies or leaves, when it no longer is.
        i::Event::DealsCombatDamageToPlayer(what)
            if what.quant == Quant::AtLeast(i::Amount::N(1)) =>
        {
            // Haliya's "one or more creatures you control with +1/+1
            // counters on them": each one's counters as the damage is
            // dealt, on the battlefield still (CR 510.2, 603.2).
            TriggerEvent::OneOrMoreDealCombatDamageToPlayer(with_counters(what, |o| {
                objects(&Objects {
                    quant: Quant::All,
                    filter: o.filter.clone(),
                })
            })?)
        }
        i::Event::DealsCombatDamageToPlayer(what) => TriggerEvent::DealsDamageToPlayer {
            what: match bound(what) {
                what @ Objects {
                    quant: Quant::Enchanted | Quant::Equipped,
                    ..
                } => objects(&what)?,
                what => with_counters(&what, entering)?,
            },
            combat: true,
            opponent: false,
        },
        i::Event::Casts {
            who: i::Player::You,
            what,
        } if itself(what) => TriggerEvent::CastsItself,
        i::Event::Casts { who, what } if what.quant != Quant::SelfRef => {
            // Shark Typhoon's "a noncreature spell" is the `Let`'s binder
            // when its effect says "that spell": the event names only the
            // reference, whose empty filter would match any spell.
            let what = bound(what);
            if matches!(what.quant, Quant::Introduced(_) | Quant::Bound(_)) {
                return Err("a spell cast named by a reference out of scope".into());
            }
            // "A spell that targets this creature": what it targets is
            // the stack's, not the card's, so it is kept apart from the
            // filter on its characteristics.
            let (targets, rest): (Vec<&Post>, Vec<&Post>) = what
                .filter
                .posts
                .iter()
                .partition(|p| matches!(p, Post::Targets(_)));
            let targeting = match targets.as_slice() {
                [] => None,
                [Post::Targets(o)] => Some(entering(o)?),
                _ => return Err("a spell that targets two kinds of object".into()),
            };
            // "A spell from a graveyard": where it was cast from is the
            // stack's to say, not the card's characteristics, so it too
            // is kept apart. Any graveyard only: one player's isn't read.
            let (from, rest): (Vec<&Post>, Vec<&Post>) = rest
                .into_iter()
                .partition(|p| matches!(p, Post::CastFrom(_)));
            let from_graveyard = match from.as_slice() {
                [] => false,
                [Post::CastFrom(i::Zone::AGraveyard)] => true,
                [p] => return Err(format!("a spell cast {}", short(*p))),
                _ => return Err("a spell cast from two zones".into()),
            };
            let by = match who {
                i::Player::You => CastBy::You,
                i::Player::APlayer | i::Player::Each => CastBy::Anyone,
                i::Player::AnOpponent | i::Player::EachOpponent => CastBy::Opponents,
                _ => return Err(format!("Trigger::When(Event::{})", short(e))),
            };
            // The count is the caster's own: "you cast your second", "an
            // opponent casts their second". Anyone else's would count
            // another player's spells.
            let own = |of: &i::Player| {
                matches!((who, of), (i::Player::You, i::Player::You))
                    || (by != CastBy::You && *of == i::Player::That)
            };
            let turns = |t: &i::Player| match t {
                i::Player::You => Some(CastBy::You),
                i::Player::EachOpponent | i::Player::AnOpponent => Some(CastBy::Opponents),
                _ => None,
            };
            let nth = match &what.quant {
                Quant::One => None,
                Quant::NthEachTurn { n, of } if own(of) => Some(NthSpell {
                    n: *n,
                    turns: CastBy::Anyone,
                }),
                Quant::NthDuringTurns { n, of, turns: t } if own(of) => Some(NthSpell {
                    n: *n,
                    turns: turns(t).ok_or_else(|| format!("a spell cast during {t:?}'s turns"))?,
                }),
                q => return Err(format!("a spell cast counted as {}", short(q))),
            };
            // The count reads the filter on the spells' characteristics
            // only: what earlier spells targeted or were cast from isn't
            // recorded.
            if nth.is_some() && (targeting.is_some() || from_graveyard) {
                return Err(
                    "a spell cast counted by what it targets or where it was cast from".into(),
                );
            }
            let what = Objects {
                quant: Quant::One,
                filter: i::Filter {
                    posts: rest.into_iter().cloned().collect(),
                    ..what.filter.clone()
                },
            };
            TriggerEvent::Casts {
                by,
                spells: spell_filter(&what)?,
                targeting,
                from_graveyard,
                nth,
                spent: false,
            }
        }
        i::Event::CountersPut { by, counters, on } => TriggerEvent::CountersPut {
            by: match by {
                None => CastBy::Anyone,
                Some(i::Actor::Player(i::Player::You)) => CastBy::You,
                Some(i::Actor::Player(i::Player::APlayer | i::Player::Each)) => CastBy::Anyone,
                Some(i::Actor::Player(i::Player::AnOpponent | i::Player::EachOpponent)) => {
                    CastBy::Opponents
                }
                Some(a) => return Err(format!("counters put by {}", short(a))),
            },
            counter: match &counters.filter {
                i::Filter {
                    kind: Some(i::Noun::Counter(kind)),
                    alts,
                    posts,
                    or: None,
                } if alts.is_empty() && posts.is_empty() => match kind {
                    None => None,
                    Some(k) => {
                        Some(counter(k).ok_or_else(|| format!("counters put of {}", short(k)))?)
                    }
                },
                _ => return Err("counters put of other than a kind of counter".into()),
            },
            // Invisible Woman's "on one or more other Heroes" is one
            // event across several permanents, which the engine announces
            // one permanent at a time.
            on: match on.quant {
                Quant::SelfRef | Quant::One | Quant::Another => entering(on)?,
                ref q => return Err(format!("counters put on {}", short(q))),
            },
            at_once: match counters.quant {
                Quant::AtLeast(i::Amount::N(1)) => true,
                Quant::One => false,
                ref q => return Err(format!("{} counters put", short(q))),
            },
        },
        _ => return Err(format!("Trigger::When(Event::{})", short(e))),
    })
}

/// "Enchant land", "enchant creature you control" (CR 702.5a): what an
/// Aura spell may target and the Aura may enchant, `None` if the keyword
/// isn't enchant, and the node it can't lower if it enchants a player
/// (CR 702.5d) or a kind of object the filter can't say.
pub fn enchant(k: &i::Keyword) -> Option<Result<Filter, String>> {
    if !k.name.eq_ignore_ascii_case("enchant") {
        return None;
    }
    Some(match &k.param {
        Some(i::KeywordParam::Objects(o)) if not_a_player(o) => objects(&Objects {
            quant: Quant::All,
            filter: o.filter.clone(),
        }),
        _ => Err("enchant other than a permanent".into()),
    })
}

fn not_a_player(o: &Objects) -> bool {
    !matches!(o.filter.kind, Some(i::Noun::Player | i::Noun::Opponent))
}

/// A triggered mana ability (CR 605.1b): "Whenever enchanted land is
/// tapped for mana, its controller adds an additional {G}". It resolves
/// at once with the mana ability that triggers it (CR 605.4a), so the
/// mana is that activation's, its controller the tapped permanent's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManaTrigger {
    /// The permanent tapped for mana (CR 106.12a), read from the trigger's
    /// source.
    pub tapped: Filter,
    pub adds: crate::mana::ManaPool,
}

/// `None` if the ability doesn't trigger on a permanent tapped for mana.
pub fn mana_trigger(
    bind: &[Objects],
    trigger: &i::Trigger,
    effect: &[i::Effect],
    limits: &[i::Limit],
) -> Option<Result<ManaTrigger, String>> {
    let i::Trigger::When(e) = trigger else {
        return None;
    };
    let i::Event::TappedForMana(what) = &**e else {
        return None;
    };
    let bound = |o: &Objects| -> Option<Objects> {
        match o.quant {
            Quant::Introduced(k) | Quant::Bound(k) if o.filter == i::Filter::default() => bind
                .len()
                .checked_sub(1 + k as usize)
                .map(|b| bind[b].clone()),
            _ => None,
        }
    };
    Some((|| {
        if !limits.is_empty() {
            return Err("a triggered mana ability with a limit".to_string());
        }
        let what = bound(what).unwrap_or_else(|| what.clone());
        let tapped = match what.quant {
            Quant::Enchanted | Quant::Equipped => objects(&what)?,
            _ => entering(&what)?,
        };
        // "its controller adds": the controller of the permanent tapped,
        // the trigger's object.
        let [i::Effect::Performed {
            by: i::Player::ControllerOf(by),
            effect,
        }] = effect
        else {
            return Err("a triggered mana ability's effect".into());
        };
        if bound(by).is_none() {
            return Err("mana added to another player".into());
        }
        let i::Effect::AddMana(i::ManaAdd::Additional(add)) = &**effect else {
            return Err("a triggered mana ability adding other than additional mana".into());
        };
        match crate::mana::adds(add)? {
            crate::mana::Adds::Options(o) if o.len() == 1 => Ok(ManaTrigger { tapped, adds: o[0] }),
            _ => Err("a triggered mana ability adding a choice of mana".into()),
        }
    })())
}

/// An intervening "if" a triggered ability's trigger condition has (CR
/// 603.4), of those lowered: "if you control at least five other
/// Mountains", "other" than the object a `Let` binds being the event's.
fn intervening(cond: &i::Condition, bind: &[Objects]) -> Result<Intervening, String> {
    // "If you didn't cast a spell this turn", "if Sarcophagus isn't a
    // creature" (CR 603.4): of what the game is now. Not where the ability
    // functions (`Exiled`, `InGraveyard`), how its source was cast, nor
    // life gained, which its resolution reads of another player.
    if let i::Condition::Not(c) = cond {
        return match intervening(c, bind) {
            // Not `Tapped` nor `Control`, which read a source that has
            // left as untapped or as choosing nothing (CR 608.2h).
            Ok(
                t @ (Intervening::IsType(_)
                | Intervening::OpponentLostLife
                | Intervening::ThisTurn(_)
                | Intervening::TheirTurn),
            ) => Ok(Intervening::Not(Box::new(t))),
            _ => Err(format!("an intervening if of Not({})", short(&**c))),
        };
    }
    if *cond == i::Condition::WasKicked {
        return Ok(Intervening::Kicked);
    }
    if let i::Condition::ManaSpent { mana, what } = cond {
        if !itself(what) {
            return Err("an intervening if of the mana spent to cast other than itself".into());
        }
        return Ok(Intervening::SpentToCast(
            crate::mana::ManaPool::from_symbols(mana)?,
        ));
    }
    if let i::Condition::YouCastIt(o) = cond {
        if itself(o) {
            return Ok(Intervening::YouCast(CastOf::Itself));
        }
        if o.quant == Quant::Bound(0) && o.filter == i::Filter::default() && !bind.is_empty() {
            return Ok(Intervening::YouCast(CastOf::Triggering));
        }
        return Err(format!("an intervening if of YouCastIt({})", short(o)));
    }
    if let i::Condition::In {
        what,
        zone: i::Zone::Exile,
    } = cond
    {
        if itself(what) {
            return Ok(Intervening::Exiled);
        }
    }
    if let i::Condition::In {
        what,
        zone: i::Zone::Graveyard(i::Player::You),
    } = cond
    {
        if itself(what) {
            return Ok(Intervening::InGraveyard);
        }
    }
    // Enduring Curiosity's "if it was a creature": its card type as it last
    // existed, which `triggered` allows only of a source that has left as
    // its own dies trigger's event (CR 603.10a), so as it is now can't be
    // read in its place.
    if let i::Condition::Past(was) = cond {
        return match intervening(was, bind) {
            Ok(t @ Intervening::IsType(_)) => Ok(t),
            _ => Err(format!("an intervening if of Past({})", short(&**was))),
        };
    }
    if let i::Condition::Is { what, filter } = cond {
        let tapped = i::Filter {
            alts: vec![vec![Adj::State(i::State::Tapped)]],
            ..i::Filter::default()
        };
        if what.quant == Quant::SelfRef && what.filter == i::Filter::default() && *filter == tapped
        {
            return Ok(Intervening::Tapped);
        }
        if let ([alt], None, [], None) = (
            filter.alts.as_slice(),
            &filter.kind,
            filter.posts.as_slice(),
            &filter.or,
        ) {
            if let [Adj::Type(t)] = alt.as_slice() {
                if what.quant == Quant::SelfRef && what.filter == i::Filter::default() {
                    if let Some(t) = card_type(t) {
                        return Ok(Intervening::IsType(t));
                    }
                }
            }
        }
    }
    if let i::Condition::AmountIs {
        n: i::Amount::LifeGainedThisTurn(i::Player::You),
        op,
        value: i::Amount::N(v),
    } = cond
    {
        return Ok(Intervening::LifeGained(cmp(*op), *v));
    }
    if *cond == i::Condition::TheirTurn {
        return Ok(Intervening::TheirTurn);
    }
    if let i::Condition::DidThisTurn(e) = cond {
        match &**e {
            // "If you gained life this turn": one or more (CR 119.3).
            i::Event::GainsLife(i::Player::You) => {
                return Ok(Intervening::LifeGained(cmp(i::Op::Ge), 1))
            }
            i::Event::LosesLife(i::Player::AnOpponent) => return Ok(Intervening::OpponentLostLife),
            _ => {}
        }
    }
    if let Some(t) = this_turn(cond) {
        return t.map(Intervening::ThisTurn);
    }
    if let i::Condition::PlayerHas {
        who: i::Player::That,
        op,
        n,
        what: i::Holding::CardsInHand,
    } = cond
    {
        return Ok(Intervening::HandOf(count_of(*op, *n)?));
    }
    // Of the spell cast only: `triggered` refuses it of any other event.
    if let i::Condition::AmountIs {
        n: i::Amount::ManaSpentToCast(_),
        op,
        value: i::Amount::N(v),
    } = cond
    {
        return Ok(Intervening::ManaSpent(count_of(*op, *v)?));
    }
    // Threshold's "if there are seven or more cards in your graveyard", and
    // of a kind of card. Not Exdeath's "permanent cards", which
    // `cards_in_graveyards` refuses.
    if let i::Condition::AmountIs {
        n: i::Amount::CountOf(o),
        op,
        value: i::Amount::N(v),
    } = cond
    {
        if let Some(counted) = cards_in_graveyards(o) {
            let Amount::CardsInGraveyards {
                whose: Whose::Yours,
                named: None,
                filter,
            } = counted?
            else {
                return Err(
                    "an intervening if of cards by name or in other than your graveyard".into(),
                );
            };
            return Ok(Intervening::CardsInYourGraveyard {
                count: count_of(*op, *v)?,
                filter,
            });
        }
    }
    let i::Condition::YouControl(o) = cond else {
        return Err(format!("an intervening if of {}", short(cond)));
    };
    let mut excluding = false;
    let mut o = o.clone();
    for alt in &mut o.filter.alts {
        alt.retain(|a| match a {
            Adj::OtherThan(x)
                if matches!(x.quant, Quant::Bound(k) if (k as usize) < bind.len())
                    && x.filter == i::Filter::default() =>
            {
                excluding = true;
                false
            }
            _ => true,
        });
    }
    let before = o.filter.posts.len();
    o.filter.posts.retain(|p| *p != Post::DifferentNames);
    let different_names = o.filter.posts.len() < before;
    Ok(Intervening::Control {
        control: you_control_now(&o)?,
        excluding,
        different_names,
    })
}

/// A dies trigger's "return it to the battlefield under its owner's
/// control", the card its source became (CR 400.7e), and Enduring
/// Curiosity's "It's an enchantment." after it: the card types it enters
/// with, its supertypes kept and every subtype of a type it loses gone (CR
/// 205.1a, 205.4b, 611.2e). `None` for any other instructions.
fn returns_itself(effect: &[i::Effect]) -> Option<Result<Vec<Op>, String>> {
    let (moved, is_now) = match effect {
        [m] => (m, None),
        [m, n] => (m, Some(n)),
        _ => return None,
    };
    let i::Effect::Move {
        what,
        from: None,
        to: i::Zone::Battlefield,
        tapped: false,
        transformed: false,
        under: Some(i::Player::OwnerOf(owner)),
        order: None,
    } = moved
    else {
        return None;
    };
    if !itself(what) || !itself(owner) {
        return None;
    }
    let Some(is_now) = is_now else {
        return Some(Ok(Vec::new()));
    };
    let i::Effect::IsNow {
        what,
        types: adjs,
        keeps,
        pt,
        gains,
        abilities,
        loses,
    } = is_now
    else {
        return None;
    };
    if !itself(what) {
        return None;
    }
    let refuse = || "Effect::IsNow".to_string();
    Some((|| {
        if *keeps != i::Keeps::Supertypes
            || pt.is_some()
            || !gains.is_empty()
            || !abilities.is_empty()
            || !loses.is_empty()
        {
            return Err(refuse());
        }
        let mut types = BTreeSet::new();
        for adj in adjs {
            match adj {
                Adj::Type(t) => {
                    types.insert(card_type(t).ok_or_else(refuse)?);
                }
                _ => return Err(refuse()),
            }
        }
        // A creature it enters as would need the size it has, and a battle
        // or planeswalker what it enters with (CR 310.4b, 306.5b), which
        // nothing here gives.
        if types.is_empty()
            || !types
                .iter()
                .all(|t| matches!(t, CardType::Enchantment | CardType::Artifact))
        {
            return Err(refuse());
        }
        Ok(vec![Op::SetTypes {
            types,
            subtypes: BTreeSet::new(),
        }])
    })())
}

/// The keywords that are triggered abilities and that the engine runs,
/// written out as their rules define them: exalted (CR 702.83a), prowess
/// (CR 702.108a), training (CR 702.149a), increment (CR 702.191a),
/// provoke (CR 702.39a), annihilator
/// (CR 702.86a), and echo and cumulative upkeep
/// for mana (CR 702.30a, 702.24a). `None` for any other keyword.
pub fn keyword_trigger(k: &i::Keyword) -> Option<Triggered> {
    // CR 702.40a: "When you cast this spell, copy it for each other spell
    // that was cast before it this turn."
    if k.name.eq_ignore_ascii_case("storm") && k.param.is_none() {
        return Some(Triggered {
            event: TriggerEvent::CastsItself,
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::Storm],
            },
            condition: None,
            during: None,
            modes: None,
        });
    }
    if k.name.eq_ignore_ascii_case("cumulative upkeep") {
        let Some(i::KeywordParam::Cost(cost)) = &k.param else {
            return None;
        };
        let [i::Cost::Mana(m)] = cost.as_slice() else {
            return None;
        };
        let age = Counter::named("age");
        return Some(Triggered {
            event: TriggerEvent::Begins {
                step: TurnStep::Upkeep,
                whose: Whose::Yours,
            },
            program: Program {
                targets: Vec::new(),
                effects: vec![
                    Effect::PutCounters {
                        on: On::One(Obj::Itself),
                        counter: age.clone(),
                        n: Amount::N(1),
                    },
                    Effect::Unless {
                        who: Who::You,
                        cost: UnlessCost::ManaTimes {
                            each: crate::mana::ManaCost::from_symbols(m).ok()?,
                            times: Amount::CountersOnItself(age),
                        },
                        otherwise: vec![Effect::Sacrifice(On::One(Obj::Itself))],
                    },
                ],
            },
            condition: Some(Intervening::OnBattlefield),
            during: None,
            modes: None,
        });
    }
    if k.name.eq_ignore_ascii_case("echo") {
        let Some(i::KeywordParam::Cost(cost)) = &k.param else {
            return None;
        };
        let [i::Cost::Mana(m)] = cost.as_slice() else {
            return None;
        };
        return Some(Triggered {
            event: TriggerEvent::Begins {
                step: TurnStep::Upkeep,
                whose: Whose::Yours,
            },
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::Unless {
                    who: Who::You,
                    cost: UnlessCost::Mana(crate::mana::ManaCost::from_symbols(m).ok()?),
                    otherwise: vec![Effect::Sacrifice(On::One(Obj::Itself))],
                }],
            },
            condition: Some(Intervening::ArrivedSinceLastUpkeep),
            during: None,
            modes: None,
        });
    }
    // CR 702.86a: "Whenever this creature attacks, defending player
    // sacrifices N permanents."
    if k.name.eq_ignore_ascii_case("annihilator") {
        let Some(i::KeywordParam::N(i::Amount::N(n))) = &k.param else {
            return None;
        };
        return Some(Triggered {
            event: TriggerEvent::Attacks(Filter(vec![Pred::Itself])),
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::SacrificeChosen {
                    who: Who::Defending,
                    n: Amount::N(*n),
                    filter: Filter(Vec::new()),
                    into: None,
                }],
            },
            condition: None,
            during: None,
            modes: None,
        });
    }
    if k.param.is_some() {
        return None;
    }
    // CR 702.93a, 702.79a: "When this permanent is put into a graveyard
    // from the battlefield, if it had no +1/+1 counters on it, return it
    // to the battlefield under its owner's control with a +1/+1 counter
    // on it", and persist's alike with -1/-1.
    let returns = |counter: Counter| Triggered {
        event: TriggerEvent::Dies(Filter(vec![Pred::Itself])),
        program: Program {
            targets: Vec::new(),
            effects: vec![Effect::ReturnDied {
                counter: Some(counter.clone()),
                ops: Vec::new(),
            }],
        },
        condition: Some(Intervening::HadNo(counter)),
        during: None,
        modes: None,
    };
    let plus_one = vec![Op::ModifyPt(pt(1, 1))];
    match k.name.to_lowercase().as_str() {
        "undying" => Some(returns(Counter::PlusOne)),
        "persist" => Some(returns(Counter::MinusOne)),
        "exalted" => Some(Triggered {
            event: TriggerEvent::AttacksAlone(Filter(vec![Pred::YouControl])),
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::UntilEndOfTurn {
                    on: On::One(Obj::Triggering),
                    ops: plus_one,
                    per: None,
                }],
            },
            condition: None,
            during: None,
            modes: None,
        }),
        // CR 702.39a: "Whenever this creature attacks, you may choose to
        // have target creature defending player controls block this
        // creature this combat if able. If you do, untap that creature."
        "provoke" => Some(Triggered {
            event: TriggerEvent::Attacks(Filter(vec![Pred::Itself])),
            program: Program {
                targets: vec![TargetSpec::Permanent(Filter(vec![
                    Pred::Is(Prop::Type(CardType::Creature)),
                    Pred::DefendingControls,
                ]))],
                effects: vec![Effect::May(
                    Who::You,
                    vec![
                        Effect::MustBlock {
                            blocker: Obj::Target(0),
                            attacker: Obj::Itself,
                        },
                        Effect::Untap(On::One(Obj::Target(0))),
                    ],
                )],
            },
            condition: None,
            during: None,
            modes: None,
        }),
        // CR 702.191a: "Whenever you cast a spell, if this permanent is a
        // creature and the amount of mana spent to cast that spell is
        // greater than this creature's power or this creature's
        // toughness, put a +1/+1 counter on this creature."
        "increment" if k.param.is_none() => Some(Triggered {
            event: TriggerEvent::Casts {
                by: CastBy::You,
                spells: CardFilter(vec![Filter::default()]),
                targeting: None,
                from_graveyard: false,
                nth: None,
                spent: true,
            },
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::PutCounters {
                    on: On::One(Obj::Itself),
                    counter: Counter::PlusOne,
                    n: Amount::N(1),
                }],
            },
            condition: Some(Intervening::Increment),
            during: None,
            modes: None,
        }),
        "training" => Some(Triggered {
            event: TriggerEvent::Trains,
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::PutCounters {
                    on: On::One(Obj::Itself),
                    counter: Counter::PlusOne,
                    n: Amount::N(1),
                }],
            },
            condition: None,
            during: None,
            modes: None,
        }),
        "prowess" => Some(Triggered {
            event: TriggerEvent::Casts {
                by: CastBy::You,
                spells: CardFilter(vec![Filter(vec![Pred::IsNot(Prop::Type(
                    CardType::Creature,
                ))])]),
                targeting: None,
                from_graveyard: false,
                nth: None,
                spent: false,
            },
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::UntilEndOfTurn {
                    on: On::One(Obj::Itself),
                    ops: plus_one,
                    per: None,
                }],
            },
            condition: None,
            during: None,
            modes: None,
        }),
        _ => None,
    }
}

/// "this creature", "another Human you control", "a creature": what an
/// enters trigger matches, read from its source.
/// "this creature and at least two other creatures" as attackers
/// ([self-and-another]); `None` for any other objects.
fn beside(o: &Objects) -> Option<Result<TriggerEvent, String>> {
    let Quant::SelfAndAtLeast { me, n } = &o.quant else {
        return None;
    };
    Some(
        match (
            me.quant == Quant::SelfRef && me.filter == i::Filter::default(),
            n,
        ) {
            (true, i::Amount::N(n)) => objects(&Objects {
                quant: Quant::All,
                filter: o.filter.clone(),
            })
            .map(|filter| TriggerEvent::AttacksBeside { filter, n: *n }),
            _ => Err(format!("attacking beside {}", short(&o.quant))),
        },
    )
}

/// The permanent a trigger on attacking, becoming tapped or being dealt
/// damage watches: as `entering` reads it, or "equipped creature" or
/// "enchanted creature", whatever the trigger's permanent is attached to
/// just after the event (CR 301.5f, 303.4m, 508.2a, 603.10): as the
/// attackers are declared, the permanent taps or the damage is dealt.
fn watched(o: &Objects) -> Result<Filter, String> {
    match o.quant {
        Quant::Enchanted | Quant::Equipped => objects(o),
        _ => entering(o),
    }
}

/// Whether a predicate reads power or toughness, alone or among
/// alternatives ("with power or toughness 1 or less"), which layer 7
/// changes.
fn reads_pt(p: &Pred) -> bool {
    match p {
        Pred::Pt(..) => true,
        Pred::AnyOf(fs) => fs.iter().any(|f| f.0.iter().any(reads_pt)),
        _ => false,
    }
}

fn entering(o: &Objects) -> Result<Filter, String> {
    // Belladonna Took's "Whenever a token you control enters": read of
    // the permanent entered (`TriggerEvent::Enters`, matched by `Seen`).
    let all = |o: &Objects| {
        battlefield_objects(&Objects {
            quant: Quant::All,
            filter: o.filter.clone(),
        })
    };
    match o.quant {
        Quant::SelfRef if o.filter == i::Filter::default() => Ok(Filter(vec![Pred::Itself])),
        Quant::Another => {
            let mut f = all(o)?;
            f.0.insert(0, Pred::Other);
            Ok(f)
        }
        Quant::One => all(o),
        ref q => Err(format!("an enters trigger on {}", short(q))),
    }
}

/// The binders and target slots of the ability being lowered.
struct Scope<'a> {
    /// The `Let`'s binders, outermost first.
    bind: &'a [Objects],
    /// The slot each target binder became, by binder.
    bound: Vec<Option<usize>>,
    /// The one target player the ability names: "target player … that
    /// player".
    player: Option<usize>,
    /// Whether the trigger event has an amount "that much" names.
    amount: bool,
    /// Whether the instructions being lowered are a "may"'s, followed
    /// only if its player chose to.
    in_may: bool,
    /// Whether they are a spell's, whose division of damage is announced
    /// as it is cast (CR 601.2d), and whether one divides it already.
    spell: bool,
    divides: bool,
    /// Whether they are a spell's delayed trigger's, which resolves as a
    /// trigger with no record of the mana spent to cast the spell.
    delayed: bool,
    /// Whether the instructions are a triggered ability's that functions
    /// only while its card is exiled (`Triggered::from_exile`), so "this
    /// card" is the card in exile.
    in_exile: bool,
    /// Whether the trigger event names a player, a spell's caster, whom
    /// "that player" names.
    caster: bool,
    /// The binder of the object the trigger event names, whose
    /// controller is the event's player: the spell whose target the
    /// trigger's permanent became, "that spell", or the source that dealt
    /// it damage, "that source".
    event_object: Option<usize>,
    /// The binder of the permanent the trigger event names and the
    /// triggered ability is put on the stack with, Thoughtweft Imbuer's
    /// "it" of "a creature you control attacks alone, it gets +X/+X":
    /// that creature (`Obj::Triggering`). Set only for an event whose
    /// triggering object the engine records.
    triggering: Option<usize>,
    /// The `Let` binder of South Wind Avatar's "whenever another creature
    /// you control dies, you gain life equal to its toughness": the
    /// creature that died, which the engine records as the trigger's
    /// object. Unlike `triggering`, only its characteristics are read of
    /// it, as it last existed (CR 608.2h). An instruction on the card it
    /// became, which the ability finds in the graveyard it went to (CR
    /// 603.6c), is refused, as any other reference to this binder is.
    died: Option<usize>,
    /// The binder of the spell whose casting is the trigger event.
    cast_spell: Option<usize>,
    /// Whether the instructions read the mana spent to cast that spell,
    /// or its mana value: the trigger records only one as its amount.
    reads_spent: std::cell::Cell<bool>,
    reads_mana_value: std::cell::Cell<bool>,
    program: Program,
    /// The `With` binders in scope, outermost first: the slot each binds,
    /// or `None` for one nothing the engine runs reads.
    withs: Vec<Option<Slot>>,
    /// Slots made so far.
    slots: usize,
    /// Whether an instruction has been lowered before this one, whose
    /// count "that many" could name instead of the event's amount (Book
    /// Devourer's "discard all the cards in your hand. If you do, draw
    /// that many cards").
    after_instruction: bool,
    /// The slot a `Made` binder waits for its introducing instruction to
    /// fill.
    made: Option<Slot>,
    /// The slots holding the permanents an instruction made, as objects.
    made_objects: BTreeSet<Slot>,
    /// Of those, the ones a mass instruction matched rather than made,
    /// with the filter it matched them by, which "those creatures" may
    /// say again.
    mass: BTreeMap<Slot, i::Filter>,
    /// Whose library each slot's cards came from, and the slot a choice
    /// among cards chose from.
    whose: BTreeMap<Slot, Who>,
    among: BTreeMap<Slot, Slot>,
    /// The most cards a slot can hold, where an instruction fixes it.
    sizes: BTreeMap<Slot, u32>,
    /// The slots a search fills with up to a number of cards counted as
    /// it resolves.
    counted_search: BTreeMap<Slot, Amount>,
    /// The slots whose cards were chosen from a hand, not a library.
    in_hand: BTreeSet<Slot>,
    /// The slots whose cards were milled, or chosen from among cards
    /// milled: in a graveyard, which only an instruction that knows it
    /// reads.
    in_graveyard: BTreeSet<Slot>,
    /// The binder of a card `with` lowers next is chosen, not offered:
    /// "put a land card from among them into your hand", no "may".
    choose_one: bool,
    /// What a search looks for, by the slot of the card it finds, and
    /// where an instruction after puts that card.
    described: BTreeMap<Slot, (Objects, Goes)>,
    /// The described slots a search finds a card for.
    searched: BTreeSet<Slot>,
    /// The slots of cards put onto the battlefield from a hand, with what
    /// the binder said of them, which "the creature" may say again.
    entered: BTreeMap<Slot, i::Filter>,
    /// The slots whose cards an instruction after the search reveals.
    revealing: BTreeSet<Slot>,
    /// The slots of cards looked at, which a reveal shows everyone.
    looked: BTreeSet<Slot>,
    /// The slot the last cards revealed are bound to, "revealed this
    /// way".
    revealed: Option<Slot>,
    /// Whether an instruction before has chosen a card name, "that name".
    named: bool,
    /// What X is, "where X is the number of Goblins on the battlefield".
    x: Option<Amount>,
    /// The slot the cards an instruction before discarded are bound to,
    /// "discarded this way".
    discarded: Option<Slot>,
    /// The slot of the card chosen from among others whose "may", taken,
    /// puts it into your hand, and `hand_puts` just after: what "if you
    /// put a card into your hand this way" counts, none chosen the "may"
    /// declined.
    put_in_hand: Option<(Slot, u32)>,
    /// How many instructions lowered so far put cards into a hand. "This
    /// way" names the one that did only while there is one.
    hand_puts: u32,
    /// The slots of permanents an instruction sacrifices, "the sacrificed
    /// creature", with what its binder said they are.
    sacrificing: BTreeMap<Slot, i::Filter>,
    /// The slot the cards an instruction before exiled from the top of a
    /// library, or from a graveyard, are bound to, "exiled this way".
    exiled: Option<Slot>,
    /// The target permanents an instruction before exiled, each by its
    /// target slot with the slot the card it became in exile is bound
    /// to, which "return that card" reads (CR 400.7j).
    flickered: Vec<(usize, Slot)>,
    /// In a delayed trigger's scope, the binders of the ability that
    /// created it whose target an exile there bound the card of, by
    /// binder, which its "return that card" names (CR 603.7c).
    flickered_binders: BTreeMap<usize, Slot>,
    /// The slot the card this ability's own source became in exile is
    /// bound to, as an instruction before exiled it, which "return it"
    /// reads (CR 400.7j).
    exiled_itself: Option<Slot>,
    /// How many instructions before exiled anything: past one, "exiled
    /// this way" could mean any of them, and only one is bound.
    exiles: u32,
    /// The cards an instruction before separated into two piles, and the
    /// slot of the first pile, which "one pile" chooses between.
    piles: Option<(Slot, Slot)>,
    /// Whether a cost sets these instructions' X (CR 107.3a): a spell's,
    /// or an activated ability's with {X} in its activation cost.
    cost_x: bool,
    /// Whether these are a "when you cycle this card" trigger's, whose X
    /// is the one announced for its cycling cost (CR 107.3e).
    cycled_x: bool,
    /// The ability is its own enters trigger, whose X is the one its
    /// spell was cast with (CR 107.3m).
    spell_x: bool,
    /// Whether these are a permanent's own dies trigger's, whose "it" is
    /// the card it became in its owner's graveyard (CR 400.7e), and
    /// whether an instruction before has exiled that card, the one "return
    /// this card" then returns from exile.
    own_death: bool,
    exiled_died: bool,
    /// The `Let` binder an activated ability's cost sacrifices or taps,
    /// "Sacrifice a creature", "Tap another untapped creature you control",
    /// which "the sacrificed creature", "the tapped creature" names: the
    /// binder, and `Obj::Sacrificed` or `Obj::Tapped`.
    paid: Option<(usize, Obj)>,
    /// Whether an instruction before has paid any amount of {E}, which
    /// "that much" and "the amount of {E} paid this way" read.
    energy_paid: bool,
    /// Whether an instruction before has flipped a coin, which "if you
    /// win the flip" reads.
    flipped: bool,
}

impl<'a> Scope<'a> {
    fn new(bind: &'a [Objects]) -> Scope<'a> {
        Scope {
            bind,
            bound: vec![None; bind.len()],
            player: None,
            amount: false,
            in_may: false,
            spell: false,
            divides: false,
            delayed: false,
            in_exile: false,
            caster: false,
            event_object: None,
            triggering: None,
            died: None,
            cast_spell: None,
            reads_spent: std::cell::Cell::new(false),
            reads_mana_value: std::cell::Cell::new(false),
            program: Program::default(),
            withs: Vec::new(),
            slots: 0,
            after_instruction: false,
            made: None,
            made_objects: BTreeSet::new(),
            mass: BTreeMap::new(),
            whose: BTreeMap::new(),
            among: BTreeMap::new(),
            sizes: BTreeMap::new(),
            counted_search: BTreeMap::new(),
            in_hand: BTreeSet::new(),
            in_graveyard: BTreeSet::new(),
            choose_one: false,
            described: BTreeMap::new(),
            entered: BTreeMap::new(),
            searched: BTreeSet::new(),
            revealing: BTreeSet::new(),
            looked: BTreeSet::new(),
            revealed: None,
            named: false,
            x: None,
            discarded: None,
            put_in_hand: None,
            hand_puts: 0,
            sacrificing: BTreeMap::new(),
            exiled: None,
            flickered: Vec::new(),
            flickered_binders: BTreeMap::new(),
            exiled_itself: None,
            exiles: 0,
            piles: None,
            cost_x: false,
            cycled_x: false,
            spell_x: false,
            own_death: false,
            exiled_died: false,
            paid: None,
            energy_paid: false,
            flipped: false,
        }
    }

    /// The slots of one word "target" naming as many as `most` of a kind
    /// (CR 115.3, 601.2c): the first `least` required, the rest each up to
    /// one (CR 115.6).
    fn slots_of_word(&mut self, spec: TargetSpec, least: u32, most: u32) -> Vec<usize> {
        let word = self.program.targets.len();
        (0..most)
            .map(|j| {
                let spec = TargetSpec::OfWord {
                    spec: Box::new(spec.clone()),
                    word,
                };
                self.slot(if j < least {
                    spec
                } else {
                    TargetSpec::UpToOne(Box::new(spec))
                })
            })
            .collect()
    }

    /// "Up to two target creatures and/or planeswalkers": the slots of a
    /// word "target" naming more than one permanent (`several`), each up
    /// to one. Cards in a graveyard so are refused, and so is an exact
    /// "two target creatures": whether two distinct objects can be chosen
    /// (CR 601.2c, 603.3d) is no one slot's legal list, which is all that
    /// whether it can be cast or put on the stack reads.
    fn several_targets(&mut self, o: &Objects) -> Result<Vec<usize>, String> {
        let Some((k, up_to)) = several(o) else {
            return Err("one target read as several".into());
        };
        if !up_to {
            return Err("exactly some target permanents".into());
        }
        if graveyard_card(o).is_some() {
            return Err("several target cards in a graveyard".into());
        }
        let spec = self.permanent_target(o)?;
        Ok(self.slots_of_word(spec, 0, k))
    }

    fn new_slot(&mut self) -> Slot {
        self.slots += 1;
        Slot(self.slots - 1)
    }

    /// The slot an introducing instruction fills: the `Made` binder
    /// waiting for it, or one nothing reads.
    fn made(&mut self) -> Slot {
        match self.made.take() {
            Some(s) => s,
            None => self.new_slot(),
        }
    }

    /// The slot of permanents an instruction made that a reference names,
    /// "those tokens", "them": `None` if it names none. Its filter may say
    /// only what they are, tokens.
    fn made_by(&self, o: &Objects) -> Option<Result<Slot, String>> {
        let (Quant::Introduced(i) | Quant::Bound(i)) = o.quant else {
            return None;
        };
        let slot = match self.found(i.into())? {
            Ok(s) if self.made_objects.contains(&s) => s,
            _ => return None,
        };
        if let Some(matched) = self.mass.get(&slot) {
            return Some(if restates_filter(&o.filter, matched) {
                Ok(slot)
            } else {
                Err("the permanents an instruction matched, filtered".into())
            });
        }
        let tokens = i::Filter {
            kind: Some(i::Noun::Token),
            ..i::Filter::default()
        };
        Some(if o.filter == i::Filter::default() || o.filter == tokens {
            Ok(slot)
        } else {
            Err("the permanents an instruction made, filtered".into())
        })
    }

    /// The `With` binder a reference names, if it names one.
    /// The `Let` binder a reference names, past the `With` binders in
    /// scope, which are nearer: `None` for one of those or none at all.
    fn let_binder(&self, o: &Objects) -> Option<usize> {
        match o.quant {
            Quant::Bound(i) | Quant::Introduced(i) => {
                let i = (i as usize).checked_sub(self.withs.len())?;
                self.bind.len().checked_sub(1 + i)
            }
            _ => None,
        }
    }

    /// Whether a reference names the spell whose casting is the trigger
    /// event, "that spell" or "it", saying nothing more of it.
    fn is_cast_spell(&self, o: &Objects) -> bool {
        let Some(b) = self.cast_spell.filter(|b| self.let_binder(o) == Some(*b)) else {
            return false;
        };
        // "That spell": its noun, the binder's.
        let that_spell = o.filter
            == i::Filter {
                kind: self.bind[b].filter.kind.clone(),
                ..i::Filter::default()
            };
        that_spell || self.restates(o)
    }

    /// What an "if" or an "instead" asks as it is followed (`check`), and
    /// Opus's "if five or more mana was spent to cast that spell" of the
    /// spell cast, which the trigger then records (`reads_spent`).
    fn check(&self, cond: &i::Condition) -> Option<Check> {
        match cond {
            i::Condition::AmountIs {
                n: i::Amount::ManaSpentToCast(o),
                op,
                value: i::Amount::N(v),
            } if self.is_cast_spell(o) => {
                let count = count_of(*op, *v).ok()?;
                self.reads_spent.set(true);
                Some(Check::ManaSpent(count))
            }
            c => check(c),
        }
    }

    /// Whether a reference's filter only restates its `Let` binder's:
    /// Choking Sands' "that land" of a "target non-Swamp land", each word
    /// of it in every alternative the binder has. A filter saying more
    /// narrows what it names, and isn't this.
    fn restates(&self, o: &Objects) -> bool {
        if o.filter == i::Filter::default() {
            return true;
        }
        self.let_binder(o)
            .is_some_and(|b| restates_filter(&o.filter, &self.bind[b].filter))
    }

    fn found(&self, i: u32) -> Option<Result<Slot, String>> {
        // Every reader but the two that move them from a graveyard
        // would look for them in a library, where they no longer are.
        self.found_milled(i).map(|s| {
            s.and_then(|s| {
                if self.in_graveyard.contains(&s) {
                    Err("cards milled read as found in a library".into())
                } else {
                    Ok(s)
                }
            })
        })
    }

    /// Whether a card chosen "from among" cards found is lowered as a
    /// binder of its own and then moved `to`: into your hand from any of
    /// them, onto the top of your library or the battlefield only from
    /// cards milled (Lluwen's "from among the milled cards on top of your
    /// library", Bind to Life's "from among them onto the battlefield",
    /// one card).
    fn chosen_to(&self, what: &Objects, to: &i::Zone) -> bool {
        match to {
            i::Zone::Hand(i::Player::You) => true,
            // One card: which of several entered is no line's to say.
            i::Zone::Battlefield if what.quant != Quant::One => false,
            i::Zone::TopOfLibrary(i::Player::You) | i::Zone::Battlefield => {
                matches!(what.filter.posts.as_slice(), [Post::FromAmong(among)]
                    if matches!(among.quant, Quant::Bound(i) | Quant::Introduced(i)
                        if matches!(self.found_milled(i.into()),
                            Some(Ok(slot)) if self.in_graveyard.contains(&slot))))
            }
            _ => false,
        }
    }

    /// As `found`, a slot of milled cards too.
    fn found_milled(&self, i: u32) -> Option<Result<Slot, String>> {
        let i = i as usize;
        (i < self.withs.len()).then(|| {
            self.withs[self.withs.len() - 1 - i]
                .ok_or_else(|| "a reference to an object the engine doesn't bind".into())
        })
    }

    /// As `cards`, "them" of cards milled too, with the zone the cards
    /// are in: a graveyard for those.
    fn found_cards(&self, o: &Objects) -> Result<(Cards, FoundIn), String> {
        if let Quant::Bound(i) | Quant::Introduced(i) = o.quant {
            if let Some(Ok(slot)) = self.found_milled(i.into()) {
                if self.in_graveyard.contains(&slot) {
                    return Ok((Cards::Bound(slot), FoundIn::Graveyard));
                }
            }
        }
        // Cantankerous Keepers's "put all Elf cards from among them into
        // your hand": those of the cards milled the filter matches.
        if let (Quant::All, [Post::FromAmong(among)]) = (&o.quant, o.filter.posts.as_slice()) {
            if let Quant::Bound(i) | Quant::Introduced(i) = among.quant {
                if let Some(Ok(from)) = self.found_milled(i.into()) {
                    if self.in_graveyard.contains(&from) {
                        let filter = card_filter(&Objects {
                            quant: Quant::One,
                            filter: i::Filter {
                                posts: Vec::new(),
                                ..o.filter.clone()
                            },
                        })?;
                        return Ok((Cards::Matching { from, filter }, FoundIn::Graveyard));
                    }
                }
            }
        }
        let cards = self.cards(o)?;
        let from = match &cards {
            Cards::Bound(slot) if self.in_hand.contains(slot) => FoundIn::Hand,
            _ => FoundIn::Library,
        };
        Ok((cards, from))
    }

    /// "That card", "them", "the rest": cards found as the ability
    /// resolves.
    fn cards(&self, o: &Objects) -> Result<Cards, String> {
        if self.made_by(o).is_some() {
            return Err("a card of the permanents an instruction made".into());
        }
        match o.quant {
            Quant::Bound(i) | Quant::Introduced(i) => match self.found(i.into()) {
                // A permanent now, which no instruction reads or moves
                // as a card of the zone it was chosen from.
                Some(Ok(slot)) if self.entered.contains_key(&slot) => {
                    Err("a card put onto the battlefield, read or moved as a card".into())
                }
                Some(slot) => Ok(Cards::Bound(slot?)),
                None => Err("a card bound as the ability was put on the stack".into()),
            },
            // "the rest" of cards found and not chosen among, which are
            // those still where they were found: an instruction before
            // it moved the others (Goblin Ringleader's).
            Quant::Rest { of } => {
                let of = self.found(of.into()).ok_or("the rest of nothing found")??;
                match self.among.get(&of) {
                    Some(from) => Ok(Cards::Rest { of, from: *from }),
                    None => Ok(Cards::Bound(of)),
                }
            }
            // Gamekeeper's "all other cards revealed this way", said of the
            // card found among them: "the rest", in other words.
            Quant::All
                if o.filter.kind == Some(i::Noun::Card)
                    && o.filter.or.is_none()
                    && o.filter.posts == [Post::Marked(i::Marked::Revealed)]
                    && matches!(o.filter.alts.as_slice(), [alt] if matches!(alt.as_slice(),
                        [i::Adj::OtherThan(that)] if matches!(that.quant, Quant::Bound(_))
                            && that.filter == i::Filter::default())) =>
            {
                let [alt] = o.filter.alts.as_slice() else {
                    unreachable!("matched")
                };
                let [i::Adj::OtherThan(that)] = alt.as_slice() else {
                    unreachable!("matched")
                };
                let Quant::Bound(i) = that.quant else {
                    unreachable!("matched")
                };
                let of = self.found(i.into()).ok_or("the rest of nothing found")??;
                match self.among.get(&of) {
                    Some(from) => Ok(Cards::Rest { of, from: *from }),
                    None => Err("cards revealed other than one not found among them".into()),
                }
            }
            // "all Goblin cards revealed this way": of the innermost cards
            // found.
            Quant::All
                if matches!(
                    o.filter.posts.as_slice(),
                    [Post::Marked(i::Marked::Revealed)]
                ) =>
            {
                let from = self
                    .withs
                    .last()
                    .copied()
                    .flatten()
                    .ok_or("cards revealed by nothing the engine binds")?;
                let filter = card_filter(&Objects {
                    quant: Quant::One,
                    filter: i::Filter {
                        posts: Vec::new(),
                        ..o.filter.clone()
                    },
                })?;
                Ok(Cards::Matching { from, filter })
            }
            ref q => Err(format!("cards {}", short(q))),
        }
    }

    /// The player whose library a revealing or looking instruction reads.
    fn library_of(&mut self, who: &i::Player, whose: &i::Player) -> Result<Who, String> {
        match (who, whose) {
            (i::Player::You, i::Player::You) => Ok(Who::You),
            (i::Player::You, p @ i::Player::Target) => self.who(p),
            (i::Player::DefendingPlayer, i::Player::That) => Ok(Who::Defending),
            _ => Err(format!(
                "a library of {} looked at by {}",
                short(whose),
                short(who)
            )),
        }
    }

    /// The slot of the card a target permanent became as an instruction
    /// before exiled it, if `o` is "that card" naming it again and nothing
    /// more.
    fn flickered_card(&self, o: &Objects) -> Option<Slot> {
        let (Quant::Introduced(i) | Quant::Bound(i)) = o.quant else {
            return None;
        };
        if o.filter.alts.iter().any(|a| !a.is_empty())
            || !o.filter.posts.is_empty()
            || o.filter.or.is_some()
            || !matches!(o.filter.kind, None | Some(i::Noun::Card))
        {
            return None;
        }
        let i = (i as usize).checked_sub(self.withs.len())?;
        let b = self.bind.len().checked_sub(1 + i)?;
        if let Some(into) = self.flickered_binders.get(&b) {
            return Some(*into);
        }
        let s = self.bound[b]?;
        self.flickered
            .iter()
            .find(|(t, _)| *t == s)
            .map(|(_, into)| *into)
    }

    fn slot(&mut self, spec: TargetSpec) -> usize {
        self.program.targets.push(spec);
        self.program.targets.len() - 1
    }

    /// The object whose power or toughness an amount reads: as `obj`
    /// lowers it, or the creature whose dying triggered the ability
    /// (`died`), said again as "it" or "that creature".
    fn read_of(&mut self, o: &Objects) -> Result<Obj, String> {
        let restated = o.filter == i::Filter::default()
            || matches!(&o.filter, i::Filter { alts, kind: None, posts, or: None }
                if posts.is_empty()
                    && matches!(alts.as_slice(), [a] if matches!(a.as_slice(), [i::Adj::Type(_)])));
        match o.quant {
            Quant::Introduced(i) | Quant::Bound(i)
                if self.died.is_some()
                    && restated
                    && (i as usize)
                        .checked_sub(self.withs.len())
                        .and_then(|i| self.bind.len().checked_sub(1 + i))
                        == self.died =>
            {
                Ok(Obj::Triggering)
            }
            _ => self.obj(o),
        }
    }

    /// A target binder's slot, made the first time it is named. The
    /// is how many `With` binders are in scope inside the `Let`'s.
    fn binder(&mut self, i: u32) -> Result<usize, String> {
        let i = (i as usize)
            .checked_sub(self.withs.len())
            .ok_or("a reference to an object found as it resolves")?;
        let b = self
            .bind
            .len()
            .checked_sub(1 + i)
            .ok_or("a reference out of scope")?;
        if let Some(s) = self.bound[b] {
            if matches!(self.program.targets[s], TargetSpec::GraveyardCard { .. }) {
                return Err("a target card in a graveyard read as a permanent".into());
            }
            return Ok(s);
        }
        let o = &self.bind[b];
        let spec = match o.quant {
            Quant::Target {
                n: i::Amount::N(1),
                up_to: false,
            } if o.filter.kind == Some(i::Noun::Spell) => TargetSpec::Spell(spell_filter(o)?),
            Quant::Target {
                n: i::Amount::N(1),
                up_to: false,
            } => self.permanent_target(o)?,
            // Ty Lee's "tap up to one target creature. It doesn't untap
            // …": a slot left empty is no object (CR 115.6), which each
            // later "it" reads as an illegal target is read (CR 608.2b):
            // an instruction on it does nothing. An amount of it is
            // refused, not read as 0: which part of the effect "won't
            // happen" without it is the engine's to find, and it doesn't.
            Quant::Target {
                n: i::Amount::N(1),
                up_to: true,
            } if o.filter.kind != Some(i::Noun::Spell) => {
                if graveyard_card(o).is_some() {
                    return Err("a binder of up to one target card in a graveyard".into());
                }
                TargetSpec::UpToOne(Box::new(self.permanent_target(o)?))
            }
            // Little Bear's "untap another target creature you control.
            // If that creature is a Bear, …".
            Quant::OtherTarget {
                n: i::Amount::N(1),
                up_to,
                than: i::OtherThan::Source,
            } => {
                let spec = self.other_target(o)?;
                if up_to {
                    TargetSpec::UpToOne(Box::new(spec))
                } else {
                    spec
                }
            }
            ref q => return Err(format!("a binder of {}", short(q))),
        };
        let s = self.slot(spec);
        self.bound[b] = Some(s);
        Ok(s)
    }

    /// The slot of a target binder that is a card in a graveyard
    /// ("target creature card from a graveyard"), made the first time it
    /// is named; `None` if the reference names something else. Only the
    /// instructions that read a card there use it: any other refuses it
    /// in `binder`.
    fn graveyard_binder(&mut self, o: &Objects) -> Option<Result<usize, String>> {
        let (Quant::Introduced(i) | Quant::Bound(i)) = o.quant else {
            return None;
        };
        if o.filter.alts.iter().any(|a| !a.is_empty())
            || !o.filter.posts.is_empty()
            || self.found(i.into()).is_some()
        {
            return None;
        }
        let i = (i as usize).checked_sub(self.withs.len())?;
        let b = self.bind.len().checked_sub(1 + i)?;
        if let Some(s) = self.bound[b] {
            return matches!(self.program.targets[s], TargetSpec::GraveyardCard { .. })
                .then_some(Ok(s));
        }
        let bound = &self.bind[b];
        if bound.quant
            != (Quant::Target {
                n: i::Amount::N(1),
                up_to: false,
            })
        {
            return None;
        }
        let spec = match graveyard_card(bound)? {
            Ok(spec) => spec,
            Err(e) => return Some(Err(e)),
        };
        let s = self.slot(spec);
        self.bound[b] = Some(s);
        Some(Ok(s))
    }

    /// "Target nonland permanent", or Repeal's "target nonland permanent
    /// with mana value X": the X announced for the {X} in the spell's or
    /// ability's cost (CR 107.3a), which comes before its targets (CR
    /// 601.2b–c, 602.2b). Text with no such cost has no X to read here.
    fn permanent_target(&self, o: &Objects) -> Result<TargetSpec, String> {
        // Broken Wings's "target artifact, enchantment, or creature with
        // flying": a second kind of permanent the same slot may hold, said
        // with words of its own. Each kind is read as a target of its own
        // and the permanent matches either, checked as the target is chosen
        // and again as it resolves (CR 601.2c, 608.2b).
        if let Some(other) = &o.filter.or {
            let kinds = [
                Objects {
                    quant: o.quant.clone(),
                    filter: i::Filter {
                        or: None,
                        ..o.filter.clone()
                    },
                },
                Objects {
                    quant: o.quant.clone(),
                    filter: (**other).clone(),
                },
            ];
            let each = kinds
                .iter()
                .map(|k| match self.permanent_target(k)? {
                    TargetSpec::Permanent(f) => Ok(f),
                    _ => Err("a target of two kinds, one with a mana value of X".into()),
                })
                .collect::<Result<Vec<_>, String>>()?;
            return Ok(TargetSpec::Permanent(Filter(vec![Pred::AnyOf(each)])));
        }
        // "with no counters on it" (Heartless Act): counters aren't
        // characteristics (CR 109.3), so the filter `objects` reads can't
        // say them; a target reads them from the battlefield as it is
        // chosen and checked again (CR 601.2c, 608.2b), as `on` does.
        let (o, counted) = peel_counters(o)?;
        // Deadly Riposte's "target tapped creature": its status (CR
        // 110.5), read from the battlefield the same way. Of one
        // alternative, which `target_filter` takes whole; Radiant Strike's
        // "target artifact or tapped creature" says it of one of several,
        // each then a filter of its own, with what is said after the noun
        // ("you control") read of them all.
        let (bare, peeled) = peel_tapped(&o);
        let (o, peeled, alts) = match o.filter.alts.len() {
            1 => (bare, peeled, None),
            _ if peeled.iter().all(Vec::is_empty) => (o, Vec::new(), None),
            _ => {
                let each = bare
                    .filter
                    .alts
                    .iter()
                    .zip(peeled)
                    .map(|(alt, status)| {
                        let mut f = target_filter(&Objects {
                            quant: Quant::All,
                            filter: i::Filter {
                                alts: vec![alt.clone()],
                                kind: bare.filter.kind.clone(),
                                ..i::Filter::default()
                            },
                        })?;
                        f.0.extend(status);
                        Ok(f)
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let rest = Objects {
                    filter: i::Filter {
                        alts: vec![vec![]],
                        ..bare.filter.clone()
                    },
                    ..bare
                };
                (rest, Vec::new(), Some(Pred::AnyOf(each)))
            }
        };
        let with_counters = |mut f: Filter| {
            f.0.extend(alts.iter().cloned());
            f.0.extend(counted.iter().cloned().map(Pred::Counter));
            f.0.extend(peeled.iter().flatten().cloned());
            f
        };
        let o = &o;
        let x = o.filter.posts.iter().position(|p| {
            matches!(
                p,
                Post::With(i::Compare {
                    stat: i::Stat::ManaValue,
                    value: i::Amount::X,
                    ..
                })
            )
        });
        let Some(k) = x else {
            return Ok(TargetSpec::Permanent(with_counters(target_filter(o)?)));
        };
        if !self.cost_x {
            return Err("a target with mana value X no cost sets".into());
        }
        let Post::With(i::Compare { op, .. }) = &o.filter.posts[k] else {
            unreachable!("found above")
        };
        let mut rest = o.clone();
        rest.filter.posts.remove(k);
        Ok(TargetSpec::PermanentManaValueX {
            filter: with_counters(target_filter(&rest)?),
            cmp: cmp(*op),
        })
    }

    fn obj(&mut self, o: &Objects) -> Result<Obj, String> {
        if let (Quant::Introduced(i) | Quant::Bound(i), Some((b, paid))) = (&o.quant, self.paid) {
            let named = (*i as usize)
                .checked_sub(self.withs.len())
                .and_then(|i| self.bind.len().checked_sub(1 + i));
            // "The tapped creature": said again as tapped, and as
            // nothing the cost didn't say of it.
            let as_tapped = |f: &i::Filter| {
                f.posts.is_empty()
                    && f.kind.is_none()
                    && f.or.is_none()
                    && f.alts.iter().all(|alt| {
                        alt.contains(&i::Adj::State(i::State::Tapped))
                            && alt.iter().all(|a| {
                                *a == i::Adj::State(i::State::Tapped)
                                    || self.bind[b].filter.alts.iter().any(|had| had.contains(a))
                            })
                    })
            };
            let says = match paid {
                Obj::Sacrificed => matches!(
                    o.filter.posts.as_slice(),
                    [] | [Post::Marked(i::Marked::Sacrificed)]
                ),
                Obj::Tapped => as_tapped(&o.filter),
                _ => unreachable!("a cost pays with a sacrifice or a tap"),
            };
            if named == Some(b) && says {
                return Ok(paid);
            }
        }
        match o.quant {
            Quant::SelfRef if o.filter == i::Filter::default() => Ok(Obj::Itself),
            // "Enchanted creature", "equipped creature", "enchanted
            // permanent", said as nothing more: whatever the permanent is
            // attached to, the word naming it no filter (CR 303.4m,
            // 301.5f). A spell is attached to nothing.
            Quant::Enchanted | Quant::Equipped if self.spell => {
                Err("what a spell is attached to".into())
            }
            Quant::Enchanted | Quant::Equipped
                if o.filter.posts.is_empty()
                    && o.filter.or.is_none()
                    && ((o.filter.kind.is_none()
                        && o.filter.alts == [vec![i::Adj::Type("creature".into())]])
                        || (o.filter.kind == Some(i::Noun::Permanent)
                            && o.filter.alts.is_empty())) =>
            {
                Ok(Obj::Attached)
            }
            // Several, which `on` reads; no one object.
            Quant::Introduced(_) | Quant::Bound(_) if self.made_by(o).is_some() => {
                Err("one of the permanents an instruction made".into())
            }
            Quant::Introduced(i) | Quant::Bound(i) if matches!(self.found(i.into()), Some(Ok(s)) if self.sacrificing.contains_key(&s)) =>
            {
                let Some(Ok(slot)) = self.found(i.into()) else {
                    unreachable!("matched")
                };
                // Said again as sacrificed, or as some of what its binder
                // said ("that creature" of "an attacking creature").
                let restated = matches!(
                    o.filter.posts.as_slice(),
                    [] | [Post::Marked(i::Marked::Sacrificed)]
                ) && o.filter.or.is_none()
                    && o.filter.kind.is_none();
                let binder = self.sacrificing.get(&slot);
                let of_binder = binder.is_some_and(|b| {
                    o.filter
                        .alts
                        .iter()
                        .all(|a| b.alts.iter().any(|had| a.iter().all(|w| had.contains(w))))
                });
                if !restated || !of_binder {
                    return Err("the sacrificed permanent, filtered".into());
                }
                Ok(Obj::SacrificedBy(slot))
            }
            Quant::Introduced(i) | Quant::Bound(i) if self.found(i.into()).is_some() => {
                let slot = self.found(i.into()).expect("found")?;
                // `Obj::Found` is the permanent a found card became; a card
                // still in a hand is none (Salt Vampire's "that player
                // exiles the chosen card").
                if self.in_hand.contains(&slot) {
                    return Err("a card in a hand acted on as a permanent".into());
                }
                Ok(Obj::Found(slot))
            }
            // "It" or "that creature": the trigger's object, said again as
            // nothing more or by one card type, which names it and
            // filters nothing. A reference with other words of its own
            // isn't this arm's.
            Quant::Introduced(i) | Quant::Bound(i)
                if (o.filter == i::Filter::default()
                    || matches!(&o.filter, i::Filter { alts, kind: None, posts, or: None }
                        if posts.is_empty()
                            && matches!(alts.as_slice(), [a] if matches!(a.as_slice(), [i::Adj::Type(_)]))))
                    && self.triggering.is_some()
                    && (i as usize)
                        .checked_sub(self.withs.len())
                        .and_then(|i| self.bind.len().checked_sub(1 + i))
                        == self.triggering =>
            {
                Ok(Obj::Triggering)
            }
            Quant::Introduced(i) | Quant::Bound(i) => Ok(Obj::Target(self.binder(i.into())?)),
            Quant::Target {
                n: i::Amount::N(1),
                up_to,
            } => {
                let spec = match graveyard_card(o) {
                    Some(spec) => spec?,
                    None => self.permanent_target(o)?,
                };
                Ok(Obj::Target(self.slot(if up_to {
                    TargetSpec::UpToOne(Box::new(spec))
                } else {
                    spec
                })))
            }
            // Other than an earlier target (Rally Maneuver, Phantom Blade)
            // is a rule on choosing targets (CR 115.3) not read yet.
            Quant::OtherTarget {
                than: i::OtherThan::EarlierTargets,
                ..
            } => Err("an other target, other than a target before it".into()),
            Quant::OtherTarget {
                n: i::Amount::N(1),
                up_to,
                than: i::OtherThan::Source,
            } => {
                let spec = self.other_target(o)?;
                Ok(Obj::Target(self.slot(if up_to {
                    TargetSpec::UpToOne(Box::new(spec))
                } else {
                    spec
                })))
            }
            ref q => Err(format!("an object {}", short(q))),
        }
    }

    /// "Another target creature you control" (Loxodon Battle Priest's)
    /// and "up to one other target nonland permanent" (Aang's Iceberg's):
    /// a permanent but the ability's source (CR 113.7), in a triggered or
    /// activated ability naming no target before it, which it might be
    /// other than instead. A spell's is refused by name.
    fn other_target(&self, o: &Objects) -> Result<TargetSpec, String> {
        if !self.program.targets.is_empty() {
            return Err("an other target, other than a target before it".into());
        }
        if self.spell {
            return Err("another target of a spell's".into());
        }
        if graveyard_card(o).is_some() {
            return Err("an other target card in a graveyard".into());
        }
        let mut f = target_filter(o)?;
        f.0.push(Pred::Other);
        Ok(TargetSpec::Permanent(f))
    }

    /// One object, or "each other Human you control", "all creatures":
    /// each permanent a filter matches, read from the ability's source.
    fn on(&mut self, o: &Objects) -> Result<On, String> {
        if matches!(o.quant, Quant::Each | Quant::All | Quant::Plural) {
            let attacked = o
                .filter
                .posts
                .iter()
                .position(|p| matches!(p, Post::Attacked { this_combat: false }));
            if let Some(k) = attacked {
                let mut rest = o.clone();
                rest.filter.posts.remove(k);
                return Ok(On::EachThatAttacked(Box::new(self.on(&rest)?)));
            }
        }
        // "With mana value equal to the number of fuse counters on this
        // artifact": a mana value compared with an amount counted as the
        // instruction is followed, not a number.
        let counted = o.filter.posts.iter().position(|p| {
            matches!(p, Post::With(i::Compare { stat: i::Stat::ManaValue, value, .. })
                if !matches!(value, i::Amount::N(_)))
        });
        // "Creatures you control get +1/+1 until end of turn": a bare
        // plural is each object its filter matches.
        let each = match (&o.quant, counted) {
            (Quant::Each | Quant::All | Quant::Plural, Some(k)) => {
                let Post::With(i::Compare { op, value, .. }) = &o.filter.posts[k] else {
                    unreachable!("found above")
                };
                let mut rest = each_permanent(o);
                rest.filter.posts.remove(k);
                let (rest, counters) = peel_counters(&rest)?;
                (
                    On::EachWithManaValue {
                        filter: objects(&rest)?,
                        cmp: cmp(*op),
                        n: Box::new({
                            unfloored(value)?;
                            self.resolved_amount(value)?
                        }),
                    },
                    counters,
                )
            }
            (Quant::Each | Quant::All | Quant::Plural, None) => {
                let (rest, counters) = peel_counters(&each_permanent(o))?;
                (On::Each(objects(&rest)?), counters)
            }
            _ if several(o).is_some() => return self.several_targets(o).map(On::Targets),
            _ => {
                return match self.made_by(o) {
                    Some(slot) => slot.map(On::Made),
                    // The sacrificed permanent is gone: an instruction
                    // acting on it would find nothing (CR 400.7), so only
                    // what is read of it, as it last existed, lowers.
                    None => match self.obj(o)? {
                        Obj::Sacrificed | Obj::SacrificedBy(_) => {
                            Err("an instruction acting on the sacrificed permanent".into())
                        }
                        // Only what is read of it lowers yet: nothing has
                        // asked to act on it.
                        Obj::Tapped => Err("an instruction acting on the tapped permanent".into()),
                        obj => Ok(On::One(obj)),
                    },
                };
            }
        };
        // Oblivion Stone's "each nonland permanent without a fate counter
        // on it": the counters on each, as the instruction is followed.
        Ok(match each {
            (each, counters) if counters.is_empty() => each,
            (each, counters) => On::EachCounted {
                each: Box::new(each),
                counters,
            },
        })
    }

    /// The cards "exiled this way" names: those the one instruction before
    /// that exiled anything bound.
    fn exiled_this_way(&self) -> Result<Slot, String> {
        if self.exiles > 1 {
            return Err("cards exiled this way by more than one instruction".into());
        }
        Ok(self
            .exiled
            .ok_or("cards exiled by nothing the engine binds")?)
    }

    fn who(&mut self, p: &i::Player) -> Result<Who, String> {
        let opponent = match p {
            i::Player::You => return Ok(Who::You),
            i::Player::Target => false,
            i::Player::TargetOpponent => true,
            // "That player": the target player, when the ability names
            // exactly one player beside its controller.
            i::Player::That if self.caster && self.player.is_none() => return Ok(Who::EventPlayer),
            i::Player::That => {
                return self
                    .player
                    .map(Who::Target)
                    .ok_or_else(|| "Player::That".into())
            }
            i::Player::ControllerOf(o)
                if self.event_object.is_some() && binder(o, self.bind) == self.event_object =>
            {
                return Ok(Who::EventPlayer)
            }
            i::Player::ControllerOf(o) => return Ok(Who::ControllerOf(self.obj(o)?)),
            i::Player::OwnerOf(o) if itself(o) => return Ok(Who::OwnerOfSource),
            other => return Err(format!("Player::{}", short(other))),
        };
        match self.player {
            Some(s) if self.program.targets[s] == TargetSpec::Player { opponent } => {
                Ok(Who::Target(s))
            }
            Some(_) => Err("two kinds of target player".into()),
            None => {
                let s = self.slot(TargetSpec::Player { opponent });
                self.player = Some(s);
                Ok(Who::Target(s))
            }
        }
    }

    fn damage_to(&mut self, to: &[i::Recipient]) -> Result<DamageTo, String> {
        let one_target = |o: &Objects, types: &[&str]| {
            o.filter.kind.is_none()
                && o.filter.posts.is_empty()
                && o.filter.or.is_none()
                && o.filter.alts.len() == types.len()
                && o.filter
                    .alts
                    .iter()
                    .zip(types)
                    .all(|(a, t)| matches!(a.as_slice(), [Adj::Type(x)] if x == t))
        };
        match to {
            [i::Recipient::Objects(o)]
                if o.quant
                    == (Quant::AnyTarget {
                        n: i::Amount::N(1),
                        up_to: false,
                    })
                    && o.filter == i::Filter::default() =>
            {
                Ok(DamageTo::Target(self.slot(TargetSpec::Any)))
            }
            // "any other target" after "this Siege deals": not the
            // ability's own source.
            [i::Recipient::Objects(o)]
                if o.quant
                    == (Quant::AnyOtherTarget {
                        n: i::Amount::N(1),
                        up_to: false,
                        than: i::OtherThan::Source,
                    })
                    && o.filter == i::Filter::default() =>
            {
                Ok(DamageTo::Target(self.slot(TargetSpec::AnyOther)))
            }
            [i::Recipient::Player(i::Player::You)] => Ok(DamageTo::You),
            [i::Recipient::AttackedBy(o)]
                if o.quant == Quant::SelfRef && o.filter == i::Filter::default() =>
            {
                Ok(DamageTo::Attacked)
            }
            [i::Recipient::Player(p)] => match self.who(p)? {
                Who::Target(s) => Ok(DamageTo::Target(s)),
                Who::You => Ok(DamageTo::You),
                Who::EventPlayer => Ok(DamageTo::EventPlayer),
                // A target permanent's, or the trigger's object's (Tetsuko
                // Umezawa, Pursuer's "that creature's controller"), as it
                // is or last existed (CR 608.2h). A spell's (Ionize's "that
                // spell's controller") isn't read so once it leaves the
                // stack, nor a found card's.
                Who::ControllerOf(o) => match o {
                    Obj::Target(s)
                        if matches!(self.program.targets[s], TargetSpec::Permanent(_)) =>
                    {
                        Ok(DamageTo::ControllerOf(o))
                    }
                    Obj::Triggering => Ok(DamageTo::ControllerOf(o)),
                    _ => Err("damage to the controller of other than a target permanent".into()),
                },
                Who::Defending
                | Who::SpellController(_)
                | Who::Gifted
                | Who::OwnerOfSource
                | Who::AnOpponent => {
                    Err("damage to the defending player, a spell's controller or an owner".into())
                }
            },
            [i::Recipient::Or(alts)] => match alts.as_slice() {
                [i::Recipient::Player(i::Player::Target), i::Recipient::Objects(o)]
                    if o.quant
                        == (Quant::Target {
                            n: i::Amount::N(1),
                            up_to: false,
                        })
                        && one_target(o, &["planeswalker"]) =>
                {
                    Ok(DamageTo::Target(
                        self.slot(TargetSpec::PlayerOrPlaneswalker),
                    ))
                }
                _ => Err("damage to one of several kinds of target".into()),
            },
            [i::Recipient::Objects(o)] if matches!(o.quant, Quant::Each | Quant::All) => {
                Ok(DamageTo::Each(objects(o)?))
            }
            [i::Recipient::Objects(o), i::Recipient::Player(p)]
                if matches!(o.quant, Quant::Each | Quant::All) =>
            {
                let players = match p {
                    i::Player::Each => Players::Every,
                    i::Player::EachOpponent => Players::Opponents,
                    other => return Err(format!("damage to each and Player::{}", short(other))),
                };
                Ok(DamageTo::EachAnd {
                    permanents: objects(o)?,
                    players,
                })
            }
            [i::Recipient::Objects(o)] if several(o).is_some() => {
                self.several_targets(o).map(DamageTo::Targets)
            }
            [i::Recipient::Objects(o)] => match self.obj(o)? {
                Obj::Target(s) => Ok(DamageTo::Target(s)),
                Obj::Itself
                | Obj::Triggering
                | Obj::Found(_)
                | Obj::Sacrificed
                | Obj::Tapped
                | Obj::Attached
                | Obj::Made(_)
                | Obj::SacrificedBy(_) => Err(
                    "damage to its own source, what it is attached to, a card found or one a cost paid with"
                        .into(),
                ),
            },
            _ => Err("damage to several recipients".into()),
        }
    }

    /// One effect, or the node it can't lower, counting the instructions
    /// in it that put cards into a hand. What a call nested in it counted
    /// is counted again here, from what it became.
    fn effect(&mut self, e: &i::Effect) -> Result<Vec<Effect>, String> {
        let before = self.hand_puts;
        let out = self.effect_once(e)?;
        self.hand_puts = before + puts_into_hand(&out);
        self.after_instruction = true;
        Ok(out)
    }

    fn effect_once(&mut self, e: &i::Effect) -> Result<Vec<Effect>, String> {
        let n = |a: &i::Amount| match a {
            i::Amount::N(n) => Ok(*n),
            // "Draw two additional cards": two, beside the draw the step
            // already made (CR 504.1).
            i::Amount::Additional(k) => match **k {
                i::Amount::N(n) => Ok(n),
                ref other => Err(format!("an amount of {}", short(other))),
            },
            other => Err(format!("an amount of {}", short(other))),
        };
        // "The top X cards" (Flash of Insight): the X
        // its cost set (CR 107.3a), read as it resolves, or a count, as a
        // draw's is.
        let top_n = |l: &Self, k: &i::Amount| match k {
            i::Amount::CountOf(_) | i::Amount::X => l.resolved_amount(k),
            _ => Ok(Amount::N(n(k)?)),
        };
        let node = || effect_node(e);
        // Fight On!'s "Return up to two target creature cards from your
        // graveyard to your hand": one word "target" naming up to two
        // cards, each slot up to one, no card chosen twice (CR 601.2c,
        // 115.6), and each returned as one target is (CR 608.2b), only
        // from the graveyard of the player whose hand it goes to.
        if let i::Effect::Move {
            what,
            from: None,
            to: i::Zone::Hand(i::Player::You) | i::Zone::OwnersHand,
            tapped: false,
            transformed: false,
            under: None,
            order: None,
        } = e
        {
            if let (Some((k, up_to)), Some(spec)) = (several(what), graveyard_card(what)) {
                if !up_to {
                    return Err("exactly some target cards in a graveyard".into());
                }
                let spec = spec?;
                if !matches!(
                    spec,
                    TargetSpec::GraveyardCard {
                        whose: Graveyards::Of(Whose::Yours),
                        ..
                    }
                ) {
                    return Err("target cards returned to a hand from a graveyard not yours".into());
                }
                return Ok(vec![Effect::FromGraveyardToHand(
                    self.slots_of_word(spec, 0, k),
                )]);
            }
        }
        // Pull Through the Weft's "return up to two target land cards from
        // your graveyard to the battlefield tapped", Leonardo's
        // Technique's "one or two target creature cards": one word
        // "target", the slots past the least each up to one (CR 601.2c,
        // 115.6), the cards put onto the battlefield together.
        if let i::Effect::Move {
            what,
            from: None,
            to: i::Zone::Battlefield,
            tapped,
            transformed: false,
            under: None | Some(i::Player::You),
            order: None,
        } = e
        {
            let word = match &what.quant {
                Quant::Target {
                    n: i::Amount::N(k),
                    up_to: true,
                } if *k > 1 => Some((0, *k)),
                Quant::Target {
                    n: i::Amount::Between(least, most),
                    up_to: false,
                } if *most > 1 => Some((*least, *most)),
                Quant::Target {
                    n: i::Amount::N(k),
                    up_to: false,
                } if *k > 1 => Some((*k, *k)),
                _ => None,
            };
            if let (Some((least, most)), Some(spec)) = (word, graveyard_card(what)) {
                // Whether several distinct cards can be chosen is no one
                // slot's legal list (CR 601.2c), which is all that whether
                // it can be cast reads.
                if least > 1 {
                    return Err("at least two target cards in a graveyard".into());
                }
                let slots = self.slots_of_word(spec?, least, most);
                return Ok(vec![Effect::FromGraveyardToBattlefield {
                    from: GraveyardCards::Targets(slots),
                    tapped: *tapped,
                    into: self.new_slot(),
                }]);
            }
        }
        Ok(vec![match e {
            i::Effect::Draw {
                who: i::Player::Each,
                n: k,
            } => Effect::EachDraws {
                // A count may be each player's own ("draws a card for each
                // creature they control"), which a count made once isn't,
                // so only a printed number runs.
                n: match k {
                    i::Amount::N(k) => *k,
                    other => {
                        return Err(format!("each player drawing an amount of {}", short(other)))
                    }
                },
            },
            i::Effect::Draw { who, n: k } => Effect::Draw {
                who: self.who(who)?,
                n: match k {
                    // April, Reporter of the Weird's "draw that many
                    // cards": the event's amount, which `resolved_amount`
                    // refuses for an event with none.
                    i::Amount::ThatMany => self.resolved_amount(k)?,
                    i::Amount::CountOf(_) | i::Amount::X => self.resolved_amount(k)?,
                    // Prime Speaker Zegana's "draw cards equal to its
                    // power": as it is as the ability resolves, or as it
                    // last existed (CR 608.2h).
                    i::Amount::PowerOf(o) => Amount::PowerOf(self.read_of(o)?),
                    _ => Amount::N(n(k)?),
                },
            },
            // "Mill three cards. You may put a land card from among them
            // …" of each of several players' milled cards: which pile is
            // whose, nothing reads yet.
            i::Effect::Mill {
                who: i::Player::EachOpponent,
                ..
            } if self.made.is_some() => {
                return Err("cards milled by each opponent that a later instruction reads".into())
            }
            // Another player's milled cards, put "into your hand", would
            // go to their owner's (CR 400.3), which no reader says yet.
            i::Effect::Mill { who, .. } if self.made.is_some() && *who != i::Player::You => {
                return Err(format!(
                    "cards milled by Player::{} that a later instruction reads",
                    short(who)
                ))
            }
            i::Effect::Mill {
                who: i::Player::EachOpponent,
                n: k,
            } => Effect::EachOpponentMills(n(k)?),
            i::Effect::Mill { who, n: k } => Effect::Mill {
                who: self.who(who)?,
                n: match k {
                    // Space-Time Anomaly's "equal to your life total".
                    i::Amount::CountOf(_) | i::Amount::X | i::Amount::LifeTotal(i::Player::You) => {
                        self.resolved_amount(k)?
                    }
                    // Altar of Dementia's "equal to the sacrificed
                    // creature's power", as it last existed (CR 608.2h).
                    i::Amount::PowerOf(o) => Amount::PowerOf(self.read_of(o)?),
                    _ => Amount::N(n(k)?),
                },
                // "From among them": the cards milled, bound for what
                // follows, which reads them in their graveyard.
                into: self.made.take().inspect(|s| {
                    self.in_graveyard.insert(*s);
                }),
            },
            // "That player discards that card", of a card chosen from that
            // player's hand: theirs to discard (CR 701.9a).
            i::Effect::Discard { who, what }
                if matches!(what.quant, Quant::Introduced(_) | Quant::Bound(_))
                    && matches!(what.filter.kind, None | Some(i::Noun::Card))
                    && i::Filter {
                        kind: None,
                        ..what.filter.clone()
                    } == i::Filter::default() =>
            {
                let (Quant::Introduced(b) | Quant::Bound(b)) = what.quant else {
                    unreachable!("matched above")
                };
                let Some(slot) = self.found(b.into()) else {
                    return Err("a card discarded that no instruction chose".into());
                };
                let slot = slot?;
                let who = self.who(who)?;
                if !self.in_hand.contains(&slot) || self.whose.get(&slot) != Some(&who) {
                    return Err("a card discarded that isn't in the discarder's hand".into());
                }
                Effect::DiscardFound { who, card: slot }
            }
            i::Effect::Discard { who, what }
                if what.filter.alts.is_empty()
                    && what.filter.kind == Some(i::Noun::Card)
                    && what.filter.or.is_none()
                    && matches!(what.filter.posts.as_slice(), [] | [i::Post::AtRandom]) =>
            {
                let random = !what.filter.posts.is_empty();
                let k = match &what.quant {
                    Quant::One => 1,
                    Quant::N(a) => n(a)?,
                    q => return Err(format!("discarding {}", short(q))),
                };
                let into = self.new_slot();
                self.discarded = Some(into);
                match who {
                    i::Player::EachOpponent => Effect::EachDiscards {
                        whose: Discarding::Opponents,
                        n: k,
                        into,
                        random,
                    },
                    i::Player::Each => Effect::EachDiscards {
                        whose: Discarding::Each,
                        n: k,
                        into,
                        random,
                    },
                    who => Effect::Discard {
                        who: self.who(who)?,
                        n: k,
                        into,
                        random,
                    },
                }
            }
            i::Effect::ExileZone(i::Zone::Graveyard(
                each @ (i::Player::Each | i::Player::EachOpponent),
            )) => {
                let into = self.new_slot();
                self.exiled = Some(into);
                self.exiles += 1;
                Effect::ExileGraveyards {
                    whose: match each {
                        i::Player::Each => Whose::Each,
                        _ => Whose::Opponents,
                    },
                    into,
                }
            }
            i::Effect::ExileZone(i::Zone::Graveyard(who)) => {
                let into = self.new_slot();
                self.exiled = Some(into);
                self.exiles += 1;
                Effect::ExileGraveyard {
                    who: self.who(who)?,
                    into,
                }
            }
            i::Effect::LoseLife {
                who: i::Player::EachOpponent,
                n: k,
            } => Effect::EachLosesLife {
                whose: Whose::Opponents,
                n: match k {
                    // Valley Rotcaller's "each opponent loses X life …,
                    // where X is the number of other Squirrels, Bats,
                    // Lizards, and Rats you control" (CR 608.2h).
                    i::Amount::X if self.x.is_some() => self.resolved_amount(k)?,
                    k => Amount::N(n(k)?),
                },
            },
            i::Effect::LoseLife { who, n: k } => Effect::LoseLife {
                who: self.who(who)?,
                n: match k {
                    i::Amount::ManaValueOf(o) if self.graveyard_binder(o).is_some() => {
                        Amount::TargetCardManaValue(
                            self.graveyard_binder(o).expect("a graveyard binder")?,
                        )
                    }
                    i::Amount::ManaValueOf(o) => match self.cards(o)? {
                        Cards::Bound(slot) => Amount::ManaValueOf(slot),
                        _ => return Err("the mana value of several cards".into()),
                    },
                    // "lose X life, where X is the number of Zombies you
                    // control" (Graveborn Muse).
                    i::Amount::X => self.resolved_amount(k)?,
                    // Vendetta's "You lose life equal to that creature's
                    // toughness": the creature it destroyed, as it last
                    // existed on the battlefield (CR 608.2h).
                    i::Amount::PowerOf(o) => Amount::PowerOf(self.read_of(o)?),
                    i::Amount::ToughnessOf(o) => Amount::ToughnessOf(self.read_of(o)?),
                    k => Amount::N(n(k)?),
                },
            },
            i::Effect::LifeTotalBecomes {
                who: i::Player::Each,
                n: k,
            } => Effect::EachLifeTotalBecomes(each_players_amount(k)?),
            i::Effect::LifeTotalBecomes {
                who,
                n: i::Amount::N(k),
            } => Effect::LifeTotalBecomes {
                who: self.who(who)?,
                n: *k,
            },
            i::Effect::GainLife {
                who: i::Player::EachOpponent,
                n: k,
            } => Effect::EachGainsLife {
                whose: Whose::Opponents,
                n: Amount::N(n(k)?),
            },
            i::Effect::GainLife { who, n: k } => Effect::GainLife {
                who: self.who(who)?,
                n: match k {
                    // Glimmerpost's "you gain 1 life for each Locus on the
                    // battlefield": one gain of as many as are counted as
                    // it resolves (CR 608.2h), Insight's
                    // [for-each-is-the-amount].
                    i::Amount::CountOf(_) | i::Amount::Twice(_) | i::Amount::Thrice(_) => {
                        self.per_count(k)?
                    }
                    i::Amount::PowerOf(o) => Amount::PowerOf(self.read_of(o)?),
                    i::Amount::ToughnessOf(o) => Amount::ToughnessOf(self.read_of(o)?),
                    // "You gain that much life": the event's amount, or
                    // the energy paid, which `resolved_amount` tells apart.
                    i::Amount::ThatMany if self.energy_paid => self.resolved_amount(k)?,
                    i::Amount::ThatMany if self.amount => self.resolved_amount(k)?,
                    // "… and you gain X life, where X is …" (Valley
                    // Rotcaller).
                    i::Amount::X if self.x.is_some() => self.resolved_amount(k)?,
                    k => Amount::N(n(k)?),
                },
            },
            // Tune the Narrative's "You get {E}{E}": always its
            // controller's, Insight naming no player.
            i::Effect::GetEnergy(k) => Effect::GetEnergy {
                who: Who::You,
                n: Amount::N(n(k)?),
            },
            // Forbidden Orchard's "target opponent creates a 1/1 colorless
            // Spirit creature token": the player who creates it owns and
            // controls it (CR 111.2). Stroke of Midnight's "Its controller
            // creates a 1/1 white Human creature token": the controller of
            // the target permanent as it is, or as it last existed once
            // the spell destroyed or exiled it (CR 608.2h). A spell's
            // controller isn't read so once it has left the stack.
            i::Effect::Create { who, n: k, token }
            | i::Effect::CreateNamed {
                who, n: k, token, ..
            } => {
                let given = match e {
                    i::Effect::CreateNamed { name, .. } => Some(name.as_str()),
                    _ => None,
                };
                let who = match self.who(who)? {
                    w @ (Who::You | Who::Target(_)) => w,
                    Who::ControllerOf(o @ Obj::Target(s))
                        if matches!(self.program.targets[s], TargetSpec::Permanent(_)) =>
                    {
                        Who::ControllerOf(o)
                    }
                    _ => return Err(format!("a token created by Player::{}", short(who))),
                };
                let x_by_x = token
                    .pt
                    .is_some_and(|p| p.power == PtPart::X && p.toughness == PtPart::X && !p.signed);
                // CR 508.4: "tapped and attacking" with no one named
                // attacks what its controller chooses; any other recipient
                // is still refused by `token_text`.
                let chosen = token.attacking == Some(i::Recipient::ControllerChooses);
                Effect::Create {
                    who,
                    n: self.resolved_amount(k)?,
                    token: Box::new(named_token_text(
                        &i::Token {
                            pt: if x_by_x { None } else { token.pt },
                            attacking: if chosen {
                                None
                            } else {
                                token.attacking.clone()
                            },
                            ..token.clone()
                        },
                        given,
                    )?),
                    size: if x_by_x {
                        Some(self.resolved_amount(&i::Amount::X)?)
                    } else {
                        None
                    },
                    counters: None,
                    tapped: token.tapped,
                    attacking: if chosen { Attacks::Chosen } else { Attacks::No },
                    into: self.made.take().inspect(|s| {
                        self.made_objects.insert(*s);
                    }),
                }
            }
            // CR 701.16a: "Investigate" means "Create a Clue token." A
            // player or a count said with it isn't read yet.
            i::Effect::Action {
                by: None,
                name,
                n: None,
            } if name == "investigate" => Effect::Create {
                who: Who::You,
                n: Amount::N(1),
                token: Box::new(token_text(&i::Token {
                    tapped: false,
                    pt: None,
                    colors: vec![],
                    types: vec![],
                    keywords: vec![],
                    abilities: vec![],
                    named: Some("Clue".into()),
                    attacking: None,
                })?),
                size: None,
                counters: None,
                tapped: false,
                attacking: Attacks::No,
                into: None,
            },
            // CR 701.53a: "To incubate N, create an Incubator token that
            // enters the battlefield with N +1/+1 counters on it", the
            // double-faced token of CR 701.53b. A player said with it isn't
            // read yet.
            i::Effect::Action {
                by: None,
                name,
                n: Some(k),
            } if name == "incubate" => Effect::Create {
                who: Who::You,
                n: Amount::N(1),
                token: Box::new(incubator_token()),
                size: None,
                counters: Some(match k {
                    i::Amount::X if self.x.is_some() => self.resolved_amount(k)?,
                    i::Amount::N(n) => Amount::N(*n),
                    other => return Err(format!("incubate {}", short(other))),
                }),
                tapped: false,
                attacking: Attacks::No,
                into: None,
            },
            i::Effect::Action {
                by: Some(by),
                name,
                n: k,
            } if name == "connive" => {
                // CR 701.50a, 701.50d: "that permanent's controller draws
                // [N] cards, discards [N] cards, then puts a number of
                // +1/+1 counters on the permanent equal to the number of
                // nonland cards discarded this way". Only this permanent,
                // whose controller is read as it last existed once it has
                // left (CR 701.50b), and which then gets no counters. A
                // target that was never chosen or has become illegal
                // connives not at all, so nothing is drawn (CR 608.2b),
                // which these instructions can't say yet.
                if by.quant != Quant::SelfRef {
                    return Err(format!("connive by {}", short(&by.quant)));
                }
                // "Connive N" (CR 701.50d) is printed only as "connive X"
                // so far, which no instruction here sets.
                let k = match k {
                    None => 1,
                    Some(other) => return Err(format!("connive {}", short(other))),
                };
                let on = self.on(by)?;
                let into = self.new_slot();
                self.discarded = Some(into);
                let conniver = Who::ControllerOf(Obj::Itself);
                return Ok(vec![
                    Effect::Draw {
                        who: conniver,
                        n: Amount::N(k),
                    },
                    Effect::Discard {
                        who: conniver,
                        n: k,
                        into,
                        random: false,
                    },
                    Effect::PutCounters {
                        on,
                        counter: Counter::PlusOne,
                        n: Amount::PerFound {
                            each: 1,
                            slot: into,
                            filter: CardFilter(vec![Filter(vec![Pred::IsNot(Prop::Type(
                                CardType::Land,
                            ))])]),
                        },
                    },
                ]);
            }
            // CR 701.70a: "'Recruit' means 'Draw a card, then discard a
            // card. If you discarded a nonland card this way, create a 1/1
            // white Human Soldier creature token.'" The token is made once
            // for each nonland card discarded, which is that one or none.
            i::Effect::Action {
                by: None,
                name,
                n: None,
            } if name == "recruit" => {
                let into = self.new_slot();
                self.discarded = Some(into);
                return Ok(vec![
                    Effect::Draw {
                        who: Who::You,
                        n: Amount::N(1),
                    },
                    Effect::Discard {
                        who: Who::You,
                        n: 1,
                        into,
                        random: false,
                    },
                    Effect::Create {
                        who: Who::You,
                        n: Amount::PerFound {
                            each: 1,
                            slot: into,
                            filter: CardFilter(vec![Filter(vec![Pred::IsNot(Prop::Type(
                                CardType::Land,
                            ))])]),
                        },
                        token: Box::new(token_text(&i::Token {
                            tapped: false,
                            pt: Some(IPt {
                                power: PtPart::N(1),
                                toughness: PtPart::N(1),
                                signed: false,
                            }),
                            colors: vec![i::Color::White],
                            types: vec!["human".into(), "soldier".into(), "creature".into()],
                            keywords: Vec::new(),
                            abilities: Vec::new(),
                            named: None,
                            attacking: None,
                        })?),
                        size: None,
                        counters: None,
                        tapped: false,
                        attacking: Attacks::No,
                        into: None,
                    },
                ]);
            }
            // CR 701.63a: "To [endure N], that permanent's controller
            // creates an N/N white Spirit creature token unless they put N
            // +1/+1 counters on that permanent." One permanent, the one
            // the instruction names.
            i::Effect::Action {
                by: Some(by),
                name,
                n: Some(k),
            } if name == "endure" => {
                let on = match self.on(by)? {
                    On::One(o) => o,
                    other => return Err(format!("endure by {}", short(&other))),
                };
                let n = match k {
                    i::Amount::N(n) => Amount::N(*n),
                    // "Where X is …", or the X its cost set (Krumar Initiate).
                    i::Amount::X => self.resolved_amount(k)?,
                    other => return Err(format!("endure {}", short(other))),
                };
                Effect::Endure {
                    on,
                    n: n.clone(),
                    otherwise: vec![Effect::Create {
                        who: Who::ControllerOf(on),
                        n: Amount::N(1),
                        token: Box::new(token_text(&i::Token {
                            tapped: false,
                            pt: None,
                            colors: vec![i::Color::White],
                            types: vec!["spirit".into(), "creature".into()],
                            keywords: Vec::new(),
                            abilities: Vec::new(),
                            named: None,
                            attacking: None,
                        })?),
                        size: Some(n),
                        counters: None,
                        tapped: false,
                        attacking: Attacks::No,
                        into: None,
                    }],
                }
            }
            // CR 701.66a: "Target land you control becomes a 0/0 land
            // creature with haste in addition to its other types. Put N
            // +1/+1 counters on it. When that land dies or is put into
            // exile, return it to the battlefield tapped under your
            // control." The target is the keyword's own.
            i::Effect::Action {
                by: None,
                name,
                n: Some(k),
            } if name == "earthbend" => {
                let n = match k {
                    i::Amount::N(n) => Amount::N(*n),
                    i::Amount::X if self.x.is_some() => self.resolved_amount(k)?,
                    other => return Err(format!("earthbend {}", short(other))),
                };
                let land = Objects {
                    quant: Quant::Target {
                        n: i::Amount::N(1),
                        up_to: false,
                    },
                    filter: i::Filter {
                        alts: vec![vec![Adj::Type("land".into())]],
                        kind: None,
                        posts: vec![Post::Controller(i::Player::You)],
                        or: None,
                    },
                };
                let on = On::One(self.obj(&land)?);
                return Ok(vec![
                    Effect::Indefinitely {
                        on: on.clone(),
                        ops: earthbent(),
                    },
                    Effect::PutCounters {
                        on: on.clone(),
                        counter: Counter::PlusOne,
                        n,
                    },
                    Effect::WhenDiesOrExiled {
                        on,
                        effects: vec![Effect::ReturnWhatLeftTapped],
                    },
                ]);
            }
            // CR 701.68a. "The blighted creature" (CR 701.68c) is a
            // reference nothing binds yet, so it is refused where it is
            // read; "blight X" has no count to put.
            i::Effect::Action {
                by: None,
                name,
                n: Some(i::Amount::N(n)),
            } if name == "blight" && *n > 0 => Effect::Blight(*n),
            i::Effect::Action {
                by: None,
                name,
                n: Some(k),
            } if name == "empower jace" => Effect::EmpowerJace {
                n: self.resolved_amount(k)?,
                token: Box::new(jace_token()),
            },
            // CR 701.47c: "the Army you amassed" is the creature chosen,
            // token or not, which no slot binds yet. Refused, not left to
            // the next instruction that makes something.
            i::Effect::Amass { .. } if self.made.is_some() => {
                return Err("the Army amassed, read by a later instruction".into())
            }
            i::Effect::Amass { of, n } => {
                let kind = subtype(of, &BTreeSet::from([CardType::Creature]));
                if !matches!(kind, Subtype::Creature(_)) {
                    return Err(format!("amass of {of}, no creature type"));
                }
                Effect::Amass {
                    of: kind,
                    n: self.resolved_amount(n)?,
                    token: Box::new(army_token(of)?),
                }
            }
            i::Effect::Fight { a, b } => Effect::Fight {
                a: self.obj(a)?,
                b: self.obj(b)?,
            },
            i::Effect::Destroy { what, .. } => Effect::Destroy(self.on(what)?),
            // "Attach up to one target Equipment you control to target
            // attacking creature": a target Equipment, the only kind of
            // object the game attaches; an Aura's rules differ (CR 303.4).
            i::Effect::Attach {
                what,
                to: i::Recipient::Objects(to),
            } if matches!(what.quant, Quant::Target { .. })
                && !what.filter.alts.is_empty()
                && what.filter.alts.iter().all(|alt| {
                    alt.iter().any(
                        |a| matches!(a, Adj::Subtype(s) if s.eq_ignore_ascii_case("equipment")),
                    )
                }) =>
            {
                Effect::Attach {
                    what: self.obj(what)?,
                    to: self.obj(to)?,
                }
            }
            // An Equipment's "When this Equipment enters, attach it to
            // target creature you control": the ability's source, once it
            // is a new object no longer that permanent (CR 400.7), not
            // moved. What it is, Equipment or not, is read as it resolves
            // (CR 701.3b). A spell is no permanent to attach.
            i::Effect::Attach {
                what,
                to: i::Recipient::Objects(to),
            } if itself(what) && !self.spell => {
                if graveyard_card(to).is_some() {
                    return Err("a permanent attached to a card in a graveyard".into());
                }
                // "Create a 1/1 colorless Hero creature token, then attach
                // this Equipment to it" (CR 702.182a): the token it made,
                // as that object (CR 608.2c, 400.7), never one of a set an
                // "each" matched.
                let to = match self.made_by(to) {
                    Some(slot) => {
                        let slot = slot?;
                        if self.mass.contains_key(&slot) {
                            return Err(
                                "attached to one of the permanents an instruction matched".into()
                            );
                        }
                        Obj::Made(slot)
                    }
                    None => self.obj(to)?,
                };
                Effect::Attach {
                    what: Obj::Itself,
                    to,
                }
            }
            i::Effect::Tap(what) => Effect::Tap(self.on(what)?),
            // "Prevent all combat damage that would be dealt to and dealt
            // by this creature this turn": one object, both ways (as
            // Insight renders it), or one way. Damage to one object by
            // another, a number of damage, other damage or durations, and
            // players are refused.
            i::Effect::Prevent {
                combat_only: true,
                n: None,
                to,
                by,
                dur: i::Duration::ThisTurn,
                then,
            } if then.is_empty() => {
                let to = match to.as_deref() {
                    None => None,
                    Some([i::Recipient::Objects(o)]) => Some(o),
                    Some(_) => return Err("combat damage prevented to other than an object".into()),
                };
                let of = match (to, by) {
                    (Some(a), Some(b)) if a != b => {
                        return Err("combat damage prevented to one object by another".into())
                    }
                    (Some(o), _) | (None, Some(o)) => o,
                    // Fog's "Prevent all combat damage that would be dealt
                    // this turn": by and to everything.
                    (None, None) => return Ok(vec![Effect::PreventAllCombatDamageThisTurn]),
                };
                let On::One(of) = self.on(of)? else {
                    return Err("combat damage prevented to or by each of a kind".into());
                };
                Effect::PreventCombatDamage {
                    of,
                    to: to.is_some(),
                    by: by.is_some(),
                }
            }
            // "Prevent all damage that would be dealt to it this turn":
            // one object, from every source. Players, a number of damage,
            // damage by an object and other durations are refused.
            i::Effect::Prevent {
                combat_only: false,
                n: None,
                to: Some(to),
                by: None,
                dur: i::Duration::ThisTurn,
                then,
            } if then.is_empty() => {
                let [i::Recipient::Objects(o)] = to.as_slice() else {
                    return Err("damage prevented to other than one object".into());
                };
                let On::One(of) = self.on(o)? else {
                    return Err("damage prevented to each of a kind".into());
                };
                Effect::PreventDamageTo(of)
            }
            // "The next time a red source of your choice would deal damage
            // to you this turn, prevent that damage": a source chosen by
            // its colours and types, which a filter reads off the
            // characteristics alone (CR 609.7b). Damage to others, some of
            // the damage, or more than preventing it are refused.
            i::Effect::NextTime {
                event,
                dur: i::Duration::ThisTurn,
                then,
            } if matches!(then.as_slice(), [i::Effect::PreventThatDamage]) => {
                let i::Event::DealsDamageTo { what, to } = &**event else {
                    return Err(node());
                };
                if !matches!(to.as_slice(), [i::Recipient::Player(i::Player::You)]) {
                    return Err("the next damage prevented to other than you".into());
                }
                let f = &what.filter;
                if what.quant != Quant::One
                    || f.kind != Some(i::Noun::Source)
                    || f.posts != [Post::ChosenBy(i::Player::You)]
                    || f.or.is_some()
                {
                    return Err(
                        "the next damage prevented from other than a source you choose".into(),
                    );
                }
                let of = if f.alts.is_empty() {
                    Filter(Vec::new())
                } else {
                    objects(&Objects {
                        quant: Quant::Plural,
                        filter: i::Filter {
                            alts: f.alts.clone(),
                            ..i::Filter::default()
                        },
                    })?
                };
                if !of.0.iter().all(|p| p.of_characteristics()) {
                    return Err("a source chosen by more than its colours and types".into());
                }
                Effect::PreventNextDamageFromChosen { of }
            }
            // CR 701.59a. Outside a "may" it would be an instruction the
            // player can't decline and may be unable to follow, which CR
            // 701.59b doesn't settle.
            i::Effect::Action {
                by: None,
                name,
                n: Some(i::Amount::N(n)),
            } if name == "collect evidence" => {
                if !self.in_may {
                    return Err("collect evidence outside a \"may\"".into());
                }
                Effect::CollectEvidence(*n)
            }
            i::Effect::ExtraTurn {
                who,
                n: i::Amount::N(k),
                after: i::TurnRef::ThisOne,
            } => Effect::ExtraTurns {
                who: self.who(who)?,
                n: *k,
            },
            i::Effect::AdditionalPhases { after, phases } => Effect::AdditionalPhases {
                after: match after {
                    Some(i::PhaseKind::Main) => AfterPhase::ThisMainPhase,
                    None => AfterPhase::ThisPhase,
                    Some(other) => {
                        return Err(format!("an additional phase after this {other:?} phase"))
                    }
                },
                phases: phases
                    .iter()
                    .map(|p| match p {
                        i::PhaseKind::Combat => Ok(AddedPhase::Combat),
                        i::PhaseKind::Main => Ok(AddedPhase::Main),
                        i::PhaseKind::Beginning => Err("an additional beginning phase".to_string()),
                    })
                    .collect::<Result<_, _>>()?,
            },
            i::Effect::Skip {
                who,
                what: i::Skipped::Next { n, of },
            } => Effect::Skip {
                who: self.who(who)?,
                what: match of {
                    i::Occurrence::Turn => Skippable::Turn,
                    i::Occurrence::UntapStep => Skippable::UntapStep,
                    i::Occurrence::UpkeepStep => Skippable::UpkeepStep,
                    i::Occurrence::DrawStep => Skippable::DrawStep,
                    i::Occurrence::CombatPhase => Skippable::CombatPhase,
                },
                n: *n,
            },
            i::Effect::Untap(what) => match what.quant {
                Quant::UpTo(i::Amount::N(n)) => {
                    let all = Objects {
                        quant: Quant::All,
                        ..what.clone()
                    };
                    Effect::UntapUpTo {
                        n,
                        on: On::Each(objects(&all)?),
                    }
                }
                _ => Effect::Untap(self.on(what)?),
            },
            i::Effect::Exile(Objects {
                quant: Quant::N(k),
                filter,
            })
            | i::Effect::ExileFaceDown(Objects {
                quant: Quant::N(k),
                filter,
            }) if *filter
                == (i::Filter {
                    kind: Some(i::Noun::Card),
                    posts: vec![Post::In(i::Zone::TopOfLibrary(i::Player::You))],
                    ..i::Filter::default()
                }) =>
            {
                let into = self.new_slot();
                self.exiled = Some(into);
                self.exiles += 1;
                Effect::ExileTop {
                    whose: Who::You,
                    n: Amount::N(n(k)?),
                    into,
                    face_down: matches!(e, i::Effect::ExileFaceDown(_)),
                }
            }
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::OwnersHand,
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if what.quant == Quant::All
                && what.filter.alts.is_empty()
                && what.filter.or.is_none()
                && what.filter.kind == Some(i::Noun::Card)
                && matches!(what.filter.posts.as_slice(), [Post::ExiledWith(w)] if itself(w)) =>
            {
                Effect::ExiledWithToHands
            }
            // Lamplight Phoenix's "you may exile it": the card its dying
            // permanent became in a graveyard (CR 400.7e), not the
            // permanent, which is gone.
            i::Effect::Exile(what) if self.own_death && itself(what) => {
                self.exiles += 1;
                self.exiled_died = true;
                Effect::ExileDied
            }
            // A spell's "Exile ~": the card, which is resolving (CR
            // 608.2m), exiled rather than put into a graveyard.
            i::Effect::Exile(what) if self.spell && itself(what) => Effect::ExileItself,
            // "The exiled card's owner may cast that card without paying
            // its mana cost": for each player who owns a card exiled with
            // the source, that player may cast their own (Insight's
            // [exiled-with-it], b126).
            i::Effect::ForEach {
                order: i::ClauseOrder::Leading,
                each,
                then,
            } if each.quant == Quant::Plural
                && each.filter.kind == Some(i::Noun::Player)
                && matches!(each.filter.posts.as_slice(), [Post::WhoOwns(w)]
                    if w.quant == Quant::All
                        && matches!(w.filter.posts.as_slice(), [Post::ExiledWith(s)] if itself(s)))
                && matches!(then.as_slice(), [i::Effect::May {
                    who: i::Player::That,
                    then,
                }] if matches!(then.as_slice(), [i::Effect::Cast {
                    verb: i::CastVerb::Cast,
                    payment: i::Payment::Free,
                    dur: i::Duration::Permanent,
                    what,
                }] if what.quant == Quant::All
                    && matches!(what.filter.posts.as_slice(),
                        [Post::ExiledWith(s), Post::Owner(i::Player::That)] if itself(s)))) =>
            {
                Effect::OwnerMayCastExiledWith
            }
            i::Effect::Exile(what) => {
                self.exiles += 1;
                // Scavenging Ooze's "Exile target card from a graveyard",
                // its target bound by the ability's `Let`.
                let on = match self.graveyard_binder(what) {
                    Some(slot) => On::One(Obj::Target(slot?)),
                    None => self.on(what)?,
                };
                // Spell Queller's "exile target spell with mana value 4 or
                // less": off the stack.
                if let On::One(Obj::Target(slot)) = on {
                    if matches!(self.program.targets[slot], TargetSpec::Spell(_)) {
                        return Ok(vec![Effect::ExileSpell(slot)]);
                    }
                }
                // Only a card is bound: a permanent exiled is read as it
                // last existed (CR 608.2h), which the card in exile isn't.
                let into = match on {
                    On::One(Obj::Target(s)) if self.program.targets[s].of_graveyard() => {
                        let into = self.new_slot();
                        self.exiled = Some(into);
                        Some(into)
                    }
                    // Its card, though, is bound apart for "return that
                    // card", never as "exiled this way".
                    On::One(Obj::Target(s)) => {
                        let into = self.new_slot();
                        self.flickered.push((s, into));
                        Some(into)
                    }
                    // So is the card its own source on the battlefield
                    // became, for "then return it". A source in exile is no
                    // permanent there to exile.
                    On::One(Obj::Itself) if !self.in_exile => {
                        let into = self.new_slot();
                        self.exiled_itself = Some(into);
                        Some(into)
                    }
                    _ => None,
                };
                Effect::Exile { on, into }
            }
            // "If you do, return this card to the battlefield tapped": the
            // card an instruction before in the same "may" exiled from the
            // graveyard, onto the battlefield under the control of the
            // ability's controller (CR 110.2a).
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed: false,
                under: None,
                order: None,
            } if self.exiled_died && self.in_may && itself(what) => {
                Effect::ReturnExiledDied { tapped: *tapped }
            }
            // Personify's "Exile target creature you control, then return
            // that card to the battlefield under its owner's control".
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed: false,
                under: Some(i::Player::OwnerOf(owner)),
                order: None,
            } if self.flickered_card(what).is_some()
                && self.flickered_card(owner) == self.flickered_card(what) =>
            {
                Effect::ExiledToBattlefield {
                    cards: self.flickered_card(what).expect("matched"),
                    tapped: *tapped,
                    transformed: false,
                    under: Under::Owner,
                }
            }
            // The Legend of Kuruk's "Exile this Saga, then return it to the
            // battlefield transformed under your control", Jecht's "under
            // its owner's control", Shiva's "return it to the battlefield
            // (front face up)": the card the source became in exile (CR
            // 400.7j), under the control the instruction says, or else
            // the player who puts it there, the ability's controller (CR
            // 110.2a).
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed,
                under,
                order: None,
            } if itself(what)
                && self.exiled_itself.is_some()
                && match under {
                    None | Some(i::Player::You) => true,
                    Some(i::Player::OwnerOf(o)) => itself(o),
                    _ => false,
                } =>
            {
                Effect::ExiledToBattlefield {
                    cards: self.exiled_itself.expect("matched"),
                    tapped: *tapped,
                    transformed: *transformed,
                    under: match under {
                        Some(i::Player::OwnerOf(_)) => Under::Owner,
                        _ => Under::You,
                    },
                }
            }
            i::Effect::BecomesPrepared(what) if itself(what) => Effect::BecomesPrepared,
            i::Effect::BecomesSaddled(what) => Effect::BecomesSaddled(self.on(what)?),
            i::Effect::DamageCantBePrevented(i::Duration::ThisTurn) => {
                Effect::DamageCantBePreventedThisTurn
            }
            i::Effect::PlayerRestrict {
                who: i::Player::Each,
                rule: i::PlayerRule::CantGainLife,
                dur: i::Duration::ThisTurn,
            } => Effect::PlayersCantGainLifeThisTurn,
            // Xantid Swarm's "defending player can't cast spells this
            // turn": every spell, however it would be cast (CR 101.2).
            i::Effect::PlayerRestrict {
                who,
                rule: i::PlayerRule::CantCast(o),
                dur: i::Duration::ThisTurn,
            } if o.quant == Quant::Plural
                && o.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Spell),
                        ..i::Filter::default()
                    }) =>
            {
                // Its controller's, or that player's, of an object whose
                // controller a spell target wouldn't give: only these.
                Effect::CantCastThisTurn(match who {
                    i::Player::DefendingPlayer => Who::Defending,
                    i::Player::You | i::Player::Target | i::Player::TargetOpponent => {
                        self.who(who)?
                    }
                    other => return Err(format!("a cast restriction of Player::{}", short(other))),
                })
            }
            i::Effect::EntersAttacking {
                effect: m,
                at: i::Recipient::ControllerChooses,
            } if self.in_exile
                && matches!(&**m, i::Effect::Move {
                        what,
                        from: None,
                        to: i::Zone::Battlefield,
                        tapped: false,
                        transformed: false,
                        under: None,
                        order: None,
                    } if itself(what)) =>
            {
                Effect::SelfFromExileAttacking
            }
            // Magmatic Hellkite's "puts it onto the battlefield tapped with
            // a stun counter on it": the card found enters with them (CR
            // 122.6). A counter of a name no rule gives a meaning may be
            // one with rules the engine doesn't know (CR 122.1c, 122.1h).
            i::Effect::EntersWith {
                effect,
                n: i::Amount::N(k),
                kind,
            } => {
                let counter = match counter(kind) {
                    Some(Counter::Named(name)) => {
                        return Err(format!("entering with a {name} counter"))
                    }
                    Some(c) => c,
                    None => return Err(format!("entering with a {} counter", short(kind))),
                };
                match self.effect(effect)?.as_slice() {
                    [Effect::ToBattlefield {
                        cards,
                        tapped,
                        who,
                        counters: None,
                    }] => Effect::ToBattlefield {
                        cards: cards.clone(),
                        tapped: *tapped,
                        who: *who,
                        counters: Some((counter, *k)),
                    },
                    _ => {
                        return Err(
                            "EntersWith of other than a card put onto the battlefield".into()
                        )
                    }
                }
            }
            i::Effect::ExileUntilLeaves { what, until } if itself(until) => {
                Effect::ExileUntilLeaves(self.on(what)?)
            }
            i::Effect::Sacrifice {
                who: i::Player::You,
                what,
            } if what.quant == Quant::SelfRef => Effect::Sacrifice(On::One(self.obj(what)?)),
            // "Sacrifice them": the tokens an instruction made, whatever
            // they have become (CR 603.7c).
            i::Effect::Sacrifice {
                who: i::Player::You,
                what,
            } if self.made_by(what).is_some() => Effect::Sacrifice(self.on(what)?),
            // A "may"'s sacrifice is the price of what follows "if you
            // do", which fewer permanents than it says don't pay; as many
            // as there are is right only for one nothing hangs on.
            i::Effect::Sacrifice { .. } if self.in_may => {
                return Err("sacrificing permanents as a \"may\"".into())
            }
            i::Effect::Sacrifice { who, what } => {
                // "Sacrifice another creature": one, not the ability's
                // source, which the game reads as it resolves.
                let another = what.quant == Quant::Another;
                let n = match &what.quant {
                    Quant::One | Quant::Another => Amount::N(1),
                    Quant::N(k) => self.resolved_amount(k)?,
                    q => return Err(format!("sacrificing {}", short(q))),
                };
                // "A creature of their choice": the player who sacrifices
                // chooses, as they would unless it said otherwise.
                let mut chosen = what.clone();
                chosen
                    .filter
                    .posts
                    .retain(|p| !matches!(p, Post::ChosenBy(i::Player::That)));
                let whose = match who {
                    i::Player::Each => Some(Whose::Each),
                    i::Player::EachOpponent => Some(Whose::Opponents),
                    _ => None,
                };
                if let Some(whose) = whose {
                    if another {
                        return Err("each player sacrificing another".into());
                    }
                    Effect::EachSacrifices {
                        whose,
                        n,
                        filter: sacrificed(&chosen)?,
                    }
                } else {
                    let who = match who {
                        i::Player::DefendingPlayer => Who::Defending,
                        w => self.who(w)?,
                    };
                    let mut filter = sacrificed(&chosen)?;
                    if another {
                        filter.0.push(Pred::Other);
                    }
                    Effect::SacrificeChosen {
                        who,
                        n,
                        filter,
                        into: None,
                    }
                }
            }
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Hand(i::Player::You),
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if what.quant == Quant::SelfRef
                && what.filter
                    == (i::Filter {
                        posts: vec![Post::In(i::Zone::Graveyard(i::Player::You))],
                        ..i::Filter::default()
                    }) =>
            {
                Effect::SelfFromGraveyardToHand
            }
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed: false,
                under: None,
                order: None,
            } if what.quant == Quant::SelfRef
                && what.filter
                    == (i::Filter {
                        posts: vec![Post::In(i::Zone::Graveyard(i::Player::You))],
                        ..i::Filter::default()
                    }) =>
            {
                Effect::SelfFromGraveyardToBattlefield { tapped: *tapped }
            }
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed: false,
                under: None | Some(i::Player::You),
                order: None,
            } if self.graveyard_binder(what).is_some() => Effect::FromGraveyardToBattlefield {
                from: GraveyardCards::Targets(vec![self
                    .graveyard_binder(what)
                    .expect("a graveyard binder")?]),
                tapped: *tapped,
                into: self.new_slot(),
            },
            // Zuko's Conviction's "Return target creature card from your
            // graveyard to your hand. If this spell was kicked, instead put
            // that card onto the battlefield tapped.": the target bound for
            // the sentences after, returned as the unbound target is, only
            // from the graveyard of the player whose hand it goes to (CR
            // 400.3).
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Hand(i::Player::You) | i::Zone::OwnersHand,
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if self.graveyard_binder(what).is_some() => {
                let slot = self.graveyard_binder(what).expect("a graveyard binder")?;
                if !matches!(
                    self.program.targets[slot],
                    TargetSpec::GraveyardCard {
                        whose: Graveyards::Of(Whose::Yours),
                        ..
                    }
                ) {
                    return Err(
                        "a target card returned to a hand from a graveyard not yours".into(),
                    );
                }
                Effect::FromGraveyardToHand(vec![slot])
            }
            // Replenish's "Return all enchantment cards from your graveyard
            // to the battlefield", read as "the number of" those cards is.
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed: false,
                under: None | Some(i::Player::You),
                order: None,
            } if what.quant == Quant::All && cards_in_graveyards(what).is_some() => {
                let Amount::CardsInGraveyards {
                    whose,
                    named,
                    filter,
                } = cards_in_graveyards(what).expect("matched by the guard")?
                else {
                    unreachable!("cards_in_graveyards makes only CardsInGraveyards")
                };
                Effect::AllFromGraveyardToBattlefield {
                    whose,
                    named,
                    filter,
                    tapped: *tapped,
                    into: self.new_slot(),
                }
            }
            // Recurring Nightmare's "Return target creature card from your
            // graveyard to the battlefield": the target named in place,
            // under the control of the player following the instruction
            // (CR 110.2a, 608.2).
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed: false,
                under: None | Some(i::Player::You),
                order: None,
            } if matches!(
                what.quant,
                Quant::Target {
                    n: i::Amount::N(1),
                    ..
                }
            ) && graveyard_card(what).is_some() =>
            {
                // "Up to one target" may be none (CR 115.6), which puts
                // nothing onto the battlefield.
                let up_to = matches!(what.quant, Quant::Target { up_to: true, .. });
                let spec = graveyard_card(what).expect("a graveyard card")?;
                Effect::FromGraveyardToBattlefield {
                    from: GraveyardCards::Targets(vec![self.slot(if up_to {
                        TargetSpec::UpToOne(Box::new(spec))
                    } else {
                        spec
                    })]),
                    tapped: *tapped,
                    into: self.new_slot(),
                }
            }
            // "Return a land card from your graveyard to your hand": one
            // card, chosen as it resolves rather than targeted (CR
            // 115.10a), from the graveyard of the player whose hand it
            // goes to.
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Hand(i::Player::You),
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if what.quant == Quant::One
                && what.filter.posts == [Post::In(i::Zone::Graveyard(i::Player::You))] =>
            {
                let filter = graveyard_card_filter(&what.filter)?;
                let into = self.new_slot();
                return Ok(vec![
                    Effect::ChooseFromGraveyard { filter, into },
                    Effect::ChosenFromGraveyardToHand(into),
                ]);
            }
            // "Return target creature card from your graveyard to your
            // hand": only from the graveyard of the player whose hand it
            // goes to, its owner's (CR 400.3), so "your" names no other.
            // "Up to one target" may be none (CR 115.6), which returns
            // nothing.
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Hand(i::Player::You) | i::Zone::OwnersHand,
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if matches!(
                what.quant,
                Quant::Target {
                    n: i::Amount::N(1),
                    ..
                }
            ) && graveyard_card(what).is_some() =>
            {
                let up_to = matches!(what.quant, Quant::Target { up_to: true, .. });
                let spec = graveyard_card(what).expect("a graveyard card")?;
                if !matches!(
                    spec,
                    TargetSpec::GraveyardCard {
                        whose: Graveyards::Of(Whose::Yours),
                        ..
                    }
                ) {
                    return Err(
                        "a target card returned to a hand from a graveyard not yours".into(),
                    );
                }
                Effect::FromGraveyardToHand(vec![self.slot(if up_to {
                    TargetSpec::UpToOne(Box::new(spec))
                } else {
                    spec
                })])
            }
            // Chrome Companion's "Put target card from a graveyard on the
            // bottom of its owner's library", Monastery Messenger's "put up
            // to one target noncreature, nonland card from your graveyard
            // on top of your library": the card, if it is still there (CR
            // 608.2b), into its owner's library (CR 400.3) at that end.
            i::Effect::Move {
                what,
                from: None,
                to:
                    to @ (i::Zone::OwnersLibraryBottom
                    | i::Zone::OwnersLibraryTop
                    | i::Zone::TopOfLibrary(i::Player::You)
                    | i::Zone::BottomOfLibrary(i::Player::You)),
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if matches!(
                what.quant,
                Quant::Target {
                    n: i::Amount::N(1),
                    ..
                }
            ) && graveyard_card(what).is_some() =>
            {
                let up_to = matches!(what.quant, Quant::Target { up_to: true, .. });
                let spec = graveyard_card(what).expect("a graveyard card")?;
                let (end, yours) = match to {
                    i::Zone::OwnersLibraryTop => (End::Top, false),
                    i::Zone::OwnersLibraryBottom => (End::Bottom, false),
                    i::Zone::TopOfLibrary(_) => (End::Top, true),
                    _ => (End::Bottom, true),
                };
                // "Your library" is its owner's only for a card of your
                // graveyard.
                if yours
                    && !matches!(
                        spec,
                        TargetSpec::GraveyardCard {
                            whose: Graveyards::Of(Whose::Yours),
                            ..
                        }
                    )
                {
                    return Err(
                        "a target card put into your library from a graveyard not yours".into(),
                    );
                }
                Effect::FromGraveyardToLibrary(
                    self.slot(if up_to {
                        TargetSpec::UpToOne(Box::new(spec))
                    } else {
                        spec
                    }),
                    end,
                )
            }
            i::Effect::Move {
                what,
                from: None,
                to: to @ (i::Zone::OwnersLibraryBottom | i::Zone::OwnersLibraryTop),
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if !matches!(what.quant, Quant::Rest { .. })
                && matches!(what.filter.kind, None | Some(i::Noun::Permanent)) =>
            {
                let end = match to {
                    i::Zone::OwnersLibraryTop => End::Top,
                    _ => End::Bottom,
                };
                // One target permanent. Several at once are ordered by
                // their owner (CR 401.4), which isn't asked, and the
                // source itself or a card found may not be a permanent
                // by then.
                match self.on(what)? {
                    on @ On::One(Obj::Target(_)) => Effect::ToOwnersLibrary(on, end),
                    _ => return Err("putting other than one target into a library".into()),
                }
            }
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::OwnersHand,
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if what.quant == Quant::One => {
                // "Return a land you control to its owner's hand": one the
                // controller chooses as it resolves (CR 608.2d). Who
                // chooses among whose permanents is said only by "you
                // control"; any other is refused.
                // A "may"'s return is the price of what follows "if you
                // do" (Geothermal Kami's), which returning none doesn't
                // pay, as a "may"'s sacrifice isn't.
                if self.in_may {
                    return Err("returning a permanent as a \"may\"".into());
                }
                let mut chosen = what.clone();
                let before = chosen.filter.posts.len();
                chosen
                    .filter
                    .posts
                    .retain(|p| *p != Post::Controller(i::Player::You));
                if chosen.filter.posts.len() + 1 != before {
                    return Err("returning a permanent chosen from others than yours".into());
                }
                Effect::ReturnChosen {
                    n: Amount::N(1),
                    filter: sacrificed(&chosen)?,
                }
            }
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::OwnersHand,
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if !matches!(what.quant, Quant::Rest { .. })
                && matches!(what.filter.kind, None | Some(i::Noun::Permanent)) =>
            {
                Effect::ToOwnersHand(self.on(what)?)
            }
            i::Effect::Counter { what, unless: None }
                if what.quant
                    == (Quant::Target {
                        n: i::Amount::N(1),
                        up_to: false,
                    })
                    && what.filter.kind == Some(i::Noun::Spell) =>
            {
                Effect::Counter(self.slot(TargetSpec::Spell(spell_filter(what)?)))
            }
            // Misdirection's "Change the target of target spell with a
            // single target" (CR 115.7a).
            i::Effect::ChangeTarget(what)
                if what.quant
                    == (Quant::Target {
                        n: i::Amount::N(1),
                        up_to: false,
                    })
                    && what.filter.kind == Some(i::Noun::Spell)
                    && what.filter.posts.contains(&Post::WithSingleTarget) =>
            {
                let rest = Objects {
                    quant: what.quant.clone(),
                    filter: i::Filter {
                        posts: what
                            .filter
                            .posts
                            .iter()
                            .filter(|p| **p != Post::WithSingleTarget)
                            .cloned()
                            .collect(),
                        ..what.filter.clone()
                    },
                };
                Effect::ChangeTarget(
                    self.slot(TargetSpec::SpellWithSingleTarget(spell_filter(&rest)?)),
                )
            }
            // Stifle's "counter target activated or triggered ability"
            // (CR 701.6a).
            i::Effect::Counter { what, unless: None }
                if what.quant
                    == (Quant::Target {
                        n: i::Amount::N(1),
                        up_to: false,
                    })
                    && what.filter.kind == Some(i::Noun::Ability) =>
            {
                Effect::Counter(self.slot(ability_spec(what)?))
            }
            // Pyroblast's "counter target spell" inside its "if", the spell
            // a `Let` binds.
            i::Effect::Counter { what, unless: None }
                if matches!(what.quant, Quant::Introduced(_) | Quant::Bound(_)) =>
            {
                let Obj::Target(slot) = self.obj(what)? else {
                    return Err(node());
                };
                if !matches!(self.program.targets[slot], TargetSpec::Spell(_)) {
                    return Err(format!("{} of a permanent", node()));
                }
                Effect::Counter(slot)
            }
            // "Counter target spell unless its controller pays {3}" (CR
            // 118.12a), the spell a `Let` binds.
            i::Effect::Counter {
                what,
                unless: Some((who, cost)),
            } if matches!(what.quant, Quant::Introduced(_) | Quant::Bound(_)) => {
                let Obj::Target(slot) = self.obj(what)? else {
                    return Err(node());
                };
                if !matches!(self.program.targets[slot], TargetSpec::Spell(_)) {
                    return Err(format!("{} of a permanent", node()));
                }
                let i::Player::ControllerOf(of) = who else {
                    return Err(format!("{} unless {} pays", node(), short(who)));
                };
                if self.obj(of)? != Obj::Target(slot) {
                    return Err(format!("{} unless another's controller pays", node()));
                }
                let cost = match cost.as_slice() {
                    [i::Cost::Mana(m)] => UnlessCost::Mana(crate::mana::ManaCost::from_symbols(m)?),
                    // Circular Logic's "{1} for each card in your
                    // graveyard", counted as it resolves (CR 608.2h).
                    [i::Cost::ManaPer { mana: m, per }] => {
                        let Some(times) = cards_in_graveyards(per) else {
                            return Err(format!(
                                "{} unless mana per {} is paid",
                                node(),
                                short(per)
                            ));
                        };
                        UnlessCost::ManaTimes {
                            each: crate::mana::ManaCost::from_symbols(m)?,
                            times: times?,
                        }
                    }
                    _ => return Err(format!("{} unless a cost other than mana is paid", node())),
                };
                Effect::Unless {
                    who: Who::SpellController(slot),
                    cost,
                    otherwise: vec![Effect::Counter(slot)],
                }
            }
            // "Sacrifice this creature unless you discard a card" (CR
            // 118.12a): what the player named may pay, read as they are.
            i::Effect::Unless { effect, who, cost } => {
                let who = self.who(who)?;
                let cost = match cost.as_slice() {
                    [i::Cost::Mana(m)] => UnlessCost::Mana(crate::mana::ManaCost::from_symbols(m)?),
                    [i::Cost::Discard(o)] => UnlessCost::Discard(discarded(o)?),
                    [i::Cost::Sacrifice(o)] => sacrifice_power(o)?,
                    // Only a permanent of theirs: "return an enchantment to
                    // its owner's hand" (Drake Familiar) may take anyone's.
                    [i::Cost::ReturnToHand(o)]
                        if !o.filter.posts.contains(&Post::Controller(i::Player::You)) =>
                    {
                        return Err(format!("{} of a return to hand of anyone's", node()))
                    }
                    [i::Cost::ReturnToHand(o)] => match permanents_paid(o)? {
                        (1, filter) => UnlessCost::Return(Returned::Permanents(1, filter)),
                        _ => return Err(format!("{} of a return to hand of several", node())),
                    },
                    [one] => return Err(format!("{} of a cost {}", node(), short(one))),
                    _ => return Err(format!("{} of a cost of several parts", node())),
                };
                Effect::Unless {
                    who,
                    cost,
                    otherwise: self.effect(effect)?,
                }
            }
            // CR 120.2b: the instruction says which object deals it. "That
            // artifact" is the object bound, whose type its filter only
            // restates; a filter saying more is refused.
            i::Effect::Damage {
                source: Some(source),
                n: k,
                to,
                unpreventable: false,
                excess_to: None,
            } if matches!(source.quant, Quant::Bound(_) | Quant::Introduced(_)) => {
                if source.filter.kind.is_some()
                    || !source.filter.posts.is_empty()
                    || source.filter.or.is_some()
                {
                    return Err("damage dealt by a bound object a filter narrows".into());
                }
                let from = self.obj(source)?;
                match from {
                    Obj::Target(s)
                        if matches!(self.program.targets[s], TargetSpec::Permanent(_)) => {}
                    _ => {
                        return Err("damage dealt by an object other than a target permanent".into())
                    }
                }
                // "To this creature": Insight reads a target "it" so too
                // (Lightning Dart), which only a source other than the
                // ability's own can't be mistaken for.
                let to = match to.as_slice() {
                    [i::Recipient::Objects(o)]
                        if o.quant == Quant::SelfRef && o.filter == i::Filter::default() =>
                    {
                        DamageTo::Itself
                    }
                    to => match self.damage_to(to)? {
                        DamageTo::Each(_)
                        | DamageTo::EachPlayer
                        | DamageTo::EachOpponent
                        | DamageTo::EachAnd { .. }
                        | DamageTo::Targets(_) => {
                            return Err("damage another object deals to each".into())
                        }
                        to => to,
                    },
                };
                Effect::DamageFrom {
                    from,
                    to,
                    n: self.compared_amount(k)?,
                }
            }
            // CR 601.2d: at most one target for each point of damage, as
            // each gets at least one; as many must be chosen as the text
            // asks, and at least one, damage divided among one or more
            // targets.
            i::Effect::DamageDivided {
                source: Some(source),
                n: i::Amount::N(k),
                among,
            } if source.quant == Quant::SelfRef && source.filter == i::Filter::default() => {
                // The engine announces a division only as a spell is cast,
                // for its one instruction dividing damage.
                if !self.spell {
                    return Err("damage divided by an ability".into());
                }
                if self.divides {
                    return Err("damage divided twice by one spell".into());
                }
                if self.in_may {
                    return Err("damage divided as a \"may\" is followed".into());
                }
                self.divides = true;
                if graveyard_card(among).is_some() {
                    return Err("damage divided among cards in a graveyard".into());
                }
                // Pyrokinesis's "any number of target creatures", or Fire's
                // "one or two targets", each a creature, player,
                // planeswalker or battle (CR 115.4): what each slot holds,
                // and how many must be chosen and may be.
                let (spec, least, most) = match &among.quant {
                    Quant::AnyNumberOfTarget => {
                        (TargetSpec::Permanent(target_filter(among)?), 1, *k)
                    }
                    Quant::AnyTarget {
                        n: i::Amount::Between(least, most),
                        up_to: false,
                    } if among.filter == i::Filter::default()
                        && *least >= 1
                        && *least <= (*most).min(*k) =>
                    {
                        (TargetSpec::Any, *least, (*most).min(*k))
                    }
                    _ => return Err(format!("damage divided among {:?}", among.quant)),
                };
                let slots = self.slots_of_word(spec, least, most);
                Effect::DamageDivided { slots, n: *k }
            }
            i::Effect::Damage {
                source: Some(source),
                n: k,
                to,
                unpreventable: false,
                excess_to: None,
            } if source.quant == Quant::SelfRef && source.filter == i::Filter::default() => {
                if let [i::Recipient::Player(each @ (i::Player::Each | i::Player::EachOpponent))] =
                    to.as_slice()
                {
                    Effect::Damage {
                        to: match each {
                            i::Player::Each => DamageTo::EachPlayer,
                            _ => DamageTo::EachOpponent,
                        },
                        n: each_players_amount(k)?,
                    }
                } else {
                    Effect::Damage {
                        to: self.damage_to(to)?,
                        n: self.resolved_amount(k)?,
                    }
                }
            }
            i::Effect::Scry(k) => Effect::Scry(n(k)?),
            i::Effect::Surveil(k) => Effect::Surveil(n(k)?),
            // "can't be regenerated this turn": the engine lowers no
            // regeneration (`Effect::Regenerate` is refused), so no shield
            // exists for this to stop (CR 701.19a–c). When regeneration
            // lowers, this must become the restriction it is.
            i::Effect::Restrict {
                rule: i::Restriction::CantBeRegenerated,
                ..
            } => return Ok(vec![]),
            i::Effect::Restrict {
                what,
                rule: i::Restriction::DoesntUntapNext,
                dur: i::Duration::Permanent,
            } => Effect::DoesntUntapNext(self.on(what)?),
            i::Effect::Restrict {
                what,
                rule: i::Restriction::CantBeBlocked,
                dur: i::Duration::ThisTurn | i::Duration::UntilEndOfTurn,
            } => Effect::CantBeBlockedThisTurn(self.obj(what)?),
            i::Effect::Restrict {
                what,
                rule: i::Restriction::CantBlock,
                dur: i::Duration::ThisTurn | i::Duration::UntilEndOfTurn,
            } => Effect::CantBlockThisTurn(self.obj(what)?),
            i::Effect::Delayed {
                step: i::Step::Upkeep(i::Whose::NextTurns),
                then,
            } => {
                let mut inner = Scope::new(&[]);
                let effects = inner.effects(then)?;
                if !inner.program.targets.is_empty() {
                    return Err(format!("{} with a target", node()));
                }
                Effect::Delayed {
                    step: TurnStep::Upkeep,
                    next: false,
                    effects,
                    entered: Vec::new(),
                }
            }
            // "Sacrifice them at the beginning of the next end step": its
            // instructions may name what this spell made before it, so
            // they are read in its scope, though it targets nothing.
            i::Effect::Delayed {
                step: i::Step::EndStep(i::Whose::Next),
                then,
            } => {
                // Read apart from the spell's targets, event and X, which
                // it doesn't keep: only the permanents made before it,
                // which it follows as those objects (CR 603.7c). A card
                // found before is no such object (CR 400.7), and refused,
                // but the card a target became as this exiled it is
                // followed in exile, Ennis's "Return that card to the
                // battlefield … at the beginning of the next end step":
                // only as that card, never its target slot, which the
                // delayed trigger has none of.
                let flickered: BTreeMap<usize, Slot> = (0..self.bind.len())
                    .filter_map(|b| {
                        let s = self.bound[b]?;
                        let (_, into) = self.flickered.iter().find(|(t, _)| *t == s)?;
                        Some((b, *into))
                    })
                    .collect();
                // Sneak Attack's "Sacrifice the creature at the beginning
                // of the next end step": a card this put onto the
                // battlefield is followed as the permanent it became, bound
                // as the trigger is created (CR 603.7c), so one that left
                // and came back is another object (CR 400.7).
                let cards: Vec<(Slot, i::Filter)> = self
                    .withs
                    .iter()
                    .flatten()
                    .filter_map(|s| self.entered.get(s).map(|f| (*s, f.clone())))
                    .collect();
                let entered: Vec<(Slot, Slot, i::Filter)> = cards
                    .into_iter()
                    .map(|(s, f)| (s, self.new_slot(), f))
                    .collect();
                let mut inner = Scope::new(if flickered.is_empty() { &[] } else { self.bind });
                inner.flickered_binders = flickered;
                inner.slots = self.slots;
                inner.made_objects = self.made_objects.clone();
                inner.mass = self.mass.clone();
                for (_, into, said) in &entered {
                    inner.made_objects.insert(*into);
                    inner.mass.insert(*into, said.clone());
                }
                inner.withs = self
                    .withs
                    .iter()
                    .map(|w| {
                        let w = (*w)?;
                        match entered.iter().find(|(s, _, _)| *s == w) {
                            Some((_, into, _)) => Some(*into),
                            None => Some(w).filter(|s| self.made_objects.contains(s)),
                        }
                    })
                    .collect();
                let effects = inner.effects(then)?;
                self.slots = inner.slots;
                if !inner.program.targets.is_empty() {
                    return Err(format!("{} with a target", node()));
                }
                Effect::Delayed {
                    step: TurnStep::End,
                    next: true,
                    effects,
                    entered: entered.into_iter().map(|(s, into, _)| (s, into)).collect(),
                }
            }
            i::Effect::CreateCopy {
                n: k,
                tapped,
                attacking: None,
                of,
                except,
            } if except.is_empty() && matches!(of.quant, Quant::Target { .. }) => {
                let n = self.resolved_amount(k)?;
                let of = self.obj(of)?;
                let into = self.made();
                self.made_objects.insert(into);
                Effect::CreateCopy {
                    n,
                    of,
                    tapped: *tapped,
                    into,
                }
            }
            // "Add X {R}, where X is this creature's power": one kind of
            // mana, as much as is counted as it resolves (CR 608.2h).
            i::Effect::AddMana(i::ManaAdd::AmountOf { mana, n: k }) => {
                let each = crate::mana::adds(&i::ManaAdd::Symbols(mana.clone()))?;
                let crate::mana::Adds::Options(each) = each else {
                    unreachable!("symbols are one option")
                };
                Effect::AddManaTimes {
                    each: each[0],
                    n: match k {
                        i::Amount::CountOf(_) => self.per_count(k)?,
                        i::Amount::PowerOf(o) => Amount::PowerOf(self.obj(o)?),
                        k => return Err(format!("adding mana by an amount of {}", short(k))),
                    },
                }
            }
            i::Effect::AddMana(add) => match crate::mana::adds(add)? {
                crate::mana::Adds::Options(o) if o.len() == 1 => Effect::AddMana(o[0]),
                crate::mana::Adds::Options(o) => Effect::AddManaOf(o),
                crate::mana::Adds::AnyColor => Effect::AddManaOf(
                    [
                        Color::White,
                        Color::Blue,
                        Color::Black,
                        Color::Red,
                        Color::Green,
                    ]
                    .map(|c| crate::mana::ManaPool::of([crate::mana::Mana::of_color(c)]))
                    .to_vec(),
                ),
                _ => return Err("adding a choice of mana".into()),
            },
            i::Effect::PutCounters { n: k, kind, on } => Effect::PutCounters {
                on: self.on(on)?,
                counter: put_counter(kind)?,
                n: match k {
                    // Drake Hatcher's "put that many incubation counters
                    // on it": the event's amount.
                    i::Amount::ThatMany => self.resolved_amount(k)?,
                    i::Amount::X => self.resolved_amount(k)?,
                    // Station's "equal to the tapped creature's power":
                    // the one permanent its cost named, read as it is or
                    // as it last existed (CR 608.2h); Rhovanion Rampager's
                    // "the sacrificed creature's power", the one an
                    // instruction before sacrificed; Vincent Valentine's
                    // "equal to that creature's power", the creature whose
                    // dying triggered it, as it last existed.
                    i::Amount::PowerOf(o) => match self.read_of(o)? {
                        obj @ (Obj::Tapped
                        | Obj::Sacrificed
                        | Obj::SacrificedBy(_)
                        | Obj::Triggering) => Amount::PowerOf(obj),
                        _ => {
                            return Err(
                                "counters as many as the power of other than a cost's".into()
                            )
                        }
                    },
                    k => Amount::N(n(k)?),
                },
            },
            // Oblivion Stone's "then remove all fate counters from all
            // permanents".
            i::Effect::RemoveAllCountersOf { kind, from } => Effect::RemoveAllCounters {
                on: self.on(from)?,
                counter: counter(kind).ok_or_else(node)?,
            },
            i::Effect::RemoveCounters {
                n: i::Amount::N(k),
                kind,
                from,
            } if itself(from) => Effect::RemoveCounters {
                on: self.on(from)?,
                counter: counter(kind).ok_or_else(node)?,
                n: *k,
            },
            // "Put a +1/+1 counter and a double strike counter on ~", "put
            // two +1/+1 counters and a reach counter on target creature":
            // the kinds put on at once, one event (CR 603.2c), on each
            // object it names (CR 122.1).
            i::Effect::PutCountersEach { counters, on } => Effect::PutCountersEach {
                on: self.on(on)?,
                counters: counters
                    .iter()
                    .map(|(k, kind)| Ok((put_counter(kind)?, n(k)?)))
                    .collect::<Result<_, String>>()?,
            },
            i::Effect::Modify { .. }
                if protection_from_a_color(e, &i::Palette::ChoiceOf(i::Player::You)).is_some() =>
            {
                let what = protection_from_a_color(e, &i::Palette::ChoiceOf(i::Player::You))
                    .ok_or_else(node)?;
                Effect::ProtectionFromAColor { on: self.on(what)? }
            }
            // "Target creature gets +X/+0 until end of turn": +1/+0 as
            // many times as the spell's X, or as the X a "where X is"
            // defines, which is X then (CR 107.3c); "-X/-X", -1/-1.
            // Abilities it gains along with it are not multiplied.
            i::Effect::Modify {
                what,
                pt: Some(p),
                gains,
                dur: i::Duration::UntilEndOfTurn,
            } if (self.x.is_some() || self.cost_x)
                && p.signed
                && [p.power, p.toughness]
                    .iter()
                    .any(|q| matches!(q, PtPart::X | PtPart::MinusX))
                && [p.power, p.toughness]
                    .iter()
                    .all(|q| matches!(q, PtPart::X | PtPart::MinusX | PtPart::N(0))) =>
            {
                let unit = |q: PtPart| match q {
                    PtPart::X => PtPart::N(1),
                    PtPart::MinusX => PtPart::N(-1),
                    q => q,
                };
                let once = i::Effect::Modify {
                    what: what.clone(),
                    pt: Some(IPt {
                        power: unit(p.power),
                        toughness: unit(p.toughness),
                        signed: true,
                    }),
                    gains: gains.clone(),
                    dur: i::Duration::UntilEndOfTurn,
                };
                let r = resolution(&once).map_err(|_| node())?;
                if !r.counters.is_empty() {
                    return Err(node());
                }
                let per = match &self.x {
                    Some(x) => x.clone(),
                    None => Amount::X,
                };
                Effect::UntilEndOfTurn {
                    on: self.on(what)?,
                    ops: r.ops,
                    per: Some(Per::Amount(per)),
                }
            }
            i::Effect::Modify {
                what,
                dur: i::Duration::UntilEndOfTurn,
                ..
            }
            | i::Effect::LoseKeywords {
                what,
                dur: i::Duration::UntilEndOfTurn,
                ..
            }
            | i::Effect::Becomes {
                what,
                dur: i::Duration::UntilEndOfTurn,
                ..
            }
            | i::Effect::BaseBecomes {
                what,
                dur: i::Duration::UntilEndOfTurn,
                ..
            } => {
                let on = self.on(what)?;
                let r = resolution(e).map_err(|_| node())?;
                if !r.counters.is_empty() {
                    return Err(node());
                }
                Effect::UntilEndOfTurn {
                    on,
                    ops: r.ops,
                    per: None,
                }
            }
            i::Effect::Becomes {
                what,
                dur: i::Duration::Permanent,
                ..
            } => {
                let on = self.on(what)?;
                let r = resolution(e).map_err(|_| node())?;
                Effect::Indefinitely { on, ops: r.ops }
            }
            // Sneak Attack's "That creature gains haste.", with no
            // duration: until the game ends (CR 611.2a), on the objects
            // as it resolves (CR 611.2c).
            i::Effect::Modify {
                what,
                dur: i::Duration::Permanent,
                ..
            } => {
                let on = self.on(what)?;
                let r = resolution(e).map_err(|_| node())?;
                Effect::Indefinitely { on, ops: r.ops }
            }
            // "It gets +2/+0 until end of turn for each other attacking
            // Goblin": one modification, its size counted (CR 608.2h).
            // "For each land card discarded this way, gain 3 life."
            i::Effect::ForEach { each, then, .. }
                if matches!(
                    each.filter.posts.as_slice(),
                    [Post::Marked(i::Marked::Discarded)]
                ) =>
            {
                let slot = self
                    .discarded
                    .ok_or("cards discarded by nothing the engine binds")?;
                let filter = card_filter(&Objects {
                    quant: Quant::One,
                    filter: i::Filter {
                        posts: Vec::new(),
                        ..each.filter.clone()
                    },
                })?;
                match then.as_slice() {
                    [i::Effect::GainLife {
                        who: i::Player::You,
                        n: i::Amount::N(k),
                    }] => Effect::GainLife {
                        who: Who::You,
                        n: Amount::PerFound {
                            each: *k,
                            slot,
                            filter,
                        },
                    },
                    _ => return Err(format!("{} discarded this way", node())),
                }
            }
            // Titania's Command's "Exile target player's graveyard. You
            // gain 1 life for each card exiled this way.": every card the
            // exile bound, read of none of them.
            i::Effect::ForEach { each, then, .. }
                if each.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Card),
                        posts: vec![Post::Marked(i::Marked::Exiled)],
                        ..i::Filter::default()
                    }) =>
            {
                let slot = self.exiled_this_way()?;
                match then.as_slice() {
                    [i::Effect::GainLife {
                        who: i::Player::You,
                        n: i::Amount::N(k),
                    }] => Effect::GainLife {
                        who: Who::You,
                        n: Amount::PerBound { each: *k, slot },
                    },
                    _ => return Err(format!("{} for each card exiled this way", node())),
                }
            }
            // "For each of those cards, …": the set a binder holds, at
            // most as many as the instruction that bound it chose, the
            // instructions once for each.
            i::Effect::ForEach { each, then, .. } if matches!(self.cards(each), Ok(Cards::Bound(s)) if self.sizes.contains_key(&s)) =>
            {
                let Ok(Cards::Bound(from)) = self.cards(each) else {
                    unreachable!("matched")
                };
                let mut out = Vec::new();
                for k in 0..self.sizes[&from] as usize {
                    let into = self.new_slot();
                    if self.in_hand.contains(&from) {
                        self.in_hand.insert(into);
                    }
                    out.push(Effect::Nth { from, k, into });
                    self.withs.push(Some(into));
                    let lowered = self.effects(then);
                    self.withs.pop();
                    out.extend(lowered?);
                }
                return Ok(out);
            }
            // "Pay 4 life or put the card on top of your library".
            i::Effect::Or(options)
                if matches!(options.as_slice(), [i::Effect::Pay { cost, .. }, _]
                    if matches!(cost.as_slice(), [i::Cost::PayLife(i::Amount::N(_))])) =>
            {
                let [i::Effect::Pay { who, cost }, otherwise] = options.as_slice() else {
                    unreachable!("matched")
                };
                let [i::Cost::PayLife(i::Amount::N(life))] = cost.as_slice() else {
                    unreachable!("matched")
                };
                Effect::UnlessLife {
                    who: self.who(who)?,
                    life: Amount::N(*life),
                    otherwise: self.effect(otherwise)?,
                }
            }
            // "For each opponent, create a token that's tapped and
            // attacking that player or a planeswalker they control"
            // (Adeline). A planeswalker spell is refused as it is cast,
            // so the player is all there is to attack.
            i::Effect::ForEach { each, then, .. }
                if each.filter.kind == Some(i::Noun::Opponent)
                    && matches!(then.as_slice(), [i::Effect::Create { who: i::Player::You, token, .. }]
                        if token.attacking.as_ref().is_some_and(attacks_that_player)) =>
            {
                let [i::Effect::Create { n: k, token, .. }] = then.as_slice() else {
                    unreachable!("matched")
                };
                Effect::Create {
                    who: Who::You,
                    n: self.resolved_amount(k)?,
                    token: Box::new(token_text(&i::Token {
                        attacking: None,
                        ..token.clone()
                    })?),
                    size: None,
                    counters: None,
                    tapped: token.tapped,
                    attacking: Attacks::EachOpponent,
                    into: None,
                }
            }
            // The Spirit Oasis's "draw a card for each Shrine you control":
            // as many draws as there are permanents counted (CR 121.2),
            // counted once as the instruction is followed (CR 608.2h), so
            // "draw cards equal to the number of Shrines you control". Only
            // "you" draws: a drawer named by each permanent ("its
            // controller draws a card") is a different player each pass.
            i::Effect::ForEach { each, then, .. }
                if matches!(each.quant, Quant::Plural | Quant::All | Quant::Each)
                    && matches!(each.filter.kind, None | Some(i::Noun::Permanent))
                    && matches!(
                        then.as_slice(),
                        [i::Effect::Draw {
                            who: i::Player::You,
                            n: i::Amount::N(1),
                        }]
                    ) =>
            {
                return self.effect_once(&i::Effect::Draw {
                    who: i::Player::You,
                    n: i::Amount::CountOf(Box::new(each.clone())),
                });
            }
            i::Effect::ForEach { each, then, .. } => match then.as_slice() {
                [m @ i::Effect::Modify {
                    what,
                    dur: i::Duration::UntilEndOfTurn,
                    ..
                }] => {
                    let on = On::One(self.obj(what)?);
                    let r = resolution(m).map_err(|_| node())?;
                    if !r.counters.is_empty() || !r.ops.iter().all(|o| matches!(o, Op::ModifyPt(_)))
                    {
                        return Err(format!("{} of more than power and toughness", node()));
                    }
                    Effect::UntilEndOfTurn {
                        on,
                        ops: r.ops,
                        per: Some(Per::Each(counted(each)?)),
                    }
                }
                _ => return Err(node()),
            },
            i::Effect::RevealHand(p) => Effect::RevealHand(self.who(p)?),
            i::Effect::LookAtHand {
                who: i::Player::You,
                whose,
            } => Effect::LookAtHand(self.who(whose)?),
            // CR 201.4a.
            i::Effect::Choose(i::Choice::CardName(f))
                if f.kind == Some(i::Noun::Card) && f.posts.is_empty() && f.or.is_none() =>
            {
                let nonland =
                    |a: &Vec<i::Adj>| matches!(a.as_slice(), [i::Adj::Non(t)] if t == "land");
                let preds = match f.alts.as_slice() {
                    [] => Vec::new(),
                    [a] if nonland(a) => vec![Pred::IsNot(Prop::Type(CardType::Land))],
                    _ => return Err(node()),
                };
                self.named = true;
                Effect::ChooseName(CardFilter(vec![Filter(preds)]))
            }
            i::Effect::Discard { who, what }
                if self.named
                    && what.quant == Quant::All
                    && what.filter
                        == (i::Filter {
                            kind: Some(i::Noun::Card),
                            posts: vec![Post::WithThatName],
                            ..i::Filter::default()
                        }) =>
            {
                Effect::DiscardNamed(self.who(who)?)
            }
            i::Effect::Cast {
                verb: i::CastVerb::Cast,
                what,
                payment: i::Payment::Free,
                dur: i::Duration::Permanent,
            } if matches!(
                what.filter.posts.as_slice(),
                [Post::Marked(i::Marked::Discarded)]
            ) && what.filter.alts.is_empty()
                && what.filter.or.is_none()
                && what.filter.kind == Some(i::Noun::Card) =>
            {
                let slot = self
                    .discarded
                    .ok_or("a card discarded by nothing the engine binds")?;
                match self.cards(&Objects {
                    quant: what.quant.clone(),
                    filter: i::Filter::default(),
                })? {
                    Cards::Bound(s) if s == slot => Effect::CastWithoutPaying(slot),
                    _ => return Err("casting a card other than the one discarded".into()),
                }
            }
            i::Effect::With { bind, then } => return self.with(bind, then),
            // Midnight Tilling's "you may return a permanent card from
            // among them to your hand": the card chosen is bound as "you
            // may reveal a land card from among them and put it into your
            // hand" binds it, up to one, none the "may" declined.
            i::Effect::May {
                who: i::Player::You,
                then,
            } if matches!(then.as_slice(), [i::Effect::Move {
                    what,
                    from: None,
                    to,
                    tapped: false,
                    transformed: false,
                    under: None,
                    order: None,
                }] if what.quant == Quant::One
                    && matches!(what.filter.posts.as_slice(), [Post::FromAmong(_)])
                    && self.chosen_to(what, to)) =>
            {
                let [i::Effect::Move { what, to, .. }] = then.as_slice() else {
                    unreachable!("matched")
                };
                let chosen = i::Effect::Move {
                    what: Objects {
                        quant: Quant::Bound(0),
                        filter: i::Filter::default(),
                    },
                    from: None,
                    to: to.clone(),
                    tapped: false,
                    transformed: false,
                    under: None,
                    order: None,
                };
                return self.with(
                    std::slice::from_ref(what),
                    &[i::Effect::May {
                        who: i::Player::You,
                        then: vec![chosen],
                    }],
                );
            }
            // Most Decrepit Old Bird's "put an instant or sorcery card
            // from among them into your hand", Thranduil's "put up to two
            // land cards from among them into your hand": the cards
            // chosen bound as a binder of its own would bind them, one
            // chosen if any matches, up to two none too.
            i::Effect::Move {
                what,
                from: None,
                to,
                tapped: false,
                transformed: false,
                under: None,
                order: None,
            } if matches!(what.quant, Quant::One | Quant::UpTo(i::Amount::N(_)))
                && matches!(what.filter.posts.as_slice(), [Post::FromAmong(_)])
                && self.chosen_to(what, to) =>
            {
                let chosen = i::Effect::Move {
                    what: Objects {
                        quant: Quant::Bound(0),
                        filter: i::Filter::default(),
                    },
                    from: None,
                    to: to.clone(),
                    tapped: false,
                    transformed: false,
                    under: None,
                    order: None,
                };
                self.choose_one = what.quant == Quant::One;
                let lowered = self.with(std::slice::from_ref(what), &[chosen]);
                // Unread if `with` refused before reaching it.
                self.choose_one = false;
                return lowered;
            }
            // Wargling's "until end of turn, this creature gets +1/+0 and
            // creatures you control gain trample": one stated duration for
            // each part that states none of its own (CR 611.2a), each part's
            // objects fixed as it begins (CR 611.2c), so each lowers as if it
            // said "until end of turn" itself.
            i::Effect::During {
                dur: i::Duration::UntilEndOfTurn,
                then,
            } if until_end_of_turn_said_before(then).is_some() => {
                let parts = until_end_of_turn_said_before(then).expect("matched in the guard");
                let mut out = Vec::new();
                for part in &parts {
                    out.extend(self.effect(part)?);
                }
                return Ok(out);
            }
            // "Until end of turn, this land becomes a 3/3 black Beholder
            // creature with menace and \"Whenever this creature attacks,
            // exile target card from defending player's graveyard.\"":
            // what it becomes and the quoted ability, one effect on its
            // source alone (CR 611.2c, 613.1f). Quoted for another object,
            // the ability would be that object's card's to carry, not this
            // one's, so it isn't read here.
            i::Effect::During {
                dur: i::Duration::UntilEndOfTurn,
                then,
            } if then
                .iter()
                .any(|e| matches!(e, i::Effect::GrantAbility { .. })) =>
            {
                let mut ops = Vec::new();
                let mut quoted = Vec::new();
                for e in then {
                    match e {
                        i::Effect::GrantAbility {
                            what,
                            ability,
                            dur: i::Duration::Permanent,
                        } if itself(what) => match &**ability {
                            i::Ability::Triggered { .. } => quoted.push(Quoted::of(ability)),
                            _ => {
                                return Err(
                                    "a quoted ability other than a triggered one, granted until end of turn".into(),
                                )
                            }
                        },
                        i::Effect::Becomes {
                            what,
                            dur: i::Duration::Permanent,
                            ..
                        } if itself(what) => {
                            let r = resolution(e).map_err(|_| node())?;
                            if !r.counters.is_empty() {
                                return Err(node());
                            }
                            ops.extend(r.ops);
                        }
                        _ => return Err(format!("{} beside a quoted ability it grants", short(e))),
                    }
                }
                Effect::GrantsItself { ops, quoted }
            }
            i::Effect::During {
                dur: i::Duration::ThisTurn,
                then,
            } if damage_this_turn(then).is_some() => {
                damage_this_turn(then).expect("matched in the guard")?
            }
            // "If that creature would die this turn, exile it instead"
            // (Magma Spray): a replacement effect (CR 614.1a) on the one
            // object, until cleanup (CR 514.2).
            i::Effect::During {
                dur: i::Duration::ThisTurn,
                then,
            } if matches!(then.as_slice(), [i::Effect::Replacement { event, .. }]
                if matches!(&**event, i::Event::Dies(_))) =>
            {
                let [i::Effect::Replacement { event, instead }] = then.as_slice() else {
                    unreachable!("matched in the guard")
                };
                let i::Event::Dies(dies) = &**event else {
                    unreachable!("matched in the guard")
                };
                // "That creature", "that creature or planeswalker": the
                // object named again by its types, which the dying (CR
                // 700.4) doesn't depend on.
                let named_by_types = |f: &i::Filter| {
                    f.kind.is_none()
                        && f.posts.is_empty()
                        && f.or.is_none()
                        && !f.alts.is_empty()
                        && f.alts.iter().all(|a| {
                            matches!(a.as_slice(), [Adj::Type(t)] if t == "creature" || t == "planeswalker")
                        })
                };
                if !matches!(dies.quant, Quant::Bound(_) | Quant::Introduced(_))
                    || !named_by_types(&dies.filter)
                {
                    return Err("a death replaced of other than that one creature".into());
                }
                let [i::Effect::Exile(exiled)] = instead.as_slice() else {
                    return Err("a death this turn replaced by other than exile".into());
                };
                if exiled.quant != dies.quant || exiled.filter != i::Filter::default() {
                    return Err("a death replaced by exiling another object".into());
                }
                Effect::ExileIfDiesThisTurn(self.obj(dies)?)
            }
            // A Good Day to Die's "When that creature dies this turn, you
            // draw a card": its instructions read apart from this one's,
            // which they name nothing of.
            i::Effect::During {
                dur: i::Duration::ThisTurn,
                then,
            } if matches!(
                then.as_slice(),
                [i::Effect::DelayedWhen {
                    event: i::Event::Dies(_),
                    ..
                }]
            ) =>
            {
                let [i::Effect::DelayedWhen {
                    event: i::Event::Dies(dies),
                    then,
                }] = then.as_slice()
                else {
                    unreachable!("matched in the guard")
                };
                // "That creature": the object named again as a creature,
                // and nothing more.
                if !matches!(dies.quant, Quant::Bound(_) | Quant::Introduced(_))
                    || dies.filter.kind.is_some()
                    || !dies.filter.posts.is_empty()
                    || dies.filter.or.is_some()
                    || dies.filter.alts != [vec![Adj::Type("creature".into())]]
                {
                    return Err("a death this turn of other than that one creature".into());
                }
                let of = self.obj(dies)?;
                let mut inner = Scope::new(&[]);
                // A spell's delayed trigger is attached to nothing either.
                inner.spell = self.spell;
                inner.delayed = true;
                let effects = inner.effects(then)?;
                if !inner.program.targets.is_empty() {
                    return Err("a delayed trigger on a death with a target".into());
                }
                // It resolves as a trigger, with no record of what was paid
                // to cast the spell that made it.
                if reads_paid(&effects) {
                    return Err(UNSPELLED_PAID.into());
                }
                Effect::WhenDiesThisTurn { of, effects }
            }
            // "…, where X is the number of Goblins on the battlefield".
            i::Effect::Where { then, x } => {
                let amount = match x {
                    // "the number of cards revealed this way": the cards
                    // the reveal before bound, whatever they are.
                    i::Amount::CountOf(o)
                        if o.quant == Quant::Plural
                            && o.filter
                                == (i::Filter {
                                    kind: Some(i::Noun::Card),
                                    posts: vec![Post::Marked(i::Marked::Revealed)],
                                    ..i::Filter::default()
                                }) =>
                    {
                        Amount::PerBound {
                            each: 1,
                            slot: self
                                .revealed
                                .ok_or("cards revealed by nothing the engine binds")?,
                        }
                    }
                    // "The number of counters on ~", a count of cards in
                    // graveyards or of permanents: read as any amount is.
                    i::Amount::CountOf(_) => self.resolved_amount(x)?,
                    // Converge's "where X is the number of colors of mana
                    // spent to cast this spell".
                    i::Amount::ManaSpentToCast(o) | i::Amount::ColorsOfManaSpentToCast(o)
                        if self.spell && !self.delayed && itself(o) =>
                    {
                        self.resolved_amount(x)?
                    }
                    // Ajani, Caller of the Pride's "where X is your life
                    // total".
                    i::Amount::LifeTotal(i::Player::You) => self.resolved_amount(x)?,
                    // Ouroboroid's "where X is this creature's power": one
                    // object's, read as each instruction using X is applied
                    // (CR 107.3c, 608.2h), as it is or last existed. Of
                    // one permanent, the only characteristics the game
                    // reads, and by one instruction: each reads X anew,
                    // after what the ones before it changed.
                    i::Amount::PowerOf(o) | i::Amount::ToughnessOf(o) => {
                        if then.len() > 1 {
                            return Err(
                                "X as a power or toughness read by several instructions".into()
                            );
                        }
                        let obj = match self.read_of(o)? {
                            obj @ (Obj::Itself
                            | Obj::Triggering
                            | Obj::Attached
                            | Obj::Tapped
                            | Obj::Sacrificed
                            | Obj::SacrificedBy(_)) => obj,
                            obj @ Obj::Target(s)
                                if matches!(self.program.targets[s], TargetSpec::Permanent(_)) =>
                            {
                                obj
                            }
                            _ => {
                                return Err(
                                    "X as the power or toughness of other than one permanent"
                                        .into(),
                                )
                            }
                        };
                        match x {
                            i::Amount::PowerOf(_) => Amount::PowerOf(obj),
                            _ => Amount::ToughnessOf(obj),
                        }
                    }
                    i::Amount::ManaValueOf(o)
                        if self.cast_spell.is_some() && self.let_binder(o) == self.cast_spell =>
                    {
                        self.reads_mana_value.set(true);
                        Amount::CastSpellManaValue
                    }
                    // Aberrant Manawurm's "where X is the amount of mana
                    // spent to cast that spell": the trigger's record of
                    // the spell cast, fixed once its total cost was paid
                    // (CR 601.2h).
                    i::Amount::ManaSpentToCast(o) if self.is_cast_spell(o) => {
                        self.reads_spent.set(true);
                        Amount::CastSpellManaSpent
                    }
                    i::Amount::Greatest {
                        stat: i::Stat::ManaValue,
                        among,
                    } if among.quant == Quant::Plural
                        && among.filter
                            == (i::Filter {
                                kind: Some(i::Noun::Card),
                                posts: vec![Post::Marked(i::Marked::Discarded)],
                                ..i::Filter::default()
                            }) =>
                    {
                        Amount::GreatestManaValueOf(
                            self.discarded
                                .ok_or("cards discarded by nothing the engine binds")?,
                        )
                    }
                    other => return Err(format!("X as {}", short(other))),
                };
                if self.x.replace(amount).is_some() {
                    return Err("an X within an X".into());
                }
                let lowered = self.effects(then);
                self.x = None;
                return lowered;
            }
            i::Effect::Search {
                who,
                zones,
                what,
                and,
                ..
            } if and.is_empty() => {
                let Cards::Bound(into) = self.cards(what)? else {
                    return Err(node());
                };
                let (described, goes) = self
                    .described
                    .get(&into)
                    .cloned()
                    .ok_or("a search for what no binder describes")?;
                let who = self.who(who)?;
                // Their own library: "your library", or "their library"
                // of the player searching.
                match (zones.as_slice(), who) {
                    ([i::Zone::Library(i::Player::You)], Who::You)
                    | ([i::Zone::Library(i::Player::That)], Who::ControllerOf(_)) => {}
                    _ => return Err(format!("{} of another library", node())),
                }
                self.whose.insert(into, who);
                self.searched.insert(into);
                Effect::Search {
                    who,
                    filter: card_filter(&described)?,
                    into,
                    goes,
                    reveals: self.revealing.contains(&into),
                    up_to: self.counted_search.get(&into).cloned(),
                }
            }
            // A card looked at is hidden to all but its controller until
            // revealed (CR 400.2, 701.20a).
            i::Effect::Reveal { what, .. } if matches!(self.cards(what), Ok(Cards::Bound(s)) if self.looked.contains(&s)) =>
            {
                let Ok(Cards::Bound(cards)) = self.cards(what) else {
                    unreachable!("matched")
                };
                let into = self.new_slot();
                self.revealed = Some(into);
                Effect::Reveal { cards, into }
            }
            // A card found is named as it is found, so revealing it shows
            // no one anything the engine doesn't know.
            i::Effect::Reveal { what, .. } if self.cards(what).is_ok() => return Ok(vec![]),
            // Kozilek, Butcher of Truth's "its owner shuffles their
            // graveyard into their library".
            i::Effect::ShuffleInto { who, what }
                if what.filter.posts == [Post::In(i::Zone::Graveyard(i::Player::That))] =>
            {
                let who = self.who(who)?;
                let Who::Target(player) = who else {
                    return Err(
                        "cards shuffled from the graveyard of other than a target player".into(),
                    );
                };
                let (n, up_to) = match &what.quant {
                    Quant::Target {
                        n: i::Amount::N(n),
                        up_to,
                    } => (*n, *up_to),
                    q => return Err(format!("cards shuffled into a library of {}", short(q))),
                };
                // Exactly n: whether n cards of that one player's graveyard
                // can be chosen (CR 601.2c, 603.3d) is no one slot's legal
                // list, which holds every graveyard's.
                if !up_to {
                    return Err("exactly some target cards from a target player's graveyard".into());
                }
                let filter = graveyard_card_filter(&what.filter)?;
                let word = self.program.targets.len();
                let slots = (0..n)
                    .map(|_| {
                        let spec = TargetSpec::GraveyardCardOf {
                            filter: filter.clone(),
                            player,
                            word,
                        };
                        self.slot(if up_to {
                            TargetSpec::UpToOne(Box::new(spec))
                        } else {
                            spec
                        })
                    })
                    .collect();
                Effect::ShuffleTargetsIntoLibrary { who, slots }
            }
            // Gaea's Blessing's "shuffle your graveyard into your library".
            i::Effect::ShuffleZones {
                who: i::Player::You,
                zones,
            } if zones == &[i::Zone::Graveyard(i::Player::You)] => {
                Effect::ShuffleGraveyardIntoLibrary(Who::You)
            }
            i::Effect::ShuffleZones { who, zones } => match zones.as_slice() {
                // "Their" is the subject's only when the subject is one
                // player named before it.
                [i::Zone::Graveyard(i::Player::That)] => match self.who(who)? {
                    w @ (Who::Target(_) | Who::OwnerOfSource) => {
                        Effect::ShuffleGraveyardIntoLibrary(w)
                    }
                    _ => return Err(node()),
                },
                _ => return Err(node()),
            },
            i::Effect::Shuffle(p) => Effect::Shuffle(match p {
                i::Player::ControllerOf(o) => match self.cards(o) {
                    Ok(Cards::Bound(slot)) => *self.whose.get(&slot).ok_or_else(node)?,
                    _ => self.who(p)?,
                },
                p => self.who(p)?,
            }),
            // Invert Polarity's "flip a coin", once: two flips' "if you
            // win the flip" would name either.
            i::Effect::FlipCoin => {
                // "You may flip a coin" (Goblin Bomb): one declined flips
                // nothing, which "if you win the flip" doesn't read yet.
                if self.in_may {
                    return Err("a coin flip in a \"may\"".into());
                }
                if self.flipped {
                    return Err("a second coin flip".into());
                }
                self.flipped = true;
                Effect::FlipCoin { who: Who::You }
            }
            // Invert Polarity's "gain control of that spell" (CR 112.2),
            // the target spell a `Let` binds.
            i::Effect::GainControl {
                what,
                dur: i::Duration::Permanent,
            } if matches!(what.quant, Quant::Introduced(_) | Quant::Bound(_))
                && what.filter.kind == Some(i::Noun::Spell) =>
            {
                let Obj::Target(slot) = self.obj(what)? else {
                    return Err(node());
                };
                if !matches!(self.program.targets[slot], TargetSpec::Spell(_)) {
                    return Err(format!("{} of a permanent", node()));
                }
                Effect::GainControlOfSpell(slot)
            }
            // "and you may choose new targets for it", of that spell.
            i::Effect::May {
                who: i::Player::You,
                then,
            } if matches!(then.as_slice(), [i::Effect::ChooseNewTargets(o)]
                if matches!(o.quant, Quant::Introduced(_) | Quant::Bound(_))) =>
            {
                let [i::Effect::ChooseNewTargets(o)] = then.as_slice() else {
                    unreachable!("matched")
                };
                let Obj::Target(slot) = self.obj(o)? else {
                    return Err(node());
                };
                if !matches!(self.program.targets[slot], TargetSpec::Spell(_)) {
                    return Err(format!("{} of a permanent", node()));
                }
                Effect::MayChooseNewTargets(slot)
            }
            // Galvanic Discharge's "Choose target creature or
            // planeswalker": the target is chosen as the spell is cast
            // (CR 115.1a, 601.2c), and nothing is done as it resolves.
            i::Effect::Choose(i::Choice::Objects(o))
                if matches!(o.quant, Quant::Introduced(_) | Quant::Bound(_))
                    && o.filter == i::Filter::default() =>
            {
                return match self.obj(o)? {
                    Obj::Target(_) => Ok(vec![]),
                    _ => Err("a choice of other than a target".into()),
                };
            }
            // "You may pay any amount of {E}": the payer chooses how
            // much, each {E} one counter removed (CR 107.14), none being
            // the "may" declined.
            i::Effect::May { who, then }
                if matches!(then.as_slice(), [i::Effect::Pay { who: payer, cost }]
                    if payer == who
                        && matches!(cost.as_slice(), [i::Cost::PayEnergy(i::Amount::AnyAmount)])) =>
            {
                if self.energy_paid {
                    return Err("energy paid by two instructions".into());
                }
                self.energy_paid = true;
                Effect::PayEnergy {
                    who: self.who(who)?,
                }
            }
            // "Each opponent may put any number of artifact, creature,
            // enchantment, and/or land cards from their hand onto the
            // battlefield" (Tempting Wurm): no card is a choice "any
            // number" offers (CR 107.1c), so the "may" is in the choice;
            // "each player may put an artifact, creature, enchantment, or
            // land card" (Show and Tell) is up to one, the "may" its none.
            i::Effect::May {
                who: by @ (i::Player::EachOpponent | i::Player::Each),
                then,
            } => match then.as_slice() {
                [i::Effect::Move {
                    what,
                    from: None,
                    to: i::Zone::Battlefield,
                    tapped,
                    transformed: false,
                    under: None,
                    order: None,
                }] if matches!(what.quant, Quant::AnyNumber | Quant::One)
                    && what.filter.posts == [Post::In(i::Zone::Hand(i::Player::That))] =>
                {
                    let filter = hand_card(&Objects {
                        quant: Quant::One,
                        filter: i::Filter {
                            posts: Vec::new(),
                            ..what.filter.clone()
                        },
                    })?;
                    let into = self.new_slot();
                    return Ok(vec![
                        Effect::PutFromHands {
                            whose: match by {
                                i::Player::Each => Whose::Each,
                                _ => Whose::Opponents,
                            },
                            filter,
                            up_to: (what.quant == Quant::One).then_some(1),
                            into,
                        },
                        Effect::HandsToBattlefield {
                            cards: Cards::Bound(into),
                            tapped: *tapped,
                        },
                    ]);
                }
                _ => return Err(format!("a \"may\" of Player::{}", short(by))),
            },
            // Electrodominance's "You may cast a spell with mana value X
            // or less from your hand without paying its mana cost.": a
            // card of the hand cast as the instruction resolves (CR
            // 608.2g, 118.9), or none.
            i::Effect::May {
                who: i::Player::You,
                then,
            } if matches!(
                then.as_slice(),
                [i::Effect::Cast {
                    verb: i::CastVerb::Cast,
                    payment: i::Payment::Free,
                    dur: i::Duration::Permanent,
                    what,
                }] if what.quant == Quant::One
                    && what.filter.kind == Some(i::Noun::Spell)
                    && what.filter.posts.contains(&Post::CastFrom(i::Zone::Hand(i::Player::You)))
            ) =>
            {
                let [i::Effect::Cast { what, .. }] = then.as_slice() else {
                    unreachable!("matched in the guard")
                };
                let i::Filter {
                    alts,
                    posts,
                    or: None,
                    ..
                } = &what.filter
                else {
                    return Err("a spell cast from a hand of either of two kinds".into());
                };
                if !alts.is_empty() {
                    return Err("a spell cast from a hand of a kind".into());
                }
                let mut max = None;
                for post in posts {
                    match post {
                        Post::CastFrom(i::Zone::Hand(i::Player::You)) => {}
                        Post::With(i::Compare {
                            stat: i::Stat::ManaValue,
                            op: i::Op::Le,
                            value,
                        }) if max.is_none() => {
                            unfloored(value)?;
                            max = Some(self.resolved_amount(value)?)
                        }
                        other => return Err(format!("a spell cast from a hand {}", short(other))),
                    }
                }
                Effect::CastFromHand {
                    max: max.ok_or("a spell of any mana value cast from a hand")?,
                }
            }
            // Feldon's "Until the end of your next turn, you may play that
            // card.": the one chosen from among the cards exiled this way,
            // as for all of them. Or the cards exiled themselves: Reckless
            // Impulse's "Exile the top two cards of your library. Until the
            // end of your next turn, you may play those cards.", and Breya's
            // Apprentice's "that card", the one exiled.
            // "You may play that card this turn", Territorial Bruntar's
            // "You may cast that card this turn": the same, until the turn's
            // cleanup, and with "cast" no land among them played. Lightning,
            // Security Sergeant's "You may play that card for as long as you
            // control ~": while its source stays under your control.
            i::Effect::May {
                who: i::Player::You,
                then,
            } if matches!(
                then.as_slice(),
                [i::Effect::Cast {
                    verb: i::CastVerb::Play | i::CastVerb::Cast,
                    payment: i::Payment::ManaCost,
                    dur,
                    what,
                }] if bound_card(what).is_some() && permission_lasts(dur).is_some()
            ) =>
            {
                let [i::Effect::Cast {
                    what, verb, dur, ..
                }] = then.as_slice()
                else {
                    unreachable!("matched")
                };
                let k = bound_card(what).expect("matched");
                let cards = self
                    .found(k)
                    .ok_or("a card played that no instruction binds")??;
                let exiled = self.exiled_this_way()?;
                if cards != exiled && self.among.get(&cards) != Some(&exiled) {
                    return Err("a card played from among other than the cards exiled".into());
                }
                Effect::MayPlayExiled {
                    cards,
                    // CR 116.2a, 305.9, 601.3: a land is played, never cast.
                    lands: *verb == i::CastVerb::Play,
                    until: permission_lasts(dur).expect("matched"),
                    any_type: false,
                }
            }
            // "You may play cards exiled this way until the end of your
            // next turn": a permission given as it resolves, the "may"
            // answered each time a card is played, not now.
            i::Effect::May {
                who: i::Player::You,
                then,
            } if matches!(
                then.as_slice(),
                [i::Effect::Cast {
                    verb: i::CastVerb::Play,
                    payment: i::Payment::ManaCost,
                    dur: i::Duration::UntilEndOfYourNextTurn,
                    what,
                }] if what.quant == Quant::Plural
                    && what.filter
                        == i::Filter {
                            kind: Some(i::Noun::Card),
                            posts: vec![Post::Marked(i::Marked::Exiled)],
                            ..i::Filter::default()
                        }
            ) =>
            {
                let cards = self.exiled_this_way()?;
                Effect::MayPlayExiled {
                    cards,
                    lands: true,
                    until: ExiledFor::EndOfYourNextTurn,
                    any_type: false,
                }
            }
            // "You may play an additional land this turn": a permission,
            // used or not as lands are played (CR 305.2).
            i::Effect::May {
                who: i::Player::You,
                then,
            } if matches!(
                then.as_slice(),
                [i::Effect::ExtraLandPlays {
                    dur: i::Duration::ThisTurn,
                    ..
                }]
            ) =>
            {
                let [i::Effect::ExtraLandPlays { n: k, .. }] = then.as_slice() else {
                    unreachable!("matched in the guard")
                };
                Effect::ExtraLandsThisTurn(n(k)?)
            }
            // "You may pay {X}. If you do, create X 1/1 white Soldier
            // creature tokens" (Decree of Justice): an X no cost set,
            // chosen as it resolves (CR 107.3f), and paid as a cost of the
            // instructions after it (CR 118.12), which read it. Only
            // tokens: the replay reads the X back from the tokens made,
            // and an X paid for cards drawn or life gained it can't.
            i::Effect::May { who, then }
                if matches!(then.split_first(), Some((i::Effect::Pay { cost, .. }, rest))
                    if matches!(cost.as_slice(), [i::Cost::Mana(m)] if m.0.iter().any(|s| s == "X"))
                        && !rest.is_empty()
                        && rest.iter().all(|e| matches!(e, i::Effect::Create { .. }))) =>
            {
                // CR 107.3a, 107.3c: an X a "where" or the ability's own
                // cost defines isn't chosen. A cycle trigger's X is its
                // cycling cost's only if that has an {X} (`CycledX`
                // refuses otherwise), so `cycled_x` doesn't define it.
                if self.x.is_some() || self.cost_x {
                    return Err("a \"you may pay {X}\" within an X".into());
                }
                let Some((i::Effect::Pay { who: payer, cost }, rest)) = then.split_first() else {
                    unreachable!("matched")
                };
                let [i::Cost::Mana(m)] = cost.as_slice() else {
                    unreachable!("matched")
                };
                if payer != who {
                    return Err(format!("a \"may\" whose {} pays", short(payer)));
                }
                let (xs, base): (Vec<_>, Vec<_>) = m.0.iter().cloned().partition(|s| s == "X");
                let base = crate::mana::ManaCost::from_symbols(&i::Mana(base))?;
                let who = self.who(who)?;
                let outer_x = self.x.replace(Amount::PaidX);
                let outer_may = std::mem::replace(&mut self.in_may, true);
                let then = self.effects(rest);
                self.in_may = outer_may;
                self.x = outer_x;
                Effect::MayPayX {
                    who,
                    symbols: xs.len() as u32,
                    base,
                    then: then?,
                }
            }
            // "That permanent's controller may sacrifice a land of their
            // choice. If the player does, they may copy this spell": the
            // sacrifice is the price of what follows, so the "may" is
            // offered only to a player who controls enough to pay it (CR
            // 608.2d), and "the player" after it is the one who paid. Only
            // where what it buys is a copy of the spell: the log prints
            // neither the sacrifice nor the choice, and the replay reads
            // them from the copy's line alone. Any other "may" priced by
            // a sacrifice is the arm after this one's.
            i::Effect::May { who, then }
                if matches!(then.as_slice(), [i::Effect::Sacrifice { who: w, what }, i::Effect::May { who: i::Player::That, then: copy }]
                    if w == who
                        && what.quant == Quant::One
                        && self.made_by(what).is_none()
                        && matches!(copy.as_slice(), [i::Effect::Copy { what, except, .. }]
                            if what.quant == Quant::SelfRef && what.filter == i::Filter::default() && except.is_empty())) =>
            {
                let lowered = self.who(who)?;
                let sacrifice = self.effect(&then[0])?;
                if !matches!(sacrifice.as_slice(), [Effect::SacrificeChosen { who: w, .. }] if *w == lowered)
                {
                    return Err("a \"may\" priced by a sacrifice the engine can't ask".into());
                }
                let mut then = sacrifice;
                then.push(Effect::May(lowered, vec![Effect::CopySelf]));
                Effect::May(lowered, then)
            }
            // "You may pay {2}{G}. If you do, return target creature card
            // from your graveyard to your hand" (Genesis): the mana paid
            // as a cost of what follows (CR 118.12), offered only to a
            // player who can pay it (CR 608.2d).
            i::Effect::May { who, then }
                if matches!(then.split_first(), Some((i::Effect::Pay { who: payer, cost }, rest))
                    if payer == who
                        && !rest.is_empty()
                        && matches!(cost.as_slice(), [i::Cost::Mana(m)] if !m.0.iter().any(|s| s == "X"))) =>
            {
                let Some((i::Effect::Pay { cost, .. }, rest)) = then.split_first() else {
                    unreachable!("matched")
                };
                let [i::Cost::Mana(m)] = cost.as_slice() else {
                    unreachable!("matched")
                };
                let owed = crate::mana::ManaCost::from_symbols(m)?;
                let who = self.who(who)?;
                let outer = std::mem::replace(&mut self.in_may, true);
                let then = self.effects(rest);
                self.in_may = outer;
                Effect::MayPayMana {
                    who,
                    owed,
                    then: then?,
                }
            }
            // Crossway Troublemakers's "you may pay 2 life. If you do, draw
            // a card": the life paid as a cost of what follows (CR 118.12),
            // offered only to a player with that much (CR 119.4). Only a
            // number: Madame Null's "life equal to its power" stays
            // refused.
            i::Effect::May { who, then }
                if matches!(then.split_first(), Some((i::Effect::Pay { who: payer, cost }, rest))
                    if payer == who
                        && !rest.is_empty()
                        && matches!(cost.as_slice(), [i::Cost::PayLife(i::Amount::N(_))])) =>
            {
                let Some((i::Effect::Pay { cost, .. }, rest)) = then.split_first() else {
                    unreachable!("matched")
                };
                let [i::Cost::PayLife(i::Amount::N(life))] = cost.as_slice() else {
                    unreachable!("matched")
                };
                let who = self.who(who)?;
                let outer = std::mem::replace(&mut self.in_may, true);
                let then = self.effects(rest);
                self.in_may = outer;
                Effect::MayPayLife {
                    who,
                    life: Amount::N(*life),
                    then: then?,
                }
            }
            // Springbloom Druid's "you may sacrifice a land. If you do,
            // search …": the sacrifice is the price of what follows, so
            // the "may" is offered only to a player who controls enough to
            // pay all of it (CR 608.2d), and what follows is followed only
            // if it was paid (CR 608.2c). The player who sacrifices is the
            // one asked, and chooses which as it resolves (CR 608.2d,
            // 701.21a).
            i::Effect::May {
                who: i::Player::You,
                then,
            } if matches!(then.first(), Some(i::Effect::Sacrifice { who: i::Player::You, what })
                if matches!(what.quant, Quant::One | Quant::Another | Quant::N(i::Amount::N(_)))
                    && self.made_by(what).is_none()) =>
            {
                let who = self.who(&i::Player::You)?;
                let price = self.effect(&then[0])?;
                if !matches!(price.as_slice(), [Effect::SacrificeChosen { who: w, .. }] if *w == who)
                {
                    return Err("a \"may\" priced by a sacrifice the engine can't ask".into());
                }
                let outer = std::mem::replace(&mut self.in_may, true);
                let rest = self.effects(&then[1..]);
                self.in_may = outer;
                Effect::May(who, price.into_iter().chain(rest?).collect())
            }
            i::Effect::May { who, then } => {
                // "Target opponent may investigate": the action is theirs,
                // and lowers as the controller's.
                if *who != i::Player::You
                    && then.iter().any(|e| matches!(e, i::Effect::Action { .. }))
                {
                    return Err(format!("a keyword action by Player::{}", short(who)));
                }
                // CR 701.68b is checked as the "may" is offered, of its
                // first instruction: one after something else in it
                // depends on what that did first.
                if then
                    .iter()
                    .skip(1)
                    .any(|e| matches!(e, i::Effect::Action { name, .. } if name == "blight"))
                {
                    return Err("a \"may\" that blights after something else".into());
                }
                let who = self.who(who)?;
                let outer = std::mem::replace(&mut self.in_may, true);
                let then = self.effects(then);
                self.in_may = outer;
                Effect::May(who, then?)
            }
            i::Effect::RevealTop { who, whose, n: k } => {
                let whose = self.library_of(who, whose)?;
                let into = self.made();
                self.whose.insert(into, whose);
                Effect::RevealTop {
                    whose,
                    n: top_n(self, k)?,
                    into,
                    blind: false,
                }
            }
            // CR 700.3: "An opponent separates those cards into two
            // piles". With several opponents, which of them does is the
            // controller's choice, which the game asks only of a game
            // with one.
            i::Effect::SeparatePiles {
                who: i::Player::AnOpponent,
                what,
                n: 2,
                faces: i::PileFaces::Up,
            } => {
                let Cards::Bound(from) = self.cards(what)? else {
                    return Err(node());
                };
                let into = self.new_slot();
                self.piles = Some((from, into));
                Effect::SeparatePiles { from, into }
            }
            i::Effect::LookAtTop { who, whose, n: k } => {
                let whose = self.library_of(who, whose)?;
                let into = self.made();
                self.whose.insert(into, whose);
                self.looked.insert(into);
                Effect::LookAtTop {
                    whose,
                    n: top_n(self, k)?,
                    into,
                }
            }
            // "that player puts it into their hand": the instruction is
            // theirs to follow, and no choice is in it.
            i::Effect::Performed { by, effect } => match &**effect {
                // "Each opponent exiles a card from their hand": a card of
                // their own choosing, each in turn, then all at once (CR
                // 101.4).
                i::Effect::Exile(o)
                    if o.quant == Quant::One
                        && o.filter
                            == (i::Filter {
                                kind: Some(i::Noun::Card),
                                posts: vec![Post::In(i::Zone::Hand(i::Player::That))],
                                ..i::Filter::default()
                            }) =>
                {
                    Effect::ExileFromHand(match by {
                        i::Player::Each => Whose::Each,
                        i::Player::EachOpponent => Whose::Opponents,
                        other => {
                            return Err(format!(
                                "a card exiled from the hand of Player::{}",
                                short(other)
                            ))
                        }
                    })
                }
                i::Effect::GainControl {
                    what,
                    dur: i::Duration::Permanent,
                } => Effect::GainControl {
                    // Wishclaw Talisman's "An opponent gains control of
                    // this artifact".
                    who: match by {
                        i::Player::AnOpponent => Who::AnOpponent,
                        by => self.who(by)?,
                    },
                    of: self.obj(what)?,
                },
                // Fateful Absence's "Its controller investigates": the
                // Clue is theirs (CR 701.16a, 111.2), its controller read
                // as it last existed once destroyed (CR 608.2h).
                i::Effect::Action {
                    by: None,
                    name,
                    n: None,
                } if name == "investigate" && matches!(by, i::Player::ControllerOf(_)) => {
                    let who = self.who(by)?;
                    // Only a target permanent's controller is read as it
                    // last existed; a spell's would make no Clue.
                    let permanent = match who {
                        Who::ControllerOf(Obj::Target(t)) => {
                            matches!(self.program.targets[t], TargetSpec::Permanent(_))
                        }
                        _ => false,
                    };
                    if !permanent {
                        return Err(
                            "a keyword action by the controller of other than a target permanent"
                                .into(),
                        );
                    }
                    let lowered = self.effect(effect)?;
                    let [one] = <[Effect; 1]>::try_from(lowered)
                        .map_err(|_| "investigate as more than one instruction")?;
                    match one {
                        Effect::Create {
                            n,
                            token,
                            size,
                            counters,
                            tapped,
                            attacking,
                            into,
                            ..
                        } => Effect::Create {
                            who,
                            n,
                            token,
                            size,
                            counters,
                            tapped,
                            attacking,
                            into,
                        },
                        other => unreachable!("investigate lowers to a Clue: {other:?}"),
                    }
                }
                // Trip Up's "Target nonland permanent's owner puts it on
                // their choice of the top or bottom of their library": the
                // owner of the very permanent moved, who chooses the end
                // as it resolves (CR 608.2d) of their own library, where
                // it goes (CR 400.3).
                i::Effect::Move {
                    what,
                    from: None,
                    to: i::Zone::TopOrBottomOfLibrary(i::Player::That),
                    tapped: false,
                    transformed: false,
                    under: None,
                    order: None,
                } => {
                    let i::Player::OwnerOf(owner) = by else {
                        return Err(format!(
                            "a choice of the top or bottom of a library by Player::{}",
                            short(by)
                        ));
                    };
                    let on = self.on(what)?;
                    let On::One(Obj::Target(t)) = on else {
                        return Err(
                            "a choice of the top or bottom of a library of other than one target"
                                .into(),
                        );
                    };
                    if self.on(owner)? != on {
                        return Err("a choice of the top or bottom of a library by the owner of another object".into());
                    }
                    let mut spec = &self.program.targets[t];
                    while let TargetSpec::UpToOne(s) | TargetSpec::OfWord { spec: s, .. } = spec {
                        spec = s;
                    }
                    if !matches!(
                        spec,
                        TargetSpec::Permanent(_) | TargetSpec::PermanentManaValueX { .. }
                    ) {
                        return Err("a choice of the top or bottom of a library for a target other than a permanent".into());
                    }
                    Effect::ToOwnersLibraryOwnersChoice(on)
                }
                // A keyword action lowers as its controller's: another
                // player's Clue (CR 701.16a) would be made for the wrong
                // one.
                i::Effect::Action { .. } if *by != i::Player::You => {
                    return Err(format!("a keyword action by Player::{}", short(by)))
                }
                // "An opponent chooses target creature they control": a
                // target the spell's controller doesn't choose (CR 601.2c).
                i::Effect::Choose(_) if *by != i::Player::You => {
                    return Err(format!("a choice by Player::{}", short(by)))
                }
                // "That player returns it to the battlefield": under the
                // control of the player following the instruction (CR
                // 110.2a), which the battlefield arms read as the
                // ability's controller. A card found as the ability
                // resolves (Erode's "its controller may search their
                // library for a basic land card, put it onto the
                // battlefield tapped") is put there by its searcher.
                i::Effect::Move {
                    what,
                    to: i::Zone::Battlefield,
                    under: None,
                    ..
                } if *by != i::Player::You
                    && !matches!(what.quant,
                        Quant::Introduced(i) | Quant::Bound(i) if self.found(i.into()).is_some()) =>
                {
                    return Err(format!(
                        "a card put onto the battlefield by Player::{}",
                        short(by)
                    ))
                }
                _ => return self.effect(effect),
            },
            i::Effect::Move {
                what,
                from: None,
                to,
                tapped,
                transformed: false,
                under: None,
                order,
            } if self.found_cards(what).is_ok() => {
                let (cards, from) = self.found_cards(what)?;
                // Cards exiled, or chosen from among them, are in exile,
                // which no `FoundIn` moves from: read as the library's they
                // would move nothing.
                // "The rest" of cards exiled is in exile too.
                let exiled = self.exiled;
                if let Cards::Rest { from, .. } = &cards {
                    if exiled == Some(*from) {
                        return Err("cards in exile moved as found cards".into());
                    }
                }
                if let Cards::Bound(slot) = &cards {
                    if exiled.is_some()
                        && (Some(*slot) == exiled || self.among.get(slot).copied() == exiled)
                    {
                        return Err("cards in exile moved as found cards".into());
                    }
                }
                // Of milled cards, a hand, the top of their owner's
                // library and the battlefield are the destinations a
                // graveyard's card is moved to yet.
                if from == FoundIn::Graveyard {
                    // All of them a filter matches only into a hand yet.
                    if !matches!(cards, Cards::Bound(_)) && !matches!(to, i::Zone::Hand(_)) {
                        return Err(format!(
                            "{} of all the milled cards a filter matches",
                            node()
                        ));
                    }
                    match (to, order) {
                        (i::Zone::Hand(_), None)
                        | (
                            i::Zone::OwnersLibraryTop | i::Zone::TopOfLibrary(i::Player::You),
                            None,
                        ) => {}
                        (i::Zone::Battlefield, None) => {
                            let Cards::Bound(slot) = cards else {
                                unreachable!("refused above")
                            };
                            return Ok(vec![Effect::FromGraveyardToBattlefield {
                                from: GraveyardCards::Found(slot),
                                tapped: *tapped,
                                into: self.new_slot(),
                            }]);
                        }
                        _ => return Err(format!("{} of milled cards", node())),
                    }
                }
                if *tapped && *to != i::Zone::Battlefield {
                    return Err(node());
                }
                let that = match to {
                    i::Zone::BottomOfLibrary(i::Player::That) => Some(self.who(&i::Player::That)?),
                    _ => None,
                };
                let that = that.as_ref();
                match (to, order) {
                    // A card chosen from a hand is in one already.
                    (i::Zone::Hand(_), None) if from == FoundIn::Hand => {
                        return Err("a card chosen from a hand put into a hand".into())
                    }
                    (i::Zone::Hand(p), None) => Effect::ToHand {
                        from,
                        who: match (p, &cards) {
                            (i::Player::You, _) => Who::You,
                            (i::Player::That, Cards::Bound(slot)) => {
                                *self.whose.get(slot).ok_or_else(node)?
                            }
                            _ => return Err(node()),
                        },
                        cards,
                    },
                    (i::Zone::OwnersLibraryTop, Some(i::Order::Any) | None) => Effect::ToLibrary {
                        cards,
                        top: true,
                        from,
                        order: Arranged::Chosen,
                    },
                    // "Put the card on top of your library": its owner's,
                    // where a card bound for another's library goes (CR
                    // 400.3).
                    (i::Zone::TopOfLibrary(i::Player::You), None) => Effect::ToLibrary {
                        cards,
                        top: true,
                        from,
                        order: Arranged::Chosen,
                    },
                    (i::Zone::Battlefield, None) => Effect::ToBattlefield {
                        who: match &cards {
                            Cards::Bound(slot) => self.whose.get(slot).copied().unwrap_or(Who::You),
                            _ => Who::You,
                        },
                        cards,
                        tapped: *tapped,
                        counters: None,
                    },
                    // "The other on the bottom of your library": with no
                    // order said, its owner arranges them, as for "in any
                    // order" (CR 401.4).
                    (i::Zone::BottomOfLibrary(i::Player::You), Some(i::Order::Any) | None) => {
                        Effect::ToLibrary {
                            cards,
                            top: false,
                            from,
                            order: Arranged::Chosen,
                        }
                    }
                    // Vendilion Clique's "that player … puts it on the
                    // bottom of their library", of a card chosen from that
                    // player's hand: a card in a hand is in its owner's
                    // (CR 400.3), so "their library" is the owner's, where
                    // it goes.
                    (i::Zone::BottomOfLibrary(i::Player::That), None)
                        if matches!(&cards, Cards::Bound(slot)
                            if self.in_hand.contains(slot)
                                && that.is_some() && self.whose.get(slot) == that) =>
                    {
                        Effect::ToLibrary {
                            cards,
                            top: false,
                            from,
                            order: Arranged::Chosen,
                        }
                    }
                    // "The rest on the bottom of your library in a random
                    // order": chance orders them, not their owner.
                    (i::Zone::BottomOfLibrary(i::Player::You), Some(i::Order::Random)) => {
                        Effect::ToLibrary {
                            cards,
                            top: false,
                            from,
                            order: Arranged::Random,
                        }
                    }
                    (i::Zone::Graveyard(i::Player::You), None) => {
                        Effect::ToGraveyard { cards, from }
                    }
                    _ => return Err(format!("{} of found cards", node())),
                }
            }
            // "If you win the flip, …", "If you lose the flip, …" of the
            // coin this ability flipped before (CR 705.2).
            i::Effect::If {
                cond: i::Condition::WonFlip(won),
                then,
                ..
            } if self.flipped => Effect::IfWonFlip {
                won: *won,
                then: self.effects(then)?,
            },
            i::Effect::If { cond, then, .. } if paid_condition(cond).is_some() => {
                let (by, was) = paid_condition(cond).expect("matched");
                if !self.spell {
                    return Err(UNSPELLED_PAID.into());
                }
                let slots = self.program.targets.len();
                let then = self.effects(then)?;
                if by != Paid::Kicker && self.program.targets.len() != slots {
                    return Err(unchosen_target(by).into());
                }
                Effect::Kicked { by, was, then }
            }
            // "If the gift was promised, …" (CR 702.174k). A target in it
            // would be chosen only if the gift was promised (CR 702.174m),
            // which the casting never asks.
            i::Effect::If {
                cond: i::Condition::GiftPromised,
                then,
                ..
            } => {
                let slots = self.program.targets.len();
                let then = self.effects(then)?;
                if self.program.targets.len() != slots {
                    return Err("a target chosen only if the gift was promised".into());
                }
                Effect::Gifted { then }
            }
            // Opus's "If five or more mana was spent to cast that spell",
            // and Muse Seeker's "unless" of it: the trigger's record of
            // the spell cast, not an amount the game still has.
            i::Effect::If { cond, then, .. }
                if matches!(
                    cond,
                    i::Condition::AmountIs {
                        n: i::Amount::ManaSpentToCast(_),
                        ..
                    }
                ) =>
            {
                Effect::IfCheck {
                    check: self
                        .check(cond)
                        .ok_or("an if of the mana spent on other than the spell cast")?,
                    holds: true,
                    then: self.effects(then)?,
                }
            }
            i::Effect::If {
                cond: i::Condition::Not(c),
                then,
                ..
            } if matches!(
                &**c,
                i::Condition::AmountIs {
                    n: i::Amount::ManaSpentToCast(_),
                    ..
                }
            ) =>
            {
                Effect::IfCheck {
                    check: self
                        .check(c)
                        .ok_or("an if of the mana spent on other than the spell cast")?,
                    holds: false,
                    then: self.effects(then)?,
                }
            }
            // Anthropological Mission's "Then discard a card unless this
            // enchantment has three or more quest counters on it": followed
            // when the comparison doesn't hold, which is the opposite
            // comparison. "Unless it equals" has no opposite `Cmp`.
            i::Effect::If {
                cond: i::Condition::Not(c),
                then,
                ..
            } if matches!(&**c, i::Condition::AmountIs { op, .. } if *op != i::Op::Eq) => {
                let i::Condition::AmountIs { n: k, op, value } = &**c else {
                    unreachable!("matched in the guard")
                };
                Effect::IfAmount {
                    n: self.if_amount(k)?,
                    cmp: match op {
                        i::Op::Ge => Cmp::Below,
                        i::Op::Gt => Cmp::AtMost,
                        i::Op::Le => Cmp::Above,
                        i::Op::Lt => Cmp::AtLeast,
                        i::Op::Eq => unreachable!("matched in the guard"),
                    },
                    than: self.if_amount(value)?,
                    then: self.effects(then)?,
                }
            }
            // Dawnhand Eulogist's "Then if there is an Elf card in your
            // graveyard, …": a card the description matches in that zone
            // (CR 109.2a), looked for after the instructions before it
            // (CR 608.2c) and once, as it is followed (CR 608.2h). A card
            // there the engine doesn't know, or can't read, refuses rather
            // than being read as one that doesn't match.
            i::Effect::If {
                cond: i::Condition::ThereAre(os),
                then,
                ..
            } if matches!(os.as_slice(), [o] if o.quant == Quant::One
                && o.filter.posts.contains(&Post::In(i::Zone::Graveyard(i::Player::You)))) =>
            {
                let [o] = os.as_slice() else {
                    unreachable!("matched in the guard")
                };
                Effect::IfAmount {
                    n: Amount::CardsInGraveyards {
                        whose: Whose::Yours,
                        named: None,
                        filter: graveyard_card_filter(&o.filter)?,
                    },
                    cmp: Cmp::AtLeast,
                    than: Amount::N(1),
                    then: self.effects(then)?,
                }
            }
            // "If there are four or more chorus counters on ~", "if its
            // toughness is less than or equal to the number of cards in
            // your graveyard": two amounts compared as it is followed.
            i::Effect::If {
                cond: i::Condition::AmountIs { n: k, op, value },
                then,
                ..
            } => Effect::IfAmount {
                n: self.if_amount(k)?,
                cmp: cmp(*op),
                than: self.if_amount(value)?,
                then: self.effects(then)?,
            },
            // "If this is the second time this ability has resolved this
            // turn": a spell, resolving once, has no such count.
            i::Effect::If {
                cond: i::Condition::NthResolution(n),
                then,
                ..
            } => {
                if self.spell {
                    return Err("a spell's count of its own resolutions".into());
                }
                Effect::IfNthResolution {
                    n: *n,
                    then: self.effects(then)?,
                }
            }
            // Infusion's "If you gained life this turn, that creature's
            // controller loses 3 life": what happened this turn, read as
            // the instruction is followed (CR 608.2c), "you" its
            // controller (CR 109.5).
            i::Effect::If { cond, then, .. } if this_turn(cond).is_some() => Effect::IfThisTurn {
                cond: this_turn(cond).expect("matched")?,
                holds: true,
                then: self.effects(then)?,
            },
            // Chart a Course's "Then discard a card unless you attacked
            // this turn": followed only if it didn't happen.
            i::Effect::If {
                cond: i::Condition::Not(c),
                then,
                ..
            } if this_turn(c).is_some() => Effect::IfThisTurn {
                cond: this_turn(c).expect("matched")?,
                holds: false,
                then: self.effects(then)?,
            },
            // "Then if it has no ice counters on it" (Thing in the Ice), of
            // the ability's source, as it is or last existed (CR 608.2h).
            i::Effect::If { cond, then, .. } if source_has_no_counters(cond).is_some() => {
                let kind = source_has_no_counters(cond).expect("matched");
                Effect::IfAmount {
                    n: Amount::CountersOnItself(counter(kind).ok_or_else(node)?),
                    cmp: Cmp::Eq,
                    than: Amount::N(0),
                    then: self.effects(then)?,
                }
            }
            // Dual-Sun Technique's "If it has a +1/+1 counter on it", and
            // "if it has no … counters on it", of its target: one or more
            // of the kind, or none, as it is followed (CR 608.2c).
            i::Effect::If { cond, then, .. } if target_has_counter(cond).is_some() => {
                let (what, kind, has) = target_has_counter(cond).expect("matched");
                let on = self.obj(what)?;
                if !matches!(on, Obj::Target(s)
                    if matches!(self.program.targets[s], TargetSpec::Permanent(_)))
                {
                    return Err(format!(
                        "{} of counters on other than a target permanent",
                        node()
                    ));
                }
                Effect::IfAmount {
                    n: Amount::CountersOn(on, counter(kind).ok_or_else(node)?),
                    cmp: if has { Cmp::AtLeast } else { Cmp::Eq },
                    than: Amount::N(if has { 1 } else { 0 }),
                    then: self.effects(then)?,
                }
            }
            // Rapier Wit's "If it's your turn, put a stun counter on it",
            // Zealous Display's "If it's not your turn, untap those
            // creatures", Retrieve the Esper's "If this spell was cast from a
            // graveyard", Dose of Dawnglow's "Then if it isn't your main
            // phase": checked as the instruction is followed (CR 608.2c),
            // the instructions after it followed only if it holds. Only a
            // check that always reads is negated, so a reading refused as
            // false is never followed as its negation.
            i::Effect::If { cond, then, .. }
                if check(cond).is_some()
                    || matches!(cond, i::Condition::NotYourTurn)
                    || not_your_main_phase(cond) =>
            {
                let (check, holds) = match cond {
                    i::Condition::NotYourTurn => (Check::YourTurn, false),
                    c if not_your_main_phase(c) => (Check::YourMainPhase, false),
                    c => (check(c).expect("matched"), true),
                };
                Effect::IfCheck {
                    check,
                    holds,
                    then: self.effects(then)?,
                }
            }
            i::Effect::If {
                cond: i::Condition::YouControl(o),
                then,
                ..
            } => {
                let control = you_control(o)?;
                // Read with no source (`Game`'s `IfControl`), so "another"
                // can't be.
                if control.any_of.iter().any(|f| f.0.contains(&Pred::Other)) {
                    return Err("an instruction's condition on another permanent".into());
                }
                Effect::IfControl {
                    control,
                    then: self.effects(then)?,
                }
            }
            // The Spot's Portal's "You lose 2 life unless you control a
            // Villain": followed when the count doesn't hold, which is the
            // opposite count.
            i::Effect::If {
                cond: i::Condition::Not(c),
                then,
                ..
            } if matches!(&**c, i::Condition::YouControl(_)) => {
                let i::Condition::YouControl(o) = &**c else {
                    unreachable!("matched in the guard")
                };
                let mut control = you_control(o)?;
                if control.any_of.iter().any(|f| f.0.contains(&Pred::Other)) {
                    return Err("an instruction's condition on another permanent".into());
                }
                control.count = match control.count {
                    Count::AtLeast(0) => {
                        return Err("an instruction unless you control any number".into())
                    }
                    Count::AtLeast(k) => Count::AtMost(k - 1),
                    Count::AtMost(k) => Count::AtLeast(k + 1),
                };
                Effect::IfControl {
                    control,
                    then: self.effects(then)?,
                }
            }
            // "If an instant or sorcery card is revealed this way": the
            // card the reveal before bound, if it matches.
            i::Effect::If {
                cond:
                    i::Condition::DoneThisWay {
                        what,
                        how: i::Marked::Revealed,
                    },
                then,
                ..
            } if self.revealed.is_some() => Effect::IfCard {
                card: self.revealed.expect("checked"),
                filter: card_filter(what)?,
                otherwise: false,
                then: self.effects(then)?,
            },
            // Raven Eagle's "If a creature card is exiled this way": the
            // card the exile before bound, if it matches.
            i::Effect::If {
                cond:
                    i::Condition::DoneThisWay {
                        what,
                        how: i::Marked::Exiled,
                    },
                then,
                ..
            } => Effect::IfCard {
                card: self.exiled_this_way()?,
                filter: card_filter(what)?,
                otherwise: false,
                then: self.effects(then)?,
            },
            // Town Greeter's "If you put a Town card into your hand this
            // way, you gain 2 life", Pulsar Squadron Ace's "If you didn't
            // put a card into your hand this way, put a +1/+1 counter on
            // this creature": the card the "may" before chose and put
            // there, if it matches, none chosen none put.
            i::Effect::If { cond, then, .. } if put_into_hand_this_way(cond).is_some() => {
                let (what, holds) = put_into_hand_this_way(cond).expect("matched");
                let slot = match self.put_in_hand {
                    Some((slot, 1)) if self.hand_puts == 1 => slot,
                    Some(_) => {
                        return Err(
                            "a card put into a hand this way among other instructions that put \
                             cards there"
                                .into(),
                        )
                    }
                    None => {
                        return Err(
                            "a card put into a hand this way by nothing the engine binds".into(),
                        )
                    }
                };
                let n = if what.filter.alts.is_empty() && what.filter.or.is_none() {
                    Amount::PerBound { each: 1, slot }
                } else {
                    Amount::PerFound {
                        each: 1,
                        slot,
                        filter: card_filter(what)?,
                    }
                };
                Effect::IfAmount {
                    n,
                    cmp: if holds { Cmp::AtLeast } else { Cmp::Eq },
                    than: Amount::N(if holds { 1 } else { 0 }),
                    then: self.effects(then)?,
                }
            }
            i::Effect::Transform(o) if itself(o) => Effect::Transform,
            i::Effect::BecomesCopy {
                what,
                of,
                dur: i::Duration::Permanent,
                except,
            } if itself(what) => Effect::BecomeCopy {
                of: self.obj(of)?,
                except: excepts(except, None)?,
            },
            // "If it's blue", "it" a target the spell's `Let` binds.
            i::Effect::If {
                cond: i::Condition::Is { what, filter },
                then,
                ..
            } if matches!(what.quant, Quant::Bound(k) | Quant::Introduced(k)
                    if self.found(k.into()).is_none())
                && self.restates(what) =>
            {
                let on = self.obj(what)?;
                if !matches!(on, Obj::Target(_) | Obj::Triggering) {
                    return Err(node());
                }
                let filter = objects(&Objects {
                    quant: Quant::All,
                    filter: filter.clone(),
                })?;
                if filter.0.iter().any(|p| !p.of_characteristics()) {
                    return Err(match on {
                        Obj::Target(_) => format!("{} of a target relative to its source", node()),
                        _ => format!("{} of a trigger's object by more than its type", node()),
                    });
                }
                match on {
                    Obj::Target(target) => Effect::IfTarget {
                        target,
                        filter,
                        past: false,
                        then: self.effects(then)?,
                    },
                    _ => Effect::IfTriggering {
                        filter,
                        then: self.effects(then)?,
                    },
                }
            }
            // Seedship Impact's "If its mana value was 2 or less", of the
            // target permanent it destroyed: as it is, or as it last
            // existed if it has left (CR 608.2h), which `compared` reads.
            // Only a power, toughness or mana value against a number: any
            // other amount "was" is of an earlier moment, and falls through
            // to be refused. The guard doesn't check that an instruction
            // before moved the object; every card that prints this does.
            i::Effect::If {
                cond: i::Condition::Past(was),
                then,
                ..
            } if matches!(
                &**was,
                i::Condition::AmountIs {
                    n: i::Amount::PowerOf(_)
                        | i::Amount::ToughnessOf(_)
                        | i::Amount::ManaValueOf(_),
                    value: i::Amount::N(_),
                    ..
                }
            ) =>
            {
                let i::Condition::AmountIs { n: k, op, value } = &**was else {
                    unreachable!("matched in the guard")
                };
                Effect::IfAmount {
                    n: self.if_amount(k)?,
                    cmp: cmp(*op),
                    than: self.if_amount(value)?,
                    then: self.effects(then)?,
                }
            }
            // "If that land was nonbasic", of a target permanent: as it is,
            // or as it last existed if it has left (CR 608.2h). A spell
            // gone from the stack has no such reading here.
            i::Effect::If {
                order,
                cond: i::Condition::Past(was),
                then,
            } if matches!(**was, i::Condition::Is { .. }) => {
                // Scavenging Ooze's "If it was a creature card", of the
                // target card from a graveyard it exiled: what it was
                // there, its card's own characteristics (CR 608.2h).
                let i::Condition::Is { what, filter } = &**was else {
                    unreachable!("matched in the guard")
                };
                if let Some(slot) = self.graveyard_binder(what) {
                    // "card": what a card in a graveyard is, saying no more.
                    if !matches!(filter.kind, None | Some(i::Noun::Card)) {
                        return Err(format!("{} of a card as another kind", node()));
                    }
                    let filter = objects(&Objects {
                        quant: Quant::All,
                        filter: i::Filter {
                            kind: None,
                            ..filter.clone()
                        },
                    })?;
                    if filter.0.iter().any(|p| !p.of_characteristics()) {
                        return Err(format!(
                            "{} of a card by more than its characteristics",
                            node()
                        ));
                    }
                    return Ok(vec![Effect::IfTarget {
                        target: slot?,
                        filter,
                        past: true,
                        then: self.effects(then)?,
                    }]);
                }
                let now = i::Effect::If {
                    order: *order,
                    cond: (**was).clone(),
                    then: then.clone(),
                };
                match self.effect(&now)?.as_slice() {
                    [Effect::IfTarget {
                        target,
                        filter,
                        past: false,
                        then,
                    }] if matches!(self.program.targets[*target], TargetSpec::Permanent(_)) => {
                        Effect::IfTarget {
                            target: *target,
                            filter: filter.clone(),
                            past: true,
                            then: then.clone(),
                        }
                    }
                    _ => return Err("If(Past) of other than a target permanent".into()),
                }
            }
            i::Effect::If {
                cond: i::Condition::Is { what, filter },
                then,
                ..
            } => {
                let Cards::Bound(card) = self.cards(what)? else {
                    return Err(node());
                };
                Effect::IfCard {
                    card,
                    filter: card_filter(&Objects {
                        quant: Quant::One,
                        filter: filter.clone(),
                    })?,
                    otherwise: false,
                    then: self.effects(then)?,
                }
            }
            i::Effect::Move {
                what,
                from: None,
                to: i::Zone::Battlefield,
                tapped,
                transformed: false,
                under: None,
                order: None,
            } if what.filter.posts.last() == Some(&Post::In(i::Zone::Hand(i::Player::You))) => {
                let (_, posts) = what.filter.posts.split_last().expect("a hand");
                let mana_value = match posts {
                    [] => None,
                    [Post::With(i::Compare {
                        stat: i::Stat::ManaValue,
                        op,
                        value: value @ i::Amount::CountOf(_),
                    })] => Some((
                        cmp(*op),
                        self.resolved_amount(value)
                            .map_err(|e| format!("{} with a mana value counted: {e}", node()))?,
                    )),
                    // "with mana value X or less …, where X is the number
                    // of attacking creatures you control": the X a `Where`
                    // counts.
                    [Post::With(i::Compare {
                        stat: i::Stat::ManaValue,
                        op,
                        value: value @ i::Amount::X,
                    })] if self.x.is_some() => Some((
                        cmp(*op),
                        self.resolved_amount(value)
                            .map_err(|e| format!("{} with a mana value counted: {e}", node()))?,
                    )),
                    _ => return Err(format!("{} with a mana value", node())),
                };
                Effect::PutFromHand {
                    filter: hand_card(&Objects {
                        quant: what.quant.clone(),
                        filter: i::Filter {
                            posts: Vec::new(),
                            ..what.filter.clone()
                        },
                    })?,
                    tapped: *tapped,
                    mana_value,
                    attacking: false,
                    into: None,
                }
            }
            // CR 508.4: "put … from your hand onto the battlefield tapped
            // and attacking", the card the put instruction chooses.
            i::Effect::EntersAttacking {
                effect: m,
                at: i::Recipient::ControllerChooses,
            } if matches!(&**m, i::Effect::Move {
                    what,
                    from: None,
                    to: i::Zone::Battlefield,
                    ..
                } if what.filter.posts.last() == Some(&Post::In(i::Zone::Hand(i::Player::You)))) =>
            {
                match self.effect(m)?.as_slice() {
                    [Effect::PutFromHand {
                        filter,
                        tapped,
                        mana_value,
                        attacking: false,
                        into: None,
                    }] => Effect::PutFromHand {
                        filter: filter.clone(),
                        tapped: *tapped,
                        mana_value: mana_value.clone(),
                        attacking: true,
                        into: None,
                    },
                    _ => return Err("EntersAttacking of other than a card put from a hand".into()),
                }
            }
            _ => return Err(node()),
        }])
    }

    /// "Search target opponent's graveyard, hand, and library for up to
    /// four cards with that name and exile them. That player shuffles,
    /// then draws a card for each card exiled from their hand this way.":
    /// all of it one instruction, since which zone each card was found in
    /// is what the draws count.
    fn search_named(&mut self, n: u32, then: &[i::Effect]) -> Result<Vec<Effect>, String> {
        let [i::Effect::Search {
            who: i::Player::You,
            zones,
            either: false,
            what,
            and,
        }, i::Effect::Exile(exiled), i::Effect::Shuffle(shuffler), rest @ ..] = then
        else {
            return Err("cards with the chosen name found other than to be exiled".into());
        };
        let found = |o: &Objects, q: Quant| o.quant == q && o.filter == i::Filter::default();
        if !and.is_empty() || !found(what, Quant::Introduced(0)) || !found(exiled, Quant::Bound(0))
        {
            return Err("cards with the chosen name found other than to be exiled".into());
        }
        let [i::Zone::Graveyard(p), i::Zone::Hand(i::Player::That), i::Zone::Library(i::Player::That)] =
            zones.as_slice()
        else {
            return Err("a search for cards with the chosen name of other zones".into());
        };
        let whose = self.who(p)?;
        if self.who(shuffler)? != whose {
            return Err("a library shuffled other than the one searched".into());
        }
        match rest {
            [i::Effect::ForEach {
                each, then: drawn, ..
            }] if each.quant == Quant::Plural
                && each.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Card),
                        posts: vec![Post::MarkedFrom {
                            how: i::Marked::Exiled,
                            from: i::Zone::Hand(i::Player::That),
                        }],
                        ..i::Filter::default()
                    })
                && matches!(drawn.as_slice(), [i::Effect::Draw { who, n: i::Amount::N(1) }]
                    if self.who(who).as_ref() == Ok(&whose)) => {}
            _ => return Err("after a search for cards with the chosen name".into()),
        }
        Ok(vec![Effect::SearchNamed { whose, up_to: n }])
    }

    /// `With`: the cards an instruction makes or finds, bound for the
    /// rest of the list (`then`), "what the first instruction makes"
    /// (`Made`) or "one of them" (`N(1)` from among a binder's cards).
    /// Portent of Calamity's "For each card type, you may exile a card of
    /// that type from among them. Put the rest into your graveyard. You
    /// may cast a spell from among the exiled cards without paying its
    /// mana cost if you exiled four or more cards this way. Then put the
    /// rest of the exiled cards into your hand.": `made` the cards exiled,
    /// one per card type (CR 205.2a), from among cards found before. The
    /// cast is read but not run: four or more exiled refuses by name.
    fn exile_one_per_type(
        &mut self,
        made: &Objects,
        then: &[i::Effect],
    ) -> Result<Vec<Effect>, String> {
        let unread =
            || Err::<Vec<Effect>, String>("an exile per card type of another shape".into());
        let [Post::FromAmong(among)] = made.filter.posts.as_slice() else {
            return unread();
        };
        if made.filter.kind.is_some() || !made.filter.alts.is_empty() || made.filter.or.is_some() {
            return unread();
        }
        if among.filter != i::Filter::default() {
            return unread();
        }
        let Cards::Bound(from) = self.cards(among)? else {
            return unread();
        };
        if self.in_hand.contains(&from) {
            return Err("an exile per card type from among cards in a hand".into());
        }
        let [i::Effect::ForEachCardType(each), rest @ ..] = then else {
            return unread();
        };
        let [i::Effect::May {
            who: i::Player::You,
            then: may,
        }] = each.as_slice()
        else {
            return unread();
        };
        let [i::Effect::Exile(x)] = may.as_slice() else {
            return unread();
        };
        let into = self.new_slot();
        self.withs.push(Some(into));
        let from_them = match x.filter.posts.as_slice() {
            [Post::OfThatType, Post::FromAmong(them)] if them.filter == i::Filter::default() => {
                self.cards(them)
            }
            _ => Err("an exile per card type of other than a card from among them".into()),
        };
        self.withs.pop();
        if x.quant != Quant::One
            || x.filter.kind != Some(i::Noun::Card)
            || !x.filter.alts.is_empty()
            || x.filter.or.is_some()
            || from_them? != Cards::Bound(from)
        {
            return unread();
        }
        let mut out = vec![Effect::ExileOnePerType { from, into }];
        self.among.insert(into, from);
        self.exiled = Some(into);
        self.exiles += 1;
        self.withs.push(Some(into));
        let lowered = self.exiled_then(into, rest);
        self.withs.pop();
        out.extend(lowered?);
        Ok(out)
    }

    /// What follows Portent of Calamity's exile, `exiled` innermost: "the
    /// rest" into the graveyard as any found cards are, then the cast and
    /// "the rest of the exiled cards into your hand".
    fn exiled_then(&mut self, exiled: Slot, rest: &[i::Effect]) -> Result<Vec<Effect>, String> {
        let [graveyard @ i::Effect::Move {
            to: i::Zone::Graveyard(i::Player::You),
            ..
        }, i::Effect::With { bind, then }] = rest
        else {
            return Err("an exile per card type followed by other instructions".into());
        };
        let mut out = self.effect(graveyard)?;
        let exiled_cards = |o: &Objects, l: &Self| {
            o.filter.kind == Some(i::Noun::Card)
                && o.filter.posts == [Post::Marked(i::Marked::Exiled)]
                && o.filter.alts.is_empty()
                && o.filter.or.is_none()
                && l.cards(&Objects {
                    quant: o.quant.clone(),
                    filter: i::Filter::default(),
                }) == Ok(Cards::Bound(exiled))
        };
        // "A spell from among the exiled cards".
        let spell = match bind.as_slice() {
            [o] if o.quant == Quant::One
                && o.filter.kind == Some(i::Noun::Spell)
                && o.filter.alts.is_empty()
                && o.filter.or.is_none() =>
            {
                matches!(o.filter.posts.as_slice(),
                    [Post::FromAmong(among)] if exiled_cards(among, self))
            }
            _ => false,
        };
        let [i::Effect::If {
            order: i::ClauseOrder::Trailing,
            cond: i::Condition::ThisWay(event),
            then: cast,
        }, i::Effect::Move {
            what: kept,
            from: None,
            to: i::Zone::Hand(i::Player::You),
            tapped: false,
            transformed: false,
            under: None,
            order: None,
        }] = then.as_slice()
        else {
            return Err("an exile per card type followed by other instructions".into());
        };
        let i::Event::Exiles {
            who: i::Player::You,
            what: counted,
        } = &**event
        else {
            return Err("an exile per card type followed by other instructions".into());
        };
        let i::Quant::AtLeast(i::Amount::N(least)) = counted.quant else {
            return Err("an exile per card type followed by other instructions".into());
        };
        let free_cast = matches!(cast.as_slice(), [i::Effect::May {
            who: i::Player::You,
            then: c,
        }] if matches!(c.as_slice(), [i::Effect::Cast {
            verb: i::CastVerb::Cast,
            what,
            payment: i::Payment::Free,
            dur: i::Duration::Permanent,
        }] if what.quant == Quant::Introduced(0) && what.filter == i::Filter::default()));
        // "The rest of the exiled cards": of the spell bound, those exiled.
        // Its "the exiled cards" is said inside the spell's binder, which
        // binds no slot here: one binder out.
        let rest_exiled = matches!(kept.quant, Quant::Rest { of: 0 })
            && kept.filter.kind.is_none()
            && kept.filter.alts.is_empty()
            && kept.filter.or.is_none()
            && matches!(kept.filter.posts.as_slice(), [Post::FromAmong(among)]
                if matches!(among.quant, Quant::Bound(k) if k > 0)
                    && exiled_cards(&Objects {
                        quant: match among.quant {
                            Quant::Bound(k) => Quant::Bound(k - 1),
                            _ => unreachable!("matched"),
                        },
                        filter: among.filter.clone(),
                    }, self));
        if !spell
            || !free_cast
            || !rest_exiled
            || counted.filter
                != (i::Filter {
                    kind: Some(i::Noun::Card),
                    ..i::Filter::default()
                })
        {
            return Err("an exile per card type followed by other instructions".into());
        }
        out.push(Effect::IfAmount {
            n: Amount::PerBound {
                each: 1,
                slot: exiled,
            },
            cmp: Cmp::AtLeast,
            than: Amount::N(least),
            then: vec![Effect::CastWithoutPaying(exiled)],
        });
        out.push(Effect::ToHand {
            cards: Cards::Bound(exiled),
            who: Who::You,
            from: FoundIn::Exile,
        });
        Ok(out)
    }

    fn with(&mut self, bind: &[Objects], then: &[i::Effect]) -> Result<Vec<Effect>, String> {
        let mut out = Vec::new();
        let slot = match bind {
            // Portent of Calamity's "For each card type, you may exile a
            // card of that type from among them": the cards exiled, made
            // by the instruction that follows.
            [o] if o.quant == Quant::Made
                && matches!(then.first(), Some(i::Effect::ForEachCardType(_))) =>
            {
                return self.exile_one_per_type(o, then);
            }
            [o] if o.quant == Quant::Made && o.filter == i::Filter::default() => {
                let s = self.new_slot();
                self.made = Some(s);
                s
            }
            // "Draw a card, then discard a card. … cast the discarded
            // card": the card discarded, which the player chooses (CR
            // 701.9b), bound for what follows.
            [o] if o.quant == Quant::One
                && o.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Card),
                        ..i::Filter::default()
                    })
                && matches!(then.first(), Some(i::Effect::Discard { what, .. })
                    if what.quant == Quant::Introduced(0) && what.filter == i::Filter::default()) =>
            {
                let Some(i::Effect::Discard { who, .. }) = then.first() else {
                    unreachable!("matched")
                };
                let into = self.new_slot();
                self.discarded = Some(into);
                out.push(Effect::Discard {
                    who: self.who(who)?,
                    n: 1,
                    into,
                    random: false,
                });
                self.withs.push(Some(into));
                let lowered = self.effects(&then[1..]);
                self.withs.pop();
                out.extend(lowered?);
                return Ok(out);
            }
            // A wish: "reveal a creature or land card you own from outside
            // the game and put it into your hand". The card is one the
            // player brings in (CR 400.11b), owned by them (CR 108.3), and
            // revealed as it comes, so the reveal shows the engine nothing
            // its name doesn't. Anything else done with it is refused.
            [o] if o.quant == Quant::One
                && o.filter.kind == Some(i::Noun::Card)
                && o.filter.posts.len() == 2
                && o.filter.posts.contains(&Post::Owner(i::Player::You))
                && o.filter.posts.contains(&Post::In(i::Zone::OutsideTheGame)) =>
            {
                let revealed = |q: &Quant| matches!(q, Quant::Introduced(0) | Quant::Bound(0));
                let [i::Effect::Reveal {
                    who: i::Player::You,
                    what: shown,
                }, i::Effect::Move {
                    what: moved,
                    from: None,
                    to: i::Zone::Hand(i::Player::You),
                    tapped: false,
                    transformed: false,
                    under: None,
                    order: None,
                }] = then
                else {
                    return Err(
                        "a card from outside the game other than revealed into your hand".into(),
                    );
                };
                if !revealed(&shown.quant)
                    || shown.filter != i::Filter::default()
                    || !revealed(&moved.quant)
                    || moved.filter != i::Filter::default()
                {
                    return Err(
                        "a card from outside the game other than revealed into your hand".into(),
                    );
                }
                let filter = card_filter(&Objects {
                    quant: Quant::One,
                    filter: i::Filter {
                        posts: Vec::new(),
                        ..o.filter.clone()
                    },
                })?;
                return Ok(vec![Effect::FromOutside(filter)]);
            }
            // "Reveal cards from the top of your library until you reveal a
            // creature card": the card found, which the binder describes,
            // and every card revealed with it, "the rest".
            [o] if o.quant == Quant::One
                && o.filter.kind == Some(i::Noun::Card)
                && matches!(then.first(), Some(i::Effect::UntilFound { until, .. })
                    if until.quant == Quant::Introduced(0) && until.filter == i::Filter::default()) =>
            {
                let Some(i::Effect::UntilFound {
                    who, verb, zone, ..
                }) = then.first()
                else {
                    unreachable!("matched")
                };
                let whose = match (who, zone) {
                    (i::Player::You, i::Zone::TopOfLibrary(i::Player::You)) => Who::You,
                    _ => {
                        return Err(format!(
                            "cards Player::{} reveals until one is found, from {}",
                            short(who),
                            short(zone)
                        ))
                    }
                };
                if !o.filter.posts.is_empty() {
                    return Err("cards revealed until one with a quality past its type".into());
                }
                let filter = card_filter(o)?;
                let exile = *verb == i::DigVerb::Exile;
                let all = self.new_slot();
                let into = self.new_slot();
                self.among.insert(into, all);
                self.whose.insert(all, whose);
                self.whose.insert(into, whose);
                if exile {
                    self.exiled = Some(all);
                    self.exiles += 1;
                }
                out.push(Effect::RevealUntil {
                    whose,
                    filter,
                    exile,
                    enters: moves_onto_battlefield(then),
                    into,
                    all,
                });
                self.withs.push(Some(into));
                let lowered = self.effects(&then[1..]);
                self.withs.pop();
                out.extend(lowered?);
                return Ok(out);
            }
            // Sneak Attack's "You may put a creature card from your hand
            // onto the battlefield. That creature gains haste.": the card
            // its controller chooses of their hand, if one matches (CR
            // 609.3), bound for what follows, which names the permanent it
            // became (CR 110.1).
            [o] if o.quant == Quant::One
                && matches!(o.filter.kind, Some(i::Noun::Card | i::Noun::PermanentCard))
                && o.filter.or.is_none()
                && o.filter.posts == [Post::In(i::Zone::Hand(i::Player::You))]
                && matches!(then.first(), Some(i::Effect::Move {
                    what,
                    from: None,
                    to: i::Zone::Battlefield,
                    transformed: false,
                    under: None,
                    order: None,
                    ..
                }) if what.quant == Quant::Introduced(0) && what.filter == i::Filter::default()) =>
            {
                let Some(i::Effect::Move { tapped, .. }) = then.first() else {
                    unreachable!("matched")
                };
                let into = self.new_slot();
                out.push(Effect::PutFromHand {
                    filter: hand_card(&Objects {
                        quant: Quant::One,
                        filter: i::Filter {
                            posts: Vec::new(),
                            ..o.filter.clone()
                        },
                    })?,
                    tapped: *tapped,
                    mana_value: None,
                    attacking: false,
                    into: Some(into),
                });
                self.entered.insert(
                    into,
                    i::Filter {
                        posts: Vec::new(),
                        ..o.filter.clone()
                    },
                );
                self.withs.push(Some(into));
                let lowered = self.effects(&then[1..]);
                self.withs.pop();
                out.extend(lowered?);
                return Ok(out);
            }
            // "Search your library for a basic land card": the card the
            // search finds, which it describes.
            [o] if o.quant == Quant::One
                && matches!(o.filter.kind, Some(i::Noun::Card | i::Noun::PermanentCard))
                && !o
                    .filter
                    .posts
                    .iter()
                    .any(|p| matches!(p, Post::FromAmong(_))) =>
            {
                let s = self.new_slot();
                self.described.insert(s, (o.clone(), goes(then, true)));
                if reveals_found(then) {
                    self.revealing.insert(s);
                }
                s
            }
            // "Search target opponent's graveyard, hand, and library for
            // up to four cards with that name and exile them": the name
            // chosen before (CR 201.4a), so a search of three zones at once.
            [o] if self.named
                && o.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Card),
                        posts: vec![Post::WithThatName],
                        ..i::Filter::default()
                    }) =>
            {
                let Quant::UpTo(i::Amount::N(n)) = o.quant else {
                    return Err(format!("{} cards with the chosen name", short(&o.quant)));
                };
                return self.search_named(n, then);
            }
            // "Search your library for up to two basic land cards": a
            // search for one, as many times, none finding what one before
            // found (CR 701.23a, 701.23h), the cards bound together.
            // Planar Engineering's "Search your library for four basic land
            // cards" is the same search: cards of a stated quality in a
            // hidden zone may go unfound even when they are there (CR
            // 701.23b). "Two cards", of no quality, must be found (CR
            // 701.23d), and a graveyard isn't hidden: neither is this.
            [o] if (matches!(o.quant, Quant::UpTo(i::Amount::N(_)))
                || matches!(o.quant, Quant::N(i::Amount::N(_)))
                    && !o.filter.alts.is_empty()
                    && matches!(then.first(), Some(i::Effect::Search { zones, .. })
                        if zones.iter().all(|z| matches!(z, i::Zone::Library(_)))))
                && o.filter.kind == Some(i::Noun::Card)
                && matches!(then.first(), Some(i::Effect::Search { what, .. })
                    if what.quant == Quant::Introduced(0) && what.filter == i::Filter::default()) =>
            {
                let (Quant::UpTo(i::Amount::N(n)) | Quant::N(i::Amount::N(n))) = o.quant else {
                    unreachable!("matched")
                };
                let goes = goes(then, false);
                let reveals = reveals_found(then);
                let one = Objects {
                    quant: Quant::One,
                    filter: o.filter.clone(),
                };
                let mut each = Vec::new();
                for _ in 0..n {
                    let s = self.new_slot();
                    self.described.insert(s, (one.clone(), goes));
                    if reveals {
                        self.revealing.insert(s);
                    }
                    self.withs.push(Some(s));
                    let search = self.effect(&then[0]);
                    self.withs.pop();
                    out.extend(search?);
                    each.push(s);
                }
                let into = self.new_slot();
                self.sizes.insert(into, n);
                if let Some(w) = each.first().and_then(|s| self.whose.get(s)).copied() {
                    self.whose.insert(into, w);
                }
                out.push(Effect::Gather { from: each, into });
                self.withs.push(Some(into));
                let lowered = self.effects(&then[1..]);
                self.withs.pop();
                out.extend(lowered?);
                return Ok(out);
            }
            // Kyoshi Island Plaza's "search your library for up to X basic
            // land cards, where X is the number of Shrines you control":
            // the same search, its number counted once as it starts (CR
            // 608.2h), so a search that finds up to that many.
            [o] if matches!(&o.quant, Quant::UpTo(k) if !matches!(k, i::Amount::N(_)))
                && o.filter.kind == Some(i::Noun::Card)
                && !o.filter.alts.is_empty()
                && matches!(then.first(), Some(i::Effect::Search { what, zones, .. })
                    if what.quant == Quant::Introduced(0)
                        && what.filter == i::Filter::default()
                        && zones.iter().all(|z| matches!(z, i::Zone::Library(_)))) =>
            {
                let Quant::UpTo(k) = &o.quant else {
                    unreachable!("matched")
                };
                let n = self.resolved_amount(k)?;
                let s = self.new_slot();
                self.described.insert(
                    s,
                    (
                        Objects {
                            quant: Quant::One,
                            filter: o.filter.clone(),
                        },
                        goes(then, false),
                    ),
                );
                if reveals_found(then) {
                    self.revealing.insert(s);
                }
                self.counted_search.insert(s, n);
                self.withs.push(Some(s));
                let lowered = self.effects(then);
                self.withs.pop();
                out.extend(lowered?);
                return Ok(out);
            }
            // "Put one pile into your hand": the controller chooses one
            // of the piles separated before, and the rest is the other.
            [o] if o.quant == Quant::N(i::Amount::N(1))
                && o.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Pile),
                        ..i::Filter::default()
                    }) =>
            {
                let (from, first) = self.piles.ok_or("one of piles no instruction made")?;
                let into = self.new_slot();
                self.among.insert(into, from);
                out.push(Effect::ChoosePile { from, first, into });
                into
            }
            // Feldon's "exile that many cards from the top of your library.
            // Choose one of them.": the cards exiled, face up (CR 406.3),
            // bound for what follows, "that many" the damage the trigger
            // event dealt.
            [o] if matches!(o.quant, Quant::N(_))
                && o.filter
                    == (i::Filter {
                        kind: Some(i::Noun::Card),
                        posts: vec![Post::In(i::Zone::TopOfLibrary(i::Player::You))],
                        ..i::Filter::default()
                    })
                && matches!(then.first(), Some(i::Effect::Exile(x))
                    if x.quant == Quant::Introduced(0) && x.filter == i::Filter::default()) =>
            {
                let Quant::N(k) = &o.quant else {
                    unreachable!("matched")
                };
                let n = match k {
                    i::Amount::N(k) => Amount::N(*k),
                    i::Amount::ThatMany if self.energy_paid => self.resolved_amount(k)?,
                    i::Amount::ThatMany if self.amount => self.resolved_amount(k)?,
                    other => return Err(format!("the top {} cards exiled", short(other))),
                };
                let into = self.new_slot();
                self.exiled = Some(into);
                self.exiles += 1;
                out.push(Effect::ExileTop {
                    whose: Who::You,
                    n,
                    into,
                    face_down: false,
                });
                self.withs.push(Some(into));
                let lowered = self.effects(&then[1..]);
                self.withs.pop();
                out.extend(lowered?);
                return Ok(out);
            }
            // "Put one of them into your hand", Stock Up's "Put two of
            // them into your hand and the rest on the bottom": that many
            // of the cards, each chosen, all of them when there are no
            // more (CR 609.3).
            // Only "N of them" itself, of more than one: any other filter
            // of more is the arms' below.
            [o] if o.quant == Quant::N(i::Amount::N(1))
                || matches!(o.quant, Quant::N(i::Amount::N(k)) if k > 1)
                    && o.filter.alts.is_empty()
                    && o.filter.kind.is_none()
                    && o.filter.or.is_none()
                    && matches!(o.filter.posts.as_slice(), [Post::FromAmong(_)]) =>
            {
                let Quant::N(i::Amount::N(n)) = o.quant else {
                    unreachable!("matched")
                };
                let from = match o.filter.posts.as_slice() {
                    [Post::FromAmong(among)] if o.filter.alts.is_empty() => {
                        match self.cards(among)? {
                            Cards::Bound(s) => s,
                            _ => return Err("one from among several kinds of cards".into()),
                        }
                    }
                    _ => return Err("With one of some cards".into()),
                };
                let into = self.new_slot();
                self.among.insert(into, from);
                out.push(if self.exiled == Some(from) {
                    Effect::ChooseAmongExiled { from, n, into }
                } else {
                    Effect::ChooseAmong { from, n, into }
                });
                // "Choose one of them": the choice the binder made, said
                // again.
                if let Some(i::Effect::Choose(i::Choice::Objects(c))) = then.first() {
                    if c.quant == Quant::Introduced(0) && c.filter == i::Filter::default() {
                        self.withs.push(Some(into));
                        let lowered = self.effects(&then[1..]);
                        self.withs.pop();
                        out.extend(lowered?);
                        mark_blind(&mut out, into);
                        return Ok(out);
                    }
                }
                into
            }
            // "Put up to two creature cards with total mana value 6 or
            // less from among them onto the battlefield": up to that many
            // of the cards found that the filter matches, their mana
            // values adding up to no more than the total (CR 202.3).
            // "You may reveal a Dinosaur or land card from among them and
            // put it into your hand": one, whose instructions are its
            // chooser's "may", is up to one, none chosen the "may"
            // declined, or none matching (CR 609.3).
            [o] if (matches!(o.quant, Quant::UpTo(i::Amount::N(_)))
                || o.quant == Quant::One
                    && (self.choose_one
                        || matches!(
                            then.first(),
                            Some(i::Effect::May {
                                who: i::Player::You,
                                ..
                            })
                        )))
                && matches!(o.filter.kind, Some(i::Noun::Card | i::Noun::PermanentCard))
                && o.filter
                    .posts
                    .iter()
                    .any(|p| matches!(p, Post::FromAmong(_))) =>
            {
                let up_to = match o.quant {
                    Quant::UpTo(i::Amount::N(n)) => n,
                    Quant::One => 1,
                    _ => unreachable!("matched"),
                };
                // "Put a land card from among them into your hand", with
                // no "may": one, if one matches (CR 609.3).
                let must = o.quant == Quant::One && std::mem::take(&mut self.choose_one);
                let mut from = None;
                let mut total_mana_value = None;
                for p in &o.filter.posts {
                    match p {
                        Post::FromAmong(among) if from.is_none() => {
                            from = Some(match self.found_cards(among)? {
                                (Cards::Bound(s), found_in) => (s, found_in),
                                _ => {
                                    return Err(
                                        "up to some from among several kinds of cards".into()
                                    )
                                }
                            })
                        }
                        Post::Total(i::Compare {
                            stat: i::Stat::ManaValue,
                            op: i::Op::Le,
                            value: i::Amount::N(k),
                        }) if total_mana_value.is_none() => total_mana_value = Some(*k),
                        _ => return Err(format!("up to some cards {}", short(p))),
                    }
                }
                let (from, found_in) = from.expect("matched");
                // "A permanent card" (Invasion of Ixalan's) is one of a
                // permanent's types (CR 110.4a).
                let filter = if o.filter.kind == Some(i::Noun::PermanentCard) {
                    hand_card(o)?
                } else {
                    card_filter(&Objects {
                        quant: Quant::One,
                        filter: i::Filter {
                            posts: Vec::new(),
                            ..o.filter.clone()
                        },
                    })?
                };
                let into = self.new_slot();
                self.among.insert(into, from);
                if found_in == FoundIn::Graveyard {
                    self.in_graveyard.insert(into);
                }
                out.push(Effect::ChooseMatching {
                    from,
                    found_in,
                    must,
                    up_to,
                    filter,
                    total_mana_value,
                    enters: moves_onto_battlefield(then),
                    reveals: reveals_chosen(then),
                    into,
                });
                // Its "may" first ("You may reveal it and put it into
                // your hand"): the card chosen is the "may" taken, none
                // declined, so one chosen and then kept back, left among
                // "the rest", can't be.
                if let (Quant::One, Some(i::Effect::May { then: taken, .. })) =
                    (&o.quant, then.first())
                {
                    self.withs.push(Some(into));
                    // Only its own instructions are under the "may".
                    let outer = std::mem::replace(&mut self.in_may, true);
                    let taken = self.effects(taken);
                    self.in_may = outer;
                    // Put there last, so nothing after in the "may" moved
                    // it on.
                    if taken.as_ref().is_ok_and(|t| {
                        matches!(t.last(), Some(Effect::ToHand {
                            cards: Cards::Bound(s),
                            who: Who::You,
                            ..
                        }) if *s == into)
                    }) {
                        self.put_in_hand = Some((into, self.hand_puts));
                    }
                    let lowered = taken.and_then(|mut t| {
                        t.extend(self.effects(&then[1..])?);
                        Ok(t)
                    });
                    self.withs.pop();
                    out.extend(lowered?);
                    mark_blind(&mut out, into);
                    return Ok(out);
                }
                into
            }
            // "Choose two cards in your hand drawn this turn".
            [o] if o.filter.kind == Some(i::Noun::Card)
                && o.filter.alts.is_empty()
                && o.filter.posts
                    == [Post::In(i::Zone::Hand(i::Player::You)), Post::DrawnThisTurn]
                && matches!(o.quant, Quant::N(i::Amount::N(_)))
                && matches!(then.first(), Some(i::Effect::Choose(i::Choice::Objects(c)))
                    if c.quant == Quant::Introduced(0) && c.filter == i::Filter::default()) =>
            {
                let Quant::N(i::Amount::N(n)) = o.quant else {
                    unreachable!("matched")
                };
                let into = self.new_slot();
                self.sizes.insert(into, n);
                self.in_hand.insert(into);
                out.push(Effect::ChooseDrawn { n, into });
                self.withs.push(Some(into));
                let lowered = self.effects(&then[1..]);
                self.withs.pop();
                out.extend(lowered?);
                return Ok(out);
            }
            // "Put a +1/+1 counter on each creature you control. Those
            // creatures gain vigilance": the permanents the filter matches
            // as the first instruction is followed, which "those" names
            // after it as the same objects.
            [o] if matches!(o.quant, Quant::Each | Quant::All | Quant::Plural)
                && of_permanents(&o.filter).is_some() =>
            {
                let on = self.on(o)?;
                let into = self.new_slot();
                self.made_objects.insert(into);
                self.mass.insert(into, o.filter.clone());
                out.push(Effect::BindEach { on, into });
                into
            }
            // Tribute to Hunger's "Target opponent sacrifices a creature of
            // their choice. You gain life equal to that creature's
            // toughness.", Rhovanion Rampager's "you may sacrifice another
            // creature. If you do, …": the sacrifice is of what the binder
            // says, and the permanent sacrificed is bound for what follows.
            [o] if matches!(o.quant, Quant::One | Quant::Another)
                && o.filter.kind.is_none()
                && matches!(then.first(), Some(first) if sacrifices_bound(first)) =>
            {
                let said = |e: &i::Effect| match e {
                    i::Effect::Sacrifice { who, .. } => i::Effect::Sacrifice {
                        who: who.clone(),
                        what: o.clone(),
                    },
                    i::Effect::May { who, then: may } => i::Effect::May {
                        who: who.clone(),
                        then: std::iter::once(i::Effect::Sacrifice {
                            who: i::Player::You,
                            what: o.clone(),
                        })
                        .chain(may[1..].iter().cloned())
                        .collect(),
                    },
                    _ => unreachable!("matched in the guard"),
                };
                let rest: Vec<i::Effect> = std::iter::once(said(&then[0]))
                    .chain(then[1..].iter().cloned())
                    .collect();
                let into = self.new_slot();
                self.sacrificing.insert(into, o.filter.clone());
                self.withs.push(Some(into));
                let lowered = self.effects(&rest);
                self.withs.pop();
                let mut lowered = lowered?;
                // The sacrifice is the first instruction, or the price of
                // the "may" that is.
                let first = match lowered.first_mut() {
                    Some(Effect::May(_, inner)) => inner.first_mut(),
                    first => first,
                };
                let Some(Effect::SacrificeChosen { into: bound, .. }) = first else {
                    return Err("a sacrifice bound as other than one chosen".into());
                };
                *bound = Some(into);
                out.extend(lowered);
                return Ok(out);
            }
            _ => return Err("With".into()),
        };
        self.withs.push(Some(slot));
        let lowered = self.effects(then);
        self.withs.pop();
        out.extend(lowered?);
        if self.made == Some(slot) {
            return Err("With a card no instruction makes".into());
        }
        // Living Wish's "a creature or land card you own from outside the
        // game", Commune with Dinosaurs's "a Dinosaur or land card from
        // among them": a card no search finds, which would otherwise be
        // none.
        if self.described.contains_key(&slot) && !self.searched.contains(&slot) {
            return Err("With a card no instruction finds".into());
        }
        mark_blind(&mut out, slot);
        Ok(out)
    }

    /// The effects of a spell or ability in order, where "Target player
    /// reveals their hand. You choose a nonland card from it. That player
    /// discards that card." is one instruction: the `With` binds the card
    /// chosen, and the discard names it.
    fn effects(&mut self, effects: &[i::Effect]) -> Result<Vec<Effect>, String> {
        // CR 207.2d: a flavour word ("I — Crescent Fang — Draw a card.",
        // "Sell Contraband — …") has no rules meaning: its instructions
        // are read as if it weren't there.
        if effects
            .iter()
            .any(|e| matches!(e, i::Effect::Labelled { .. }))
        {
            let flat: Vec<i::Effect> = effects
                .iter()
                .flat_map(|e| match e {
                    i::Effect::Labelled { then, .. } => then.clone(),
                    e => vec![e.clone()],
                })
                .collect();
            return self.effects(&flat);
        }
        let mut out = Vec::new();
        let mut k = 0;
        while k < effects.len() {
            // "Add {R}{R}. Until end of combat, you don't lose this mana
            // as steps and phases end": "this mana" is what the add just
            // before put in the pool.
            if matches!(effects[k], i::Effect::AddMana(_))
                && matches!(effects.get(k + 1), Some(i::Effect::During {
                    dur: i::Duration::UntilEndOfCombat,
                    then,
                }) if matches!(then.as_slice(), [i::Effect::KeepsMana {
                    who: i::Player::You,
                    mana: i::KeptMana::This,
                }]))
            {
                let add = self.effect(&effects[k])?;
                // "This mana" is counted as the add's was, at the same
                // point of the same resolution, so it is as much.
                let kept = match add.as_slice() {
                    [Effect::AddMana(m)] => Effect::KeepManaUntilEndOfCombat {
                        each: *m,
                        n: Amount::N(1),
                    },
                    [Effect::AddManaTimes { each, n }] => Effect::KeepManaUntilEndOfCombat {
                        each: *each,
                        n: n.clone(),
                    },
                    _ => {
                        return Err(
                            "mana kept until end of combat of other than one add of one kind"
                                .into(),
                        )
                    }
                };
                out.extend(add);
                out.push(kept);
                k += 2;
                continue;
            }
            // Chaos Spewer's "you may pay {2}. If you don't, blight 2.":
            // the same as "blight 2 unless you pay {2}" (CR 118.12a), and
            // asked as any "unless" is.
            if let (Some(i::Effect::May { who, then }), Some(i::Effect::IfYouDont(otherwise))) =
                (effects.get(k), effects.get(k + 1))
            {
                if let [i::Effect::Pay { who: payer, cost }] = then.as_slice() {
                    if let [i::Cost::Mana(m)] = cost.as_slice() {
                        if payer != who || m.0.iter().any(|s| s == "X") {
                            return Err(
                                "an \"if you don't\" after paying {X} or another's mana".into()
                            );
                        }
                        out.push(Effect::Unless {
                            who: self.who(who)?,
                            cost: UnlessCost::Mana(crate::mana::ManaCost::from_symbols(m)?),
                            otherwise: self.effects(otherwise)?,
                        });
                        k += 2;
                        continue;
                    }
                }
            }
            // Ainok Wayfarer's "You may put a land card from among them
            // into your hand. If you don't, put a +1/+1 counter on this
            // creature.": the card chosen is the "may" taken, so "if you
            // don't" is none chosen.
            if let (
                Some(
                    may @ i::Effect::May {
                        who: i::Player::You,
                        then,
                    },
                ),
                Some(i::Effect::IfYouDont(otherwise)),
            ) = (effects.get(k), effects.get(k + 1))
            {
                if matches!(then.as_slice(), [i::Effect::Move {
                    what,
                    from: None,
                    to: i::Zone::Hand(i::Player::You),
                    tapped: false,
                    transformed: false,
                    under: None,
                    order: None,
                }] if what.quant == Quant::One
                    && matches!(what.filter.posts.as_slice(), [Post::FromAmong(_)]))
                {
                    let chosen = self.effect(may)?;
                    let Some(into) = chosen.iter().find_map(|e| match e {
                        Effect::ChooseMatching { into, .. } => Some(*into),
                        _ => None,
                    }) else {
                        return Err("\"if you don't\" after a \"may\" chosen no way".into());
                    };
                    out.extend(chosen);
                    out.push(Effect::IfAmount {
                        n: Amount::PerBound {
                            each: 1,
                            slot: into,
                        },
                        cmp: Cmp::Eq,
                        than: Amount::N(0),
                        then: self.effects(otherwise)?,
                    });
                    k += 2;
                    continue;
                }
            }
            // CR 118.12: "[A player] may [do something]. If [that player]
            // doesn't, [effect]": Gutsplitter Gang's "you may blight 2. If
            // you don't, you lose 3 life.", Terrapact Intimidator's
            // "target opponent may have you create two Lander tokens. If
            // they don't, …". What follows is followed where the player
            // answered no, or couldn't choose to (CR 608.2d, 701.68b).
            if let (may @ i::Effect::May { .. }, Some(i::Effect::IfYouDont(otherwise))) =
                (&effects[k], effects.get(k + 1))
            {
                let lowered = self.effect(may)?;
                let [Effect::May(_, inside)] = lowered.as_slice() else {
                    return Err("an \"if you don't\" after a \"may\" lowered otherwise".into());
                };
                // A yes skips what follows, so it must be a doing: one
                // action the "may" is offered only where it can be done
                // (a blight, a discard, a sacrifice), or one that always
                // can (creating tokens, drawing). Charismatic Conqueror's
                // "they may tap that permanent" is asked of a permanent
                // already tapped, which can't be tapped (CR 118.3).
                if !matches!(
                    inside.as_slice(),
                    [Effect::Blight(_)]
                        | [Effect::Discard { .. }]
                        | [Effect::SacrificeChosen { .. }]
                        | [Effect::Create { .. }]
                        | [Effect::Draw { .. }]
                ) {
                    return Err(
                        "an \"if you don't\" after a \"may\" the engine can't tell can be done"
                            .into(),
                    );
                }
                let asked = match lowered.as_slice() {
                    [Effect::May(who, _)] => *who,
                    _ => unreachable!("matched above"),
                };
                out.extend(lowered);
                out.push(Effect::IfDeclined {
                    then: self.effects(otherwise)?,
                });
                // A target player gone, asked nothing, can't be said to
                // have declined. As the ability's only target, its going
                // stops the ability resolving at all (CR 608.2b); beside
                // another, it is refused.
                match asked {
                    Who::You => {}
                    Who::Target(_) if self.program.targets.len() == 1 => {}
                    _ => {
                        return Err("an \"if they don't\" of a \"may\" beside another target".into())
                    }
                }
                k += 2;
                continue;
            }
            // Pillar of Flame's "~ deals 2 damage to any target. If a
            // creature dealt damage this way would die this turn, exile it
            // instead.": a replacement effect (CR 614.1a) until cleanup (CR
            // 514.2) on each creature the damage just before was dealt to,
            // none where it was prevented or its target illegal (CR
            // 608.2b).
            if matches!(effects[k], i::Effect::Damage { .. })
                && effects.get(k + 1).is_some_and(exiles_dealt_damage_this_way)
            {
                let damage = self.effect(&effects[k])?;
                if !matches!(damage.as_slice(), [Effect::Damage { .. }]) {
                    return Err("a creature dealt damage this way by other than one damage".into());
                }
                out.extend(damage);
                out.push(Effect::ExileIfDealtDamageDiesThisTurn);
                k += 2;
                continue;
            }
            // Vendilion Clique's "look at target player's hand. You may
            // choose a nonland card from it. If you do, …": the hand seen
            // by the controller alone (CR 701.20e), a card of it chosen or
            // none while the instruction is followed (CR 608.2d), and what
            // "if you do" says followed only if one was (CR 608.2c), the
            // card bound for it. Revealing Eye's "target opponent reveals
            // their hand. You may choose a nonland card from it. If you
            // do, …" is the same with the hand shown to all (CR 701.20a),
            // which the choice from it shows as Duress's does.
            let seen = match &effects[k] {
                i::Effect::LookAtHand {
                    who: i::Player::You,
                    whose,
                } => Some((whose, true)),
                i::Effect::RevealHand(whose) => Some((whose, false)),
                _ => None,
            };
            let may_choose = match (seen, effects.get(k + 1)) {
                (Some((whose, looked)), Some(i::Effect::With { bind, then })) => {
                    match (bind.as_slice(), then.as_slice()) {
                        (
                            [card],
                            [i::Effect::May {
                                who: chooser,
                                then: chose,
                            }, i::Effect::IfYouDo(more)],
                        ) => Some((whose, looked, card, chooser, chose, more)),
                        _ if looked => return Err("Effect::With after LookAtHand".into()),
                        // Duress's, below.
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some((whose, looked, card, chooser, chose, more)) = may_choose {
                let who = self.who(whose)?;
                let [i::Effect::Choose(i::Choice::Objects(chosen))] = chose.as_slice() else {
                    return Err(if looked {
                        "a \"may\" after LookAtHand other than a choice"
                    } else {
                        "a \"may\" after RevealHand other than a choice"
                    }
                    .into());
                };
                if *chooser != i::Player::You
                    || chosen.quant != Quant::Introduced(0)
                    || chosen.filter != i::Filter::default()
                {
                    return Err(if looked {
                        "a hand looked at and chosen from otherwise"
                    } else {
                        "a hand revealed and chosen from otherwise"
                    }
                    .into());
                }
                let slot = self.new_slot();
                if looked {
                    out.push(Effect::LookAtHand(who));
                }
                out.push(Effect::RevealChoose {
                    who,
                    filter: self.card_in_hand(card, who)?,
                    may: true,
                    then: HandChoice::Chosen(slot),
                });
                self.in_hand.insert(slot);
                self.whose.insert(slot, who);
                self.withs.push(Some(slot));
                let lowered = self.effects(more);
                self.withs.pop();
                out.push(Effect::IfChosen {
                    card: slot,
                    then: lowered?,
                });
                k += 2;
                continue;
            }
            if let (i::Effect::RevealHand(p), Some(i::Effect::With { bind, then })) =
                (&effects[k], effects.get(k + 1))
            {
                let who = self.who(p)?;
                let (
                    [card],
                    [i::Effect::Choose(i::Choice::Objects(chosen)), then @ (i::Effect::Discard { .. }
                    | i::Effect::Exile(_)
                    | i::Effect::ExileUntilLeaves { .. }), rest @ ..],
                ) = (bind.as_slice(), then.as_slice())
                else {
                    return Err("Effect::With after RevealHand".into());
                };
                let blank = |o: &Objects, q: Quant| o.quant == q && o.filter.alts.is_empty();
                let (then, what) = match then {
                    // The card comes from the revealed hand and the one
                    // who discards is the one who revealed it.
                    i::Effect::Discard {
                        who: discarder,
                        what,
                    } => {
                        if self.who(discarder)? != who {
                            return Err("a card discarded by another player".into());
                        }
                        (HandChoice::Discard, what)
                    }
                    // "Exile that card." (CR 701.13a): bound for what
                    // follows, "that card".
                    i::Effect::Exile(what) => (HandChoice::Exile(self.new_slot()), what),
                    // "until this creature leaves the battlefield": its
                    // own permanent, the source of the ability.
                    i::Effect::ExileUntilLeaves { what, until } => {
                        if !itself(until) {
                            return Err("a card from a hand exiled until another leaves".into());
                        }
                        (HandChoice::ExileUntilLeaves, what)
                    }
                    _ => unreachable!("matched above"),
                };
                if !blank(chosen, Quant::Introduced(0))
                    || !blank(what, Quant::Bound(0))
                    || !what.filter.posts.is_empty()
                {
                    return Err("a hand revealed and chosen from otherwise".into());
                }
                out.push(Effect::RevealChoose {
                    who,
                    filter: self.card_in_hand(card, who)?,
                    may: false,
                    then,
                });
                // The card chosen is bound for the rest: an exiled one by
                // its slot, a discarded one read by nothing the engine
                // runs.
                self.withs.push(match then {
                    HandChoice::Exile(into) => Some(into),
                    HandChoice::Discard | HandChoice::ExileUntilLeaves => None,
                    HandChoice::Chosen(_) => unreachable!("only a hand looked at binds a choice"),
                });
                let rest = self.effects(rest);
                self.withs.pop();
                out.extend(rest?);
                k += 2;
                continue;
            }
            // "You may cast that card for as long as it remains exiled, and
            // mana of any type can be spent to cast it": one permission,
            // the second sentence only how it may be paid (CR 609.4b).
            if let Some(cards) = self.cast_while_exiled(&effects[k])? {
                let any_type = effects
                    .get(k + 1)
                    .is_some_and(|e| spends_as_any_type(e, cards, self));
                out.push(Effect::MayPlayExiled {
                    cards,
                    lands: false,
                    until: ExiledFor::AsLongAs,
                    any_type,
                });
                k += if any_type { 2 } else { 1 };
                continue;
            }
            // "Choose a color. White creatures you control gain protection
            // from the chosen color until end of turn": the choice is the
            // grant's, and nothing else reads it.
            if let (i::Effect::Choose(i::Choice::Color), Some(grant)) =
                (&effects[k], effects.get(k + 1))
            {
                if let Some(what) = protection_from_a_color(grant, &i::Palette::Chosen) {
                    out.push(Effect::ProtectionFromAColor { on: self.on(what)? });
                    k += 2;
                    continue;
                }
            }
            // Invasion of Tarkir's "reveal any number of Dragon cards from
            // your hand. When you do, …": revealing moves nothing (CR
            // 701.20b), and the reflexive triggered ability triggers on
            // the reveal however many cards it showed, none too (CR
            // 603.12; the card's "X can be 0"). Its target is its own,
            // chosen as it is put on the stack (CR 603.3d), and "revealed
            // this way" are the cards chosen.
            if let (
                i::Effect::Reveal {
                    who: i::Player::You,
                    what,
                },
                Some(i::Effect::WhenYouDo(body)),
            ) = (&effects[k], effects.get(k + 1))
            {
                if what.quant != Quant::AnyNumber
                    || what.filter.posts != [Post::In(i::Zone::Hand(i::Player::You))]
                {
                    return Err(format!(
                        "a reflexive trigger after revealing {}",
                        short(&what.quant)
                    ));
                }
                let filter = card_filter(&Objects {
                    quant: Quant::One,
                    filter: i::Filter {
                        posts: Vec::new(),
                        ..what.filter.clone()
                    },
                })?;
                let into = self.new_slot();
                out.push(Effect::RevealFromHand { filter, into });
                let mut reflexive = Scope::new(&[]);
                reflexive.slots = self.slots;
                reflexive.revealed = Some(into);
                let effects = reflexive.effects(body)?;
                self.slots = reflexive.slots;
                out.push(Effect::Reflexive(Program {
                    targets: reflexive.program.targets,
                    effects,
                }));
                k += 2;
                continue;
            }
            // Dahar Master's "you may sacrifice another nonland permanent.
            // When you do, this creature deals 2 damage to any target",
            // Warren Torchmaster's "you may blight 1. When you do, …": a
            // reflexive triggered ability (CR 603.12), created by the
            // price the "may" pays, which it is offered only if it can
            // pay all of (CR 608.2d, 701.68b), so only if it is taken. Its
            // targets are its own, chosen as it is put on the stack (CR
            // 603.3d). It names nothing the price chose: its scope binds
            // none, so "the sacrificed creature" is refused.
            if let (i::Effect::May { then, .. }, Some(i::Effect::WhenYouDo(body))) =
                (&effects[k], effects.get(k + 1))
            {
                if matches!(
                    then.as_slice(),
                    [i::Effect::Sacrifice { .. }] | [i::Effect::Action { .. }]
                ) {
                    let mut lowered = self.effect(&effects[k])?;
                    let [Effect::May(_, inner)] = lowered.as_mut_slice() else {
                        return Err("a reflexive trigger after a \"may\" lowered otherwise".into());
                    };
                    if !matches!(
                        inner.as_slice(),
                        [Effect::SacrificeChosen { .. }] | [Effect::Blight(_)]
                    ) {
                        return Err(
                            "a reflexive trigger after a \"may\" other than a sacrifice or a blight"
                                .into(),
                        );
                    }
                    let mut reflexive = Scope::new(&[]);
                    reflexive.slots = self.slots;
                    let body = reflexive.effects(body)?;
                    self.slots = reflexive.slots;
                    inner.push(Effect::Reflexive(Program {
                        targets: reflexive.program.targets,
                        effects: body,
                    }));
                    out.extend(lowered);
                    k += 2;
                    continue;
                }
            }
            // Ty Lee's "you may pay {1}. When you do, target creature
            // can't block this turn": the mana paid as the "may" resolves,
            // offered only to a player who can pay it (CR 118.12, 608.2d),
            // and its reflexive trigger made only once it is (CR 603.12),
            // with its own targets (CR 603.3d).
            if let (i::Effect::May { who, then }, Some(i::Effect::WhenYouDo(body))) =
                (&effects[k], effects.get(k + 1))
            {
                if let [i::Effect::Pay { who: payer, cost }] = then.as_slice() {
                    let [i::Cost::Mana(m)] = cost.as_slice() else {
                        return Err("a reflexive trigger after paying other than mana".into());
                    };
                    if payer != who || m.0.iter().any(|s| s == "X") {
                        return Err("a reflexive trigger after paying {X} or another's mana".into());
                    }
                    let owed = crate::mana::ManaCost::from_symbols(m)?;
                    let who = self.who(who)?;
                    let mut reflexive = Scope::new(&[]);
                    reflexive.slots = self.slots;
                    let body = reflexive.effects(body)?;
                    self.slots = reflexive.slots;
                    out.push(Effect::MayPayMana {
                        who,
                        owed,
                        then: vec![Effect::Reflexive(Program {
                            targets: reflexive.program.targets,
                            effects: body,
                        })],
                    });
                    k += 2;
                    continue;
                }
            }
            // Ill-Timed Explosion's "Then you may discard two cards. When
            // you do, …": a reflexive triggered ability (CR 603.12),
            // created by the discard the "may" makes and so only if it is
            // taken. Tether Technician's "this creature deals 2 damage to
            // any target": its targets are its own, chosen as it is put
            // on the stack (CR 603.3d).
            if let (i::Effect::May { then, .. }, Some(i::Effect::WhenYouDo(body))) =
                (&effects[k], effects.get(k + 1))
            {
                if !matches!(then.as_slice(), [i::Effect::Discard { .. }]) {
                    return Err("a reflexive trigger after a \"may\" other than a discard".into());
                }
                let mut lowered = self.effect(&effects[k])?;
                let [Effect::May(_, inner)] = lowered.as_mut_slice() else {
                    return Err("a reflexive trigger after a \"may\" lowered otherwise".into());
                };
                if !matches!(inner.as_slice(), [Effect::Discard { .. }]) {
                    return Err("a reflexive trigger after a discard lowered otherwise".into());
                }
                // Read apart from the spell's targets and X: only the
                // cards the discard bound, which "discarded this way"
                // names.
                let mut reflexive = Scope::new(&[]);
                reflexive.slots = self.slots;
                reflexive.discarded = self.discarded;
                let body = reflexive.effects(body)?;
                self.slots = reflexive.slots;
                inner.push(Effect::Reflexive(Program {
                    targets: reflexive.program.targets,
                    effects: body,
                }));
                out.extend(lowered);
                k += 2;
                continue;
            }
            // Last Light of Durin's Day's "If it has six or more quest
            // counters on it, sacrifice it. If you do, …": the "if you do"
            // is of the sacrifice, done only where the "if" holds, so it
            // is read inside that "if".
            if let (
                i::Effect::If {
                    order,
                    cond,
                    then: inside,
                },
                Some(i::Effect::IfYouDo(_)),
            ) = (&effects[k], effects.get(k + 1))
            {
                if inside.last().is_some_and(done_as_a_cost) {
                    out.extend(
                        self.effect(&i::Effect::If {
                            order: *order,
                            cond: cond.clone(),
                            then: inside
                                .iter()
                                .chain(&effects[k + 1..k + 2])
                                .cloned()
                                .collect(),
                        })?,
                    );
                    k += 2;
                    continue;
                }
            }
            // CR 118.12: "[Do something]. If you do, [effect]": the action
            // is a cost paid as the ability resolves, and "if you do" asks
            // whether its player started to pay it, whatever then
            // happened. Shadow of the Goblin's "discard a card", Mirkwood
            // Nurturer's "return up to one other target permanent you
            // control to its owner's hand", The Misty Mountains Cold's
            // "sacrifice this Saga": each is started exactly when it can
            // be, so what follows is followed only then, and an action
            // that can't be does nothing to skip (CR 608.2b, 609.3).
            if let (first, Some(i::Effect::IfYouDo(more))) = (&effects[k], effects.get(k + 1)) {
                if done_as_a_cost(first) {
                    let action = self.effect(first)?;
                    let check =
                        match action.as_slice() {
                            [Effect::Discard { who, n: 1, .. }] => Check::HasACardInHand(*who),
                            [Effect::Sacrifice(on)] => Check::Controls(on.clone()),
                            [Effect::ToOwnersHand(on @ On::One(Obj::Target(_)))]
                            | [Effect::Exile {
                                on: on @ On::One(Obj::Target(_)),
                                ..
                            }] => Check::OnTheBattlefield(on.clone()),
                            _ => return Err(
                                "an \"if you do\" after an action whose start the engine can't see"
                                    .into(),
                            ),
                        };
                    if let [Effect::Exile {
                        on: On::One(Obj::Target(s)),
                        ..
                    }] = action.as_slice()
                    {
                        if self.program.targets[*s].of_graveyard() {
                            return Err(
                                "an \"if you do\" after exiling a card from a graveyard".into()
                            );
                        }
                    }
                    let then = action.into_iter().chain(self.effects(more)?).collect();
                    out.push(Effect::IfCheck {
                        check,
                        holds: true,
                        then,
                    });
                    k += 2;
                    continue;
                }
            }
            // "You may draw two additional cards. If you do, choose two
            // cards …": what follows "if you do" is the may's, followed
            // only if it was, its binders bound there.
            if let (i::Effect::May { who, then }, Some(next)) = (&effects[k], effects.get(k + 1)) {
                let more = match next {
                    i::Effect::IfYouDo(more) => Some(more.clone()),
                    i::Effect::With { bind, then: inner } => match inner.as_slice() {
                        [i::Effect::IfYouDo(more)] => Some(vec![i::Effect::With {
                            bind: bind.clone(),
                            then: more.clone(),
                        }]),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(more) = more {
                    // Uncover the Moon-Letters's "you may draw X cards,
                    // where X is …. If you do, discard two cards": with
                    // X 0 the may draws nothing, and whether it was done
                    // is a ruling the engine doesn't have.
                    if let [i::Effect::Where { then: w, .. }] = then.as_slice() {
                        if matches!(
                            w.as_slice(),
                            [i::Effect::Draw {
                                n: i::Amount::X,
                                ..
                            }]
                        ) {
                            return Err("a may draw of X then if you do, X maybe 0".into());
                        }
                    }
                    // "You may tap up to one target creature. If you do":
                    // with none chosen the may does nothing, so isn't
                    // done (CR 115.6, 609.3), and what follows "if you
                    // do" can't be read as done for it.
                    let up_to = |s: &TargetSpec| matches!(s, TargetSpec::UpToOne(_));
                    let before = self.program.targets.len();
                    let bound_up_to = self
                        .bound
                        .iter()
                        .flatten()
                        .any(|s| up_to(&self.program.targets[*s]));
                    let all: Vec<i::Effect> = then.iter().cloned().chain(more).collect();
                    let lowered = self.effect(&i::Effect::May {
                        who: who.clone(),
                        then: all,
                    })?;
                    if bound_up_to || self.program.targets[before..].iter().any(up_to) {
                        return Err("a \"may\" then \"if you do\" with an up-to target".into());
                    }
                    out.extend(lowered);
                    k += 2;
                    continue;
                }
            }
            // Memory Lapse's "Counter target spell. If that spell is
            // countered this way, put it on top of its owner's library
            // instead of into that player's graveyard.": one counter whose
            // card goes elsewhere than the graveyard it would (CR 701.6a,
            // 614.1a, 608.2c).
            if let (
                i::Effect::Counter { unless: None, .. },
                Some(i::Effect::If {
                    cond: i::Condition::ThisWay(event),
                    then,
                    ..
                }),
            ) = (&effects[k], effects.get(k + 1))
            {
                if let i::Event::Countered(countered) = &**event {
                    let (to, named) = countered_instead(countered, then)?;
                    let [Effect::Counter(slot)] = self.effect(&effects[k])?[..] else {
                        return Err(
                            "a counter whose card goes elsewhere, of other than one spell".into(),
                        );
                    };
                    if !matches!(self.program.targets[slot], TargetSpec::Spell(_)) {
                        return Err(
                            "a counter whose card goes elsewhere, of other than a spell".into()
                        );
                    }
                    // "that spell" and "it" are the spell the counter
                    // targets, never another object a binder names.
                    for o in named {
                        if self.obj(o)? != Obj::Target(slot) {
                            return Err("a countered card other than the spell countered".into());
                        }
                    }
                    out.push(Effect::CounterInstead { slot, to });
                    k += 2;
                    continue;
                }
            }
            // "Put it onto the battlefield tapped if it's a land card.
            // Otherwise, put it into your hand": the second only if the
            // card didn't match (CR 608.2c, the rules of English).
            if let Some(i::Effect::Otherwise(otherwise)) = effects.get(k + 1) {
                let lowered = self.effect(&effects[k])?;
                let [Effect::IfCard {
                    card,
                    filter,
                    otherwise: false,
                    ..
                }] = lowered.as_slice()
                else {
                    return Err("an \"Otherwise\" after an \"if\" not of a card found".into());
                };
                let (card, filter) = (*card, filter.clone());
                // "If it's a Bison card, … If it's a creature card, …
                // Otherwise, …" (Bison Whistle): the branch where none of
                // the run's "if"s held (Insight's
                // [otherwise-after-chained-ifs]), which resolving asks of
                // each "if" of the same card right before it; one lowered
                // otherwise would leave a false branch.
                let run = effects[..k]
                    .iter()
                    .rev()
                    .take_while(|e| matches!(e, i::Effect::If { .. }))
                    .count();
                let same = out[out.len() - run.min(out.len())..].iter().all(
                    |e| matches!(e, Effect::IfCard { card: c, otherwise: false, .. } if *c == card),
                );
                if run > out.len() || !same {
                    return Err("an \"Otherwise\" after \"if\"s not all of one card found".into());
                }
                out.extend(lowered);
                out.push(Effect::IfCard {
                    card,
                    filter,
                    otherwise: true,
                    then: self.effects(otherwise)?,
                });
                k += 2;
                continue;
            }
            // "~ deals 2 damage to any target. If this spell was kicked, it
            // deals 4 damage instead": the first only if it wasn't kicked,
            // the second only if it was (CR 702.33d).
            if let Some((then, (by, true))) = effects.get(k + 1).and_then(|e| match e {
                i::Effect::Instead { cond, then } => Some((then, paid_condition(cond)?)),
                _ => None,
            }) {
                if !self.spell {
                    return Err(UNSPELLED_PAID.into());
                }
                let unkicked = self.effect(&effects[k])?;
                let slots = self.program.targets.len();
                let kicked = self.instead(&effects[k], &unkicked, then)?;
                if by != Paid::Kicker && self.program.targets.len() != slots {
                    return Err(unchosen_target(by).into());
                }
                out.push(Effect::Kicked {
                    by,
                    was: false,
                    then: unkicked,
                });
                out.push(Effect::Kicked {
                    by,
                    was: true,
                    then: kicked,
                });
                k += 2;
                continue;
            }
            // Void's "~ deals 3 damage instead if a nonland permanent left
            // the battlefield this turn": the first only if it didn't, the
            // second only if it did. Asked twice, once for each, which is
            // the same answer only because damage moves no permanent until
            // the state-based actions after the spell resolves (CR 704.3),
            // so only damage is lowered so.
            if let Some(i::Effect::Instead { cond, then }) = effects.get(k + 1) {
                // Conquest Mission's "If this enchantment has six or more
                // quest counters on it, create two of those tokens
                // instead": the counters on the ability's own source, as
                // it is or last existed (CR 608.2h), the first only if the
                // count doesn't hold and the second only if it does (CR
                // 614.1a). Asked twice, which is one answer only while the
                // first puts no counter of that kind and moves nothing.
                if let i::Condition::AmountIs {
                    n: i::Amount::CountOf(o),
                    op,
                    value: i::Amount::N(v),
                } = cond
                {
                    if let Some(kind) = counters_on_itself(o) {
                        let kind = kind?;
                        let not = match op {
                            i::Op::Ge => Cmp::Below,
                            i::Op::Gt => Cmp::AtMost,
                            i::Op::Le => Cmp::Above,
                            i::Op::Lt => Cmp::AtLeast,
                            i::Op::Eq => {
                                return Err("an instead for exactly so many counters".into())
                            }
                        };
                        let replaced = self.effect(&effects[k])?;
                        let keeps = |e: &[Effect]| {
                            e.iter().all(|e| match e {
                                Effect::Create { .. }
                                | Effect::Draw { .. }
                                | Effect::LoseLife { .. } => true,
                                Effect::PutCounters { counter, .. } => *counter != kind,
                                _ => false,
                            })
                        };
                        if !keeps(&replaced) {
                            return Err(
                                "an instead, for counters on itself, after what may change them"
                                    .into(),
                            );
                        }
                        // A target only the "instead" names would be
                        // chosen whichever way the count goes (CR 601.2c, 603.3d).
                        let slots = self.program.targets.len();
                        let instead = self.instead(&effects[k], &replaced, then)?;
                        if self.program.targets.len() != slots {
                            return Err(
                                "an instead, for counters on itself, naming a target".into()
                            );
                        }
                        let n = Amount::CountersOnItself(kind);
                        out.push(Effect::IfAmount {
                            n: n.clone(),
                            cmp: not,
                            than: Amount::N(*v),
                            then: replaced,
                        });
                        out.push(Effect::IfAmount {
                            n,
                            cmp: cmp(*op),
                            than: Amount::N(*v),
                            then: instead,
                        });
                        k += 2;
                        continue;
                    }
                }
                if let Some(check) = self.check(cond) {
                    let replaced = self.effect(&effects[k])?;
                    // Asked twice, once for each, which is one answer only
                    // while the first can't change it: no instruction of a
                    // spell changes where it was cast from, and only these
                    // leave its controller's life alone. A draw replaced by
                    // life (Words of Worship) would break that, and the
                    // engine has no draw replacement yet.
                    let still = |e: &[Effect]| {
                        e.iter()
                            .all(|e| matches!(e, Effect::Create { .. } | Effect::Draw { .. }))
                    };
                    if matches!(check, Check::YourLife(..)) && !still(&replaced) {
                        return Err("an instead, for your life, after what may change it".into());
                    }
                    // Cabal Ritual's: mana moves no card to a graveyard.
                    if matches!(check, Check::CardsInYourGraveyard(_))
                        && !replaced.iter().all(|e| matches!(e, Effect::AddMana(_)))
                    {
                        return Err(
                            "an instead, for your graveyard, after what may change it".into()
                        );
                    }
                    let instead = self.instead(&effects[k], &replaced, then)?;
                    out.push(Effect::IfCheck {
                        check: check.clone(),
                        holds: false,
                        then: replaced,
                    });
                    out.push(Effect::IfCheck {
                        check,
                        holds: true,
                        then: instead,
                    });
                    k += 2;
                    continue;
                }
                if let Some(cond) = this_turn(cond) {
                    let cond = cond?;
                    // Asked twice, around the damage and around its
                    // "instead": damage to a player is life lost (CR
                    // 120.3a), and lifelink's life gained (CR 702.15b), so
                    // the first could make the second hold.
                    if matches!(cond, ThisTurn::GainedLife | ThisTurn::OpponentLostLife) {
                        return Err("an instead, for life gained or lost this turn".into());
                    }
                    let replaced = self.effect(&effects[k])?;
                    let instead = self.instead(&effects[k], &replaced, then)?;
                    let damage =
                        |e: &[Effect]| e.iter().all(|e| matches!(e, Effect::Damage { .. }));
                    if !damage(&replaced) || !damage(&instead) {
                        return Err(
                            "an instead, for what happened this turn, of other than damage".into(),
                        );
                    }
                    out.push(Effect::IfThisTurn {
                        cond: cond.clone(),
                        holds: false,
                        then: replaced,
                    });
                    out.push(Effect::IfThisTurn {
                        cond,
                        holds: true,
                        then: instead,
                    });
                    k += 2;
                    continue;
                }
            }
            out.extend(self.effect(&effects[k])?);
            k += 1;
        }
        Ok(out)
    }

    /// What an "instead" says in place of `replaced`, lowered to `lowered`:
    /// its own instructions, "it deals 4 damage instead" dealt to what
    /// the damage it replaces was, the same targets (Insight's
    /// `Recipient::Same`).
    fn instead(
        &mut self,
        replaced: &i::Effect,
        lowered: &[Effect],
        then: &[i::Effect],
    ) -> Result<Vec<Effect>, String> {
        match (replaced, lowered, then) {
            (
                i::Effect::Damage {
                    source: Some(was), ..
                },
                [Effect::Damage { to, .. }],
                [i::Effect::Damage {
                    source: Some(source),
                    n,
                    to: same,
                    unpreventable: false,
                    excess_to: None,
                }],
            ) if same.as_slice() == [i::Recipient::Same] && source == was => {
                Ok(vec![Effect::Damage {
                    to: to.clone(),
                    n: self.resolved_amount(n)?,
                }])
            }
            // Anything else said again in full; a `Same` left in it is
            // refused where it is lowered.
            _ => self.effects(then),
        }
    }

    /// An instruction's amount, worked out as it is followed: a number,
    /// "that much" of the event, or the X a "where X is" counts.
    /// "You gain 3 life for each land card discarded this way", "you
    /// gain 1 life for each card exiled this way", "2 life for each
    /// creature you control": a count, once to four times over, of the
    /// cards an earlier instruction bound or of permanents.
    fn per_count(&self, k: &i::Amount) -> Result<Amount, String> {
        let (each, o) = match k {
            i::Amount::CountOf(o) => (1, o),
            i::Amount::Twice(a) => match &**a {
                i::Amount::CountOf(o) => (2, o),
                i::Amount::Twice(a) => match &**a {
                    i::Amount::CountOf(o) => (4, o),
                    other => return Err(format!("an amount of {}", short(other))),
                },
                other => return Err(format!("an amount of {}", short(other))),
            },
            i::Amount::Thrice(a) => match &**a {
                i::Amount::CountOf(o) => (3, o),
                other => return Err(format!("an amount of {}", short(other))),
            },
            other => return Err(format!("an amount of {}", short(other))),
        };
        if matches!(
            o.filter.posts.as_slice(),
            [Post::Marked(i::Marked::Discarded)]
        ) {
            let slot = self
                .discarded
                .ok_or("cards discarded by nothing the engine binds")?;
            let filter = card_filter(&Objects {
                quant: Quant::One,
                filter: i::Filter {
                    posts: Vec::new(),
                    ..o.filter.clone()
                },
            })?;
            return Ok(Amount::PerFound { each, slot, filter });
        }
        if o.filter
            == (i::Filter {
                kind: Some(i::Noun::Card),
                posts: vec![Post::Marked(i::Marked::Exiled)],
                ..i::Filter::default()
            })
        {
            return Ok(Amount::PerBound {
                each,
                slot: self.exiled_this_way()?,
            });
        }
        let count = self.resolved_amount(&i::Amount::CountOf(o.clone()))?;
        Ok(match each {
            1 => count,
            k => Amount::Times(k, Box::new(count)),
        })
    }

    fn resolved_amount(&self, k: &i::Amount) -> Result<Amount, String> {
        Ok(match k {
            // Two amounts "that much" could name.
            i::Amount::ThatMany if self.amount && self.energy_paid => {
                return Err("\"that much\" of the event or the energy paid".into())
            }
            i::Amount::ThatMany | i::Amount::EnergyPaidThisWay if self.energy_paid => {
                Amount::EnergyPaid
            }
            // After another instruction, "that many" may count what that
            // one did (Barbed Shocker's "discards all the cards in their
            // hand, then draws that many cards"), not the event.
            i::Amount::ThatMany if self.amount && self.after_instruction => {
                return Err("\"that many\" after another instruction".into())
            }
            // The trigger event's amount: Lathril, Blade of the Elves's
            // "create that many 1/1 green Elf Warrior creature tokens".
            i::Amount::ThatMany if self.amount => Amount::ThatMuch,
            i::Amount::X if self.x.is_some() => self.x.clone().expect("an X"),
            // The X a cost set (CR 107.3a): a spell's, Blazing Shoal's by
            // the card its cost exiled, or the one announced for an {X}
            // in an activation cost. One with none set refuses as it
            // reads it.
            i::Amount::X if self.cost_x => Amount::X,
            i::Amount::X if self.cycled_x => Amount::CycledX,
            i::Amount::X if self.spell_x => Amount::SpellX,
            i::Amount::N(n) => Amount::N(*n),
            i::Amount::ManaSpentToCast(o) if self.spell && !self.delayed && itself(o) => {
                Amount::SpentOnThisSpell { colors: false }
            }
            i::Amount::ColorsOfManaSpentToCast(o) if self.spell && !self.delayed && itself(o) => {
                Amount::SpentOnThisSpell { colors: true }
            }
            i::Amount::LifeTotal(i::Player::You) => Amount::YourLife,
            // "X plus 2".
            i::Amount::Plus(a, k) => Amount::Plus(Box::new(self.resolved_amount(a)?), *k),
            i::Amount::CountOf(o) if all_counters_on_itself(o) => Amount::AllCountersOnItself,
            i::Amount::CountOf(o) => match (counters_on_itself(o), cards_in_graveyards(o)) {
                (Some(kind), _) => Amount::CountersOnItself(kind?),
                (None, Some(counted)) => counted?,
                (None, None) => Amount::CountOf(counted(o)?),
            },
            other => return Err(format!("an amount of {}", short(other))),
        })
    }

    /// An amount an "if" compares (`compared_amount`), less one reading
    /// a life total (`unfloored`).
    fn if_amount(&mut self, k: &i::Amount) -> Result<Amount, String> {
        unfloored(k)?;
        self.compared_amount(k)
    }

    /// An amount an "if" compares: one `resolved_amount` reads, or the
    /// power, toughness or mana value of one permanent: the ability's
    /// source or a target permanent. A target spell or a card found where
    /// it isn't one is refused here, since the game reads only
    /// permanents' characteristics.
    fn compared_amount(&mut self, k: &i::Amount) -> Result<Amount, String> {
        let mut permanent = |o: &Objects| match self.obj(o)? {
            obj @ Obj::Itself => Ok(obj),
            obj @ Obj::Target(s) if matches!(self.program.targets[s], TargetSpec::Permanent(_)) => {
                Ok(obj)
            }
            _ => Err(format!(
                "an \"if\" comparing an amount of {}",
                short(&o.quant)
            )),
        };
        Ok(match k {
            i::Amount::PowerOf(o) => Amount::PowerOf(permanent(o)?),
            i::Amount::ToughnessOf(o) => Amount::ToughnessOf(permanent(o)?),
            i::Amount::ManaValueOf(o) => Amount::ManaValueOfObj(permanent(o)?),
            k => self.resolved_amount(k)?,
        })
    }

    /// "a nonland card from it with mana value 3 or less", from `who`'s
    /// hand.
    /// "You may cast that card for as long as it remains exiled": the slot
    /// of the card bound, `None` for any other instruction.
    fn cast_while_exiled(&self, e: &i::Effect) -> Result<Option<Slot>, String> {
        let i::Effect::May {
            who: i::Player::You,
            then,
        } = e
        else {
            return Ok(None);
        };
        let [i::Effect::Cast {
            verb: i::CastVerb::Cast,
            what,
            payment: i::Payment::ManaCost,
            dur: i::Duration::ForAsLongAs(cond),
        }] = then.as_slice()
        else {
            return Ok(None);
        };
        let i::Condition::In {
            what: remains,
            zone: i::Zone::Exile,
        } = cond.as_ref()
        else {
            return Ok(None);
        };
        let Some(k) = bound_card(what) else {
            return Ok(None);
        };
        if bound_card(remains) != Some(k) {
            return Ok(None);
        }
        // Permanents an instruction made or matched are held as objects,
        // not as cards found: none of them would be castable.
        if self.made_by(what).is_some() {
            return Err("a card cast from exile of the permanents an instruction acted on".into());
        }
        match self.found(k) {
            Some(slot) => slot.map(Some),
            None => Err("a card cast from exile bound as the ability was put on the stack".into()),
        }
    }

    fn card_in_hand(&mut self, o: &Objects, who: Who) -> Result<CardFilter, String> {
        let mut rest = Vec::new();
        let mut mana_value = None;
        for post in &o.filter.posts {
            match post {
                Post::FromHand(p) if self.who(p)? == who => {}
                Post::With(i::Compare {
                    stat: i::Stat::ManaValue,
                    op,
                    value: i::Amount::N(v),
                }) => {
                    let cmp = cmp(*op);
                    mana_value = Some(Pred::ManaValue(cmp, *v));
                }
                other => rest.push(other.clone()),
            }
        }
        if !rest.is_empty() {
            return Err(format!("a card from a hand {}", short(&rest[0])));
        }
        let mut f = card_filter(&Objects {
            quant: o.quant.clone(),
            filter: i::Filter {
                posts: Vec::new(),
                ..o.filter.clone()
            },
        })?;
        if let Some(p) = mana_value {
            for alt in &mut f.0 {
                alt.0.push(p.clone());
            }
        }
        Ok(f)
    }
}

/// A trigger's filter as `lower` reads it, and its "with a counter on it",
/// which the event's object's counters answer as the trigger is checked
/// (`Seen::counters`). Only for an event whose reader passes them.
fn with_counters(
    what: &Objects,
    lower: impl Fn(&Objects) -> Result<Filter, String>,
) -> Result<Filter, String> {
    let (what, counted) = peel_counters(what)?;
    let mut f = lower(&what)?;
    f.0.extend(counted.into_iter().map(Pred::Counter));
    Ok(f)
}

/// What a dies trigger looks back on (CR 603.10a), as it last existed.
/// Whether it was attacking or blocking isn't kept with it, so Kardur,
/// Doomscourge's "Whenever an attacking creature dies" refuses rather
/// than read it as neither.
fn dying(what: &Objects) -> Result<Filter, String> {
    // Meltstrider Eulogist's "a creature you control with a +1/+1 counter
    // on it": the counters it had as it last existed, which the game keeps
    // with it (CR 603.10a, 608.2h).
    let f = with_counters(what, entering)?;
    if f.0
        .iter()
        .any(|p| matches!(p, Pred::Attacking | Pred::AttackingOrBlocking))
    {
        return Err("a dies trigger on a creature in combat".into());
    }
    Ok(f)
}

/// "target creature", "target creature with mana value 3 or less": a
/// permanent by its characteristics, and "you control" or "an opponent
/// controls"; anything relative to a source is refused, since a spell's
/// has none on the battlefield.
fn target_filter(o: &Objects) -> Result<Filter, String> {
    // "target permanent": any of them, by whatever else the filter says.
    let filter = of_permanents(&o.filter).ok_or("a target of a kind of object")?;
    let f = objects(&Objects {
        quant: Quant::All,
        filter,
    })?;
    if f.0.iter().any(|p| {
        !p.of_characteristics()
            && !matches!(
                p,
                Pred::Is(_)
                | Pred::IsNot(_)
                | Pred::IsAny(_)
                | Pred::YouControl
                | Pred::OpponentsControl
                | Pred::ManaValue(..)
                // The target's own power or toughness as it is chosen and again as it
                // resolves (CR 601.2c, 608.2b), never the source's.
                | Pred::Pt(..)
                | Pred::HasKeyword(_)
                | Pred::LacksKeyword(_)
                // Read from combat, not from the source (CR 508.1k).
                | Pred::Attacking
                | Pred::AttackingOrBlocking
                // Whether it is a token, read from the battlefield (CR 111.6,
                // 109.3).
                | Pred::Nontoken
            )
    }) {
        return Err("a target relative to its source".into());
    }
    Ok(f)
}

/// "Attacking that player or a planeswalker they control": the player a
/// "for each opponent" names.
fn attacks_that_player(r: &i::Recipient) -> bool {
    let that = |r: &i::Recipient| *r == i::Recipient::Player(i::Player::That);
    match r {
        i::Recipient::Or(rs) => {
            rs.first().is_some_and(that)
                && rs[1..].iter().all(|r| {
                    matches!(r, i::Recipient::Objects(o)
                if o.filter.alts == [vec![i::Adj::Type("planeswalker".into())]]
                    && o.filter.posts == [Post::Controller(i::Player::That)])
                })
        }
        r => that(r),
    }
}

/// The predefined tokens of one colorless artifact or enchantment type and
/// one ability, as CR 111.10 defines them: the type, the card type, and the
/// ability's text.
const PREDEFINED: &[(&str, &str, &str)] = &[
    // CR 111.10a
    ("Treasure", "Artifact", "{T}, Sacrifice this token: Add one mana of any color."),
    // CR 111.10b
    ("Food", "Artifact", "{2}, {T}, Sacrifice this token: You gain 3 life."),
    // CR 111.10c
    ("Gold", "Artifact", "Sacrifice this token: Add one mana of any color."),
    // CR 111.10e
    ("Shard", "Enchantment", "{2}, Sacrifice this token: Scry 1, then draw a card."),
    // CR 111.10f
    ("Clue", "Artifact", "{2}, Sacrifice this token: Draw a card."),
    // CR 111.10g
    ("Blood", "Artifact", "{1}, {T}, Discard a card, Sacrifice this token: Draw a card."),
    // CR 111.10h
    (
        "Powerstone",
        "Artifact",
        "{T}: Add {C}. This mana can't be spent to cast a nonartifact spell.",
    ),
    // CR 111.10s
    (
        "Map",
        "Artifact",
        "{1}, {T}, Sacrifice this token: Target creature you control explores. Activate only as a sorcery.",
    ),
    // CR 111.10t
    (
        "Junk",
        "Artifact",
        "{T}, Sacrifice this token: Exile the top card of your library. You may play that card this turn. Activate only as a sorcery.",
    ),
    // CR 111.10u
    (
        "Lander",
        "Artifact",
        "{2}, {T}, Sacrifice this token: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.",
    ),
    // CR 111.10v
    (
        "Mutagen",
        "Artifact",
        "{1}, {T}, Sacrifice this token: Put a +1/+1 counter on target creature. Activate only as a sorcery.",
    ),
    // CR 111.10x is red and green, and CR 111.10w has a keyword besides.
];

/// A predefined token as CR 111.10 defines it, named for its type and
/// "Token" as it names no other (CR 111.4). One the effect modifies or adds
/// to (CR 111.10), or not in `PREDEFINED`, is refused by name.
fn predefined_token(t: &i::Token, named: &str) -> Result<crate::deck::CardText, String> {
    let Some((ty, card_type, text)) = PREDEFINED
        .iter()
        .find(|(ty, _, _)| ty.eq_ignore_ascii_case(named))
    else {
        return Err(format!("the predefined token {named}"));
    };
    let unmodified = t.types.iter().all(|w| w.eq_ignore_ascii_case(ty))
        && t.pt.is_none()
        && t.colors.is_empty()
        && t.keywords.is_empty()
        && t.abilities.is_empty()
        && t.attacking.is_none();
    if !unmodified {
        return Err(format!("a predefined {named} token with more said of it"));
    }
    Ok(crate::deck::CardText {
        name: format!("{ty} Token"),
        type_line: format!("{card_type} — {ty}"),
        mana_cost: String::new(),
        oracle: crate::deck::Oracle::OneFace((*text).to_string()),
        mana_value: 0,
        defense: None,
        loyalty: None,
        identity: Vec::new(),
        colors: Vec::new(),
        pt: None,
    })
}

/// The Jace planeswalker token empower Jace creates (CR 701.71a).
fn jace_token() -> crate::deck::CardText {
    crate::deck::CardText {
        name: "Jace Token".to_string(),
        type_line: "Planeswalker — Jace".to_string(),
        mana_cost: String::new(),
        oracle: crate::deck::Oracle::OneFace("[−1]: Surveil 1.\n[−3]: Draw a card.".to_string()),
        mana_value: 0,
        colors: vec![crate::model::Color::Blue],
        pt: None,
        defense: None,
        loyalty: Some(0),
        identity: Vec::new(),
    }
}

/// CR 701.47a: "a 0/0 black [subtype] Army creature token", named for
/// its subtypes (CR 111.4).
fn army_token(of: &str) -> Result<crate::deck::CardText, String> {
    token_text(&i::Token {
        tapped: false,
        pt: Some(IPt {
            power: PtPart::N(0),
            toughness: PtPart::N(0),
            signed: false,
        }),
        colors: vec![i::Color::Black],
        types: vec!["creature".into(), of.to_string(), "army".into()],
        keywords: Vec::new(),
        abilities: Vec::new(),
        named: None,
        attacking: None,
    })
}

/// CR 701.53b, 111.10i: "An Incubator token is a double-faced token. Its
/// front face is a colorless Incubator artifact with “{2}: Transform this
/// token.” Its back face is a 0/0 colorless Phyrexian artifact creature
/// named “Phyrexian Token.”" Each face is named for its subtypes (CR
/// 111.4), as the logs name them.
fn incubator_token() -> crate::deck::CardText {
    let face = |name: &str, type_line: &str, text: &str, pt| crate::deck::CardText {
        name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: String::new(),
        oracle: crate::deck::Oracle::OneFace(text.to_string()),
        mana_value: 0,
        colors: Vec::new(),
        pt,
        defense: None,
        loyalty: None,
        identity: Vec::new(),
    };
    crate::deck::CardText::two_faced(
        "Incubator Token // Phyrexian Token".to_string(),
        crate::deck::TwoFaced::Transforming,
        face(
            "Incubator Token",
            "Artifact — Incubator",
            "{2}: Transform this token.",
            None,
        ),
        face(
            "Phyrexian Token",
            "Artifact Creature — Phyrexian",
            "",
            Some(crate::model::pt(0, 0)),
        ),
    )
    .expect("each face has one")
}

/// A token's text, as a card's (CR 111.3): its name its subtypes and
/// "Token" (CR 111.4), its keywords and abilities its rules text, or a
/// predefined token's (`predefined_token`).
fn token_text(t: &i::Token) -> Result<crate::deck::CardText, String> {
    named_token_text(t, None)
}

/// CR 111.4: the token's name is the one the effect gives it, "a
/// colorless artifact token named Munitions", or its subtypes and the word
/// "Token" when none is given. Its quoted abilities are read under that
/// name, which "this token" is.
fn named_token_text(t: &i::Token, given: Option<&str>) -> Result<crate::deck::CardText, String> {
    // CR 111.10: the effect may modify a predefined token's
    // characteristics, its name among them (Urza's Hot Dog Stand's "Food
    // tokens named Hot Dog"), which its "this token" still reads.
    if let Some(named) = &t.named {
        let mut text = predefined_token(t, named)?;
        if let Some(name) = given {
            text.name = name.to_string();
        }
        return Ok(text);
    }
    if t.attacking.is_some() {
        return Err("a token created attacking".into());
    }
    let mut types = Vec::new();
    let mut supertypes = Vec::new();
    let mut subtypes = Vec::new();
    for w in &t.types {
        if card_type(w).is_some() {
            types.push(capitalised(w));
        } else if supertype(w).is_some() {
            supertypes.push(capitalised(w));
        } else {
            subtypes.push(capitalised(w));
        }
    }
    let (bare, said): (Vec<&i::Keyword>, Vec<&i::Keyword>) =
        t.keywords.iter().partition(|k| k.param.is_none());
    let upper = |s: &str| -> String {
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            // zero: an empty line capitalised is still empty
            .unwrap_or_default()
    };
    let mut lines = Vec::new();
    if !bare.is_empty() {
        lines.push(upper(
            &bare
                .iter()
                .map(|k| k.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    // CR 111.3: the effect that creates the token says its abilities, and
    // they are its text. A keyword with a number or a cost (Mirrex's Mite's
    // "toxic 1") and a quoted ability ("This token can't block.") are said
    // in Insight's own words, a line each, and the token's text is read
    // again from those. A line that doesn't read back as the tree it was
    // said from is refused, so the token never has an ability the effect
    // didn't give it.
    let mut said_from = Vec::new();
    if !bare.is_empty() {
        said_from.push(i::Ability::Keywords(
            bare.iter().map(|k| (*k).clone()).collect(),
        ));
    }
    for k in said {
        said_from.push(i::Ability::Keywords(vec![k.clone()]));
    }
    said_from.extend(t.abilities.iter().cloned());
    for a in &said_from[usize::from(!bare.is_empty())..] {
        lines.push(upper(&vivisurgeons_insight::unparse::ability(a).text()));
    }
    let rules = lines.join("\n");
    let pt = match &t.pt {
        None => None,
        Some(p) => Some(fixed(p).filter(|_| !p.signed).ok_or("a token's power")?),
    };
    // "A 1/1 colorless Soldier artifact creature token": a colorless
    // object has no color (CR 105.2c), and "colorless" said beside a
    // color is no token's.
    let colors = match t.colors.as_slice() {
        [i::Color::Colorless] => Vec::new(),
        colors => colors
            .iter()
            .map(|c| color(c).ok_or_else(|| short(c)))
            .collect::<Result<Vec<_>, _>>()?,
    };
    let front: Vec<String> = supertypes.into_iter().chain(types).collect();
    let text = crate::deck::CardText {
        name: match given {
            Some(name) => name.to_string(),
            None => format!("{} Token", subtypes.join(" ")),
        },
        type_line: if subtypes.is_empty() {
            front.join(" ")
        } else {
            format!("{} — {}", front.join(" "), subtypes.join(" "))
        },
        mana_cost: String::new(),
        oracle: crate::deck::Oracle::OneFace(rules),
        mana_value: 0,
        defense: None,
        loyalty: None,
        identity: colors.clone(),
        colors,
        pt,
    };
    if said_from.len() > usize::from(!bare.is_empty()) {
        let crate::deck::Oracle::OneFace(rules) = &text.oracle else {
            unreachable!("made one-faced above")
        };
        let face = Face {
            name: &text.name,
            type_line: &text.type_line,
            text: rules,
        };
        let read: Vec<_> = read_face(&face, &text.name)
            .into_iter()
            .map(|l| l.parsed.ok())
            .collect();
        let expected: Vec<_> = said_from.into_iter().map(Some).collect();
        if read != expected {
            return Err("a token's ability that doesn't read back as said".into());
        }
        // A token that can't run couldn't enter: the instruction that
        // makes it is refused, so an activated ability that makes one is
        // carried unread, as it was before its token's abilities were read.
        if let Some(node) = crate::game::token_refused(&text) {
            return Err(format!("a token whose text doesn't run: {node}"));
        }
    }
    Ok(text)
}

/// "target spell with mana value 2", "target noncreature spell": by the
/// card's types and mana value.
/// "activated or triggered ability", and no more said of it.
fn ability_spec(o: &Objects) -> Result<TargetSpec, String> {
    if let Some(post) = o.filter.posts.first() {
        return Err(format!("a target ability {}", short(post)));
    }
    if o.filter.or.is_some() {
        return Err("a target ability or another kind of object".into());
    }
    let (mut activated, mut triggered) = (false, false);
    for alt in &o.filter.alts {
        match alt.as_slice() {
            [i::Adj::Ability(i::AbilityKind::Activated)] => activated = true,
            [i::Adj::Ability(i::AbilityKind::Triggered)] => triggered = true,
            other => return Err(format!("a target ability {other:?}")),
        }
    }
    if o.filter.alts.is_empty() {
        (activated, triggered) = (true, true);
    }
    Ok(TargetSpec::Ability {
        activated,
        triggered,
    })
}

/// "Target card from a graveyard", "target creature card in your
/// graveyard": `None` if the target isn't a card in a graveyard.
fn graveyard_card(o: &Objects) -> Option<Result<TargetSpec, String>> {
    let f = &o.filter;
    let whose = f.posts.iter().find_map(|p| match p {
        Post::In(i::Zone::AGraveyard) => Some(Ok(Graveyards::Of(Whose::Each))),
        Post::In(i::Zone::Graveyard(i::Player::You)) => Some(Ok(Graveyards::Of(Whose::Yours))),
        Post::In(i::Zone::Graveyard(i::Player::EachOpponent)) => {
            Some(Ok(Graveyards::Of(Whose::Opponents)))
        }
        Post::In(i::Zone::Graveyard(i::Player::DefendingPlayer)) => Some(Ok(Graveyards::Defending)),
        Post::In(i::Zone::Graveyard(w)) => Some(Err(format!(
            "a target card in the graveyard of Player::{}",
            short(w)
        ))),
        _ => None,
    })?;
    Some((|| {
        let whose = whose?;
        Ok(TargetSpec::GraveyardCard {
            filter: graveyard_card_filter(f)?,
            whose,
        })
    })())
}

/// What a target card in a graveyard is: one post where it is, and
/// Carnage's "with mana value 3 or less", the card's own mana value there
/// (CR 202.3), an {X} in its cost counted as 0 (CR 202.3e).
fn graveyard_card_filter(f: &i::Filter) -> Result<CardFilter, String> {
    let (wheres, rest): (Vec<&Post>, Vec<&Post>) =
        f.posts.iter().partition(|p| matches!(p, Post::In(_)));
    let printed = |p: &&Post| {
        matches!(
            p,
            Post::With(i::Compare {
                stat: i::Stat::ManaValue,
                value: i::Amount::N(_),
                ..
            })
        )
    };
    if wheres.len() != 1 || !rest.iter().all(printed) {
        return Err("a target card in a graveyard with more than where it is".into());
    }
    card_filter(&Objects {
        quant: Quant::One,
        filter: i::Filter {
            posts: rest.into_iter().cloned().collect(),
            ..f.clone()
        },
    })
}

fn spell_filter(o: &Objects) -> Result<CardFilter, String> {
    let mut mana_value = None;
    let mut alts = o.filter.alts.clone();
    for post in &o.filter.posts {
        match post {
            // Quirion Dryad's "a spell that's white, blue, black, or red":
            // the same alternatives said after the noun.
            Post::ThatIs(that)
                if alts.is_empty()
                    && !that.alts.is_empty()
                    && that.kind.is_none()
                    && that.posts.is_empty()
                    && that.or.is_none() =>
            {
                alts = that.alts.clone();
            }
            Post::With(i::Compare {
                stat: i::Stat::ManaValue,
                op,
                value: i::Amount::N(v),
            }) => {
                let cmp = cmp(*op);
                mana_value = Some(Pred::ManaValue(cmp, *v));
            }
            other => return Err(format!("a target spell {}", short(other))),
        }
    }
    let mut f = if alts.is_empty() {
        CardFilter(vec![Filter::default()])
    } else {
        card_filter(&Objects {
            quant: Quant::One,
            filter: i::Filter {
                kind: Some(i::Noun::Card),
                posts: Vec::new(),
                alts,
                ..o.filter.clone()
            },
        })?
    };
    if let Some(p) = mana_value {
        for alt in &mut f.0 {
            alt.0.push(p.clone());
        }
    }
    Ok(f)
}

/// "+1/+1", "-1/-1", "-0/-1" and named counters.
pub fn counter(kind: &i::CounterKind) -> Option<Counter> {
    match kind {
        i::CounterKind::Pt(p) if p.signed => match (p.power, p.toughness) {
            (PtPart::N(1), PtPart::N(1)) => Some(Counter::PlusOne),
            (PtPart::N(-1), PtPart::N(-1)) => Some(Counter::MinusOne),
            (PtPart::N(a), PtPart::N(b)) => Some(Counter::Pt(a, b)),
            _ => None,
        },
        i::CounterKind::Named(n) => Some(Counter::named(n)),
        _ => None,
    }
}

/// The names CR 122.1 gives rules the engine doesn't run: a counter of
/// one of them put on a permanent would do nothing here, where it should
/// protect it (shield, CR 122.1c), exile it (finality, 122.1h), grant a
/// keyword the layers don't name (decayed, exalted, 122.1b). A loyalty
/// counter is a planeswalker's loyalty (CR 122.1e, 306.5c), which the
/// engine counts and state-based actions read (CR 704.5i) wherever it
/// came from. A hone counter's +1/+0 the layers give (122.1j); rad
/// and poison counters mean something only on a player (122.1f, 122.1i).
const COUNTERS_WITH_RULES: &[&str] = &["shield", "finality", "decayed", "exalted"];

/// A counter an instruction or a static puts on a permanent (CR 122.6),
/// refused by name where a rule the engine doesn't run gives it meaning,
/// rather than put on to do nothing.
pub fn put_counter(kind: &i::CounterKind) -> Result<Counter, String> {
    match counter(kind) {
        Some(Counter::Named(name))
            if COUNTERS_WITH_RULES.contains(&name.to_lowercase().as_str()) =>
        {
            Err(format!("putting a {name} counter"))
        }
        Some(c) => Ok(c),
        None => Err(format!("putting a {} counter", short(kind))),
    }
}

/// Which counters an activation cost takes off its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CountersRemoved {
    /// Triskelion's "a +1/+1 counter".
    Of(Counter),
    /// Glen Elendra Guardian's "a counter": of whatever kinds are on it,
    /// as the payer picks where it has more than one.
    Any,
}

/// An activated ability's cost, of the kinds the engine pays (CR 602.2b,
/// 601.2h): tapping its source, life (CR 119.4), sacrificing the source
/// (CR 701.21a), and cards of its activator's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivationCost {
    pub tap: bool,
    pub life: u32,
    pub sacrifice: bool,
    /// Siege-Gang Commander's "Sacrifice a Goblin": that many permanents
    /// the filter matches, of the activator's, the source among them if it
    /// matches (CR 602.2b, 601.2h, 701.21a). "Another" is `Pred::Other`,
    /// which `Game::sacrificable` can't read: every reader specializes it
    /// to the activating permanent first (`Filter::other_than`).
    pub sacrifice_others: Option<(u32, Filter)>,
    /// "{1}, {T}: …": mana paid as the ability is activated (CR 602.2b,
    /// 601.2g–h).
    pub mana: Option<crate::mana::ManaCost>,
    /// "Discard a creature card", "exile two cards from your graveyard".
    pub cards: Option<CardsPaid>,
    /// Triskelion's "Remove a +1/+1 counter from this creature": counters
    /// taken off its source as it is activated, so one without as many
    /// can't be (CR 602.2b, 118.3).
    pub remove_counters: Option<(CountersRemoved, u32)>,
    /// Recurring Nightmare's "Return this enchantment to its owner's
    /// hand": the source leaves for its owner's hand as it is activated
    /// (CR 602.2b, 601.2h).
    pub return_itself: bool,
    /// Senu, Keen-Eyed Protector's "{T}, Exile Senu": the source leaves
    /// for exile as it is activated (CR 602.2b, 601.2h, 406.2).
    pub exile_itself: bool,
    /// Quirion Ranger's "Return a Forest you control to its owner's
    /// hand": that many permanents the filter matches, of the activator's,
    /// returned as it is activated (CR 602.2b, 601.2h).
    pub return_others: Option<(u32, Filter)>,
    /// Cryptbreaker's "Tap three untapped Zombies you control": that many
    /// untapped permanents the filter matches, of the activator's, the
    /// source among them if it matches, tapped as it is activated (CR
    /// 602.2b, 118.3, 701.26a). No {T} in it, so summoning sickness
    /// doesn't stop it (CR 302.6).
    pub tap_others: Option<(Tapping, Filter)>,
    /// How many {X} its mana cost has, each paid with the X announced as
    /// it is activated, the same X for each (CR 107.3a, 107.3i). Pernicious
    /// Deed's "{X}" is 1, Blast Zone's "{X}{X}" 2.
    pub x: u32,
    /// Bomat Courier's "Discard your hand": every card in it (CR 701.9a),
    /// which an empty hand pays too, by the card's ruling.
    pub discard_hand: bool,
    /// A loyalty ability's (CR 606.4).
    pub loyalty: Option<LoyaltyCost>,
}

/// A loyalty ability's cost: loyalty counters put on its permanent or
/// removed from it (CR 606.4). An ability with one is a loyalty ability
/// (CR 606.2), activated only as CR 606.3 allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoyaltyCost {
    /// "+2", and "0", which puts none.
    Put(u32),
    /// "−2": it can't be activated with fewer on it (CR 606.6).
    Remove(u32),
    /// "−X": X announced as it is activated (CR 107.3a), at most the
    /// loyalty counters on it (CR 606.6).
    RemoveX,
}

/// Cards a cost moves out of a zone of its payer's: `count` of those
/// `filter` matches, chosen as it is paid (CR 601.2h). An activated
/// ability's count is a number; a spell's may be its X (`CardCount`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardsPaid<C = u32> {
    pub how: PaidWith,
    pub count: C,
    pub filter: CardFilter,
    /// Blazing Shoal's "a red card with mana value X": the card's mana
    /// value is the spell's X, the X its controller announced and the
    /// card they exile then had to have (CR 107.3a, 601.2b).
    x_is_mana_value: bool,
}

impl<C> CardsPaid<C> {
    pub fn x_is_mana_value(&self) -> bool {
        self.x_is_mana_value
    }
}

impl CardsPaid<CardCount> {
    /// These cards, `n` of them: the number, or the X announced.
    pub fn counted(self, n: u32) -> CardsPaid {
        CardsPaid {
            how: self.how,
            count: n,
            filter: self.filter,
            x_is_mana_value: self.x_is_mana_value,
        }
    }
}

/// How many cards a spell's cost moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardCount {
    N(u32),
    /// Skeletal Scrying's "exile X cards from your graveyard": the X its
    /// caster announced (CR 107.3a, 601.2b).
    X,
}

/// Where the cards a cost names come from, and where they go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaidWith {
    /// From the hand to the graveyard (CR 701.9a): Survival of the
    /// Fittest.
    Discard,
    /// From the graveyard to exile: Grim Lavamancer.
    ExileFromGraveyard,
    /// From the hand to exile: Blazing Shoal's alternative cost.
    ExileFromHand,
}

/// How much of what its filter matches a cost taps (CR 701.26a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tapping {
    /// Cryptbreaker's "Tap three untapped Zombies you control": that many.
    Exactly(u32),
    /// Crew's "Tap any number of other untapped creatures you control with
    /// total power N or greater" (CR 702.122a): any number, their powers
    /// summed as they are tapped.
    TotalPower(u32),
}

/// An activated ability that isn't a mana ability (CR 602), lowered: its
/// cost, and its instructions with the targets they name, chosen as it is
/// activated (CR 602.2b, 601.2c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activated {
    pub cost: ActivationCost,
    pub program: Program,
    pub limits: ActivationLimits,
    /// A modal one's "Choose one —" (CR 700.2a): each mode by its index
    /// among the bullets, its instructions lowered apart with targets of
    /// their own. `program` is then empty: the mode announced as it is
    /// activated is what it follows (CR 602.2b, 601.2b).
    pub modes: Option<Vec<(u8, Program)>>,
}

impl Activated {
    /// Every instruction list it could follow: its one, or each mode.
    pub fn programs(&self) -> impl Iterator<Item = &Program> {
        std::iter::once(&self.program).chain(self.modes.iter().flatten().map(|(_, p)| p))
    }

    /// The instructions of mode `k` of a modal one; `None` if it isn't
    /// modal or has no such mode.
    pub fn mode(&self, k: u8) -> Option<&Program> {
        self.modes
            .as_ref()?
            .iter()
            .find(|(m, _)| *m == k)
            .map(|(_, p)| p)
    }
}

/// When an activated ability may be activated, beyond any time its
/// controller has priority (CR 602.5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivationLimits {
    /// "Activate only once each turn" (CR 602.5b).
    pub once_per_turn: bool,
    /// "Activate only if …": each condition must hold as it would begin
    /// to be activated, or it is prohibited (CR 602.5).
    pub only_if: Vec<OnlyIf>,
    /// "Activate only as a sorcery": in its controller's main phase with
    /// the stack empty (CR 602.5d, 307.1).
    pub sorcery_speed: bool,
    /// Exhaust's "Activate only once" and power-up's "Activate this
    /// ability only once", of this object (CR 702.177a, 702.193a).
    pub only_once: bool,
    /// Power-up's cost reduced by the permanent's mana cost if it entered
    /// this turn (CR 702.193a).
    pub power_up: bool,
    /// "Activate only during your upkeep": its controller's upkeep step,
    /// in their own turn (CR 602.5, 503.1).
    pub your_upkeep: bool,
    /// "Activate only during your turn": while its controller is the
    /// active player (CR 602.1b, 602.5).
    pub your_turn: bool,
    /// It moves its own card out of a zone other than the battlefield,
    /// so it functions only there (CR 113.6m), activated by the card's
    /// owner with its front face's characteristics (CR 712.6a): which
    /// zone, and how.
    pub elsewhere: Option<Elsewhere>,
    /// "This ability costs {1} less to activate for each Island you
    /// control": generic mana off its total cost (CR 601.2f, 118.7a).
    pub cost_less: Option<AbilityCostLess>,
}

/// How much generic mana an activated ability's own cost change takes
/// off its total cost, counted as that cost is determined (CR 601.2f).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbilityCostLess {
    /// The Lonely Mountain's "{1} less … for each Equipment you control":
    /// `each` for each of the activator's permanents the filter matches.
    Each { each: u32, of: Filter },
    /// Diary of Dreams's "{1} less … for each page counter on this
    /// artifact": `each` for each counter of the kind on its permanent.
    CountersOnItself { each: u32, of: Counter },
}

/// The zone other than the battlefield an activated ability functions
/// in, because its cost or effect moves its card out of there (CR
/// 113.6m).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elsewhere {
    /// Its owner's graveyard (Eternal Dragon's "Return this card from
    /// your graveyard to your hand").
    Graveyard(GraveyardCard),
    /// Its owner's hand, the card discarded as the cost is paid (CR
    /// 602.2b, 601.2h: Steel Wrecking Ball's "{1}{R}, Discard this card:
    /// Destroy target artifact.").
    Hand,
}

/// How an ability that functions only in its card's owner's graveyard
/// moves the card out of there (CR 113.6m).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraveyardCard {
    /// Its effect does, so the card stays until it resolves (Eternal
    /// Dragon's "Return this card from your graveyard to your hand").
    Effect,
    /// Its cost does, so the card is exiled as it is activated (CR
    /// 602.2b, 601.2h: Adorned Crocodile's "Exile this card from your
    /// graveyard").
    ExiledAsCost,
}

/// An activated ability's cost and effect, with the `Let` that binds its
/// targets, or the node with no lowering yet.
pub fn activated(
    bind: &[Objects],
    cost: &[i::Cost],
    effect: &[i::Effect],
    limits: &[i::Limit],
) -> Result<Activated, String> {
    activated_with(bind, cost, effect, limits, None)
}

/// A loyalty ability, "+2: …" or "−X: …": an activated ability whose cost
/// is loyalty counters (CR 606.2, 606.4).
pub fn loyalty(
    bind: &[Objects],
    change: &Signed,
    effect: &[i::Effect],
) -> Result<Activated, String> {
    activated_with(bind, &[], effect, &[], Some(loyalty_cost(change)?))
}

/// The loyalty cost a loyalty ability's symbol prints (CR 606.4), read
/// whether or not the game runs what the ability does.
pub fn loyalty_cost(change: &Signed) -> Result<LoyaltyCost, String> {
    Ok(match change {
        Signed::N(n) if *n >= 0 => LoyaltyCost::Put(n.unsigned_abs()),
        Signed::N(n) => LoyaltyCost::Remove(n.unsigned_abs()),
        Signed::MinusX => LoyaltyCost::RemoveX,
        Signed::PlusX => return Err("a loyalty cost of +X".into()),
    })
}

fn activated_with(
    bind: &[Objects],
    cost: &[i::Cost],
    effect: &[i::Effect],
    limits: &[i::Limit],
    loyalty: Option<LoyaltyCost>,
) -> Result<Activated, String> {
    // Breya's Apprentice's "{T}, Sacrifice an artifact: Choose one —":
    // each mode lowered as the ability's whole instructions would be,
    // with the same cost; the cost and limits, from no instructions at
    // all. Only "choose one": the engine holds an ability's mode as one
    // index. A mode it can't lower refuses the whole ability, and so does
    // one that would work from a graveyard, since where an ability
    // functions can't hang on a mode announced once it is activated.
    if let [i::Effect::Modal { choose, modes }] = effect {
        if !matches!(choose, i::Choose::One) {
            return Err(format!(
                "a modal activated ability choosing {}",
                short(choose)
            ));
        }
        if modes.len() > 16 {
            return Err("a modal activated ability of more than 16 modes".into());
        }
        let mut base = activated_with(bind, cost, &[], limits, loyalty)?;
        let mut lowered = Vec::new();
        for (k, m) in modes.iter().enumerate() {
            let k = u8::try_from(k).expect("at most 16 modes");
            let def = activated_with(bind, cost, m, limits, loyalty)?;
            if def.limits.elsewhere.is_some() {
                return Err(
                    "a modal activated ability with a mode from a graveyard or a hand".into(),
                );
            }
            lowered.push((k, def.program));
        }
        base.modes = Some(lowered);
        return Ok(base);
    }
    let mut limited = ActivationLimits::default();
    for l in limits {
        match l {
            i::Limit::TimesPerTurn(1) => limited.once_per_turn = true,
            // CR 602.5d.
            i::Limit::SorcerySpeed => limited.sorcery_speed = true,
            i::Limit::OnlyIf(c) => limited.only_if.push(only_if(c)?),
            i::Limit::OnlyDuringYourUpkeep => limited.your_upkeep = true,
            i::Limit::OnlyDuringYourTurn => limited.your_turn = true,
            i::Limit::CostChange {
                by,
                less,
                per,
                cond,
            } if limited.cost_less.is_none() => {
                limited.cost_less = Some(ability_cost_less(by, *less, per.as_ref(), cond.as_ref())?)
            }
            other => return Err(format!("an activated ability limited by {}", short(other))),
        }
    }
    // Adorned Crocodile's "Exile this card from your graveyard": a cost
    // that moves its card out of its owner's graveyard, so the ability
    // functions only there (CR 113.6m), paid by the engine apart from the
    // rest (`Game::pay_own_costs`).
    let exiles_from_graveyard = |c: &i::Cost| {
        matches!(c, i::Cost::Exile(o)
            if o.quant == Quant::SelfRef
                && o.filter.posts == [Post::In(i::Zone::Graveyard(i::Player::You))]
                && i::Filter { posts: Vec::new(), ..o.filter.clone() } == i::Filter::default())
    };
    let exiled_as_cost = match cost.iter().filter(|c| exiles_from_graveyard(c)).count() {
        0 => false,
        1 => true,
        _ => return Err("an activation cost exiling its card twice".into()),
    };
    // Steel Wrecking Ball's "Discard this card": a cost that moves its
    // card out of its owner's hand, so the ability functions only there
    // (CR 113.6m), paid by the engine apart from the rest.
    let discards_itself = |c: &i::Cost| {
        matches!(c, i::Cost::Discard(o)
            if o.quant == Quant::SelfRef && o.filter == i::Filter::default())
    };
    let discarded_as_cost = match cost.iter().filter(|c| discards_itself(c)).count() {
        0 => false,
        1 => true,
        _ => return Err("an activation cost discarding its card twice".into()),
    };
    if exiled_as_cost && discarded_as_cost {
        return Err("an activation cost exiling and discarding its card".into());
    }
    let cost: Vec<i::Cost> = cost
        .iter()
        .filter(|c| !exiles_from_graveyard(c) && !discards_itself(c))
        .cloned()
        .collect();
    // "Sacrifice a creature: …the sacrificed creature's power", station's
    // "Tap another untapped creature you control: …the tapped creature's
    // power": the cost names a `Let` binder, the one permanent sacrificed
    // or tapped (CR 602.2b, 601.2h).
    let mut paid = None;
    let cost: Vec<i::Cost> = cost
        .iter()
        .map(|c| match c {
            i::Cost::Sacrifice(Objects {
                quant: Quant::Introduced(k),
                filter,
            }) if *filter == i::Filter::default() => {
                let b = bind
                    .len()
                    .checked_sub(1 + *k as usize)
                    .ok_or("a sacrifice cost out of scope")?;
                if bind[b].quant != Quant::One || paid.is_some() {
                    return Err(format!("a cost sacrificing {}", short(&bind[b].quant)));
                }
                paid = Some((b, Obj::Sacrificed));
                Ok(i::Cost::Sacrifice(bind[b].clone()))
            }
            i::Cost::TapUntapped(Objects {
                quant: Quant::Introduced(k),
                filter,
            }) if *filter == i::Filter::default() => {
                let b = bind
                    .len()
                    .checked_sub(1 + *k as usize)
                    .ok_or("a tapping cost out of scope")?;
                if paid.is_some() {
                    return Err("a cost paid with two permanents it names".into());
                }
                if !matches!(bind[b].quant, Quant::One | Quant::Another) {
                    return Err(format!("a cost tapping {}", short(&bind[b].quant)));
                }
                paid = Some((b, Obj::Tapped));
                Ok(i::Cost::TapUntapped(bind[b].clone()))
            }
            c => Ok(c.clone()),
        })
        .collect::<Result<_, String>>()?;
    let mut cost = activation_cost(&cost)?;
    cost.loyalty = loyalty;
    // CR 601.2f: the reduction is off the total cost, X included, which
    // the engine fixes before X is announced.
    if limited.cost_less.is_some() && cost.x > 0 {
        return Err("an activated ability's own cost change beside an X".into());
    }
    let mut scope = Scope::new(bind);
    scope.paid = paid;
    // CR 107.3a: an X in its cost, "{X}" or "−X", is announced.
    scope.cost_x = cost.x > 0 || loyalty == Some(LoyaltyCost::RemoveX);
    let effects = scope.effects(effect)?;
    // Eternal Dragon's "Return this card from your graveyard to your
    // hand": it functions only there (CR 113.6m), where the engine offers
    // one whose cost is mana alone, with no target and no limit but its
    // timing: one a permanent's cost or limit would read has none.
    let moves_itself = moves_itself_from_graveyard(&effects);
    if moves_itself && exiled_as_cost {
        return Err("an activated ability moving its card from a graveyard twice".into());
    }
    if moves_itself && discarded_as_cost {
        return Err("an activated ability moving its card from a hand and a graveyard".into());
    }
    if discarded_as_cost {
        let mana_alone = ActivationCost {
            mana: cost.mana.clone(),
            ..ActivationCost::default()
        };
        if cost != mana_alone {
            return Err("an activation cost other than mana from a hand".into());
        }
        // `actions`' hand scan reads only sorcery speed.
        if limited.once_per_turn
            || limited.only_once
            || !limited.only_if.is_empty()
            || limited.your_upkeep
            || limited.your_turn
            || limited.cost_less.is_some()
        {
            return Err("an activated ability from a hand limited by more than timing".into());
        }
        // Its card is in a graveyard by the time it resolves, a new object
        // (CR 400.7) the engine follows no "this card" or "it" to, and the
        // ability has no object to be its source: Trumpeting Carnosaur's
        // "It deals 3 damage".
        if names_itself(effect) || names_exiled_with_itself(effect) {
            return Err("an activated ability from a hand naming its card".into());
        }
        limited.elsewhere = Some(Elsewhere::Hand);
    }
    if moves_itself || exiled_as_cost {
        let mana_alone = ActivationCost {
            mana: cost.mana.clone(),
            ..ActivationCost::default()
        };
        if cost != mana_alone {
            return Err("an activation cost other than mana from a graveyard".into());
        }
        // One whose card stays until it resolves is activated with no
        // target chosen (`Action::ActivateFromGraveyard`).
        if moves_itself && !scope.program.targets.is_empty() {
            return Err("an activated ability from a graveyard with a target".into());
        }
        if limited.once_per_turn
            || limited.only_once
            || !limited.only_if.is_empty()
            || limited.cost_less.is_some()
        {
            return Err("an activated ability from a graveyard limited by more than timing".into());
        }
        // `actions`' graveyard scan reads only sorcery speed and the upkeep.
        if limited.your_turn {
            return Err("an activated ability from a graveyard limited to your turn".into());
        }
        if exiled_as_cost {
            // Its card is exiled by the time it resolves, a new object (CR
            // 400.7) the engine follows no "this card" or "it" to, and the
            // ability has no object to be its source.
            if names_itself(effect) || names_exiled_with_itself(effect) {
                return Err("an activated ability from a graveyard naming its card".into());
            }
            // A target chosen before its card is exiled (CR 601.2c comes
            // before 601.2h) could be that card, which "another" would
            // have to tell from the rest with no object to tell it by.
            if scope.program.targets.iter().any(TargetSpec::in_graveyard) {
                return Err(
                    "an activated ability exiling its card with a target card in a graveyard"
                        .into(),
                );
            }
            limited.elsewhere = Some(Elsewhere::Graveyard(GraveyardCard::ExiledAsCost));
        } else {
            // Its card, once it has left the graveyard, is a new object
            // (CR 400.7), and the game resolves the ability as doing
            // nothing then.
            if !matches!(
                effects.as_slice(),
                [Effect::SelfFromGraveyardToHand | Effect::SelfFromGraveyardToBattlefield { .. }]
            ) {
                return Err(
                    "an activated ability from a graveyard doing more than returning its card"
                        .into(),
                );
            }
            limited.elsewhere = Some(Elsewhere::Graveyard(GraveyardCard::Effect));
        }
    }
    // The engine pays a cost moving the source or the hand before its
    // targets are chosen, so a source sacrificed or a hand discarded would
    // be in the graveyard among the cards a target there can be (CR 601.2c
    // comes before 601.2h).
    if (cost.sacrifice || cost.discard_hand)
        && scope.program.targets.iter().any(TargetSpec::in_graveyard)
    {
        return Err(
            "an activation cost moving cards to a graveyard beside a target card in a graveyard"
                .into(),
        );
    }
    scope.program.effects = effects;
    Ok(Activated {
        cost,
        program: scope.program,
        limits: limited,
        modes: None,
    })
}

/// What an "Activate only if" asks of the game, read from the ability's
/// controller (CR 602.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnlyIf {
    /// "an opponent lost life this turn".
    OpponentLostLife,
    /// Threshold's "there are seven or more cards in your graveyard".
    CardsInYourGraveyard(Count),
    /// "an opponent controls more lands than you": some opponent controls
    /// more permanents the filter matches than its controller does.
    OpponentControlsMore(Filter),
    /// "you control a creature with power 4 or greater": counted among
    /// the source's controller's permanents.
    YouControl(YouControl),
    /// "this land entered this turn": the source, as the object it is now
    /// (CR 400.7), entered the battlefield this turn.
    EnteredThisTurn,
    /// "you have the city's blessing" (CR 702.131c).
    CitysBlessing,
}

pub(crate) fn only_if(c: &i::Condition) -> Result<OnlyIf, String> {
    Ok(match c {
        i::Condition::DidThisTurn(e)
            if matches!(&**e, i::Event::LosesLife(i::Player::AnOpponent)) =>
        {
            OnlyIf::OpponentLostLife
        }
        i::Condition::AmountIs {
            n: i::Amount::CountOf(o),
            op,
            value: i::Amount::N(v),
        } => match cards_in_graveyards(o) {
            Some(Ok(Amount::CardsInGraveyards {
                whose: Whose::Yours,
                named: None,
                filter,
            })) if filter == CardFilter(vec![Filter::default()]) => {
                OnlyIf::CardsInYourGraveyard(count_of(*op, *v)?)
            }
            Some(Err(node)) => return Err(node),
            _ => return Err("an activated ability limited by OnlyIf(AmountIs)".into()),
        },
        i::Condition::ControlsMore {
            who: i::Player::AnOpponent,
            what,
            than: i::Player::You,
        } => {
            let f = objects(&Objects {
                quant: Quant::All,
                filter: what.clone(),
            })?;
            // Counted per player, so a filter that says whose, or reads
            // its source, would count something else.
            if f.0.iter().any(|p| !p.of_characteristics()) {
                return Err(
                    "an activated ability limited by OnlyIf(ControlsMore) of a relative filter"
                        .into(),
                );
            }
            OnlyIf::OpponentControlsMore(f)
        }
        i::Condition::YouControl(o) => OnlyIf::YouControl(you_control(o)?),
        i::Condition::CitysBlessing(i::Player::You) => OnlyIf::CitysBlessing,
        i::Condition::DidThisTurn(e)
            if matches!(&**e, i::Event::Enters { what, under: None, state: None }
                if itself(what)) =>
        {
            OnlyIf::EnteredThisTurn
        }
        other => {
            return Err(format!(
                "an activated ability limited by OnlyIf({})",
                short(other)
            ))
        }
    })
}

fn activation_cost(cost: &[i::Cost]) -> Result<ActivationCost, String> {
    let mut paid = ActivationCost::default();
    for c in cost {
        match c {
            i::Cost::Tap => paid.tap = true,
            i::Cost::PayLife(i::Amount::N(n)) => paid.life += n,
            i::Cost::Sacrifice(o) if itself(o) => paid.sacrifice = true,
            i::Cost::ReturnToHand(o) if itself(o) => paid.return_itself = true,
            i::Cost::Exile(o) if itself(o) => paid.exile_itself = true,
            i::Cost::DiscardHand => paid.discard_hand = true,
            i::Cost::ReturnToHand(o) if paid.return_others.is_none() => {
                paid.return_others = Some(permanents_paid(o)?)
            }
            // Wight of the Reliquary's "Sacrifice another creature": one
            // that isn't the ability's source (`Filter::other_than`).
            i::Cost::Sacrifice(o)
                if paid.sacrifice_others.is_none() && o.quant == Quant::Another =>
            {
                let (n, mut f) = permanents_paid(&Objects {
                    quant: Quant::One,
                    filter: o.filter.clone(),
                })?;
                f.0.push(Pred::Other);
                paid.sacrifice_others = Some((n, f))
            }
            i::Cost::Sacrifice(o) if paid.sacrifice_others.is_none() => {
                paid.sacrifice_others = Some(permanents_paid(o)?)
            }
            i::Cost::Mana(m) if paid.mana.is_none() => {
                // The {X}s are counted apart, since the X is announced as
                // it is activated; any other variable symbol refuses in
                // `from_symbols`.
                let (xs, rest): (Vec<_>, Vec<_>) = m.0.iter().cloned().partition(|s| s == "X");
                paid.x = xs.len() as u32;
                paid.mana = Some(crate::mana::ManaCost::from_symbols(&i::Mana(rest))?)
            }
            i::Cost::Discard(o) if paid.cards.is_none() && o.filter.posts.is_empty() => {
                paid.cards = Some(ability_cards_paid(PaidWith::Discard, o)?)
            }
            i::Cost::Exile(o)
                if paid.cards.is_none()
                    && o.filter.posts == [Post::In(i::Zone::Graveyard(i::Player::You))] =>
            {
                paid.cards = Some(ability_cards_paid(PaidWith::ExileFromGraveyard, o)?)
            }
            // Station's "Tap another untapped creature you control": one
            // that isn't the ability's source (`Filter::other_than`).
            i::Cost::TapUntapped(o) if paid.tap_others.is_none() && o.quant == Quant::Another => {
                let (n, mut f) = permanents_tapped(&Objects {
                    quant: Quant::One,
                    filter: o.filter.clone(),
                })?;
                f.0.push(Pred::Other);
                paid.tap_others = Some((Tapping::Exactly(n), f))
            }
            i::Cost::TapUntapped(o) if paid.tap_others.is_none() => {
                let (n, f) = permanents_tapped(o)?;
                paid.tap_others = Some((Tapping::Exactly(n), f))
            }
            i::Cost::RemoveCounters {
                n: i::Amount::N(n),
                kind,
                from,
            } if paid.remove_counters.is_none() && itself(from) => {
                let kind = counter(kind).ok_or("an activation cost of a counter")?;
                paid.remove_counters = Some((CountersRemoved::Of(kind), *n));
            }
            i::Cost::RemoveAnyCounters {
                n: i::Amount::N(n),
                from,
            } if paid.remove_counters.is_none() && itself(from) => {
                paid.remove_counters = Some((CountersRemoved::Any, *n));
            }
            other => return Err(format!("an activation cost of {}", short(other))),
        }
    }
    // The source, sacrificed as it is activated, would be counted again
    // among the others.
    if paid.sacrifice && paid.sacrifice_others.is_some() {
        return Err("an activation cost sacrificing itself and another".into());
    }
    // A source can leave the battlefield only once.
    if [paid.return_itself, paid.sacrifice, paid.exile_itself]
        .iter()
        .filter(|l| **l)
        .count()
        > 1
    {
        return Err("an activation cost moving itself two ways".into());
    }
    // The permanents it taps could be the source it taps, or ones it then
    // moves, and which is paid first isn't modelled.
    if paid.tap_others.is_some()
        && (paid.tap
            || paid.sacrifice
            || paid.return_itself
            || paid.exile_itself
            || paid.sacrifice_others.is_some()
            || paid.return_others.is_some())
    {
        return Err("an activation cost tapping permanents and another of them".into());
    }
    // One permanent could be both what a cost returns and what it
    // sacrifices, or the source returned twice, and which is paid first
    // isn't modelled.
    if paid.return_others.is_some()
        && (paid.sacrifice
            || paid.return_itself
            || paid.exile_itself
            || paid.sacrifice_others.is_some())
    {
        return Err("an activation cost returning permanents and leaving another way".into());
    }
    Ok(paid)
}

/// An activated ability's cards, of a number it says: its X is
/// announced with its mana (CR 602.2b, 107.3a), which a count of cards
/// here doesn't read.
fn ability_cards_paid(how: PaidWith, o: &Objects) -> Result<CardsPaid, String> {
    let paid = cards_paid(how, o, &[])?;
    match paid.count {
        CardCount::N(n) => Ok(paid.counted(n)),
        CardCount::X => Err("an activation cost of X cards".into()),
    }
}

/// "A creature card", "two cards from your graveyard": how many, and
/// which by their characteristics, less the zone `rest` leaves of its
/// posts.
fn cards_paid(how: PaidWith, o: &Objects, rest: &[Post]) -> Result<CardsPaid<CardCount>, String> {
    let count = match &o.quant {
        Quant::One => CardCount::N(1),
        Quant::N(i::Amount::N(n)) => CardCount::N(*n),
        Quant::N(i::Amount::X) => CardCount::X,
        q => return Err(format!("a cost of {} cards", short(q))),
    };
    // "Two cards": any card, as `card_filter` reads it, which also reads
    // what `rest` says of it or refuses.
    let filter = card_filter(&Objects {
        quant: Quant::One,
        filter: i::Filter {
            posts: rest.to_vec(),
            ..o.filter.clone()
        },
    })?;
    Ok(CardsPaid {
        how,
        count,
        filter,
        x_is_mana_value: false,
    })
}

/// "You may reveal this card from your opening hand. If you do, at the
/// beginning of the first upkeep, create a 1/1 red Phyrexian Goblin
/// creature token with haste" (CR 103.6b): the delayed trigger's
/// instructions.
pub fn opening_reveal(effects: &[i::Effect]) -> Result<Program, String> {
    let [i::Effect::Delayed {
        step: i::Step::Upkeep(i::Whose::First),
        then,
    }] = effects
    else {
        return Err("a reveal from the opening hand other than for the first upkeep".into());
    };
    let mut scope = Scope::new(&[]);
    let effects = scope.effects(then)?;
    if !scope.program.targets.is_empty() {
        return Err("a reveal from the opening hand with a target".into());
    }
    Ok(Program {
        targets: Vec::new(),
        effects,
    })
}

/// Station (CR 702.184a): "Tap another untapped creature you control:
/// Put a number of charge counters on this permanent equal to the tapped
/// creature's power. Activate only as a sorcery." The rule's own words,
/// read by Insight and lowered as any activated ability is, the tapped
/// creature's power read as the ability resolves (CR 608.2h). A static
/// that has it use another characteristic (CR 702.184c) is refused where
/// it is printed, since no lowering reads one.
pub fn station(k: &i::Keyword) -> Option<Result<Activated, String>> {
    if !k.name.eq_ignore_ascii_case("station") {
        return None;
    }
    if k.param.is_some() {
        return Some(Err("station with a parameter".into()));
    }
    const MEANS: &str = "Tap another untapped creature you control: Put a number of charge \
                         counters on this permanent equal to the tapped creature's power. \
                         Activate only as a sorcery.";
    let face = Face {
        name: "Station",
        type_line: "Artifact",
        text: MEANS,
    };
    let mut lines = read_face(&face, "Station");
    if lines.len() != 1 {
        return Some(Err("station read as several lines".into()));
    }
    Some(match lines.remove(0).parsed {
        Ok(i::Ability::Let { bind, ability }) => match *ability {
            i::Ability::Activated {
                cost,
                effect,
                limits,
            } => activated(&bind, &cost, &effect, &limits),
            other => Err(format!("station read as {}", short(&other))),
        },
        Ok(other) => Err(format!("station read as {}", short(&other))),
        Err(b) => Err(format!("station unread at {}", b.at)),
    })
}

/// CR 702.182a: "Job select" means "When this Equipment enters, create a
/// 1/1 colorless Hero creature token, then attach this Equipment to it."
/// `None` if the keyword isn't job select.
pub fn job_select(k: &i::Keyword) -> Option<Result<Triggered, String>> {
    if !k.name.eq_ignore_ascii_case("job select") {
        return None;
    }
    if k.param.is_some() {
        return Some(Err("job select with a parameter".into()));
    }
    const MEANS: &str = "When this Equipment enters, create a 1/1 colorless Hero creature \
                         token, then attach this Equipment to it.";
    let face = Face {
        name: "Job select",
        type_line: "Artifact — Equipment",
        text: MEANS,
    };
    let mut lines = read_face(&face, "Job select");
    if lines.len() != 1 {
        return Some(Err("job select read as several lines".into()));
    }
    Some(match lines.remove(0).parsed {
        Ok(i::Ability::Triggered {
            trigger,
            effect,
            limits,
        }) => triggered(&[], &trigger, &effect, &limits),
        Ok(other) => Err(format!("job select read as {}", short(&other))),
        Err(b) => Err(format!("job select unread at {}", b.at)),
    })
}

/// CR 702.181a: "Mobilize N" means "Whenever this creature attacks,
/// create N 1/1 red Warrior creature tokens. Those tokens enter tapped and
/// attacking. Sacrifice them at the beginning of the next end step." Read
/// through Insight in the reminder text's words, which say the same in one
/// creation, "Mobilize X, where X is …" with X counted as it resolves (CR
/// 608.2h). `None` if the keyword isn't mobilize.
pub fn mobilize(k: &i::Keyword) -> Option<Result<Triggered, String>> {
    if !k.name.eq_ignore_ascii_case("mobilize") {
        return None;
    }
    // "Mobilize X, where X is the number of creature cards in your
    // graveyard": read as two tokens, its count then X.
    let (n, x) = match &k.param {
        Some(i::KeywordParam::N(i::Amount::N(n))) => (n, None),
        Some(i::KeywordParam::N(x)) => (&2, Some(x)),
        _ => return Some(Err("mobilize without an amount".into())),
    };
    const WORDS: [&str; 10] = [
        "a", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let Some(word) = (*n as usize).checked_sub(1).and_then(|i| WORDS.get(i)) else {
        return Some(Err(format!("mobilize {n}")));
    };
    let means = if *n == 1 {
        "Whenever this creature attacks, create a tapped and attacking 1/1 red Warrior \
         creature token. Sacrifice it at the beginning of the next end step."
            .to_string()
    } else {
        format!(
            "Whenever this creature attacks, create {word} tapped and attacking 1/1 red \
             Warrior creature tokens. Sacrifice them at the beginning of the next end step."
        )
    };
    let face = Face {
        name: "Mobilize",
        type_line: "Creature",
        text: &means,
    };
    let mut lines = read_face(&face, "Mobilize");
    if lines.len() != 1 {
        return Some(Err("mobilize read as several lines".into()));
    }
    Some(match lines.remove(0).parsed {
        Ok(i::Ability::Triggered {
            trigger,
            mut effect,
            limits,
        }) => {
            if let Some(x) = x {
                // "Sacrifice them" binds the tokens made: the creation is
                // inside that `With`.
                let Some(i::Effect::Create { n, .. }) = effect
                    .iter_mut()
                    .flat_map(|e| match e {
                        i::Effect::With { then, .. } => then.iter_mut().collect::<Vec<_>>(),
                        e => vec![e],
                    })
                    .find(|e| matches!(e, i::Effect::Create { .. }))
                else {
                    return Some(Err("mobilize read without its tokens".into()));
                };
                *n = x.clone();
            }
            triggered(&[], &trigger, &effect, &limits)
        }
        Ok(other) => Err(format!("mobilize read as {}", short(&other))),
        Err(b) => Err(format!("mobilize unread at {}", b.at)),
    })
}

/// CR 702.189a: "Firebending N" means "Whenever this creature attacks,
/// add N {R}. Until end of combat, you don't lose this mana as steps and
/// phases end." Read through Insight in those words, N red mana symbols.
/// "Firebending X, where X is …" adds X {R} counted as it resolves (CR
/// 608.2h). `None` if the keyword isn't firebending.
pub fn firebending(k: &i::Keyword) -> Option<Result<Triggered, String>> {
    if !k.name.eq_ignore_ascii_case("firebending") {
        return None;
    }
    // "Firebending X, where X is this creature's power": its X {R} read
    // as one {R} once for each.
    let (n, x) = match &k.param {
        Some(i::KeywordParam::N(i::Amount::N(n))) => (n, None),
        Some(i::KeywordParam::N(x)) => (&1, Some(x)),
        _ => return Some(Err("firebending without an amount".into())),
    };
    if !(1..=20).contains(n) {
        return Some(Err(format!("firebending {n}")));
    }
    let means = format!(
        "Whenever this creature attacks, add {}. Until end of combat, you don't lose this mana \
         as steps and phases end.",
        "{R}".repeat(*n as usize)
    );
    let face = Face {
        name: "Firebending",
        type_line: "Creature",
        text: &means,
    };
    let mut lines = read_face(&face, "Firebending");
    if lines.len() != 1 {
        return Some(Err("firebending read as several lines".into()));
    }
    Some(match lines.remove(0).parsed {
        Ok(i::Ability::Triggered {
            trigger,
            mut effect,
            limits,
        }) => {
            if let Some(x) = x {
                let Some(add) = effect
                    .iter_mut()
                    .find(|e| matches!(e, i::Effect::AddMana(i::ManaAdd::Symbols(_))))
                else {
                    return Some(Err("firebending read without its add".into()));
                };
                let i::Effect::AddMana(i::ManaAdd::Symbols(mana)) = add else {
                    unreachable!("found")
                };
                *add = i::Effect::AddMana(i::ManaAdd::AmountOf {
                    mana: mana.clone(),
                    n: x.clone(),
                });
            }
            triggered(&[], &trigger, &effect, &limits)
        }
        Ok(other) => Err(format!("firebending read as {}", short(&other))),
        Err(b) => Err(format!("firebending unread at {}", b.at)),
    })
}

/// Equip's "[Cost]: Attach this permanent to target creature you control.
/// Activate only as a sorcery" (CR 702.6a), `None` if the keyword isn't
/// equip, and the node it can't lower if it equips only some creatures
/// ("Equip legendary creature {3}").
pub fn equip(k: &i::Keyword) -> Option<Result<Activated, String>> {
    if !k.name.eq_ignore_ascii_case("equip") {
        return None;
    }
    Some(match &k.param {
        Some(i::KeywordParam::Cost(cost)) => activation_cost(cost).map(|cost| Activated {
            cost,
            program: Program {
                targets: vec![TargetSpec::Permanent(Filter(vec![
                    Pred::Is(Prop::Type(CardType::Creature)),
                    Pred::YouControl,
                ]))],
                effects: vec![Effect::Attach {
                    what: Obj::Itself,
                    to: Obj::Target(0),
                }],
            },
            limits: ActivationLimits {
                sorcery_speed: true,
                ..ActivationLimits::default()
            },
            modes: None,
        }),
        _ => Err("equip to only some creatures".into()),
    })
}

/// CR 702.122a: "Crew N" means "Tap any number of other untapped
/// creatures you control with total power N or greater: This permanent
/// becomes an artifact creature until end of turn."
pub fn crew(k: &i::Keyword) -> Option<Result<Activated, String>> {
    if !k.name.eq_ignore_ascii_case("crew") {
        return None;
    }
    Some(match &k.param {
        Some(i::KeywordParam::N(i::Amount::N(n))) if *n > 0 => Ok(Activated {
            cost: ActivationCost {
                tap_others: Some((
                    Tapping::TotalPower(*n),
                    Filter(vec![
                        Pred::Is(Prop::Type(CardType::Creature)),
                        Pred::YouControl,
                        Pred::Other,
                    ]),
                )),
                ..ActivationCost::default()
            },
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::UntilEndOfTurn {
                    on: On::One(Obj::Itself),
                    ops: vec![Op::AddTypes(
                        [CardType::Artifact, CardType::Creature].into(),
                    )],
                    per: None,
                }],
            },
            limits: ActivationLimits::default(),
            modes: None,
        }),
        _ => Err("crew of other than a number".into()),
    })
}

/// CR 702.171a: "Saddle N" means "Tap any number of other untapped
/// creatures you control with total power N or greater: This permanent
/// becomes saddled until end of turn. Activate only as a sorcery."
pub fn saddle(k: &i::Keyword) -> Option<Result<Activated, String>> {
    if !k.name.eq_ignore_ascii_case("saddle") {
        return None;
    }
    Some(match &k.param {
        Some(i::KeywordParam::N(i::Amount::N(n))) if *n > 0 => Ok(Activated {
            cost: ActivationCost {
                tap_others: Some((
                    Tapping::TotalPower(*n),
                    Filter(vec![
                        Pred::Is(Prop::Type(CardType::Creature)),
                        Pred::YouControl,
                        Pred::Other,
                    ]),
                )),
                ..ActivationCost::default()
            },
            program: Program {
                targets: Vec::new(),
                effects: vec![Effect::BecomesSaddled(On::One(Obj::Itself))],
            },
            limits: ActivationLimits {
                sorcery_speed: true,
                ..ActivationLimits::default()
            },
            modes: None,
        }),
        _ => Err("saddle of other than a number".into()),
    })
}

/// "The number of fuse counters on this artifact": the counter's kind,
/// or `None` for any other count.
fn counters_on_itself(o: &Objects) -> Option<Result<Counter, String>> {
    match (&o.quant, &o.filter) {
        (
            Quant::Plural,
            i::Filter {
                kind: Some(i::Noun::Counter(Some(kind))),
                posts,
                alts,
                or: None,
            },
        ) if alts.is_empty() && matches!(posts.as_slice(), [Post::On(on)] if itself(on)) => {
            Some(counter(kind).ok_or_else(|| "a count of an unknown counter".to_string()))
        }
        _ => None,
    }
}

/// "The number of counters on ~", no kind named: Savanti Romero's.
fn all_counters_on_itself(o: &Objects) -> bool {
    matches!(
        (&o.quant, &o.filter),
        (
            Quant::Plural,
            i::Filter {
                kind: Some(i::Noun::Counter(None)),
                posts,
                alts,
                or: None,
            },
        ) if alts.is_empty() && matches!(posts.as_slice(), [Post::On(on)] if itself(on))
    )
}

/// "Choose one. If this spell was cast using teamwork, choose both
/// instead.": the optional cost whose paying chooses both of a spell's two
/// modes, and not paying it one (CR 700.2a, 702.194b). `None` for any
/// other choice, or one the caster may decline ("you may choose both").
pub fn upgraded_by(choose: &i::Choose, modes: usize) -> Option<Paid> {
    let i::Choose::Upgrade {
        base,
        cond,
        to,
        may: false,
    } = choose
    else {
        return None;
    };
    match (&**base, &**to, paid_condition(cond)) {
        (
            i::Choose::One,
            i::Choose::N(2),
            Some((by @ (Paid::Teamwork | Paid::Additional), true)),
        ) if modes == 2 => Some(by),
        _ => None,
    }
}

/// The optional cost a modal spell's text says chooses its modes, as
/// `upgraded_by`.
pub fn modes_upgraded_by(effects: &[i::Effect]) -> Option<Paid> {
    match effects {
        [i::Effect::Modal { choose, modes }] => upgraded_by(choose, modes.len()),
        _ => None,
    }
}

/// "If this spell was kicked" said other than in a spell's own
/// instructions, which have the only record of what was paid to cast it.
const UNSPELLED_PAID: &str = "an if of an optional cost other than a spell's own";

/// Whether these instructions, or any they hold, ask whether an optional
/// cost was paid.
fn reads_paid(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, Effect::Kicked { .. }) || e.inner().is_some_and(reads_paid))
}

/// CR 702.194c: a target of a part of a spell that has its effect only if
/// teamwork was used is chosen only if it was, which the casting doesn't
/// ask yet.
const UNCHOSEN_TEAMWORK_TARGET: &str = "a target chosen only if the spell was cast using teamwork";

/// A target of a part of a spell that has its effect only if its optional
/// additional cost was paid, chosen only if it was (CR 702.194c for
/// teamwork's), which the casting doesn't ask yet. Kicker's is read as
/// the rest of the spell's targets are.
fn unchosen_target(by: Paid) -> &'static str {
    match by {
        Paid::Teamwork => UNCHOSEN_TEAMWORK_TARGET,
        Paid::Kicker | Paid::Additional | Paid::Beheld => {
            "a target chosen only if the spell's additional cost was paid"
        }
    }
}

/// "If this spell was kicked" (CR 702.33d), "if this spell was cast using
/// teamwork" (CR 702.194b), or "if it wasn't": which optional cost it
/// asks of the spell resolving, and whether it holds when that cost was
/// paid.
fn paid_condition(cond: &i::Condition) -> Option<(Paid, bool)> {
    match cond {
        i::Condition::WasKicked => Some((Paid::Kicker, true)),
        i::Condition::CastUsing { what, keyword }
            if itself(what) && keyword.eq_ignore_ascii_case("teamwork") =>
        {
            Some((Paid::Teamwork, true))
        }
        i::Condition::AdditionalCostPaid => Some((Paid::Additional, true)),
        // CR 701.4b: of the behold its spell may be cast paying, whose
        // quality `runnable` checks is this one.
        i::Condition::Beheld(_) => Some((Paid::Beheld, true)),
        i::Condition::Not(c) => paid_condition(c).map(|(by, was)| (by, !was)),
        _ => None,
    }
}

fn itself(o: &Objects) -> bool {
    o.quant == Quant::SelfRef && o.filter == i::Filter::default()
}

/// "Sacrifices it", "you may sacrifice it": of the one permanent the
/// binder just before says, as nothing more.
fn sacrifices_bound(e: &i::Effect) -> bool {
    let bound =
        |what: &Objects| what.quant == Quant::Introduced(0) && what.filter == i::Filter::default();
    match e {
        i::Effect::Sacrifice { what, .. } => bound(what),
        i::Effect::May {
            who: i::Player::You,
            then,
        } => matches!(then.first(), Some(i::Effect::Sacrifice {
            who: i::Player::You,
            what,
        }) if bound(what)),
        _ => false,
    }
}

/// How many instructions among these, or in them, put cards into a hand.
fn puts_into_hand(effects: &[Effect]) -> u32 {
    effects
        .iter()
        .map(|e| {
            u32::from(matches!(e, Effect::ToHand { .. }))
                + e.inner().into_iter().map(puts_into_hand).sum::<u32>()
        })
        .sum()
}

/// "If you put a Town card into your hand this way", and "if you didn't
/// put a card into your hand this way": the card it says, and whether
/// one was put.
fn put_into_hand_this_way(cond: &i::Condition) -> Option<(&Objects, bool)> {
    let (event, holds) = match cond {
        i::Condition::ThisWay(e) => (e, true),
        i::Condition::Not(c) => match &**c {
            i::Condition::ThisWay(e) => (e, false),
            _ => return None,
        },
        _ => return None,
    };
    match &**event {
        i::Event::Puts {
            who: i::Player::You,
            what,
            to: i::Zone::Hand(i::Player::You),
        } if what.quant == Quant::One
            && what.filter.kind == Some(i::Noun::Card)
            && what.filter.posts.is_empty() =>
        {
            Some((what, holds))
        }
        _ => None,
    }
}

/// "If it has a +1/+1 counter on it", "if it has no +1/+1 counters on
/// it", of an object a binder names: it, the kind, and whether one is.
fn target_has_counter(cond: &i::Condition) -> Option<(&Objects, &i::CounterKind, bool)> {
    let (c, has) = match cond {
        i::Condition::Not(c) => (&**c, false),
        c => (c, true),
    };
    match c {
        i::Condition::HasCounter {
            what,
            kind: Some(kind),
        } if matches!(what.quant, Quant::Bound(_) | Quant::Introduced(_)) => {
            Some((what, kind, has))
        }
        _ => None,
    }
}

/// "If it has no ice counters on it", of the ability's source: the kind.
/// A condition on counters of any kind isn't read.
fn source_has_no_counters(cond: &i::Condition) -> Option<&i::CounterKind> {
    let i::Condition::Not(c) = cond else {
        return None;
    };
    match &**c {
        i::Condition::HasCounter {
            what,
            kind: Some(kind),
        } if itself(what) => Some(kind),
        _ => None,
    }
}

/// What a spell's total cost asks beyond mana (CR 601.2f), paid with it
/// as the spell is cast (CR 601.2h).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OtherCosts {
    /// CR 119.4.
    pub life: u32,
    /// "Sacrifice a creature", "sacrifice two Mountains": that many
    /// permanents the filter matches, of the caster's (CR 701.21a).
    pub sacrifice: Option<(u32, Filter)>,
    /// What the cost returns to its owner's hand.
    pub returned: Option<Returned>,
    /// The cards it exiles from the hand or the graveyard (CR 601.2h).
    pub cards: Option<CardsPaid<CardCount>>,
    /// Battle Screech's flashback "Tap three untapped white creatures you
    /// control": that many untapped permanents the filter matches, of the
    /// caster's (CR 601.2h, 118.3, 701.26a).
    pub tapped: Option<(u32, Filter)>,
    /// Kinsbaile Aspirant's "behold a Kithkin": a permanent of the
    /// caster's or a card in their hand the filter matches, chosen or
    /// revealed, which moves nothing (CR 701.4a).
    pub beheld: Option<Filter>,
}

/// Permanents a spell's cost returns to their owner's hand (CR 601.2h).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Returned {
    /// Gush's "return two Islands you control to their owner's hand":
    /// that many permanents the filter matches, of the caster's.
    Permanents(u32, Filter),
    /// Sneak's "returning an unblocked creature you control to its
    /// owner's hand" (CR 702.190a): an attacking creature of the
    /// caster's that no creature was declared blocking (CR 509.1h).
    UnblockedCreature,
}

/// When a card may be cast for an alternative cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastWhen {
    /// With the timing its type has (CR 117.1a), or flash's.
    AsItsType,
    /// Sneak's "any time you could cast an instant during your declare
    /// blockers step" (CR 702.190a).
    YourDeclareBlockers,
    /// Force of Virtue's "If it's not your turn, you may exile a white
    /// card from your hand rather than pay this spell's mana cost": with
    /// the timing its type has, while another player is the active player
    /// (CR 102.1).
    NotYourTurn,
}

/// Who orders cards put into a library together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arranged {
    /// Their owner, as they like (CR 401.4).
    Chosen,
    /// Chance: "in a random order".
    Random,
}

/// Where a card is cast from by an alternative cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastFrom {
    Hand,
    Graveyard,
    /// Madness's: from exile, only as its own trigger resolves (CR
    /// 702.35a, 608.2g), never offered with priority.
    Madness,
}

/// A cost a card may be cast for rather than its mana cost (CR 118.9),
/// from the zone it says: Fireblast's "You may sacrifice two Mountains
/// rather than pay this spell's mana cost" from a hand, flashback from a
/// graveyard (CR 702.34a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    pub from: CastFrom,
    /// Its mana, `{0}` when it has none, to which cost changes still apply
    /// (CR 118.9d, 601.2f).
    pub mana: crate::mana::ManaCost,
    pub other: OtherCosts,
    /// Flashback's "If the flashback cost was paid, exile this card
    /// instead of putting it anywhere else any time it would leave the
    /// stack" (CR 702.34a).
    pub exiled: bool,
    /// Flashback's "if the resulting spell is an instant or sorcery
    /// spell" (CR 702.34a).
    pub instant_or_sorcery: bool,
    pub when: CastWhen,
    /// Snuff Out's "If you control a Swamp": the cost may be chosen only
    /// while its caster controls that many permanents the filters match,
    /// as they propose the spell (CR 118.9, 601.2b).
    pub only_if: Option<YouControl>,
    /// Mayhem's "As long as you discarded this card this turn" (CR
    /// 702.187b): only the object a discard put into the graveyard this
    /// turn, not one that left it and came back (CR 400.7).
    pub discarded_this_turn: bool,
    /// Harmonize's "tapping up to one untapped creature you control",
    /// chosen as the cost is (CR 702.180b), which reduces its total cost
    /// by that creature's power (CR 702.180a).
    pub harmonize: bool,
    /// What paying it does to the permanent the spell becomes.
    pub mark: Mark,
}

/// What an alternative cost, once paid, does to the permanent its spell
/// becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Plain,
    /// Evoke's: sacrificed as it enters (CR 702.74a, `evoke`'s trigger).
    Evoked,
    /// Warp's: exiled at the beginning of the next end step, and then
    /// castable by its owner from exile after that turn (CR 702.185a).
    Warped,
}

/// A cost written as Insight reads it, of the kinds a spell's cost can be
/// paid with here: mana, life and sacrificing permanents.
fn spell_cost(cost: &[i::Cost]) -> Result<(crate::mana::ManaCost, OtherCosts), String> {
    let (mana, other) = spell_cost_x(cost)?;
    if other
        .cards
        .as_ref()
        .is_some_and(|c| c.count == CardCount::X)
    {
        // An alternative cost's or buyback's X is announced (CR 107.3a),
        // but the engine announces one only for the mana cost's {X}.
        return Err("a cost of X cards beside the mana cost's".into());
    }
    Ok((mana, other))
}

/// `spell_cost`, its cards maybe X of them: an additional cost's, whose X
/// is the mana cost's, or flashback's, announced for it (CR 107.3a,
/// 601.2b).
fn spell_cost_x(cost: &[i::Cost]) -> Result<(crate::mana::ManaCost, OtherCosts), String> {
    let mut mana = None;
    let mut other = OtherCosts::default();
    for c in cost {
        match c {
            i::Cost::Mana(m) if mana.is_none() => {
                mana = Some(crate::mana::ManaCost::from_symbols(m)?)
            }
            i::Cost::PayLife(i::Amount::N(n)) => other.life += n,
            i::Cost::Sacrifice(o) if other.sacrifice.is_none() => {
                other.sacrifice = Some(permanents_paid(o)?);
            }
            i::Cost::ReturnToHand(o) if other.returned.is_none() => {
                let (n, filter) = permanents_paid(o)?;
                other.returned = Some(Returned::Permanents(n, filter));
            }
            // "Exile a red card with mana value X from your hand".
            i::Cost::Exile(o)
                if other.cards.is_none()
                    && o.filter.posts.last() == Some(&Post::In(i::Zone::Hand(i::Player::You))) =>
            {
                let (_, rest) = o.filter.posts.split_last().expect("a hand");
                let x = Post::With(i::Compare {
                    stat: i::Stat::ManaValue,
                    op: i::Op::Eq,
                    value: i::Amount::X,
                });
                let (rest, x_is_mana_value) = match rest {
                    [r @ .., last] if *last == x => (r, true),
                    r => (r, false),
                };
                if o.quant != Quant::One && x_is_mana_value {
                    return Err("X the mana value of several cards".into());
                }
                let mut paid = cards_paid(PaidWith::ExileFromHand, o, rest)?;
                paid.x_is_mana_value = x_is_mana_value;
                other.cards = Some(paid);
            }
            // Skeletal Scrying's "exile X cards from your graveyard".
            i::Cost::Exile(o)
                if other.cards.is_none()
                    && o.filter.posts == [Post::In(i::Zone::Graveyard(i::Player::You))] =>
            {
                other.cards = Some(cards_paid(PaidWith::ExileFromGraveyard, o, &[])?);
            }
            i::Cost::TapUntapped(o) if other.tapped.is_none() => {
                other.tapped = Some(permanents_tapped(o)?);
            }
            other => return Err(format!("a spell's cost of {}", short(other))),
        }
    }
    // The permanents it taps could be ones it sacrifices or returns, and
    // which is paid first isn't modelled.
    if other.tapped.is_some() && (other.sacrifice.is_some() || other.returned.is_some()) {
        return Err("a spell's cost tapping permanents and moving permanents".into());
    }
    Ok((mana.unwrap_or_default(), other))
}

/// "Tap three untapped white creatures you control": how many permanents
/// a cost taps, and which of the payer's, by what they are; "untapped" is
/// every one's, since only those can be tapped (CR 118.3, 701.26a), and
/// read as the cost is paid (`Game::tappable`).
fn permanents_tapped(o: &Objects) -> Result<(u32, Filter), String> {
    if !matches!(
        o.filter.posts.as_slice(),
        [Post::Controller(i::Player::You)]
    ) {
        return Err("a cost tapping permanents not said to be yours".into());
    }
    let mut filter = o.filter.clone();
    if filter.alts.is_empty() {
        return Err("a cost tapping permanents not said to be untapped".into());
    }
    for alt in &mut filter.alts {
        let before = alt.len();
        alt.retain(|a| *a != i::Adj::State(i::State::Untapped));
        if alt.len() == before {
            return Err("a cost tapping permanents not said to be untapped".into());
        }
    }
    let (n, f) = permanents_paid(&Objects {
        quant: o.quant.clone(),
        filter,
    })?;
    if n == 0 {
        return Err("a cost tapping no permanents".into());
    }
    Ok((n, f))
}

/// "Two Mountains", "two Islands you control": how many permanents a cost
/// moves, and which, of the caster's.
fn permanents_paid(o: &Objects) -> Result<(u32, Filter), String> {
    let n = match &o.quant {
        Quant::One => 1,
        Quant::N(i::Amount::N(n)) => *n,
        q => return Err(format!("a cost of {} permanents", short(q))),
    };
    // Hardened Tactician's "Sacrifice a token", read from the battlefield
    // (`Game::sacrificable`).
    let mut f = battlefield_objects(&Objects {
        quant: Quant::All,
        filter: o.filter.clone(),
    })?;
    // Read against each permanent as if it were the source, so anything
    // relative to the source, or to a player other than its controller,
    // would match the wrong permanents or none.
    if let Some(p) = f.0.iter().find(|p| {
        !p.of_characteristics()
            && !matches!(
                p,
                Pred::Is(_)
                    | Pred::IsNot(_)
                    | Pred::IsAny(_)
                    | Pred::YouControl
                    | Pred::Nontoken
                    | Pred::Token
                    | Pred::ManaValue(..)
                    | Pred::Pt(..)
                    | Pred::Attacking
            )
    }) {
        return Err(format!("a cost of permanents {p:?}"));
    }
    if !f.0.contains(&Pred::YouControl) {
        f.0.push(Pred::YouControl);
    }
    Ok((n, f))
}

/// The filter without its "with a +1/+1 counter on it" and "with no
/// counters on it", and those, which no `Chars` can answer (CR 109.3): only a
/// reader of the battlefield's counters may take them. A kind of counter
/// `counter` can't read refuses.
fn peel_counters(o: &Objects) -> Result<(Objects, Vec<HasCounter>), String> {
    let mut o = o.clone();
    let mut counted = Vec::new();
    let mut refused = None;
    o.filter.posts.retain(|p| {
        let (kind, with) = match p {
            Post::WithCounter(kind) => (kind, true),
            Post::Not(q) => match &**q {
                Post::WithCounter(kind) => (kind, false),
                _ => return true,
            },
            _ => return true,
        };
        let kind = match kind {
            None => None,
            Some(k) => match counter(k) {
                Some(c) => Some(c),
                None => {
                    refused = Some(short(p));
                    return false;
                }
            },
        };
        counted.push(HasCounter { kind, with });
        false
    });
    match refused {
        Some(r) => Err(r),
        None => Ok((o, counted)),
    }
}

/// The filter without its "tapped" and "untapped", and those, of each of
/// its alternatives in order: a permanent's status (CR 110.5), which no
/// `Chars` can answer, so only a reader of the battlefield as it is now
/// may take them (`Pred::Tapped`).
fn peel_tapped(o: &Objects) -> (Objects, Vec<Vec<Pred>>) {
    let mut o = o.clone();
    let peeled = o
        .filter
        .alts
        .iter_mut()
        .map(|alt| {
            let mut preds = Vec::new();
            alt.retain(|a| match a {
                Adj::State(i::State::Tapped) => {
                    preds.push(Pred::Tapped(true));
                    false
                }
                Adj::State(i::State::Untapped) => {
                    preds.push(Pred::Tapped(false));
                    false
                }
                _ => true,
            });
            preds
        })
        .collect();
    (o, peeled)
}

/// `you_control` of the battlefield as it is now, where "tapped" and
/// "untapped" can be read (`peel_tapped`): an intervening "if you control
/// two or more tapped creatures", read as the ability triggers and as it
/// resolves (CR 603.4).
fn you_control_now(o: &Objects) -> Result<YouControl, String> {
    let (o, peeled) = peel_tapped(o);
    let mut control = you_control(&o)?;
    // `you_control` makes one filter of each alternative, in order.
    assert_eq!(control.any_of.len(), peeled.len());
    for (f, preds) in control.any_of.iter_mut().zip(peeled) {
        f.0.extend(preds);
    }
    Ok(control)
}

/// Whether a reference's filter only says again what its binder's said:
/// "those creatures" of "each creature you control", each word of it in
/// every alternative the binder has. One that says more narrows what it
/// names.
fn restates_filter(said: &i::Filter, bound: &i::Filter) -> bool {
    if *said == i::Filter::default() {
        return true;
    }
    match said.alts.as_slice() {
        [words]
            if said.kind.is_none()
                && said.posts.is_empty()
                && said.or.is_none()
                && bound.or.is_none()
                && !bound.alts.is_empty() =>
        {
            bound
                .alts
                .iter()
                .all(|alt| words.iter().all(|w| alt.contains(w)))
        }
        _ => false,
    }
}

/// Blast Zone's "each nonland permanent with mana value equal to …": the
/// battlefield's nonland permanents, which an instruction's `On::Each`
/// reads already. Another kind of object is left for `objects` to refuse.
fn each_permanent(o: &Objects) -> Objects {
    Objects {
        filter: of_permanents(&o.filter).unwrap_or_else(|| o.filter.clone()),
        ..o.clone()
    }
}

/// "Tokens", "a token you control": the filter's words over permanents,
/// without its noun, for a reader of the battlefield to add `Pred::Token`
/// to; `None` if its noun isn't "token".
fn of_tokens(f: &i::Filter) -> Option<i::Filter> {
    (f.kind == Some(i::Noun::Token)).then(|| i::Filter {
        kind: None,
        alts: if f.alts.is_empty() {
            vec![vec![]]
        } else {
            f.alts.clone()
        },
        ..f.clone()
    })
}

/// `objects`, for a filter read only of permanents on the battlefield,
/// through `Seen`: there "a token" is one that is (CR 111.1), which is no
/// characteristic (CR 109.3), so no reader of `Chars` alone may take it.
fn battlefield_objects(o: &Objects) -> Result<Filter, String> {
    let token = of_tokens(&o.filter);
    let mut f = objects(&Objects {
        quant: o.quant.clone(),
        filter: token.clone().unwrap_or_else(|| o.filter.clone()),
    })?;
    if token.is_some() {
        f.0.push(Pred::Token);
    }
    Ok(f)
}

/// A filter said of "permanents" as one with no noun, which `objects`
/// reads over the battlefield already: "nonland permanent" is any
/// nonland one. `None` for another kind of object (a spell, a card).
fn of_permanents(f: &i::Filter) -> Option<i::Filter> {
    match f.kind {
        None => Some(f.clone()),
        Some(i::Noun::Permanent) => Some(i::Filter {
            kind: None,
            alts: if f.alts.is_empty() {
                vec![vec![]]
            } else {
                f.alts.clone()
            },
            ..f.clone()
        }),
        _ => None,
    }
}

/// What an instruction has a player sacrifice: the permanents of theirs
/// a filter matches, read without a source, so only what a permanent is
/// on its own (CR 701.21a: they can sacrifice only their own).
fn sacrificed(o: &Objects) -> Result<Filter, String> {
    // "Permanents": any of them, by whatever else the filter says.
    let filter = of_permanents(&o.filter).ok_or("sacrificing a kind of object")?;
    let f = objects(&Objects {
        quant: Quant::All,
        filter,
    })?;
    if let Some(p) = f.0.iter().find(|p| {
        !p.of_characteristics()
            && !matches!(
                p,
                Pred::Is(_)
                    | Pred::IsNot(_)
                    | Pred::IsAny(_)
                    | Pred::Nontoken
                    | Pred::ManaValue(..)
            )
    }) {
        return Err(format!("sacrificing permanents {p:?}"));
    }
    Ok(f)
}

/// "Flashback {1}{U}, Pay 3 life", "Flashback—Sacrifice a creature": `None`
/// if the keyword isn't flashback with a cost, or the node it can't
/// lower.
pub fn flashback(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("flashback") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("flashback without a cost".into()));
    };
    // CR 107.3a: Flash of Insight's "Exile X blue cards from your
    // graveyard" is an alternative cost's X, announced as it is cast
    // (`Game::x_or_targets`), the same X its text reads (CR 107.3i).
    Some(spell_cost_x(cost).map(|(mana, other)| Alternative {
        from: CastFrom::Graveyard,
        mana,
        other,
        exiled: true,
        instant_or_sorcery: true,
        when: CastWhen::AsItsType,
        mark: Mark::Plain,
        only_if: None,
        discarded_this_turn: false,
        harmonize: false,
    }))
}

/// "Mayhem {2}{R}": "As long as you discarded this card this turn, you may
/// cast it from your graveyard by paying [cost] rather than paying its
/// mana cost" (CR 702.187b), as its type allows, and to the graveyard
/// again as it resolves, since nothing exiles it. `None` if the keyword
/// isn't mayhem; the node it can't lower for mayhem without a cost, which
/// plays the card rather than casting it (CR 702.187c), or a cost a
/// spell's can't be paid with.
pub fn mayhem(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("mayhem") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("mayhem without a cost".into()));
    };
    Some(spell_cost(cost).map(|(mana, other)| Alternative {
        from: CastFrom::Graveyard,
        mana,
        other,
        exiled: false,
        instant_or_sorcery: false,
        when: CastWhen::AsItsType,
        mark: Mark::Plain,
        only_if: None,
        discarded_this_turn: true,
        harmonize: false,
    }))
}

/// "Harmonize {4}{R}": cast from the graveyard for that cost, tapping up
/// to one untapped creature its caster controls, chosen as the cost is,
/// and exiled as it leaves the stack (CR 702.180a). `None` if the
/// keyword isn't harmonize, the node it can't lower if its cost is one a
/// spell's cost can't be paid with.
pub fn harmonize(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("harmonize") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("harmonize without a cost".into()));
    };
    Some(spell_cost(cost).map(|(mana, other)| Alternative {
        from: CastFrom::Graveyard,
        mana,
        other,
        exiled: true,
        instant_or_sorcery: false,
        when: CastWhen::AsItsType,
        mark: Mark::Plain,
        only_if: None,
        discarded_this_turn: false,
        harmonize: true,
    }))
}

/// "Beam me up {3}{U}": flashback's alternative, its cost also "returning
/// a creature you control to its owner's hand" (CR 702.196a). `None` if
/// the keyword isn't beam me up, the node it can't lower if its cost is
/// one a spell's cost can't be paid with. Its cost is mana and life
/// alone: another part beside the return (a sacrifice, a second return)
/// is refused, since each is offered as payable on its own. CR 702.196b's
/// "can't be beamed up" is no rule the engine has: Marooned, which says
/// it, isn't read, and must be refused when it is.
pub fn beam_me_up(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("beam me up") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("beam me up without a cost".into()));
    };
    let creature = Objects {
        quant: Quant::One,
        filter: i::Filter {
            alts: vec![vec![i::Adj::Type("creature".into())]],
            kind: None,
            posts: vec![Post::Controller(i::Player::You)],
            or: None,
        },
    };
    Some(spell_cost(cost).and_then(|(mana, mut other)| {
        let life_only = OtherCosts {
            life: other.life,
            ..OtherCosts::default()
        };
        if other != life_only {
            return Err("beam me up with a cost beside mana and life".into());
        }
        let (n, filter) = permanents_paid(&creature)?;
        other.returned = Some(Returned::Permanents(n, filter));
        Ok(Alternative {
            from: CastFrom::Graveyard,
            mana,
            other,
            exiled: true,
            instant_or_sorcery: true,
            when: CastWhen::AsItsType,
            mark: Mark::Plain,
            only_if: None,
            discarded_this_turn: false,
            harmonize: false,
        })
    }))
}

/// Refuses an amount a comparison reads that reads a life total anywhere
/// in it: a comparison uses one below 0 as it is (CR 107.1b), which
/// `Amount::YourLife` reads as 0.
fn unfloored(k: &i::Amount) -> Result<(), String> {
    if format!("{k:?}").contains("LifeTotal(") {
        return Err("a comparison with a life total".into());
    }
    Ok(())
}

/// "Evoke {2}{U}": "You may cast this card by paying [cost] rather than
/// paying its mana cost" and "When this permanent enters, if its evoke
/// cost was paid, its controller sacrifices it" (CR 702.74a). `None` if
/// the keyword isn't evoke; the node it can't lower if its cost is one a
/// spell's cost can't be paid with.
pub fn evoke(k: &i::Keyword) -> Option<Result<(Alternative, Triggered), String>> {
    if !k.name.eq_ignore_ascii_case("evoke") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("evoke without a cost".into()));
    };
    Some(spell_cost(cost).map(|(mana, other)| {
        (
            Alternative {
                from: CastFrom::Hand,
                mana,
                other,
                exiled: false,
                instant_or_sorcery: false,
                when: CastWhen::AsItsType,
                mark: Mark::Evoked,
                only_if: None,
                discarded_this_turn: false,
                harmonize: false,
            },
            Triggered {
                event: TriggerEvent::Enters(Filter(vec![Pred::Itself])),
                program: Program {
                    targets: Vec::new(),
                    effects: vec![Effect::Sacrifice(On::One(Obj::Itself))],
                },
                condition: Some(Intervening::Evoked),
                during: None,
                modes: None,
            },
        )
    }))
}

/// "Warp {2}{R}": "You may cast this card from your hand by paying [cost]
/// rather than its mana cost", with the timing its type has, and "If this
/// spell's warp cost was paid, exile the permanent this spell becomes at
/// the beginning of the next end step" (CR 702.185a), which `Mark::Warped`
/// carries. `None` if the keyword isn't warp; the node it can't lower if
/// its cost is one a spell's cost can't be paid with.
pub fn warp(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("warp") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("warp without a cost".into()));
    };
    Some(spell_cost(cost).map(|(mana, other)| Alternative {
        from: CastFrom::Hand,
        mana,
        other,
        exiled: false,
        instant_or_sorcery: false,
        when: CastWhen::AsItsType,
        mark: Mark::Warped,
        only_if: None,
        discarded_this_turn: false,
        harmonize: false,
    }))
}

/// "Overload {2}{W}{W}": "You may choose to pay [cost] rather than pay
/// this spell's mana cost" (CR 702.96a). The engine offers it only from a
/// hand, as its type allows, though the rule names no zone: a permission
/// to cast from elsewhere is for its mana cost. `None` if the keyword
/// isn't overload; the node it can't lower
/// if its cost is one a spell's cost can't be paid with. Its other
/// ability, the text it changes, is `overloaded`'s.
pub fn overload(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("overload") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("overload without a cost".into()));
    };
    Some(spell_cost(cost).map(|(mana, other)| Alternative {
        from: CastFrom::Hand,
        mana,
        other,
        exiled: false,
        instant_or_sorcery: false,
        when: CastWhen::AsItsType,
        mark: Mark::Plain,
        only_if: None,
        discarded_this_turn: false,
        harmonize: false,
    }))
}

/// A spell's instructions with "all instances of the word 'target'"
/// replaced "with the word 'each'" (CR 702.96a, 612.1): "target creature"
/// is "each creature", "target player" "each player", "target opponent"
/// "each opponent". The spell then has no targets (CR 702.96b). Any other
/// target ("two target creatures", "any target", "up to one target
/// player") would read as no phrase the rules give a meaning, and any
/// mention of targets left after the change ("the targeted creature",
/// "becomes the target") is refused by name rather than read as before.
pub fn overloaded(
    bind: &[Objects],
    effects: &[i::Effect],
) -> Result<(Vec<Objects>, Vec<i::Effect>), String> {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Each;
    impl Visitor for Each {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if let Quant::Target {
                n: i::Amount::N(1),
                up_to: false,
            } = o.quant
            {
                o.quant = Quant::Each;
            }
            true
        }
        // CR 702.96a: every instance in its text, a quoted ability's too.
        fn ability(&mut self, _: &mut i::Ability) -> bool {
            true
        }
        fn player(&mut self, p: &mut i::Player) {
            match p {
                i::Player::Target => *p = i::Player::Each,
                i::Player::TargetOpponent => *p = i::Player::EachOpponent,
                _ => {}
            }
        }
    }
    let mut bound = bind.to_vec();
    for o in &mut bound {
        o.walk(&mut Each);
    }
    let mut changed = effects.to_vec();
    for e in &mut changed {
        e.walk(&mut Each);
    }
    // Any target the walk left, of a kind "each" can't replace, or an
    // amount, an event or a condition still naming one.
    if format!("{bound:?}{changed:?}").contains("Target") {
        return Err("an overloaded text still naming a target".into());
    }
    Ok((bound, changed))
}

/// "Sneak {3}{G}": "Any time you could cast an instant during your
/// declare blockers step, you may cast this spell by paying [cost] and
/// returning an unblocked creature you control to its owner's hand
/// rather than paying this spell's mana cost" (CR 702.190a). `None` if
/// the keyword isn't sneak; the node it can't lower if its cost is more
/// than mana.
pub fn sneak(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("sneak") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("sneak without a cost".into()));
    };
    let mana = match cost.as_slice() {
        [i::Cost::Mana(m)] => crate::mana::ManaCost::from_symbols(m),
        _ => Err("sneak with a cost other than mana".into()),
    };
    Some(mana.map(|mana| Alternative {
        from: CastFrom::Hand,
        mana,
        other: OtherCosts {
            returned: Some(Returned::UnblockedCreature),
            ..OtherCosts::default()
        },
        exiled: false,
        instant_or_sorcery: false,
        when: CastWhen::YourDeclareBlockers,
        mark: Mark::Plain,
        only_if: None,
        discarded_this_turn: false,
        harmonize: false,
    }))
}

/// "Web-slinging {R}{G}": "You may cast this spell by paying [cost] and
/// returning a tapped creature you control to its owner's hand rather
/// than paying its mana cost" (CR 702.188a), with the timing its type has.
/// `None` if the keyword isn't web-slinging, the node it can't lower if
/// its cost is more than mana.
pub fn web_slinging(k: &i::Keyword) -> Option<Result<Alternative, String>> {
    if !k.name.eq_ignore_ascii_case("web-slinging") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("web-slinging without a cost".into()));
    };
    let mana = match cost.as_slice() {
        [i::Cost::Mana(m)] => crate::mana::ManaCost::from_symbols(m),
        _ => Err("web-slinging with a cost other than mana".into()),
    };
    // Tapped as the cost is paid, read from the battlefield then, and
    // only of the caster's (`Game::sacrificable`), CR 601.2h.
    let creature = Filter(vec![
        Pred::Is(Prop::Type(CardType::Creature)),
        Pred::Tapped(true),
    ]);
    Some(mana.map(|mana| Alternative {
        from: CastFrom::Hand,
        mana,
        other: OtherCosts {
            returned: Some(Returned::Permanents(1, creature)),
            ..OtherCosts::default()
        },
        exiled: false,
        instant_or_sorcery: false,
        when: CastWhen::AsItsType,
        mark: Mark::Plain,
        only_if: None,
        discarded_this_turn: false,
        harmonize: false,
    }))
}

/// Suspend's number of time counters and its cost (CR 702.62a), and the
/// instructions of its two triggered abilities: at its owner's upkeep,
/// "remove a time counter", and when the last is removed, "you may cast
/// it without paying its mana cost".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suspend {
    pub counters: u32,
    pub cost: crate::mana::ManaCost,
    pub upkeep: Program,
    pub last: Program,
}

/// "Suspend 4—{U}": `None` if the keyword isn't suspend, the node it can't
/// lower if its number or cost is more than a number and mana.
pub fn suspend(k: &i::Keyword) -> Option<Result<Suspend, String>> {
    if !k.name.eq_ignore_ascii_case("suspend") {
        return None;
    }
    let Some(i::KeywordParam::NCost { n, cost }) = &k.param else {
        return Some(Err("suspend without a number and a cost".into()));
    };
    let i::Amount::N(counters) = n else {
        return Some(Err(format!("suspend {}", short(n))));
    };
    let cost = match cost.as_slice() {
        [i::Cost::Mana(m)] => crate::mana::ManaCost::from_symbols(m),
        _ => Err("suspend with a cost other than mana".into()),
    };
    Some(cost.map(|cost| Suspend {
        counters: *counters,
        cost,
        upkeep: Program {
            targets: Vec::new(),
            effects: vec![Effect::RemoveTimeCounter],
        },
        last: Program {
            targets: Vec::new(),
            effects: vec![Effect::May(Who::You, vec![Effect::CastSuspended])],
        },
    }))
}

/// "Madness {2}{G}": "If a player would discard this card, that player
/// discards it, but exiles it instead of putting it into their graveyard"
/// and "When this card is exiled this way, its owner may cast it by paying
/// [cost] rather than paying its mana cost. If that player doesn't, they
/// put this card into their graveyard" (CR 702.35a). Its cost follows
/// the rules for alternative costs (CR 702.35b). `None` if the keyword
/// isn't madness; the node it can't lower if its cost is one a spell's
/// cost can't be paid with.
pub fn madness(k: &i::Keyword) -> Option<Result<(Alternative, Triggered), String>> {
    if !k.name.eq_ignore_ascii_case("madness") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("madness without a cost".into()));
    };
    Some(spell_cost(cost).map(|(mana, other)| {
        (
            Alternative {
                from: CastFrom::Madness,
                mana,
                other,
                exiled: false,
                instant_or_sorcery: false,
                when: CastWhen::AsItsType,
                mark: Mark::Plain,
                only_if: None,
                discarded_this_turn: false,
                harmonize: false,
            },
            Triggered {
                event: TriggerEvent::ExiledByMadness,
                program: Program {
                    targets: Vec::new(),
                    effects: vec![
                        Effect::May(Who::You, vec![Effect::CastMadness]),
                        Effect::MadnessToGraveyard,
                    ],
                },
                condition: None,
                during: None,
                modes: None,
            },
        )
    }))
}

/// "Affinity for artifacts": "This spell costs {1} less to cast for each
/// artifact you control" (CR 702.41a), a change to its own cost; each
/// instance applies (CR 702.41b). `None` if the keyword isn't affinity.
/// Only a filter of the permanent's own characteristics, read of the
/// caster's permanents.
pub fn affinity(k: &i::Keyword) -> Option<Result<OwnCostChange, String>> {
    if !k.name.eq_ignore_ascii_case("affinity") {
        return None;
    }
    let Some(i::KeywordParam::Objects(o)) = &k.param else {
        return Some(Err("affinity without what it counts".into()));
    };
    Some((|| {
        let f = objects(&Objects {
            quant: Quant::All,
            filter: o.filter.clone(),
        })?;
        if f.0.is_empty() || f.0.iter().any(|p| !p.of_characteristics()) {
            return Err("affinity for a relative filter".into());
        }
        Ok(OwnCostChange {
            by: OwnCostBy::Each(f),
            when: None,
        })
    })())
}

/// "Gift a card": an opponent its caster may choose as they cast it, who
/// draws a card (CR 702.174a, 702.174e). `None` if the keyword isn't
/// gift; any other gift is refused by name.
pub fn gift(k: &i::Keyword) -> Option<Result<(), String>> {
    if !k.name.eq_ignore_ascii_case("gift") {
        return None;
    }
    Some(match &k.param {
        Some(i::KeywordParam::Gift(i::Gift::Card)) => Ok(()),
        Some(i::KeywordParam::Gift(g)) => Err(format!("gift {g:?}")),
        _ => Err("gift without what it gives".into()),
    })
}

/// The optional additional cost a spell may be cast with (CR 601.2b), one
/// a card: kicker's mana (CR 702.33a), teamwork's tapping (CR 702.194a) or
/// a blight its text lists (CR 118.8b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionalCost {
    /// Its mana, and what else it costs: "Kicker—Sacrifice an artifact or
    /// creature." (CR 702.33a), paid with the spell's other costs (CR
    /// 601.2h). Only a sacrifice is read beside the mana (`kicker`).
    Kicker(crate::mana::ManaCost, OtherCosts),
    /// "Teamwork 4": tapping any number of untapped creatures its caster
    /// controls with total power 4 or more.
    Teamwork(u32),
    /// "As an additional cost to cast this spell, you may blight 1.":
    /// that many -1/-1 counters on a creature its caster controls (CR
    /// 701.68a), which a caster who controls none can't choose to put
    /// (CR 701.68b).
    Blight(u32),
    /// "As an additional cost to cast this spell, you may behold a
    /// Dragon.": a card of the caster's hand revealed or a permanent of
    /// theirs chosen that the filter matches, which moves nothing (CR
    /// 701.4a).
    Behold(Filter),
}

impl OptionalCost {
    pub fn paid(&self) -> Paid {
        match self {
            OptionalCost::Kicker(..) => Paid::Kicker,
            OptionalCost::Teamwork(_) => Paid::Teamwork,
            OptionalCost::Blight(_) => Paid::Additional,
            OptionalCost::Behold(_) => Paid::Beheld,
        }
    }
}

/// Which optional cost an instruction asks was paid: "if this spell was
/// kicked" (CR 702.33d), "if this spell was cast using teamwork" (CR
/// 702.194b), each reading only its own keyword's cost, or "if this
/// spell's additional cost was paid", which reads whichever optional
/// additional cost the spell has (CR 118.8b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paid {
    Kicker,
    Teamwork,
    Additional,
    /// "If a Dragon was beheld" (CR 701.4b): the behold the spell may be
    /// cast paying was paid, of that quality alone (`beheld_qualities`).
    Beheld,
}

impl Paid {
    /// Whether paying `cost` is what this asks: its own keyword's, or for
    /// "this spell's additional cost", any of them, each an optional
    /// additional cost (CR 118.8b, 702.33a, 702.194a).
    pub fn answered_by(self, cost: &OptionalCost) -> bool {
        self == Paid::Additional || cost.paid() == self
    }
}

/// Whether any of a card's abilities asks "if this spell's additional
/// cost was paid".
pub fn reads_additional_cost_paid(abilities: &[i::Ability]) -> bool {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(bool);
    impl Visitor for Finds {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut i::Ability) -> bool {
            true
        }
        fn condition(&mut self, c: &mut i::Condition) {
            self.0 |= matches!(c, i::Condition::AdditionalCostPaid);
        }
    }
    let mut finds = Finds(false);
    for a in abilities {
        a.clone().walk(&mut finds);
    }
    finds.0
}

/// The qualities a card's abilities ask "if a [quality] was beheld" of
/// (CR 701.4b).
pub fn beheld_qualities(abilities: &[i::Ability]) -> Vec<Objects> {
    use vivisurgeons_insight::walk::{Visitor, Walk};
    struct Finds(Vec<Objects>);
    impl Visitor for Finds {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut i::Ability) -> bool {
            true
        }
        fn condition(&mut self, c: &mut i::Condition) {
            if let i::Condition::Beheld(what) = c {
                self.0.push(what.clone());
            }
        }
    }
    let mut finds = Finds(Vec::new());
    for a in abilities {
        a.clone().walk(&mut finds);
    }
    finds.0
}

/// "As an additional cost to cast this spell, you may blight 1." (CR
/// 118.8b, 701.68a). `None` if the static isn't an optional additional
/// cost; the node it can't lower if it is one other than a blight.
pub fn optional_additional_cost(parts: &[i::Static]) -> Option<Result<OptionalCost, String>> {
    let [i::Static::OptionalAdditionalCost(cost)] = parts else {
        return None;
    };
    Some(match cost.as_slice() {
        [i::Cost::Action {
            name,
            n: i::Amount::N(n),
        }] if name == "blight" && *n > 0 => Ok(OptionalCost::Blight(*n)),
        [i::Cost::ActionOn { name, what }] if name == "behold" => {
            beheld(what).map(OptionalCost::Behold)
        }
        [i::Cost::Action { name, .. }
        | i::Cost::ActionMana { name, .. }
        | i::Cost::ActionOn { name, .. }] => Err(format!("an optional additional cost to {name}")),
        _ => Err("an optional additional cost other than a keyword action".into()),
    })
}

/// "Teamwork 4" (CR 702.194a). `None` if the keyword isn't teamwork.
pub fn teamwork(k: &i::Keyword) -> Option<Result<u32, String>> {
    if !k.name.eq_ignore_ascii_case("teamwork") {
        return None;
    }
    Some(match &k.param {
        Some(i::KeywordParam::N(i::Amount::N(n))) => Ok(*n),
        _ => Err("teamwork without a total power".into()),
    })
}

/// What teamwork taps (CR 702.194a): creatures, of those its caster
/// controls.
pub fn teamwork_taps() -> Filter {
    Filter(vec![Pred::Is(Prop::Type(CardType::Creature))])
}

/// "Kicker {4}", "Kicker—Sacrifice an artifact or creature.": the
/// optional additional cost a spell may be cast with (CR 702.33a, 601.2b),
/// as mana and the rest. `None` if the keyword isn't kicker; the node it
/// can't lower if its cost is more than mana and a sacrifice. Life isn't
/// read yet: the game checks a spell's life cost only as it is announced,
/// and mana abilities may cost life after that.
pub fn kicker(k: &i::Keyword) -> Option<Result<(crate::mana::ManaCost, OtherCosts), String>> {
    if !k.name.eq_ignore_ascii_case("kicker") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("kicker without a cost".into()));
    };
    Some(spell_cost(cost).and_then(|(mana, other)| {
        let more = OtherCosts {
            sacrifice: other.sacrifice.clone(),
            ..OtherCosts::default()
        };
        if more != other {
            return Err("kicker with a cost other than mana and a sacrifice".into());
        }
        Ok((mana, other))
    }))
}

/// "Entwine {3}": the additional cost a modal spell may be cast with to
/// choose all its modes (CR 702.42a). `None` if the keyword isn't
/// entwine; the node it can't lower if its cost is more than mana.
pub fn entwine(k: &i::Keyword) -> Option<Result<crate::mana::ManaCost, String>> {
    if !k.name.eq_ignore_ascii_case("entwine") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("entwine without a cost".into()));
    };
    Some(match cost.as_slice() {
        [i::Cost::Mana(m)] => crate::mana::ManaCost::from_symbols(m),
        _ => Err("entwine with a cost other than mana".into()),
    })
}

/// "Buyback {3}", "Buyback—Discard two cards.": the optional additional
/// cost a spell may be cast with, returning it to its owner's hand as it
/// resolves (CR 702.27a), as mana and the rest. `None` if the keyword
/// isn't buyback; the node it can't lower otherwise.
pub fn buyback(k: &i::Keyword) -> Option<Result<(crate::mana::ManaCost, OtherCosts), String>> {
    if !k.name.eq_ignore_ascii_case("buyback") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("buyback without a cost".into()));
    };
    // A discard is read here alone: `spell_cost` serves additional and
    // alternative costs too, whose discards the replay doesn't pay.
    let (discards, rest): (Vec<_>, Vec<_>) = cost
        .iter()
        .cloned()
        .partition(|c| matches!(c, i::Cost::Discard(_)));
    Some(spell_cost(&rest).and_then(|(mana, mut other)| {
        match discards.as_slice() {
            [] => {}
            [i::Cost::Discard(o)] if o.filter.posts.is_empty() && other.cards.is_none() => {
                let paid = match cards_paid(PaidWith::Discard, o, &[])? {
                    CardsPaid {
                        count: CardCount::X,
                        ..
                    } => return Err("a buyback cost of X cards".into()),
                    paid => paid,
                };
                other.cards = Some(paid);
            }
            _ => return Err("a buyback cost of discards the engine can't pay".into()),
        }
        Ok((mana, other))
    }))
}

/// "Plot {2}{G}": the cost of exiling the card from hand as a plotted card
/// (CR 702.170a). `None` if the keyword isn't plot; the node it can't
/// lower if its cost is more than mana.
pub fn plot(k: &i::Keyword) -> Option<Result<crate::mana::ManaCost, String>> {
    if !k.name.eq_ignore_ascii_case("plot") {
        return None;
    }
    let Some(i::KeywordParam::Cost(cost)) = &k.param else {
        return Some(Err("plot without a cost".into()));
    };
    Some(match cost.as_slice() {
        [i::Cost::Mana(m)] => crate::mana::ManaCost::from_symbols(m),
        _ => Err("plot with a cost other than mana".into()),
    })
}

/// When a card's own ability lets its owner cast it from their graveyard,
/// paying its mana cost (CR 601.3, 113.6f).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromGraveyard {
    Always,
    /// Gravecrawler's "as long as you control a Zombie": read with no
    /// source on the battlefield, so only what each permanent is.
    WhileYouControl(YouControl),
}

/// "If you control a Swamp", "as long as you control a Zombie", said of a
/// card in a hand or graveyard: no permanent is its source, so a
/// predicate relative to one can't be read (`Filter::matches_card`), and
/// is refused as `what`.
fn card_you_control(o: &Objects, what: &str) -> Result<YouControl, String> {
    let c = you_control(o)?;
    match c.any_of.iter().flat_map(|f| &f.0).find(|p| {
        !p.of_characteristics()
            && !matches!(
                p,
                Pred::Is(_) | Pred::IsNot(_) | Pred::IsAny(_) | Pred::ManaValue(..)
            )
    }) {
        Some(p) => Err(format!("{what} {p:?}")),
        None => Ok(c),
    }
}

/// "You may cast this card from your graveyard", "… as long as you
/// control a Zombie": `None` if the static isn't that permission.
pub fn from_graveyard(parts: &[i::Static]) -> Option<Result<FromGraveyard, String>> {
    let casts_itself = |then: &[i::Static]| {
        matches!(then, [i::Static::PlayFrom {
            verb: i::CastVerb::Cast,
            what,
            zone: i::Zone::Graveyard(i::Player::You),
        }] if itself(what))
    };
    match parts {
        then if casts_itself(then) => Some(Ok(FromGraveyard::Always)),
        [i::Static::AsLongAs { cond, then, .. }] if casts_itself(then) => Some(match cond {
            i::Condition::YouControl(o) => {
                card_you_control(o, "a graveyard permission's condition")
                    .map(FromGraveyard::WhileYouControl)
            }
            other => Err(format!(
                "a graveyard permission as long as {}",
                short(other)
            )),
        }),
        _ => None,
    }
}

/// A permanent's permission to cast other spells from its controller's
/// graveyard, used once a turn (CR 601.3): Lurrus of the Dream-Den's "Once
/// during each of your turns, you may cast a permanent spell with mana
/// value 2 or less from your graveyard."
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraveyardCasts {
    /// The spells it allows, by their card's characteristics.
    pub spells: CardFilter,
    /// "During each of your turns": only in its controller's turns.
    pub yours: bool,
}

/// "Once during each of your turns, you may cast a permanent spell … from
/// your graveyard": `None` if the static isn't that permission.
pub fn graveyard_casts(parts: &[i::Static]) -> Option<Result<GraveyardCasts, String>> {
    let [i::Static::Once { yours, then }] = parts else {
        return None;
    };
    let [i::Static::PlayFrom { verb, what, zone }] = then.as_slice() else {
        return Some(Err("a once-a-turn permission of several parts".into()));
    };
    Some(match (verb, zone) {
        (i::CastVerb::Cast, i::Zone::Graveyard(i::Player::You))
            if what.quant == Quant::One && what.filter.kind == Some(i::Noun::Spell) =>
        {
            spell_filter(what).map(|spells| GraveyardCasts {
                spells,
                yours: *yours,
            })
        }
        (i::CastVerb::Cast, i::Zone::Graveyard(i::Player::You)) => {
            Err(format!("a once-a-turn cast of {}", short(&what.quant)))
        }
        _ => Err("a once-a-turn permission other than casting from your graveyard".into()),
    })
}

/// A permanent's grant of escape to cards in its controller's graveyard
/// (CR 613.1f, 702.138a): Underworld Breach's "Each nonland card in your
/// graveyard has escape. The escape cost is equal to the card's mana cost
/// plus exile three other cards from your graveyard." Each card it
/// matches may be cast from that graveyard for its own mana cost and
/// `other`, an alternative cost (CR 118.9), not once a turn but each time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantsEscape {
    /// The cards that have escape, by their characteristics.
    pub cards: CardFilter,
    /// What the escape cost adds to the card's mana cost.
    pub other: OtherCosts,
}

/// "Each nonland card in your graveyard has escape. The escape cost is
/// equal to the card's mana cost plus …": `None` if the static isn't a
/// grant of escape.
pub fn grants_escape(
    bind: &[Objects],
    parts: &[i::Static],
) -> Option<Result<GrantsEscape, String>> {
    let [i::Static::Modify {
        what,
        pt: None,
        has,
        per: None,
    }, i::Static::KeywordCost { keyword, cost }] = parts
    else {
        return None;
    };
    let escape = |k: &i::Keyword| k.name.eq_ignore_ascii_case("escape") && k.param.is_none();
    if !matches!(has.as_slice(), [k] if escape(k)) || !keyword.eq_ignore_ascii_case("escape") {
        return None;
    }
    Some(grants_escape_to(bind, what, cost))
}

fn grants_escape_to(
    bind: &[Objects],
    what: &Objects,
    cost: &[i::Cost],
) -> Result<GrantsEscape, String> {
    let [bound] = bind else {
        return Err("escape granted to several kinds of card".into());
    };
    if what.quant != Quant::Introduced(0) || what.filter != i::Filter::default() {
        return Err("escape granted to other than the cards it binds".into());
    }
    if bound.quant != Quant::Each
        || bound.filter.posts != [Post::In(i::Zone::Graveyard(i::Player::You))]
    {
        return Err("escape granted to cards other than those in your graveyard".into());
    }
    let cards = card_filter(&Objects {
        quant: Quant::One,
        filter: i::Filter {
            posts: Vec::new(),
            ..bound.filter.clone()
        },
    })?;
    // "Equal to the card's mana cost plus …": the card's own, paid as the
    // spell's (`Via::Escape`'s cost), so only the rest is lowered here.
    let [i::Cost::ManaCostOf(of), rest @ ..] = cost else {
        return Err("an escape cost other than the card's mana cost plus more".into());
    };
    if of.quant != Quant::Itself {
        return Err("an escape cost of another object's mana cost".into());
    }
    // "Exile three other cards from your graveyard": the card is on the
    // stack as its costs are paid (CR 601.2a, 601.2h), so every card in
    // the graveyard then is another; `other_payable` leaves it out while
    // it is still there.
    let rest: Vec<i::Cost> = rest
        .iter()
        .map(|c| match c {
            i::Cost::Exile(o) if o.filter.alts == [vec![i::Adj::State(i::State::Other)]] => {
                i::Cost::Exile(Objects {
                    filter: i::Filter {
                        alts: Vec::new(),
                        ..o.filter.clone()
                    },
                    ..o.clone()
                })
            }
            c => c.clone(),
        })
        .collect();
    let (mana, other) = spell_cost(&rest)?;
    if mana != crate::mana::ManaCost::default() {
        return Err("an escape cost of more mana than the card's".into());
    }
    Ok(GrantsEscape { cards, other })
}

/// "You may sacrifice two Mountains rather than pay this spell's mana
/// cost", or "If it's not your turn, you may …" before it: `None` if the
/// static isn't one alternative cost.
pub fn alternative_cost(parts: &[i::Static]) -> Option<Result<Alternative, String>> {
    let (cost, when, controls) = match parts {
        [i::Static::AlternativeCost(cost)] => (cost, CastWhen::AsItsType, None),
        [i::Static::If {
            order: _,
            cond: i::Condition::NotYourTurn,
            then,
        }] => match then.as_slice() {
            [i::Static::AlternativeCost(cost)] => (cost, CastWhen::NotYourTurn, None),
            _ => return None,
        },
        [i::Static::If {
            order: _,
            cond: i::Condition::YouControl(o),
            then,
        }] => match then.as_slice() {
            [i::Static::AlternativeCost(cost)] => (cost, CastWhen::AsItsType, Some(o)),
            _ => return None,
        },
        _ => return None,
    };
    let only_if = match controls.map(|o| card_you_control(o, "an alternative cost's condition")) {
        None => None,
        Some(Ok(c)) => Some(c),
        Some(Err(node)) => return Some(Err(node)),
    };
    Some(spell_cost(cost).map(|(mana, other)| Alternative {
        from: CastFrom::Hand,
        mana,
        other,
        exiled: false,
        instant_or_sorcery: false,
        when,
        mark: Mark::Plain,
        only_if,
        discarded_this_turn: false,
        harmonize: false,
    }))
}

/// "As an additional cost to cast this spell, sacrifice a creature": what
/// casting it costs beyond its mana cost or alternative cost (CR 118.8,
/// 601.2f). `None` if the static isn't one. Mana in one is refused, as is
/// a cost of a kind a spell's other costs don't pay here.
pub fn additional_cost(parts: &[i::Static]) -> Option<Result<Additional, String>> {
    let [i::Static::AdditionalCost(cost)] = parts else {
        return None;
    };
    let other = |cost: &[i::Cost]| {
        spell_cost_x(cost).and_then(|(mana, other)| {
            if mana != crate::mana::ManaCost::default() {
                return Err("an additional cost of mana".into());
            }
            Ok(other)
        })
    };
    Some(match cost.as_slice() {
        // Eaten Alive's "sacrifice a creature or pay {3}{B}", either way
        // round.
        [i::Cost::OneOf(ways)] => match ways.as_slice() {
            [i::Cost::Mana(m), way] | [way, i::Cost::Mana(m)]
                if !matches!(way, i::Cost::Mana(_)) =>
            {
                // Kinsbaile Aspirant's "behold a Kithkin or pay {2}": only
                // beside mana, whose choice `Game` asks of the caster.
                let other = match way {
                    i::Cost::ActionOn { name, what } if name == "behold" => {
                        beheld(what).map(|f| OtherCosts {
                            beheld: Some(f),
                            ..OtherCosts::default()
                        })
                    }
                    way => other(std::slice::from_ref(way)),
                };
                other.and_then(|other| {
                    Ok(Additional {
                        other,
                        instead: Some(crate::mana::ManaCost::from_symbols(m)?),
                    })
                })
            }
            _ => Err("an additional cost of one of costs other than one and mana".into()),
        },
        cost => other(cost).map(|other| Additional {
            other,
            instead: None,
        }),
    })
}

/// "Behold a Kithkin": a filter of characteristics alone, which reads a
/// permanent and a card in a hand alike (CR 701.4a), of one object.
pub fn beheld(what: &Objects) -> Result<Filter, String> {
    if what.quant != Quant::One {
        return Err(format!("beholding {}", short(&what.quant)));
    }
    let f = objects(&Objects {
        quant: Quant::All,
        filter: what.filter.clone(),
    })?;
    if f.0.is_empty() || f.0.iter().any(|p| !p.of_characteristics()) {
        return Err("beholding by more than its characteristics".into());
    }
    Ok(f)
}

/// "As an additional cost to cast this spell, sacrifice a creature or pay
/// {3}{B}": what casting it costs beyond its mana cost or alternative cost
/// (CR 118.8, 601.2f), and the mana its caster may choose to pay rather
/// than `other`, as they announce the costs they pay (CR 601.2b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Additional {
    pub other: OtherCosts,
    pub instead: Option<crate::mana::ManaCost>,
}

impl OtherCosts {
    /// These costs and `more` as one total cost (CR 601.2f), or `None`
    /// where both move permanents or cards of one kind, which a total cost
    /// here holds only one of.
    pub fn and(&self, more: &OtherCosts) -> Option<OtherCosts> {
        fn one<T: Clone>(a: &Option<T>, b: &Option<T>) -> Option<Option<T>> {
            match (a, b) {
                (Some(_), Some(_)) => None,
                (a, b) => Some(a.clone().or_else(|| b.clone())),
            }
        }
        let both = OtherCosts {
            life: self.life + more.life,
            sacrifice: one(&self.sacrifice, &more.sacrifice)?,
            returned: one(&self.returned, &more.returned)?,
            cards: one(&self.cards, &more.cards)?,
            tapped: one(&self.tapped, &more.tapped)?,
            beheld: one(&self.beheld, &more.beheld)?,
        };
        // As `spell_cost_x` refuses within one cost.
        if both.tapped.is_some() && (both.sacrifice.is_some() || both.returned.is_some()) {
            return None;
        }
        Some(both)
    }
}

/// Marks the reveal that binds `slot` blind when every other instruction
/// with it only moves the cards or groups them, never reading what they
/// are: Fact or Fiction's "An opponent separates those cards into two
/// piles. Put one pile into your hand and the other into your graveyard."
/// Anything else, or a filter over them, leaves it seeing.
fn mark_blind(effects: &mut [Effect], slot: Slot) {
    let moves_only = effects.iter().all(|e| match e {
        Effect::RevealTop { into, .. } => *into == slot,
        Effect::SeparatePiles { .. } | Effect::ChoosePile { .. } | Effect::Shuffle(_) => true,
        Effect::ToHand { cards, .. }
        | Effect::ToGraveyard { cards, .. }
        | Effect::ToLibrary { cards, .. } => !matches!(cards, Cards::Matching { .. }),
        _ => false,
    });
    if !moves_only {
        return;
    }
    for e in effects {
        if let Effect::RevealTop { into, blind, .. } = e {
            if *into == slot {
                *blind = true;
            }
        }
    }
}

/// "If it isn't your main phase". The positive "if it's your main phase"
/// isn't read: no card the engine meets says it yet.
fn not_your_main_phase(cond: &i::Condition) -> bool {
    matches!(cond, i::Condition::Not(c)
        if matches!(**c, i::Condition::InStep(i::Step::Main(i::Whose::Yours))))
}

/// What an "instead" or an "if" asks of the game as its spell or ability
/// resolves, `None` if it asks something the engine doesn't check.
fn check(cond: &i::Condition) -> Option<Check> {
    match cond {
        i::Condition::ItsYourTurn => Some(Check::YourTurn),
        i::Condition::PlayerHas {
            who: i::Player::You,
            op: i::Op::Le,
            n,
            what: i::Holding::Life,
        } => Some(Check::YourLife(Cmp::AtMost, *n)),
        i::Condition::CastFrom {
            what,
            zone: i::Zone::AGraveyard,
        } if what.quant == Quant::SelfRef && what.filter == i::Filter::default() => {
            Some(Check::CastFromGraveyard)
        }
        i::Condition::AmountIs {
            n: i::Amount::CountOf(o),
            op,
            value: i::Amount::N(v),
        } => match cards_in_graveyards(o) {
            Some(Ok(Amount::CardsInGraveyards {
                whose: Whose::Yours,
                named: None,
                filter,
            })) if filter == CardFilter(vec![Filter::default()]) => {
                count_of(*op, *v).ok().map(Check::CardsInYourGraveyard)
            }
            _ => None,
        },
        _ => None,
    }
}

/// A condition on what happened this turn, if it is one: void's "if a
/// nonland permanent left the battlefield this turn or a spell was warped
/// this turn" (CR 702.185c: cast for its warp cost).
pub(crate) fn this_turn(cond: &i::Condition) -> Option<Result<ThisTurn, String>> {
    // What was on the battlefield was a permanent, so the kind says
    // nothing more; whose it was is `yours`, read from the controller as
    // it last existed, so the filter keeps only its characteristics.
    let last_existed = |what: &Objects, yours: bool| -> Result<Filter, String> {
        let mut filter = what.filter.clone();
        if filter.kind == Some(i::Noun::Permanent) {
            filter.kind = None;
        }
        if yours {
            filter
                .posts
                .retain(|p| *p != i::Post::Controller(i::Player::You));
        }
        // Disappear's bare "a permanent".
        if filter == i::Filter::default() {
            return Ok(Filter(Vec::new()));
        }
        let f = objects(&Objects {
            quant: Quant::All,
            filter,
        })?;
        if f.0.iter().all(|p| {
            p.of_characteristics()
                || matches!(
                    p,
                    Pred::Is(_) | Pred::IsNot(_) | Pred::IsAny(_) | Pred::ManaValue(..)
                )
        }) {
            Ok(f)
        } else {
            Err("a permanent that left, by more than its characteristics".into())
        }
    };
    let left = |e: &i::Event| match e {
        i::Event::Leaves {
            what,
            from: i::Zone::Battlefield,
        } if what.quant == Quant::One && what.filter.kind == Some(i::Noun::Permanent) => Some(
            last_existed(what, false).map(|left| ThisTurn::PermanentLeft {
                left,
                yours: false,
                or_warped: false,
            }),
        ),
        i::Event::LeftUnderControlOf {
            what,
            who: i::Player::You,
        } if what.quant == Quant::One && what.filter.kind == Some(i::Noun::Permanent) => Some(
            last_existed(what, true).map(|left| ThisTurn::PermanentLeft {
                left,
                yours: true,
                or_warped: false,
            }),
        ),
        i::Event::Dies(what) => {
            let at_least = match what.quant {
                Quant::One => 1,
                Quant::AtLeast(i::Amount::N(n)) => n,
                _ => {
                    return Some(Err(format!(
                        "a death this turn counted as {}",
                        short(&what.quant)
                    )))
                }
            };
            let yours = what
                .filter
                .posts
                .contains(&i::Post::Controller(i::Player::You));
            Some(last_existed(what, yours).map(|died| ThisTurn::Died {
                died,
                yours,
                at_least,
            }))
        }
        i::Event::Enters {
            what,
            under,
            state: None,
        } if matches!(what.quant, Quant::One | Quant::Another) => {
            let yours = match under {
                None => false,
                Some(i::Player::You) => true,
                Some(p) => {
                    return Some(Err(format!(
                        "a permanent that entered under the control of {}",
                        short(p)
                    )))
                }
            };
            Some(last_existed(what, false).map(|entered| ThisTurn::Entered {
                entered,
                yours,
                another: what.quant == Quant::Another,
            }))
        }
        i::Event::Casts {
            who: i::Player::You,
            what,
        } => {
            let at_least = match what.quant {
                Quant::One => 1,
                Quant::AtLeast(i::Amount::N(n)) => n,
                _ => {
                    return Some(Err(format!(
                        "spells cast this turn counted as {}",
                        short(&what.quant)
                    )))
                }
            };
            Some(spell_filter(what).and_then(|spells| {
                // The record keeps a spell's characteristics as it became
                // cast, not its X on the stack (CR 202.3e).
                if spells
                    .0
                    .iter()
                    .any(|f| f.0.iter().any(|p| matches!(p, Pred::ManaValue(..))))
                {
                    return Err("a spell of a mana value cast this turn".into());
                }
                Ok(ThisTurn::YouCast { spells, at_least })
            }))
        }
        i::Event::GainsLife(i::Player::You) => Some(Ok(ThisTurn::GainedLife)),
        i::Event::Leaves {
            what,
            from: i::Zone::Graveyard(i::Player::You),
        } if what.quant == Quant::One
            && what.filter
                == (i::Filter {
                    kind: Some(i::Noun::Card),
                    ..Default::default()
                }) =>
        {
            Some(Ok(ThisTurn::CardLeftYourGraveyard))
        }
        i::Event::LosesLife(i::Player::AnOpponent) => Some(Ok(ThisTurn::OpponentLostLife)),
        i::Event::CountersPut { by, counters, on } => Some((|| {
            if *by != Some(i::Actor::Player(i::Player::You)) {
                return Err(match by {
                    Some(a) => format!("counters put this turn by {}", short(a)),
                    None => "counters put this turn by anyone".into(),
                });
            }
            // "A counter" and "one or more counters" both ask whether any
            // were put.
            if !matches!(counters.quant, Quant::One | Quant::AtLeast(i::Amount::N(1))) {
                return Err(format!("{} counters put this turn", short(&counters.quant)));
            }
            let counter = match &counters.filter {
                i::Filter {
                    kind: Some(i::Noun::Counter(kind)),
                    alts,
                    posts,
                    or: None,
                } if alts.is_empty() && posts.is_empty() => match kind {
                    None => None,
                    Some(k) => Some(
                        counter(k)
                            .ok_or_else(|| format!("counters put this turn of {}", short(k)))?,
                    ),
                },
                _ => return Err("counters put this turn of other than a kind of counter".into()),
            };
            let on = match on.quant {
                Quant::SelfRef if on.filter == i::Filter::default() => CountersOn::Itself,
                Quant::One => CountersOn::Matching(last_existed(on, false)?),
                ref q => return Err(format!("counters put this turn on {}", short(q))),
            };
            Ok(ThisTurn::YouPutCounters { counter, on })
        })()),
        _ => None,
    };
    let warped = |e: &i::Event| {
        matches!(e, i::Event::CastUsing { what, keyword }
            if keyword == "warp" && what.quant == Quant::One
                && what.filter == i::Filter { kind: Some(i::Noun::Spell), ..i::Filter::default() })
    };
    match cond {
        i::Condition::DidThisTurn(e) => left(e),
        i::Condition::YouAttackedThisTurn => Some(Ok(ThisTurn::YouAttacked)),
        i::Condition::AmountIs {
            n: i::Amount::CardsDrawnThisTurn(i::Player::You),
            op,
            value: i::Amount::N(v),
        } => Some(match count_of(*op, *v) {
            Ok(Count::AtLeast(at_least)) => Ok(ThisTurn::YouDrew { at_least }),
            Ok(Count::AtMost(_)) => Err("at most so many cards drawn this turn".into()),
            Err(e) => Err(e),
        }),
        i::Condition::Or(cs) => match cs.as_slice() {
            [i::Condition::DidThisTurn(a), i::Condition::DidThisTurn(b)] if warped(b) => left(a)
                .map(|t| {
                    t.and_then(|t| match t {
                        ThisTurn::PermanentLeft { left, yours, .. } => {
                            Ok(ThisTurn::PermanentLeft {
                                left,
                                yours,
                                or_warped: true,
                            })
                        }
                        _ => Err(
                            "a spell warped this turn beside other than a permanent that left"
                                .into(),
                        ),
                    })
                }),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the instructions reveal the card their binder chose.
fn reveals_chosen(effects: &[i::Effect]) -> bool {
    effects.iter().any(|e| match e {
        i::Effect::Reveal { what, .. } => {
            matches!(what.quant, Quant::Bound(0) | Quant::Introduced(0))
        }
        i::Effect::May { then, .. } => reveals_chosen(then),
        _ => false,
    })
}

/// Whether an instruction reveals the cards a binder holds ("reveal it",
/// "reveal those cards"), the log's reveal line naming each.
fn reveals_found(effects: &[i::Effect]) -> bool {
    effects.iter().any(|e| match e {
        i::Effect::Reveal { what, .. } => what.quant == Quant::Bound(0),
        i::Effect::May { then, .. } => reveals_found(then),
        _ => false,
    })
}

/// Whether any instruction, however deep, puts a card onto the battlefield.
fn moves_onto_battlefield(effects: &[i::Effect]) -> bool {
    effects.iter().any(|e| match e {
        i::Effect::Move {
            to: i::Zone::Battlefield,
            ..
        } => true,
        i::Effect::May { then, .. } | i::Effect::With { then, .. } => moves_onto_battlefield(then),
        _ => false,
    })
}

/// Where the instructions after a search put what it found. With `bound`,
/// only a move of the one card the search's binder binds onto the
/// battlefield counts. A graveyard is only an instruction right after it
/// putting what the binder binds there, Goblin Engineer's "put it into
/// your graveyard"; Jarad's Orders' "the other into your graveyard", of
/// one of the cards, is no graveyard.
fn goes(effects: &[i::Effect], bound: bool) -> Goes {
    let enters = if bound {
        enters_battlefield(effects)
    } else {
        moves_onto_battlefield(effects)
    };
    let to_graveyard = effects.iter().any(|e| {
        matches!(e, i::Effect::Move {
            what,
            to: i::Zone::Graveyard(_),
            ..
        } if what.quant == Quant::Bound(0) && what.filter == i::Filter::default())
    });
    if enters {
        Goes::Battlefield
    } else if to_graveyard {
        Goes::Graveyard
    } else {
        Goes::Elsewhere
    }
}

fn enters_battlefield(effects: &[i::Effect]) -> bool {
    effects.iter().any(|e| match e {
        i::Effect::Move {
            what,
            to: i::Zone::Battlefield,
            ..
        } => what.quant == Quant::Bound(0),
        i::Effect::May { then, .. } => enters_battlefield(then),
        _ => false,
    })
}

/// "a Goblin permanent card from your hand": one card of your hand, by its
/// types and colours, a permanent card one of a permanent's types (CR
/// 110.4a).
fn hand_card(o: &Objects) -> Result<CardFilter, String> {
    let kind = o.filter.kind.clone();
    let card = card_filter(&Objects {
        quant: o.quant.clone(),
        filter: i::Filter {
            kind: Some(i::Noun::Card),
            posts: Vec::new(),
            ..o.filter.clone()
        },
    })?;
    match kind {
        Some(i::Noun::Card) => Ok(card),
        Some(i::Noun::PermanentCard) => Ok(CardFilter(
            card.0
                .iter()
                .flat_map(|alt| {
                    PERMANENT_TYPES.iter().map(move |t| {
                        let mut f = alt.clone();
                        f.0.push(Pred::Is(Prop::Type(*t)));
                        f
                    })
                })
                .collect(),
        )),
        other => Err(format!("a card from a hand of kind {other:?}")),
    }
}

/// CR 110.4a.
pub const PERMANENT_TYPES: [CardType; 6] = [
    CardType::Artifact,
    CardType::Battle,
    CardType::Creature,
    CardType::Enchantment,
    CardType::Land,
    CardType::Planeswalker,
];

/// "A card", "a land card": one card of a hand, by its types and colours
/// alone, any card when nothing narrows it.
fn discarded(o: &Objects) -> Result<CardFilter, String> {
    hand_card(o)
}

/// "Any number of creatures with total power 12 or greater": the
/// permanents of the payer's the filter matches, and the least their
/// powers may add up to.
fn sacrifice_power(o: &Objects) -> Result<UnlessCost, String> {
    let total = |p: &i::Post| match p {
        i::Post::Total(i::Compare {
            stat: i::Stat::Power,
            op: i::Op::Ge,
            value: i::Amount::N(n),
        }) => Some(*n),
        _ => None,
    };
    let [post] = o.filter.posts.as_slice() else {
        return Err("a sacrifice unless other than by total power".into());
    };
    let (Quant::AnyNumber, Some(power)) = (&o.quant, total(post)) else {
        return Err("a sacrifice unless other than by total power".into());
    };
    let mut filter = objects(&Objects {
        quant: Quant::All,
        filter: i::Filter {
            posts: Vec::new(),
            ..o.filter.clone()
        },
    })?;
    if filter
        .0
        .iter()
        .any(|p| matches!(p, Pred::Itself | Pred::Other))
    {
        return Err("a cost relative to its source".into());
    }
    if !filter.0.contains(&Pred::YouControl) {
        filter.0.push(Pred::YouControl);
    }
    Ok(UnlessCost::SacrificePower { filter, power })
}

/// "a Mountain or Forest card": one card, by its types and colours alone,
/// any card when nothing narrows it.
fn card_filter(o: &Objects) -> Result<CardFilter, String> {
    if o.quant != Quant::One {
        return Err(format!("searching for {}", short(&o.quant)));
    }
    let f = &o.filter;
    if !matches!(f.kind, Some(i::Noun::Card | i::Noun::PermanentCard)) {
        return Err("searching for other than a card by its characteristics".into());
    }
    // "A basic land card or Planet card": a card either description
    // matches, each read with its own words.
    if let Some(other) = &f.or {
        let mut either = card_filter(&Objects {
            quant: Quant::One,
            filter: i::Filter {
                or: None,
                ..f.clone()
            },
        })?;
        either.0.extend(
            card_filter(&Objects {
                quant: Quant::One,
                filter: (**other).clone(),
            })?
            .0,
        );
        return Ok(either);
    }
    // "A Rebel permanent card": one of a permanent's types (CR 110.4a).
    let mut every = Vec::new();
    if f.kind == Some(i::Noun::PermanentCard) {
        every.push(Pred::IsAny(
            PERMANENT_TYPES.iter().map(|t| Prop::Type(*t)).collect(),
        ));
    }
    // "With mana value 2 or less": a card's own mana value, read where it
    // is (CR 202.3).
    for post in &f.posts {
        match post {
            Post::With(i::Compare {
                stat: i::Stat::ManaValue,
                op,
                value: i::Amount::N(v),
            }) => every.push(Pred::ManaValue(cmp(*op), *v)),
            _ => return Err("searching for other than a card by its characteristics".into()),
        }
    }
    let mut alts = f
        .alts
        .iter()
        .map(|alt| {
            objects(&Objects {
                quant: Quant::All,
                filter: i::Filter {
                    alts: vec![alt.clone()],
                    ..i::Filter::default()
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if !every.is_empty() {
        if alts.is_empty() {
            alts.push(Filter::default());
        }
        for alt in &mut alts {
            alt.0.extend(every.iter().cloned());
        }
    }
    if alts.iter().flat_map(|f| &f.0).any(|p| {
        !p.of_characteristics()
            && !matches!(
                p,
                Pred::Is(_) | Pred::IsNot(_) | Pred::IsAny(_) | Pred::ManaValue(..)
            )
    }) {
        return Err("a card filter relative to its source".into());
    }
    // "A card", nothing more said of it: any card matches the
    // description (CR 701.23a). A filter of no alternatives matches none,
    // so Demonic Tutor's search could find nothing at all.
    if alts.is_empty() {
        return Ok(CardFilter(vec![Filter::default()]));
    }
    Ok(CardFilter(alts))
}

/// "Goblin spells you cast cost {1} less to cast", "Noncreature spells
/// cost {1} more to cast": a static that changes the total cost of the
/// spells the filter matches (CR 601.2f), by their card's
/// characteristics, cast by whom `cast_by` says, relative to the static's
/// controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostChange {
    pub spells: CardFilter,
    pub cast_by: CastBy,
    /// Generic mana: a reduction takes only from the generic component
    /// (CR 118.7a).
    pub generic: u32,
    pub less: bool,
    /// "{1} less for each creature you control with power 4 or greater":
    /// the change once for each permanent the filter matches, read from
    /// the static's permanent (CR 601.2f).
    pub per: Option<Filter>,
    /// "During your turn": only in its controller's turn.
    pub your_turn: bool,
    /// "Spells with flash": only a spell whose card has flash (CR
    /// 702.8a), which its characteristics don't carry.
    pub with_flash: bool,
    /// "… cost {1} less to cast and can't be countered": the same spells
    /// can't be countered either (CR 101.2, 701.6a).
    pub uncounterable: bool,
}

/// Hagra Mauling's "This spell costs {1} less to cast if an opponent
/// controls no basic lands", Volcanic Salvo's "This spell costs {X} less
/// to cast, where X is the total power of creatures you control": a
/// change to its own total cost (CR 601.2f), which functions on the stack
/// (CR 113.6d), while its condition, if any, holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnCostChange {
    /// Generic mana less: a reduction takes only from the generic
    /// component (CR 118.7a).
    pub by: OwnCostBy,
    pub when: Option<OwnCostIf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnCostBy {
    N(u32),
    /// "The total power of creatures you control": of the caster's
    /// permanents the filter matches.
    TotalPower(Filter),
    /// Affinity's "{1} less to cast for each [text] you control": one for
    /// each of the caster's permanents the filter matches (CR 702.41a).
    Each(Filter),
    /// Tolarian Terror's "{1} less to cast for each instant and sorcery
    /// card in your graveyard": `each` for each card in the caster's
    /// graveyard the filter matches by its own characteristics, as the
    /// total cost is determined, the spell itself on the stack by then
    /// (CR 601.2a, 601.2f).
    InYourGraveyard {
        each: u32,
        of: CardFilter,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnCostIf {
    /// "If an opponent controls no basic lands": some opponent of its
    /// caster controls no permanent the filter matches.
    OpponentControlsNone(Filter),
    /// "If you control a Wizard": its caster controls a permanent the
    /// filter matches.
    YouControl(Filter),
    /// Ride's End's "if it targets a tapped permanent": a permanent the
    /// filter matches, as a target of its own would, is among the targets
    /// chosen for it (CR 601.2c, before its total cost, CR 601.2f).
    Targets(Filter),
    /// Dreaded Bat-Cloud's "if a creature died this turn": what happened
    /// this turn holds for its caster, as an intervening "if" reads it.
    ThisTurn(ThisTurn),
}

/// An activated ability's "This ability costs {1} less to activate for
/// each …", as `AbilityCostLess`.
fn ability_cost_less(
    by: &i::Mana,
    less: bool,
    per: Option<&i::Amount>,
    cond: Option<&i::Condition>,
) -> Result<AbilityCostLess, String> {
    if !less {
        return Err("an activated ability's own cost increase".into());
    }
    if let Some(c) = cond {
        return Err(format!(
            "an activated ability's own cost change if {}",
            short(c)
        ));
    }
    if by.0 == ["X"] {
        return Err(format!(
            "an activated ability's own cost change by X of {}",
            per.map_or_else(|| "nothing".into(), |a| short(a))
        ));
    }
    if by.0.is_empty() {
        return Err("an activated ability's own cost change of no mana".into());
    }
    let each =
        by.0.iter()
            .map(|s| s.parse::<u32>().ok())
            .sum::<Option<u32>>()
            .ok_or("an activated ability's own cost change of other than generic mana")?;
    match per {
        Some(i::Amount::CountOf(o)) => {
            if let Some(kind) = counters_on_itself(o) {
                return Ok(AbilityCostLess::CountersOnItself { each, of: kind? });
            }
            let yours = Post::Controller(i::Player::You);
            if o.quant != Quant::Plural || !o.filter.posts.contains(&yours) {
                return Err(
                    "an activated ability's own cost change for each of other than permanents you control"
                        .into(),
                );
            }
            let f = objects(&Objects {
                quant: Quant::All,
                filter: o.filter.clone(),
            })?;
            // Counted of the activator's permanents, so whatever else
            // the filter reads must be what each one is.
            let (mine, rest): (Vec<Pred>, Vec<Pred>) =
                f.0.into_iter().partition(|p| *p == Pred::YouControl);
            if mine.is_empty() || rest.iter().any(|p| !p.of_characteristics()) {
                return Err(
                    "an activated ability's own cost change for each of a relative filter".into(),
                );
            }
            Ok(AbilityCostLess::Each {
                each,
                of: Filter(rest),
            })
        }
        Some(other) => Err(format!(
            "an activated ability's own cost change by {}",
            short(other)
        )),
        None => Err("an activated ability's own cost change of a fixed amount".into()),
    }
}

/// A spell's change to its own cost, as `OwnCostChange`, or `None` for any
/// other static.
pub fn own_cost_change(parts: &[i::Static]) -> Option<Result<OwnCostChange, String>> {
    let (cond, change, x) = match parts {
        [i::Static::If { cond, then, .. }] => match then.as_slice() {
            [change] => (Some(cond), change, None),
            _ => return None,
        },
        [i::Static::Where { inner, x }] => (None, &**inner, Some(x)),
        [change @ i::Static::CostChange { per: Some(_), .. }] => (None, change, None),
        _ => return None,
    };
    let i::Static::CostChange {
        what,
        by,
        less,
        per,
    } = change
    else {
        return None;
    };
    if what.quant != Quant::SelfRef {
        return None;
    }
    Some((|| {
        if !less {
            return Err("a spell's own cost increase".into());
        }
        let generic = || {
            by.0.iter()
                .map(|s| s.parse::<u32>().ok())
                .sum::<Option<u32>>()
                .ok_or("a cost change of coloured mana")
        };
        let by = match (x, per) {
            (None, None) => OwnCostBy::N(generic()?),
            (None, Some(per)) => {
                let yours = Post::In(i::Zone::Graveyard(i::Player::You));
                if per.quant != Quant::Plural || !per.filter.posts.contains(&yours) {
                    return Err(
                        "a spell's own cost change for each of other than cards in your graveyard"
                            .into(),
                    );
                }
                let of = card_filter(&Objects {
                    quant: Quant::One,
                    filter: i::Filter {
                        posts: per
                            .filter
                            .posts
                            .iter()
                            .filter(|p| **p != yours)
                            .cloned()
                            .collect(),
                        ..per.filter.clone()
                    },
                })?;
                OwnCostBy::InYourGraveyard {
                    each: generic()?,
                    of,
                }
            }
            (Some(_), Some(_)) => {
                return Err("a spell's own cost change for each, by an amount".into())
            }
            (
                Some(i::Amount::Total {
                    stat: i::Stat::Power,
                    of,
                }),
                None,
            ) if by.0 == ["X"] => {
                let f = objects(&Objects {
                    quant: Quant::All,
                    filter: of.filter.clone(),
                })?;
                // "You control": the caster's, the rest read from no
                // source.
                let (yours, rest): (Vec<Pred>, Vec<Pred>) =
                    f.0.into_iter().partition(|p| *p == Pred::YouControl);
                if yours.is_empty() || rest.iter().any(|p| !p.of_characteristics()) {
                    return Err(
                        "a spell's own cost change by the power of a relative filter".into(),
                    );
                }
                OwnCostBy::TotalPower(Filter(rest))
            }
            (Some(x), None) => return Err(format!("a spell's own cost change by {}", short(x))),
        };
        let Some(cond) = cond else {
            return Ok(OwnCostChange { by, when: None });
        };
        let when = match cond {
            i::Condition::ControlsNone(i::Player::AnOpponent, o) => {
                let f = objects(&Objects {
                    quant: Quant::All,
                    filter: o.filter.clone(),
                })?;
                // Read per player, so a filter that says whose, or reads a
                // source, would read something else.
                if f.0.iter().any(|p| !p.of_characteristics()) {
                    return Err("a spell's own cost change if an opponent controls none of a relative filter".into());
                }
                OwnCostIf::OpponentControlsNone(f)
            }
            i::Condition::YouControl(o) if o.quant == Quant::One => {
                let f = objects(&Objects {
                    quant: Quant::All,
                    filter: o.filter.clone(),
                })?;
                // Read of the caster's permanents, so a filter that says
                // whose, or reads a source, would read something else.
                if f.0.iter().any(|p| !p.of_characteristics()) {
                    return Err("a spell's own cost change if you control one by more than its types and colours".into());
                }
                OwnCostIf::YouControl(f)
            }
            i::Condition::Targets { what, target }
                if what.quant == Quant::SelfRef && target.quant == Quant::One =>
            {
                // Read as a target slot's filter reads, a tapped status
                // and an attack from the battlefield; one with an X no
                // cost announces is refused there.
                match Scope::new(&[]).permanent_target(target)? {
                    TargetSpec::Permanent(f) => OwnCostIf::Targets(f),
                    _ => {
                        return Err(
                            "a spell's own cost change if it targets other than a permanent".into(),
                        )
                    }
                }
            }
            // "If a creature died this turn", "if you've cast another
            // spell this turn": read as an intervening "if" reads them, of
            // the caster. Its total cost is determined before it becomes
            // cast (CR 601.2f, 601.2i), so every spell cast this turn is
            // another.
            cond if this_turn(&another_cast_as_any(cond)).is_some() => {
                OwnCostIf::ThisTurn(this_turn(&another_cast_as_any(cond)).expect("read above")?)
            }
            other => return Err(format!("a spell's own cost change if {}", short(other))),
        };
        Ok(OwnCostChange {
            by,
            when: Some(when),
        })
    })())
}

/// "You've cast another spell this turn" as "a spell", for a spell whose
/// cost is being determined and so isn't among those cast yet (CR 601.2i).
fn another_cast_as_any(cond: &i::Condition) -> i::Condition {
    match cond {
        i::Condition::DidThisTurn(e) => match &**e {
            i::Event::Casts { who, what } if what.quant == Quant::Another => {
                i::Condition::DidThisTurn(Box::new(i::Event::Casts {
                    who: who.clone(),
                    what: Objects {
                        quant: Quant::One,
                        ..what.clone()
                    },
                }))
            }
            _ => cond.clone(),
        },
        _ => cond.clone(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastBy {
    Anyone,
    You,
    Opponents,
}

/// The phase an effect adds phases after: "this phase", or "this main
/// phase", which the current one must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPhase {
    ThisPhase,
    ThisMainPhase,
}

/// A phase an effect adds (CR 500.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddedPhase {
    Combat,
    /// A main phase, which after the turn's first is a postcombat one (CR
    /// 505.1a).
    Main,
}

/// What a skip effect can make a player skip (CR 614.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skippable {
    Turn,
    UntapStep,
    UpkeepStep,
    DrawStep,
    CombatPhase,
}

/// "Their second spell each turn", "your first spell during each
/// opponent's turn": the spell that is its caster's `n`th this turn of
/// those the trigger's filter matches, in a turn whose active player
/// `turns` names relative to the trigger's controller (`Anyone` for every
/// turn), and no spell in the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NthSpell {
    pub n: u32,
    pub turns: CastBy,
}

/// Who a discard or a cycle trigger waits for, relative to its controller.
fn discarder(who: &i::Player) -> Option<CastBy> {
    match who {
        i::Player::You => Some(CastBy::You),
        i::Player::APlayer | i::Player::Each => Some(CastBy::Anyone),
        i::Player::AnOpponent | i::Player::EachOpponent => Some(CastBy::Opponents),
        _ => None,
    }
}

/// The card a discard or cycle trigger waits for: "another card" is one
/// card as "a card" is, since a card in a hand is never the permanent
/// whose ability it is. "One or more cards" is a batch, one event for
/// all of them, and refused.
fn discarded_one(o: &Objects) -> Result<CardFilter, String> {
    // `hand_card` reads no post.
    if !o.filter.posts.is_empty() {
        return Err("a trigger on discarding a card by more than its kind".into());
    }
    match o.quant {
        Quant::One | Quant::Another => discarded(&Objects {
            quant: Quant::One,
            filter: o.filter.clone(),
        }),
        _ => Err(format!("a trigger on discarding {}", short(&o.quant))),
    }
}

/// Trinisphere's "As long as this artifact is untapped, each spell that
/// would cost less than three mana to cast costs three mana to cast": a
/// floor on every spell's total cost once increases and reductions are
/// applied (CR 601.2f), the mana it adds generic, while its permanent is
/// untapped where it says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostFloor {
    pub n: u32,
    pub while_untapped: bool,
}

/// A static that is one cost floor, lowered, or `None` if it isn't one.
pub fn cost_floor(parts: &[i::Static]) -> Option<Result<CostFloor, String>> {
    let (parts, while_untapped) = match parts {
        [i::Static::AsLongAs {
            cond: i::Condition::Is { what, filter },
            then,
            ..
        }] if matches!(then.as_slice(), [i::Static::CostFloor { .. }]) => {
            let untapped = what.quant == Quant::SelfRef
                && *filter
                    == i::Filter {
                        alts: vec![vec![i::Adj::State(i::State::Untapped)]],
                        ..i::Filter::default()
                    };
            if !untapped {
                return Some(Err("a cost floor while other than untapped".into()));
            }
            (then.as_slice(), true)
        }
        _ => (parts, false),
    };
    let [i::Static::CostFloor { what, n }] = parts else {
        return None;
    };
    Some(
        if what.quant == Quant::Each
            && what.filter
                == (i::Filter {
                    kind: Some(i::Noun::Spell),
                    ..i::Filter::default()
                })
        {
            Ok(CostFloor {
                n: *n,
                while_untapped,
            })
        } else {
            Err("a cost floor on some spells".into())
        },
    )
}

/// A static that is one cost change, lowered, or `None` if it isn't one.
pub fn cost_change(parts: &[i::Static]) -> Option<Result<CostChange, String>> {
    // "During your turn, …": only in its controller's turn.
    let (parts, your_turn) = match parts {
        [i::Static::AsLongAs {
            cond: i::Condition::ItsYourTurn,
            then,
            ..
        }] => (then.as_slice(), true),
        _ => (parts, false),
    };
    // "Spells with flash you cast cost {1} less to cast and can't be
    // countered": the second part over the same spells.
    let (parts, uncounterable) = match parts {
        [change @ i::Static::CostChange { what, .. }, i::Static::Restrict {
            what: same,
            rule: i::Restriction::CantBeCountered,
        }] if same == what => (std::slice::from_ref(change), true),
        _ => (parts, false),
    };
    let [i::Static::CostChange {
        what,
        by,
        less,
        per,
    }] = parts
    else {
        return None;
    };
    Some((|| {
        // "For each creature you control with power 4 or greater": counted
        // among the battlefield's permanents, read from the static's.
        let per = per.as_ref().map(counted).transpose()?;
        if what.filter.kind != Some(i::Noun::Spell) || what.filter.or.is_some() {
            return Err("a cost change of other than spells".into());
        }
        let mut cast_by = CastBy::Anyone;
        let mut with_flash = false;
        let mut posts = Vec::new();
        for post in &what.filter.posts {
            match post {
                Post::Cast(i::Player::You) => cast_by = CastBy::You,
                Post::WithKeyword(k) if k == "flash" => with_flash = true,
                Post::Cast(i::Player::EachOpponent | i::Player::AnOpponent) => {
                    cast_by = CastBy::Opponents
                }
                other => posts.push(other.clone()),
            }
        }
        let spells = spell_filter(&Objects {
            quant: Quant::One,
            filter: i::Filter {
                posts,
                ..what.filter.clone()
            },
        })?;
        let generic =
            by.0.iter()
                .map(|s| s.parse::<u32>().ok())
                .sum::<Option<u32>>()
                .ok_or("a cost change of coloured mana")?;
        Ok(CostChange {
            spells,
            cast_by,
            generic,
            less: *less,
            per,
            your_turn,
            with_flash,
            uncounterable,
        })
    })())
}

/// "Black creatures can't attack you", "Nonblack creatures can't attack
/// you unless their controller pays {2} for each creature they control
/// that's attacking you": a restriction on attacking the static's
/// controller (CR 508.1c), or a cost to (CR 508.1h), for each creature the
/// filter matches, read from the static's permanent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackRule {
    pub attackers: Filter,
    /// `None` for "can't attack you"; the mana each attacker it matches
    /// costs its controller to attack.
    pub tax: Option<crate::mana::ManaCost>,
}

/// Hardened Scales's "If one or more +1/+1 counters would be put on a
/// creature you control, that many plus one +1/+1 counters are put on it
/// instead.": a replacement effect (CR 614.1a) on putting counters of
/// one kind on a permanent its filter matches, read from the static's
/// permanent, whether it is on the battlefield or entering with them (CR
/// 122.6), `more` more put instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoreCounters {
    pub counter: Counter,
    pub on: Filter,
    pub more: u32,
}

/// Exalted Sunborn's "If one or more tokens would be created under your
/// control, twice that many of those tokens are created instead.": a
/// replacement effect (CR 614.1a) on tokens created under the control of
/// its permanent's controller. Each applies once to an event (CR 614.5),
/// so with several, in whatever order their controller chooses (CR
/// 616.1), the count doubles once for each. `None` when `parts` is no
/// replacement of tokens created; a refusal by name when it is one the
/// engine can't run, Quina's "plus a 1/1 green Frog" among them.
pub fn doubles_tokens(bind: &[Objects], parts: &[i::Static]) -> Option<Result<(), String>> {
    let [i::Static::Replacement { event, instead }] = parts else {
        return None;
    };
    let i::Event::Creates { by, what, under } = &**event else {
        return None;
    };
    let refused = |what: &str| Err(format!("tokens created replaced {what}"));
    Some((|| {
        if !matches!(by, i::Actor::Passive | i::Actor::AnEffect) {
            return refused("when one actor creates them");
        }
        if *under != Some(i::Player::You) {
            return refused("under other than your control");
        }
        let [bound] = bind else {
            return refused("of other than the tokens the event binds");
        };
        let tokens = i::Filter {
            kind: Some(i::Noun::Token),
            ..i::Filter::default()
        };
        if bound.quant != Quant::AtLeast(i::Amount::N(1)) || bound.filter != tokens {
            return refused("of some tokens only");
        }
        if what.quant != Quant::Introduced(0) || what.filter != i::Filter::default() {
            return refused("of other than what the ability binds");
        }
        let [i::Effect::CreateThose {
            by: i::Actor::Passive | i::Actor::ThatEffect,
            n: i::Amount::Twice(that_many),
            those,
        }] = instead.as_slice()
        else {
            return refused("by other than twice that many");
        };
        if **that_many != i::Amount::ThatMany
            || those.quant != Quant::Bound(0)
            || those.filter != tokens
        {
            return refused("by other than twice that many of those tokens");
        }
        Ok(())
    })())
}

/// The static `parts` as a `MoreCounters`, under the `Let` binding the
/// permanent they are put on. `None` when it is no replacement of
/// counters being put; a refusal by name when it is one the engine can't
/// run, "twice that many" (Doubling Season) among them.
pub fn more_counters(
    bind: &[Objects],
    parts: &[i::Static],
) -> Option<Result<MoreCounters, String>> {
    let [i::Static::Replacement { event, instead }] = parts else {
        return None;
    };
    let i::Event::CountersPut { by, counters, on } = &**event else {
        return None;
    };
    let refused = |what: &str| Err(format!("counters put replaced {what}"));
    Some((|| {
        if by.is_some() {
            return refused("when one actor puts them");
        }
        let (
            Quant::AtLeast(i::Amount::N(1)),
            i::Filter {
                kind: Some(i::Noun::Counter(Some(kind))),
                alts,
                posts,
                or: None,
            },
        ) = (&counters.quant, &counters.filter)
        else {
            return refused("other than one or more of a kind");
        };
        if !alts.is_empty() || !posts.is_empty() {
            return refused("for counters of more than a kind");
        }
        if on.quant != Quant::Introduced(0) || on.filter != i::Filter::default() {
            return refused("on other than what the ability binds");
        }
        let [bound] = bind else {
            return refused("on other than one permanent");
        };
        if bound.quant != Quant::One {
            return refused(&format!("on {}", short(&bound.quant)));
        }
        let [i::Effect::CountersArePut {
            n: i::Amount::Plus(that_many, more),
            kind: put,
            on: it,
        }] = instead.as_slice()
        else {
            return refused("by other than that many plus some");
        };
        if **that_many != i::Amount::ThatMany
            || put != kind
            || it.quant != Quant::Bound(0)
            || it.filter != i::Filter::default()
        {
            return refused("by other than that many plus some of the kind, on it");
        }
        Ok(MoreCounters {
            counter: put_counter(kind)?,
            on: entering(bound)?,
            more: *more,
        })
    })())
}

/// Twinflame Tyrant's "If a source you control would deal damage to an
/// opponent or a permanent an opponent controls, it deals double that
/// damage instead.", Tomik's "… noncombat damage …, it deals that much
/// damage plus 1 instead.": a replacement effect (CR 614.1a) on the damage
/// a source its permanent's controller controls would deal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamageReplacement {
    /// Gratuitous Violence's "a creature you control": only a creature
    /// source's damage, where "a source you control" is any.
    pub creatures_only: bool,
    /// "to an opponent or a permanent an opponent controls", where "to a
    /// permanent or player" is anyone.
    pub to_opponents: bool,
    /// "noncombat damage": none dealt in combat (CR 510.2).
    pub noncombat: bool,
    pub change: DamageChange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DamageChange {
    /// "double that damage", "triple".
    Times(u32),
    /// "that much damage plus …".
    Plus(DamageAddend),
}

/// What a `DamageChange::Plus` adds, read as the damage is dealt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DamageAddend {
    N(u32),
    /// Hawkeye's "plus X, where X is ~'s power".
    PowerOfItself,
    /// Fated Firepower's "plus an amount of damage equal to the number of
    /// fire counters on this enchantment".
    CountersOnItself(Counter),
}

/// The static `parts` as a `DamageReplacement`, under the `Let` binding
/// the source. `None` when it is no replacement of damage a source deals
/// to a recipient; a refusal by name when it is one the engine can't run.
pub fn damage_replacement(
    bind: &[Objects],
    parts: &[i::Static],
) -> Option<Result<DamageReplacement, String>> {
    let [i::Static::Replacement { event, instead }] = parts else {
        return None;
    };
    let (what, to, noncombat) = match &**event {
        i::Event::DealsDamageTo { what, to } => (what, to, false),
        i::Event::DealsNoncombatDamageTo { what, to } => (what, to, true),
        _ => return None,
    };
    let refused = |what: &str| Err(format!("damage replaced {what}"));
    Some((|| {
        if what.quant != Quant::Introduced(0) || what.filter != i::Filter::default() {
            return refused("from other than the source the ability binds");
        }
        let [bound] = bind else {
            return refused("from other than one source");
        };
        let yours = vec![Post::Controller(i::Player::You)];
        let any_source = i::Filter {
            kind: Some(i::Noun::Source),
            posts: yours.clone(),
            ..i::Filter::default()
        };
        let creature = i::Filter {
            alts: vec![vec![Adj::Type("creature".into())]],
            posts: yours,
            ..i::Filter::default()
        };
        if bound.quant != Quant::One {
            return refused("from other than a source");
        }
        let creatures_only = if bound.filter == any_source {
            false
        } else if bound.filter == creature {
            true
        } else {
            return refused("from other than a source or creature you control");
        };
        let opponents = i::Recipient::Or(vec![
            i::Recipient::Player(i::Player::AnOpponent),
            i::Recipient::Objects(Objects {
                quant: Quant::One,
                filter: i::Filter {
                    kind: Some(i::Noun::Permanent),
                    posts: vec![Post::Controller(i::Player::AnOpponent)],
                    ..i::Filter::default()
                },
            }),
        ]);
        let anyone = i::Recipient::Objects(Objects {
            quant: Quant::One,
            filter: i::Filter {
                kind: Some(i::Noun::Permanent),
                or: Some(Box::new(i::Filter {
                    kind: Some(i::Noun::Player),
                    ..i::Filter::default()
                })),
                ..i::Filter::default()
            },
        });
        let to_opponents = match to.as_slice() {
            [r] if *r == opponents => true,
            [r] if *r == anyone => false,
            _ => return refused("to other than anyone or an opponent and their permanents"),
        };
        // Hawkeye's "plus X, where X is ~'s power".
        let (dealt, x) = match instead.as_slice() {
            [i::Effect::Where { then, x }] => (then.as_slice(), Some(x)),
            other => (other, None),
        };
        let [i::Effect::ThatDamage {
            source,
            n,
            to: None,
        }] = dealt
        else {
            return refused("by other than that source dealing that damage");
        };
        if source.quant != Quant::Bound(0) || source.filter != i::Filter::default() {
            return refused("by another source's");
        }
        let itself = |o: &Objects| o.quant == Quant::SelfRef && o.filter == i::Filter::default();
        let that = |a: &i::Amount| *a == i::Amount::ThatDamage;
        let change = match (n, x) {
            (i::Amount::Twice(a), None) if that(a) => DamageChange::Times(2),
            (i::Amount::Thrice(a), None) if that(a) => DamageChange::Times(3),
            (i::Amount::Plus(a, k), None) if that(a) => DamageChange::Plus(DamageAddend::N(*k)),
            (i::Amount::Sum(a, b), Some(i::Amount::PowerOf(o)))
                if that(a) && **b == i::Amount::X && itself(o) =>
            {
                DamageChange::Plus(DamageAddend::PowerOfItself)
            }
            (i::Amount::Sum(a, b), None) if that(a) => match &**b {
                i::Amount::CountOf(c) => match (&c.quant, &c.filter) {
                    (
                        Quant::Plural,
                        i::Filter {
                            alts,
                            kind: Some(i::Noun::Counter(Some(kind))),
                            posts,
                            or: None,
                        },
                    ) if alts.is_empty()
                        && matches!(posts.as_slice(), [Post::On(o)] if itself(o)) =>
                    {
                        DamageChange::Plus(DamageAddend::CountersOnItself(put_counter(kind)?))
                    }
                    _ => return refused("plus a count of other than counters on itself"),
                },
                _ => return refused("plus an amount the engine can't read"),
            },
            _ => return refused("by other than double, triple or that much plus some"),
        };
        Ok(DamageReplacement {
            creatures_only,
            to_opponents,
            noncombat,
            change,
        })
    })())
}

/// "This creature can't attack or block unless you control seven or
/// more lands", Pacifism's "Enchanted creature can't attack.": what the
/// permanents its filter matches can't do, while the condition, if any,
/// doesn't hold (CR 508.1c, 509.1b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatRule {
    /// Whom it restrains, read from the static's permanent: itself, or
    /// what it is attached to.
    pub on: Filter,
    /// Kirtar's Desire's "as long as there are seven or more cards in
    /// your graveyard": the restriction exists only while it holds (CR
    /// 611.3a).
    pub while_: Option<While>,
    pub attack: bool,
    pub block: bool,
    /// The condition under which it can, `None` for a plain "can't attack",
    /// "can't block" or "can't attack or block".
    pub unless: Option<Unless>,
}

/// The "as long as" conditions a `CombatRule` exists under, each read
/// from its static's permanent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum While {
    /// Threshold's "as long as there are seven or more cards in your
    /// graveyard".
    CardsInYourGraveyard(Count),
}

/// What lets a permanent attack or block that a `CombatRule` otherwise
/// keeps from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unless {
    /// "Unless you control seven or more lands".
    YouControl(YouControl),
    /// Mogg Conscripts's "unless you've cast a creature spell this turn":
    /// its controller cast a spell this turn the filter matches, by the
    /// spell's characteristics as it became cast (CR 601.2i).
    YouCastThisTurn(CardFilter),
}

/// A static restricting attacking or blocking, as `CombatRule`, or `None`
/// for any other static.
pub fn combat_rule(parts: &[i::Static]) -> Option<Result<CombatRule, String>> {
    let (cond, what, rule) = match parts {
        [i::Static::Restrict { what, rule }] => (None, what, rule),
        [i::Static::AsLongAs { cond, then, .. }] => match then.as_slice() {
            [i::Static::Restrict { what, rule }] => (Some(cond), what, rule),
            _ => return None,
        },
        _ => return None,
    };
    let (rule, unless) = match rule {
        i::Restriction::Unless(rule, cond) => (&**rule, Some(cond)),
        rule => (rule, None),
    };
    let (attack, block) = match rule {
        i::Restriction::CantAttack => (true, false),
        i::Restriction::CantBlock => (false, true),
        i::Restriction::CantAttackOrBlock => (true, true),
        _ => return None,
    };
    Some((|| {
        let on = objects(what)?;
        let while_ = match cond {
            None => None,
            Some(c) => Some(match as_long_as(c)? {
                Condition::CardsInYourGraveyard(n) => While::CardsInYourGraveyard(n),
                _ => return Err(format!("a combat restriction as long as {}", short(c))),
            }),
        };
        let unless = match unless {
            None => None,
            Some(i::Condition::YouControl(o)) => Some(Unless::YouControl(you_control(o)?)),
            Some(i::Condition::DidThisTurn(e)) => match &**e {
                i::Event::Casts {
                    who: i::Player::You,
                    what,
                } if what.quant == Quant::One => {
                    let f = spell_filter(what)?;
                    // The record keeps a spell's printed characteristics,
                    // not its X on the stack (CR 202.3e).
                    if f.0
                        .iter()
                        .any(|f| f.0.iter().any(|p| matches!(p, Pred::ManaValue(..))))
                    {
                        return Err(
                            "a combat restriction unless a spell of a mana value was cast".into(),
                        );
                    }
                    Some(Unless::YouCastThisTurn(f))
                }
                _ => {
                    return Err(format!(
                        "a combat restriction unless {}",
                        short(&i::Condition::DidThisTurn(e.clone()))
                    ))
                }
            },
            Some(other) => return Err(format!("a combat restriction unless {}", short(other))),
        };
        Ok(CombatRule {
            on,
            while_,
            attack,
            block,
            unless,
        })
    })())
}

/// A restriction on blocking its own permanent (CR 509.1b): "can't be
/// blocked", "can't be blocked by Humans", "can't be blocked except by
/// creatures with flying".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evasion {
    Unblockable,
    /// No creature the filter matches may block it.
    By(Filter),
    /// Only creatures the filter matches may block it.
    ExceptBy(Filter),
    /// "Can't be blocked by more than one creature".
    AtMostOne,
    /// "Can't be blocked except by three or more creatures": blocked,
    /// by at least that many, as menace is by two (CR 702.111b).
    AtLeast(u32),
}

/// A static restricting how its own permanent may be blocked, as
/// `Evasion`, or `None` for any other static.
pub fn evasion(parts: &[i::Static]) -> Option<Result<Evasion, String>> {
    let [i::Static::Restrict { what, rule }] = parts else {
        return None;
    };
    // On other permanents ("creatures you control can't be blocked") or
    // under a condition, it stays the general refusal of a restriction.
    if !(what.quant == Quant::SelfRef && what.filter == i::Filter::default()) {
        return None;
    }
    // Duskwatch Hunter's "can't be blocked by tokens", read of each
    // blocker on the battlefield (`Game::evades_none`).
    let blockers = |f: &i::Filter| {
        battlefield_objects(&Objects {
            quant: Quant::Plural,
            filter: f.clone(),
        })
    };
    Some(match rule {
        i::Restriction::CantBeBlocked => Ok(Evasion::Unblockable),
        i::Restriction::CantBeBlockedBy(f) => blockers(f).map(Evasion::By),
        i::Restriction::CantBeBlockedExceptBy(f) => blockers(f).map(Evasion::ExceptBy),
        i::Restriction::CantBeBlockedByMoreThanOne => Ok(Evasion::AtMostOne),
        i::Restriction::CantBeBlockedByFewerThan(n) => Ok(Evasion::AtLeast(*n)),
        _ => return None,
    })
}

/// Dreamcaller Siren's "This creature can block only creatures with
/// flying": a restriction on its own permanent's blocking (CR 509.1b),
/// the attackers it may block. On other permanents it stays the general
/// refusal of a restriction.
pub fn blocks_only(parts: &[i::Static]) -> Option<Result<Filter, String>> {
    let [i::Static::Restrict {
        what,
        rule: i::Restriction::CanBlockOnly(f),
    }] = parts
    else {
        return None;
    };
    if !(what.quant == Quant::SelfRef && what.filter == i::Filter::default()) {
        return None;
    }
    Some(objects(&Objects {
        quant: Quant::Plural,
        filter: f.clone(),
    }))
}

/// Whether a static is its own permanent's "attacks each combat if able",
/// a requirement on each declaration of attackers (CR 508.1d). On another
/// permanent it is not, and stays the general refusal of a restriction.
pub fn attacks_each_combat(parts: &[i::Static]) -> bool {
    matches!(parts, [i::Static::Restrict { what, rule: i::Restriction::AttacksEachCombat }]
        if what.quant == Quant::SelfRef && what.filter == i::Filter::default())
}

/// A static keeping its own permanent from untapping in its controller's
/// untap step (CR 502.3): Goblin Sharpshooter's "This creature doesn't
/// untap during your untap step.", or `None` for any other static. Said
/// of other permanents, or of another player's untap step, it is refused.
pub fn doesnt_untap(parts: &[i::Static]) -> Option<Result<(), String>> {
    let [i::Static::Restrict {
        what,
        rule: i::Restriction::DoesntUntap(whose),
    }] = parts
    else {
        return None;
    };
    Some(
        if !(what.quant == Quant::SelfRef && what.filter == i::Filter::default()) {
            Err("an untap restriction on other than its own permanent".into())
        } else if *whose != i::Player::You {
            Err(format!(
                "an untap restriction in {}'s untap step",
                short(whose)
            ))
        } else {
            Ok(())
        },
    )
}

/// Whether a static is its own spell's "This spell can't be countered"
/// (CR 113.6g). Said of other spells it stays the general refusal of a
/// restriction, but where a cost change says it (`cost_change`).
pub fn cant_be_countered(parts: &[i::Static]) -> bool {
    matches!(parts, [i::Static::Restrict { what, rule: i::Restriction::CantBeCountered }]
        if what.quant == Quant::SelfRef && what.filter == i::Filter::default())
}

/// A static that restricts attacking its controller, as `AttackRule`, or
/// `None` for any other static.
pub fn attack_rule(bind: &[Objects], parts: &[i::Static]) -> Option<Result<AttackRule, String>> {
    let [i::Static::Restrict { what, rule }] = parts else {
        return None;
    };
    let you = |r: &i::Restriction| *r == i::Restriction::CantAttackPlayer(i::Player::You);
    let tax = match rule {
        r if you(r) => None,
        i::Restriction::UnlessPays {
            rule,
            who: i::Player::ControllerOf(_),
            cost,
            per,
        } if you(rule) => Some((cost, per)),
        _ => return None,
    };
    Some((|| {
        let attackers = objects(resolve(what, bind)?)?;
        let tax = match tax {
            None => None,
            Some((cost, per)) => {
                let [i::Cost::Mana(m)] = cost.as_slice() else {
                    return Err("an attack cost other than mana".into());
                };
                // "For each creature they control that's attacking you":
                // the cost once for each attacker, which the restriction
                // already applies to one by one, so the total is the
                // attackers' count (CR 508.1h).
                let each_attacker = per.as_ref().is_some_and(|o| {
                    o.filter.alts == [vec![Adj::Type("creature".into())]]
                        && o.filter.kind.is_none()
                        && o.filter.or.is_none()
                        && o.filter.posts
                            == [
                                Post::Controller(i::Player::That),
                                Post::AttackingPlayer(i::Player::You),
                            ]
                });
                if !each_attacker {
                    return Err("an attack cost counted other than by its attackers".into());
                }
                Some(crate::mana::ManaCost::from_symbols(m)?)
            }
        };
        Ok(AttackRule { attackers, tax })
    })())
}

/// Typecycling (CR 702.29e): "[Type]cycling [cost]" means "[Cost],
/// Discard this card: Search your library for a [type] card, reveal it,
/// and put it into your hand. Then shuffle your library." Its cost and
/// its instructions, or `None` for a keyword that isn't typecycling.
pub fn typecycling(k: &i::Keyword) -> Option<Result<(crate::mana::ManaCost, Program), String>> {
    let name = k.name.to_lowercase();
    let kind = name.strip_suffix("cycling")?.trim().to_string();
    if kind.is_empty() {
        return None;
    }
    Some((|| {
        let Some(i::KeywordParam::Cost(cost)) = &k.param else {
            return Err(format!("{kind}cycling with no cost"));
        };
        let [i::Cost::Mana(m)] = cost.as_slice() else {
            return Err(format!("a {kind}cycling cost other than mana"));
        };
        // "Usually a subtype (as in "mountaincycling") but can be any card
        // type, subtype, supertype, or combination thereof (as in "basic
        // landcycling")".
        let adjs = match kind.as_str() {
            "basic land" => vec![Adj::Supertype("basic".into()), Adj::Type("land".into())],
            t if card_type(t).is_some() => vec![Adj::Type(t.into())],
            t if supertype(t).is_some() => vec![Adj::Supertype(t.into())],
            t if !t.contains(' ') => vec![Adj::Subtype(t.into())],
            _ => return Err(format!("{kind}cycling")),
        };
        let filter = card_filter(&Objects {
            quant: Quant::One,
            filter: i::Filter {
                alts: vec![adjs],
                kind: Some(i::Noun::Card),
                ..i::Filter::default()
            },
        })?;
        let found = Slot(0);
        Ok((
            crate::mana::ManaCost::from_symbols(m)?,
            Program {
                targets: Vec::new(),
                effects: vec![
                    Effect::Search {
                        who: Who::You,
                        filter,
                        into: found,
                        goes: Goes::Elsewhere,
                        reveals: true,
                        up_to: None,
                    },
                    Effect::ToHand {
                        cards: Cards::Bound(found),
                        who: Who::You,
                        from: FoundIn::Library,
                    },
                    Effect::Shuffle(Who::You),
                ],
            },
        ))
    })())
}

/// `Bound(k)` with no more said of it than that it is a card: "that card",
/// "it".
fn bound_card(o: &Objects) -> Option<u32> {
    let Quant::Bound(k) = o.quant else {
        return None;
    };
    let plain = o.filter.alts.is_empty()
        && o.filter.posts.is_empty()
        && o.filter.or.is_none()
        && matches!(o.filter.kind, None | Some(i::Noun::Card));
    plain.then_some(k.into())
}

/// "Mana of any type can be spent to cast it", of the card bound to `cards`
/// and for as long as it remains exiled, so as long as the permission
/// before it.
fn spends_as_any_type(e: &i::Effect, cards: Slot, scope: &Scope) -> bool {
    let i::Effect::SpendAsAnyType { uses, dur } = e else {
        return false;
    };
    let [i::SpendUse::Cast(what)] = uses.as_slice() else {
        return false;
    };
    let same = |o: &Objects| bound_card(o).and_then(|k| scope.found(k)) == Some(Ok(cards));
    let lasting = matches!(dur, i::Duration::ForAsLongAs(c)
        if matches!(c.as_ref(), i::Condition::In { what, zone: i::Zone::Exile } if same(what)));
    same(what) && lasting
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CardType, Chars, PlayerId, Supertype};

    /// CR 111.4: a name the effect gives is the token's. CR 111.10: a
    /// predefined token given one (Urza's Hot Dog Stand's Food "named Hot
    /// Dog") is still that token, named so.
    #[test]
    fn a_token_takes_the_name_its_effect_gives() {
        let token = |named: Option<&str>| i::Token {
            tapped: false,
            pt: None,
            colors: vec![i::Color::Colorless],
            types: vec!["artifact".into()],
            keywords: vec![],
            abilities: vec![],
            named: named.map(Into::into),
            attacking: None,
        };
        assert_eq!(
            named_token_text(&token(None), Some("Munitions"))
                .unwrap()
                .name,
            "Munitions"
        );
        let food = i::Token {
            colors: vec![],
            types: vec![],
            named: Some("Food".into()),
            ..token(None)
        };
        let hot_dog = named_token_text(&food, Some("Hot Dog")).unwrap();
        assert_eq!(hot_dog.name, "Hot Dog");
        assert_eq!(
            hot_dog.type_line,
            named_token_text(&food, None).unwrap().type_line
        );
        assert_eq!(
            hot_dog.oracle,
            named_token_text(&food, None).unwrap().oracle
        );
    }

    fn chars(types: &[CardType], supertypes: &[Supertype], subtypes: &[&str]) -> Chars {
        Chars {
            types: types.iter().copied().collect(),
            supertypes: supertypes.iter().copied().collect(),
            subtypes: subtypes
                .iter()
                .map(|s| subtype(s, &types.iter().copied().collect()))
                .collect(),
            colors: Default::default(),
            abilities: Default::default(),
            pt: None,
            mana_value: 0,
            controller: PlayerId(0),
        }
    }

    fn searched(kind: &str) -> CardFilter {
        let k = i::Keyword {
            name: format!("{kind}cycling"),
            param: Some(i::KeywordParam::Cost(vec![i::Cost::Mana(i::Mana(vec![
                "2".into(),
            ]))])),
        };
        let (_, program) = typecycling(&k).unwrap().unwrap();
        match &program.effects[0] {
            Effect::Search { filter, .. } => filter.clone(),
            e => panic!("{e:?}"),
        }
    }

    /// CR 702.29e: the type is "usually a subtype … but can be any card
    /// type, subtype, supertype": artifactcycling finds an artifact, not a
    /// card with the subtype "artifact", and wizardcycling a Wizard.
    #[test]
    fn typecycling_searches_for_a_card_type_supertype_or_subtype() {
        let artifact = chars(&[CardType::Artifact], &[], &[]);
        let wizard = chars(&[CardType::Creature], &[], &["Wizard"]);
        let snow = chars(&[CardType::Land], &[Supertype::Snow], &[]);
        assert!(searched("artifact").matches(&artifact));
        assert!(!searched("artifact").matches(&wizard));
        assert!(searched("wizard").matches(&wizard));
        assert!(searched("snow").matches(&snow));
        assert!(!searched("snow").matches(&artifact));
    }

    /// Lurrus of the Dream-Den's "Once during each of your turns, you may
    /// cast a permanent spell with mana value 2 or less from your
    /// graveyard": a creature of mana value 2, not one of 3, and no
    /// instant (CR 110.4b); in your turns only.
    #[test]
    fn lurrus_permits_permanent_spells_of_mana_value_two_or_less() {
        let permission = |verb, quant| {
            vec![i::Static::Once {
                yours: true,
                then: vec![i::Static::PlayFrom {
                    verb,
                    what: Objects {
                        quant,
                        filter: i::Filter {
                            alts: vec![vec![Adj::Permanent]],
                            kind: Some(i::Noun::Spell),
                            posts: vec![Post::With(i::Compare {
                                stat: i::Stat::ManaValue,
                                op: i::Op::Le,
                                value: i::Amount::N(2),
                            })],
                            or: None,
                        },
                    },
                    zone: i::Zone::Graveyard(i::Player::You),
                }],
            }]
        };
        let g = graveyard_casts(&permission(i::CastVerb::Cast, Quant::One))
            .expect("a permission")
            .expect("lowered");
        assert!(g.yours);
        let with_mv = |types: &[CardType], mv| Chars {
            mana_value: mv,
            ..chars(types, &[], &[])
        };
        assert!(g.spells.matches(&with_mv(&[CardType::Creature], 2)));
        assert!(g.spells.matches(&with_mv(&[CardType::Artifact], 0)));
        assert!(!g.spells.matches(&with_mv(&[CardType::Creature], 3)));
        assert!(!g.spells.matches(&with_mv(&[CardType::Instant], 1)));
        assert!(graveyard_casts(&permission(i::CastVerb::Play, Quant::One))
            .expect("a permission")
            .is_err());
        assert!(graveyard_casts(&permission(i::CastVerb::Cast, Quant::Each))
            .expect("a permission")
            .is_err());
    }
}
