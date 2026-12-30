//! Mana: its types (CR 106.1b), a pool of it (CR 106.4), the costs it pays
//! (CR 107.4, 202.1a), and the mana abilities that make it (CR 605), read
//! from Insight's trees.

use std::collections::BTreeSet;
use std::fmt;

use vivisurgeons_insight::ast as i;

use crate::lower;
use crate::model::{BasicLandType, Color, Filter};

/// One mana's type (CR 106.1b): a colour or colourless.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mana {
    White,
    Blue,
    Black,
    Red,
    Green,
    Colorless,
}

impl Mana {
    pub const ALL: [Mana; 6] = [
        Mana::White,
        Mana::Blue,
        Mana::Black,
        Mana::Red,
        Mana::Green,
        Mana::Colorless,
    ];

    /// What a basic land type's intrinsic ability adds (CR 305.6).
    pub fn of(land: BasicLandType) -> Mana {
        match land {
            BasicLandType::Plains => Mana::White,
            BasicLandType::Island => Mana::Blue,
            BasicLandType::Swamp => Mana::Black,
            BasicLandType::Mountain => Mana::Red,
            BasicLandType::Forest => Mana::Green,
        }
    }

    pub fn of_color(c: Color) -> Mana {
        match c {
            Color::White => Mana::White,
            Color::Blue => Mana::Blue,
            Color::Black => Mana::Black,
            Color::Red => Mana::Red,
            Color::Green => Mana::Green,
        }
    }

    /// `W`, `U`, `B`, `R`, `G`, `C` (CR 107.4a, 107.4c).
    fn symbol(s: &str) -> Option<Mana> {
        Some(match s {
            "W" => Mana::White,
            "U" => Mana::Blue,
            "B" => Mana::Black,
            "R" => Mana::Red,
            "G" => Mana::Green,
            "C" => Mana::Colorless,
            _ => return None,
        })
    }

    fn letter(self) -> char {
        match self {
            Mana::White => 'W',
            Mana::Blue => 'U',
            Mana::Black => 'B',
            Mana::Red => 'R',
            Mana::Green => 'G',
            Mana::Colorless => 'C',
        }
    }
}

/// An amount of each type of mana: a player's pool (CR 106.4), what an
/// ability adds, or what a payment spends from a pool.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaPool([u32; 6]);

impl ManaPool {
    /// Insight's symbols of an amount of mana spent, "{W}{W}": each one
    /// mana of one type (CR 107.4a, 107.4c). A generic, hybrid or X symbol
    /// says no one type, and is refused.
    pub fn from_symbols(mana: &i::Mana) -> Result<ManaPool, String> {
        let mut pool = ManaPool::default();
        for s in &mana.0 {
            match Mana::symbol(s) {
                Some(m) => pool.add(m),
                None => return Err(format!("mana spent of the symbol {{{s}}}")),
            }
        }
        Ok(pool)
    }

    pub fn get(&self, m: Mana) -> u32 {
        self.0[m as usize]
    }

    /// How many colors it has mana of: white, blue, black, red and green,
    /// colorless mana a type and no color (CR 106.1a, 106.1b).
    pub fn colors(&self) -> u32 {
        Mana::ALL
            .iter()
            .filter(|m| **m != Mana::Colorless && self.get(**m) > 0)
            .count() as u32
    }

    pub fn total(&self) -> u32 {
        self.0.iter().sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    pub fn add(&mut self, m: Mana) {
        self.0[m as usize] += 1;
    }

    pub fn add_all(&mut self, other: &ManaPool) {
        for m in Mana::ALL {
            self.0[m as usize] += other.get(m);
        }
    }

    pub fn of(mana: impl IntoIterator<Item = Mana>) -> ManaPool {
        let mut pool = ManaPool::default();
        for m in mana {
            pool.add(m);
        }
        pool
    }

    pub fn contains(&self, other: &ManaPool) -> bool {
        Mana::ALL.iter().all(|m| self.get(*m) >= other.get(*m))
    }

    /// Of each type, as much as both have.
    pub fn common(&self, other: &ManaPool) -> ManaPool {
        let mut out = ManaPool::default();
        for m in Mana::ALL {
            out.0[m as usize] = self.get(m).min(other.get(m));
        }
        out
    }

    /// Of each type, what both have together.
    pub fn plus(&self, other: &ManaPool) -> ManaPool {
        let mut out = *self;
        out.add_all(other);
        out
    }

    /// `other` taken out; the caller has checked `contains`.
    pub fn minus(&self, other: &ManaPool) -> ManaPool {
        let mut left = *self;
        for m in Mana::ALL {
            left.0[m as usize] -= other.get(m);
        }
        left
    }
}

impl fmt::Display for ManaPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for m in Mana::ALL {
            for _ in 0..self.get(m) {
                write!(f, "{{{}}}", m.letter())?;
            }
        }
        Ok(())
    }
}

impl fmt::Debug for ManaPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ManaPool({self})")
    }
}

/// One mana symbol of a cost other than generic mana.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shard {
    /// `{G}`: that colour; `{C}`: colourless (CR 107.4a, 107.4c).
    One(Mana),
    /// `{G/U}`, and `{C/G}` with colourless as one half (CR 107.4e).
    Hybrid(Mana, Mana),
    /// `{2/G}`: one mana of that colour or two of any type (CR 107.4e).
    TwoOr(Mana),
    /// `{B/P}`: one mana of that colour or 2 life (CR 107.4f).
    Phyrexian(Mana),
}

/// What one creature tapped for convoke pays of a spell's total cost (CR
/// 702.51a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Convoked {
    Generic,
    Symbol(Shard),
}

/// A mana cost (CR 202.1a), or the mana part of one. `{X}`, snow mana and
/// hybrid Phyrexian mana aren't modelled, so a cost with them is refused
/// when read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ManaCost {
    pub generic: u32,
    pub shards: Vec<Shard>,
}

impl ManaCost {
    /// The cost paid `n` times over, as one cost: cumulative upkeep's
    /// "for each age counter" (CR 702.24a), an attack tax for each
    /// attacker (CR 508.1h).
    pub fn times(&self, n: u32) -> ManaCost {
        ManaCost {
            generic: self.generic * n,
            shards: (0..n).flat_map(|_| self.shards.iter().cloned()).collect(),
        }
    }

    /// A printed mana cost such as `{1}{G}{G}`, or `None` for a card with
    /// none (CR 202.1b).
    pub fn parse(printed: &str) -> Result<Option<ManaCost>, String> {
        if printed.trim().is_empty() {
            return Ok(None);
        }
        let symbols: Vec<String> = printed
            .split('}')
            .filter_map(|s| s.trim().strip_prefix('{'))
            .map(str::to_string)
            .collect();
        ManaCost::from_symbols(&i::Mana(symbols)).map(Some)
    }

