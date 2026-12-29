//! What an object is, what a continuous effect does, and the state the
//! layers are applied to.

use std::collections::BTreeSet;

use imbl::{OrdMap, OrdSet, Vector};

use crate::vector::Keep;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(pub u8);

/// CR 613.7. Each object entering, each resolved effect and each attachment
/// takes the next one, so two are never equal by accident.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(pub u32);

/// A static ability's identity, so an object can have it, lose it or be
/// granted it in layer 6 without comparing what it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StaticId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardType {
    Artifact,
    Battle,
    Creature,
    Enchantment,
    Instant,
    Kindred,
    Land,
    Planeswalker,
    Sorcery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Supertype {
    Basic,
    Legendary,
    Snow,
    World,
}

/// The five land types that carry a mana ability (CR 305.6), which is what
/// setting one does more than other subtypes do (CR 305.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BasicLandType {
    Plains,
    Island,
    Swamp,
    Mountain,
    Forest,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subtype {
    BasicLand(BasicLandType),
    /// Desert, Gate, Urza's and the rest (CR 205.3i).
    OtherLand(String),
    /// Aura, Equipment, Saga: what isn't a land type and matters to a filter.
    Other(String),
    /// A creature type (CR 205.3m).
    Creature(String),
}

impl Subtype {
    pub fn is_land_type(&self) -> bool {
        matches!(self, Subtype::BasicLand(_) | Subtype::OtherLand(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Color {
    White,
    Blue,
    Black,
    Red,
    Green,
}

/// The keyword abilities the layers grant and remove by name (CR 702).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Keyword {
    Deathtouch,
    Defender,
    DoubleStrike,
    FirstStrike,
    Flying,
    Haste,
    /// CR 702.11b: no opponent's spell or ability targets it.
    Hexproof,
    /// CR 702.12b: it isn't destroyed, by an instruction or lethal damage.
    Indestructible,
    Lifelink,
    Menace,
    Reach,
    /// CR 702.28b: it blocks and is blocked only with shadow.
    Shadow,
    /// CR 702.18a: no spell or ability targets it.
    Shroud,
    Trample,
    Vigilance,
    /// "Protection from blue" (CR 702.16a): one instance per quality, so
    /// "from black and from red" is two (CR 702.16g).
    Protection(Quality),
    /// "Mountainwalk" (CR 702.14a): unblockable while the defending
    /// player controls a land of that basic land type (CR 702.14c).
    Landwalk(BasicLandType),
    /// "Ward {2}", "Ward—Pay 2 life" (CR 702.21a): whenever it becomes the
    /// target of a spell or ability an opponent controls, that spell or
    /// ability is countered unless its controller pays the cost.
    Ward(WardCost),
    /// "Umbra armor" (CR 702.89a), on an Aura: if the permanent it
    /// enchants would be destroyed, instead all damage marked on that
    /// permanent is removed and the Aura is destroyed.
    UmbraArmor,
    /// "Toxic 1" (CR 702.164a): combat damage it deals to a player gives
    /// them that many poison counters (CR 702.164c). Only one printed on
    /// the object is read; a toxic an effect grants is refused, since a
    /// second instance of the same N would be lost in a set of abilities
    /// and the total toxic value with it (CR 702.164b).
    Toxic(u32),
}

/// What a ward asks of the player whose spell or ability targeted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WardCost {
    /// "Ward {2}": this much generic mana.
    Mana(u32),
    /// "Ward—Pay 2 life".
    Life(u32),
    /// "Ward—Pay life equal to Raubahn's power": the warded permanent's
    /// power as the ward resolves (CR 702.21b), or as it last existed (CR
    /// 608.2h).
    LifeEqualToPower,
    /// "Ward—Discard a card": any one card of the payer's choice (CR
    /// 701.9b).
    DiscardACard,
}

/// What a protection ability protects from (CR 702.16a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quality {
    Color(Color),
    /// "Protection from multicolored": an object of two or more colours
    /// (CR 105.2b).
    Multicolored,
    /// "Protection from everything" (CR 702.16j).
    Everything,
    /// "Protection from Vampires": an object of that creature type (CR
    /// 702.16a, 205.3m).
    CreatureType(CreatureType),
}

impl Quality {
    /// Whether a source with these characteristics has the quality.
    pub fn of(self, source: &Chars) -> bool {
        match self {
            Quality::Color(c) => source.colors.contains(&c),
            Quality::Multicolored => source.colors.len() >= 2,
            Quality::Everything => true,
            Quality::CreatureType(t) => source
                .subtypes
                .iter()
                .any(|s| matches!(s, Subtype::Creature(n) if n.eq_ignore_ascii_case(t.name()))),
        }
    }
}

/// One of the creature types (CR 205.3m), by its place in Insight's list
/// of them in alphabetical order, so a keyword naming one is a value
/// that copies: "protection from Vampires". Only a type on the list has
/// one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CreatureType(u16);

impl CreatureType {
    fn all() -> &'static [String] {
        static ALL: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        ALL.get_or_init(|| {
            let mut all: Vec<String> = vivisurgeons_insight::vocab::vocab()
                .creature_types
                .iter()
                .cloned()
                .collect();
            all.sort();
            all
        })
    }

    /// The creature type a word names, in any case: none for a word that
    /// isn't one, and none for Time Lord, two words long (CR 205.3m),
    /// which a type line's subtypes, split at each space, never match.
    pub fn named(word: &str) -> Option<CreatureType> {
        let word = word.to_lowercase();
        if word.contains(' ') {
            return None;
        }
        let k = Self::all().binary_search(&word).ok()?;
        u16::try_from(k).ok().map(CreatureType)
    }

