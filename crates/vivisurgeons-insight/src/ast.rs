//! What an ability *is*, as far as its text says. Nothing here knows how to
//! run: an engine would interpret these, and the spike's question is only
//! whether text can be read into them without a hole.

use crate::lex::{Pt, PtPart, Signed};

/// A counter's kind: a printed `+1/+1` (CR 122.1a), or a word ("loyalty",
/// "finality", "oil"). A tree prints either as the card says it, quoted.
#[derive(Clone, PartialEq)]
pub enum CounterKind {
    Pt(Pt),
    Named(String),
    /// "that counter", "another of those counters", "a counter of that
    /// kind" after "choose a counter on target permanent" (Clockspinning):
    /// the kind of the counter chosen. Printed `Chosen`, unquoted.
    Chosen,
    /// "a +1/+1 counter or a loyalty counter" (Elspeth Conquers Death),
    /// "your choice of a trample counter or a menace counter": one counter
    /// of whichever of these kinds the player who puts it picks
    /// ([counter-choice]).
    OneOf(Vec<CounterKind>),
}

impl CounterKind {
    /// The kind as printed: "+1/+1", "-1/-1", "loyalty".
    pub fn text(&self) -> String {
        match self {
            CounterKind::Named(w) => w.clone(),
            CounterKind::Chosen => "of that kind".into(),
            CounterKind::OneOf(v) => v
                .iter()
                .map(CounterKind::text)
                .collect::<Vec<_>>()
                .join(" or "),
            CounterKind::Pt(pt) => {
                // "-0/-1" (Essence Flare, Wall of Roots): the lexer reads a
                // signed zero as 0, and Oracle gives a zero the other
                // part's sign (no "+0/-N" or "+N/-0" is printed), so the
                // kind's name says it that way ([minus-zero-counter]).
                let negative =
                    |p: PtPart| matches!(p, PtPart::N(n) if n < 0) || p == PtPart::MinusX;
                let part = |p: PtPart, other: PtPart| match (p, pt.signed) {
                    (PtPart::N(0), true) if negative(other) => "-0".into(),
                    (PtPart::N(n), true) if n < 0 => format!("-{}", -n),
                    (PtPart::N(n), true) => format!("+{n}"),
                    (PtPart::N(n), false) => n.to_string(),
                    (PtPart::X, true) => "+X".into(),
                    (PtPart::X, false) => "X".into(),
                    (PtPart::MinusX, _) => "-X".into(),
                    (PtPart::Star, _) => "*".into(),
                };
                format!(
                    "{}/{}",
                    part(pt.power, pt.toughness),
                    part(pt.toughness, pt.power)
                )
            }
        }
    }

    pub fn is(&self, word: &str) -> bool {
        matches!(self, CounterKind::Named(w) if w == word)
    }
}

impl std::fmt::Debug for CounterKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if *self == CounterKind::Chosen {
            return write!(f, "Chosen");
        }
        if let CounterKind::OneOf(v) = self {
            return write!(f, "OneOf({v:?})");
        }
        write!(f, "{:?}", self.text())
    }
}

impl From<&str> for CounterKind {
    fn from(w: &str) -> Self {
        CounterKind::Named(w.to_string())
    }
}

impl From<String> for CounterKind {
    fn from(w: String) -> Self {
        CounterKind::Named(w)
    }
}