    /// A printed mana cost with its {X}s apart (CR 107.3a): the rest, and
    /// how many {X} it has, each costing the X announced as it is cast.
    pub fn parse_x(printed: &str) -> Result<(Option<ManaCost>, u32), String> {
        let xs = printed.matches("{X}").count() as u32;
        let rest = printed.replace("{X}", "");
        // "{X}{X}" alone is still mana symbols, a mana cost (CR 202.1b),
        // each {X} generic mana (CR 107.4b).
        match ManaCost::parse(&rest)? {
            None if xs > 0 => Ok((Some(ManaCost::default()), xs)),
            cost => Ok((cost, xs)),
        }
    }

    /// Insight's symbols, as printed inside each `{…}`.
    pub fn from_symbols(mana: &i::Mana) -> Result<ManaCost, String> {
        let mut cost = ManaCost::default();
        for s in &mana.0 {
            if let Ok(n) = s.parse::<u32>() {
                cost.generic += n;
            } else if let Some(m) = Mana::symbol(s) {
                cost.shards.push(Shard::One(m));
            } else if s == "X" || s == "Y" || s == "Z" {
                return Err(format!("{{{s}}} in a cost (CR 107.3)"));
            } else if s == "S" {
                return Err("snow mana in a cost (CR 107.4h)".into());
            } else if let Some(m) = s.strip_suffix("/P").and_then(Mana::symbol) {
                if m == Mana::Colorless {
                    return Err(format!("the mana symbol {{{s}}}"));
                }
                cost.shards.push(Shard::Phyrexian(m));
            } else if s.ends_with("/P") {
                return Err("hybrid Phyrexian mana in a cost (CR 107.4f)".into());
            } else if let Some((a, b)) = s.split_once('/') {
                cost.shards
                    .push(match (a, Mana::symbol(a), Mana::symbol(b)) {
                        ("2", _, Some(m)) if m != Mana::Colorless => Shard::TwoOr(m),
                        (_, Some(x), Some(y)) if x != y && y != Mana::Colorless => {
                            Shard::Hybrid(x, y)
                        }
                        _ => return Err(format!("the mana symbol {{{s}}}")),
                    });
            } else {
                return Err(format!("the mana symbol {{{s}}}"));
            }
        }
        Ok(cost)
    }

    /// Each way to pay its Phyrexian symbols (CR 107.4f): the cost left
    /// to pay with mana, those paid with life gone from it, and the life
    /// they cost, 2 each. The fewest paid with life come first, and the
    /// first pays none.
    pub fn life_options(&self) -> Vec<(ManaCost, u32)> {
        // Which of one colour's symbols are paid with life changes
        // nothing, so an option is how many of each colour are.
        let mut colours: Vec<(Mana, u32)> = Vec::new();
        for s in &self.shards {
            if let Shard::Phyrexian(m) = s {
                match colours.iter_mut().find(|(c, _)| c == m) {
                    Some((_, n)) => *n += 1,
                    None => colours.push((*m, 1)),
                }
            }
        }
        let mut out = vec![(self.clone(), 0)];
        for (m, n) in colours {
            out = out
                .into_iter()
                .flat_map(|(cost, life)| {
                    (0..=n).map(move |k| {
                        let mut left = cost.clone();
                        for _ in 0..k {
                            let at = left
                                .shards
                                .iter()
                                .position(|s| *s == Shard::Phyrexian(m))
                                .expect("counted");
                            left.shards.remove(at);
                        }
                        (left, life + 2 * k)
                    })
                })
                .collect();
        }
        out.sort_by_key(|(_, life)| *life);
        out
    }

    /// Each symbol of this cost one creature of `colors` tapped for
    /// convoke may pay, once per distinct symbol, and the cost left (CR
    /// 702.51a): a generic mana, or a coloured symbol of one of its
    /// colours. `{C}` is neither, and `{2/G}` paid by a creature that
    /// isn't green would be two generic mana, not the one a creature pays.
    pub fn convoked(&self, colors: &BTreeSet<Color>) -> Vec<(Convoked, ManaCost)> {
        let mut out = Vec::new();
        if self.generic > 0 {
            let mut left = self.clone();
            left.generic -= 1;
            out.push((Convoked::Generic, left));
        }
        let has = |m: Mana| colors.iter().any(|c| Mana::of_color(*c) == m);
        for (at, s) in self.shards.iter().enumerate() {
            let pays = match s {
                Shard::One(m) | Shard::TwoOr(m) | Shard::Phyrexian(m) => has(*m),
                Shard::Hybrid(a, b) => has(*a) || has(*b),
            };
            if pays && !out.iter().any(|(c, _)| *c == Convoked::Symbol(*s)) {
                let mut left = self.clone();
                left.shards.remove(at);
                out.push((Convoked::Symbol(*s), left));
            }
        }
        out
    }

    /// This cost and `n` more generic mana, `None` past what a number
    /// holds: an X announced (CR 107.4b).
    pub fn checked_plus_generic(&self, n: u32) -> Option<ManaCost> {
        Some(ManaCost {
            generic: self.generic.checked_add(n)?,
            shards: self.shards.clone(),
        })
    }

    /// This cost and `n` more generic mana, as commander tax adds (CR 903.8).
    pub fn plus_generic(&self, n: u32) -> ManaCost {
        ManaCost {
            generic: self.generic + n,
            shards: self.shards.clone(),
        }
    }

    /// This cost less `by` (CR 702.193b, 118.7): generic mana reduces
    /// generic, a coloured or colourless symbol one of its type, and any
    /// it finds none of that much generic.
    pub fn reduced_by(&self, by: &ManaCost) -> ManaCost {
        let mut out = self.clone();
        let mut excess = by.generic;
        for s in &by.shards {
            match out.shards.iter().position(|x| x == s) {
                Some(k) => {
                    out.shards.remove(k);
                }
                None => excess += 1,
            }
        }
        out.generic = out.generic.saturating_sub(excess);
        out
    }

    /// This cost and `other` together, as an additional cost adds to a
    /// spell's (CR 601.2f).
    pub fn plus(&self, other: &ManaCost) -> ManaCost {
        ManaCost {
            generic: self.generic + other.generic,
            shards: self.shards.iter().chain(&other.shards).cloned().collect(),
        }
    }