    /// Its name, lowercased.
    pub fn name(self) -> &'static str {
        &Self::all()[self.0 as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ability {
    Keyword(Keyword),
    /// The mana ability a basic land type gives a land (CR 305.6). The
    /// layers grant it after layer 4 settles the land's types, so a land
    /// that loses all abilities in layer 6 loses it too.
    Intrinsic(BasicLandType),
    Static(StaticId),
    /// A triggered or activated ability: the layers carry it, so an effect
    /// can remove it, but don't read it. The index is its place among the
    /// object's unread abilities.
    Unread(u16),
    /// Abundant Growth's "Enchanted land has \"{T}: Add one mana of any
    /// color.\"": an ability another object's static grants in layer 6
    /// (CR 613.1f). `n` is its place among the abilities `from`'s rules
    /// text grants (`lower::Lowered::granted`), where it is read, since
    /// the granted text is the source's, not the object's.
    Granted {
        from: ObjectId,
        n: u16,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pt {
    pub power: i32,
    pub toughness: i32,
}

pub const fn pt(power: i32, toughness: i32) -> Pt {
    Pt { power, toughness }
}

/// An object's characteristics (CR 109.3) as far as the layers here touch
/// them. Printed, these are the card; after the layers, what it is now.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chars {
    pub types: BTreeSet<CardType>,
    pub supertypes: BTreeSet<Supertype>,
    pub subtypes: BTreeSet<Subtype>,
    pub colors: BTreeSet<Color>,
    pub abilities: BTreeSet<Ability>,
    /// None for an object with no power and toughness: a card printed
    /// without them, or one that has them only while it is a creature.
    pub pt: Option<Pt>,
    pub mana_value: u32,
    /// Layer 2, which nothing here changes yet.
    pub controller: PlayerId,
}

impl Chars {
    pub fn is(&self, t: CardType) -> bool {
        self.types.contains(&t)
    }

    pub fn has(&self, k: Keyword) -> bool {
        self.abilities.contains(&Ability::Keyword(k))
    }

    /// Whether it has protection from a source with these characteristics
    /// (CR 702.16a).
    pub fn protected_from(&self, source: &Chars) -> bool {
        self.abilities.iter().any(|a| match a {
            Ability::Keyword(Keyword::Protection(q)) => q.of(source),
            _ => false,
        })
    }
}

/// A characteristic a filter can ask about.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Prop {
    Type(CardType),
    Supertype(Supertype),
    Subtype(Subtype),
    Color(Color),
    /// Two or more colours (CR 105.2b).
    Multicolored,
    /// No colour (CR 105.2c).
    Colorless,
}

impl Prop {
    fn of(&self, c: &Chars) -> bool {
        match self {
            Prop::Type(t) => c.types.contains(t),
            Prop::Supertype(t) => c.supertypes.contains(t),
            Prop::Subtype(t) => c.subtypes.contains(t),
            Prop::Color(t) => c.colors.contains(t),
            Prop::Multicolored => c.colors.len() >= 2,
            Prop::Colorless => c.colors.is_empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pred {
    Is(Prop),
    IsNot(Prop),
    /// "Artifact or enchantment": any of these.
    IsAny(Vec<Prop>),
    /// Radiant Strike's "target artifact or tapped creature": any of these
    /// whole filters, each alternative of the noun phrase read as one.
    /// Only `lower::objects` makes one, of characteristics alone, and a
    /// permanent target's (`Scope::permanent_target`), each alternative
    /// what `target_filter` admits and a status besides, read only by
    /// `Game::legal_targets`.
    AnyOf(Vec<Filter>),
    /// "other": not the ability's own object.
    Other,
    /// "this creature": only the ability's own object.
    Itself,
    YouControl,
    /// "your opponents control": a player other than the source's
    /// controller controls it (CR 102.2).
    OpponentsControl,
    /// "defending player controls": the player the source is attacking,
    /// or was this combat, controls it (CR 508.5). Only provoke's target
    /// says it (`lower::keyword_trigger`).
    DefendingControls,
    /// "nontoken": a card or a copy of one, not a token (CR 111.1).
    Nontoken,
    /// "tokens": a token (CR 111.1). Only a static's filter says it, read
    /// against the battlefield, where tokens are.
    Token,
    /// "enchanted creature", "equipped creature": what the source is attached to.
    AttachedTo,
    /// "with mana value 3 or less" (CR 202.3).
    ManaValue(Cmp, u32),
    /// "attacking": an attacking creature (CR 506.4).
    Attacking,
    /// "attacking or blocking": an attacking or a blocking creature (CR
    /// 508.1k, 509.1g).
    AttackingOrBlocking,
    /// "of the chosen type": has the creature type its source's "as this
    /// enters, choose a creature type" chose, the abilities linked (CR
    /// 607.2d, 614.12a); none before it chose.
    OfChosenType,
    /// Not this object: an activated ability's "another", once it is
    /// activated and its source is known (`Filter::other_than`).
    NotObject(ObjectId),
    /// "with power 4 or greater", Gallant Strike's "with toughness 4 or
    /// greater": a creature's power or toughness, as the layers make it
    /// (CR 208.1). Layer 7 changes them, so no static's filter reads one
    /// (`lower` refuses it), which keeps layer 7 free of dependencies.
    Pt(PtStat, Cmp, u32),
    /// "with flying": has the keyword among its abilities as the layers
    /// make them (CR 613.1f), or a card's own (CR 109.3).
    HasKeyword(Keyword),
    /// "without flying": doesn't have it.
    LacksKeyword(Keyword),
    /// "with a +1/+1 counter on it", "with no counters on it". Counters
    /// aren't characteristics (CR 109.3), so no `Chars` carries them and a
    /// card's own filter (`Filter::matches_card`) can't say them: a
    /// permanent target's filter reads them from the battlefield
    /// (`Game::legal_targets`), and every other filter from `Seen`.
    Counter(HasCounter),
    /// "tapped", "untapped": a permanent's status (CR 110.5), not a
    /// characteristic (CR 110.5a), so no `Chars` carries it and only a
    /// reader of the battlefield as it is now may say it: a permanent
    /// target's filter (`lower::Scope::permanent_target`) and an
    /// intervening "if you control" (`lower::intervening`).
    Tapped(bool),
}

impl Pred {
    /// Whether it reads an object's characteristics alone (CR 109.3), so
    /// any reader of them can take it: a type, supertype, subtype or
    /// colour, or any of several, or any of several filters of those.
    pub fn of_characteristics(&self) -> bool {
        match self {
            Pred::Is(_) | Pred::IsNot(_) | Pred::IsAny(_) => true,
            Pred::AnyOf(fs) => fs.iter().all(|f| f.0.iter().all(Pred::of_characteristics)),
            _ => false,
        }
    }
}

/// Whether a permanent has a counter of a kind on it, or any counter for
/// `kind: None` (CR 122.1): "with a +1/+1 counter on it" with `with`,
/// "with no counters on it" without.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HasCounter {
    pub kind: Option<Counter>,
    pub with: bool,
}

impl HasCounter {
    pub fn holds(&self, counters: &OrdMap<Counter, u32>) -> bool {
        let has = match &self.kind {
            Some(k) => counters.get(k).is_some_and(|n| *n > 0),
            None => counters.values().any(|n| *n > 0),
        };
        has == self.with
    }
}

/// A comparison of a number against a fixed one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cmp {
    Eq,
    AtMost,
    AtLeast,
    Below,
    Above,
}

impl Cmp {
    /// The comparison of two signed values: an "if" can compare a negative
    /// power (CR 107.1b).
    pub fn holds_signed(self, n: i64, than: i64) -> bool {
        match self {
            Cmp::Eq => n == than,
            Cmp::AtMost => n <= than,
            Cmp::AtLeast => n >= than,
            Cmp::Below => n < than,
            Cmp::Above => n > than,
        }
    }

    pub fn holds(self, n: u32, than: u32) -> bool {
        self.holds_signed(n.into(), than.into())
    }
}

/// Which of a creature's two numbers a filter compares (CR 208.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PtStat {
    Power,
    Toughness,
}

/// "with power 2 or less": an object with neither number matches no such
/// filter (CR 208.3), and a negative one is compared as it is (CR 107.1b).
fn pt_holds(c: &Chars, stat: PtStat, cmp: Cmp, n: u32) -> bool {
    c.pt.is_some_and(|p| {
        let v = match stat {
            PtStat::Power => p.power,
            PtStat::Toughness => p.toughness,
        };
        cmp.holds_signed(v.into(), n.into())
    })
}

/// What a static ability applies to, re-read whenever it applies: every
/// predicate holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Filter(pub Vec<Pred>);

/// What a filter is matched against: the object as it is at that point in
/// the layers, and the ability's source as it is then.
pub struct Seen<'a> {
    pub id: ObjectId,
    pub chars: &'a Chars,
    pub source: ObjectId,
    pub source_chars: &'a Chars,
    pub source_attached_to: Option<ObjectId>,
    /// The creature type the source chose as it entered, if it did.
    pub source_chosen: Option<&'a Subtype>,
    /// Whether the object is a token. Not a characteristic (CR 109.3), so
    /// no layer changes it.
    pub token: bool,
    /// The counters on it (CR 122.1), or on it as it last existed for a
    /// trigger looking back (CR 603.10a). Not characteristics either (CR 109.3), so no layer changes
    /// them and a filter reading them depends on no effect (CR 613.8a).
    pub counters: &'a OrdMap<Counter, u32>,
    /// Whether it is an attacking creature (CR 506.4).
    pub attacking: bool,
    /// Whether it is a blocking creature (CR 509.1g).
    pub blocking: bool,
    /// The player the source is attacking, or was this combat (CR 508.5).
    pub source_defending: Option<PlayerId>,
    /// Whether it is tapped, of a permanent on the battlefield now; `None`
    /// of one seen as it last existed or in the layers, which read no
    /// status, and of a card elsewhere, which has none (CR 110.5d).
    pub tapped: Option<bool>,
}

impl Filter {
    /// The filter with "another" read against `source`, the permanent
    /// whose ability it is, for a reader that sees each permanent as its
    /// own source (`Game::sacrificable`).
    pub fn other_than(&self, source: ObjectId) -> Filter {
        Filter(
            self.0
                .iter()
                .map(|p| match p {
                    Pred::Other => Pred::NotObject(source),
                    p => p.clone(),
                })
                .collect(),
        )
    }