/// The card a meld makes (CR 701.42).
#[derive(Clone, Debug, PartialEq)]
pub enum MeldInto {
    /// "meld them into Hanweir, the Writhing Township".
    Named(String),
    /// "meld them into ~, Gaea Incarnate": the melded card's name is this
    /// card's short name (CR 201.5c) and then this, so renaming the card
    /// renames it too and the tree stays the same.
    ShortNameAnd(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ability {
    /// What is fixed as the ability is put on the stack or triggers,
    /// which a reference in `ability` names by `Quant::Bound`: targets
    /// (CR 601.2c), the trigger event's objects, what a cost names (CR
    /// 601.2h), a static's objects. `bind[0]` is the outermost
    /// ([binders]).
    Let {
        bind: Vec<Objects>,
        ability: Box<Ability>,
    },
    /// "When this creature enters, it deals X damage divided as you choose
    /// among up to X target creatures, where X is its power" (Ravenous
    /// Gigantotherium): an X that counts the ability's targets, so it is
    /// fixed as the ability is put on the stack (CR 601.2c) and stands
    /// around the `Let` that binds them ([where-x-binds]). Only the count
    /// is fixed: X is the text's definition, read again wherever an effect
    /// says it as the ability resolves (CR 107.3c, "the value of X may
    /// change while that spell or ability is on the stack"; Prismabasher's
    /// +X/+X). Not an X in a
    /// target's filter ("target creature card with mana value X or less"):
    /// that is checked again as the ability resolves, with X's value then.
    Where {
        x: Amount,
        ability: Box<Ability>,
    },
    Keywords(Vec<Keyword>),
    /// "Equip {4}. This ability costs {1} less to activate for each color
    /// of the creature it targets": an activated keyword ability (equip,
    /// CR 702.6a) and the rules its own line adds to it, of which "this
    /// ability" is that keyword's ability.
    KeywordLimits {
        keyword: Keyword,
        limits: Vec<Limit>,
    },
    Activated {
        cost: Vec<Cost>,
        effect: Vec<Effect>,
        limits: Vec<Limit>,
    },
    Loyalty {
        change: Signed,
        effect: Vec<Effect>,
    },
    Triggered {
        trigger: Trigger,
        effect: Vec<Effect>,
        limits: Vec<Limit>,
    },
    Static(Vec<Static>),
    /// "If this card is in your opening hand, you may begin the game with it
    /// on the battlefield", "You may reveal this card from your opening
    /// hand. If you do, …": an action taken with the card from the opening
    /// hand once the mulligan process is complete, before the first turn
    /// (CR 103.6). No cost, no stack, no continuous effect: neither a
    /// static ability nor an effect ([opening-hand]).
    OpeningHandAction(OpeningHandAction),
    Spell(Vec<Effect>),
    /// A spree mode: "+ {1} — Copy target instant spell …", the cost added
    /// for choosing it.
    Spree {
        cost: Mana,
        effect: Vec<Effect>,
    },
    /// "Choose up to five {P} worth of modes. You may choose the same mode
    /// more than once.": any number of the `PawprintMode` lines may be
    /// chosen, the same one again too, while their pawprints total at most
    /// this many (CR 700.2i, 700.2d). Only the repeatable form is read: no
    /// card prints the instruction without the second sentence.
    PawprintWorth(u32),
    /// "{P}{P} — Choose an artifact or creature you control. …": a mode
    /// of a pawprint spell, worth `pawprints` of its budget (CR 700.2i);
    /// not a cost, which a spree mode's is ([pawprint-modes]).
    PawprintMode {
        pawprints: u32,
        effect: Vec<Effect>,
    },
    LevelHeader {
        from: u32,
        to: Option<u32>,
    },
    LevelPt(Pt),
    Chapter {
        chapters: Vec<u32>,
        effect: Vec<Effect>,
    },
    /// "12+ | {G}, {T}: Add {G} …": a station threshold, the ability on only
    /// while the permanent has that many charge counters.
    Station {
        at_least: u32,
        ability: Box<Ability>,
    },
    /// "1—14 | …", "15+ | …", "20 | …": a row of the results table of the
    /// die rolled before it, done if the result is from `from` to `to`
    /// (`None`: no upper end) (CR 706.3a).
    DieRow {
        from: u32,
        to: Option<u32>,
        effect: Vec<Effect>,
    },
    /// "∞ — …": an ability on only once its permanent is harnessed.
    Harnessed(Box<Ability>),
    /// "Exhaust — {3}: …", "Max speed — …": a keyword that adds rules to
    /// the ability after its dash, where an ability word adds none.
    KeywordOn {
        keyword: Prefix,
        ability: Box<Ability>,
    },
    /// "To solve — You control three or more artifacts.": CR 720.3a, "At
    /// the beginning of your end step, if [condition] and this Case is not
    /// solved, this Case becomes solved."
    ToSolve(Condition),
    /// An ability word or a flavour word: a label with no rules meaning.
    Labelled {
        label: String,
        ability: Box<Ability>,
    },
    /// "Tiered", then its modes, each with the additional cost paid for
    /// choosing it (CR 702.183): one mode is chosen.
    Tiered(Vec<TieredMode>),
    /// "As this enchantment enters, choose Khans or Dragons. • Khans — … •
    /// Dragons — …": the permanent has the ability whose anchor word was
    /// chosen as it entered (CR 614.12c), each linked to the choice.
    Anchored {
        what: Objects,
        options: Vec<AnchoredAbility>,
    },
}

/// "Khans — At the beginning of combat on your turn, …": an anchor word,
/// a name with no rules meaning but the choice, and the ability it gives.
#[derive(Clone, Debug, PartialEq)]
pub struct AnchoredAbility {
    pub word: String,
    pub ability: Box<Ability>,
}

/// The keywords written before a dash and an ability, each adding rules to
/// it. Exhaust, power-up, boast and forecast are said only of activated
/// abilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefix {
    /// The ability, as long as its controller's speed is 4 (CR 702.178a).
    MaxSpeed,
    /// Activate only once; it costs the permanent's mana cost less if the
    /// permanent entered this turn (CR 702.193a).
    PowerUp,
    /// Activate only once (CR 702.177a).
    Exhaust,
    /// Activate only if this creature attacked this turn and only once each
    /// turn (CR 702.142a).
    Boast,
    /// Activate only from its owner's hand, during their upkeep, once each
    /// turn (CR 702.57a–b).
    Forecast,
    /// The ability, only while this Case is solved (CR 702.169).
    Solved,
}

/// "• Fira — {2} — ~ deals 2 damage to each creature.": a flavour label,
/// the mode's additional cost, and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct TieredMode {
    pub label: String,
    pub cost: Mana,
    pub effect: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keyword {
    pub name: String,
    pub param: Option<KeywordParam>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum KeywordParam {
    Cost(Vec<Cost>),
    N(Amount),
    /// Protection from, enchant, landwalk's land, affinity for.
    Objects(Box<Objects>),
    Colors(Vec<Color>),
    /// "protection from each color that's not in your commander's color identity".
    ColorsNotIn(Palette),
    /// "protection from the color of your choice", "… the chosen color",
    /// "hexproof from each of its colors" (`ColorsOf(Itself)`, each
    /// object's own, [from-its-colors]): from each color of the palette.
    Color(Palette),
    /// "protection from that player", "… the chosen player": CR 702.16k,
    /// from everything that player controls, and owns but no one else
    /// controls ([protection-from-player]).
    Player(Player),
    /// "Gift a card": what the promised opponent gets.
    Gift(Gift),

    /// "Splice onto Arcane {1}{R}": the spells it splices onto, and its cost.
    Splice {
        onto: Filter,
        cost: Vec<Cost>,
    },
    /// "Equip legendary creature {3}": what it may be attached to, and the
    /// cost.
    CostFor {
        what: Box<Objects>,
        cost: Vec<Cost>,
    },
    /// "Suspend 3—{1}{U}{U}", "Impending 5—{1}{B}": a number and a cost.
    NCost {
        n: Amount,
        cost: Vec<Cost>,
    },
    /// "Partner with Shabraz, the Skyshark": the one card it partners with
    /// (CR 702.124j), by name.
    PartnerWith(String),
    /// "Kicker {G} and/or {1}{U}": two costs, either or both paid.
    EitherOrBoth(Vec<Mana>),
    /// "Companion — Each creature card in your starting deck is …": the
    /// deckbuilding condition (CR 702.139).
    Condition(Box<Condition>),
    /// "Prototype {1}{U}{U} — 2/1": the mana cost, power and toughness the
    /// card has when cast prototyped (CR 702.160a, 719) ([prototype]).
    Prototype {
        cost: Mana,
        pt: Pt,
    },
    /// "Partner—Survivors": which "partner—[text]" ability, one of the four
    /// CR 702.124i names ([partner-text]).
    PartnerText(PartnerText),
    /// "Devour land 3": the permanents it may sacrifice as it enters, and
    /// the counters for each (CR 702.82c) ([devour-quality]). Plain
    /// "Devour 2" is `N`, creatures by CR 702.82a.
    QualityN {
        quality: Filter,
        n: Amount,
    },
}

/// The "partner—[text]" abilities (CR 702.124i): two commanders may each
/// have the same one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PartnerText {
    CharacterSelect,
    FatherAndSon,
    FriendsForever,
    Survivors,
}

impl PartnerText {
    /// As printed after "Partner—".
    pub fn text(self) -> &'static str {
        match self {
            PartnerText::CharacterSelect => "character select",
            PartnerText::FatherAndSon => "father & son",
            PartnerText::FriendsForever => "friends forever",
            PartnerText::Survivors => "survivors",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Gift {
    /// They draw a card.
    Card,
    ExtraTurn,
    /// "a tapped Fish", "a Food": a predefined or named token.
    Token {
        tapped: bool,
        named: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cost {
    Mana(Mana),
    /// "pay any amount of mana" (Karn, Living Legacy): mana of any kind,
    /// as much as the amount says; "that many" after it is the amount paid.
    AmountOfMana(Amount),
    Tap,
    Untap,
    Sacrifice(Objects),
    Discard(Objects),
    PayLife(Amount),
    Exile(Objects),
    RemoveCounters {
        n: Amount,
        kind: CounterKind,
        from: Objects,
    },
    /// "Remove all charge counters from this artifact" (Geometric Nexus):
    /// every counter of the kind, however many are there.
    RemoveAllCountersOf {
        kind: CounterKind,
        from: Objects,
    },
    PutCounters {
        n: Amount,
        kind: CounterKind,
        on: Objects,
    },
    /// "Ward—Get five poison counters" (The Serpent Society): the payer
    /// gets that many counters of the kind ([cost-get-counters]).
    GetCounters {
        n: Amount,
        kind: CounterKind,
    },
    TapUntapped(Objects),
    ReturnToHand(Objects),
    Energy(u32),
    Reveal(Objects),
    Mill(Amount),
    /// "Exert this land": it won't untap during its controller's next untap step.
    Exert(Objects),
    /// "the card's mana cost", as part of a cost built from it.
    ManaCostOf(Objects),
    /// "its mana cost reduced by {2}" (Dream Devourer's foretell cost): the
    /// card's mana cost less that much generic mana (CR 118.7a), never
    /// below its colored part ([keyword-cost-reduced]).
    ManaCostLess {
        of: Objects,
        less: Mana,
    },
    /// "sacrifice an artifact or discard a card": the payer picks one.
    OneOf(Vec<Cost>),
    /// "Discard your hand".
    DiscardHand,
    /// "Pay X {E}", "pay any amount of {E}".
    PayEnergy(Amount),
    /// "{1} for each card in your hand", said after "pays": the mana once
    /// for each object counted as it is paid; after a fixed amount, "plus an
    /// additional {2} for each …".
    ManaPer {
        mana: Mana,
        per: Objects,
    },
    /// "you may choose a creature type and behold two creatures of that
    /// type" (Celestial Reunion): a choice made as the cost is paid (CR
    /// 601.2f), which "that type" and "the chosen type" read ([choose-as-cost]).
    Choose(Choice),
    /// "Pay six {C}".
    ManaTimes {
        n: Amount,
        mana: Mana,
    },
    /// "pay {2}{R} any number of times", "pay {G} up to three times": the
    /// payer picks how many times to pay `cost`, at most `max` when given,
    /// none being the choice not to pay (Tranquil Frillback's ruling: "you
    /// may pay {G}, {G}{G}, {G}{G}{G}, or choose not to pay"). "that many"
    /// after it is the number of times paid ([pay-repeatedly]).
    Repeatedly {
        cost: Vec<Cost>,
        max: Option<u32>,
    },
    /// A keyword action paid as a cost: "Collect evidence 6", "blight 1".
    Action {
        name: String,
        n: Amount,
    },
    /// "Waterbend {8}": a keyword action with a mana cost, paid as one.
    ActionMana {
        name: String,
        mana: Mana,
    },
    /// "Remove ten oil counters from among permanents you control": split
    /// as the payer likes among them.
    RemoveCountersAmong {
        n: Amount,
        kind: CounterKind,
        among: Objects,
    },
    /// "Kicker—Forage": a keyword action with no number, paid as a cost.
    ActionAlone(String),
    /// "Splice onto Arcane—An opponent gains 5 life": a cost paid by
    /// another player gaining life.
    PlayerGainsLife {
        who: Player,
        n: Amount,
    },
    /// "Remove a counter from this creature": of any kind, as the payer
    /// picks.
    RemoveAnyCounters {
        n: Amount,
        from: Objects,
    },
    /// "Remove three counters from among creatures you control" (Tayam,
    /// Luminous Enigma): of any kinds, split among them as the payer picks
    /// ([remove-any-counters-among]).
    RemoveAnyCountersAmong {
        n: Amount,
        among: Objects,
    },
    /// "behold a Goblin": a keyword action done to objects, as a cost.
    ActionOn {
        name: String,
        what: Objects,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mana(pub Vec<String>);

/// What an ability's own text says about using it, after the effect.
#[derive(Clone, Debug, PartialEq)]
pub enum Limit {
    SorcerySpeed,
    /// "Activate only once each turn", "This ability triggers only once
    /// each turn", "… only twice each turn" (Nadu, Winged Wisdom's granted
    /// trigger): at most this many times in one turn.
    TimesPerTurn(u32),
    OnlyDuringYourTurn,
    OnlyIf(Condition),
    /// "This ability costs {1} less to activate for each …", "… if you
    /// control a creature with a +1/+1 counter on it", "This ability costs
    /// {X} less to activate, where X is …".
    CostChange {
        by: Mana,
        less: bool,
        /// How many times `by` applies ("for each creature card in your
        /// graveyard": `CountOf`; "for each basic land type among lands you
        /// control"), or, when `by` is {X}, what X is.
        per: Option<Amount>,
        cond: Option<Condition>,
    },
    /// "Activate only as an instant": no earlier than an instant could be
    /// cast, which a mana ability otherwise ignores.
    InstantSpeed,
    /// "Spend only mana of the chosen color to activate this ability."
    SpendOnlyManaOf(Palette),
    /// "Do this only once each turn": the optional part of a triggered
    /// ability, which may trigger more often than that.
    DoOnlyOncePerTurn,
    /// "Activate only once.": once for as long as the object stays the
    /// same object.
    Once,
    /// "Activate only during your upkeep."
    OnlyDuringYourUpkeep,
    /// "X can't be 0.", "X can't be greater than …": a bound on the value
    /// the controller chooses for X (CR 107.3a).
    X(XLimit),
    /// "This ability can't be copied."
    CantBeCopied,
    /// "Any player may activate this ability": not only its controller
    /// (CR 602.2), and the player who activates it controls it (CR
    /// 602.2a). Activation limits after it ("but only as a sorcery") follow
    /// it in the list.
    AnyPlayerMayActivate,
}

/// Which mana may be spent to cast a spell ([cast-spending]).
#[derive(Clone, Debug, PartialEq)]
pub enum CastMana {
    /// "You can't spend mana to cast this spell": none; the cost is paid
    /// some other way (convoke, delve).
    None,
    /// "Spend only mana produced by basic lands to cast this spell".
    ProducedBy(Objects),
}

/// A bound on a chosen X (CR 107.3a).
#[derive(Clone, Debug, PartialEq)]
pub enum XLimit {
    /// "X can't be 0."
    NotZero,
    /// "X can't be greater than the number of players in the game."
    AtMost(Amount),
}

#[derive(Clone, Debug, PartialEq)]
pub enum SpendUse {
    Cast(Objects),
    ActivateAbilityOf(Objects),
    /// "to activate abilities": of any object.
    ActivateAny,
    /// "When you spend this mana to cast a spell or activate an ability,
    /// copy that spell or ability" (Sunken Palace): the one spell or
    /// ability the mana is spent on, an object of kind `SpellOrAbility`,
    /// so a delayed trigger binds whichever it was ([delayed-binds-event]).
    CastOrActivate(Objects),
    /// "on costs that contain {X}": any cost with an {X} in it, a spell's
    /// or an ability's (CR 107.3).
    CostsWithX,
    /// "This mana can't be spent to pay generic mana costs" (Jegantha, the
    /// Wellspring): the generic part of any cost (CR 107.4b).
    GenericCosts,
    /// "to activate an equip ability", "activate equip abilities" (Freya
    /// Crescent): the keyword's activated ability, of any object (CR 702.6a)
    /// ([spend-special-uses]). The keyword's kind is the `AbilityKind` an
    /// object filter's "equip abilities" reads, so the two can't disagree.
    ActivateKeyword(AbilityKind),
    /// "to pay cumulative upkeep costs" (Adarkar Unicorn): the cost a
    /// cumulative upkeep trigger asks for (CR 702.24a).
    CumulativeUpkeep,
    /// "to turn permanents face up" (Overgrown Zealot): the cost of the
    /// special action that turns these face up (CR 116.2b, 702.37e).
    TurnFaceUp(Objects),
    /// "to foretell a card from your hand" (Karfell Harbinger): the {2} of
    /// foretell's special action, for these cards (CR 116.2h, 702.143a).
    Foretell(Objects),
}

/// A die result's parity: "each odd result", "each even result".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    Odd,
    Even,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Amount {
    /// "your starting life total" (CR 119.1).
    StartingLifeTotal(Player),
    /// "the minimum deck size" (CR 100.2a): 60 in constructed play, which
    /// a companion condition counts from.
    MinimumDeckSize,
    /// "with mana value 4, 5, or 6", "2 or 3": any one of the values, in a
    /// comparison for equality.
    AnyOf(Vec<Amount>),
    N(u32),
    X,
    ThatMany,
    CountOf(Box<Objects>),
    /// "the number of nontoken creatures you had enter the battlefield under
    /// your control this turn" (Gyome), "for each land that entered the
    /// battlefield under your control this turn": how many objects that
    /// were `what` as they entered entered under `under`'s control this turn,
    /// counted by the entries, so one that has since left the battlefield,
    /// stopped being `what` or changed control still counts (the Scryfall
    /// rulings on Gyome and Hobgoblin Bandit Lord) ([entries-this-turn]).
    /// `what` holds no `Post::EnteredUnderThisTurn`, which is the filter of
    /// a permanent now on the battlefield.
    EntriesThisTurn {
        what: Box<Objects>,
        under: Player,
    },
    PowerOf(Box<Objects>),
    ToughnessOf(Box<Objects>),
    ManaValueOf(Box<Objects>),
    LifeLost,
    /// "the damage dealt this way", "that damage": what an earlier event dealt.
    Damage,
    /// "the amount of excess damage dealt to that creature this way"
    /// (Goblin Negotiation), "that excess damage" after "If excess damage
    /// was dealt this way": what the ability's damage dealt beyond lethal
    /// damage, loyalty or defense (CR 120.4a, 120.10), to the permanent
    /// said, if one is ([excess-damage]).
    ExcessDamage(Option<Box<Objects>>),
    /// "triple that damage".
    Thrice(Box<Amount>),
    /// "the amount of mana spent to cast this creature".
    ManaSpentToCast(Box<Objects>),
    /// "the amount of {S} spent to cast this spell": the mana spent to cast it
    /// that a snow source produced (CR 107.4h).
    SnowManaSpentToCast(Box<Objects>),
    /// "the number of times it's been cast from the command zone this game".
    TimesCastFrom {
        what: Box<Objects>,
        zone: Zone,
    },
    /// "each time you've cast your commander from the command zone this
    /// game": the casts that player made of such objects from that zone.
    /// "a commander" counts any commander that player cast, theirs or not.
    TimesCast {
        who: Player,
        what: Box<Objects>,
        zone: Zone,
    },
    /// "you've cycled a card named ~ four or more times this game"
    /// (Yidaro): how many times the event has happened this game.
    TimesThisGame(Box<Event>),
    /// "the number of cards put into their graveyard from anywhere this
    /// turn" (Fraying Sanity): how many objects the event moved this turn,
    /// counted by the moves, so a card that has since left still counts
    /// ([moved-this-turn]).
    MovedThisTurn(Box<Event>),
    /// "an opponent lost 2 or more life this turn".
    LifeLostThisTurn(Player),
    /// "the amount of life you gained this turn".
    LifeGainedThisTurn(Player),
    /// "the number of cards you've drawn this turn".
    CardsDrawnThisTurn(Player),
    /// "the number of differently named lands you control": how many names
    /// among them.
    DifferentlyNamed(Box<Objects>),
    /// "an opponent was dealt 7 or more damage this turn".
    DamageDealtThisTurn(Player),
    /// "each 1 damage prevented this way".
    DamagePrevented,
    /// "the amount of unspent mana you have" (Glissa Sunseeker), "for each
    /// unspent green mana you have" (Omnath, Locus of Mana): the mana in
    /// that player's pool (CR 106.4), of one color when `color` is set
    /// ([unspent-mana-becomes]).
    UnspentMana {
        who: Player,
        color: Option<Color>,
    },
    /// "each odd result": the results of the dice just rolled that are odd
    /// (or even), one per die (CR 706.2: the result after modifiers).
    RolledResults(Parity),
    /// "each evidence vote": the votes cast for that choice (CR 701.38), one
    /// per vote.
    Votes(String),
    /// "each time it has attacked this turn".
    TimesAttackedThisTurn(Box<Objects>),
    /// "up to two": the player picks any number to that bound.
    UpTo(Box<Amount>),
    Twice(Box<Amount>),
    /// "that many plus one".
    Plus(Box<Amount>, u32),
    /// "X cards plus an additional card for each time they've cast a
    /// commander from the command zone this game": the first amount, and
    /// one more for each the second counts.
    PlusEach(Box<Amount>, Box<Amount>),
    /// "the greatest power among creatures you control".
    Greatest {
        stat: Stat,
        among: Box<Objects>,
    },
    /// "the least power among creatures on the battlefield".
    Least {
        stat: Stat,
        among: Box<Objects>,
    },
    /// "the number of lands controlled by the player who controls the
    /// fewest" (Balance): the least, over the players, of how many of
    /// these objects there are, each player in turn being `That` in their
    /// filter ([fewest-of-any-player]).
    FewestOfAnyPlayer(Box<Objects>),
    /// "your devotion to black".
    Devotion {
        who: Player,
        to: Palette,
    },
    /// "the number of colors in your commander's color identity".
    NumberOfColors(Box<Palette>),
    /// "the greatest number of cards a player discarded this way".
    GreatestDiscardedThisWay,
    /// "for each time it was kicked".
    TimesKicked,
    /// "the total power of creatures you control".
    Total {
        stat: Stat,
        of: Box<Objects>,
    },
    /// "one or two": any number from the first to the second.
    Between(u32, u32),
    /// "two additional cards": more than the rules would give anyway.
    Additional(Box<Amount>),
    /// "its base power": power before any effect changes it.
    BasePowerOf(Box<Objects>),
    /// "four or more card types among cards in your graveyard".
    NumberOfCardTypes(Box<Objects>),
    /// "the number of creature types among non-Borg creatures you control"
    /// (Starfleet Academy): how many distinct creature types the objects
    /// have between them, each type counted once ([creature-types-among]).
    NumberOfCreatureTypes(Box<Objects>),
    /// "the number of different mana values among cards in your graveyard"
    /// (All-Seeing Arbiter): how many distinct values of the stat the
    /// objects have between them ([different-values-among]).
    DifferentValuesAmong {
        stat: Stat,
        among: Box<Objects>,
    },
    /// "there are nine or more lands with different names among the basic,
    /// Sphere, and Locus lands you control" (Monument to Perfection): how
    /// many distinct names the objects have between them
    /// ([different-names-among]).
    DifferentNamesAmong(Box<Objects>),
    /// "the result" of a die rolled before.
    DieResult,
    /// "that damage": the damage an event the trigger or replacement names
    /// dealt, where "the damage dealt this way" is this ability's own.
    ThatDamage,
    /// "your life total".
    LifeTotal(Player),
    /// "the number of basic land types among lands you control": domain.
    NumberOfBasicLandTypes(Box<Objects>),
    /// "for each creature in your party": the number of creatures in that
    /// player's party, up to one each Cleric, Rogue, Warrior and Wizard
    /// they control, 0 to 4 (CR 700.8, 700.8a) ([party]).
    PartySize(Player),
    /// "the number of colors of mana spent to cast this spell": converge.
    ColorsOfManaSpentToCast(Box<Objects>),
    /// "half X, rounded down", "the top half of their library, rounded up".
    Half {
        of: Box<Amount>,
        round_up: bool,
    },
    /// "a third of their life, rounded up".
    Third {
        of: Box<Amount>,
        round_up: bool,
    },
    /// "less than or equal to half your starting life total": compared
    /// exactly, so not rounded (CR 107.1a rounds only a number the
    /// effect generates).
    HalfUnrounded(Box<Amount>),
    /// "any amount of life": as much as the payer picks.
    AnyAmount,
    /// "the amount of {E} paid this way".
    EnergyPaidThisWay,
    /// "that number plus 1": the number the sentence just named.
    ThatNumber,
    /// "if you have fewer than seven cards in hand, draw cards equal to the
    /// difference": how far apart the two sides of the comparison the
    /// condition before it tested are ([the-difference]).
    TheDifference,
    /// "three minus X", "that many minus one".
    Minus(Box<Amount>, Box<Amount>),
    /// "the number of creatures you control plus the number of
    /// planeswalkers you control": the two counts added ([measure-plus]).
    Sum(Box<Amount>, Box<Amount>),
    /// "the difference between its power and toughness" (Doran, Besieged
    /// by Time): the larger of the two less the smaller, never below zero
    /// ([difference-between]). `TheDifference` is the condition's two
    /// sides, named by the condition; `Minus` subtracts in order.
    Difference(Box<Amount>, Box<Amount>),
    /// How many different players and objects the spell targets, as chosen
    /// when it is cast (CR 601.2c; Hinata's ruling: one creature targeted
    /// twice counts once); Strive's "for each target beyond the first" is
    /// this minus one ([targets-beyond-the-first]).
    NumberOfTargets(Box<Objects>),
    /// "for every seven cards in your graveyard": the count, divided by n
    /// and rounded down.
    Every {
        n: u32,
        of: Box<Objects>,
    },
    /// "your speed": 0 for a player with none (CR 702.179f).
    Speed(Player),
    /// "Whenever you cast a spell with {X} in its mana cost, put X +1/+1
    /// counters on ~": the X of that object's mana cost (CR 107.3e), not
    /// one this ability's controller chooses (CR 107.3f).
    XOf(Box<Objects>),
    /// "When this creature is turned face up, all creatures get -X/-X"
    /// (Bane of the Living, Morph {X}{B}{B}): the X chosen for the morph or
    /// disguise cost paid to turn this permanent face up (CR 107.3d; Gatherer
    /// ruling 2004-10-04), not one the controller chooses again.
    XTurnedFaceUp,
}

/// A set of subtypes a choice is made from (CR 205.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubtypeSet {
    /// Plains, Island, Swamp, Mountain and Forest (CR 305.6).
    BasicLand,
    /// The creature types (CR 205.3m).
    Creature,
}

/// A set of colors a rule draws from, named by what decides it.
#[derive(Clone, Debug, PartialEq)]
pub enum Palette {
    Listed(Vec<Color>),
    /// "the chosen color": the one an "as ~ enters, choose a color" named.
    Chosen,
    /// "that color": the color an earlier clause named, as the color of
    /// each pass of a "for each color" or the one a trigger mentioned.
    That,
    CommanderIdentity,
    /// "the exiled card's colors", "among legendary creatures you control".
    ColorsOf(Box<Objects>),
    /// "that a land an opponent controls could produce".
    CouldProduce(Box<Objects>),
    /// "the color of your choice": one color, picked as the effect happens.
    ChoiceOf(Player),
    /// "any type that land produced": what an earlier tap made.
    Produced(Box<Objects>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    White,
    Blue,
    Black,
    Red,
    Green,
    Colorless,
    Multicolored,
    Monocolored,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Player {
    You,
    Target,
    TargetOpponent,
    Each,
    EachOpponent,
    EachOtherPlayer,
    AnOpponent,
    /// "a player"; the payer of "unless any player pays {1}" (Rhystic
    /// Cave), where each player in turn order may pay and one payment is
    /// enough ([unless-any-player]).
    APlayer,
    /// "another player" (Firemane Commando): any player but you.
    Another,
    /// "if that opponent has more life than another of your opponents"
    /// (Breena, the Demagogue): one of your opponents other than the player
    /// named, any one of them.
    AnotherOpponentThan(Box<Player>),
    /// "each of that player's opponents" (Standstill, Heartwood
    /// Storyteller): every opponent of the player named, each acting
    /// on their own, so the player named is never one of them
    /// ([opponents-of]).
    EachOpponentOf(Box<Player>),
    That,
    DefendingPlayer,
    ControllerOf(Box<Objects>),
    OwnerOf(Box<Objects>),
    Chosen,
    Active,
    /// "you and target opponent each": every one of these players.
    EachOf(Vec<Player>),
    /// "enchanted player": the one a Curse is attached to.
    Enchanted,
    /// "each opponent attacking that player".
    Attacking {
        who: Box<Player>,
        attacked: Box<Player>,
    },
    /// "that attacking player": the player whose attack the trigger saw,
    /// where "that opponent" is the one attacked (Combat Calligrapher).
    AttackingPlayer,
    /// "up to one target player": a target the controller may leave unchosen.
    UpToOneTarget,
    /// "any number of target players' graveyards".
    AnyNumberOfTarget,
    /// "Any number of target opponents each sacrifice a creature …" (Will of
    /// the Abzan).
    AnyNumberOfTargetOpponents,
    /// "two target players each draw a card", "up to two target players each
    /// manifest two cards from their hands" (Kozilek, the Broken Reality):
    /// that many target players, or up to that many, each doing it.
    NTarget {
        n: u32,
        up_to: bool,
    },
    /// "that player or that planeswalker's controller": whichever one the
    /// earlier choice made it.
    OneOf(Vec<Player>),
    /// "target player who was dealt combat damage by ~ this turn", "each
    /// opponent who attacked you … this turn": the players `who` names, those
    /// of them each post holds of. "Each player who can't" and "each player
    /// who doesn't" as a subject are this with `Post::WhoCant` or
    /// `Post::WhoDoesnt` ([who-doesnt]).
    Who {
        who: Box<Player>,
        posts: Vec<Post>,
    },
    /// "Those players" after "For each permanent destroyed this way, its
    /// controller …": every player the loop before named, all at once.
    Those(Box<Player>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Objects {
    pub quant: Quant,
    pub filter: Filter,
}

/// The card itself (`Quant::SelfRef`), the one way the grammar builds it.
pub fn self_ref() -> Objects {
    self_ref_in(Vec::new())
}

/// The card itself where the text says which zone it is in: "return this
/// card from your graveyard to your hand". The zone is no descriptor (CR
/// 700.7 is about the noun), so it stays; whether it belongs on the
/// effect rather than the object is open ([self-reference]).
pub fn self_ref_in(zone: Vec<Post>) -> Objects {
    Objects {
        quant: Quant::SelfRef,
        filter: Filter {
            posts: zone,
            ..Filter::default()
        },
    }
}

/// How a Rulebreaker names the deck it changes. All three mean the deck
/// this card is the commander of; the tree keeps which was printed so it
/// can be said again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommanderSaid {
    /// "A deck with this commander …"
    ThisCommander,
    /// "A deck with ~ as commander …"
    NameAsCommander,
    /// "If ~ is your commander, …"
    IfNameIsYourCommander,
}

/// One rule of deck construction a Rulebreaker changes.
#[derive(Clone, Debug, PartialEq)]
pub enum DeckRule {
    /// "Aura cards of any color identity", "any basic land cards": cards
    /// the filter matches may be in the deck whatever their color identity
    /// and whatever mana they could produce, an exception to CR 903.5c and
    /// 903.5d.
    AnyIdentity {
        cards: Filter,
        said: AnyIdentitySaid,
    },
    /// "the color identity of instant and sorcery cards in your deck can
    /// include one color of your choice not in your commander's color
    /// identity": CR 903.5c checks the cards the filter matches against
    /// the commander's identity and one more colour. It is chosen once, so
    /// every card it lets in shares the colour.
    OneMoreColor { cards: Filter },
    /// "has no maximum deck size": CR 903.5a's exactly 100 cards becomes
    /// at least 100.
    NoMaximumSize,
}

/// The words a [`DeckRule::AnyIdentity`] was printed in, which mean the
/// same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnyIdentitySaid {
    /// "can have Aura cards of any color identity"
    OfAnyColorIdentity,
    /// "can have any basic land cards"
    Any,
    /// "you may include instant and sorcery cards of any color in your
    /// deck regardless of color identity"
    IncludeOfAnyColor,
    /// "you may include all artifacts and enchantments in your deck
    /// regardless of color identity"
    IncludeAll,
}

/// Where a conditional's own clause ("if …", "for each …") is said: before
/// the effects it governs or after them. Reading order, which a reference
/// back counts in, follows it ([backref]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClauseOrder {
    Leading,
    Trailing,
}

/// What "other" in "other target" excludes ([other-target]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OtherThan {
    /// The object the ability is of: no target before it in the ability
    /// could be one of these (Alharu's enters trigger, Kinetic Ooze's
    /// creatures after an artifact or enchantment).
    Source,
    /// Every target the ability chose before it that could be one of these:
    /// without "other" one object could be chosen for each "target" (CR
    /// 115.3); with it, not (Arm the Cathars' and Rally Maneuver's rulings).
    /// In a modal ability, only the targets said before it in its own mode
    /// (Special Move's Foot Toss, [mode-scope]).
    EarlierTargets,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Quant {
    Target {
        n: Amount,
        up_to: bool,
    },
    /// "any target", "any number of targets", "up to two targets": targets
    /// that may each be a creature, player, planeswalker or battle (CR
    /// 115.4); `up_to` as `Target`'s.
    AnyTarget {
        n: Amount,
        up_to: bool,
    },
    /// "any other target": a creature, player, planeswalker or battle other
    /// than the object the sentence named before it (its source, or an
    /// earlier target): `than` says which, as `OtherTarget`'s does
    /// ([any-other-target]). "each of up to two other targets" (Drakuseth)
    /// is `n: N(2), up_to: true`; `n` and `up_to` as `AnyTarget`'s.
    AnyOtherTarget {
        n: Amount,
        up_to: bool,
        than: OtherThan,
    },
    Each,
    All,
    One,
    N(Amount),
    /// "the top card of each player's library": that many from each
    /// player's zone, so as many sets as there are players.
    NFromEach(Amount),
    /// "each player may search their library for up to two basic land
    /// cards" (Veteran Explorer): up to that many from each player's own
    /// zone, each player's own choice of how many ([n-from-each]).
    UpToFromEach(Amount),
    /// "Each player chooses any number of creatures they control with
    /// total power 4 or less" (Slaughter the Strong): any number from each
    /// player's own, each with their own total ([n-from-each]).
    AnyNumberFromEach,
    /// "For each of those permanents, you may search your library for a
    /// card with the same name as that permanent" (Clarion Ultimatum): one
    /// object for each object of the set, each with that object's name, so
    /// up to two Archangels for two chosen Archangels. Only a `Search`'s
    /// `what`, which finds them all in one search, as the ruling says ("You
    /// make just one search") ([search-by-names]).
    OneNamedAsEach(Box<Objects>),
    AnyNumber,
    /// "any number of target creatures": as many targets as the player
    /// picks, with no bound, where "up to X target" has one.
    AnyNumberOfTarget,
    /// "you control a prime number of lands" (Zimone, All-Questioning): as
    /// many as some prime, 2, 3, 5, 7 ….
    PrimeNumber,
    /// "the last creature card exiled with it" (Duplicant): of the objects
    /// the filter names, the one that became one most recently (its
    /// ruling: the exiled card with the latest timestamp).
    Last,
    /// "any number of other target creatures" (Kinetic Ooze): as many as the
    /// player picks, each other than this object.
    AnyNumberOfOtherTarget,
    UpTo(Amount),
    /// "another creature": one object other than the card itself. Where the text means other than some other
    /// object (the trigger's, a clause's target, each of a set in turn) the
    /// tree says `One` with `Adj::OtherThan(that object)` instead
    /// ([other-than-trigger], [other-than-subject], [other-than-named-before]).
    Another,
    /// "up to one other target creature", "another target creature" (one,
    /// not up to): targets, none of them what `than`
    /// names, whatever kinds the filter lists ([other-target]). "a second
    /// target creature" is one with `than: EarlierTargets`: a different
    /// object from the first target ([second-target]).
    OtherTarget {
        n: Amount,
        up_to: bool,
        than: OtherThan,
    },
    /// The card itself, however the text names it: "~", "this creature",
    /// "this Aura", "this spell", "this card", "this token". "This
    /// [descriptor]" is that one object "even if it isn't the appropriate
    /// quality at the time" (CR 700.7), so the noun is Oracle's shorthand
    /// for "this card" and never a condition: the filter holds no alts and
    /// no kind. Build it with `self_ref` ([self-reference]).
    SelfRef,
    /// The card's name inside a quoted ability it grants: the source of
    /// the granting ability, and no other object (CR 201.5a). Shifting
    /// Shadow's enchanted creature has "… attach ~ to it": ~ is the Aura,
    /// while "this creature" in the same quote is the creature that has
    /// the ability (`SelfRef`).
    Granter,
    /// Each one of a set in turn, said by "its" or "that creature": in a
    /// comparison an object is tested by ("creatures you control each with
    /// power greater than its base power" compares each creature with its
    /// own base power) and in an amount worked out for each object an
    /// effect acts on ("each creature you control deals damage equal to its
    /// power"). Where the tree can tell, "each in turn" is this, never a
    /// bare `Antecedent`.
    Itself,
    /// "Counter target activated ability from an artifact source and destroy
    /// that artifact if it's on the battlefield": the object that generated
    /// the ability (CR 113.7), which the ability named as its source.
    SourceOf(Box<Objects>),
    /// "This ability costs {1} less to activate if it targets a creature
    /// with power 3 or less": the ability the text is part of, which is no
    /// card (CR 113.1).
    ThisAbility,
    /// "for each color of the creature it targets", "the power of the
    /// creature it targets": the object `of` (an ability, `ThisAbility`)
    /// targets, the filter saying what it is (CR 115.1).
    TargetOf(Box<Objects>),
    Enchanted,
    Equipped,
    /// "the creature it haunts", "the creature this card haunts": the object
    /// the haunt ability targeted, whether or not it is still a creature
    /// (CR 702.55b) ([haunted]).
    Haunted,
    /// A bare plural: "Creatures you control get +1/+1".
    Plural,
    Other,
    AtLeast(Amount),
    AtMost(Amount),
    /// "the rest", "the other": what the choice bound `of` places out
    /// ([binders]) left of the pool it was chosen from, or, when `of` is a
    /// set the effect made (a `With` of revealed or looked-at cards), what
    /// of that set the moves before it did not move: "Reveal the top four
    /// cards of your library. Put all land cards revealed this way into
    /// your hand and the rest into your graveyard" (Mulch; Garruk, Caller
    /// of Beasts; Glimpse of Tomorrow) ([the-other]). While
    /// the resolver runs, `of` counts introducers back, as `BackRef` does.
    Rest {
        of: u8,
    },
    /// "Put one of those cards into your hand. If this spell was kicked,
    /// put two of those cards into your hand instead. Put the rest …"
    /// (Consult the Star Charts): the rest of whichever of these choices
    /// was made, the one an `Instead` replaced or its replacement
    /// ([instead-either-object]). Each pointer counts as `Rest`'s `of`.
    RestOfEither(Vec<Pointer>),
    /// "this creature or another Ally you control": itself, as the first
    /// object says it, or one the filter names.
    SelfOrAnother(Box<Objects>),
    /// "this creature and other Vampire creatures you control": the one
    /// object, and every other the filter names.
    WithOthers(Box<Objects>),
    /// "both creatures", "each of those creatures" after "As long as this
    /// creature is paired with another creature" (Wingcrafter, Tandem
    /// Lookout): this card and the creature it is paired with (CR 702.95b,
    /// 702.95d) ([soulbond-pair]).
    PairedPair,
    /// "this creature or a commander you control": itself, or any one the
    /// filter names, itself not excluded as "another" would.
    SelfOrA(Box<Objects>),
    /// "this creature and land creatures you control": the one object, and
    /// every one the filter names, itself not excluded as "other" would.
    SelfAnd(Box<Objects>),
    /// "you attack with ~ and another legendary creature" (Merry, Esquire
    /// of Rohan), "this creature and at least two other creatures"
    /// (battalion), "equipped creature and at least one other creature"
    /// (Glimmer Lens): the one object `me` names, and at least `n` others
    /// the filter names ([self-and-another]).
    SelfAndAtLeast {
        me: Box<Objects>,
        n: Amount,
    },
    /// "your commander": the one a player has, by a possessive.
    Possessive(Player),

    /// "their first noncreature spell each turn".
    NthEachTurn {
        n: u32,
        of: Player,
    },
    /// "your first spell during each opponent's turn", "… during each of
    /// your turns": the nth in each turn of `turns`, none in the others.
    NthDuringTurns {
        n: u32,
        of: Player,
        turns: Player,
    },
    /// "the next spell you cast this turn".
    Next,
    /// "additional spells": more than those already counted.
    Additional,
    /// "their first spell of the game".
    NthOfGame {
        n: u32,
        of: Player,
    },
    /// "target nonland permanent and all other permanents with the same
    /// name as that permanent": the one object, and every other the filter
    /// names.
    WithAllOthers(Box<Objects>),
    /// "it", "that creature", "the exiled card": the `back`-th object
    /// introduced before this reference in reading order within its scope,
    /// 1 the nearest ([backref]). The filter is what the text calls it.
    BackRef {
        back: u8,
    },
    /// "the exiled card", "the chosen creature", "the token" in an ability
    /// that exiled, chose or created none: the `nth` object (1-based, in
    /// reading order) introduced by the face's `line`-th ability line
    /// (0-based, a line that does not parse counted too), a linked ability
    /// (CR 607.1, 607.2a).
    LinkedBackRef {
        line: u8,
        nth: u8,
    },
    /// "Exile up to one target artifact … and up to one target creature ….
    /// Then return them", "both cards": several earlier objects at once,
    /// which one pointer cannot say.
    BackRefs(Vec<Pointer>),
    /// A reference back no introducer in its scope fits, so it points at
    /// nothing; `Hint` is what its words said it may mean. The parser says
    /// every reference this way and `read_face` makes each it can a
    /// pointer ([backref]); `tests/backref.rs` counts the rest.
    Unresolved(Hint),
    /// "it", "that creature", "the exiled card": the binder `.0` places
    /// out from the reference among the binders in scope, 0 the innermost
    /// ([binders]). The filter is what the text calls it.
    Bound(u8),
    /// Where the text says a bound object in full ("target creature", "a
    /// card" searched for): the binder `.0` places out, counted as `Bound`
    /// counts, said here. Each described binder has one ([binders]).
    Introduced(u8),
    /// "the exiled card" of a linked ability (CR 607.2a), or an object a
    /// spell's earlier paragraph named (CR 608.2c): the `binder`-th binder
    /// (0-based, walk order) of the face's `line`-th ability line.
    LinkedBound {
        line: u8,
        binder: u8,
    },
    /// Several binders at once ("them" after a verb said once of two
    /// objects, "both cards").
    Bounds(Vec<Pointer>),
    /// In a `With`'s binders: the objects the first effect of its `then`
    /// makes or moves that no `Objects` names (tokens, the cards a draw or
    /// a reveal moves); in a `Let`'s, the card hideaway exiled.
    Made,
}

/// One object of `Quant::BackRefs`.
#[derive(Clone, Debug, PartialEq)]
pub enum Pointer {
    /// As `Quant::BackRef { back }`.
    Back(u8),
    /// The card itself, as `Quant::SelfRef`.
    ThisCard,
    /// As `Quant::LinkedBackRef { line, nth }`.
    Linked { line: u8, nth: u8 },
    /// As `Quant::Bound`.
    Bound(u8),
    /// As `Quant::LinkedBound { line, binder }`.
    LinkedBound { line: u8, binder: u8 },
}

/// What a reference back's words say it may mean, before it is a pointer
/// ([backref]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Hint {
    /// "it", "that creature": any earlier object that fits.
    Antecedent,
    /// Said before a trailing "for each": an earlier object, never the
    /// loop's.
    BeforeEach,
    /// In a trailing condition: the one object its clause names
    /// ([trailing-if]).
    ClauseObject,
    /// "Sacrifice it" after "Create a token": the tokens an earlier effect
    /// made.
    Created,
    /// "Then return them": every object one verb named.
    Listed,
    /// "Put both cards onto the battlefield": the last object of each of
    /// the two clauses before.
    Both,
    /// The object of the trigger's event.
    Triggering,
    /// "those spells" after "you may copy it": a spell and its copies.
    OriginalAndCopies,
    /// "the exiled card" with nothing exiled before: what a linked
    /// ability exiled or created (CR 607.2a).
    Linked,
    /// "from among them": the pool a new choice is made from.
    Pool,
    /// "the rest": what the nearest choice left.
    Rest,
    /// "the exiled cards", "the revealed cards" after cards were exiled or
    /// revealed until one was found: every card the dig moved, not the
    /// one it found ([dig-pile]). Otherwise as `Antecedent`.
    Pile,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Filter {
    /// An or of ands: "white or black creature" is `[[white, creature], [black, creature]]`.
    pub alts: Vec<Vec<Adj>>,
    /// What kind of object: "card", "spell", "token". `None` means a permanent
    /// named by its type, as in "target creature".
    pub kind: Option<Noun>,
    pub posts: Vec<Post>,
    /// "spell or nonland permanent an opponent controls": a second kind of
    /// object the same slot may hold.
    pub or: Option<Box<Filter>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Adj {
    Color(Color),
    /// "becomes the color of your choice": one color of a palette, picked as
    /// the effect happens (CR 105.3) ([color-of-choice]).
    ColorFrom(Palette),
    /// "becomes the basic land type of your choice" (Jinx), "the creature
    /// type of your choice" (Mistform Dreamer): one subtype of `set`, which
    /// `who` picks as the effect happens. It is a subtype, so it replaces
    /// the object's subtypes of that set and keeps the rest (CR 205.1a,
    /// 305.7) ([type-of-choice]).
    SubtypeOfChoice {
        set: SubtypeSet,
        who: Player,
    },
    /// "becomes that type", "becomes the second chosen type": the subtype
    /// chosen before (`None` for the only one), which replaces the object's
    /// subtypes of its set as `SubtypeOfChoice` does (CR 205.1a, 305.7)
    /// ([nth-chosen-type]).
    ChosenType(Option<Ordinal>),
    /// "a permanent spell": one that will enter the battlefield as a
    /// permanent, an artifact, battle, creature, enchantment, or
    /// planeswalker spell (CR 110.4b).
    Permanent,
    Non(String),
    NonColor(Color),
    Type(String),
    Supertype(String),
    Subtype(String),
    State(State),
    /// "activated ability", "triggered ability".
    Ability(AbilityKind),
    /// "other" said of an object other than the card itself: Valakut's
    /// "five other Mountains" are other than the one that entered.
    /// `State::Other` is other than the card.
    OtherThan(Box<Objects>),
    /// "other" said of a player other than one the event named: Grenzo's
    /// Ruffians' "deals combat damage to an opponent, it deals that much
    /// damage to each other opponent" is each opponent but the damaged one,
    /// `Player::That` ([other-than-named-before]). `State::Other` on a
    /// player is other than you.
    OtherThanPlayer(Player),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityKind {
    Activated,
    Triggered,
    /// "a loyalty ability": an activated ability with a loyalty symbol in its
    /// cost (CR 606.3).
    Loyalty,
    /// "an exhaust ability": an activated ability with exhaust (CR 702.177a).
    Exhaust,
    /// "a cycling ability": cycling or any typecycling (CR 702.29f).
    Cycling,
    /// "a mana ability" (CR 605.1).
    Mana,
    /// "equip abilities": the equip keyword ability (CR 702.6a).
    Equip,
    /// "ninjutsu abilities": the ninjutsu keyword ability (CR 702.49a).
    Ninjutsu,
    /// "power-up abilities": the activated abilities power-up adds its
    /// rules to (CR 702.193a) ([power-up-abilities]).
    PowerUp,
}

/// A designation a permanent becomes and keeps until it leaves the
/// battlefield, with no rules meaning but as a marker (CR 701.37b,
/// 702.112b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Designation {
    /// Monstrosity's (CR 701.37a).
    Monstrous,
    /// Renown's (CR 702.112a).
    Renowned,
}

/// What `Effect::Designation` gives a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerDesignation {
    /// "becomes the monarch" (CR 726.1).
    Monarch,
    /// "takes the initiative" (CR 727.1).
    Initiative,
    /// "the Ring tempts you" (CR 701.54a).
    RingTempts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Tapped,
    Untapped,
    Attacking,
    /// "it's attacking alone", "target creature that's attacking alone":
    /// attacking while no other creature is (CR 506.5) ([attacking-alone]).
    AttackingAlone,
    Blocking,
    AttackingOrBlocking,
    Blocked,
    Unblocked,
    Token,
    Nontoken,
    /// "untap target nonattacking creature" (Alarum), "target
    /// nonattacking, nonblocking creature" (Unlikely Alliance): a creature that
    /// isn't an attacking creature (CR 508.1k), or isn't a blocking one (CR
    /// 509.1g) ([nonattacking]).
    Nonattacking,
    Nonblocking,
    FaceDown,
    Other,
    /// Equipped, enchanted by an Aura its controller controls, or with a
    /// counter on it.
    Modified,
    /// Artifact, legendary or Saga.
    Historic,
    /// "Commander creatures you control": a commander, by a word before its type.
    Commander,
    /// "a face-up artifact card you own in exile".
    FaceUp,
    /// "if this creature isn't prepared": a preparation card whose copy of
    /// its inset spell may be cast (CR 723.3).
    Prepared,
    /// "attacks while saddled": a designation until end of turn (CR 702.171b).
    Saddled,
    /// "Whenever you cast a kicked spell": a spell whose kicker cost was
    /// paid (CR 702.33d) ([kicked-spell]).
    Kicked,
    /// "if this creature is monstrous": a designation it keeps until it
    /// leaves the battlefield (CR 701.37b, 702.112b).
    Designated(Designation),
    /// "all enchanted creatures", "a creature you control that's enchanted":
    /// with an Aura attached (CR 303.4), any Aura; apart from
    /// `Quant::Enchanted`, the one this Aura enchants.
    Enchanted,
    /// "that's enchanted or equipped": with an Equipment attached (CR 301.5).
    Equipped,
    /// "a land or double-faced card": a card with a full Magic card face on
    /// each side (CR 712.1). A meld card, half an oversized face on its
    /// back, isn't one (CR 713.1).
    DoubleFaced,
    /// "transformed permanents": double-faced permanents with their back
    /// face up (CR 712.6d).
    Transformed,
    /// "target permanent or suspended card": a card in exile that has
    /// suspend and a time counter on it (CR 702.62b).
    Suspended,
}

/// Which way a cost change moves a cost (CR 601.2f).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CostShift {
    More,
    Less,
    /// "… cost {2} less to activate. This effect can't reduce the mana in
    /// that cost to less than one mana" (Training Grounds): a reduction
    /// that leaves at least one mana of a cost that had some
    /// ([cost-floor-one]).
    LessToAtLeastOne,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Noun {
    Permanent,
    Spell,
    Card,
    Token,
    Player,
    Opponent,
    Ability,
    SpellOrAbility,
    Source,
    PermanentCard,
    Commander,
    /// A copy of a spell: "the copy".
    Copy,
    /// "burden counter", or any kind when `None`: "those counters".
    Counter(Option<CounterKind>),
    /// "one pile": a pile an earlier separation made.
    Pile,
    /// "red mana symbols in the mana costs of permanents you control"
    /// (chroma): the symbols of a mana cost, hybrid ones counted toward each
    /// of their colors, counted as counters are; always with
    /// `Post::InManaCostOf` ([mana-symbols-in]).
    ManaSymbol,
}

/// A card's name as printed: a string any object may share (CR 201.2a),
/// not the object.
#[derive(Clone, Debug, PartialEq)]
pub struct PrintedName(pub String);

#[derive(Clone, Debug, PartialEq)]
pub enum Post {
    /// "a spell that's exactly two colors", "a nonland permanent that isn't
    /// exactly two colors" (with `Not`): its number of colors (CR 105.2).
    ExactlyColors(u32),
    /// "Whenever you cast a legendary spell from your hand": the zone a spell
    /// was cast from, which it left as it was cast (CR 601.2a); a spell is
    /// on the stack, so it is in no hand. Of a land played, "you play a land
    /// from exile", the zone it was played from (CR 305.1).
    CastFrom(Zone),
    /// "activated ability from an artifact source": what the ability's
    /// source is (CR 113.7).
    FromSource(Vec<Adj>),
    /// "up to three target creature cards with total mana value 3 or less":
    /// a bound on the sum over the objects chosen, not on each.
    Total(Compare),
    Controller(Player),
    NotControlledBy(Player),
    /// "except during its controller's turn" (Defense Grid): its controller
    /// isn't taking the current turn. Not `NotControlledBy(Active)`: in
    /// Two-Headed Giant both teammates take the turn, and CR 805.9 makes "the
    /// active player" one of them ([except-controllers-turn]).
    NotDuringControllersTurn,
    Owner(Player),
    In(Zone),
    With(Compare),
    /// "with base power 0": its power before any effect changes it (CR
    /// 208.4). Only power or toughness.
    Base(Compare),
    /// "with base power and toughness 1/1".
    BasePt(Pt),
    /// "that's enchanted by an Aura you control", "enchanted by two or more
    /// Auras": attached to by such an Aura (CR 303.4).
    EnchantedBy(Box<Objects>),
    WithKeyword(String),
    WithoutKeyword(String),
    /// "with a +1/+1 counter on it", or of any kind when `None`: "with
    /// counters on them".
    WithCounter(Option<CounterKind>),
    /// "a spell named ~", "a card named ~": the card's own printed name,
    /// a string, not the object: Approach of the Second Sun counts another
    /// spell with that name (CR 201.2a). Inside a quoted ability it is still the printed name
    /// (Rekindling Phoenix's Elemental returns "a card named Rekindling
    /// Phoenix") ([named-self]). "Differently named" compares objects'
    /// names, `Amount::DifferentlyNamed`.
    Named(PrintedName),
    /// "spells your opponents cast that target this creature".
    Targets(Box<Objects>),
    /// "an instant or sorcery spell that targets only a single creature
    /// you control" (Leyline of Resonance), "a spell that targets only this
    /// creature": every target it has is that one object, chosen once or
    /// more (the Leyline's ruling: "all the same creature you control").
    TargetsOnly(Box<Objects>),
    /// "a spell or ability that targets you or a creature you control"
    /// (Siren Stormtamer), "a spell that targets you": what it targets may
    /// be a player.
    TargetsRecipient(Box<Recipient>),
    /// "each spell you cast that's red or green".
    ThatIs(Filter),
    /// "activates an ability of an artifact, creature, or land" (Harsh
    /// Mentor): an ability whose source is one of those objects (CR
    /// 113.7) ([ability-of]).
    AbilityOf(Box<Objects>),
    Attacking,
    Blocking,
    AttachedToIt,
    /// "creature with another Aura attached to it": some such object is
    /// attached to it.
    WithAttached(Box<Objects>),
    /// "that was attached to it", "all Auras and Equipment that were attached
    /// to it": attached to the object named before, until the event or
    /// effect before ended that (a leaves-the-battlefield trigger looks back
    /// in time, CR 603.10a).
    WasAttachedToIt,
    /// "each Aura you controlled that was attached to it" (Hateful
    /// Eidolon): controlled by that player then.
    ControlledThen(Player),
    /// "each Aura you control that's attached to a creature": attached to
    /// one of those objects.
    AttachedTo(Box<Objects>),
    /// "destroy all Equipment attached to that creature at end of combat"
    /// (Corrosive Ooze), "Whenever an equipped creature you control … dies,
    /// you may attach all Equipment attached to that creature to ~" (Rhuk):
    /// attached to that object, or, once it has left the battlefield,
    /// attached to it immediately before it left (Corrosive Ooze's ruling;
    /// a leaves-the-battlefield trigger looks back in time, CR 603.10a),
    /// where the present tense would find none ([was-attached]).
    WasAttachedTo(Box<Objects>),
    /// "of the chosen type", "of that type".
    OfChosenType,
    /// "Destroy all creatures of the creature type of your choice"
    /// (Extinction), "protection from the card type of your choice" (Pippin,
    /// Guard of the Citadel): of the type `who` picks from `set`, once for
    /// every object it describes, as the effect happens or, in a target's
    /// words, before the targets are chosen (CR 601.2c), as "the color of
    /// your choice" is `Palette::ChoiceOf` ([type-of-choice]).
    OfTypeOfChoice {
        set: TypeChoice,
        who: Player,
    },
    /// "of the first chosen type" (Illusionary Terrain, Vision Charm): one
    /// of the two types a `Choice::Two` chose ([nth-chosen-type]).
    OfNthChosenType(Ordinal),
    /// "a card of the chosen kind": a land card if land was chosen, a
    /// nonland card if nonland was ([land-or-nonland]).
    OfChosenKind,
    /// "of the chosen color", "of that color".
    OfChosenColor,
    /// "of that type", "of that color": the one an earlier clause named.
    OfThatType,
    OfThatColor,
    /// "that aren't of the chosen type".
    Not(Box<Post>),
    /// "all permanents except for lands and tokens", "all creatures except
    /// creatures chosen this way": none of what the filter describes.
    Except(Filter),
    /// "that entered this turn".
    EnteredThisTurn,
    /// "that entered the battlefield under your control this turn": under
    /// whose control it entered, whoever controls it now.
    EnteredUnderThisTurn(Player),
    /// "from among the nonland cards exiled this way".
    FromAmong(Box<Objects>),
    /// "all permanents in the pile of their choice" (Liliana of the Veil):
    /// the objects of that pile, which is no zone ([in-pile]).
    InPile(Box<Objects>),
    /// "in the mana costs of cards in your graveyard", "in its mana cost":
    /// where `Noun::ManaSymbol`s are, the mana costs printed on those
    /// objects ([mana-symbols-in]).
    InManaCostOf(Box<Objects>),
    /// "with the greatest mana value or tied for the greatest mana value".
    Greatest {
        stat: Stat,
        or_tied: bool,
    },
    /// "who drew a card this way", "that had a counter put on them this way".
    DidThisWay(Box<Event>),
    /// "with the same name", "with the same name as one another".
    SameName,
    /// "that each have a different mana value".
    DifferentValues(Stat),
    /// "that are one or more colors".
    OneOrMoreColors,
    /// "that are attacking you and/or planeswalkers you control".
    AttackingAnyOf(Vec<Recipient>),
    /// "a card with the chosen name".
    WithChosenName,
    /// "a permanent they control of each permanent type": one per type.
    OfEachPermanentType,
    /// "other than ~", "other than this creature": the card, not an object
    /// of its own: a trigger's event still names one object. The noun it
    /// was named by is no condition, as with `Quant::SelfRef`.
    OtherThanSelf,
    /// "target creature you control other than that creature" (Pawpatch
    /// Recruit): not the object a reference names ([other-than-it]).
    OtherThanObject(Box<Objects>),
    Cast(Player),
    ExiledWith(Box<Objects>),
    /// "the exiled cards used to craft it": the cards exiled to pay the
    /// craft cost that put this permanent onto the battlefield (CR
    /// 702.167c).
    UsedToCraft(Box<Objects>),
    /// "each creature that convoked it" (Venerated Loxodon): a creature
    /// tapped to pay for mana in that spell's total cost (CR 702.51c); on a
    /// card's own text "it" is the card ([convoked]).
    Convoked(Box<Objects>),
    /// "each creature it devoured" (Skullmulcher): a permanent sacrificed
    /// as a result of that permanent's devour ability as it entered (CR
    /// 702.82b); on a card's own text "it" is the card ([devoured]).
    Devoured(Box<Objects>),
    /// "that shares a creature type with it"; with no object, with each other.
    SharesType {
        card_type: String,
        with: Option<Box<Objects>>,
    },
    /// "that share a color with it": a color both have (CR 105.2; a
    /// colorless object shares none, CR 105.2c); with
    /// no object, with each other.
    SharesColor(Option<Box<Objects>>),
    WithBasicLandType,
    /// "with a single target".
    WithSingleTarget,
    /// "with one or more targets" (Wyll's Reversal): a spell or ability
    /// that targets at all, however many.
    WithOneOrMoreTargets,
    /// "creatures with abilities" (Jasmine Boreal of the Seven): an object
    /// with at least one ability of any kind. "with no abilities" (Ruxa,
    /// Patient Professor) is `Not` of it, as "with no counters" is
    /// ([with-no-abilities]).
    WithAbilities,
    /// "of their choice": who picks among the objects named.
    ChosenBy(Player),
    /// "a card at random": no player picks among the objects named; chance
    /// does ([at-random]).
    AtRandom,
    /// "spell you've cast this turn": one already cast.
    CastThisTurn(Player),
    /// "the next spell you cast this turn": one not cast yet.
    WillCastThisTurn(Player),
    /// "with mana cost {0} or {1}".
    ManaCost(Vec<Mana>),
    /// "a card with a cycling ability", "that has a cycling ability": one
    /// with an ability of that kind (for cycling, any typecycling too, CR
    /// 702.29f).
    WithAbilityOf(AbilityKind),
    /// "a land with an activated ability that isn't a mana ability": one
    /// with an ability of that kind that is not a mana ability (CR 605.1a)
    /// ([with-non-mana-ability]).
    WithNonManaAbilityOf(AbilityKind),
    /// "with mana value of the chosen quality", "with power of that
    /// quality": whose value has the parity chosen (odd or even).
    OfChosenParity(Stat),
    /// "spells with even mana values" (Void Winnower), "with an odd mana
    /// value": whose value has that parity; zero is even.
    Parity {
        stat: Stat,
        parity: Parity,
    },
    /// "a spell with {X} in its mana cost": one whose mana cost has the
    /// symbol (CR 107.3), whatever X was chosen as.
    XInManaCost,
    /// "a spell that's one or more colors without {X} in its mana cost".
    NoXInManaCost,
    /// "has more than one of the same mana symbol in its mana cost"
    /// (Jegantha, the Wellspring): some mana symbol appears twice or more
    /// in its mana cost (CR 107.4, 202.1) ([repeated-mana-symbol]).
    RepeatedManaSymbol,
    AttackingPlayer(Player),
    /// "each creature blocking it", "target creature blocking this
    /// creature", "a creature … that's blocking it" (`how: Blocks`): a
    /// creature blocking that attacker; "creatures blocked by this
    /// creature" (`BlockedBy`); "each creature blocking or blocked by it"
    /// (`Either`): in a block with `other`, on the side `how` says, as
    /// `Event::BlockedWith` reads a block (CR 509.1a, 506.3a)
    /// ([blocking-object]).
    BlockWith {
        other: Box<Objects>,
        how: BlockHow,
    },
    /// "counter on ~".
    On(Box<Objects>),
    /// "experience counters you have": counters a player has (CR 122.1);
    /// only on a counter.
    OnPlayer(Player),
    /// "the exiled card": an object an earlier verb picked out.
    Marked(Marked),
    PutOntoBattlefieldWith(Box<Objects>),
    /// "the token" in an ability that created none: one a linked ability of
    /// that object created (CR 607.1).
    CreatedWith(Box<Objects>),
    /// "cards they exiled this way": marked by an earlier verb of one player.
    MarkedBy {
        how: Marked,
        by: Player,
    },
    /// "cards in your hand drawn this turn".
    DrawnThisTurn,
    /// "each opponent who doesn't": who did not do what an earlier "may" offered.
    WhoDoesnt,
    /// "for each opponent who does" (Tempting offer): who did what an
    /// earlier "may" offered ([who-does]).
    WhoDoes,
    /// "each opponent who can't": who could not do what an earlier effect asked.
    WhoCant,
    /// "that aren't on the battlefield".
    NotIn(Zone),
    /// "lands with different names".
    DifferentNames,
    /// "two target creatures controlled by different players": no two of
    /// the objects have the same controller ([different-controllers]).
    DifferentControllers,
    /// "with a name originally printed in the Antiquities expansion"
    /// (Golgothian Sylex, City in a Bottle, Apocalypse Chime): its name is
    /// one of those the Comprehensive Rules list for that set (CR 206.3),
    /// which is no expansion symbol of the printing in hand
    /// ([originally-printed-in]).
    NameOriginallyPrintedIn(OriginalSet),
    /// "a nonland card with a different name than that spell" (Tibalt's
    /// Trickery): the object has a name and shares none with these
    /// objects, even where one of them has no name; an object with no name
    /// has no different name than anything (CR 201.2c)
    /// ([different-name-than]).
    DifferentNameThan(Box<Objects>),
    /// "with power or toughness 1 or less": either one meets the bound.
    PowerOrToughness {
        op: Op,
        value: Amount,
    },
    /// "creatures that died this turn".
    DiedThisTurn,
    /// "creatures that died under your control this turn": that player
    /// controlled each as it died (CR 603.10a), where `Controller` would
    /// say who controls it now.
    DiedUnderControlThisTurn(Player),
    /// "creature that crewed it this turn": tapped this turn to pay that
    /// Vehicle's crew cost (CR 702.122b); `saddle`, "that saddled it this
    /// turn", its saddle cost (CR 702.171c).
    CrewedThisTurn {
        what: Box<Objects>,
        saddle: bool,
    },
    /// "creature cards in your graveyard that were put there from the
    /// battlefield this turn": put into the zone it is in this turn, from
    /// `from` when it is said (from the battlefield, creatures or not).
    PutThereThisTurn {
        from: Option<Zone>,
    },
    /// "target land card in a graveyard that was milled this turn" (Tato
    /// Farmer): put into its graveyard this turn by milling (CR 701.17a),
    /// not by any other move from a library ([milled-this-turn]).
    MilledThisTurn,
    /// "a nonland card from it": from the hand or pile an earlier verb named.
    From(Box<Objects>),
    /// "Target opponent reveals their hand. You choose a nonland card from
    /// it": that player's hand, which the sentence before revealed or
    /// looked at, said by pronoun. A hand is in no `Objects`, so `From` a
    /// reference back would point at an object named before it.
    FromHand(Player),
    /// "with the greatest mana value among creatures and planeswalkers they
    /// control": greatest within those, not on the battlefield.
    GreatestAmong {
        stat: Stat,
        among: Box<Objects>,
    },
    /// "the creature with the least power" (Porphyry Nodes): the smallest
    /// on the battlefield, as `Greatest` is the largest.
    Least(Stat),
    /// "a creature with the least power among creatures they control"
    /// (Witch-king, Bringer of Ruin): least within those.
    LeastAmong {
        stat: Stat,
        among: Box<Objects>,
    },
    /// "a permanent dealt damage this way".
    DealtDamageThisWay,
    /// "a creature dealt damage by this creature this turn", "target
    /// creature that was dealt damage this turn", "target player who was
    /// dealt combat damage by ~ this turn": damage dealt to it this turn,
    /// by `by` when said, combat damage only when `combat`.
    WasDealtDamageThisTurn {
        by: Option<Box<Objects>>,
        combat: bool,
    },
    /// "whose controller was dealt combat damage by this creature this
    /// turn": the post holds of the object's controller.
    ControllerIs(Box<Post>),
    /// "target creature that dealt damage this turn", "creatures that dealt
    /// damage to you this turn": damage it dealt this turn, to `to` when
    /// said.
    DealtDamageThisTurn(Option<Player>),
    /// "with seven or more cards in their graveyard": said of a player, who
    /// has at least `n` of what `what` counts.
    HasAtLeast {
        n: u32,
        what: Holding,
    },
    /// "who attacked you or a planeswalker you control this turn": the
    /// player attacked one of these this turn (CR 508.1a).
    AttackedThisTurn(Vec<Recipient>),
    /// "opponents you attacked this turn" (Battlefront): players this
    /// player attacked this turn, the player themself and not only their
    /// planeswalkers or battles, still counted after leaving the game (the
    /// Battlefront rulings, [opponents-you-attacked]).
    WereAttackedBy(Player),
    /// "each creature that attacked this turn", "… this combat": said of a
    /// permanent declared as an attacker then (CR 508.1a).
    Attacked {
        /// This combat rather than any combat this turn.
        this_combat: bool,
    },
    /// "permanents that were cast this turn": by any player.
    WasCastThisTurn,
    /// "each opponent who lost life this turn".
    LostLifeThisTurn,
    /// "target player who controls more creatures than they do" (Oath of
    /// Druids), "each opponent who controls more lands than you" (Ward of
    /// Bones): a player who controls more objects of the filter than
    /// `than` does, counted as the post is checked.
    ControlsMoreThan {
        what: Filter,
        than: Player,
    },
    /// "each opponent who controls fewer creatures than you" (Voice of
    /// Many): the mirror of `ControlsMoreThan`, fewer objects of the
    /// filter than `than` controls ([controls-more-than]).
    ControlsFewerThan {
        what: Filter,
        than: Player,
    },
    /// "and is their opponent" (Oath of Druids): a player who is an
    /// opponent of `of`.
    OpponentOf(Player),
    /// "target player who has more cards in hand than they do" (Oath of
    /// Scholars): `Condition::HasMore` said of the player the post is on.
    HasMoreThan {
        what: Holding,
        than: Player,
    },
    /// "the number of opponents who control a creature with power 4 or
    /// greater" (Summon: Yojimbo): a player who controls one or more of
    /// the objects.
    WhoControls(Box<Objects>),
    /// "the exiled card's owner" when more than one card may be exiled
    /// with it (Unidentified Hovership's ruling: "each player who owns one
    /// or more of the exiled cards manifests dread"): a player who owns one
    /// or more of the objects ([exiled-with-it], b126).
    WhoOwns(Box<Objects>),
    /// "a land that could produce {C}".
    CouldProduce(Mana),
    /// "that is snow or could produce {C}": any one of these holds.
    Either(Vec<Post>),
    /// "for each player who chose money" (Master of Ceremonies): the
    /// players whose `Choice::Words` pick was this word.
    ChoseWord(String),
    /// "unless it's only the color its controller chose" (Selective
    /// Obliteration): exactly one color, the one that player chose (CR
    /// 105.2a: a monocolored object is exactly one of the five colors).
    OnlyColorChosenBy(Player),
    /// "with four or more card types among them".
    CardTypesAmongAtLeast(u32),
    /// "with the same name as that card".
    SameNameAs(Box<Objects>),
    /// "for each creature card put into a graveyard this way" (Terastodon,
    /// Zero Point Ballad): one of the objects this ability's verb put into
    /// that graveyard, which a destroy or a sacrifice need not have done
    /// ([put-into-this-way]).
    PutIntoThisWay(Zone),
    /// "cards exiled from their hand this way".
    MarkedFrom {
        how: Marked,
        from: Zone,
    },
    /// "with that name": the name an earlier choice named, as "that color"
    /// is to "the chosen color".
    WithThatName,
    /// "[with mana value 2 or less]": words cleave removes (CR 702.148).
    Cleave(Vec<Post>),
    /// "other than a basic land card".
    OtherThan(Filter),
    /// "cards you don't own".
    NotOwnedBy(Player),
    /// "a creature named Hanweir Garrison": another card, by name.
    NamedCard(String),
    /// "each card you've cycled or discarded this turn", "permanents you've
    /// sacrificed this turn".
    DoneThisTurn {
        who: Player,
        verbs: Vec<PastVerb>,
    },
}

/// What a player did to a card this turn, as a post names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PastVerb {
    Cycled,
    Discarded,
    /// "permanents you've sacrificed this turn" (Obsessive Pursuit): each
    /// is in a graveyard or elsewhere now, a new object (CR 400.7), so the
    /// post is what the count looks back on ([sacrificed-this-turn]).
    Sacrificed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marked {
    Exiled,
    Chosen,
    Revealed,
    Sacrificed,
    Copied,
    Returned,
    Destroyed,
    /// "each card they find": found by a search.
    Found,
    Tapped,
    Milled,
    Discarded,
    /// "for each counter removed this way" (Nexus Mentality): removed by
    /// the effect before.
    Removed,
    /// "If an Equipment is put onto the battlefield this way" (Armored
    /// Skyhunter): put there by the effect before.
    PutOntoBattlefield,
    /// "For each card manifested this way" (Kozilek, the Broken Reality):
    /// turned face down as a 2/2 by the effect before (CR 701.40a).
    Manifested,
    /// "the exiled cards that weren't cast this way": what an earlier "you
    /// may cast that card" cast.
    Cast,
    /// "Each land played this way enters tapped" (Lightstall Inquisitor):
    /// what an earlier "may play that card" played as a land.
    Played,
    /// "the cycled card": the card whose cycling ability the event is.
    Cycled,
    /// "the number of cards drawn this way" (Rise of the Deathbringer): drawn
    /// by the effect before ([drawn-this-way]). Only with "this way".
    Drawn,
    /// "for each spell countered this way" (Swift Silence): countered by
    /// the effect before ([countered-this-way]). Only with "this way".
    Countered,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Compare {
    pub stat: Stat,
    pub op: Op,
    pub value: Amount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stat {
    Power,
    Toughness,
    ManaValue,
    /// The number of mana symbols of this color in its mana cost, the
    /// per-object form of `CountOf` a `Noun::ManaSymbol` `InManaCostOf` it:
    /// under `Post::Total`, "with fifteen or more black mana symbols among
    /// their mana costs" (Baron Helmut Zemo) ([mana-symbols-in]).
    ManaSymbols(Color),
    /// A player's life total (CR 119.1): "the player with the most life or
    /// tied for most life" (Preacher of the Schism) ([most-life]).
    Life,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Eq,
    Le,
    Ge,
    Lt,
    Gt,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Zone {
    Hand(Player),
    Graveyard(Player),
    AGraveyard,
    /// "up to two target cards from a single graveyard": every one of the
    /// objects from the same graveyard.
    SingleGraveyard,
    /// "searches a library": any one.
    ALibrary,
    Library(Player),
    TopOfLibrary(Player),
    BottomOfLibrary(Player),
    /// "the top card of your graveyard" (Soldevi Digger), "the bottom card
    /// of target player's graveyard" (Phyrexian Furnace): a graveyard is one
    /// pile whose order players can't change (CR 404.2), so its ends are
    /// places as a library's are.
    TopOfGraveyard(Player),
    BottomOfGraveyard(Player),
    OwnersHand,
    OwnersGraveyard,
    OwnersLibraryTop,
    OwnersLibraryBottom,
    /// "into its owner's library seventh from the top".
    OwnersLibraryNthFromTop(u32),
    Battlefield,
    Exile,
    Stack,
    CommandZone,
    Anywhere,
    /// "anywhere other than the battlefield".
    AnywhereOtherThan(Box<Zone>),
    /// "from outside the game" (CR 400.11).
    OutsideTheGame,
    /// "in graveyards and libraries": any zone of these kinds.
    AnyOf(Vec<Zone>),
    /// "on their choice of the top or bottom of their library": either end,
    /// as the player who puts it there picks.
    TopOrBottomOfLibrary(Player),
    /// "your starting deck", which a companion condition is about.
    StartingDeck(Player),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Duration {
    UntilEndOfTurn,
    ThisTurn,
    /// "this combat": to the end of the combat phase (CR 506.1), as a
    /// delayed trigger's "Whenever that creature deals combat damage to a
    /// player this combat" lasts.
    ThisCombat,
    /// "until end of combat": to the end of this turn's combat phase, as
    /// the end of combat step ends (CR 511.3) ([until-end-of-combat]).
    UntilEndOfCombat,
    UntilYourNextTurn,
    /// "until ~ leaves the battlefield". "For as long as you control ~" is
    /// `ForAsLongAs(YouControl(SelfRef))`, not this: it also ends when
    /// another player gains control of the card.
    WhileSelfOnBattlefield,
    Permanent,
    /// "for the rest of the game".
    RestOfGame,
    /// "for as long as they remain exiled", "for as long as it has a vow
    /// counter on it".
    ForAsLongAs(Box<Condition>),
    /// "until the end of your next turn": through your next turn, where
    /// "until your next turn" ends as it begins.
    UntilEndOfYourNextTurn,
    /// "until your next end step": until the end step of your turn after
    /// this one begins, or of this turn while it is yet to come
    /// ([until-your-next-end-step]).
    UntilYourNextEndStep,
    /// "until your next upkeep": until your next upkeep step begins
    /// ([until-your-next-upkeep]).
    UntilYourNextUpkeep,
    /// "until this card is cast from exile".
    UntilEvent(Box<Event>),
    /// "You may pay {G} to end this effect." (the Licids): until `who`
    /// pays `cost` to end it, a special action they may take any time they
    /// have priority (CR 116.2c) ([pay-to-end-effect]).
    UntilPaidToEnd {
        who: Player,
        cost: Vec<Cost>,
    },
}

/// When an [`Effect::AnyTime`] action may be taken.
#[derive(Clone, Debug, PartialEq)]
pub enum AnyTimeWindow {
    /// "any time you could activate a mana ability" (CR 605.3a).
    ManaAbility,
    /// "any time you could cast an instant": whenever you have priority
    /// (CR 117.1a).
    Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// "it becomes day", "it becomes night": the game takes that
    /// designation (CR 732.1) ([day-night]).
    ItBecomes(DayNight),
    Draw {
        who: Player,
        n: Amount,
    },
    Discard {
        who: Player,
        what: Objects,
    },
    DiscardHand(Player),
    /// "your life total becomes 15", "… becomes half your starting life
    /// total, rounded up": the player gains or loses the life needed to end
    /// with it (CR 119.5).
    LifeTotalBecomes {
        who: Player,
        n: Amount,
    },
    Damage {
        source: Option<Objects>,
        n: Amount,
        to: Vec<Recipient>,
        /// "The damage can't be prevented." said of this damage: prevention
        /// effects apply to it but prevent none of it (CR 615.12,
        /// [damage-cant-be-prevented]).
        unpreventable: bool,
        /// "Excess damage is dealt to that creature's controller instead."
        /// (Flame Spill): the damage event itself is modified so that what
        /// is beyond lethal goes to these recipients (CR 120.4a,
        /// [excess-dealt-instead]).
        excess_to: Option<Vec<Recipient>>,
    },
    Destroy {
        what: Objects,
        no_regen: bool,
    },
    Exile(Objects),
    Move {
        what: Objects,
        from: Option<Zone>,
        to: Zone,
        tapped: bool,
        transformed: bool,
        /// "under your control", "under its owner's control".
        under: Option<Player>,
        order: Option<Order>,
    },
    Counter {
        what: Objects,
        unless: Option<(Player, Vec<Cost>)>,
    },
    Create {
        who: Player,
        n: Amount,
        token: Token,
    },
    PutCounters {
        n: Amount,
        kind: CounterKind,
        on: Objects,
    },
    RemoveCounters {
        n: Amount,
        kind: CounterKind,
        from: Objects,
    },
    Modify {
        what: Objects,
        pt: Option<Pt>,
        gains: Vec<Keyword>,
        dur: Duration,
    },
    GainLife {
        who: Player,
        n: Amount,
    },
    LoseLife {
        who: Player,
        n: Amount,
    },
    AddMana(ManaAdd),
    /// "Spend this mana only to cast …": a rule on the mana the effects
    /// before it added, and perhaps one on what it paid for ("that spell
    /// can't be countered"). The spell or ability that makes the mana
    /// restricts it (CR 106.6), so it is one of its effects, said after the
    /// mana, on an activated, triggered or loyalty ability, a spell or a
    /// mode alike ([spend-this-mana]).
    SpendOnly {
        uses: Vec<SpendUse>,
        then: Option<(Objects, Restriction)>,
    },
    /// "This mana can't be spent to cast nonartifact spells" (The Mightstone
    /// and Weakstone): what the mana the effects before it added may not pay
    /// for, and it pays for anything else ([spend-not], [spend-this-mana]).
    SpendNot(Vec<SpendUse>),
    Search {
        who: Player,
        /// The zones searched, in the order said: whose library, and the
        /// others a list adds ("library and/or graveyard", Memoricide's
        /// "graveyard, hand, and library").
        zones: Vec<Zone>,
        /// "and/or": the searcher chooses which of `zones` to search, one or
        /// more of them (Invasion of Arcavios's "If you search your library
        /// this way, shuffle" asks which); without it every zone is searched
        /// ([search-zones]).
        either: bool,
        what: Objects,
        /// "for a Forest card and a Plains card" (Krosan Verge): more cards
        /// the one search finds, each by its own filter, where one filter
        /// in `what` would let a single card satisfy both.
        and: Vec<Objects>,
    },
    Scry(Amount),
    Surveil(Amount),
    Mill {
        who: Player,
        n: Amount,
    },
    /// A keyword action: proliferate, investigate, "it explores", "amass Zombies 2".
    Action {
        by: Option<Objects>,
        name: String,
        n: Option<Amount>,
    },
    Tap(Objects),
    Untap(Objects),
    /// "tap or untap target permanent": one or the other, as the player
    /// applying it picks (CR 608.2d).
    TapOrUntap(Objects),
    Sacrifice {
        who: Player,
        what: Objects,
    },
    Fight {
        a: Objects,
        b: Objects,
    },
    /// "Those creatures fight each other": each of the objects deals damage
    /// equal to its power to the other (CR 701.14a).
    FightEachOther(Objects),
    Shuffle(Player),
    Reveal {
        who: Player,
        what: Objects,
    },
    LookAtTop {
        who: Player,
        whose: Player,
        n: Amount,
    },
    Restrict {
        what: Objects,
        rule: Restriction,
        dur: Duration,
    },
    GainControl {
        what: Objects,
        dur: Duration,
    },
    Transform(Objects),
    Regenerate(Objects),
    /// "attach this Equipment to target creature you control"; "attach
    /// this Aura to that player" (Archnemesis) attaches to a player, which
    /// an Aura with enchant player can be (CR 303.4b), so `to` is a
    /// recipient, never objects of kind player.
    Attach {
        what: Objects,
        to: Recipient,
    },
    Copy {
        what: Objects,
        may_choose_new_targets: bool,
        /// "copy it, except the copy isn't legendary" (Storm of Saruman):
        /// the copy's values but these, as for a copy token (CR 707.9b)
        /// ([spell-copy-except]).
        except: Vec<Exception>,
    },
    /// "Take an extra turn after this one", "Target player takes two extra
    /// turns after this one", "After that turn, that player takes an extra
    /// turn" (Emrakul, the Promised End): `who` takes `n` extra turns
    /// directly after the turn `after` names. An effect adds them as it
    /// resolves, not through a delayed trigger (CR 500.7).
    ExtraTurn {
        who: Player,
        n: Amount,
        after: TurnRef,
    },
    RevealTop {
        who: Player,
        whose: Player,
        n: Amount,
    },
    /// "Create a token that's a copy of …", "create two tapped tokens that
    /// are copies of …", "create a tapped and attacking token that's a copy
    /// of …": `n` tokens, entering tapped, or attacking (CR 508.4: whom its
    /// controller chooses, unless `attacking` names it).
    CreateCopy {
        n: Amount,
        tapped: bool,
        attacking: Option<Recipient>,
        of: Objects,
        except: Vec<Exception>,
    },
    /// "turn a face-down creature you control face up" (Ugin's Mastery): its
    /// copiable values revert to its normal ones (CR 708.8).
    TurnFaceUp(Objects),
    /// "switch target creature's power and toughness until end of turn"
    /// (Twisted Image): each object's power and toughness trade places in
    /// layer 7d (CR 613.4d) for the duration ([switch-pt]).
    SwitchPt {
        what: Objects,
        dur: Duration,
    },
    ChooseNewTargets(Objects),
    ClassLevel(u32),
    May {
        who: Player,
        then: Vec<Effect>,
    },
    IfYouDont(Vec<Effect>),
    /// "Otherwise, …": the effects when none of the `If`s said one after
    /// the other right before it held: the "if" before it, or
    /// every one of a run ("If it was a creature card, … If it was a land
    /// card, … Otherwise, you gain 3 life", Misfortune Teller,
    /// [otherwise-after-chained-ifs]). After an `IfYouDo` ("You may
    /// sacrifice two Foods. If you do, … Otherwise, …", Giant Opportunity)
    /// it is the branch where that option wasn't taken, the meaning of
    /// `IfYouDont`; with no option before it, it is never "if you don't"
    /// ([otherwise]).
    Otherwise(Vec<Effect>),
    /// "that many plus one +1/+1 counters are put on it instead": said in
    /// the passive, so put by whoever was putting the counters a
    /// replacement watches for, not by "you".
    CountersArePut {
        n: Amount,
        kind: CounterKind,
        on: Objects,
    },
    Pay {
        who: Player,
        cost: Vec<Cost>,
    },
    During {
        dur: Duration,
        then: Vec<Effect>,
    },
    ExileUntilLeaves {
        what: Objects,
        until: Objects,
    },
    /// "exile target creature an opponent controls until an opponent becomes
    /// the monarch" (Palace Jailer): it returns once the event happens (CR
    /// 610.3).
    ExileUntil {
        /// What is exiled.
        what: Objects,
        until: Event,
    },
    Prevent {
        combat_only: bool,
        n: Option<Amount>,
        to: Option<Vec<Recipient>>,
        by: Option<Objects>,
        dur: Duration,
        /// "You gain life equal to the damage prevented this way" (Candles'
        /// Glow): what the shield does right after each time it prevents
        /// damage (CR 615.5), never at resolution ([prevention-rest]).
        then: Vec<Effect>,
    },
    Becomes {
        what: Objects,
        pt: Option<Pt>,
        types: Vec<Adj>,
        gains: Vec<Keyword>,
        keeps: Keeps,
        dur: Duration,
    },
    /// "this creature's base power and toughness become 4/2", "its base
    /// power becomes equal to the number of Towns you control": the base
    /// size set, layer 7b (CR 613.4b). `None` leaves that stat alone.
    BaseBecomes {
        what: Objects,
        power: Option<Amount>,
        toughness: Option<Amount>,
        dur: Duration,
    },
    BecomesCopy {
        what: Objects,
        of: Objects,
        dur: Duration,
        except: Vec<Exception>,
    },
    /// "you become the monarch", "you take the initiative", "the Ring
    /// tempts you": what the player becomes or is made to do, with the
    /// player as its own field, so "target player becomes the monarch" is
    /// the same node.
    Designation {
        who: Player,
        what: PlayerDesignation,
    },
    Delayed {
        step: Step,
        then: Vec<Effect>,
    },
    /// "During your next untap step, as you untap your permanents, return
    /// this land to its owner's hand" (Undiscovered Paradise): done as the
    /// untap step's turn-based action is (CR 502.3), with no trigger and no
    /// stack, since no player gets priority then (CR 502.4) ([as-you-untap]).
    AsYouUntap {
        whose: Whose,
        then: Vec<Effect>,
    },
    EntersTapped(Objects),
    Choose(Choice),
    /// "you get {E}{E}", "you get six {E}", "you get X {E}", "you get an
    /// amount of {E} equal to …": energy counters, however many
    /// the amount says (CR 107.14).
    GetEnergy(Amount),
    /// "you get an emblem with …", "each opponent gets an emblem with …"
    /// (CR 114.1).
    Emblem {
        who: Player,
        abilities: Vec<Ability>,
    },
    /// "each player votes for death or taxes" (CR 701.38): each player chooses
    /// one of these words, which have no rules meaning (CR 701.38b). Said
    /// inside `Performed`, whose player votes.
    Vote(Vec<String>),
    /// "Simultaneously untap all tapped creatures and tap all untapped
    /// creatures", "that player simultaneously sacrifices the artifact and
    /// returns the artifact card to the battlefield" (Goblin Welder): the
    /// clauses happen at once, not one after the other ([simultaneously]).
    Simultaneously(Vec<Effect>),
    /// "Starting with you, each player chooses …": the players choose one at
    /// a time, `first` first and then in turn order, where CR 101.4 would
    /// start with the active player.
    StartingWith {
        first: Player,
        then: Vec<Effect>,
    },
    /// "Until end of turn, any time you could activate a mana ability, you
    /// may pay 1 life. If you do, add {C}." (Yavimaya Bloomsage), "Until end
    /// of turn, you may pay {1} any time you could cast an instant. If you
    /// do, …" (Guardian Angel): an action the player may take again and
    /// again in that window for the duration, each time paying the cost.
    AnyTime {
        who: Player,
        window: AnyTimeWindow,
        cost: Vec<Cost>,
        then: Vec<Effect>,
        dur: Duration,
    },
    /// "…, where X is …": X is defined for the whole sentence before it.
    Where {
        then: Vec<Effect>,
        x: Amount,
    },
    IfYouDo(Vec<Effect>),
    /// What comes to exist or is found as the ability resolves (a card
    /// searched for, revealed, exiled or chosen; a token), in scope in
    /// `then`, whose first effect introduces it, to the end of the
    /// ability's effects ([binders]).
    With {
        bind: Vec<Objects>,
        then: Vec<Effect>,
    },
    /// "If X, Y" (`Leading`) or "Y if X" (`Trailing`): the order is the
    /// reading order a reference back counts in ([backref]), so "destroy
    /// target creature if it's tapped" tests the target.
    If {
        order: ClauseOrder,
        cond: Condition,
        then: Vec<Effect>,
    },
    /// "Until the end of your next turn, you may play those cards. If you
    /// cast a spell this way, mana of any type can be spent to cast it": a
    /// permission to cast, with the rules for each `spell` cast through it,
    /// applied as that spell is cast. They are part of the permission, not
    /// an "if" tested as the ability resolves, when nothing has been cast
    /// through it yet.
    PermissionRules {
        permission: Box<Effect>,
        spell: Objects,
        rules: Vec<Effect>,
    },
    Unless {
        effect: Box<Effect>,
        who: Player,
        cost: Vec<Cost>,
    },
    /// "For each creature you control, put a +1/+1 counter on it"
    /// (`Leading`), "put a +1/+1 counter on it for each creature your
    /// opponents control" (`Trailing`): in the second, "it" was said before
    /// the loop's object and is never it ([backref]).
    ForEach {
        order: ClauseOrder,
        each: Objects,
        then: Vec<Effect>,
    },
    /// "For each color among permanents you control, add one mana of that
    /// color": the effect once per color, with "that color" bound to it.
    ForEachColor {
        among: Palette,
        then: Vec<Effect>,
    },
    Modal {
        choose: Choose,
        modes: Vec<Vec<Effect>>,
    },
    /// "Creatures you control get +1/+1 until end of turn" style abilities that
    /// a spell grants for a while.
    GrantAbility {
        what: Objects,
        ability: Box<Ability>,
        dur: Duration,
    },
    LoseAbility {
        what: Objects,
        ability: Box<Ability>,
        dur: Duration,
    },
    /// "This creature loses this ability and becomes an Aura enchantment"
    /// (the Licids): the object loses the ability whose effect this is
    /// ([pay-to-end-effect]).
    LoseThisAbility {
        what: Objects,
        dur: Duration,
    },
    /// "The owner of target permanent shuffles it into their library".
    ShuffleInto {
        who: Player,
        what: Objects,
    },
    /// An effect whose verb takes no player, done by one: "they put it onto
    /// the battlefield", "its controller adds an additional {G}".
    Performed {
        by: Player,
        effect: Box<Effect>,
    },
    /// "exile target player's graveyard", "exile all graveyards".
    ExileZone(Zone),
    /// "You may play that card this turn", "cast it without paying its mana cost".
    Cast {
        verb: CastVerb,
        what: Objects,
        payment: Payment,
        dur: Duration,
    },
    /// "you may cast it by paying {1} rather than paying its mana cost", "cast
    /// target instant or sorcery card from your graveyard by paying {R}{R} in
    /// addition to its other costs": an alternative cost applied by this
    /// effect (`rather`, CR 118.9), or an additional cost (CR 118.8).
    CastPaying {
        what: Objects,
        cost: Vec<Cost>,
        rather: bool,
    },
    /// "you gain protection from everything".
    PlayerGains {
        who: Player,
        keywords: Vec<Keyword>,
        dur: Duration,
    },
    PlayerRestrict {
        who: Player,
        rule: PlayerRule,
        dur: Duration,
    },
    PhaseOut(Objects),
    /// "If you control six or more lands, create … instead": the effect
    /// before it, replaced when the condition holds.
    Instead {
        cond: Condition,
        then: Vec<Effect>,
    },
    /// "Target player draws four cards, then discards three cards. If …,
    /// instead that player draws four cards, then discards two cards"
    /// (Careful Consideration): instructions the `Instead` right after
    /// them says again, in order, so it replaces all of them together
    /// ([instead-restates]); never anywhere but before such an `Instead`.
    /// Said as its instructions, in the sentence they stand in.
    Run(Vec<Effect>),
    /// "create a Food token or a Treasure token": one of them, by choice.
    Or(Vec<Effect>),
    /// "it creates twice that many of those tokens": more of tokens an event
    /// just described, not copies of permanents.
    CreateThose {
        by: Actor,
        n: Amount,
        those: Objects,
    },
    PutThose {
        by: Actor,
        n: Amount,
        those: Objects,
        on: Objects,
    },
    /// "When this Aura leaves the battlefield, …" inside an effect: a delayed
    /// triggered ability (CR 603.7).
    DelayedWhen {
        event: Event,
        then: Vec<Effect>,
    },
    /// "When you next cast an instant or sorcery spell this turn, copy that
    /// spell": a delayed trigger that triggers once, the next time, and only
    /// within `dur` (CR 603.7b); "this turn" alone would let it trigger
    /// every time.
    DelayedNext {
        event: Event,
        dur: Duration,
        then: Vec<Effect>,
    },
    /// "When you do, …": a reflexive triggered ability (CR 603.12), which goes
    /// on the stack, unlike "If you do".
    WhenYouDo(Vec<Effect>),
    /// "When you do, if you control a red permanent other than Ajani, …": a
    /// reflexive trigger with an intervening "if" (CR 603.12, 603.4), which
    /// triggers only if it holds and checks it again as it resolves.
    WhenYouDoIf {
        cond: Condition,
        then: Vec<Effect>,
    },
    /// A modal spell's mode with a flavour label: "Sell Contraband — …".
    Labelled {
        label: String,
        then: Vec<Effect>,
    },
    /// "Change the target of target spell or ability with a single target."
    ChangeTarget(Objects),
    /// "change the target of target spell with a single target to this creature".
    ChangeTargetTo {
        what: Objects,
        to: Objects,
    },
    /// "Change a target of target spell or ability to this creature"
    /// (Spellskite): one of `what`'s targets, which the player picks, changed
    /// to `to` if `to` is legal for it (CR 115.7b), where `ChangeTargetTo`
    /// changes all of them or none (CR 115.7a) ([change-a-target]).
    ChangeATargetTo {
        what: Objects,
        to: Objects,
    },
    /// "Exile the top card of your library face down."
    ExileFaceDown(Objects),
    /// "exile the top card of your library face down and look at it", "You
    /// may look at that card for as long as it remains exiled": a look at
    /// objects already named, once or (with a duration) any time while it
    /// lasts.
    LookAt {
        who: Player,
        what: Objects,
        dur: Duration,
    },
    /// "Exchange your life total with this creature's toughness": the
    /// player's life total becomes the stat and the stat the life total
    /// (CR 701.12a: all of it or nothing).
    ExchangeLifeWithStat {
        who: Player,
        what: Objects,
        stat: Stat,
    },
    /// "Exchange control of two target creatures", "exchange control of this
    /// creature and target creature": each controller gains control of the
    /// permanent the other controlled, and nothing happens unless the whole
    /// exchange can be made (CR 701.12a-b). One object for "two target …",
    /// two for "X and Y". It lasts indefinitely.
    ExchangeControl(Vec<Objects>),
    /// "exchange life totals with target opponent": each gains or loses
    /// the life to equal the other's previous total (CR 701.12c).
    ExchangeLifeTotals {
        who: Player,
        with: Player,
    },
    /// "Look at target player's hand."
    LookAtHand {
        who: Player,
        whose: Player,
    },
    /// "You may cast spells this turn as though they had flash."
    CastAsThoughFlash {
        what: Objects,
        dur: Duration,
    },
    /// "Permanents your opponents control lose hexproof and indestructible".
    LoseKeywords {
        what: Objects,
        keywords: Vec<Keyword>,
        dur: Duration,
    },
    LoseGame(Player),
    /// "that player loses all unspent mana" (Power Sink, Mana Short): the
    /// player's mana pool empties (CR 106.4) ([loses-unspent-mana]).
    LosesUnspentMana(Player),
    /// "that mana becomes colorless instead" (Horizon Stone), "… becomes
    /// red instead" (Ozai, the Phoenix King): the mana a player would lose
    /// stays as mana of that type, its riders kept ([unspent-mana-becomes]).
    ManaBecomes(ManaType),
    /// "You may play an additional land this turn".
    ExtraLandPlays {
        n: Amount,
        dur: Duration,
    },
    /// "amass Orcs 1".
    Amass {
        of: String,
        n: Amount,
    },
    /// "exile it instead of putting it into its owner's graveyard".
    InsteadOf {
        then: Box<Effect>,
        of: Box<Effect>,
    },
    /// A keyword action a player does to objects: "manifests the top card of
    /// their library".
    ActionOn {
        who: Player,
        name: String,
        what: Objects,
    },
    /// "move all counters from ~ onto target creature".
    MoveCounters {
        counters: Objects,
        from: Objects,
        to: Objects,
    },
    /// "put those counters on ~": counters an earlier event named, of the
    /// same kinds and number.
    PutThoseCounters {
        those: Objects,
        on: Objects,
    },
    /// "exile it with a void counter on it".
    ExileWithCounters {
        what: Objects,
        n: Amount,
        kind: CounterKind,
    },
    /// "double the power and toughness of each creature you control".
    Double {
        stats: Vec<Stat>,
        of: Objects,
        dur: Duration,
    },
    WinGame(Player),
    /// "roll a d20", "roll a d20 and add the number of cards in your hand":
    /// one die of `sides` sides, and the modifier its own instruction adds
    /// to the natural result (CR 706.2), so the results table reads the sum.
    RollDie {
        sides: u32,
        add: Option<Amount>,
    },
    /// "roll X six-sided dice", "roll two six-sided dice": `n` dice of
    /// `sides` sides, rolled together (CR 706.1).
    RollDice {
        n: Amount,
        sides: u32,
    },
    /// "you don't lose this mana as steps and phases end".
    KeepsMana {
        who: Player,
        mana: KeptMana,
    },
    /// "Repeat the following process X times. …", "For each 1 damage
    /// prevented this way, …": the clauses, that many times over.
    Repeat {
        times: Amount,
        then: Vec<Effect>,
    },
    /// "Repeat this process until you put a card into your hand or …": the
    /// enclosing `Process` again, until the event happens.
    RepeatUntil(Box<Event>),
    /// "this process": the instructions a "repeat this process" inside them
    /// starts again from the first of. Every one in the corpus is the whole
    /// ability: Cultivator Colossus repeats putting a land too, not only
    /// drawing (its ruling: "until you decline to put a land card").
    Process(Vec<Effect>),
    /// "shuffle your hand and graveyard into your library": every card in
    /// those zones.
    ShuffleZones {
        who: Player,
        zones: Vec<Zone>,
    },
    /// "You have no maximum hand size for the rest of the game."
    NoMaxHandSize {
        who: Player,
        dur: Duration,
    },
    /// "it enters with a number of additional +1/+1 counters on it equal to …".
    EntersWithCounters {
        what: Objects,
        n: Amount,
        kind: CounterKind,
    },
    /// "Distribute two +1/+1 counters among one or two target creatures".
    DistributeCounters {
        n: Amount,
        kind: CounterKind,
        among: Objects,
    },
    /// "After this main phase, there is an additional combat phase followed
    /// by an additional main phase." `after` is `None` for "this phase".
    AdditionalPhases {
        after: Option<PhaseKind>,
        phases: Vec<PhaseKind>,
    },
    /// "you get that many additional upkeep steps after this phase"
    /// (Obeka), "there is an additional end step after this step"
    /// (Y'shtola). `who` is the player who "gets" them, `None` for "there
    /// is": a "you get" adds nothing on another player's turn (CR 500.10a).
    AdditionalSteps {
        who: Option<Player>,
        n: Amount,
        step: AddedStep,
        after: AfterPart,
    },
    /// "Each opponent attacking that player does the same": the effects
    /// before it, done by these players.
    DoesTheSame(Player),
    /// "An opponent separates those cards into two piles."
    SeparatePiles {
        who: Player,
        what: Objects,
        n: u32,
        faces: PileFaces,
    },
    /// "If it would leave the battlefield, exile it instead …" said by a
    /// one-shot effect: a replacement effect it creates.
    Replacement {
        event: Box<Event>,
        instead: Vec<Effect>,
    },
    /// "double the number of +1/+1 counters on this creature"; `kind: None`
    /// is "double the number of each kind of counter on target creature"
    /// (Ferrafor, Young Yew): every kind of counter there, each doubled as
    /// CR 701.10e says ([double-each-kind]).
    DoubleCounters {
        kind: Option<CounterKind>,
        on: Objects,
    },
    /// "it deals double that damage instead": the damage of the event a
    /// replacement watches for, with a new amount, to its recipient unless
    /// named again.
    ThatDamage {
        source: Objects,
        n: Amount,
        to: Option<Vec<Recipient>>,
    },
    /// "is dealt to enchanted creature instead" (Pariah): the replaced
    /// damage, from the same source and of the same amount, dealt to
    /// another recipient, a redirection effect (CR 614.9)
    /// ([damage-redirected]).
    RedirectDamage(Vec<Recipient>),
    /// "The next 1 damage that would be dealt to this creature this turn is
    /// dealt to target creature you control instead" (Nomads en-Kor): a
    /// redirection shield (CR 614.9), used up as it redirects `n` damage
    /// dealt to `from`, as a prevention shield is used up as it prevents
    /// (CR 615.7) ([redirect-next]).
    RedirectNext {
        n: Amount,
        from: Vec<Recipient>,
        dur: Duration,
        to: Vec<Recipient>,
    },
    /// "each player exiles cards from the top of their library until they
    /// exile a nonland card".
    UntilFound {
        who: Player,
        verb: DigVerb,
        zone: Zone,
        until: Objects,
    },
    /// "they get that many poison counters".
    GetCounters {
        who: Player,
        n: Amount,
        kind: CounterKind,
    },
    /// "Until end of turn, whenever a player taps an Island for mana, …": a
    /// delayed triggered ability that triggers each time, where `DelayedWhen`
    /// triggers once.
    DelayedWhenever {
        event: Event,
        then: Vec<Effect>,
    },
    /// "that many 5/5 red Dragon creature tokens with flying are created
    /// instead" (Draconic Visitor): the tokens the replaced event would
    /// create, each created as this token instead; whatever else the
    /// creating effect says of them still applies ([tokens-created-as]).
    CreateThoseAs {
        by: Actor,
        n: Amount,
        token: Token,
    },
    /// "those tokens plus an additional Food token are created instead".
    CreateThosePlus {
        by: Actor,
        those: Objects,
        n: Amount,
        token: Token,
    },
    /// "Remove target attacking creature you control from combat".
    RemoveFromCombat(Objects),
    /// "that player skips that turn" (the turn an event named), "you skip
    /// your next two turns" (Eater of Days), "target player skips their
    /// next untap step" (Yosei): skipping is a replacement, and "next" is
    /// the next occurrence not skipped already (CR 614.10, 614.10a;
    /// [skip-next-turn]).
    Skip {
        who: Player,
        what: Skipped,
    },
    /// "creatures you control … gain all creature types", "lands you control
    /// gain all basic land types" (Energybending): types added to the ones
    /// they have.
    AlsoIs {
        what: Objects,
        types: TypeSet,
        dur: Duration,
    },
    /// "you may spend mana as though it were mana of any color to cast them".
    /// `dur` is how long the permission lasts: the text never says it, and
    /// it is the play permission's it is given with ("You may play those
    /// cards for as long as they remain exiled, and you may spend mana …"),
    /// since mana is spent to cast them only while they may be cast.
    /// `Permanent` where no play permission is said with it. `mana` is
    /// which mana may be spent so ([spend-mana-of-type]).
    SpendAsAnyColor {
        mana: Option<Color>,
        uses: Vec<SpendUse>,
        dur: Duration,
    },
    /// "… as though it were mana of any type": colorless too, one of the six
    /// types (CR 106.1b), so colored mana pays a {C} symbol, which "any
    /// color" does not allow. `dur` as for `SpendAsAnyColor`.
    SpendAsAnyType {
        uses: Vec<SpendUse>,
        dur: Duration,
    },
    /// "If you cast a spell this way, pay life equal to its mana value
    /// rather than pay its mana cost": an alternative cost (CR 118.9) of the
    /// spells a lasting permission lets you cast, the effect's form of
    /// `Static::PaysRather`.
    PaysRather {
        what: Objects,
        /// What is paid instead.
        cost: Vec<Cost>,
    },
    /// "It's an enchantment.": what a permanent an effect returns is as it
    /// enters, where "becomes" would apply only after (CR 611.2e).
    IsNow {
        what: Objects,
        types: Vec<Adj>,
        keeps: Keeps,
        /// "Each of them is a 1/1 Spirit": the size it enters with, its base
        /// power and toughness (CR 613.4b).
        pt: Option<Pt>,
        /// "… with flying": keywords it has as it enters.
        gains: Vec<Keyword>,
        /// "It's an Aura enchantment with enchant Forest you control and
        /// "Enchanted Forest has …"" (Old-Growth Troll): quoted abilities it
        /// has as it enters, after its keywords as Oracle lists them.
        abilities: Vec<Ability>,
        /// "… and has no abilities" (Xu-Ifit), "… and it loses all other
        /// abilities" (Bronzehide Lion): what it lacks as it enters, so its
        /// own enters triggers and replacements never apply (CR 611.2e).
        loses: Vec<Lost>,
    },
    /// "return it to the battlefield with a -1/-1 counter on it": the moved
    /// permanent is given them as it enters (CR 122.6), not after.
    EntersWith {
        effect: Box<Effect>,
        n: Amount,
        kind: CounterKind,
    },
    /// "return this card from your graveyard to the battlefield tapped and
    /// attacking": the moved creature enters attacking, what it attacks
    /// its controller's choice (CR 508.4); it never "attacked". `at` is
    /// what it attacks: `ControllerChooses` unless the text names it
    /// ("tapped and attacking that opponent", Kaalia), as a token's
    /// `attacking` is ([enters-tapped-and-attacking]).
    EntersAttacking {
        effect: Box<Effect>,
        at: Recipient,
    },
    /// "return target Aura or Equipment card from your graveyard to the
    /// battlefield attached to a creature you control": the moved Aura or
    /// Equipment enters attached to `to`, which the effect names, so no
    /// player chooses it (CR 303.4f).
    EntersAttached {
        effect: Box<Effect>,
        to: Objects,
    },
    /// "Damage can't be prevented this turn."
    DamageCantBePrevented(Duration),
    /// "Until end of turn, damage that would reduce your life total to less
    /// than 1 reduces it to 1 instead" (Angel's Grace): `Static::
    /// DamageLifeFloor` for a duration ([damage-life-floor]).
    DamageLifeFloor {
        who: Player,
        floor: u32,
        dur: Duration,
    },
    /// "Target player reveals their hand": the player's own hand.
    RevealHand(Player),
    /// "up to one other target creature loses all abilities".
    Loses {
        what: Objects,
        lost: Vec<Lost>,
        dur: Duration,
    },
    /// "gains your choice of double strike or lifelink": one of these, picked
    /// as it resolves.
    GainsChoiceOf {
        what: Objects,
        keywords: Vec<Keyword>,
        dur: Duration,
    },
    /// "Shuffle this artifact and your graveyard into their owner's library":
    /// objects and whole zones, one shuffle. `who` is the player who
    /// shuffles; each card goes to its own owner's library, whatever the
    /// text names, because nothing can go to another player's library
    /// (CR 400.3), so the tree holds no destination ([shuffle-all-owners]).
    ShuffleAllInto {
        who: Player,
        what: Vec<Objects>,
        zones: Vec<Zone>,
    },
    /// "draw a card and repeat this process": the enclosing `Process` again.
    RepeatProcess,
    /// "you gain control of target opponent during that player's next turn":
    /// always the controlled player's next turn (CR 724.1).
    ControlPlayerNextTurn(Player),
    /// "becomes an artifact creature with power and toughness each equal to
    /// its mana value".
    BecomesSized {
        what: Objects,
        types: Vec<Adj>,
        /// What it keeps of its types: Karn's "becomes an artifact creature"
        /// keeps all of them (CR 205.1b).
        keeps: Keeps,
        each_equal_to: Amount,
        dur: Duration,
    },
    /// "The flashback cost is equal to its mana cost.": the cost of a
    /// keyword the effect before it granted.
    KeywordCostIs {
        keyword: String,
        cost: Vec<Cost>,
    },
    /// "create a colorless artifact token named Munitions with …".
    CreateNamed {
        who: Player,
        n: Amount,
        token: Token,
        name: String,
    },
    /// "Create a Monster Role token attached to it", "create a white Aura
    /// enchantment token named Contract attached to target creature an
    /// opponent controls" (Scriv): the name, where one is given.
    CreateAttached {
        who: Player,
        n: Amount,
        token: Token,
        to: Objects,
        name: Option<String>,
    },
    /// "For each card type, …": once per card type (CR 205.2a), with "that
    /// type" bound to it.
    ForEachCardType(Vec<Effect>),
    /// "For each kind of counter on target permanent or player, give that
    /// permanent or player another counter of that kind" (Powerful Broker):
    /// once per kind of counter on `on` (CR 122.1), "of that kind"
    /// (`CounterKind::Chosen`) the pass's kind ([for-each-counter-kind]).
    ForEachCounterKind {
        on: Objects,
        then: Vec<Effect>,
    },
    FlipCoin,
    /// "Clash with an opponent": choose an opponent, and you and they each
    /// clash (CR 701.30b); `Condition::WonClash` reads who won ([clash]).
    Clash(Player),
    /// "instant and sorcery spells you cast cost {1} less to cast" for a while.
    CostChange {
        what: Objects,
        by: Mana,
        less: bool,
        dur: Duration,
    },
    /// "deals 2 damage divided as you choose among one or two targets".
    DamageDivided {
        source: Option<Objects>,
        n: Amount,
        among: Objects,
    },
    /// "end the turn" (CR 725.1).
    EndTheTurn,
    /// "Restart the game, leaving in exile all non-Aura permanent cards
    /// exiled with ~" (Karn Liberated): the game ends with no winner,
    /// loser or draw, and the players in it start a new one by the
    /// procedure of CR 103, the controller of this ability its starting
    /// player (CR 728.1, 728.1a). `exempt` are the cards the procedure
    /// skips, which stay where they are and are in no deck as the new game
    /// begins (CR 728.5). The instructions after it in the ability are
    /// followed just before the new game's first untap step, with no
    /// player holding priority (CR 728.4) ([restart-the-game]).
    RestartGame {
        exempt: Objects,
    },
    /// "that player searches the top four cards of that library instead"
    /// (Aven Mindcensor): what replaces the search a `Static::Replacement`'s
    /// `Event::Searches` watches for, by the same player, of only the top
    /// `n` cards of the library it would search. Every other instruction
    /// of that search still applies, it still counts as searching that
    /// library, and a shuffle after it is of the whole library (CR
    /// 701.23f). Built only as that replacement's `instead`, so no other
    /// player or zone can be said ([search-portion]).
    SearchesTopCards(Amount),
    /// "exiles cards from the top of their library until that player has
    /// exiled cards with total mana value 20 or greater".
    DigUntilTotal {
        who: Player,
        verb: DigVerb,
        zone: Zone,
        total: Compare,
    },
    /// "put two +1/+1 counters and a flying counter on target creature".
    PutCountersEach {
        counters: Vec<(Amount, CounterKind)>,
        on: Objects,
    },
    /// "When a creature card is exiled this way, …": a reflexive triggered
    /// ability on what the ability's own words did (CR 603.12).
    WhenThisWay {
        event: Event,
        then: Vec<Effect>,
    },
    RemoveAllCounters(Objects),
    /// "remove all fate counters from all permanents": every counter of one
    /// kind.
    RemoveAllCountersOf {
        kind: CounterKind,
        from: Objects,
    },
    /// "Target opponent loses all counters."
    LosesAllCounters(Player),
    /// "The next time a source of your choice would deal damage to you this
    /// turn, …": a one-shot effect on the next such event (CR 609.7, 615.8).
    NextTime {
        event: Box<Event>,
        dur: Duration,
        then: Vec<Effect>,
    },
    /// "prevent that damage": the damage of the event the replacement watches.
    PreventThatDamage,
    /// "prevent 1 of that damage" (Urza's Armor, the Spheres): that much of
    /// the event's damage, the rest still dealt ([prevent-some-of-that-damage]).
    PreventOfThatDamage(Amount),
    /// "meld them into Hanweir, the Writhing Township" (CR 701.42).
    Meld {
        what: Objects,
        into: MeldInto,
        /// "… meld them into Mishra, Lost to Phyrexia. It enters tapped and
        /// attacking": melding puts the pair onto the battlefield (CR
        /// 701.42a), and so it enters attacking, what it attacks its
        /// controller's choice (CR 508.4) ([meld-attacking]).
        tapped_and_attacking: bool,
    },
    /// "it produces {C} instead of any other type and amount", "it produces
    /// three times as much of that mana instead" ([produces-instead]).
    ProducesInstead {
        what: Objects,
        mana: Produced,
    },
    /// "Add {R}{R}. If any of that mana is spent on a creature spell, it
    /// gains haste until end of turn.": an effect of the mana itself on the
    /// spell it pays for, applied when it is spent (CR 106.6), not a check
    /// as the ability resolves, when none of it has been spent yet.
    OnSpend {
        of: SpentOf,
        on: Objects,
        then: Vec<Effect>,
    },
    /// "double the value of X" (Unbound Flourishing): the X chosen for that
    /// spell becomes twice as much, after it was cast.
    DoubleX(Objects),
    /// "this creature becomes prepared": while it is, its controller may
    /// cast a copy of its inset spell (CR 723.3).
    BecomesPrepared(Objects),
    /// "target creature becomes unprepared": it loses the prepared
    /// designation, and the copy of its prepare spell in exile ceases to
    /// exist (CR 723.3b).
    BecomesUnprepared(Objects),
    /// "it becomes plotted": a card in exile its owner may cast without
    /// paying its mana cost as a sorcery on a later turn (CR 702.170c-d).
    BecomesPlotted(Objects),
    /// "target Mount you control becomes saddled until end of turn": a
    /// designation that lasts the turn (CR 702.171b).
    BecomesSaddled(Objects),
    /// "remove up to three counters from target creature": of any kinds,
    /// as the player picks.
    RemoveAnyCounters {
        n: Amount,
        from: Objects,
    },
}

/// What mana was spent on, in "mana from a Treasure was spent to …".
#[derive(Clone, Debug, PartialEq)]
pub enum SpentFor {
    /// "to cast it", "to cast this spell".
    Cast(Objects),
    /// "to activate this ability".
    ThisAbility,
    /// "to cast it or activate it": its casting, or an ability of it.
    CastOrActivate(Objects),
}

/// How much of the mana an ability made a spell must be paid with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpentOf {
    /// "If any of that mana is spent on …": some of it.
    Any,
    /// "If you spend this mana to cast …": the mana, all of it.
    All,
}

impl Keeps {
    /// What a type change keeps when it says nothing about it, by the types
    /// it sets. Subtypes alone replace only their own set (CR 205.1a);
    /// "becomes an artifact creature" keeps every prior card type and
    /// subtype, and "a Construct artifact creature" all but the creature
    /// types (CR 205.1b); any other card type replaces the card types.
    pub fn implied_by(types: &[Adj]) -> Keeps {
        // "becomes a blue Serpent": a color is no type (CR 205.1a replaces
        // only the types an effect sets; CR 105.3 sets the color).
        let types: Vec<Adj> = types
            .iter()
            .filter(|a| !matches!(a, Adj::Color(_) | Adj::ColorFrom(_)))
            .cloned()
            .collect();
        let types = &types[..];
        // "has base power and toughness 4/4", "becomes black", "becomes
        // blocked": an effect that sets no type replaces none. "becomes
        // snow": a supertype gained keeps every other type (CR 205.4b).
        let types: Vec<Adj> = types
            .iter()
            .filter(|a| !matches!(a, Adj::State(_)))
            .cloned()
            .collect();
        let types = &types[..];
        if types.iter().all(|a| matches!(a, Adj::Supertype(_))) {
            return Keeps::OtherTypes;
        }
        let card_types: Vec<&str> = types
            .iter()
            .filter_map(|a| match a {
                Adj::Type(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        let subtype = |a: &Adj| {
            matches!(
                a,
                Adj::Subtype(_) | Adj::SubtypeOfChoice { .. } | Adj::ChosenType(_)
            )
        };
        let subtypes = types.iter().any(subtype);
        let only_subtypes = !types.is_empty() && types.iter().all(subtype);
        match (&card_types[..], subtypes) {
            _ if only_subtypes => Keeps::AllButSubtypesOfSet,
            (["artifact", "creature"], false) => Keeps::OtherTypes,
            (["artifact", "creature"], true) => Keeps::AllButSubtypesOfSet,
            _ => Keeps::Supertypes,
        }
    }
}

/// "the creature with the least power", "the creature card in your
/// graveyard with the greatest power": one object picked by the extreme of a
/// stat, which a later "If two or more creatures are tied for least power,
/// you choose one of them" is about ([tied-you-choose]). Its filter, whether
/// it is the least, and the stat.
pub fn picked_by_extreme(es: &[Effect]) -> Option<(Filter, bool, Stat)> {
    struct Find(Option<(Filter, bool, Stat)>);
    impl crate::walk::Visitor for Find {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if self.0.is_none() && o.quant == Quant::One {
                self.0 = o.filter.posts.iter().find_map(|p| match p {
                    Post::Greatest {
                        stat,
                        or_tied: false,
                    } => Some((o.filter.clone(), false, *stat)),
                    Post::Least(stat) => Some((o.filter.clone(), true, *stat)),
                    _ => None,
                });
            }
            true
        }
    }
    let mut f = Find(None);
    for e in es {
        crate::walk::Walk::walk(&mut e.clone(), &mut f);
    }
    f.0
}

impl Effect {
    /// The copy a following "You may choose new targets for the copy" is
    /// about: the `Copy` this effect ends with, through the branches,
    /// loops and delayed triggers that hold it ("copy it for each time
    /// you've cast your commander …", "When you next cast an instant or
    /// sorcery spell this turn, copy it"), but not through a "may", whose
    /// copy says its own "and may choose a new target for the copy".
    /// Returns its `may_choose_new_targets`.
    pub fn trailing_copy_mut(&mut self) -> Option<&mut bool> {
        match self {
            Effect::Copy {
                may_choose_new_targets,
                ..
            } => Some(may_choose_new_targets),
            Effect::Repeat { then, .. }
            | Effect::DelayedNext { then, .. }
            | Effect::DelayedWhen { then, .. }
            | Effect::DelayedWhenever { then, .. }
            | Effect::During { then, .. }
            | Effect::IfYouDont(then)
            | Effect::If { then, .. }
            | Effect::Instead { then, .. }
            | Effect::Where { then, .. }
            | Effect::IfYouDo(then)
            | Effect::ForEach { then, .. }
            | Effect::May { then, .. }
            | Effect::WhenYouDo(then) => then.last_mut()?.trailing_copy_mut(),
            _ => None,
        }
    }

    /// "Copy target instant or sorcery spell, then return it to its owner's
    /// hand. You may choose new targets for the copy." (Narset's Reversal):
    /// a move of the copied spell itself, said between the copy and its
    /// new-targets sentence, which is still about the copy ([copy-new-targets]).
    pub fn moves_the_original(&self) -> bool {
        matches!(self, Effect::Move { what, .. }
            if what.quant == Quant::Unresolved(Hint::Antecedent) && what.filter == Filter::default())
    }

    pub fn trailing_copy(&self) -> Option<bool> {
        match self {
            Effect::Copy {
                may_choose_new_targets,
                ..
            } => Some(*may_choose_new_targets),
            Effect::Repeat { then, .. }
            | Effect::DelayedNext { then, .. }
            | Effect::DelayedWhen { then, .. }
            | Effect::DelayedWhenever { then, .. }
            | Effect::During { then, .. }
            | Effect::IfYouDont(then)
            | Effect::If { then, .. }
            | Effect::Instead { then, .. }
            | Effect::Where { then, .. }
            | Effect::IfYouDo(then)
            | Effect::ForEach { then, .. }
            | Effect::May { then, .. }
            | Effect::WhenYouDo(then) => then.last()?.trailing_copy(),
            _ => None,
        }
    }

    /// The one object an effect is said of, where it names no other:
    /// "~ gains indestructible until end of turn", "Tap it". A pronoun in
    /// the next sentence can only point back to it.
    pub fn sole_object(&self) -> Option<Objects> {
        self.clone().sole_object_mut().cloned()
    }

    pub fn sole_object_mut(&mut self) -> Option<&mut Objects> {
        match self {
            Effect::Modify { what, .. }
            | Effect::GrantAbility { what, .. }
            | Effect::Becomes { what, .. }
            | Effect::Tap(what)
            | Effect::Untap(what)
            | Effect::Transform(what)
            | Effect::PhaseOut(what) => Some(what),
            Effect::PutCounters { on, .. } => Some(on),
            _ => None,
        }
    }
}

impl Effect {
    /// The effect's own duration, for an effect that lasts: "gets +1/+1
    /// until end of turn", "gains "…" until end of turn".
    pub fn dur_mut(&mut self) -> Option<&mut Duration> {
        match self {
            Effect::AlsoIs { dur, .. }
            | Effect::BaseBecomes { dur, .. }
            | Effect::Becomes { dur, .. }
            | Effect::BecomesCopy { dur, .. }
            | Effect::BecomesSized { dur, .. }
            | Effect::Cast { dur, .. }
            | Effect::CastAsThoughFlash { dur, .. }
            | Effect::CostChange { dur, .. }
            | Effect::DamageLifeFloor { dur, .. }
            | Effect::ExtraLandPlays { dur, .. }
            | Effect::GainControl { dur, .. }
            | Effect::GainsChoiceOf { dur, .. }
            | Effect::GrantAbility { dur, .. }
            | Effect::LookAt { dur, .. }
            | Effect::LoseAbility { dur, .. }
            | Effect::LoseThisAbility { dur, .. }
            | Effect::LoseKeywords { dur, .. }
            | Effect::Loses { dur, .. }
            | Effect::Modify { dur, .. }
            | Effect::NoMaxHandSize { dur, .. }
            | Effect::PlayerGains { dur, .. }
            | Effect::PlayerRestrict { dur, .. }
            | Effect::Prevent { dur, .. }
            | Effect::Restrict { dur, .. }
            | Effect::SpendAsAnyColor { dur, .. }
            | Effect::SpendAsAnyType { dur, .. } => Some(dur),
            _ => None,
        }
    }
}

/// The one targeted object of a clause a trailing step delays, as
/// [target-before-delayed] chooses it before the delayed trigger.
pub fn delayed_target_mut(e: &mut Effect) -> Option<&mut Objects> {
    let x = match e {
        Effect::Destroy { what, .. } => what,
        e => e.sole_object_mut()?,
    };
    matches!(x.quant, Quant::Target { .. } | Quant::OtherTarget { .. }).then_some(x)
}

/// Which damage an event counts: combat damage is dealt as a result of
/// combat (CR 120.2a), noncombat damage as an effect of a spell or
/// ability (CR 120.2b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageKind {
    Any,
    Combat,
    Noncombat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseKind {
    Combat,
    Main,
    /// "an additional beginning phase": untap, upkeep and draw (CR 501).
    Beginning,
}

/// A step an effect adds (CR 500.9, 500.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddedStep {
    Upkeep,
    End,
}

/// What an added step comes directly after: "after this step" (CR
/// 500.9), or "after this phase" (CR 500.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPart {
    ThisStep,
    /// Each added step gets a phase of its own, created to hold it with
    /// its other steps skipped: Obeka's "that many additional upkeep steps
    /// after this phase" is that many beginning phases, one upkeep each.
    ThisPhase,
}

/// How a player goes through a library one card at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DigVerb {
    Exile,
    Reveal,
}

/// What "loses" takes away in a static: keywords, or every ability or type
/// of a kind, perhaps but those the same effect grants.
#[derive(Clone, Debug, PartialEq)]
pub enum Lost {
    Keywords(Vec<Keyword>),
    /// "all abilities"; with `other`, "all other abilities".
    All {
        other: bool,
        of: Characteristic,
    },
}

/// A value one object takes from another in `Static::HasValuesOf`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopiedValue {
    Power,
    Toughness,
    CreatureTypes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Characteristic {
    Abilities,
    CardTypes,
    CreatureTypes,
    /// "loses all land types" (Ultima, Origin of Oblivion): every land subtype (CR 205.3i).
    LandTypes,
}

#[derive(Clone, Debug, PartialEq)]
pub enum KeptMana {
    /// "this mana": what the ability just added.
    This,
    /// "unspent red mana", or any color when `None`.
    Unspent(Option<Color>),
}

/// What a type-changing effect leaves of the types before it (CR 205.1b).
#[derive(Clone, Debug, PartialEq)]
pub enum Keeps {
    /// "becomes a 4/4 red Dragon creature": the card types and subtypes it
    /// sets replace the old (CR 205.1a), and its supertypes stay, which
    /// changing card types or subtypes never changes (CR 205.4b): a
    /// legendary planeswalker is a legendary Dragon.
    Supertypes,
    /// "becomes an Island", "becomes a Coward": only subtypes are set, so
    /// only the subtypes of their set are replaced; card types, supertypes
    /// and other subtypes stay (CR 205.1a, 305.7). Tide Shaper's land is
    /// still a land, and still basic or legendary. Also "becomes a 2/2
    /// Construct artifact creature": it keeps every prior card type and
    /// subtype but replaces its creature types (CR 205.1b, last sentence),
    /// where a bare "artifact creature" keeps everything (`OtherTypes`).
    AllButSubtypesOfSet,
    /// "in addition to its other types".
    OtherTypes,
    /// "in addition to its other colors and types": the colors it sets are
    /// added too, where a color an effect gives otherwise replaces the old
    /// (CR 105.3).
    OtherColorsAndTypes,
    /// "in addition to its other creature types": only creature types are
    /// added, and every type it had stays (CR 205.1b). A color said with it
    /// replaces the old (CR 105.3): Chainer's "That creature is black and
    /// is a Nightmare in addition to its other creature types".
    OtherCreatureTypes,
    /// "that's still a land".
    Listed(Vec<Adj>),
}

/// A copy effect's "except …": values the copy has that the original does
/// not (CR 707.9).
#[derive(Clone, Debug, PartialEq)]
pub enum Exception {
    /// "except its power is equal to the total power of those creatures"
    /// (Benthic Anomaly): a power or toughness the copy has in place of the
    /// copied one, part of its copiable values (CR 707.9b).
    StatIs {
        /// Power or toughness.
        stat: Stat,
        equal_to: Amount,
    },
    /// "it's an artifact in addition to its other types".
    AlsoIs(Vec<Adj>),
    /// "it isn't legendary", "the token isn't legendary".
    IsNot(Vec<Adj>),
    /// "it has haste", "it has haste and "At the beginning …"": keywords,
    /// then quoted abilities, as Oracle text lists them.
    Has {
        keywords: Vec<Keyword>,
        abilities: Vec<Ability>,
    },
    /// "except it has this ability": the copy keeps the ability that made it.
    HasThisAbility,
    /// "it enters with an additional +1/+1 counter on it if it's a creature".
    EntersWithCounters {
        n: Amount,
        kind: CounterKind,
        cond: Option<Box<Condition>>,
    },
    /// "his name is ~": the copy keeps this card's name.
    NameIsSelf,
    /// "he's a 4/4 Spider Human Hero in addition to his other types": a size
    /// and types on top of the copied ones.
    AlsoIsSized { pt: Pt, types: Vec<Adj> },
    /// "except it's legendary", "except it's a 4/4 black Zombie", "except
    /// it's 1/1": values the copy has in place of the copied ones, part of
    /// its copiable values (CR 707.9b).
    Is { pt: Option<Pt>, adjs: Vec<Adj> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Any,
    Random,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastVerb {
    Play,
    Cast,
    /// "you may cast it from your graveyard as an Adventure" (Mosswood
    /// Dreadknight): cast with the Adventure's alternative characteristics,
    /// a choice made as the card is cast (CR 716.3) ([cast-it-from]).
    CastAsAdventure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payment {
    ManaCost,
    /// "without paying its mana cost".
    Free,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerRule {
    LifeTotalCantChange,
    CantCast(Objects),
    /// "You can't sacrifice Treasure tokens" (Quark, Humble Proprietor):
    /// the player can't, for a cost or an effect; another player still can
    /// ([cant-sacrifice]).
    CantSacrifice(Objects),
    /// "Players can't play lands." (Worms of the Earth): the special action
    /// of playing a land (CR 116.2a, 305.1), not the land entering the
    /// battlefield some other way ([cant-play-lands]).
    CantPlayLands(Objects),
    CantActivateAbilitiesOf(Objects),
    /// "can't activate abilities that aren't mana abilities" (Yuriko, Blade
    /// of the Mighty), "… aren't mana abilities or loyalty abilities"
    /// (Overwhelming Splendor): any activated ability but one of these
    /// kinds, of any object ([cant-activate-except]).
    CantActivateAbilitiesExcept(Vec<AbilityKind>),
    /// "can't draw more than one card each turn".
    CantDrawMoreThanEachTurn(u32),
    /// "can't cast more than one noncreature spell each turn".
    CantCastMoreThanEachTurn {
        n: u32,
        what: Filter,
    },
    /// "can't untap more than one artifact during their untap steps": in
    /// each of the player's own untap steps they untap at most `n` of the
    /// permanents they control that `what` describes, chosen as they
    /// determine which permanents untap (CR 502.3); the others untap as
    /// usual ([cant-untap-more-than]).
    CantUntapMoreThan {
        n: u32,
        what: Filter,
    },
    CantGainLife,
    /// "Players can't draw cards" (Omen Machine): no card is drawn, by any
    /// effect or the draw step (CR 121.1) ([cant-draw-cards]).
    CantDrawCards,
    /// "can't lose life": no exchange or new life total lowers it, and no
    /// life can be paid (CR 119.8).
    CantLoseLife,
    /// "can't lose the game", "can't win the game": no way to win or lose
    /// (CR 104.2, 104.3) ends the game for that player ([cant-lose-win]).
    CantLoseGame,
    /// "don't lose the game for having 0 or less life": the state-based
    /// action that makes a player at 0 or less life lose (CR 704.5a) does
    /// nothing to them, and any other way to lose still does
    /// ([no-loss-at-zero-life]).
    NoLossForZeroLife,
    CantWinGame,
    CantSearchLibraries,
    /// "That player can't get counters".
    CantGetCounters,
    /// "they can't attack you or planeswalkers you control": the player
    /// declares no attack on any of these (CR 508.1a).
    CantAttack(Vec<Recipient>),
}

/// Who does a thing a replacement effect watches for.
#[derive(Clone, Debug, PartialEq)]
pub enum Actor {
    Player(Player),
    /// "If an effect would create …".
    AnEffect,
    /// "it creates …", the effect just named.
    ThatEffect,
    /// "would be created", "are created instead": the text names no one.
    Passive,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Recipient {
    Objects(Objects),
    Player(Player),
    /// "target player or planeswalker": one recipient of either kind.
    Or(Vec<Recipient>),
    /// "the player or planeswalker it's attacking".
    AttackedBy(Objects),
    /// "~ deals 4 damage instead": the recipient of the effect this one
    /// replaces, named there and not again.
    Same,
    /// "tokens that are tapped and attacking": attacking whom its controller
    /// chooses as it enters (CR 508.4).
    ControllerChooses,
    /// "Target creature deals damage to itself equal to its power" (Justice
    /// Strike), "Each creature deals damage to itself" (Wave of
    /// Reckoning): the source of the damage, each one in turn when it is a
    /// set; never a second reference to the source's object
    /// ([damage-to-itself]).
    Itself,
}

impl Recipient {
    /// The objects of a recipient that is objects alone.
    pub fn objects(&self) -> Option<&Objects> {
        match self {
            Recipient::Objects(o) => Some(o),
            _ => None,
        }
    }

    pub fn objects_mut(&mut self) -> Option<&mut Objects> {
        match self {
            Recipient::Objects(o) => Some(o),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Choose {
    One,
    N(u32),
    OneOrBoth,
    OneOrMore,
    AnyNumber,
    UpTo(u32),
    /// "choose up to that many —" (Tranquil Frillback): a bound counted as
    /// the ability resolves, no more modes than there are (CR 700.2).
    UpToAmount(Amount),
    /// "Choose one. If you control a commander as you cast this spell, you
    /// may choose both instead." `may` is false for "If this spell was cast
    /// using teamwork, choose both instead.", where the caster has no choice.
    Upgrade {
        base: Box<Choose>,
        cond: Box<Condition>,
        to: Box<Choose>,
        may: bool,
    },
    /// "choose one that hasn't been chosen this turn" (Breeches, Eager
    /// Pillager), "choose one that hasn't been chosen" (Demonic Pact): no
    /// mode this object chose before, in the span `Since` names
    /// ([not-chosen-mode]).
    NotChosen(Box<Choose>, Since),
    /// "Choose three. You may choose the same mode more than once." (CR
    /// 700.2d: a mode chosen twice is done twice, in sequence).
    Repeatable(Box<Choose>),
    /// "Choose one or both. Each mode must target a different player."
    DifferentPlayers(Box<Choose>),
}

/// What `Effect::Skip` skips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skipped {
    /// The turn the replaced event named ("that turn").
    ThatTurn,
    /// The player's next `n` occurrences of `of`.
    Next { n: u32, of: Occurrence },
}

/// A turn, step or phase a player can be made to skip (CR 614.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occurrence {
    Turn,
    UntapStep,
    UpkeepStep,
    DrawStep,
    CombatPhase,
}

/// How far back `Choose::NotChosen` looks for the modes already chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    ThisTurn,
    /// Since the object came to be (CR 400.7: a new object has chosen
    /// none).
    Ever,
}

/// Who settles a choice of a player: the chooser, or chance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerPick {
    Chosen,
    AtRandom,
}

/// What a permanent tapped for mana produces instead ([produces-instead]).
#[derive(Clone, Debug, PartialEq)]
pub enum Produced {
    /// "{C} instead of any other type and amount" (Damping Sphere): this
    /// mana and no more.
    Exactly(ManaAdd),
    /// "{B} instead of any other type" (Infernal Darkness), "colorless mana
    /// instead of any other type" (Ritual of Subdual): as much as it would
    /// produce, all of one type.
    AllOfType(ManaType),
    /// "three times as much of that mana instead" (Nyxbloom Ancient).
    TimesAsMuch(u32),
}

/// One type of mana (CR 106.1b): a color, or colorless.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManaType {
    Colorless,
    Color(Color),
    /// "mana of a color of your choice" (Pulse of Llanowar): one color,
    /// picked as the mana is produced.
    ColorOfChoice,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ManaAdd {
    Symbols(Mana),
    /// "{G} or {U}", "{U} or one mana of the chosen color" (Thriving Isle):
    /// one of these, picked as it resolves.
    Or(Vec<ManaAdd>),
    /// "one mana of any color in your commander's color identity".
    Of {
        n: Amount,
        pick: Pick,
        within: Option<Palette>,
    },
    AmountOf {
        mana: Mana,
        n: Amount,
    },
    /// "adds an additional {G}": on top of the mana that triggered it.
    Additional(Box<ManaAdd>),
    /// "Double the amount of each type of unspent mana you have" (Doubling
    /// Cube): as much of each type, a color or colorless, as its
    /// controller's pool holds as it resolves, restricted or not. A
    /// restriction on spending, a rider on what it is spent on and a
    /// trigger when it is spent are not the mana's type, so the mana made
    /// has none of them (CR 106.6 and its example)
    /// ([double-unspent-mana]).
    EachTypeUnspent,
}

/// The sets whose names the Comprehensive Rules list for "a name
/// originally printed in the … expansion" (CR 206.3a–c); no other set is
/// said so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginalSet {
    ArabianNights,
    Antiquities,
    Homelands,
}

/// How the colors of added mana are picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    AnyColor,
    AnyOneColor,
    AnyCombination,
    /// "any type": colorless too.
    AnyType,
    /// "mana of the chosen color": no pick, the color is given.
    Stated,
    /// "three mana of that type": the type of mana named before, colorless too.
    ThatType,
}

/// The players a loop over "each player" / "each opponent" runs through.
fn player_loop_objects(who: &Player) -> Option<Objects> {
    let kind = match who {
        Player::Each => Noun::Player,
        Player::EachOpponent => Noun::Opponent,
        _ => return None,
    };
    Some(Objects {
        quant: Quant::Plural,
        filter: Filter {
            kind: Some(kind),
            ..Filter::default()
        },
    })
}

/// The player a clause of an each-player reveal's pass is said by
/// ([each-player-reveals]): the clauses "each player" continues there.
fn pass_subject_mut(e: &mut Effect) -> Option<&mut Player> {
    match e {
        Effect::RevealTop { who, .. }
        | Effect::LoseLife { who, .. }
        | Effect::Performed { by: who, .. }
        | Effect::May { who, .. } => Some(who),
        _ => None,
    }
}

fn pass_subject(e: &Effect) -> Option<&Player> {
    match e {
        Effect::RevealTop { who, .. }
        | Effect::LoseLife { who, .. }
        | Effect::Performed { by: who, .. }
        | Effect::May { who, .. } => Some(who),
        _ => None,
    }
}

/// Whether a clause says back what was revealed: "that card", "it", "the
/// rest", "cards revealed this way".
fn says_revealed(e: &Effect) -> bool {
    struct Says(bool);
    impl crate::walk::Visitor for Says {
        fn enter(&mut self, o: &mut Objects) -> bool {
            self.0 |= matches!(o.quant, Quant::Unresolved(_))
                || o.filter.posts.contains(&Post::Marked(Marked::Revealed));
            true
        }
    }
    let mut e = e.clone();
    let mut s = Says(false);
    crate::walk::Walk::walk(&mut e, &mut s);
    s.0
}

/// "Each player creates a 0/0 … Fractal creature token and puts a number of
/// +1/+1 counters on it equal to …" (Oversimplify): each player puts the
/// counters on the token that player created, so the two clauses are one
/// pass per player, `ForEach { players, [Create { who: That }, Performed {
/// by: That, .. }] }`. Read as two loops, `Created` was every player's
/// token, and each total went on all of them ([each-player-creates]).
///
/// "each opponent exiles a card from their hand and may play that card"
/// (Lightstall Inquisitor) is the same: each opponent may play the card that
/// opponent exiled, `ForEach { players, [Performed { by: That, .. }, May {
/// who: That, .. }] }`.
pub fn each_player_creates(es: &mut Vec<Effect>) {
    struct HasRef(Hint, bool);
    impl crate::walk::Visitor for HasRef {
        fn enter(&mut self, o: &mut Objects) -> bool {
            self.1 |= o.quant == Quant::Unresolved(self.0);
            true
        }
    }
    let refers = |e: &Effect, h: Hint| {
        let mut e = e.clone();
        let mut has = HasRef(h, false);
        crate::walk::Walk::walk(&mut e, &mut has);
        has.1
    };
    let mut i = 0;
    while i + 1 < es.len() {
        // "each player reveals the top card of their library, loses life
        // equal to that card's mana value, then puts it into their hand"
        // (Duskmantle Seer), "Each player reveals the top five cards of
        // their library, puts all land cards revealed this way onto the
        // battlefield tapped, and exiles the rest" (Clear the Land): each
        // player's own revealed cards, so the reveal and every clause after
        // it with the same subject are one pass per player
        // ([each-player-reveals]).
        if let Effect::RevealTop {
            who,
            whose: Player::That,
            ..
        } = &es[i]
        {
            if let Some(each) = player_loop_objects(who) {
                let who = who.clone();
                let run = es[i + 1..]
                    .iter()
                    .take_while(|e| pass_subject(e) == Some(&who))
                    .count();
                if run > 0 && es[i + 1..=i + run].iter().any(says_revealed) {
                    let mut then: Vec<Effect> = es.drain(i..=i + run).collect();
                    for e in then.iter_mut() {
                        if let Some(w) = pass_subject_mut(e) {
                            *w = Player::That;
                        }
                    }
                    es.insert(
                        i,
                        Effect::ForEach {
                            order: ClauseOrder::Leading,
                            each,
                            then,
                        },
                    );
                    i += 1;
                    continue;
                }
            }
        }
        let pair = match (&es[i], &es[i + 1]) {
            (Effect::Create { who, .. }, Effect::Performed { by, effect }) if who == by => {
                refers(effect, Hint::Created)
            }
            (Effect::Performed { by, .. }, Effect::May { who, then }) if who == by => {
                then.iter().any(|e| refers(e, Hint::Antecedent))
            }
            _ => false,
        };
        let each = match &es[i] {
            Effect::Create { who, .. } | Effect::Performed { by: who, .. } if pair => {
                player_loop_objects(who)
            }
            _ => None,
        };
        if let Some(each) = each {
            let mut then: Vec<Effect> = es.drain(i..i + 2).collect();
            for e in then.iter_mut() {
                if let Effect::Create { who, .. }
                | Effect::Performed { by: who, .. }
                | Effect::May { who, .. } = e
                {
                    *who = Player::That;
                }
            }
            es.insert(
                i,
                Effect::ForEach {
                    order: ClauseOrder::Leading,
                    each,
                    then,
                },
            );
        }
        i += 1;
    }
}

/// "Until end of turn, other Elves you control gain vigilance and get
/// +1/+1 for each +1/+1 counter on ~" (Haldir, Lórien Lieutenant): the
/// "for each" counts the pump alone, so the keyword is granted once,
/// outside the loop, even when nothing is counted ([grant-outside-loop]).
/// A loop around one pump that also grants keywords becomes the grant,
/// then the loop around the bare pump.
pub fn grant_outside_loop(es: &mut Vec<Effect>) {
    let mut i = 0;
    while i < es.len() {
        let body = match &mut es[i] {
            Effect::ForEach {
                order: ClauseOrder::Trailing,
                then,
                ..
            }
            | Effect::Repeat { then, .. } => then,
            _ => {
                i += 1;
                continue;
            }
        };
        let [Effect::Modify {
            what,
            pt: Some(_),
            gains,
            dur,
        }] = body.as_mut_slice()
        else {
            i += 1;
            continue;
        };
        if gains.is_empty() {
            i += 1;
            continue;
        }
        let grant = Effect::Modify {
            what: what.clone(),
            pt: None,
            gains: std::mem::take(gains),
            dur: dur.clone(),
        };
        es.insert(i, grant);
        i += 2;
    }
}

/// "you may search your library for a basic land card, reveal it, then
/// shuffle and put that card on top. If you control a Dragon, put that
/// card onto the battlefield tapped instead" (Embermouth Sentinel): an
/// `Instead` after a "may" of several instructions, which says only the
/// last of them again, replaces that one, so it goes inside the "may"
/// after it ([instead-last-of-may]). One that restates them all is
/// [instead-restates].
pub fn instead_in_may(es: &mut Vec<Effect>) {
    let mut i = 0;
    while i + 1 < es.len() {
        let fits = match (&es[i], &es[i + 1]) {
            (Effect::May { then, .. }, Effect::Instead { then: again, .. }) => {
                then.len() >= 2
                    && again.len() == 1
                    && then.last().is_some_and(|l| {
                        std::mem::discriminant(l) == std::mem::discriminant(&again[0])
                    })
            }
            _ => false,
        };
        if fits {
            let instead = es.remove(i + 1);
            if let Effect::May { then, .. } = &mut es[i] {
                then.push(instead);
            }
        }
        i += 1;
    }
}

/// "Target opponent sacrifices a creature of their choice. If they can't,
/// they lose 2 life and you draw a card. Then repeat this process for an
/// enchantment and a planeswalker" (Invoke Despair): the instructions said
/// again with the first object they name made the one `alts` says, and the
/// target player chosen once is `That` player ([repeat-process-for]).
/// `None` where the instructions name no one object.
pub fn process_for(process: &[Effect], alts: &[Vec<Adj>]) -> Option<Vec<Effect>> {
    struct Swap<'a> {
        alts: &'a [Vec<Adj>],
        done: bool,
    }
    impl crate::walk::Visitor for Swap<'_> {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if !self.done && o.quant == Quant::One {
                o.filter.alts = self.alts.to_vec();
                self.done = true;
            }
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn player(&mut self, p: &mut Player) {
            if matches!(p, Player::Target | Player::TargetOpponent) {
                *p = Player::That;
            }
        }
    }
    use crate::walk::Walk;
    let mut again = process.to_vec();
    let mut swap = Swap { alts, done: false };
    for e in again.iter_mut() {
        e.walk(&mut swap);
    }
    swap.done.then_some(again)
}

/// The same objects named again after their first mention: a target player
/// is targeted once (CR 115.1), so every later copy says `That` player
/// ([target-opponent-choice]). Spoils of Evil's "For each artifact or
/// creature card in target opponent's graveyard, add {C} and you gain 1
/// life" counts the one graveyard twice.
pub fn targeted_again(o: &Objects) -> Objects {
    struct Again;
    impl crate::walk::Visitor for Again {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn player(&mut self, p: &mut Player) {
            if matches!(p, Player::Target | Player::TargetOpponent) {
                *p = Player::That;
            }
        }
    }
    use crate::walk::Walk;
    let mut again = o.clone();
    again.walk(&mut Again);
    again
}

/// The kind of the first one object instructions name: what
/// [`process_for`] swaps.
pub fn first_one_alts(es: &[Effect]) -> Option<Vec<Vec<Adj>>> {
    struct First(Option<Vec<Vec<Adj>>>);
    impl crate::walk::Visitor for First {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if self.0.is_none() && o.quant == Quant::One {
                self.0 = Some(o.filter.alts.clone());
            }
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
    }
    use crate::walk::Walk;
    let mut f = First(None);
    for e in es.to_vec().iter_mut() {
        e.walk(&mut f);
    }
    f.0
}

/// An object whose own words say X: "up to X basic land cards", "a
/// permanent card with mana value X or less".
pub fn says_x(o: &Objects) -> bool {
    struct SaysX(bool);
    impl crate::walk::Visitor for SaysX {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn amount(&mut self, a: &mut Amount) {
            self.0 |= *a == Amount::X;
        }
    }
    use crate::walk::Walk;
    let mut x = SaysX(false);
    o.clone().walk(&mut x);
    x.0
}

/// Whether effects say X anywhere outside a quoted ability.
pub fn effects_say_x(es: &[Effect]) -> bool {
    struct X(bool);
    impl crate::walk::Visitor for X {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn amount(&mut self, a: &mut Amount) {
            self.0 |= *a == Amount::X;
        }
        // "create an X/X black Demon", "gets +X/+X": a size says X too.
        fn effect(&mut self, e: &mut Effect) {
            let pt = match e {
                Effect::Create { token, .. }
                | Effect::CreateNamed { token, .. }
                | Effect::CreateAttached { token, .. } => token.pt,
                Effect::Modify { pt, .. } | Effect::Becomes { pt, .. } => *pt,
                _ => None,
            };
            let x = |p: crate::lex::PtPart| {
                matches!(p, crate::lex::PtPart::X | crate::lex::PtPart::MinusX)
            };
            self.0 |= pt.is_some_and(|pt| x(pt.power) || x(pt.toughness));
        }
    }
    use crate::walk::Walk;
    let mut x = X(false);
    for e in es {
        e.clone().walk(&mut x);
    }
    x.0
}

/// "When this creature enters, it deals X damage divided as you choose
/// among up to X target creatures, where X is its power" (Ravenous
/// Gigantotherium): a `Where` whose sentence counts the ability's targets
/// by X is the whole ability's, `Ability::Where` outside the `Let` that
/// binds them, since the number of targets is fixed as the ability is put
/// on the stack (CR 601.2c) ([where-x-binds]). Only where `where_inside`
/// gives the parsed list back: the ability's one `Where`, last in its
/// list and from the first effect that says X (it holds the rest of the
/// list where its sentence brings in what X counts), and an X that names
/// no object but this one. Run on the resolved tree, before binding.
pub fn where_over_targets(a: &mut Ability) {
    if let Ability::Labelled { ability, .. } = a {
        return where_over_targets(ability);
    }
    let Some(es) = a.effects_mut() else { return };
    let mut wheres = es
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Effect::Where { .. }));
    let (Some((i, _)), None) = (wheres.next(), wheres.next()) else {
        return;
    };
    let Effect::Where { then, x } = &es[i] else {
        unreachable!("found above");
    };
    struct TargetByX(bool);
    impl crate::walk::Visitor for TargetByX {
        fn enter(&mut self, o: &mut Objects) -> bool {
            // Only the count: an X in a target's filter ("target creature
            // card with mana value X or less") is checked again as the
            // ability resolves (CR 608.2b; Julian Bashir's ruling), so its
            // `Where` stays the effect's.
            self.0 |= matches!(
                o.quant,
                Quant::Target { n: Amount::X, .. }
                    | Quant::OtherTarget { n: Amount::X, .. }
                    | Quant::AnyTarget { n: Amount::X, .. }
            );
            true
        }
    }
    // An X said of another object would name it before what introduces
    // it, which a pointer counts back to; a set it only counts introduces
    // nothing. The counters on this object are
    // no other object's: "where X is the number of verse counters on this
    // enchantment" (Recantation) is as fixed at targeting as its power
    // would be (CR 601.2c, before the sacrifice at 601.2h).
    struct OnlySelf(bool);
    impl crate::walk::Visitor for OnlySelf {
        fn enter(&mut self, o: &mut Objects) -> bool {
            let on_self = matches!(o.filter.kind, Some(Noun::Counter(_)))
                && !o.filter.posts.is_empty()
                && o.filter.posts.iter().all(|p| {
                    matches!(p, Post::On(on) if on.quant == Quant::SelfRef && on.filter == Filter::default())
                });
            // A set X only counts by its words, and whose players are no
            // one chosen or said before, is no object a binder holds: "where
            // X is the number of colors among permanents you control"
            // (Prismabasher).
            let counted = matches!(o.quant, Quant::Plural | Quant::All);
            self.0 &= o.quant == Quant::SelfRef || on_self || counted;
            true
        }
        fn player(&mut self, p: &mut Player) {
            self.0 &= matches!(
                p,
                Player::You | Player::Each | Player::EachOpponent | Player::EachOtherPlayer
            );
        }
    }
    use crate::walk::Walk;
    let mut by_x = TargetByX(false);
    for e in then {
        e.clone().walk(&mut by_x);
    }
    let mut only = OnlySelf(true);
    x.clone().walk(&mut only);
    let exact = i + 1 == es.len()
        && then
            .first()
            .is_some_and(|e| effects_say_x(std::slice::from_ref(e)))
        && !effects_say_x(&es[..i]);
    if !(by_x.0 && only.0 && exact) {
        return;
    }
    let Effect::Where { then, x } = es.remove(i) else {
        unreachable!("found above");
    };
    for (k, e) in then.into_iter().enumerate() {
        es.insert(i + k, e);
    }
    let inner = std::mem::replace(a, Ability::Keywords(Vec::new()));
    *a = Ability::Where {
        x,
        ability: Box::new(inner),
    };
}

/// `where_over_targets` undone: the ability under an `Ability::Where`
/// with its X defined in its list again, around the rest of the list from
/// the first effect that says X, the sentence the text defines it in.
pub fn where_inside(x: &Amount, a: &Ability) -> Ability {
    fn list(a: &mut Ability) -> Option<&mut Vec<Effect>> {
        match a {
            Ability::Let { ability, .. } | Ability::Labelled { ability, .. } => list(ability),
            a => a.effects_mut(),
        }
    }
    let mut a = a.clone();
    if let Some(es) = list(&mut a) {
        let says = |e: &Effect| effects_say_x(std::slice::from_ref(e));
        if let Some(i) = es.iter().position(says) {
            let then = es.split_off(i);
            es.push(Effect::Where { then, x: x.clone() });
        }
    }
    a
}

/// "Search your library for up to X basic land cards, where X is the
/// number of lands you control, put them onto the battlefield tapped,
/// then shuffle" (Boundless Realms): what the `Where`'s sentence finds is
/// counted by X, so everything said of it after is inside that `Where`
/// too, and its binder can be bound there ([where-x-binds]). Only where
/// nothing after defines another X.
pub fn where_holds_the_rest(es: &mut Vec<Effect>) {
    struct CountedByX(bool);
    impl crate::walk::Visitor for CountedByX {
        fn enter(&mut self, o: &mut Objects) -> bool {
            let reference = matches!(
                o.quant,
                Quant::Unresolved(_) | Quant::SelfRef | Quant::Itself
            );
            if !reference {
                self.0 |= says_x(o);
            }
            // Its own words only: an object inside them is said there.
            false
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
    }
    struct HasWhere(bool);
    impl crate::walk::Visitor for HasWhere {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn effect(&mut self, e: &mut Effect) {
            self.0 |= matches!(e, Effect::Where { .. });
        }
    }
    use crate::walk::Walk;
    let Some(i) = es.iter().position(|e| matches!(e, Effect::Where { .. })) else {
        return;
    };
    if i + 1 == es.len() {
        return;
    }
    let Effect::Where { then, .. } = &es[i] else {
        unreachable!("found above");
    };
    let mut c = CountedByX(false);
    for e in then.clone().iter_mut() {
        e.walk(&mut c);
    }
    let mut w = HasWhere(false);
    for e in es[i + 1..].to_vec().iter_mut() {
        e.walk(&mut w);
    }
    if !c.0 || w.0 {
        return;
    }
    let rest = es.split_off(i + 1);
    if let Effect::Where { then, .. } = &mut es[i] {
        then.extend(rest);
    }
}

/// "If you do, draw X cards, then you may put a permanent card with mana
/// value X or less from your hand onto the battlefield, where X is the
/// sacrificed creature's mana value" (Venom, Lethal Protector): the
/// definition said in a closing "may" clause is the sentence's, so it goes
/// around every clause from the first that says X, the "may" included
/// (CR 107.3i) ([where-x-binds]). Only where the list has no other `Where`.
pub fn where_before_may(es: &mut Vec<Effect>) {
    struct HasWhere(bool);
    impl crate::walk::Visitor for HasWhere {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn effect(&mut self, e: &mut Effect) {
            self.0 |= matches!(e, Effect::Where { .. });
        }
    }
    use crate::walk::Walk;
    let lone_where = |e: &Effect| matches!(e, Effect::May { then, .. } if matches!(then.as_slice(), [Effect::Where { .. }]));
    let Some(m) = es.iter().rposition(lone_where) else {
        return;
    };
    let before = &es[..m];
    // "You may reveal up to two creature cards with mana value X or less
    // from among them, where X is …. Put the revealed cards into your
    // hand, then shuffle." (Knight-Errant of Eos): X is defined whether or
    // not the option is taken, and what it counted is said of after the
    // "may", so the `Where` goes around the "may" even when nothing before
    // says X. Not before "If you do" (Sanctum of Calm Waters), which
    // answers the "may" itself and says nothing X counted.
    let answers = matches!(
        es.get(m + 1),
        None | Some(
            Effect::IfYouDo(_)
                | Effect::IfYouDont(_)
                | Effect::WhenYouDo(_)
                | Effect::WhenYouDoIf { .. }
        )
    );
    let i = match before
        .iter()
        .position(|e| effects_say_x(std::slice::from_ref(e)))
    {
        Some(i) => i,
        None if !answers => m,
        None => return,
    };
    let mut w = HasWhere(false);
    for e in before.to_vec().iter_mut() {
        e.walk(&mut w);
    }
    if w.0 {
        return;
    }
    let mut tail = es.split_off(i);
    let after = tail.split_off(m - i + 1);
    let Some(Effect::May { who, then }) = tail.pop() else {
        unreachable!("checked above");
    };
    let Some(Effect::Where { then: inner, x }) = then.into_iter().next() else {
        unreachable!("checked above");
    };
    tail.push(Effect::May { who, then: inner });
    es.push(Effect::Where { then: tail, x });
    es.extend(after);
}

/// `where_holds_the_rest` in every branch's list as well as the ability's:
/// "If you do, exile the top X cards of your library, where X is …. You
/// may play those cards this turn" (Rotisserie Elemental) is one branch
/// whose second sentence plays what X counted.
pub fn where_holds_the_rest_in_branches(es: &mut Vec<Effect>) {
    where_before_may(es);
    where_holds_the_rest(es);
    for e in es.iter_mut() {
        match e {
            Effect::IfYouDo(then)
            | Effect::IfYouDont(then)
            | Effect::WhenYouDo(then)
            | Effect::Otherwise(then)
            | Effect::May { then, .. }
            | Effect::If { then, .. } => where_holds_the_rest_in_branches(then),
            _ => {}
        }
    }
}

/// "Separate all creature cards in your graveyard into two piles. Exile
/// the pile of an opponent's choice and return the other to the
/// battlefield" (Death or Glory): the opponent chooses one pile, as "An
/// opponent chooses one of those piles. Put that pile …" (Steam Augury)
/// says, so "the other" is the rest of that choice. Only where a move of
/// "the other" follows; "all creatures in the pile of that player's
/// choice" (Do or Die) names no rest ([pile-of-choice]).
pub fn pile_of_choice(es: &mut Vec<Effect>) {
    let at = (1..es.len().saturating_sub(1)).find(|&i| {
        matches!(&es[i - 1], Effect::SeparatePiles { .. })
            && matches!(&es[i + 1], Effect::Move { what, .. } if what.quant == Quant::Unresolved(Hint::Rest))
            && matches!(&es[i], Effect::Exile(o) | Effect::Move { what: o, .. }
                if o.quant == Quant::Unresolved(Hint::Antecedent)
                    && o.filter.kind == Some(Noun::Pile)
                    && o.filter.alts.is_empty()
                    && matches!(o.filter.posts.as_slice(), [Post::ChosenBy(_)]))
    });
    let Some(i) = at else { return };
    let (Effect::Exile(o) | Effect::Move { what: o, .. }) = &mut es[i] else {
        return;
    };
    let Some(Post::ChosenBy(by)) = o.filter.posts.pop() else {
        return;
    };
    let piles = Objects {
        quant: Quant::Unresolved(Hint::Antecedent),
        filter: Filter {
            kind: Some(Noun::Pile),
            ..Filter::default()
        },
    };
    es.insert(
        i,
        Effect::Performed {
            by,
            effect: Box::new(Effect::Choose(Choice::Objects(Objects {
                quant: Quant::N(Amount::N(1)),
                filter: Filter {
                    posts: vec![Post::FromAmong(Box::new(piles))],
                    ..Filter::default()
                },
            }))),
        },
    );
}

/// "Starting with you, each player chooses up to one permanent …. Exile
/// those permanents." (The Legend of Yangchen), "Each opponent chooses a
/// creature card in their graveyard. Put those cards onto the battlefield
/// under your control." (Dredge the Mire): a reference back in the next
/// sentence is every object the players chose, `Each` with
/// `Marked(Chosen)`, as "Destroy each permanent chosen this way" says it. A
/// bare `Antecedent` was the last player's choice alone
/// ([each-player-chose]).
/// "For each opponent, choose a creature that player controls. Create a
/// token that's a copy of one of those creatures, except its power is equal
/// to the total power of those creatures" (Benthic Anomaly): "those
/// creatures" are every creature chosen in the loop, `Each` with
/// `Marked(Chosen)`, not the last one alone ([each-player-chose]).
pub fn chosen_for_each_player(es: &mut [Effect]) {
    /// The chosen object's adjectives, and its noun when the loop is over
    /// objects: "you choose a nonland card from it for each card discarded
    /// this way. That player discards those cards" (Last Rites) says the
    /// chosen cards by their noun alone.
    struct Those(Vec<Vec<Adj>>, Option<Noun>);
    impl crate::walk::Visitor for Those {
        fn enter(&mut self, o: &mut Objects) -> bool {
            let said = o.filter.alts == self.0
                || (self.1.is_some() && o.filter.alts.is_empty() && o.filter.kind == self.1);
            if o.quant == Quant::Unresolved(Hint::Antecedent)
                && o.filter.posts.is_empty()
                && o.filter.or.is_none()
                && said
            {
                o.quant = Quant::Each;
                o.filter.posts.push(Post::Marked(Marked::Chosen));
            }
            // "For each opponent, choose a land card that player owns
            // exiled this way. You may play the chosen cards …" (Ensign
            // Pavel Chekov): said as chosen already, every card chosen in
            // the loop, not one bound outside it.
            if matches!(o.quant, Quant::Unresolved(_))
                && o.filter.alts.is_empty()
                && o.filter.or.is_none()
                && o.filter.posts == [Post::Marked(Marked::Chosen)]
            {
                o.quant = Quant::Each;
            }
            true
        }
    }
    let Some(i) = es.iter().position(|e| {
        matches!(e, Effect::ForEach { each, then, .. }
            if matches!(&then[..], [Effect::Choose(Choice::Objects(x))]
                if x.quant == Quant::One
                    || matches!(each.filter.kind, Some(Noun::Opponent | Noun::Player))))
    }) else {
        return;
    };
    let Effect::ForEach { each, then, .. } = &es[i] else {
        return;
    };
    let [Effect::Choose(Choice::Objects(x))] = &then[..] else {
        return;
    };
    let players = matches!(each.filter.kind, Some(Noun::Opponent | Noun::Player));
    let mut v = Those(
        x.filter.alts.clone(),
        if players { None } else { x.filter.kind.clone() },
    );
    for e in &mut es[i + 1..] {
        // "That creature's owner puts it …" (Tolarian Contempt): one
        // creature at a time, said in the singular; left alone.
        if matches!(
            e,
            Effect::Performed {
                by: Player::OwnerOf(_) | Player::ControllerOf(_),
                ..
            }
        ) {
            continue;
        }
        crate::walk::Walk::walk(e, &mut v);
    }
}

/// "For each non-Saga permanent, choose a counter on it. You may put an
/// additional counter of that kind on that permanent." (The Caves of
/// Androzani): the counter is chosen once per permanent, so what is done
/// with it is too; the sentences after the loop go inside it
/// ([chosen-counter]).
pub fn counter_chosen_in_loop(es: &mut Vec<Effect>) {
    let Some(i) = es.iter().position(|e| {
        matches!(e, Effect::ForEach { then, .. } if matches!(then.last(), Some(Effect::Choose(Choice::CounterOn(_)))))
    }) else {
        return;
    };
    let rest: Vec<Effect> = es.drain(i + 1..).collect();
    if let Effect::ForEach { then, .. } = &mut es[i] {
        then.extend(rest);
    }
}

pub fn each_player_chose(es: &mut [Effect]) {
    struct Those(bool);
    impl crate::walk::Visitor for Those {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if self.0 {
                return false;
            }
            self.0 = true;
            if o.quant == Quant::Unresolved(Hint::Antecedent)
                && o.filter.posts.is_empty()
                && o.filter.or.is_none()
            {
                o.quant = Quant::Each;
                o.filter.posts.push(Post::Marked(Marked::Chosen));
            }
            false
        }
    }
    fn chose(e: &Effect) -> bool {
        match e {
            Effect::StartingWith { then, .. } => matches!(&then[..], [x] if chose(x)),
            Effect::Performed {
                by: Player::Each | Player::EachOpponent,
                effect,
            } => matches!(**effect, Effect::Choose(Choice::Objects(_))),
            _ => false,
        }
    }
    for e in es.iter_mut() {
        if let Effect::Labelled { then, .. } = e {
            each_player_chose(then);
        }
    }
    for i in 1..es.len() {
        // "and sacrifices it" continues the chooser's own clause.
        let continued = matches!(
            es[i],
            Effect::Performed { .. }
                | Effect::Sacrifice {
                    who: Player::Each | Player::EachOpponent,
                    ..
                }
        );
        if chose(&es[i - 1]) && !continued {
            crate::walk::Walk::walk(&mut es[i], &mut Those(false));
        }
    }
}

/// "Choose target creature you control and target creature you don't
/// control. … Then those creatures fight each other": the fight is both
/// targets, `Listed` ([choose-targets], [fight-each-other]). `false` when a
/// later clause says "each of those creatures deals damage … to the
/// other" (Grim Contest), which no node holds: one source and `Rest` would
/// be one creature's damage.
pub fn choose_targets_listed(es: &mut [Effect]) -> bool {
    let Some(i) = es
        .iter()
        .position(|e| matches!(e, Effect::Choose(Choice::Targets(_))))
    else {
        return true;
    };
    for e in es[i + 1..].iter_mut() {
        match e {
            Effect::FightEachOther(o) if o.quant == Quant::Unresolved(Hint::Antecedent) => o.quant = Quant::Unresolved(Hint::Listed),
            Effect::Damage { to, .. }
                if to
                    .iter()
                    .any(|t| matches!(t, Recipient::Objects(o) if o.quant == Quant::Unresolved(Hint::Rest))) =>
            {
                return false
            }
            _ => {}
        }
    }
    true
}

/// The renderer's inverse of `each_player_creates`: the pass per player is
/// said "each player creates … and puts …", as the card says it.
pub fn each_player_creates_said(es: &mut Vec<Effect>) {
    let mut i = 0;
    while i < es.len() {
        let who = match &es[i] {
            Effect::ForEach { each, then, .. } => match &then[..] {
                [Effect::Create {
                    who: Player::That, ..
                }, Effect::Performed {
                    by: Player::That, ..
                }]
                | [Effect::Performed {
                    by: Player::That, ..
                }, Effect::May {
                    who: Player::That, ..
                }] => [Player::Each, Player::EachOpponent]
                    .into_iter()
                    .find(|p| player_loop_objects(p).as_ref() == Some(each)),
                // [each-player-reveals]
                [Effect::RevealTop {
                    who: Player::That,
                    whose: Player::That,
                    ..
                }, rest @ ..]
                    if !rest.is_empty()
                        && rest.iter().all(|e| pass_subject(e) == Some(&Player::That)) =>
                {
                    [Player::Each, Player::EachOpponent]
                        .into_iter()
                        .find(|p| player_loop_objects(p).as_ref() == Some(each))
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(who) = who {
            let Effect::ForEach { mut then, .. } = es.remove(i) else {
                unreachable!()
            };
            let reveal = matches!(then.first(), Some(Effect::RevealTop { .. }));
            for e in then.iter_mut() {
                if reveal {
                    if let Some(w) = pass_subject_mut(e) {
                        *w = who.clone();
                    }
                } else if let Effect::Create { who: w, .. }
                | Effect::Performed { by: w, .. }
                | Effect::May { who: w, .. } = e
                {
                    *w = who.clone();
                }
            }
            let n = then.len();
            es.splice(i..i, then);
            i += n;
        } else {
            i += 1;
        }
    }
}

/// "If you would create a Clue, Food, or Treasure token, instead create one
/// of each" (Academy Manufactor): that many of each predefined token the
/// replaced event names (CR 111.10), each a `Create` of the same token "create
/// a Treasure token" reads into, and never the replaced token itself (a Food
/// copy of Carrot Cake still makes a plain Food). The Scryfall ruling says
/// it: "you will instead create that many Clue tokens, that many Food
/// tokens, and that many Treasure tokens" ([one-of-each]).
pub fn one_of_each(event: &Event, who: &Player) -> Option<Vec<Effect>> {
    let Event::Creates { what, .. } = event else {
        return None;
    };
    if what.filter.kind != Some(Noun::Token)
        || what.filter.alts.len() < 2
        || !what.filter.posts.is_empty()
    {
        return None;
    }
    what.filter
        .alts
        .iter()
        .map(|alt| match alt.as_slice() {
            [Adj::Subtype(s)] => Some(Effect::Create {
                who: who.clone(),
                n: Amount::ThatMany,
                token: Token {
                    tapped: false,
                    pt: None,
                    colors: Vec::new(),
                    types: vec![s.clone()],
                    keywords: Vec::new(),
                    abilities: Vec::new(),
                    named: Some(s.clone()),
                    attacking: None,
                },
            }),
            _ => None,
        })
        .collect()
}

/// What a card lets its player do with it from the opening hand (CR 103.6).
#[derive(Clone, Debug, PartialEq)]
pub enum OpeningHandAction {
    /// Begin the game with it on the battlefield (CR 103.6a): only if you
    /// aren't the starting player when `not_starting_player` (Gemstone
    /// Caverns), with `counters` on it, and `if_you_do` after.
    BeginOnBattlefield {
        not_starting_player: bool,
        counters: Option<(Amount, CounterKind)>,
        if_you_do: Vec<Effect>,
    },
    /// Reveal it (CR 103.6b), setting up what follows "If you do" (the
    /// delayed triggers at the first upkeep, the Chancellors').
    Reveal(Vec<Effect>),
    /// "Any time you could mulligan and this card is in your hand, you may
    /// exile all the cards from your hand, then draw that many cards"
    /// (Serum Powder): an action its owner may take whenever they would
    /// declare whether they take a mulligan, in any round of them, besides
    /// taking one or not (CR 103.5b) ([any-time-could-mulligan]).
    AnyTimeCouldMulligan(Vec<Effect>),
}

/// The turn an extra turn comes after (CR 500.7).
#[derive(Clone, Debug, PartialEq)]
pub enum TurnRef {
    /// "after this one": the turn the effect happens in, and the reading
    /// when no turn is named.
    ThisOne,
    /// "After that turn": the turn just named, as the controlled player's
    /// next turn `ControlPlayerNextTurn` names (Emrakul, the Promised End).
    That,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tapped: bool,
    pub pt: Option<Pt>,
    pub colors: Vec<Color>,
    pub types: Vec<String>,
    pub keywords: Vec<Keyword>,
    pub abilities: Vec<Ability>,
    /// Treasure, Food, Clue and the other predefined tokens.
    pub named: Option<String>,
    /// "that's tapped and attacking that player or a planeswalker they control".
    pub attacking: Option<Recipient>,
}

/// Which declaration `Static::AtMostDeclared` bounds.
#[derive(Clone, Debug, PartialEq)]
pub enum Declaration {
    /// The attackers, or only those attacking `at` ("attack you", "attack
    /// ~"); creatures attacking anything else are not counted (Crawlspace's
    /// ruling).
    Attackers {
        at: Option<Recipient>,
    },
    Blockers,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Restriction {
    /// "can attack as though it didn't have defender".
    AttacksDespiteDefender,
    /// "Creatures with plainswalk can be blocked as though they didn't have
    /// plainswalk" (Great Wall): the landwalk keyword (CR 702.14) named
    /// doesn't stop blocks ([blocked-despite-landwalk]).
    BlockedDespite(String),
    /// "can't be the target of spells or abilities your opponents
    /// control", "can't be the targets of spells or abilities": no such
    /// spell or ability may choose it as a target (CR 115.1,
    /// [cant-be-target-of]).
    CantBeTargetOf(Filter),
    CantBlock,
    CantAttack,
    CantAttackOrBlock,
    CantBeBlocked,
    CantBeBlockedExceptBy(Filter),
    /// "can't be attacked" (The Aetherspark): no creature may attack it, though
    /// it is a planeswalker (CR 508.1b).
    CantBeAttacked,
    CantBeCountered,
    /// "This spell can't be copied" (Choreographed Sparks): no effect may
    /// put a copy of it onto the stack (CR 707.10) ([cant-be-copied]).
    CantBeCopied,
    /// "can't be sacrificed": no effect or cost may sacrifice it.
    CantBeSacrificed,
    /// "doesn't untap during your untap step", "… its controller's untap
    /// step": whose untap step, which for an Aura on another player's
    /// creature are not the same player.
    DoesntUntap(Player),
    AttacksEachCombat,
    AttacksThisTurn,
    /// "attacks ~ during its controller's next turn if able" (Kytheon,
    /// Hero of Akros's +2): a requirement on that turn's attacks (CR
    /// 508.1d), and on what it attacks.
    AttacksNextTurn(Objects),
    BlocksEachCombat,
    /// "blocks this turn if able" (Culling Mark), "blocks this creature
    /// this turn if able" (Torchling): a requirement on that turn's blocks
    /// (CR 509.1c), and with an object, on which attacker it blocks
    /// ([blocks-this-turn]).
    BlocksThisTurn(Option<Objects>),
    /// "That token attacks this combat if able" (Howlsquad Heavy), "blocks
    /// it this combat if able" (Fighter Class): the requirement holds for
    /// this combat's declaration only (CR 508.1d, 509.1c), not a later
    /// combat of the turn ([this-combat-if-able]). With a player, it
    /// attacks that player ("choose an opponent at random. This creature
    /// attacks that player this combat if able", Raving Dead).
    AttacksThisCombat(Option<Player>),
    BlocksThisCombat(Option<Objects>),
    CantBeRegenerated,
    CanBlockOnly(Filter),
    CantBeBlockedBy(Filter),
    CantBeBlockedByMoreThanOne,
    /// "can't be blocked except by three or more creatures" (Pathrazer of
    /// Ulamog): a block by fewer is illegal (CR 509.1b), as menace is for
    /// two ([blocked-by-at-least]).
    CantBeBlockedByFewerThan(u32),
    /// "can't attack alone", "can't block alone", "can't attack or block
    /// alone": it may be declared an attacker (a blocker) only beside
    /// another creature declared with it (CR 506.5, 508.1c, 509.1b)
    /// ([alone]).
    CantAttackAlone,
    CantBlockAlone,
    CantAttackOrBlockAlone,
    /// "All creatures able to block this creature do so" (Lure, Prized
    /// Unicorn): a requirement on every creature of the filter that could
    /// block the restricted object, which blocks it if able (CR 509.1c)
    /// ([all-able-block]).
    MustBeBlockedByAll(Filter),
    /// "assigns combat damage equal to its toughness rather than its power"
    /// (Doran, the Siege Tower): CR 510.1a's power, read as toughness
    /// ([damage-by-toughness]).
    AssignsDamageByToughness,
    /// "assigns no combat damage this turn" (Ophidian): it assigns none in
    /// the combat damage step (CR 510.1a) ([assigns-no-combat-damage]).
    AssignsNoCombatDamage,
    CanBlockAdditional(Amount),
    /// "can block any number of creatures": no bound on how many it
    /// blocks, where an X would be a number someone chooses.
    CanBlockAnyNumber,
    Unless(Box<Restriction>, Condition),
    /// "can't attack you unless their controller pays {2} for each …".
    UnlessPays {
        rule: Box<Restriction>,
        who: Player,
        cost: Vec<Cost>,
        per: Option<Objects>,
    },
    CantAttackPlayer(Player),
    /// "can't attack a player it has already attacked this turn" (Port
    /// Razer): only a player it hasn't attacked in an earlier combat this
    /// turn.
    CantAttackPlayerAttackedThisTurn,
    NoActivatedAbilities,
    MayNotUntap,
    /// "can't become untapped" (Frozen in Ice, Blossombind): no effect,
    /// cost or untap step may untap it (CR 701.26b), unlike
    /// `DoesntUntap`, which is only the untap step ([cant-become-untapped]).
    CantBecomeUntapped,
    DoesntUntapNext,
    /// "This land doesn't untap during your next untap step" (Cinder
    /// Marsh), "… during that player's next untap step": during that
    /// player's next untap step, whoever controls the object then. If
    /// another player controls it during that step it untaps as normal,
    /// and the effect ends with that step either way (Arbalest Elite's
    /// ruling); `DoesntUntapNext` is its controller's step instead
    /// ([doesnt-untap-next-of]).
    DoesntUntapNextOf(Player),
    /// "can't block creatures you control".
    CantBlockAny(Filter),
    /// "Target creature can't block this creature this turn", "Creatures
    /// with power less than this creature's power can't block it": a
    /// restriction on blocking one attacker (CR 509.1b).
    CantBlockObject(Objects),
    /// "can't attack you or planeswalkers you control": any of these.
    CantAttackAnyOf(Vec<Recipient>),
    /// "attack a player other than you if able".
    AttacksPlayerOtherThan(Player),
    /// "can't be activated unless they're mana abilities": the rule on a
    /// set of activated abilities that spares mana abilities.
    NoNonManaActivatedAbilities,
    CantEnterBattlefield,
    CantBeTurnedFaceUp,
    /// "can't have counters put on it".
    CantHaveCountersPut,
    /// "can't have hexproof or shroud", "can't have or gain flying": no
    /// effect can give the object these keywords while it applies.
    CantHave(Vec<Keyword>),
    /// "must be blocked if able": a requirement on the declaration of
    /// blockers (CR 509.1c).
    MustBeBlocked,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trigger {
    When(Box<Event>),
    At(Step),
    /// "When ~ enters, if you cast it, …": checked as it triggers and again
    /// as it resolves (CR 603.4).
    InterveningIf(Box<Trigger>, Box<Condition>),
    /// "When this artifact enters and at the beginning of your upkeep": one
    /// ability with two trigger conditions (CR 603.1b), an event and a step.
    WhenAndAt(Box<Event>, Step),
    /// "When you control no Islands, …", "When there are no creatures on
    /// the battlefield, …": a state trigger, which triggers as soon as the
    /// game state matches the condition and not again until it has left
    /// the stack (CR 603.8). No event happens.
    State(Box<Condition>),
}

/// What a player unlocks in an `Event::Unlocks`.
#[derive(Clone, Debug, PartialEq)]
pub enum Unlocked {
    /// "this door": the half of the Room this ability is printed on, given
    /// its unlocked designation, as it enters or after (CR 709.5h).
    ThisDoor,
    /// "fully unlock a Room": it gets its second unlocked designation, or
    /// both at once (CR 709.5i).
    Fully(Objects),
}

/// What a permanent does in an [`Event::PermanentActs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermanentAction {
    Explores,
    Connives,
    Mutates,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// "When you spend this mana to cast …", "When that mana is spent": the
    /// delayed trigger a mana ability makes, on the mana it added (CR
    /// 106.6); no uses: spent on anything.
    ManaSpent(Vec<SpendUse>),
    /// "damage dealt to a planeswalker you control … would result in all
    /// loyalty counters on it being removed" (Deification): damage whose
    /// counters removed (CR 120.3c) would be every one of the kind on it
    /// ([all-counters-removed-by-damage]).
    DamageRemovesAllCounters {
        to: Objects,
        kind: CounterKind,
    },
    Enters {
        what: Objects,
        under: Option<Player>,
        /// "enters untapped".
        state: Option<State>,
    },
    Dies(Objects),
    Leaves {
        what: Objects,
        from: Zone,
    },
    Attacks(Objects),
    Blocks(Objects),
    AttacksOrBlocks(Objects),
    BecomesBlocked(Objects),
    /// "Whenever this creature blocks a creature", "… becomes blocked by a
    /// creature", "… blocks or becomes blocked by a non-Wall creature": a
    /// block between the two, `what` on the side `how` says (CR 509.1a,
    /// 509.1h).
    BlockedWith {
        what: Objects,
        other: Objects,
        how: BlockHow,
    },
    /// "deals combat damage to a player".
    DealsCombatDamageToPlayer(Objects),
    /// "deals combat damage to a player or planeswalker", "… to an
    /// opponent", "… to one or more players": a recipient other than "a
    /// player", which says who may be hit and how often it triggers.
    DealsCombatDamageTo {
        what: Objects,
        to: Recipient,
    },
    DealsDamage(Objects),
    IsDealtDamage(Objects),
    /// "Whenever a creature an opponent controls is dealt excess noncombat
    /// damage" (Fall of Cair Andros), "When excess damage is dealt to the
    /// creature an opponent controls this way" (Rhino's Rampage): damage
    /// beyond lethal damage, loyalty or defense was dealt to it (CR 120.10)
    /// ([dealt-excess-damage]).
    IsDealtExcessDamage {
        what: Objects,
        damage: DamageKind,
    },
    /// "Whenever you're dealt damage", "When you're dealt combat damage":
    /// one event however many sources deal it at once, its "that many" the
    /// damage dealt to the player in that event, unlike "a source deals
    /// damage to you", which is one event per source
    /// ([dealt-damage-player]).
    PlayerDealtDamage {
        who: Player,
        damage: DamageKind,
    },
    /// "When one or more of your opponents are dealt combat damage"
    /// (Fblthp, Impossibly Lost), "Whenever one or more opponents are dealt
    /// noncombat damage" (Master of Barbs): one event however many of
    /// `who` are dealt damage at once, where `PlayerDealtDamage` is one per
    /// player (CR 603.2c) ([players-dealt-damage]).
    PlayersDealtDamage {
        who: Player,
        damage: DamageKind,
    },
    Casts {
        who: Player,
        what: Objects,
    },
    GainsLife(Player),
    /// "Whenever you roll one or more dice" (once per instruction to roll,
    /// the planar die among them, CR 706.7), "Whenever you roll a die"
    /// (`each_die`: once per die rolled).
    RollsDice {
        who: Player,
        each_die: bool,
    },
    LosesLife(Player),
    /// "If you would lose unspent mana" (Kruphix, God of Horizons): the
    /// player's mana pool emptying as a step or phase ends (CR 106.4)
    /// ([unspent-mana-becomes]).
    LosesUnspentMana(Player),
    Draws(Player),
    Discards {
        who: Player,
        what: Objects,
    },
    Sacrifices {
        who: Player,
        what: Objects,
    },
    YouAttack,
    /// "Whenever day becomes night or night becomes day": the game's
    /// designation changes from one to the other, never from neither (CR
    /// 732.1) ([day-night]).
    DayNightChanges,
    BecomesTapped(Objects),
    /// "Whenever this creature becomes untapped" (inspired, an ability word,
    /// CR 207.2c): untapped by any means, the untap step's or an effect's
    /// (CR 701.26b).
    BecomesUntapped(Objects),
    /// "Whenever this Vehicle becomes crewed": its crew ability resolved and
    /// it became an artifact creature (CR 702.122a).
    BecomesCrewed(Objects),
    /// "When this creature becomes monstrous": its monstrosity resolved
    /// while it wasn't (CR 701.37a); "becomes renowned" likewise (CR
    /// 702.112a). Once only: it stays so until it leaves (CR 701.37b).
    BecomesDesignated {
        what: Objects,
        designation: Designation,
    },
    /// "an Assassin crewed it", "this creature crews a Vehicle": `by` was
    /// tapped to pay `what`'s crew cost (CR 702.122a), `saddle` its saddle
    /// cost (CR 702.171a). `by` is described as it was when tapped, so an
    /// Assassin that has since died still crewed it ([crewed-it]).
    Crews {
        by: Objects,
        what: Objects,
        saddle: bool,
    },
    /// "When this creature exploits a creature": `by`'s exploit ability
    /// resolved and its controller sacrificed `what` as it did (CR
    /// 702.110b).
    Exploits {
        by: Objects,
        what: Objects,
    },
    /// "When a Faerie is championed with this creature": `by`'s champion
    /// ability exiled `what` as its direct result (CR 702.72c), the two
    /// abilities of champion being linked (CR 702.72b) ([championed]).
    Championed {
        what: Objects,
        by: Objects,
    },
    /// "When this creature is turned face up", "Whenever a permanent is
    /// turned face up": by any means (CR 708.8: abilities relating to it
    /// entering don't trigger, since it already entered).
    TurnedFaceUp(Objects),
    BecomesTarget {
        what: Objects,
        of: Option<Objects>,
    },
    /// "Whenever you become the target of a spell" (Amulet of
    /// Safekeeping): a player, not an object, becomes a target (a target is
    /// "an object and/or player", CR 115.1a).
    /// "you or a permanent you control becomes the target of …" (Leovold)
    /// is `Or` of this and `BecomesTarget`, one trigger per thing targeted
    /// ([you-or-permanent-targeted]).
    PlayerBecomesTarget {
        who: Player,
        of: Option<Objects>,
    },
    PutInto {
        what: Objects,
        to: Zone,
        from: Zone,
    },
    Cycles {
        who: Player,
        what: Option<Objects>,
    },
    CounterPutOn(Objects),
    /// "an opponent plays a land": the player, and the land they play
    /// (CR 305.1), which a later "it" can name.
    PlaysLand {
        who: Player,
        what: Objects,
    },
    Or(Vec<Event>),
    Copies {
        who: Player,
        what: Objects,
    },
    Creates {
        by: Actor,
        what: Objects,
        under: Option<Player>,
    },
    /// "one or more +1/+1 counters would be put on a creature you control".
    /// `counters` are the counters put, a `Noun::Counter` of their kind
    /// (none for "counters" of any kind), so the event can bind them for a
    /// later "those kinds of counters" (Aragorn, Company Leader).
    CountersPut {
        by: Option<Actor>,
        counters: Objects,
        on: Objects,
    },
    /// "Whenever a time counter is removed from this card", "Whenever one
    /// or more loyalty counters are removed from ~": `counters`, as
    /// `CountersPut` holds them, leave `from` ([counters-removed]). "a
    /// counter" (`One`) triggers once per counter removed; "one or more"
    /// once per event.
    CountersRemoved {
        counters: Objects,
        from: Objects,
    },
    TappedForMana(Objects),
    /// "an opponent draws their second card each turn".
    DrawsNth {
        who: Player,
        n: u32,
    },
    /// "an opponent draws a card except the first one they draw in each of
    /// their draw steps".
    DrawsExceptFirstInDrawStep(Player),
    /// "that spell is countered".
    Countered(Objects),
    /// "Whenever a spell or ability you control counters a spell" (Baral,
    /// Chief of Compliance): `by` removes `what` from the stack without it
    /// resolving (CR 701.6a).
    Counters {
        by: Objects,
        what: Objects,
    },
    /// "you search your library".
    Searches {
        who: Player,
        zone: Zone,
    },
    /// "Whenever you tap an untapped creature an opponent controls" (Hylda
    /// of the Icy Crown): `who` taps it, by an effect that tells them to
    /// (its ruling: not when an opponent taps their own because of yours;
    /// CR 701.26a) ([player-taps]).
    Taps {
        who: Player,
        what: Objects,
    },
    /// "you tap a Swamp for mana".
    TapsForMana {
        who: Player,
        what: Objects,
    },
    /// "If you would draw a card while your library has no cards in it".
    While {
        event: Box<Event>,
        cond: Box<Condition>,
    },
    /// "deals damage to an opponent".
    DealsDamageTo {
        what: Objects,
        to: Vec<Recipient>,
    },
    /// "When this Class becomes level 2".
    BecomesLevel {
        what: Objects,
        n: u32,
    },
    /// "Whenever a player attacks one of your opponents", "Whenever an
    /// opponent attacks you": one or more creatures that player controls
    /// are declared as attackers (CR 508.3d), at any of `at` when it is
    /// said (empty: anything). As for `AttacksAnyOf`, a singular recipient
    /// triggers once per attacked one, "one or more planeswalkers" once.
    /// "you attack" alone is `YouAttack`.
    PlayerAttacks {
        who: Player,
        at: Vec<Recipient>,
    },
    /// "an opponent attacks you with two or more creatures"; `at` is the
    /// player or planeswalker they attack, when the text says ("attacks a
    /// planeswalker you control with one or more creatures", Oath of Kaya).
    /// A singular `at` ("a planeswalker", "a player") triggers once per
    /// attacked recipient, "one or more planeswalkers" (`AtLeast`) once in
    /// all (CR 603.2c; [attacks-planeswalker-with]).
    AttacksWith {
        who: Player,
        what: Objects,
        at: Option<Recipient>,
    },
    /// "an opponent would begin an extra turn".
    BeginsExtraTurn(Player),
    /// "the twelfth hour counter is put on this artifact".
    NthCounterPutOn {
        n: u32,
        kind: CounterKind,
        on: Objects,
    },
    /// "enchanted player is attacked".
    IsAttacked(Player),
    /// "Whenever one or more of your opponents are attacked" (Party Dude):
    /// one event as attackers are declared however many of `who` they
    /// attack (CR 508.3a, 603.2c) ([players-dealt-damage]).
    PlayersAttacked(Player),
    /// "you put a Cave onto the battlefield", "you put a card into your hand".
    Puts {
        who: Player,
        what: Objects,
        to: Zone,
    },
    /// "you exile two cards with the same name".
    Exiles {
        who: Player,
        what: Objects,
    },
    /// "unless you revealed a Soldier card this way" (Fortified Beachhead):
    /// a player reveals cards.
    Reveals {
        who: Player,
        what: Objects,
    },
    /// "would deal noncombat damage to an opponent".
    DealsNoncombatDamageTo {
        what: Objects,
        to: Vec<Recipient>,
    },
    /// "attacks for the first time each turn".
    FirstTimeEachTurn(Box<Event>),
    /// "Whenever ~ deals 4 or more damage" (Spinneret and Spiderling),
    /// "… deals 5 or more damage to a player" (Dragonborn Champion), "is
    /// dealt 3 or more damage" (Innocent Bystander): `event`, a damage
    /// event, only when it deals at least `n` damage at once, never damage
    /// added up over the turn (their rulings) ([damage-at-least]).
    DamageAtLeast {
        n: u32,
        event: Box<Event>,
    },
    /// "a spell or ability an opponent controls causes you to discard this
    /// card": `event`, only when `by` makes it happen ([caused-by]).
    CausedBy {
        by: Objects,
        event: Box<Event>,
    },
    /// "you tap a permanent for {C}".
    TapsFor {
        who: Player,
        what: Objects,
        mana: Mana,
    },
    /// "a land's ability causes you to add one or more mana of the chosen color".
    AddsMana {
        who: Player,
        by_ability_of: Objects,
        of: Palette,
    },
    /// "it wasn't cast this way": cast, by whoever.
    WasCast(Objects),
    /// "a permanent left the battlefield under your control": while that
    /// player controlled it.
    LeftUnderControlOf {
        what: Objects,
        who: Player,
    },
    /// "equipped creature deals combat damage": to anything.
    DealsCombatDamage(Objects),
    /// "a creature card is exiled".
    Exiled(Objects),
    /// "one or more noncreature permanents are returned to hand": to their
    /// owners' hands from the battlefield.
    ReturnedToHand(Objects),
    /// "a creature attacks you or a planeswalker you control". As for
    /// `AttacksWith.at`, a singular recipient triggers once per attacked
    /// one, "one or more planeswalkers" once ([attacks-planeswalker-with]).
    AttacksAnyOf {
        what: Objects,
        to: Vec<Recipient>,
    },
    /// "Whenever a creature you control attacking causes a triggered ability
    /// of that creature to trigger" (Firebender Ascension), "Whenever a
    /// permanent entering causes a triggered ability to trigger" (Strict
    /// Proctor): a triggered ability triggers because `cause` happened (CR
    /// 603.2), and this trigger sees the ability itself, which "that
    /// ability" names. `of` is the source the ability must be of, when one
    /// is said ([causes-trigger]).
    CausesTrigger {
        cause: Box<Event>,
        ability: Objects,
        of: Option<Objects>,
    },
    /// "you activate a loyalty ability".
    Activates {
        who: Player,
        what: Objects,
    },
    /// "a land is tapped for two or more mana".
    TappedForAtLeast {
        what: Objects,
        n: u32,
    },
    /// "would enter and it wasn't cast": the event, when the condition holds
    /// of it.
    AndIf {
        event: Box<Event>,
        cond: Box<Condition>,
    },
    /// "When the creature an opponent controls dies this turn, if you
    /// control your commander, …": a delayed trigger's event with an
    /// intervening "if" (CR 603.4), checked as it triggers and again as it
    /// resolves. A printed trigger's is `Trigger::InterveningIf`.
    InterveningIf {
        event: Box<Event>,
        cond: Box<Condition>,
    },
    /// "you would draw one or more cards": one event however many, where
    /// "a card" is each draw.
    DrawsOneOrMore(Player),
    /// "If an opponent would mill one or more cards" (The Water Crystal,
    /// Bruvac the Grandiloquent): one mill instruction, however many cards
    /// it mills, which "that many" in what replaces it counts
    /// ([mill-one-or-more]).
    MillsOneOrMore(Player),
    /// "If a cycling ability of another nonland card would cause you to draw
    /// a card" (Unpredictable Cyclone): a draw a cycling ability of `of`
    /// makes `who` take (CR 702.29a), which a `Bound` to `of` + `Marked(Cycled)`
    /// ("the cycled card") names in what replaces it.
    DrawsByCycling {
        who: Player,
        of: Objects,
    },
    /// "this card is cast from exile".
    CastFrom {
        what: Objects,
        zone: Zone,
    },
    /// "a spell was warped": cast for that keyword's cost (CR 702.185c).
    CastUsing {
        what: Objects,
        keyword: String,
    },
    /// "a creature you control attacks alone": with `at: None`, the only
    /// creature declared as an attacker (CR 506.5). "attacks a player
    /// alone": with `at: Some(r)`, the only creature declared as an
    /// attacker attacking `r`, whatever else attacks planeswalkers, battles
    /// or other players (Jiang Yanggu, Alone's ruling) ([attacks-alone]).
    AttacksAlone {
        what: Objects,
        at: Option<Recipient>,
    },
    /// "Whenever this creature attacks and isn't blocked", "attacks a player
    /// and isn't blocked": no creature was declared as its blocker (CR
    /// 509.3g), at the attack's recipient when one is said.
    AttacksUnblocked {
        what: Objects,
        at: Option<Recipient>,
    },
    /// "Whenever you exert a creature", "this creature hasn't been exerted
    /// this turn": the keyword action exert (CR 701.43a).
    Exerts {
        who: Player,
        what: Objects,
    },
    /// "Whenever an opponent becomes the monarch", "until an opponent becomes
    /// the monarch": the player takes the designation (CR 726.1).
    BecomesMonarch(Player),
    /// "Whenever a player loses the game", "When enchanted player loses
    /// the game": any of the ways to lose it (CR 104.3) ([loses-the-game]).
    LosesGame(Player),
    /// "Whenever you win a coin flip", "whenever a player wins a coin flip",
    /// "whenever you lose a coin flip": a flip with a call the player won or
    /// lost (CR 705.2, [wins-coin-flip]).
    WinsFlip {
        who: Player,
        won: bool,
    },
    /// "When you lose control of this creature", "When you lose control of
    /// the artifact, tap it": another player gains control of the object,
    /// or it leaves the battlefield (Khârn the Betrayer's ruling,
    /// [loses-control]).
    LosesControl {
        who: Player,
        what: Objects,
    },
    /// "Whenever an opponent gains control of a permanent from you"
    /// (Zidane, Tantalus Thief): control of the object changes from `from`
    /// to `who`; unlike `LosesControl`, the object leaving the
    /// battlefield is not this event ([gains-control-from]).
    GainsControl {
        who: Player,
        what: Objects,
        from: Player,
    },
    /// "Whenever the Ring tempts you" (Nazgûl): the player chooses a
    /// Ring-bearer as the Ring tempts them, each time, even with no
    /// creature to choose (CR 701.54a, 701.54d) ([ring-tempts]).
    RingTempts(Player),
    /// "When you unlock this door", "whenever you fully unlock a Room": a
    /// Room gets an unlocked designation (CR 709.5h, 709.5i).
    Unlocks {
        who: Player,
        what: Unlocked,
    },
    /// "you scry", "you surveil": a keyword action the player performs.
    Performs {
        who: Player,
        action: String,
    },
    /// "Whenever a creature you control explores", "whenever this creature
    /// connives": a permanent did what an effect told it to (CR 701.44b,
    /// 701.50a); "Whenever this creature mutates": a mutating spell merged
    /// with it (CR 702.140d).
    PermanentActs {
        what: Objects,
        action: PermanentAction,
    },
    /// "Whenever you commit a crime": `who` casts a spell, activates an
    /// ability or puts a triggered ability on the stack that targets an
    /// opponent, anything an opponent controls, or a card in an opponent's
    /// graveyard (CR 700.13).
    CommitsCrime(Player),
    /// "Whenever you face a dilemma": `who` chooses one or more modes for a
    /// spell or ability (CR 700.17) ([faces-dilemma]).
    FacesDilemma(Player),
    /// "Whenever you expend 4": `who` paid a cost to cast a spell that took
    /// the mana they spent this turn to cast spells from under `n` to at
    /// least `n` (CR 700.14).
    Expends {
        who: Player,
        n: u32,
    },
    /// "this creature transforms into ~".
    TransformsInto {
        what: Objects,
        into: Objects,
    },
}

impl Event {
    /// The counters a `CountersPut` puts: `n` of the kind, or of any kind.
    pub fn counters(n: Quant, kind: Option<CounterKind>) -> Objects {
        Objects {
            quant: n,
            filter: Filter {
                kind: Some(Noun::Counter(kind)),
                ..Filter::default()
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Upkeep(Whose),
    DrawStep(Whose),
    PrecombatMain(Whose),
    Combat(Whose),
    EndStep(Whose),
    EndOfCombat(Whose),
    /// "second main phase": the second of the turn, counted (CR 505.1b).
    SecondMain(Whose),
    /// "postcombat main phase": any main phase after combat (CR 505.1a).
    PostcombatMain(Whose),
    /// "your next main phase": whichever main phase comes first.
    Main(Whose),
    Untap(Whose),
    /// "the declare attackers step" (CR 508).
    DeclareAttackers(Whose),
    /// "the declare blockers step" (CR 509).
    DeclareBlockers(Whose),
    /// "at the beginning of the next cleanup step" (Necromancy): a delayed
    /// trigger waiting for it triggers there (CR 514.3a).
    Cleanup(Whose),
}

/// A point each turn passes at most once, which a timing window opens or
/// closes at: "before blockers are declared", "after combat".
#[derive(Clone, Debug, PartialEq)]
pub enum TurnPoint {
    /// The combat phase (CR 506): "before combat" is before it begins,
    /// "after combat" after it ends.
    Combat,
    /// Attackers declared (CR 508.1).
    AttackersDeclared,
    /// Blockers declared (CR 509.1).
    BlockersDeclared,
    /// The combat damage step (CR 510).
    CombatDamageStep,
}

/// A point inside one combat phase, for `BeforeThisCombat` and
/// `AfterThisCombat`: `TurnPoint` without the combat phase itself, which
/// has no "before" or "after" within its own span.
#[derive(Clone, Debug, PartialEq)]
pub enum CombatPoint {
    /// Attackers declared (CR 508.1).
    AttackersDeclared,
    /// Blockers declared (CR 509.1).
    BlockersDeclared,
    /// The combat damage step (CR 510).
    CombatDamageStep,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Whose {
    Yours,
    /// "each player's upkeep": every turn's, and the step names its player,
    /// the active player, whom a later "that player" is.
    Each,
    /// "each upkeep", and a printed trigger's "the end step": every turn's,
    /// the same steps as `Each` (CR 500.1, 102.1), but naming no player, so
    /// a "that player" in the effect is the one the effect names
    /// ([each-step-names-no-player]).
    EachTurns,
    EachOpponent,
    /// "the end step": this turn's.
    The,
    /// "the next end step": the first one to come, perhaps this turn's.
    Next,
    /// "the next turn's upkeep": a step of the turn after this one.
    NextTurns,
    ThatPlayers,
    YourNext,
    /// "your first upkeep": of the game.
    YourFirst,
    /// "the first upkeep": the game's, the starting player's.
    First,
    EachOther,
    /// "at the beginning of enchanted player's upkeep": the player a Curse
    /// enchants, whom a later "that player" names. "Enchanted opponent's"
    /// is the same player ([enchanted-opponent]).
    EnchantedPlayers,
    /// "at the beginning of the chosen player's upkeep" (Black Vise): the
    /// player chosen as this permanent entered (CR 607.2d links the two
    /// abilities), whom a later "that player" names.
    ChosenPlayers,
    /// "at the beginning of the upkeep of enchanted creature's controller"
    /// (One Thousand Lashes): the step of whoever controls that object as
    /// it begins, whom a later "that player" names
    /// ([upkeep-of-controller]).
    ControllersOf(Box<Objects>),

    /// "at the beginning of that combat": the one an earlier effect made.
    That,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Static {
    /// "X can't be greater than the number of players in the game." as a
    /// spell's own paragraph: a bound on the X chosen as it is cast.
    X(XLimit),
    Modify {
        what: Objects,
        pt: Option<Pt>,
        has: Vec<Keyword>,
        /// "for each creature you control": how many times the bonus applies.
        per: Option<Amount>,
    },
    HasAbility {
        what: Objects,
        ability: Box<Ability>,
    },
    /// "this creature has the full text of that card and has the text
    /// "{2}: Discard a card."" (Volrath's Shapeshifter): a text-changing
    /// effect, layer 3, that replaces the text representing every one of
    /// `what`'s characteristics with `of`'s, its name, mana cost, color
    /// indicator, type line, power and toughness as well as its text box
    /// (CR 612.6, 613.1c), and `and_text` added to it. An undefined
    /// characteristic of `of` is not taken (the card's rulings)
    /// ([full-text]).
    HasFullTextOf {
        what: Objects,
        of: Objects,
        and_text: Vec<Ability>,
    },
    Restrict {
        what: Objects,
        rule: Restriction,
    },
    /// "No more than one creature can attack each combat" (Silent
    /// Arbiter), "No more than two creatures can attack you each combat"
    /// (Crawlspace), "… can block each combat": a bound on how many
    /// creatures one declaration holds, which a declaration with more
    /// disobeys (CR 508.1c, 509.1b), not a rule on any one creature
    /// ([no-more-than-declared]).
    AtMostDeclared {
        n: u32,
        decl: Declaration,
    },
    EntersTapped(Objects),
    EntersWithCounters {
        what: Objects,
        n: Amount,
        kind: CounterKind,
    },
    /// "This creature escapes with two +1/+1 counters on it": if it escaped
    /// (was cast with escape), it enters with those counters (CR 702.138c).
    EscapesWithCounters {
        what: Objects,
        n: Amount,
        kind: CounterKind,
    },
    CostChange {
        what: Objects,
        by: Mana,
        less: bool,
        per: Option<Objects>,
    },
    /// "each spell that would cost less than three mana to cast costs three
    /// mana to cast" (Trinisphere): once a spell's total cost is
    /// determined, its increases and reductions applied, a mana component
    /// of fewer than `n` mana becomes `n`, the mana added generic. It
    /// directly affects the total cost, so it applies after every change
    /// to it (CR 601.2f, and the card's rulings), and the spell's mana
    /// value is unchanged ([cost-floor-total]).
    CostFloor {
        what: Objects,
        n: u32,
    },
    /// "Activated abilities of artifacts you control cost {1} less to
    /// activate", "Exhaust abilities of other permanents you control …":
    /// the cost of each such ability of those objects.
    AbilityCostChange {
        kind: AbilityKind,
        of: Objects,
        /// "… that target this creature": only the abilities that target it.
        targeting: Option<Objects>,
        by: Mana,
        shift: CostShift,
    },
    /// "Mana abilities of this land cost an additional 1 life to activate"
    /// (Thran Portal): an additional cost, paid with the activation cost
    /// (CR 118.8), where `AbilityCostChange` is a cost increase, which is
    /// mana only (CR 601.2f).
    AbilityAdditionalCost {
        kind: AbilityKind,
        of: Objects,
        cost: Vec<Cost>,
    },
    /// "Cycling abilities you activate cost {2} less to activate": every
    /// such ability that player activates, from any zone, apart from the
    /// abilities of some objects: a cycling card in hand has an owner and
    /// no controller, and only its owner activates it (CR 602.2, 113.8).
    ActivatedCostChange {
        kind: AbilityKind,
        who: Player,
        /// "Equip abilities you activate that target this creature": only
        /// the abilities that target it (CR 115.1, 702.6a).
        targeting: Option<Objects>,
        by: Mana,
        less: bool,
    },
    /// "You may play two additional lands on each of your turns."
    ExtraLand(Amount),
    /// "your opponents can't cast spells or activate abilities of artifacts".
    PlayerRestrict {
        who: Player,
        rules: Vec<PlayerRule>,
    },
    /// "Untap all permanents you control during each other player's untap step."
    UntapDuring {
        what: Objects,
        step: Step,
    },
    /// "As long as X, Y" (`Leading`) or "Y as long as X" (`Trailing`), in
    /// reading order ([backref]).
    AsLongAs {
        order: ClauseOrder,
        cond: Condition,
        then: Vec<Static>,
    },
    SetPt {
        what: Objects,
        each_equal_to: Amount,
    },
    /// "You have no maximum hand size" (Reliquary Tower), "Players have no
    /// maximum hand size" (Anvil of Bogardan): who discards to no hand size
    /// in their cleanup step (CR 514.1).
    NoMaxHandSize(Player),
    AdditionalCost(Vec<Cost>),
    AlternativeCost(Vec<Cost>),
    /// "Any player may pay {2} for that player to ignore this effect until
    /// end of turn" (Leonin Arbiter): a special action, taken any time the
    /// player has priority, after which this ability's effect does not
    /// apply to that player for the duration (CR 116.2d)
    /// ([ignore-this-effect]).
    IgnoreThisEffect {
        who: Player,
        cost: Vec<Cost>,
        dur: Duration,
    },
    CanBeCommander,
    /// "The "legend rule" doesn't apply to permanents you control"
    /// (Sakashima, Mirror Box), "The "legend rule" doesn't apply." (Mirror
    /// Gallery, `None`: to every permanent): those permanents are left out
    /// of the state-based action of CR 704.5j, which still applies among the rest
    /// ([legend-rule-doesnt-apply]).
    LegendRuleDoesntApply(Option<Objects>),
    /// "You don't lose unspent green mana as steps and phases end"
    /// (Omnath, Locus of Mana), "Players don't lose unspent mana …"
    /// (Upwelling, any color when `color` is `None`): that mana stays in the
    /// pool when CR 106.4 would empty it, for as long as the static applies
    /// ([keeps-unspent-mana]).
    KeepsMana {
        who: Player,
        color: Option<Color>,
    },
    /// "Damage can't be prevented.", "Combat damage can't be prevented."
    /// (`combat`): prevention effects still apply to it but prevent none
    /// of it (CR 615.12, [damage-cant-be-prevented]). `by`: only damage
    /// those sources would deal ("Damage that would be dealt by this
    /// creature can't be prevented", Malignus), as `PreventDamage.by`.
    DamageCantBePrevented {
        combat: bool,
        by: Option<Objects>,
    },
    /// "All damage is dealt to you as though its source had infect"
    /// (Phyrexian Unlife), "All damage is dealt as though its source had
    /// wither" (Everlasting Torment): every source deals its damage, to
    /// `to` or to anything, with the results that keyword gives damage
    /// (CR 120.3), wherever the source is (Everlasting Torment's ruling:
    /// "Wither works everywhere") ([damage-as-though-had]).
    DamageAsThoughSourceHad {
        to: Option<Player>,
        keyword: Keyword,
    },
    /// "Damage that would reduce your life total to less than 1 reduces it
    /// to 1 instead" (Worship, Ali from Cairo; `floor` 7 for Elderscale
    /// Wurm): damage dealt to `who` can't take their life total below
    /// `floor`. The damage is still dealt and nothing is prevented; only its
    /// result changes, and loss of life that isn't from damage is untouched
    /// (the rulings; CR 120.3a, 614.1). A life total already below `floor`
    /// still drops ([damage-life-floor]).
    DamageLifeFloor {
        who: Player,
        floor: u32,
    },
    /// "A deck can have any number of cards named ~" (`None`), "… up to
    /// nine cards named ~": a deck-construction rule that replaces the
    /// limit of four (CR 100.2a) for this card.
    DeckCanHave(Option<u32>),
    /// Rulebreaker: "A deck with this commander can have Aura cards of any
    /// color identity and any basic land cards." Rules of deck construction
    /// a commander changes for its own deck, in the order printed. No rule
    /// of the CR defines the keyword yet; each `DeckRule` says which rule it
    /// is an exception to.
    DeckWith {
        commander: CommanderSaid,
        rules: Vec<DeckRule>,
    },
    Control(Objects),
    /// "You may exert this creature as it attacks. When you do, …": an
    /// optional cost to attack (CR 701.43d, 508.1g); `then` is the
    /// reflexive trigger printed with it, linked to it (CR 607.2h), and
    /// empty when there is none.
    ExertAsAttacks {
        what: Objects,
        then: Vec<Effect>,
    },
    /// "Once each turn, you may cast a spell from the top of your library",
    /// "Once during each of your turns, you may cast a creature spell from
    /// your graveyard": the permission used at most once a turn, in your
    /// turns only when `yours`.
    Once {
        yours: bool,
        then: Vec<Static>,
    },
    AsEnters {
        what: Objects,
        then: Vec<Effect>,
    },
    EntersTappedUnless {
        what: Objects,
        unless: Condition,
    },
    LookAtTopAnyTime,
    /// "You may look at cards exiled with this creature" (Grimoire Thief):
    /// `who` may look at those objects, face down as they are, any time
    /// while the static applies ([look-at-exiled-with]).
    LookAt {
        who: Player,
        what: Objects,
    },
    YouHave(Vec<Keyword>),
    SetPower {
        what: Objects,
        equal_to: Amount,
    },
    /// "If X, Y" (`Leading`) or "Y if X" (`Trailing`), in reading order
    /// ([backref]).
    If {
        order: ClauseOrder,
        cond: Condition,
        then: Vec<Static>,
    },
    /// "You may cast noncreature spells from the top of your library. If you
    /// cast a spell this way, you may cast it as though it had flash": the
    /// permissions, with the rules for each `spell` cast through them,
    /// applied as it is cast (CR 601.3 for when it may be cast) or as it
    /// enters. A static `If` would hold while a condition is true, and
    /// "you cast a spell this way" is no state.
    PermissionRules {
        permissions: Vec<Static>,
        spell: Objects,
        rules: Vec<Static>,
    },
    /// "You may cast this card from your graveyard by paying {2}{W} rather
    /// than paying its mana cost", "You may cast artifact spells from your
    /// graveyard by paying 3 life in addition to paying their other costs":
    /// a permission to cast, from `zone` where one is said, with an
    /// alternative cost (`rather`, CR 118.9) or an additional one (CR 118.8).
    CastPaying {
        what: Objects,
        zone: Option<Zone>,
        cost: Vec<Cost>,
        rather: bool,
    },
    PlayFrom {
        verb: CastVerb,
        what: Objects,
        zone: Zone,
    },
    /// "If X would Y, Z instead" and friends, read as an effect pair.
    Replacement {
        event: Box<Event>,
        instead: Vec<Effect>,
    },
    /// "Each land is a Swamp in addition to its other land types."
    AlsoIs {
        what: Objects,
        types: TypeSet,
    },
    /// "you may cast this spell without paying its mana cost".
    CastWithoutPaying,
    /// "a triggered ability of … triggers an additional time", perhaps only
    /// when an event causes it: "an artifact or creature entering".
    AdditionalTrigger {
        of: Objects,
        cause: Option<Event>,
    },
    /// A static with an X defined after it: "costs {X} less …, where X is …".
    Where {
        inner: Box<Static>,
        x: Amount,
    },
    /// "You may have this creature enter as a copy of any creature on the
    /// battlefield, except …" (CR 707.9).
    EntersAsCopy {
        /// "You may have": the controller chooses whether it copies at all.
        may: bool,
        /// "enter tapped as a copy of".
        tapped: bool,
        what: Objects,
        of: Objects,
        except: Vec<Exception>,
    },
    /// "Enchanted land is a 3/3 black Ooze creature with haste. It's still
    /// a land.": what `Effect::Becomes` makes it, for as long as the static
    /// applies. The size sets base power and toughness (CR 613.4b), colors
    /// among `types` replace its colors, and `keeps` is what it retains
    /// (CR 205.1b).
    IsA {
        what: Objects,
        pt: Pt,
        types: Vec<Adj>,
        has: Vec<Keyword>,
        keeps: Keeps,
    },
    /// "Creatures you control are every creature type": types that replace
    /// the old, where `AlsoIs` adds to them. A supertype in the list never
    /// replaces: the object keeps its other supertypes (CR 205.4b,
    /// [supertype-is-added]).
    Is {
        what: Objects,
        types: TypeSet,
    },
    /// "The same is true for creature spells you control and …": the static
    /// before it, for more objects.
    SameFor(Vec<Objects>),
    /// "The escape cost is equal to the card's mana cost plus exile three
    /// other cards from your graveyard."
    KeywordCost {
        keyword: String,
        cost: Vec<Cost>,
    },
    /// "pay life equal to its mana value rather than pay its mana cost".
    PaysRather {
        what: Objects,
        cost: Vec<Cost>,
    },
    /// "Play with the top card of your library revealed."
    PlayWithTopRevealed(Player),
    /// "Play with your hand revealed", "Players play with their hands
    /// revealed": each such player's hand stays revealed while the
    /// static applies ([play-with-hand-revealed]).
    PlayWithHandRevealed(Player),
    /// "cost an additional 3 life to cast".
    AdditionalCostFor {
        what: Objects,
        cost: Vec<Cost>,
    },
    /// "Skip your draw step."
    SkipStep(Step),
    /// "Creatures you control can boast twice during each of your turns
    /// rather than once."
    ActivationsPerTurn {
        what: Objects,
        keyword: String,
        times: u32,
        during: Whose,
    },
    /// "You control your opponents": one player making another's choices.
    ControlPlayer(Player),
    /// "While an opponent is searching their library, they exile each card
    /// they find. You may play those cards for as long as they remain
    /// exiled, …": effects done while it holds. Each lasts as long as it
    /// says, not only while the condition holds: the play permission is
    /// given as the card is exiled and lasts while it stays exiled, and
    /// the spending rule with it, which names no end, while you may cast
    /// them.
    While {
        cond: Condition,
        then: Vec<Effect>,
    },
    /// "… with base power and toughness 1/1 named Legitimate Businessperson"
    /// (Witness Protection): the object's name is that one alone, its
    /// other names lost, as its reminder text says.
    IsNamed {
        what: Objects,
        name: String,
    },
    /// "with base power and toughness 0/1".
    BasePt {
        what: Objects,
        pt: Pt,
    },
    /// "has base power and base toughness each equal to its mana value"
    /// (Opalescence), "is an artifact creature with power and toughness each
    /// equal to its mana value" (March of the Machines): base power and
    /// toughness set from a number, in layer 7b (CR 613.4b).
    BasePtEqual {
        what: Objects,
        each_equal_to: Amount,
    },
    /// "loses all other abilities, card types, and creature types".
    Loses {
        what: Objects,
        lost: Vec<Lost>,
    },
    /// "~ isn't a creature".
    IsNot {
        what: Objects,
        types: Vec<Adj>,
    },
    /// "Lands you control enter untapped."
    EntersUntapped(Objects),
    /// "You may cast spells as though they had flash", "Any player may
    /// cast Sliver spells as though they had flash" (`who: Each`,
    /// [any-player-may]): who may cast them so.
    CastAsThoughFlash {
        who: Player,
        what: Objects,
    },
    /// "You may cast this spell as though it had flash if you pay {2} more
    /// to cast it": flash for an additional cost (CR 601.2f), which a
    /// condition would not ask the caster to pay.
    CastAsThoughFlashFor {
        what: Objects,
        cost: Vec<Cost>,
    },
    /// "You may activate abilities of creatures you control as though those
    /// creatures had haste."
    ActivateAsThoughHaste(Objects),
    /// "You may have this creature assign its combat damage as though it
    /// weren't blocked": while blocked, it may assign its combat damage to
    /// the player or permanent it attacks instead of its blockers (CR
    /// 510.1c), a choice the player assigning its damage makes (CR 510.1).
    /// "Enchanted creature's controller may have it assign …" and "For each
    /// creature you control, you may have that creature assign …" say the
    /// same of each object.
    AssignAsThoughUnblocked(Objects),
    /// "For each {B} in a cost, you may pay 2 life rather than pay that mana"
    /// (K'rrik): each such symbol in a cost its controller pays may be paid
    /// with that much life instead, as a Phyrexian symbol may (CR 107.4f).
    LifeForMana {
        mana: Mana,
        life: Amount,
    },
    /// "you may pay {0} rather than pay cycling costs" (New Perspectives), "…
    /// rather than pay the equip cost of the first equip ability you activate
    /// each turn" (Bruenor): a cost paid in place of a keyword
    /// ability's cost, with `first`, only for the first activation of it in
    /// each turn, or each of your turns.
    KeywordCostPaying {
        keyword: String,
        cost: Vec<Cost>,
        first: Option<EachTurn>,
    },
    /// "You may remove a loyalty counter from a planeswalker you control
    /// rather than pay ~'s crew cost" (Heart of Kiran): a cost paid in place
    /// of this permanent's own keyword ability's cost (CR 702.122a), where
    /// `KeywordCostPaying` is every one of yours.
    OwnKeywordCostPaying {
        keyword: String,
        cost: Vec<Cost>,
    },
    /// "Humans you control have each of the chosen abilities" (Greymond): the
    /// keywords chosen with this object's `Choice::KeywordsAmong`.
    HasChosenAbilities(Objects),
    /// "Each nonland permanent you control is all colors."
    IsAllColors(Objects),
    /// "Enchanted creature gets +2/+2 and is goaded": goaded, a designation
    /// (CR 701.15b), by the controller of this object for as long as the
    /// static applies, not until that player's next turn as a one-shot
    /// goad is (CR 701.15a).
    Goaded(Objects),
    /// "Enchanted creature has protection from black. This effect doesn't
    /// remove this Aura.": the Auras named are not put into their owners'
    /// graveyards by the protection this static gives (CR 702.16n).
    ProtectionDoesntRemove(Objects),
    /// "This spell costs {1} less to cast for each card type among cards in
    /// your graveyard": a change per a count that is not of objects.
    CostChangePer {
        what: Objects,
        by: Mana,
        less: bool,
        per: Amount,
    },
    /// "Permanents entering don't cause abilities of permanents your
    /// opponents control to trigger"; any abilities when `of` is `None`.
    EnteringDoesntTrigger {
        what: Objects,
        of: Option<Objects>,
    },
    /// "Each opponent can cast spells only any time they could cast a sorcery."
    CastOnlyAsSorcery {
        who: Player,
        what: Objects,
    },
    /// "Spend only mana produced by creatures to cast this spell" (Myr
    /// Superion), "You can't spend mana to cast this spell" (Hogaak): the
    /// mana that may pay this spell's total cost (CR 601.2h).
    CastSpending(CastMana),
    /// "Cast this spell only during combat", "… only during the declare
    /// attackers step and only if you've been attacked this step": when
    /// this spell may be cast at all (CR 601.3), each limit as an
    /// activation's ([cast-only]).
    CastOnly(Vec<Limit>),
    /// "You may spend mana as though it were mana of any color to activate
    /// abilities of creatures you control." `mana` is the one type of mana
    /// that may be spent so ("you may spend colorless mana as though …"),
    /// or all mana when `None`; `uses` is what it may pay for, or any cost
    /// when empty ("You may spend mana as though it were mana of any
    /// color.", Chromatic Orrery) ([spend-mana-of-type]).
    SpendAsAnyColor {
        mana: Option<Color>,
        uses: Vec<SpendUse>,
    },
    /// "mana of any type can be spent to cast those spells", "you may
    /// spend mana as though it were mana of any type to cast …" (CR 609.4b).
    SpendAsAnyType(Vec<SpendUse>),
    /// "This creature saddles Mounts and crews Vehicles as though its power
    /// were 2 greater": for those keyword abilities' costs only, which count
    /// the tapped creatures' power (CR 702.171a, 702.122a, 702.184a); each
    /// keyword with what it is said of.
    PowerGreaterFor {
        what: Objects,
        keywords: Vec<(String, Objects)>,
        by: Amount,
    },
    /// "have all activated abilities of all creature cards exiled with ~".
    HasAbilitiesOf {
        what: Objects,
        kind: AbilityKind,
        of: Objects,
    },
    /// "You may activate each of those abilities only once each turn." after
    /// a `HasAbilitiesOf` (The Enigma Jewel): a limit on each ability that
    /// static grants.
    GrantedAbilitiesLimit(Limit),
    /// "Prevent all noncombat damage that would be dealt to other creatures
    /// you control."
    PreventNoncombat(Vec<Recipient>),
    /// "Prevent all damage that would be dealt to this creature", "Prevent
    /// all combat damage that would be dealt to attacking artifact creatures
    /// you control": a prevention effect for as long as the static applies
    /// (CR 615.1a), of all damage or only combat damage, to and by what it
    /// says.
    PreventDamage {
        combat_only: bool,
        to: Option<Vec<Recipient>>,
        by: Option<Objects>,
    },
    /// "Spells and abilities your opponents control can't cause their
    /// controller to search their library."
    CantCauseSearch(Objects),
    /// "has vigilance if it's white, hexproof if it's blue, …": each keyword
    /// while its condition holds of the object.
    HasIf {
        what: Objects,
        pairs: Vec<(Vec<Keyword>, Condition)>,
    },
    /// "Your maximum hand size is five."
    MaxHandSizeIs {
        who: Player,
        n: u32,
    },
    /// "As this creature transforms into ~, …": applied while it transforms (CR 701.27i).
    AsTransforms {
        what: Objects,
        into: Objects,
        then: Vec<Effect>,
    },
    /// "As an additional cost to cast this spell, you may …": a cost the
    /// caster may choose not to pay.
    OptionalAdditionalCost(Vec<Cost>),
    /// "As an additional cost to cast this spell, you may sacrifice one or
    /// more creatures. When you do, copy this spell for each creature
    /// sacrificed this way." (Plumb the Forbidden): the optional cost, and
    /// a reflexive trigger (CR 603.12) when it was paid as the spell was cast.
    OptionalAdditionalCostWhenPaid {
        cost: Vec<Cost>,
        then: Vec<Effect>,
    },
    /// "You may cast this spell as though it had flash. If you cast it any
    /// time a sorcery couldn't have been cast, the controller of the
    /// permanent it becomes sacrifices it at the beginning of the next
    /// cleanup step." (Necromancy, Spider Climb): `then` happens as the
    /// spell resolves, only when it was cast through the flash permission
    /// said before it at a time a sorcery couldn't have been (the card's
    /// ruling: "only if you cast it using its own ability"; CR 307.1 is
    /// when a sorcery can be cast) ([cast-at-instant-time]).
    IfCastAtInstantTime {
        then: Vec<Effect>,
    },
    /// "You may cast this card from your graveyard using its bestow ability."
    CastFromUsing {
        zone: Zone,
        keyword: String,
    },
    SetToughness {
        what: Objects,
        equal_to: Amount,
    },
    /// "this creature has the power, toughness, and creature types of the
    /// last creature card exiled with it. It's still a Shapeshifter."
    /// (Duplicant): those values of `what` are `of`'s. Its rulings: the power
    /// and toughness are base values (layer 7b, CR 613.4b), so counters and
    /// other effects still apply; the creature types replace its own
    /// (layer 4), but for the subtypes `still` keeps.
    HasValuesOf {
        what: Objects,
        values: Vec<CopiedValue>,
        of: Objects,
        still: Vec<Adj>,
    },
    /// "This creature enters prepared.": a preparation card (CR 723) whose
    /// copy of its inset spell may be cast while it is prepared.
    EntersPrepared(Objects),
    /// "Damage isn't removed from this creature during cleanup steps"
    /// (Ancient Adamantoise): the cleanup step's removal of marked damage
    /// (CR 514.2) skips it ([damage-not-removed]).
    DamageNotRemoved(Objects),
    /// A "you may have" static followed by "When you do, …": a reflexive
    /// trigger on the choice (CR 603.12).
    Reflexive {
        inner: Box<Static>,
        then: Vec<Effect>,
    },
}

/// How the piles of a `SeparatePiles` lie ([face-down-pile]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PileFaces {
    /// "into two piles": every card seen by every player.
    Up,
    /// "into a face-down pile and a face-up pile" (Fortune's Favor): two
    /// piles, the cards of the first seen only by the player who separated
    /// them until the pile moves (Fortune's Favor's ruling); either pile may
    /// be empty (CR 700.3d).
    OneDown,
}

/// Which of the two choices of a `Choice::Two` a later "the first chosen
/// type" names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ordinal {
    First,
    Second,
}

/// The types an "of the … type of your choice" picks from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeChoice {
    /// The card types (CR 205.2a).
    Card,
    /// The creature types (CR 205.3m).
    Creature,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeSet {
    Listed(Vec<Adj>),
    /// "Nonbasic lands are Mountains": subtypes alone, which replace only
    /// the subtypes of their set; a Blood Mooned land is still a land, and
    /// still snow or legendary (CR 205.1a, 305.7). A color said with them,
    /// "is a black Dragon", replaces its colors (CR 105.3).
    Subtypes(Vec<Adj>),
    /// "the chosen type".
    Chosen,
    /// "This creature is the chosen color" (Alloy Golem): the color an "as
    /// ~ enters, choose a color" named, replacing its colors (CR 105.3)
    /// ([is-chosen-color]).
    ChosenColor,
    /// "the second chosen type": one of a `Choice::Two`'s ([nth-chosen-type]).
    NthChosen(Ordinal),
    EveryBasicLandType,
    EveryCreatureType,
    /// "This land is every nonbasic land type" (Planar Nexus): each land
    /// type that is not basic (CR 205.3i).
    EveryNonbasicLandType,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// "If both targets are still legal as this ability resolves" (Goblin
    /// Welder): each of the ability's targets passes the check of CR
    /// 608.2b, where the rule alone resolves the ability if any one does.
    TargetsStillLegal,
    /// "If carnage gets more votes" (CR 701.38): that choice of a vote got
    /// more votes than the other.
    GetsMoreVotes(String),
    /// "the vote is tied": no choice of the vote got more votes.
    VoteTied,
    YouControl(Objects),
    /// "if that spell's mana cost or that ability's activation cost
    /// contains {X}" (Unbound Flourishing).
    CostHasX(Objects),
    YouDontControl(Objects),
    /// "an opponent controls no basic lands", "defending player controls no
    /// Walls": that player controls none of them.
    ControlsNone(Player, Objects),
    ItsYourTurn,
    /// "if it's the first combat phase of the turn": no combat phase came
    /// before this one this turn, where extra combat phases follow it (CR
    /// 500.8); `your_turn` when said "of your turn", which it must also be.
    FirstCombatPhase {
        your_turn: bool,
    },
    NotYourTurn,
    /// "during an opponent's turn", "it's an opponent's turn": apart from
    /// "not your turn", which a teammate's turn also is.
    OpponentsTurn,
    /// "during their turn": the turn of the player the trigger's event
    /// names (Unstable Glyphbridge's "an opponent casts a spell during
    /// their turn").
    TheirTurn,
    Is {
        what: Objects,
        filter: Filter,
    },
    WasKicked,
    YouAttackedThisTurn,
    Opponent(Box<Condition>),
    PlayerControls(Player, Objects),
    /// How many of something a player has, against a number: "you have
    /// 10 or more life", "an opponent has 10 or less life", "you have
    /// exactly seven cards in hand" (Magus of the Library, [has-exactly]),
    /// "you have no cards in hand" (at most none, [no-cards-in-hand]).
    /// "Fewer than seven" is `Lt`, not six or fewer, because "the
    /// difference" after it is counted from the number said
    /// ([the-difference]).
    PlayerHas {
        who: Player,
        op: Op,
        n: u32,
        what: Holding,
    },
    /// "if you cast it": the object cast, the card or the object a trigger
    /// named.
    YouCastIt(Objects),
    /// "if you cast it from your hand": by you, from that zone.
    YouCastItFrom {
        what: Objects,
        zone: Zone,
    },
    /// "this creature is paired with another creature": it is paired by a
    /// soulbond ability, which pairs it with one other creature only (CR
    /// 702.95b, 702.95d) ([soulbond-pair]).
    Paired(Objects),
    Not(Box<Condition>),
    And(Vec<Condition>),
    /// "it has a +1/+1 counter on it", or any kind when `None`: "counters".
    HasCounter {
        what: Objects,
        kind: Option<CounterKind>,
    },
    /// "it's on the battlefield".
    In {
        what: Objects,
        zone: Zone,
    },
    YouAreStartingPlayer,
    /// "you created a token this turn".
    DidThisTurn(Box<Event>),
    /// "if it's the first time that creature has become tapped this turn"
    /// (Captain America, Living Legend), "if it's the first time counters
    /// have been put on that creature this turn" (Stalwart Successor): the
    /// event has happened once this turn, the once that triggered the
    /// ability, counting before the card was on the battlefield (Botanical
    /// Brawler's ruling) ([first-time-this-turn]).
    FirstTimeThisTurn(Box<Event>),
    /// "if an opponent lost life last turn" (Feast on the Fallen), "if an
    /// opponent was dealt noncombat damage last turn" (Command the Stage):
    /// the event happened during the turn before this one, whoever's it
    /// was ([did-last-turn]).
    DidLastTurn(Box<Event>),
    /// "creatures you control have total power 10 or greater".
    Total {
        what: Objects,
        cmp: Compare,
    },
    /// "an opponent controls more lands than you".
    ControlsMore {
        who: Player,
        what: Filter,
        than: Player,
    },
    /// "you control a commander as you cast this spell".
    AsYouCastIt(Box<Condition>),
    /// "that spell is countered this way", "you cast a spell this way": an
    /// event the ability's own earlier words caused.
    ThisWay(Box<Event>),
    /// "Sacrifice a creature. If you can't, sacrifice this artifact", "If
    /// they can't, they lose 2 life": the player could not do what the
    /// instruction before asked of them (CR 101.3: the impossible part is
    /// ignored, and the card says what happens instead).
    Cant(Player),
    /// "X is 10 or more", "its power is greater than each other creature's power".
    AmountIs {
        n: Amount,
        op: Op,
        value: Amount,
    },
    /// "it has an even number of counters on it" (Sab-Sunen): an amount of
    /// the parity said, zero being even ([amount-parity]).
    AmountParity {
        n: Amount,
        parity: Parity,
    },
    /// "it has the same name as another creature you control or a creature
    /// card in your graveyard".
    SameName {
        what: Objects,
        as_any_of: Vec<Objects>,
    },
    /// "this spell was cast from a graveyard".
    CastFrom {
        what: Objects,
        zone: Zone,
    },
    /// "you attacked with two or more creatures this turn".
    AttackedWithThisTurn(Objects),
    /// "you attacked with creatures with total power 6 or greater this
    /// combat" (pack tactics): in this combat phase only.
    AttackedWithThisCombat(Objects),
    /// "the gift was promised".
    GiftPromised,
    /// "you cast this spell during your main phase".
    CastDuring(Step),
    /// "they're searching their libraries".
    Searching {
        who: Player,
        zone: Zone,
    },
    /// "this permanent is attached to a creature you control".
    AttachedTo {
        what: Objects,
        to: Objects,
    },
    /// "it's your first, second, or third turn of the game".
    YourNthTurn(Vec<u32>),
    /// "it's your main phase".
    InStep(Step),
    /// "When this creature dies during combat": it's the combat phase, any
    /// of its steps (CR 506.1).
    DuringCombat,
    /// "before blockers are declared", "before combat": this turn has not
    /// reached that point yet.
    Before(TurnPoint),
    /// "after blockers are declared", "after combat": this turn has passed
    /// that point.
    After(TurnPoint),
    /// "during combat before blockers are declared": the current combat
    /// phase has not reached that point yet. Said only beside
    /// `DuringCombat`, and true in any combat phase of the turn, where a
    /// bare `Before` is the turn's first (Winter's Chill and Rapid Fire
    /// rulings).
    BeforeThisCombat(CombatPoint),
    /// "during combat after blockers are declared": the current combat
    /// phase has passed that point (Aleatory, Trap Runner rulings).
    AfterThisCombat(CombatPoint),
    /// "you've been attacked this step": a creature attacking you, the
    /// player, was declared this step. Creatures that attack only your
    /// planeswalkers or battles don't make it true (Heavy Fog and Eightfold
    /// Maze rulings: "a creature needs to have attacked _you_").
    YouWereAttackedThisStep,
    /// "no mana was spent to cast it".
    NoManaSpentToCast(Objects),
    /// "mana from a Treasure was spent to cast it": any of the mana paid
    /// was produced by such a source (CR 106.3).
    ManaFromSpent {
        from: Objects,
        on: SpentFor,
    },
    WasBargained,
    /// "If evidence was collected" (Crimestopper Sprite): the optional
    /// collect-evidence cost the spell has was paid as it was cast, a linked
    /// ability (CR 701.59c) ([evidence-collected]).
    EvidenceCollected,
    /// "you've cast another spell named ~ this game".
    DidThisGame(Box<Event>),
    /// "it was a creature", "it had counters on it": the condition as it
    /// held when the event happened, not as it holds now.
    Past(Box<Condition>),
    /// "it has mana value 2 or less".
    Has {
        what: Objects,
        cmp: Compare,
    },
    /// "{G}{G} was spent to cast it".
    ManaSpent {
        mana: Mana,
        what: Objects,
    },
    /// "you have the city's blessing".
    CitysBlessing(Player),
    /// "you're the monarch", "an opponent is the monarch" (CR 726.1).
    IsMonarch(Player),
    /// "if you have the initiative" (Feywild Caretaker): the player holds
    /// the designation (CR 727.1).
    HasInitiative(Player),
    /// "if you've completed a dungeon" (Nadaar, Selfless Paladin): the
    /// player completed one earlier this game (CR 309.7).
    CompletedDungeon(Player),
    /// "there is no monarch": no player has the designation (CR 726.1).
    NoMonarch,
    /// "it's night", "it's day", and with `None` "it's neither day nor
    /// night": the game's designation (CR 732.1) ([day-night]).
    TimeOfDay(Option<DayNight>),
    /// "if tribute wasn't paid": the opponent chosen for this card's
    /// tribute didn't have it enter with the counters (CR 702.104b)
    /// ([tribute-not-paid]).
    TributeNotPaid,
    /// "a graveyard has twenty or more cards in it": some one zone of that
    /// kind, not all of them together.
    ZoneHasCards {
        zone: Zone,
        op: Op,
        n: u32,
    },
    /// "it's the second creature spell you cast this turn".
    NthSpellThisTurn {
        what: Objects,
        n: u32,
        spell: Filter,
        who: Player,
    },
    /// "it targets a blue spell".
    Targets {
        what: Objects,
        target: Objects,
    },
    /// "an opponent has more life than you".
    HasMore {
        who: Player,
        what: Holding,
        than: Player,
    },
    /// "you have the most life or are tied for most life" (Preacher of the
    /// Schism): no player has more, and with `or_tied` false no other
    /// player has as much ([most-life]).
    HasMost {
        who: Player,
        what: Holding,
        or_tied: bool,
    },
    /// "this is the fourth time this ability has resolved this turn".
    NthResolution(u32),
    /// "the {1}{B} cost was paid": the alternative cost of that amount.
    CostPaid(Mana),
    /// "this spell's additional cost was paid".
    AdditionalCostPaid,
    /// "if its prowl cost was paid" (Latchkey Faerie), "If this spell's
    /// surge cost was paid" (Crush of Tentacles): the alternative cost its
    /// keyword names was the spell's cost (CR 118.9), which a copy copies
    /// though a copy is never cast (CR 707.10) ([keyword-cost-paid]).
    KeywordCostPaid(String),
    /// "enchanted creature is face down".
    FaceDown(Objects),
    /// "you win the flip", "you lose the flip".
    WonFlip(bool),
    /// "If you win," after a clash: you revealed a card with a higher mana
    /// value than every other card revealed in it (CR 701.30d, [clash]).
    WonClash,
    /// "it was kicked with its {G} kicker".
    KickedWith(Mana),
    Or(Vec<Condition>),
    /// "it entered from your library", "it entered under your control".
    Entered {
        what: Objects,
        from: Option<Zone>,
        under: Option<Player>,
    },
    /// "it wasn't cast": cast at all, by anyone.
    WasCast(Objects),
    /// "this creature attacked or blocked this combat" (Clockwork Beast),
    /// "… this turn": it was declared as an attacker or a blocker in that
    /// combat, or in any combat this turn.
    AttackedOrBlocked {
        what: Objects,
        this_combat: bool,
    },
    /// "if this creature attacked this turn", "~ attacked this combat": it was
    /// declared as an attacker this turn, or in this combat (CR 508.1a).
    Attacked {
        what: Objects,
        this_combat: bool,
    },
    /// "an opponent protects it" (Portent Tracker): the player is the
    /// battle's protector (CR 310.9).
    Protects {
        who: Player,
        what: Objects,
    },
    /// "it wasn't cycled" (Abandoned Sarcophagus): it is not being
    /// discarded to pay a cycling cost (CR 702.29a).
    WasCycled(Objects),
    /// "unless it escaped" (Uro): it, or the spell that became it, was cast
    /// with an escape ability (CR 702.138b).
    Escaped(Objects),
    /// "there is an instant card and a sorcery card in your graveyard".
    ThereAre(Vec<Objects>),
    /// "If a creature card was exiled this way", "if an artifact is
    /// destroyed this way": one of those objects is among what this
    /// ability's verb acted on.
    DoneThisWay {
        what: Objects,
        how: Marked,
    },
    /// "you both own and control this land and a creature named …".
    OwnAndControl(Vec<Objects>),
    /// "damage is prevented this way".
    DamagePreventedThisWay,
    /// "If excess damage was dealt this way" (Orbital Plunge), "… to a
    /// permanent this way" (Bottle-Cap Blast), "… to that creature this
    /// way" (Torch the Witness): the ability's damage dealt more than lethal
    /// damage, loyalty or defense (CR 120.4a, 120.10) to the permanent
    /// said, or to any ([excess-damage]).
    ExcessDamageDealt(Option<Objects>),
    /// "you have max speed": that player's speed is 4 (CR 702.179e).
    MaxSpeed(Player),
    /// "you have an enduring story": a designation storied gives (CR
    /// 702.195b).
    EnduringStory(Player),
    /// "if a Dragon was beheld": the beheld object had the quality when it
    /// was beheld (CR 701.4b).
    Beheld(Objects),
    /// "this spell was cast using teamwork": its caster chose to pay that
    /// keyword's cost (CR 702.194b).
    CastUsing {
        what: Objects,
        keyword: String,
    },
}

/// The game's day/night designation once it has one (CR 732.1)
/// ([day-night]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DayNight {
    Day,
    Night,
}

impl Condition {
    /// Whether the condition asks about "defending player", who is one
    /// player per attacking creature (CR 802.2a): such a condition belongs
    /// inside the restriction it qualifies, never around a static that
    /// would have no one player to test ([defending-player-restriction]).
    pub fn names_defending_player(&self) -> bool {
        struct Find(bool);
        impl crate::walk::Visitor for Find {
            fn enter(&mut self, _: &mut Objects) -> bool {
                true
            }
            fn player(&mut self, p: &mut Player) {
                self.0 |= *p == Player::DefendingPlayer;
            }
        }
        let mut f = Find(false);
        crate::walk::Walk::walk(&mut self.clone(), &mut f);
        f.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Color,
    /// "choose a color other than blue" (Thriving Isle), "a creature type
    /// other than Wall", "a card type other than creature or land": a
    /// choice of `of` (`Color`, `CreatureType` or `CardType`) that is none
    /// of `but`, each a word naming one of its values ([choice-except]).
    Except {
        of: Box<Choice>,
        but: Vec<String>,
    },
    /// "chooses money, friends, or secrets" (Master of Ceremonies): one of
    /// these words, which have no rules meaning, as a vote's (CR 701.38b).
    Words(Vec<String>),
    /// "choose odd or even": a parity, zero being even.
    OddOrEven,
    CreatureType,
    /// "choose a land type": any of the land types (CR 205.3i).
    LandType,
    /// "choose a basic land type": Forest, Island, Mountain, Plains or
    /// Swamp (CR 205.3i).
    BasicLandType,
    /// "choose a nonbasic land type": a land type other than those five.
    NonbasicLandType,
    /// "choose a planeswalker type" (CR 205.3j).
    PlaneswalkerType,
    /// "choose a land type and a basic land type", "choose two basic land
    /// types": two choices made in order, which "the first chosen type" and
    /// "the second chosen type" name ([nth-chosen-type]).
    Two(Box<Choice>, Box<Choice>),
    CardType,
    /// "choose a permanent type": artifact, battle, creature, enchantment,
    /// land or planeswalker (CR 110.4).
    PermanentType,
    /// "choose a card name", "choose a nonland card name": the name of a
    /// card the filter describes (CR 201.4a), its kind always `Card`.
    CardName(Filter),
    Number,
    /// "Choose 1, 2, or 3 at random." (Tibalt's Trickery): one of these
    /// numbers, picked by the chooser or by chance, which "that many" after
    /// it counts ([number-among]).
    NumberAmong(Vec<u32>, PlayerPick),
    /// "choose a player", "choose a player at random" (Scrambleverse): who
    /// picks, the chooser or chance ([at-random]).
    Player(PlayerPick),
    /// "choose an opponent", "choose an opponent at random" (Vial Smasher).
    Opponent(PlayerPick),
    /// "choose target artifact card in your graveyard".
    Objects(Objects),
    /// "choose a counter on target permanent or suspended card"
    /// (Clockspinning): one counter on it, whose kind later sentences
    /// name as `CounterKind::Chosen`.
    CounterOn(Objects),
    /// "choose target creature you control and target creature you don't
    /// control": two targets chosen at once, each its own target (CR
    /// 115.1), which later sentences tell apart by description ("the
    /// creature you control") or name together ("those creatures")
    /// ([choose-targets]).
    Targets(Vec<Objects>),
    /// "choose artifact, creature, enchantment, instant, or sorcery": one
    /// of these card types.
    CardTypeAmong(Vec<String>),
    /// "choose land or nonland" (Abundant Harvest, Abundance): whether a
    /// card is a land, which "of the chosen kind" then tests
    /// ([land-or-nonland]).
    LandOrNonland,
    /// "choose two abilities from among first strike, vigilance, and
    /// lifelink" (Greymond): that many different ones of those listed.
    KeywordsAmong {
        n: u32,
        among: Vec<Keyword>,
    },
    /// "choose target opponent": a target, so it can be illegal on
    /// resolution and hexproof stops it, where "choose an opponent" is not.
    TargetOpponent,
    TargetPlayer,
    /// "an artifact, a creature, an enchantment, and a planeswalker from
    /// among the nonland permanents they control": one of each.
    OneOfEach {
        picks: Vec<Filter>,
        among: Objects,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Holding {
    Life,
    CardsInHand,
    CardsInGraveyard,
    Opponents,
    /// "an opponent has three or more poison counters" (corrupted): the
    /// counters of a kind on the player (CR 122.1, [player-has-counters]).
    Counters(CounterKind),
}

/// The basic land types (CR 205.3i), as a token's subtypes say them.
pub const BASIC_LAND_TYPES: [&str; 5] = ["plains", "island", "swamp", "mountain", "forest"];

/// "each turn" or "during each of your turns", after "the first …".
#[derive(Clone, Debug, PartialEq)]
pub enum EachTurn {
    Turn,
    YourTurn,
}

impl Post {
    /// "from among them", "among those cards": the pool a choice is made
    /// from, said by pronoun, before it is a pointer ([backref]).
    pub fn pool() -> Post {
        Post::FromAmong(Box::new(Objects {
            quant: Quant::Unresolved(Hint::Pool),
            filter: Filter::default(),
        }))
    }

    pub fn is_pool(&self) -> bool {
        matches!(self, Post::FromAmong(x)
            if x.quant == Quant::Unresolved(Hint::Pool) && x.filter == Filter::default())
    }
}

/// "a land", as a player plays one.
pub fn a_land() -> Objects {
    Objects {
        quant: Quant::One,
        filter: Filter {
            alts: vec![vec![Adj::Type("land".into())]],
            kind: None,
            posts: Vec::new(),
            or: None,
        },
    }
}

/// "<player> descended": a permanent card was put into that player's
/// graveyard from anywhere (CR 700.11), Oracle's shorthand undone.
pub fn descended(who: Player) -> Event {
    Event::PutInto {
        what: Objects {
            quant: Quant::One,
            filter: Filter {
                alts: Vec::new(),
                kind: Some(Noun::PermanentCard),
                posts: Vec::new(),
                or: None,
            },
        },
        to: Zone::Graveyard(who),
        from: Zone::Anywhere,
    }
}

impl Ability {
    /// The effects an ability's text lists, where it lists some.
    pub fn effects_mut(&mut self) -> Option<&mut Vec<Effect>> {
        match self {
            Ability::Spell(es)
            | Ability::Activated { effect: es, .. }
            | Ability::Loyalty { effect: es, .. }
            | Ability::Triggered { effect: es, .. }
            | Ability::Spree { effect: es, .. }
            | Ability::PawprintMode { effect: es, .. }
            | Ability::Chapter { effect: es, .. } => Some(es),
            Ability::Labelled { ability, .. } => ability.effects_mut(),
            _ => None,
        }
    }
}

/// Which side of a block `Event::BlockedWith`'s object is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlockHow {
    /// "blocks a creature".
    Blocks,
    /// "becomes blocked by a creature".
    BlockedBy,
    /// "blocks or becomes blocked by a creature": either.
    Either,
}