    /// The cost as "mana of any type can be spent" lets it be paid (CR
    /// 118.14, 609.4b): each coloured or colourless symbol by one mana of
    /// any type, `{2/G}` by one too, being the lesser. A Phyrexian symbol,
    /// which could still be paid with life, is kept as it is; the caller
    /// refuses a cost with one.
    pub fn spent_as_any_type(&self) -> ManaCost {
        let mut out = ManaCost {
            generic: self.generic,
            shards: Vec::new(),
        };
        for s in &self.shards {
            match s {
                Shard::Phyrexian(_) => out.shards.push(*s),
                Shard::One(_) | Shard::Hybrid(..) | Shard::TwoOr(_) => out.generic += 1,
            }
        }
        out
    }

    /// The cost as "spend mana as though it were mana of any color" lets
    /// it be paid (CR 609.4b): each coloured symbol by one mana of any
    /// type, a hybrid one too, `{2/G}` by one, being the lesser. `{C}` is
    /// no colour (CR 106.1b, 107.4c), so it still takes colourless mana.
    /// A Phyrexian symbol, which could still be paid with life, is kept as
    /// it is; the caller refuses a cost with one.
    pub fn spent_as_any_color(&self) -> ManaCost {
        let mut out = ManaCost {
            generic: self.generic,
            shards: Vec::new(),
        };
        for s in &self.shards {
            match s {
                Shard::Phyrexian(_) | Shard::One(Mana::Colorless) => out.shards.push(*s),
                Shard::One(_) | Shard::Hybrid(..) | Shard::TwoOr(_) => out.generic += 1,
            }
        }
        out
    }

    /// Whether spending exactly this mana pays the cost: coloured and
    /// colourless symbols matched by type, generic by any (CR 202.1a,
    /// 107.4b), and nothing left over.
    pub fn paid_by(&self, spent: &ManaPool) -> bool {
        fn fits(shards: &[Shard], left: ManaPool, generic: u32) -> bool {
            let Some((s, rest)) = shards.split_first() else {
                return left.total() == generic;
            };
            let take = |m: Mana| {
                let one = ManaPool::of([m]);
                left.contains(&one) && fits(rest, left.minus(&one), generic)
            };
            match *s {
                // A Phyrexian symbol paid with life is gone from the cost
                // before it is paid with mana (`life_options`).
                Shard::One(m) | Shard::Phyrexian(m) => take(m),
                Shard::Hybrid(a, b) => take(a) || take(b),
                Shard::TwoOr(m) => take(m) || fits(rest, left, generic + 2),
            }
        }
        fits(&self.shards, *spent, self.generic)
    }

    /// Every amount of the pool's mana that pays the cost exactly. Which
    /// mana paid which symbol changes nothing the engine models, so a
    /// payment is the mana spent.
    pub fn payments(&self, pool: &ManaPool) -> Vec<ManaPool> {
        let mut out = Vec::new();
        let mut spent = ManaPool::default();
        fn each(
            cost: &ManaCost,
            pool: &ManaPool,
            m: usize,
            spent: &mut ManaPool,
            out: &mut Vec<ManaPool>,
        ) {
            if m == Mana::ALL.len() {
                if cost.paid_by(spent) {
                    out.push(*spent);
                }
                return;
            }
            for n in 0..=pool.0[m] {
                spent.0[m] = n;
                each(cost, pool, m + 1, spent, out);
            }
            spent.0[m] = 0;
        }
        each(self, pool, 0, &mut spent, &mut out);
        out
    }
}

impl fmt::Display for ManaCost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.generic > 0 || self.shards.is_empty() {
            write!(f, "{{{}}}", self.generic)?;
        }
        for s in &self.shards {
            match s {
                Shard::One(m) => write!(f, "{{{}}}", m.letter())?,
                Shard::Hybrid(a, b) => write!(f, "{{{}/{}}}", a.letter(), b.letter())?,
                Shard::TwoOr(m) => write!(f, "{{2/{}}}", m.letter())?,
                Shard::Phyrexian(m) => write!(f, "{{{}/P}}", m.letter())?,
            }
        }
        Ok(())
    }
}

/// What a mana ability adds, as written; which of its options the
/// activating player takes is chosen as it resolves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Adds {
    /// "Add {C}", "Add {R} or {G}", "Add {U}{R}".
    Options(Vec<ManaPool>),
    /// "Add one mana of any color" (CR 105.1).
    AnyColor,
    /// "Add one mana of any color in your commander's color identity" (CR
    /// 903.4): none if you have no commander (CR 903.4f).
    CommanderIdentity,
    /// "Add {G} for each creature you control", "Add X mana of any one
    /// color, where X is the number of enchantments you control": one of
    /// `each`, chosen as it is activated, once per permanent the filter
    /// matches, counted as the ability resolves (CR 608.2h), which for a
    /// mana ability is as it is activated (CR 605.3b). The filter is read
    /// from the source, so "you" is its controller.
    ForEach { each: Vec<ManaPool>, filter: Filter },
    /// "Add one mana of any type that a land you control could produce"
    /// (Reflecting Pool), "… of any color that a land an opponent controls
    /// could produce" (Exotic Orchard): one mana of a type the permanents
    /// `filter` matches could produce as it is activated (CR 106.7),
    /// colorless among them only for "any type" (CR 106.1b). The filter
    /// is read from the source, so "you" is its controller.
    CouldProduce { filter: Filter, any_type: bool },
    /// "Double the amount of each type of unspent mana you have" (Doubling
    /// Cube): as much of each type as its controller's pool holds once its
    /// cost is paid, held mana counted with the rest. The mana made pays
    /// for anything: a restriction, a rider such as "that spell can't be
    /// countered" (`SpendUses`) and a trigger when it is spent are not
    /// the mana's type, so the new mana has none of them (CR 106.6 and its
    /// example).
    EachTypeUnspent,
    /// Uncharted Haven's "Add one mana of the chosen color", Thriving
    /// Bluff's "Add {R} or one mana of the chosen color": one mana of the
    /// color its source's controller chose as it entered (CR 614.12a), or
    /// one of `or`. A source with no color chosen adds none of that color.
    Chosen { or: Vec<ManaPool> },
}