    /// An object by the characteristics `c` gives, read from no source: a
    /// card outside the battlefield by its own, or a permanent after the
    /// layers (`Game::legal_targets`). Any predicate relative to a source
    /// or to combat fails. `Power` reads `c.pt` as given, so a card outside
    /// the battlefield with a printed `*` reads 0 there, where CR 604.3
    /// says its characteristic-defining ability still counts: a lowering
    /// that would match a power off the battlefield refuses it first
    /// (`card_preds`, `card_filter`).
    pub fn matches_card(&self, c: &Chars) -> bool {
        self.0.iter().all(|p| match p {
            Pred::Is(prop) => prop.of(c),
            Pred::IsNot(prop) => !prop.of(c),
            Pred::IsAny(props) => props.iter().any(|p| p.of(c)),
            Pred::AnyOf(fs) => fs.iter().any(|f| f.matches_card(c)),
            Pred::ManaValue(cmp, n) => cmp.holds(c.mana_value, *n),
            Pred::Pt(stat, cmp, n) => pt_holds(c, *stat, *cmp, *n),
            Pred::HasKeyword(k) => c.has(*k),
            Pred::LacksKeyword(k) => !c.has(*k),
            Pred::Token => {
                unreachable!("\"tokens\" is read only of the battlefield, through `Seen` (`lower::battlefield_objects`, `static_objects`)")
            }
            Pred::Counter(_) => {
                unreachable!("a filter read off characteristics never says counters (`lower::objects`, `card_you_control`)")
            }
            Pred::Tapped(_) => {
                unreachable!("a filter read off characteristics never says tapped (`lower::peel_tapped`)")
            }
            _ => false,
        })
    }