/// An activated mana ability the engine can run (CR 605.1a): its cost is
/// tapping its source, paying life and paying mana, and it adds mana,
/// maybe dealing its controller damage too, as a painland does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManaAbility {
    pub tap: bool,
    /// CR 119.4.
    pub life: u32,
    /// "{1}, {T}: Add {R}{G}", a filter land's "{U/R}, {T}": mana paid
    /// from its controller's pool as it is activated (CR 605.3a, 601.2h).
    pub mana: Option<ManaCost>,
    /// "Activate only if you control a creature with power 4 or greater",
    /// "Activate only if this land entered this turn": each must hold as it
    /// would begin to be activated (CR 602.5).
    pub only_if: Vec<lower::OnlyIf>,
    pub adds: Adds,
    /// River of Tears's "If you played a land this turn, add {B} instead":
    /// what it adds in place of `adds` once its controller has played a
    /// land this turn, by the special action and not an effect putting one
    /// onto the battlefield (CR 305.1, 305.4): its own effect, replaced
    /// (CR 614.15).
    pub played_land_instead: Option<Adds>,
    /// "This land deals 1 damage to you."
    pub damage_to_you: u32,
    /// Wall of Roots's "Put a -0/-1 counter on this creature": a counter
    /// put on its source as it is activated (CR 602.2b).
    pub counter: Option<crate::model::Counter>,
    /// "Activate only once each turn" (CR 602.5b).
    pub once_per_turn: bool,
    /// Gemstone Mine's "Remove a mining counter from this land": a counter
    /// taken off its source as it is activated, so one it has none of
    /// can't be (CR 602.2b, 118.3).
    pub remove_counter: Option<crate::model::Counter>,
    /// "If there are no mining counters on this land, sacrifice it", once
    /// the mana is added.
    pub sacrificed_when_none: bool,
    /// "Sacrifice this artifact", "Sacrifice a Goblin" (CR 701.21a).
    pub sacrifice: Option<Sacrifice>,
    /// Birchlore Rangers's "Tap two untapped Elves you control".
    pub tap_others: Option<TapOthers>,
    /// "Spend this mana only to cast …": what the mana it adds may pay
    /// for (CR 106.6), none for mana that pays for anything.
    pub spend_only: Option<SpendOnly>,
}

/// "Spend this mana only to cast an artifact spell or activate an ability
/// of an artifact source" (Fabrication Foundry), "… a creature spell of the
/// chosen type or activate an ability of a creature source of the chosen
/// type" (Secluded Courtyard), "Spend this mana only to cast a legendary
/// spell, and that spell can't be countered" (Delighted Halfling), "Spend
/// this mana only to cast a Dragon creature spell" (Haven of the Spirit
/// Dragon), "… to cast an instant or sorcery spell" (Great Hall of the
/// Biblioplex), "… to activate abilities" (Pit Automaton): the spells it
/// may pay for, the abilities, or both, each of what it names. The only
/// shapes read; any other restriction on spending is refused.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpendOnly {
    /// Spells only, which can't be countered once it is spent on one
    /// where `uncounterable` says so (CR 106.6's "additional effect that
    /// affects the spell"), Cavern of Souls's "and that spell can't be
    /// countered".
    Spells { of: Spend, uncounterable: bool },
    /// Abilities only: "Spend this mana only to activate abilities of
    /// artifact sources".
    Abilities(SpendAbilities),
    Both {
        spells: Spend,
        abilities: SpendAbilities,
    },
}

impl SpendOnly {
    pub fn spells(&self) -> Option<&Spend> {
        match self {
            SpendOnly::Spells { of, .. } => Some(of),
            SpendOnly::Abilities(_) => None,
            SpendOnly::Both { spells, .. } => Some(spells),
        }
    }

    pub fn abilities(&self) -> Option<&SpendAbilities> {
        match self {
            SpendOnly::Spells { .. } => None,
            SpendOnly::Abilities(a) | SpendOnly::Both { abilities: a, .. } => Some(a),
        }
    }

    pub fn uncounterable(&self) -> bool {
        matches!(
            self,
            SpendOnly::Spells {
                uncounterable: true,
                ..
            }
        )
    }

    /// Whether any of what it names is "of the chosen type", the creature
    /// type its source chose as it entered.
    pub fn of_chosen(&self) -> bool {
        [self.spells(), self.abilities().map(|a| &a.of)]
            .into_iter()
            .flatten()
            .any(|s| match s {
                Spend::Any => false,
                Spend::AnyOf(ones) => ones.iter().any(|o| o.of_chosen),
            })
    }
}

/// The abilities held mana may pay for: of a source of what `of` names,
/// in any zone where `any_zone` says so ("an ability of an artifact
/// source", CR 109.2c), else of a permanent ("abilities of Dragons", CR
/// 109.2, never a Dragon card's cycling).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpendAbilities {
    pub of: Spend,
    pub any_zone: bool,
}

/// What a spell, or an ability's source, is for held mana to pay for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Spend {
    /// Said with no description: "activate abilities".
    Any,
    /// Any one of these: "an instant or sorcery spell", "a Dragon spell
    /// or an Omen spell". Never empty.
    AnyOf(Vec<SpendOne>),
}

/// One characteristic, perhaps with a subtype the card prints ("a Dragon
/// creature spell") or the creature type its source chose as it entered
/// too.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpendOne {
    pub of: SpendOf,
    pub subtype: Option<crate::model::Subtype>,
    pub of_chosen: bool,
}

/// The one characteristic a spell, or an ability's source, has for the
/// held mana to pay for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpendOf {
    Type(crate::model::CardType),
    /// "a noncreature spell": of any card type but this one.
    NotType(crate::model::CardType),
    Supertype(crate::model::Supertype),
    /// A subtype said with no card type: "Dragon spells" (Orb of
    /// Dragonkind), of whatever type has it.
    Subtype(crate::model::Subtype),
}

/// A mana ability's cost of tapping permanents besides its source: `n`
/// untapped permanents its controller controls that `filter` matches, the
/// source among them unless its cost taps it too. "Untapped" is no part
/// of the filter: only an untapped permanent can be tapped (CR 701.26a).
/// It isn't the source's {T}, so a creature tapped this way needn't have
/// been controlled since the turn began (CR 302.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TapOthers {
    pub n: u32,
    pub filter: Filter,
}

/// The most permanents a mana ability's cost taps besides its source:
/// Heritage Druid's three Elves. An activation names each, and so has
/// room for this many.
pub const MOST_TAPPED: usize = 3;

/// What a mana ability's cost sacrifices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sacrifice {
    Itself,
    /// One permanent its controller controls that the filter matches.
    One(Filter),
}