    pub fn matches(&self, s: &Seen) -> bool {
        self.0.iter().all(|p| match p {
            Pred::Is(prop) => prop.of(s.chars),
            Pred::IsNot(prop) => !prop.of(s.chars),
            Pred::IsAny(props) => props.iter().any(|p| p.of(s.chars)),
            Pred::AnyOf(fs) => fs.iter().any(|f| f.matches(s)),
            Pred::Other => s.id != s.source,
            Pred::Itself => s.id == s.source,
            Pred::NotObject(o) => s.id != *o,
            Pred::YouControl => s.chars.controller == s.source_chars.controller,
            Pred::OpponentsControl => s.chars.controller != s.source_chars.controller,
            Pred::DefendingControls => s.source_defending == Some(s.chars.controller),
            Pred::AttachedTo => s.source_attached_to == Some(s.id),
            Pred::OfChosenType => s
                .source_chosen
                .is_some_and(|t| s.chars.subtypes.contains(t)),
            Pred::Nontoken => !s.token,
            Pred::Token => s.token,
            Pred::ManaValue(cmp, n) => cmp.holds(s.chars.mana_value, *n),
            Pred::Attacking => s.attacking,
            Pred::AttackingOrBlocking => s.attacking || s.blocking,
            Pred::Pt(stat, cmp, n) => pt_holds(s.chars, *stat, *cmp, *n),
            Pred::HasKeyword(k) => s.chars.has(*k),
            Pred::LacksKeyword(k) => !s.chars.has(*k),
            Pred::Counter(c) => c.holds(s.counters),
            Pred::Tapped(t) => s.tapped.expect(
                "a filter saying tapped is read only of the battlefield now (`lower::peel_tapped`)",
            ) == *t,
        })
    }
}

/// CR 613.1, 613.4. Layer 1 is each object's copiable values
/// (`Object::printed`), where every other layer starts; layer 3 isn't
/// modelled yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    Control,
    Type,
    Color,
    Ability,
    /// Layer 7a: characteristic-defining abilities (CR 613.4a).
    DefinePt,
    SetPt,
    ModifyPt,
    SwitchPt,
}

impl Layer {
    /// Whether applying an effect in this layer can change what a filter
    /// reads or which abilities an object has, so whether one effect here
    /// can depend on another (CR 613.8a). Layer 7 only moves power and
    /// toughness, and no `Pred` reads them: one that does makes this true
    /// for layer 7 too.
    pub fn has_dependencies(self) -> bool {
        matches!(
            self,
            Layer::Control | Layer::Type | Layer::Color | Layer::Ability
        )
    }

    pub const ALL: [Layer; 8] = [
        Layer::Control,
        Layer::Type,
        Layer::Color,
        Layer::Ability,
        Layer::DefinePt,
        Layer::SetPt,
        Layer::ModifyPt,
        Layer::SwitchPt,
    ];
}

/// What one part of a continuous effect does. The variant is the layer, so
/// a part can't be filed in the wrong one (ADR-0037).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// Layer 2: "target opponent gains control of it" (CR 613.1b).
    SetController(PlayerId),
    /// Layer 2: "You control enchanted land" (Annex, Control Magic's
    /// "enchanted creature"): the static's "you", the current controller
    /// of the object it's on (CR 109.5, 613.1b).
    SourceControllerControls,
    /// Layer 4: "is a creature in addition to its other types".
    AddTypes(BTreeSet<CardType>),
    /// Layer 4: "is a Swamp in addition to its other land types".
    AddSubtypes(BTreeSet<Subtype>),
    /// Layer 4: "becomes a 4/4 Ape creature": these card types replace its
    /// others, but an instant's or sorcery's, and these subtypes replace
    /// those of their set; a subtype of a card type it no longer has goes
    /// with it (CR 205.1a). Its supertypes stay (CR 205.4b). The engine
    /// refuses it on an object with a subtype of no set it knows
    /// (`Subtype::Other`).
    SetTypes {
        types: BTreeSet<CardType>,
        subtypes: BTreeSet<Subtype>,
    },
    /// Layer 4: "are Mountains". The land loses its other land types and
    /// the abilities its rules text gives it (CR 305.7).
    SetBasicLandType(BasicLandType),
    /// Layer 5.
    SetColors(BTreeSet<Color>),
    /// Layer 6.
    Grant(Ability),
    /// Layer 6: "has \"{T}: Add one mana of any color.\"", the `n`th
    /// ability its source's rules text grants: `Ability::Granted` from
    /// that source.
    GrantQuoted(u16),
    Lose(Ability),
    LoseAll,
    /// Layer 7a: "~'s power is equal to the number of creatures you
    /// control", a characteristic-defining ability's power, toughness or
    /// both (CR 604.3, 613.4a), counted as the layers reach it.
    DefinePt {
        power: Option<Defined>,
        toughness: Option<Defined>,
    },
    /// Layer 7b: "has base power and toughness 1/1", or each equal to its
    /// mana value.
    SetBasePt(PtValue),
    /// Layer 7c.
    ModifyPt(Pt),
    /// Layer 7c: "gets +1/+1 for each creature card in your graveyard",
    /// `each` once for every thing the count finds, counted as the layers
    /// reach it (CR 613.4c).
    ModifyPtPer {
        each: Pt,
        count: DefinedCount,
    },
    /// Layer 7d.
    SwitchPt,
}

/// What a characteristic-defining ability sets power or toughness to: a
/// number counted, plus a fixed one ("that number plus 1").
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Defined {
    pub count: DefinedCount,
    pub plus: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DefinedCount {
    /// "The number of creatures you control": the permanents the filter
    /// matches, read from the ability's object, as layers 1–6 made them.
    Permanents(Filter),
    /// "For each Aura attached to it", "it" being the ability's own
    /// object: the permanents attached to that object the filter matches
    /// (CR 303.4b, 301.5a).
    AttachedToSource(Filter),
    /// "The number of land cards in all graveyards": by the cards' own
    /// characteristics (`State::graveyard_cards`).
    GraveyardCards(Filter),
    /// "Each creature card in your graveyard": those of the graveyard of
    /// the ability's controller.
    YourGraveyardCards(Filter),
    /// "The number of card types among cards in all graveyards" (CR
    /// 205.2a).
    GraveyardCardTypes,
    /// "The number of cards in your hand": the hand of the ability's
    /// controller, however many of its cards are hidden, the number being
    /// public (CR 402.3).
    YourHand,
    /// Chainsaw's "the number of rev counters on this Equipment": the
    /// counters of the kind on the ability's own object (CR 122.1).
    CountersOnSource(Counter),
}

impl DefinedCount {
    pub fn reads_graveyards(&self) -> bool {
        !matches!(
            self,
            DefinedCount::Permanents(_)
                | DefinedCount::AttachedToSource(_)
                | DefinedCount::YourHand
                | DefinedCount::CountersOnSource(_)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PtValue {
    Fixed(Pt),
    ManaValue,
}

impl Op {
    /// Whether the layers count cards in graveyards for it, which a card
    /// the engine can't see there would leave unknown.
    pub fn reads_graveyards(&self) -> bool {
        match self {
            Op::DefinePt { power, toughness } => [power, toughness]
                .into_iter()
                .flatten()
                .any(|d| d.count.reads_graveyards()),
            Op::ModifyPtPer { count, .. } => count.reads_graveyards(),
            // zero: no other op counts anything.
            _ => false,
        }
    }

    pub fn layer(&self) -> Layer {
        match self {
            Op::SetController(_) | Op::SourceControllerControls => Layer::Control,
            Op::AddTypes(_)
            | Op::AddSubtypes(_)
            | Op::SetTypes { .. }
            | Op::SetBasicLandType(_) => Layer::Type,
            Op::SetColors(_) => Layer::Color,
            Op::Grant(_) | Op::GrantQuoted(_) | Op::Lose(_) | Op::LoseAll => Layer::Ability,
            Op::DefinePt { .. } => Layer::DefinePt,
            Op::SetBasePt(_) => Layer::SetPt,
            Op::ModifyPt(_) | Op::ModifyPtPer { .. } => Layer::ModifyPt,
            Op::SwitchPt => Layer::SwitchPt,
        }
    }

    /// `printed` is the object as printed, for what its rules text gives
    /// it; `source` is the static ability's object and its controller as
    /// the layers have it so far, if a static's effect.
    pub fn apply(&self, c: &mut Chars, printed: &Chars, source: Option<(ObjectId, PlayerId)>) {
        match self {
            Op::SetController(p) => c.controller = *p,
            Op::SourceControllerControls => {
                c.controller = source.expect("only a static's lowering says it").1
            }
            Op::AddTypes(t) => c.types.extend(t.iter().copied()),
            Op::AddSubtypes(t) => c.subtypes.extend(t.iter().cloned()),
            Op::SetTypes { types, subtypes } => {
                c.types
                    .retain(|t| matches!(t, CardType::Instant | CardType::Sorcery));
                c.types.extend(types.iter().copied());
                let creature = |s: &Subtype| matches!(s, Subtype::Creature(_));
                let sets_creature = subtypes.iter().any(creature);
                let sets_land = subtypes.iter().any(Subtype::is_land_type);
                let (is_creature, is_land) = (
                    c.types.contains(&CardType::Creature),
                    c.types.contains(&CardType::Land),
                );
                c.subtypes.retain(|s| {
                    if creature(s) {
                        is_creature && !sets_creature
                    } else if s.is_land_type() {
                        is_land && !sets_land
                    } else {
                        true
                    }
                });
                c.subtypes.extend(subtypes.iter().cloned());
            }
            Op::SetBasicLandType(t) => {
                c.subtypes.retain(|s| !s.is_land_type());
                c.subtypes.insert(Subtype::BasicLand(*t));
                c.abilities.retain(|a| !printed.abilities.contains(a));
            }
            Op::SetColors(colors) => c.colors = colors.clone(),
            Op::Grant(a) => {
                c.abilities.insert(*a);
            }
            Op::Lose(a) => {
                c.abilities.remove(a);
            }
            Op::LoseAll => c.abilities.clear(),
            Op::DefinePt { .. } | Op::ModifyPtPer { .. } => {
                unreachable!("the layers count it (`Run::define`)")
            }
            // Only a static's lowering says it (`lower::static_part`).
            Op::GrantQuoted(n) => {
                let (from, _) = source.expect("only a static grants quoted text");
                c.abilities.insert(Ability::Granted { from, n: *n });
            }
            Op::SetBasePt(v) => {
                c.pt = Some(match v {
                    PtValue::Fixed(p) => *p,
                    PtValue::ManaValue => pt(c.mana_value as i32, c.mana_value as i32),
                })
            }
            Op::ModifyPt(m) => {
                if let Some(p) = c.pt.as_mut() {
                    p.power += m.power;
                    p.toughness += m.toughness;
                }
            }
            Op::SwitchPt => {
                if let Some(p) = c.pt.as_mut() {
                    *p = pt(p.toughness, p.power);
                }
            }
        }
    }
}

/// A static ability that generates a continuous effect (CR 604.2, 611.3):
/// what it applies to is re-read, and its parts are the effect's parts in
/// each layer (CR 613.6).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StaticAbility {
    pub filter: Filter,
    pub ops: Vec<Op>,
    /// "As long as you control a Mountain": the effect exists only while
    /// it holds, read as the layers apply (CR 611.3a, 613).
    pub condition: Option<Condition>,
}

/// What an "as long as" says, relative to the ability's source.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    YouControl(YouControl),
    /// "As long as an opponent controls a planeswalker": a permanent one
    /// of them controls matches, each player not on its controller's team
    /// an opponent (CR 102.2–102.3). Only "a": a count would be each
    /// opponent's alone, not theirs together.
    OpponentControlsOne(Vec<Filter>),
    /// "As long as it's your turn": its controller is the active player.
    YourTurn,
    /// Threshold's "as long as there are seven or more cards in your
    /// graveyard": how many cards its controller's graveyard holds.
    CardsInYourGraveyard(Count),
    /// Thieves' Guild Enforcer's "As long as an opponent has eight or more
    /// cards in their graveyard": the graveyard of some player other than
    /// its controller holds at least this many. A player who left the game
    /// has no cards there (CR 800.4a), so holds none.
    OpponentCardsInGraveyard(u32),
    /// "As long as this creature has three or more +1/+1 counters on it":
    /// how many of that kind its source has.
    CountersOnItself(Counter, Count),
    /// "As long as there are three or more cards exiled with this
    /// creature": how many cards in exile its own abilities put there,
    /// linked to it as the object it is now (CR 607.2a, 400.7).
    ExiledWithItself(Count),
    /// "As long as this Aura entered this turn": its source entered the
    /// battlefield this turn, as the object it is now (CR 400.7).
    EnteredThisTurn,
    /// Infusion's "as long as you gained life this turn": its controller
    /// has (CR 119.3).
    GainedLifeThisTurn,
    /// Leyline of Hope's "As long as you have at least 7 life more than
    /// your starting life total": its controller's life less the life they
    /// began the game with (CR 103.4, 119.1) is at least this.
    LifeAboveStart(u32),
    /// Max speed's "As long as your speed is 4" (CR 702.178a): its
    /// controller has max speed (CR 702.179e).
    MaxSpeed,
    /// Serra Ascendant's "As long as you have 30 or more life": its
    /// controller's (CR 109.5) life total against the number.
    Life(Count),
    /// Brightspear Zealot's "as long as you've cast two or more spells
    /// this turn": what happened this turn, asked by its source's
    /// controller. The game reads it (`State::this_turn`), since the
    /// record of the turn isn't the battlefield's.
    ThisTurn(crate::lower::ThisTurn),
}

/// "You control a Mountain or a Plains", "you control two or fewer other
/// lands": how many of the permanents you control match any of the
/// filters, read from the ability's source.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct YouControl {
    pub any_of: Vec<Filter>,
    pub count: Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Count {
    AtLeast(u32),
    AtMost(u32),
}

impl Count {
    pub fn holds(self, n: u32) -> bool {
        match self {
            Count::AtLeast(k) => n >= k,
            Count::AtMost(k) => n <= k,
        }
    }
}

/// A continuous effect from a resolved spell or ability. The set it affects
/// was fixed as it began (CR 611.2c).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Resolved {
    pub timestamp: Timestamp,
    pub affects: BTreeSet<ObjectId>,
    pub ops: Vec<Op>,
}

/// The counters the layers read. Putting them on and taking them off is the
/// state machine's (ADR-0037).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Counter {
    PlusOne,
    MinusOne,
    /// Any other power and toughness counter, "-0/-1" (CR 122.1a).
    Pt(i32, i32),
    /// A keyword counter, "a double strike counter": the object has that
    /// keyword (CR 122.1b).
    Keyword(Keyword),
    /// A stun counter: the permanent stays tapped once for each, as it
    /// would untap (CR 122.1d).
    Stun,
    Named(String),
}