impl ManaAbility {
    /// The mana each way of activating it can add, for a player with this
    /// commander colour identity (`None`: no commander), with `count`
    /// saying how many permanents a filter matches now and `could` the
    /// types of mana they could produce (CR 106.7), and `unspent` the mana
    /// in its controller's pool, held mana with the rest.
    pub fn options(
        &self,
        chosen: Option<Color>,
        identity: Option<&[Color]>,
        played_land: bool,
        count: impl Fn(&Filter) -> u32,
        could: impl Fn(&Filter) -> BTreeSet<Mana>,
        unspent: ManaPool,
    ) -> Vec<ManaPool> {
        let adds = match &self.played_land_instead {
            Some(instead) if played_land => instead,
            _ => &self.adds,
        };
        match adds {
            Adds::Options(o) => o.clone(),
            Adds::ForEach { each, filter } => {
                let n = count(filter);
                each.iter()
                    .map(|one| {
                        let mut pool = ManaPool::default();
                        for _ in 0..n {
                            pool.add_all(one);
                        }
                        pool
                    })
                    .collect()
            }
            Adds::AnyColor => one_of_each_color(1),
            Adds::Chosen { or } => or
                .iter()
                .cloned()
                .chain(chosen.map(|c| ManaPool::of([Mana::of_color(c)])))
                .collect(),
            // Before its cost is paid: `Game::mana_options` takes what
            // each way of paying it spends back out.
            Adds::EachTypeUnspent => vec![unspent],
            Adds::CommanderIdentity => identity
                .unwrap_or(&[])
                .iter()
                .map(|c| ManaPool::of([Mana::of_color(*c)]))
                .collect(),
            // With no type it could add, it may still be activated and
            // adds nothing (CR 605.2, 106.7).
            Adds::CouldProduce { filter, any_type } => {
                let types: Vec<ManaPool> = could(filter)
                    .into_iter()
                    .filter(|m| *any_type || *m != Mana::Colorless)
                    .map(|m| ManaPool::of([m]))
                    .collect();
                if types.is_empty() {
                    vec![ManaPool::default()]
                } else {
                    types
                }
            }
        }
    }
}

/// An activated ability read as a mana ability: `None` if it isn't one
/// (it adds no mana, CR 605.1a), or the node the engine can't run. One with
/// a target is under a `Let` and so isn't an `Activated` here, which is
/// right: it isn't a mana ability (CR 605.5a).
/// `bind` is what a `Let` around it binds: "a legendary spell" its mana
/// is spent on, which is no target.
pub fn mana_ability(a: &i::Ability, bind: &[i::Objects]) -> Option<Result<ManaAbility, String>> {
    let i::Ability::Activated {
        cost,
        effect,
        limits,
    } = a
    else {
        return None;
    };
    let adds_mana = |e: &i::Effect| match e {
        i::Effect::AddMana(_) => true,
        i::Effect::ForEach { then, .. } => matches!(then.as_slice(), [i::Effect::AddMana(_)]),
        // Only the one shape lowered below: any other "where X is" mana
        // is carried and never offered, as it was, rather than refusing
        // the whole card.
        i::Effect::Where {
            then,
            x: i::Amount::CountOf(_),
        } => matches!(
            then.as_slice(),
            [i::Effect::AddMana(i::ManaAdd::Of {
                n: i::Amount::X,
                pick: i::Pick::AnyOneColor,
                within: None,
            })]
        ),
        _ => false,
    };
    if !effect.iter().any(adds_mana) {
        return None;
    }
    // CR 605.1a: one whose effect moves a card to or from a library isn't
    // a mana ability (Chromatic Sphere's "Draw a card."), and is activated
    // and resolves as any other.
    if effect.iter().any(|e| {
        matches!(
            e,
            i::Effect::Draw { .. }
                | i::Effect::Mill { .. }
                | i::Effect::Surveil(_)
                | i::Effect::Search { .. }
        )
    }) {
        return None;
    }
    Some(lower_mana_ability(cost, effect, limits, bind))
}