impl Counter {
    /// A counter by the name its kind is printed with: "+1/+1", "-0/-1",
    /// a keyword counter's keyword (CR 122.1b), or any other name.
    pub fn named(kind: &str) -> Counter {
        let pt = kind.split_once('/').and_then(|(a, b)| {
            let n = |s: &str| s.trim_start_matches('+').parse::<i32>().ok();
            Some((n(a)?, n(b)?))
        });
        match pt {
            Some((1, 1)) => return Counter::PlusOne,
            Some((-1, -1)) => return Counter::MinusOne,
            Some((a, b)) => return Counter::Pt(a, b),
            None => {}
        }
        // The keywords CR 122.1b lets a counter be that the layers name.
        let keyword = match kind.to_lowercase().as_str() {
            "flying" => Keyword::Flying,
            "first strike" => Keyword::FirstStrike,
            "double strike" => Keyword::DoubleStrike,
            "deathtouch" => Keyword::Deathtouch,
            "haste" => Keyword::Haste,
            "hexproof" => Keyword::Hexproof,
            "indestructible" => Keyword::Indestructible,
            "lifelink" => Keyword::Lifelink,
            "menace" => Keyword::Menace,
            "reach" => Keyword::Reach,
            "shadow" => Keyword::Shadow,
            "trample" => Keyword::Trample,
            "vigilance" => Keyword::Vigilance,
            "stun" => return Counter::Stun,
            _ => return Counter::Named(kind.to_string()),
        };
        Counter::Keyword(keyword)
    }

    /// A planeswalker's loyalty is the loyalty counters on it (CR 306.5c).
    pub fn loyalty() -> Counter {
        Counter::named("loyalty")
    }