fn lower_mana_ability(
    cost: &[i::Cost],
    effect: &[i::Effect],
    limits: &[i::Limit],
    bind: &[i::Objects],
) -> Result<ManaAbility, String> {
    let mut only_if = Vec::new();
    let mut once_per_turn = false;
    let mut spend_only = None;
    // CR 106.6: the rule on the mana is one of the ability's effects, said
    // after the mana; read first, as the limit it once was.
    for e in effect {
        match e {
            i::Effect::SpendOnly { uses, then } if spend_only.is_none() => {
                spend_only = Some(spend_only_of(uses, then.as_ref(), bind)?)
            }
            i::Effect::SpendOnly { .. } | i::Effect::SpendNot(_) => {
                return Err(format!("a mana ability limited by {}", short(e)));
            }
            _ => {}
        }
    }
    for l in limits {
        match l {
            i::Limit::TimesPerTurn(1) => once_per_turn = true,
            i::Limit::OnlyIf(c) => only_if.push(lower::only_if(c)?),
            other => return Err(format!("a mana ability limited by {}", short(other))),
        }
    }
    let mut ability = ManaAbility {
        tap: false,
        life: 0,
        mana: None,
        only_if,
        adds: Adds::Options(Vec::new()),
        played_land_instead: None,
        damage_to_you: 0,
        counter: None,
        once_per_turn,
        sacrifice: None,
        remove_counter: None,
        sacrificed_when_none: false,
        tap_others: None,
        spend_only,
    };
    for c in cost {
        match c {
            i::Cost::Tap => ability.tap = true,
            i::Cost::PayLife(i::Amount::N(n)) => ability.life += n,
            i::Cost::Mana(m) if ability.mana.is_none() => {
                let mana = ManaCost::from_symbols(m)?;
                // A mana ability's cost is paid as it is activated, and
                // the payments offered for it are mana's alone.
                if mana.shards.iter().any(|s| matches!(s, Shard::Phyrexian(_))) {
                    return Err("Phyrexian mana in a mana ability's cost (CR 107.4f)".into());
                }
                ability.mana = Some(mana)
            }
            i::Cost::PutCounters {
                n: i::Amount::N(1),
                kind,
                on,
            } if ability.counter.is_none()
                && on.quant == i::Quant::SelfRef
                && on.filter == i::Filter::default() =>
            {
                ability.counter =
                    Some(lower::counter(kind).ok_or("a mana ability costing a counter")?)
            }
            i::Cost::RemoveCounters {
                n: i::Amount::N(1),
                kind,
                from,
            } if ability.remove_counter.is_none()
                && from.quant == i::Quant::SelfRef
                && from.filter == i::Filter::default() =>
            {
                ability.remove_counter =
                    Some(lower::counter(kind).ok_or("a mana ability removing a counter")?)
            }
            i::Cost::Sacrifice(o) if ability.sacrifice.is_none() => {
                ability.sacrifice = Some(
                    if o.quant == i::Quant::SelfRef && o.filter == i::Filter::default() {
                        Sacrifice::Itself
                    } else if o.quant == i::Quant::One {
                        let mut f = lower::counted(&i::Objects {
                            quant: i::Quant::All,
                            filter: o.filter.clone(),
                        })?;
                        f.0.push(crate::model::Pred::YouControl);
                        Sacrifice::One(f)
                    } else {
                        return Err(format!("a mana ability sacrificing {}", short(&o.quant)));
                    },
                )
            }
            i::Cost::TapUntapped(o) if ability.tap_others.is_none() => {
                ability.tap_others = Some(tap_others(o)?)
            }
            other => return Err(format!("a mana ability costing {}", short(other))),
        }
    }
    let [add, rest @ ..] = effect else {
        return Err("an empty mana ability".into());
    };
    ability.adds = match add {
        i::Effect::AddMana(add) => adds(add)?,
        // "Add {G} for each creature you control" (Gaea's Cradle).
        i::Effect::ForEach { each, then, .. } => match then.as_slice() {
            [i::Effect::AddMana(add)] => match adds(add)? {
                Adds::Options(o) if o.len() == 1 => Adds::ForEach {
                    each: o,
                    filter: lower::counted(each)?,
                },
                _ => return Err("adding a choice of mana for each".into()),
            },
            _ => return Err("a mana ability doing more for each".into()),
        },
        // "Add X mana of any one color, where X is the number of
        // enchantments you control" (Sanctum Weaver): the one color is
        // one of the five (CR 106.1a), chosen for all of it, and X is what
        // the text defines (CR 107.3).
        i::Effect::Where {
            then,
            x: i::Amount::CountOf(counted),
        } => match then.as_slice() {
            [i::Effect::AddMana(i::ManaAdd::Of {
                n: i::Amount::X,
                pick: i::Pick::AnyOneColor,
                within: None,
            })] => Adds::ForEach {
                each: one_of_each_color(1),
                filter: lower::counted(counted)?,
            },
            _ => return Err("a mana ability doing more where X is a count".into()),
        },
        other => return Err(format!("a mana ability that does {} first", short(other))),
    };
    for (k, e) in rest.iter().enumerate() {
        match e {
            // Read above, before the limits.
            i::Effect::SpendOnly { .. } => {}
            // "If there are no mining counters on this land, sacrifice
            // it": of the counter its cost removes.
            i::Effect::If {
                cond: i::Condition::Not(c),
                then,
                ..
            } if matches!(&**c, i::Condition::HasCounter { what, kind: Some(k) }
                    if what.quant == i::Quant::SelfRef
                        && what.filter == i::Filter::default()
                        && lower::counter(k).is_some()
                        && lower::counter(k) == ability.remove_counter)
                && matches!(then.as_slice(), [i::Effect::Sacrifice { who: i::Player::You, what }]
                    if what.quant == i::Quant::SelfRef && what.filter == i::Filter::default()) =>
            {
                ability.sacrificed_when_none = true
            }
            i::Effect::Damage {
                source: Some(source),
                n: i::Amount::N(n),
                to,
                unpreventable: false,
                excess_to: None,
            } if source.quant == i::Quant::SelfRef
                && source.filter == i::Filter::default()
                && matches!(to.as_slice(), [i::Recipient::Player(i::Player::You)]) =>
            {
                ability.damage_to_you += n
            }
            // "If you played a land this turn, add {B} instead": the mana
            // right before it, replaced.
            i::Effect::Instead {
                cond: i::Condition::DidThisTurn(e),
                then,
            } if k == 0
                && matches!(&**e, i::Event::PlaysLand { who: i::Player::You, what } if *what == i::a_land()) =>
            {
                let [i::Effect::AddMana(add)] = then.as_slice() else {
                    return Err("a mana ability doing more instead".into());
                };
                ability.played_land_instead = Some(adds(add)?);
            }
            other => return Err(format!("a mana ability that also does {}", short(other))),
        }
    }
    Ok(ability)
}

/// "Spend this mana only to cast a creature spell of the chosen type or
/// activate an ability of a creature source of the chosen type": spells
/// and the abilities of sources, each of what it names, the chosen type
/// the one its source chose. Or "Spend this mana only to cast a legendary
/// spell, and that spell can't be countered": a spell alone, the one
/// `bind` names, which the rider makes uncounterable. Or "Spend this mana
/// only to cast an instant or sorcery spell": a spell alone, never an
/// ability. Or "Spend this mana only to activate abilities": an ability
/// alone, of anything.
fn spend_only_of(
    uses: &[i::SpendUse],
    then: Option<&(i::Objects, i::Restriction)>,
    bind: &[i::Objects],
) -> Result<SpendOnly, String> {
    let refused = || "mana spent only on some other use (CR 106.6)".to_string();
    // "an instant or sorcery spell" and "instant and sorcery spells" ask
    // the same of each spell the mana pays for, to be one of the two, and
    // so does "a Dragon spell or an Omen spell", the second its filter's
    // `or`.
    let of = |o: &i::Objects, kind: Option<i::Noun>| -> Option<Spend> {
        if !matches!(o.quant, i::Quant::One | i::Quant::Plural) {
            return None;
        }
        let mut ones = Vec::new();
        let mut filter = Some(&o.filter);
        while let Some(f) = filter {
            if f.kind != kind || f.alts.is_empty() {
                return None;
            }
            let of_chosen = match f.posts.as_slice() {
                [] => false,
                [i::Post::OfChosenType] => true,
                _ => return None,
            };
            for alt in &f.alts {
                ones.push(spend_one(alt, of_chosen)?);
            }
            filter = f.or.as_deref();
        }
        Some(Spend::AnyOf(ones))
    };
    // "an ability of an artifact source" is a source in any zone (CR
    // 109.2c); "abilities of Dragons", with no noun, of a Dragon permanent
    // (CR 109.2), never a Dragon card's cycling.
    let abilities = |use_: &i::SpendUse| -> Option<SpendAbilities> {
        match use_ {
            i::SpendUse::ActivateAny => Some(SpendAbilities {
                of: Spend::Any,
                any_zone: true,
            }),
            i::SpendUse::ActivateAbilityOf(source) => match of(source, Some(i::Noun::Source)) {
                Some(of) => Some(SpendAbilities { of, any_zone: true }),
                None => of(source, None).map(|of| SpendAbilities {
                    of,
                    any_zone: false,
                }),
            },
            _ => None,
        }
    };
    match (uses, then) {
        ([i::SpendUse::Cast(spell)], None) => Ok(SpendOnly::Spells {
            of: of(spell, Some(i::Noun::Spell)).ok_or_else(refused)?,
            uncounterable: false,
        }),
        ([i::SpendUse::Cast(spell), ability], None) => Ok(SpendOnly::Both {
            spells: of(spell, Some(i::Noun::Spell)).ok_or_else(refused)?,
            abilities: abilities(ability).ok_or_else(refused)?,
        }),
        ([ability], None) => Ok(SpendOnly::Abilities(
            abilities(ability).ok_or_else(refused)?,
        )),
        // The bound spell is the one cast and the one that can't be
        // countered: "to cast [a legendary spell], and that spell …".
        (
            [i::SpendUse::Cast(i::Objects {
                quant: i::Quant::Introduced(0),
                filter: cast,
            })],
            Some((
                i::Objects {
                    quant: i::Quant::Bound(0),
                    filter: that,
                },
                i::Restriction::CantBeCountered,
            )),
        ) if *cast == i::Filter::default()
            && *that
                == (i::Filter {
                    kind: Some(i::Noun::Spell),
                    ..i::Filter::default()
                }) =>
        {
            let [spell] = bind else {
                return Err(refused());
            };
            Ok(SpendOnly::Spells {
                of: of(spell, Some(i::Noun::Spell)).ok_or_else(refused)?,
                uncounterable: true,
            })
        }
        _ => Err(refused()),
    }
}