    /// A Saga's progress is the lore counters on it (CR 715.3).
    pub fn lore() -> Counter {
        Counter::named("lore")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Object {
    /// Its copiable values (CR 707.2, 613.2c): its card's face up or a
    /// token's, or what the copy effect on it made them. Layer 1 is
    /// applied by writing them here as a copy effect begins: the latest
    /// copy effect is the one that shows (CR 613.2, 613.7), and nothing in
    /// a later layer changes them. A copy effect that ends would need the
    /// values before it, and none does yet.
    pub printed: Chars,
    pub timestamp: Timestamp,
    pub counters: OrdMap<Counter, u32>,
    /// Each kind of counter's timestamp, that of the last one put on, which
    /// every counter of the kind shares (CR 613.7c). A keyword counter
    /// applies in layer 6 in this order among the other effects there.
    pub counter_stamps: OrdMap<Counter, Timestamp>,
    pub attached_to: Option<ObjectId>,
    pub token: bool,
    /// The creature type chosen as it entered (CR 614.12), which its
    /// abilities' "the chosen type" means.
    pub chosen_type: Option<Subtype>,
    /// The color chosen as it entered (CR 614.12), which its abilities'
    /// "the chosen color" means.
    pub chosen_color: Option<Color>,
}

/// A card in a graveyard with a static ability that functions there (CR
/// 113.6b): not on the battlefield, so the layers change nothing of it,
/// but the source of effects on what is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GraveyardSource {
    /// Its own characteristics, with its static abilities. A card in a
    /// graveyard has no controller (CR 109.4); `controller` holds its
    /// owner, whom its "you" then means (CR 109.5).
    pub printed: Chars,
    /// The one it got as it was put into the graveyard (CR 613.7d), which
    /// its effects have (CR 613.7a).
    pub timestamp: Timestamp,
}

/// The battlefield, as the layers need it. Persistent, so search can fork it.
#[derive(Clone, Debug, Default, Hash)]
pub struct State {
    /// Whose turn it is (CR 102.1), for "as long as it's your turn"; `None`
    /// outside a game.
    pub active: Option<PlayerId>,
    /// The creatures attacking (CR 506.4): not a characteristic, but what
    /// "attacking" in a filter reads. The game sets it as attackers are
    /// declared and clears it as combat ends (CR 511.3).
    pub attacking: OrdSet<ObjectId>,
    /// The creatures blocking (CR 509.1g), alike: set as blockers are
    /// declared, cleared as combat ends.
    pub blocking: OrdSet<ObjectId>,
    /// How many cards each player's graveyard holds, for a condition that
    /// counts them; the game sets it as it reads the layers.
    pub graveyards: OrdMap<PlayerId, u32>,
    /// How many cards each player's hand holds, which every player may
    /// know (CR 402.3), for a static that counts them; the game sets it
    /// too.
    pub hands: OrdMap<PlayerId, u32>,
    /// Each player's life less their starting life total (CR 103.4), for
    /// a condition that reads it; the game sets it too.
    pub life_above_start: OrdMap<PlayerId, i64>,
    /// Each player's life total (CR 119.1), for a condition that reads
    /// it; the game sets it too.
    pub life: OrdMap<PlayerId, i64>,
    /// How many cards in exile each permanent's abilities exiled, for a
    /// condition that counts them (CR 607.2a); the game sets it too.
    pub exiled_with: OrdMap<ObjectId, u32>,
    /// The permanents that entered the battlefield this turn, for "as
    /// long as this Aura entered this turn"; the game sets it too.
    pub entered_this_turn: OrdSet<ObjectId>,
    /// The players who gained life this turn, for "as long as you gained
    /// life this turn"; the game sets it too.
    pub gained_life_this_turn: OrdSet<PlayerId>,
    /// The players with max speed, a speed of 4 (CR 702.179e), for max
    /// speed's "as long as your speed is 4"; the game sets it too.
    pub max_speed: OrdSet<PlayerId>,
    /// For each static whose condition is what happened this turn
    /// (`Condition::ThisTurn`), and each object that may have it, the
    /// players for whom it holds were they its source's controller; the
    /// game sets it as it reads the layers, and again as a permanent
    /// would enter.
    pub this_turn: OrdMap<(StaticId, ObjectId), OrdSet<PlayerId>>,
    /// The cards in every graveyard, by their owner and their own
    /// characteristics, for a static that counts them; the game sets it
    /// only while a static on the battlefield reads it.
    pub graveyard_cards: Vector<(PlayerId, Chars)>,
    /// The cards in graveyards whose statics function there, each an
    /// object id no permanent has; the game sets them as it reads the
    /// layers.
    pub graveyard_sources: OrdMap<ObjectId, GraveyardSource>,
    pub objects: OrdMap<ObjectId, Object>,
    pub statics: OrdMap<StaticId, StaticAbility>,
    pub resolved: Vector<Resolved>,
    next: u32,
}

impl State {
    fn tick(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    /// A card enters the battlefield with its static abilities, and gets a
    /// timestamp (CR 613.7d).
    pub fn enter(&mut self, printed: Chars, statics: Vec<StaticAbility>) -> ObjectId {
        self.arrive(printed, statics, false)
    }

    /// A timestamp for an object entering a zone other than the
    /// battlefield (CR 613.7d), ordered among the battlefield's.
    pub fn stamp(&mut self) -> Timestamp {
        Timestamp(self.tick())
    }

    /// A card in its owner's graveyard whose statics function there (CR
    /// 113.6b), with the timestamp it got entering it.
    pub fn in_graveyard(
        &mut self,
        mut printed: Chars,
        owner: PlayerId,
        statics: Vec<StaticAbility>,
        timestamp: Timestamp,
    ) -> ObjectId {
        for s in statics {
            let id = StaticId(self.tick());
            self.statics.insert(id, s);
            printed.abilities.insert(Ability::Static(id));
        }
        printed.controller = owner;
        let id = ObjectId(self.tick());
        self.graveyard_sources
            .insert(id, GraveyardSource { printed, timestamp });
        id
    }

    /// A token is created on the battlefield (CR 111.1, 613.7d).
    pub fn create_token(&mut self, printed: Chars, statics: Vec<StaticAbility>) -> ObjectId {
        self.arrive(printed, statics, true)
    }

    fn arrive(&mut self, mut printed: Chars, statics: Vec<StaticAbility>, token: bool) -> ObjectId {
        for s in statics {
            let id = StaticId(self.tick());
            self.statics.insert(id, s);
            printed.abilities.insert(Ability::Static(id));
        }
        let id = ObjectId(self.tick());
        let timestamp = Timestamp(self.tick());
        self.objects.insert(
            id,
            Object {
                printed,
                timestamp,
                counters: OrdMap::new(),
                counter_stamps: OrdMap::new(),
                attached_to: None,
                token,
                chosen_type: None,
                chosen_color: None,
            },
        );
        id
    }

    /// A permanent is turned over, face up or to its other face: its
    /// copiable values become those of the face now up, with that face's
    /// static abilities and none of the other's, and it gets a new
    /// timestamp (CR 708.8, 613.7f, 613.7g). It stays the same object, so
    /// what applied to it still does (CR 712.15).
    pub fn turn_over(&mut self, id: ObjectId, printed: Chars, statics: Vec<StaticAbility>) {
        if self.set_copiable(id, printed, statics) {
            let timestamp = Timestamp(self.tick());
            if let Some(o) = self.objects.get_mut(&id) {
                o.timestamp = timestamp;
            }
        }
    }

    /// A copy effect begins to apply to a permanent already on the
    /// battlefield (layer 1, CR 613.2a): its copiable values become the
    /// copied ones, with their static abilities and none of its own (CR
    /// 707.2–707.3). Nothing else of it changes, its timestamp, counters
    /// and the other effects on it included (CR 707.4).
    pub fn become_copy(&mut self, id: ObjectId, printed: Chars, statics: Vec<StaticAbility>) {
        self.set_copiable(id, printed, statics);
    }

    /// Whether the object is here to take them.
    fn set_copiable(
        &mut self,
        id: ObjectId,
        mut printed: Chars,
        statics: Vec<StaticAbility>,
    ) -> bool {
        let Some(o) = self.objects.get(&id) else {
            return false;
        };
        for a in &o.printed.abilities {
            if let Ability::Static(s) = a {
                self.statics.remove(s);
            }
        }
        for s in statics {
            let sid = StaticId(self.tick());
            self.statics.insert(sid, s);
            printed.abilities.insert(Ability::Static(sid));
        }
        if let Some(o) = self.objects.get_mut(&id) {
            o.printed = printed;
        }
        true
    }

    /// An object leaves the battlefield, and its static abilities stop
    /// generating effects (CR 611.3b).
    pub fn leave(&mut self, id: ObjectId) {
        if let Some(o) = self.objects.remove(&id) {
            for a in &o.printed.abilities {
                if let Ability::Static(s) = a {
                    self.statics.remove(s);
                }
            }
        }
    }

    /// A spell or ability resolves into a continuous effect on these
    /// objects (CR 611.2c, 613.7b).
    pub fn resolve(
        &mut self,
        affects: impl IntoIterator<Item = ObjectId>,
        ops: Vec<Op>,
    ) -> Timestamp {
        let timestamp = Timestamp(self.tick());
        self.resolved.push_back(Resolved {
            timestamp,
            affects: affects.into_iter().collect(),
            ops,
        });
        timestamp
    }

    /// Continuous effects that end, "until end of turn" ones in cleanup
    /// (CR 514.2).
    pub fn end(&mut self, ended: &[Timestamp]) {
        self.resolved.keep(|r| !ended.contains(&r.timestamp));
    }

    pub fn put_counters(&mut self, on: ObjectId, kind: Counter, n: u32) {
        if !self.objects.contains_key(&on) {
            return;
        }
        let stamp = Timestamp(self.tick());
        if let Some(o) = self.objects.get_mut(&on) {
            *o.counters.entry(kind.clone()).or_insert(0) += n;
            o.counter_stamps.insert(kind, stamp);
        }
    }

    /// Take `n` counters of a kind off an object, as many as it has.
    pub fn remove_counters(&mut self, on: ObjectId, kind: &Counter, n: u32) {
        if let Some(o) = self.objects.get_mut(&on) {
            if let Some(k) = o.counters.get_mut(kind) {
                *k = k.saturating_sub(n);
                if *k == 0 {
                    o.counters.remove(kind);
                    o.counter_stamps.remove(kind);
                }
            }
        }
    }

    /// An Equipment becomes unattached, staying on the battlefield (CR
    /// 704.5n).
    pub fn detach(&mut self, what: ObjectId) {
        if let Some(o) = self.objects.get_mut(&what) {
            o.attached_to = None;
        }
    }

    /// An Aura or Equipment becomes attached, with a new timestamp (CR 613.7e).
    pub fn attach(&mut self, what: ObjectId, to: ObjectId) {
        let timestamp = Timestamp(self.tick());
        if let Some(o) = self.objects.get_mut(&what) {
            o.attached_to = Some(to);
            o.timestamp = timestamp;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creature(power: i32) -> Chars {
        Chars {
            types: BTreeSet::from([CardType::Creature]),
            supertypes: BTreeSet::new(),
            subtypes: BTreeSet::new(),
            colors: BTreeSet::new(),
            abilities: BTreeSet::new(),
            pt: Some(Pt {
                power,
                toughness: 1,
            }),
            mana_value: 1,
            controller: PlayerId(0),
        }
    }

    /// CR 107.1b: a creature with power -1 has no power 0, and is below 1;
    /// CR 208.3: a noncreature has no power to be 2 or less; "4 or greater"
    /// takes a 4 and not a 3.
    #[test]
    fn a_power_filter_compares_a_negative_power_as_it_is() {
        let zero = Filter(vec![Pred::Pt(PtStat::Power, Cmp::Eq, 0)]);
        let at_most_two = Filter(vec![Pred::Pt(PtStat::Power, Cmp::AtMost, 2)]);
        assert!(!zero.matches_card(&creature(-1)));
        assert!(zero.matches_card(&creature(0)));
        assert!(at_most_two.matches_card(&creature(-1)));
        assert!(!at_most_two.matches_card(&creature(3)));
        assert!(Filter(vec![Pred::Pt(PtStat::Power, Cmp::AtLeast, 4)]).matches_card(&creature(4)));
        assert!(!Filter(vec![Pred::Pt(PtStat::Power, Cmp::AtLeast, 4)]).matches_card(&creature(3)));
        let mut rock = creature(0);
        rock.types = BTreeSet::from([CardType::Artifact]);
        rock.pt = None;
        assert!(!at_most_two.matches_card(&rock));
    }

    /// CR 208.1: "with toughness 4 or greater" compares toughness, not
    /// power: a 4/1 hasn't it, a 1/4 has.
    #[test]
    fn a_toughness_filter_compares_toughness_not_power() {
        let tough = Filter(vec![Pred::Pt(PtStat::Toughness, Cmp::AtLeast, 4)]);
        assert!(!tough.matches_card(&creature(4)));
        let mut wall = creature(1);
        wall.pt = Some(Pt {
            power: 1,
            toughness: 4,
        });
        assert!(tough.matches_card(&wall));
        assert!(!Filter(vec![Pred::Pt(PtStat::Power, Cmp::AtLeast, 4)]).matches_card(&wall));
    }
}