/// One alternative of a spending restriction's filter: "creature", "non
/// creature", "legendary", "Dragon", "Dragon creature".
fn spend_one(alt: &[i::Adj], of_chosen: bool) -> Option<SpendOne> {
    let (of, subtype) = match alt {
        [i::Adj::Type(t)] => (SpendOf::Type(lower::card_type(t)?), None),
        [i::Adj::Non(t)] => (SpendOf::NotType(lower::card_type(t)?), None),
        [i::Adj::Supertype(t)] => (SpendOf::Supertype(lower::supertype(t)?), None),
        // "Dragon spells": a creature type said alone is a creature's or
        // a kindred card's (CR 205.3m), whatever its other types; "Lesson
        // spells", a spell type, an instant's or sorcery's (CR 205.3k).
        // Either reads as the type line puts it.
        [i::Adj::Subtype(s)] => (
            SpendOf::Subtype(lower::subtype(s, &std::collections::BTreeSet::new())),
            None,
        ),
        // "a Dragon creature spell": a creature type, of a creature (CR
        // 205.3m).
        [i::Adj::Subtype(s), i::Adj::Type(t)] => {
            let t = lower::card_type(t)?;
            (
                SpendOf::Type(t),
                Some(lower::subtype(s, &std::collections::BTreeSet::from([t]))),
            )
        }
        _ => return None,
    };
    Some(SpendOne {
        of,
        subtype,
        of_chosen,
    })
}

/// "Tap two untapped Elves you control": how many, and of what.
fn tap_others(o: &i::Objects) -> Result<TapOthers, String> {
    let n = match &o.quant {
        i::Quant::One => 1,
        i::Quant::N(i::Amount::N(n)) => *n,
        other => return Err(format!("a mana ability tapping {}", short(other))),
    };
    if n == 0 || n as usize > MOST_TAPPED {
        return Err(format!("a mana ability tapping {n} permanents"));
    }
    if !matches!(
        o.filter.posts.as_slice(),
        [i::Post::Controller(i::Player::You)]
    ) {
        return Err("a mana ability tapping permanents not said to be yours".into());
    }
    let mut filter = o.filter.clone();
    for alt in &mut filter.alts {
        let before = alt.len();
        alt.retain(|a| *a != i::Adj::State(i::State::Untapped));
        if alt.len() == before {
            return Err("a mana ability tapping permanents not said to be untapped".into());
        }
    }
    Ok(TapOthers {
        n,
        filter: lower::counted(&i::Objects {
            quant: i::Quant::All,
            filter,
        })?,
    })
}

pub(crate) fn adds(add: &i::ManaAdd) -> Result<Adds, String> {
    let pool = |m: &i::Mana| -> Result<ManaPool, String> {
        m.0.iter()
            .map(|s| Mana::symbol(s).ok_or_else(|| format!("adding {{{s}}}")))
            .collect::<Result<Vec<_>, _>>()
            .map(ManaPool::of)
    };
    let chosen = |m: &i::ManaAdd| {
        matches!(
            m,
            i::ManaAdd::Of {
                n: i::Amount::N(1),
                pick: i::Pick::Stated,
                within: Some(i::Palette::Chosen),
            }
        )
    };
    Ok(match add {
        m if chosen(m) => Adds::Chosen { or: Vec::new() },
        i::ManaAdd::Or(ms) if ms.iter().filter(|m| chosen(m)).count() == 1 => Adds::Chosen {
            or: ms
                .iter()
                .filter(|m| !chosen(m))
                .map(|m| match m {
                    i::ManaAdd::Symbols(m) => pool(m),
                    other => Err(format!("adding mana by {}", short(other))),
                })
                .collect::<Result<_, _>>()?,
        },
        i::ManaAdd::Symbols(m) => Adds::Options(vec![pool(m)?]),
        i::ManaAdd::Or(ms) => Adds::Options(
            ms.iter()
                .map(|m| match m {
                    i::ManaAdd::Symbols(m) => pool(m),
                    other => Err(format!("adding mana by {}", short(other))),
                })
                .collect::<Result<_, _>>()?,
        ),
        i::ManaAdd::Of {
            n: i::Amount::N(1),
            pick: pick @ (i::Pick::AnyType | i::Pick::AnyColor | i::Pick::AnyOneColor),
            within: Some(i::Palette::CouldProduce(of)),
        } if of.quant == i::Quant::One => Adds::CouldProduce {
            filter: lower::counted(&i::Objects {
                quant: i::Quant::All,
                filter: of.filter.clone(),
            })?,
            any_type: *pick == i::Pick::AnyType,
        },
        i::ManaAdd::Of {
            n: i::Amount::N(1),
            pick: i::Pick::AnyColor | i::Pick::AnyOneColor,
            within,
        } => match within {
            None => Adds::AnyColor,
            Some(i::Palette::CommanderIdentity) => Adds::CommanderIdentity,
            Some(other) => return Err(format!("mana of a color {}", short(other))),
        },
        // "Add three mana of any one color": the card's "one" is one of the
        // five colors (CR 106.1a) chosen for all of it, as many of it as it
        // says.
        i::ManaAdd::Of {
            n: i::Amount::N(n),
            pick: i::Pick::AnyOneColor,
            within: None,
        } => Adds::Options(one_of_each_color(*n)),
        // "Add five mana in any combination of colors": the five colors
        // (CR 106.1a), each any number of times, as many in all as it
        // says: 126 ways for five, so a larger count isn't listed.
        i::ManaAdd::Of {
            n: i::Amount::N(n),
            pick: i::Pick::AnyCombination,
            within: None,
        } if *n <= 5 => Adds::Options(any_combination(*n)),
        i::ManaAdd::EachTypeUnspent => Adds::EachTypeUnspent,
        other => return Err(format!("adding mana by {}", short(other))),
    })
}

/// Every way to make `n` mana of the five colors (CR 106.1a), each way
/// once whatever its order.
fn any_combination(n: u32) -> Vec<ManaPool> {
    const COLORS: [Color; 5] = [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ];
    // Each color's count, by a non-decreasing run of color indexes.
    fn from(n: u32, first: usize, run: &mut Vec<usize>, out: &mut Vec<ManaPool>) {
        if n == 0 {
            out.push(ManaPool::of(run.iter().map(|k| Mana::of_color(COLORS[*k]))));
            return;
        }
        for k in first..COLORS.len() {
            run.push(k);
            from(n - 1, k, run, out);
            run.pop();
        }
    }
    let mut out = Vec::new();
    from(n, 0, &mut Vec::new(), &mut out);
    out
}

/// `n` mana of one color, for each of the five (CR 106.1a).
fn one_of_each_color(n: u32) -> Vec<ManaPool> {
    [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ]
    .into_iter()
    .map(|c| ManaPool::of(std::iter::repeat_n(Mana::of_color(c), n as usize)))
    .collect()
}

pub(crate) fn short(node: &dyn fmt::Debug) -> String {
    let s = format!("{node:?}");
    let end = s.find(['(', '{', ' ']).unwrap_or(s.len());
    s[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cost(s: &str) -> ManaCost {
        ManaCost::parse(s).unwrap().unwrap()
    }

    /// CR 106.1b: colorless is a type of mana and no color, so converge
    /// counts none for it; two green are one color.
    #[test]
    fn colorless_mana_is_no_color() {
        let pool = ManaPool::of([Mana::Colorless, Mana::Colorless]);
        assert_eq!(pool.colors(), 0);
        let pool = ManaPool::of([Mana::Colorless, Mana::Green, Mana::Green, Mana::Blue]);
        assert_eq!(pool.colors(), 2);
    }

    /// CR 106.1a: "five mana in any combination of colors" is each way of
    /// five mana of the colors, 126, none twice; five red and two of each
    /// of two are among them.
    #[test]
    fn any_combination_of_colors_is_each_way_once() {
        let ways = any_combination(5);
        assert_eq!(ways.len(), 126);
        let mut unique = ways.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 126);
        assert!(ways.contains(&ManaPool::of([Mana::Red; 5])));
        assert!(ways.contains(&ManaPool::of([
            Mana::White,
            Mana::White,
            Mana::Green,
            Mana::Green,
            Mana::Blue
        ])));
        assert!(ways.iter().all(|p| p.total() == 5));
    }

    /// CR 107.3a, 107.4b, 202.1b: {X}s are counted apart from the rest,
    /// and a cost of only {X}s is still a mana cost, of {0} at X = 0.
    #[test]
    fn a_cost_s_xs_are_counted_apart() {
        assert_eq!(ManaCost::parse_x("{X}{X}{R}"), Ok((Some(cost("{R}")), 2)));
        assert_eq!(
            ManaCost::parse_x("{X}{X}"),
            Ok((Some(ManaCost::default()), 2))
        );
        assert_eq!(ManaCost::parse_x("{1}{G}"), Ok((Some(cost("{1}{G}")), 0)));
        assert_eq!(ManaCost::parse_x(""), Ok((None, 0)));
        assert!(ManaCost::parse_x("{Y}{G}").is_err());
    }

    /// CR 609.4b, 106.1b, 107.4c, 107.4e: spent as though any colour,
    /// each coloured symbol takes one mana of any type, a hybrid one with a
    /// colourless half and `{2/R}` too; `{C}` still takes colourless mana,
    /// and a Phyrexian symbol is kept for its life.
    #[test]
    fn mana_spent_as_any_color_pays_coloured_symbols_and_not_colourless() {
        let c = cost("{1}{C}{G}{W/U}{2/R}{C/G}{B/P}").spent_as_any_color();
        assert_eq!(c.to_string(), "{5}{C}{B/P}");
        assert!(cost("{U}{U}")
            .spent_as_any_color()
            .paid_by(&ManaPool::of([Mana::Colorless, Mana::Green])));
        assert!(!cost("{C}")
            .spent_as_any_color()
            .paid_by(&ManaPool::of([Mana::Green])));
    }

    /// CR 202.1a, 107.4b, 107.4e.
    #[test]
    fn a_cost_is_paid_by_matching_types_and_any_mana_for_generic() {
        let g = |n| ManaPool::of(std::iter::repeat_n(Mana::Green, n));
        assert!(cost("{1}{G}").paid_by(&g(2)));
        assert!(!cost("{1}{G}").paid_by(&g(3)), "exactly, nothing over");
        assert!(!cost("{G}{U}").paid_by(&g(2)));
        assert!(cost("{G/U}").paid_by(&ManaPool::of([Mana::Blue])));
        assert!(cost("{2/R}").paid_by(&g(2)));
        assert!(cost("{2/R}").paid_by(&ManaPool::of([Mana::Red])));
        assert!(!cost("{C}").paid_by(&g(1)));
        assert_eq!(ManaCost::parse("").unwrap(), None);
        assert!(ManaCost::parse("{X}{G}").is_err());
        assert!(ManaCost::parse("{G/U/P}").is_err());
        let dismember = ManaCost::parse("{1}{B/P}{B/P}").unwrap().unwrap();
        assert_eq!(dismember.to_string(), "{1}{B/P}{B/P}");
        let options: Vec<(String, u32)> = dismember
            .life_options()
            .into_iter()
            .map(|(c, l)| (c.to_string(), l))
            .collect();
        assert_eq!(
            options,
            [
                ("{1}{B/P}{B/P}".into(), 0),
                ("{1}{B/P}".into(), 2),
                ("{1}".into(), 4)
            ]
        );
        let pool = ManaPool::of([Mana::Green, Mana::Green, Mana::Red]);
        // {1}{G} from {G}{G}{R}: {G}{G} or {R}{G}.
        assert_eq!(cost("{1}{G}").payments(&pool).len(), 2);
    }
}
