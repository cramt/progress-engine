//! Spells' and triggered abilities' effects, run through the game: targets
//! chosen on casting and checked again on resolution, a hand revealed and
//! a card chosen from it, damage, scry, draw, an enters trigger; and
//! combat, with what attacking triggers.

use std::path::Path;
use std::sync::OnceLock;

use chancellor_of_the_spires::deck::{self, CardText, DeckCards, Oracle, Side, TwoFaced};
use chancellor_of_the_spires::game::*;
use chancellor_of_the_spires::lower::HandChoice;
use chancellor_of_the_spires::model::{pt, Ability, CardType, Color, Counter, ObjectId, PlayerId};
use chip_scryfall::index::IndexFile;

const ME: PlayerId = PlayerId(0);
const THEM: PlayerId = PlayerId(1);

fn index() -> &'static IndexFile {
    static INDEX: OnceLock<IndexFile> = OnceLock::new();
    INDEX.get_or_init(|| {
        IndexFile::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../decks/index.jsonl"))
            .expect("decks/index.jsonl")
    })
}

/// The seed-searching helpers (`planned`, `deal_both`) build a deck for each
/// seed they try, and Diregraf Colossus's test tried hundreds: looking every
/// card up again was 30s of CPU for one test.
fn card(name: &str) -> CardText {
    thread_local! {
        static CARDS: std::cell::RefCell<std::collections::HashMap<String, CardText>> =
            Default::default();
    }
    if let Some(c) = CARDS.with(|m| m.borrow().get(name).cloned()) {
        return c;
    }
    let c = looked_up(name);
    CARDS.with(|m| m.borrow_mut().insert(name.to_string(), c.clone()));
    c
}

fn looked_up(name: &str) -> CardText {
    if name == UNREADABLE {
        return unreadable();
    }
    if name == DRUM_ELF {
        return drum_elf();
    }
    if let Some(c) = invented(name) {
        return c;
    }
    if let Some(c) = battle(name) {
        return c;
    }
    if let Some(c) = planeswalker(name) {
        return c;
    }
    two_faced(name).unwrap_or_else(|| deck::card(name, index()).unwrap_or_else(|e| panic!("{e}")))
}

/// A card of a type no rule names, whose characteristics the layers can't
/// read: whether a filter matches it is unknown.
const UNREADABLE: &str = "Unreadable Gizmo";

fn unreadable() -> CardText {
    CardText {
        name: UNREADABLE.into(),
        type_line: "Gizmo".into(),
        mana_cost: "{1}".into(),
        oracle: Oracle::OneFace(String::new()),
        mana_value: 1,
        colors: Vec::new(),
        pt: None,
        defense: None,
        loyalty: None,
        identity: Vec::new(),
    }
}

/// An Elf whose mana ability taps it and another Elf, as no printed card
/// does yet: the one cost can't tap it twice.
const DRUM_ELF: &str = "Drum Elf";

fn drum_elf() -> CardText {
    CardText {
        name: DRUM_ELF.into(),
        type_line: "Creature — Elf".into(),
        mana_cost: "{G}".into(),
        oracle: Oracle::OneFace("{T}, Tap an untapped Elf you control: Add {G}{G}.".into()),
        mana_value: 1,
        colors: vec![Color::Green],
        pt: Some(pt(1, 1)),
        defense: None,
        loyalty: None,
        identity: vec![Color::Green],
    }
}

/// Battles no printed card is: a Siege of no text, to be attacked and
/// damaged without its enters trigger, and a battle of no battle type.
fn battle(name: &str) -> Option<CardText> {
    let type_line = match name {
        "Test Siege" => "Battle — Siege",
        "Test Battle" => "Battle",
        _ => return None,
    };
    Some(CardText {
        name: name.into(),
        type_line: type_line.into(),
        mana_cost: "{R}".into(),
        oracle: Oracle::OneFace(String::new()),
        mana_value: 1,
        colors: vec![Color::Red],
        pt: None,
        defense: Some(4),
        loyalty: None,
        identity: vec![Color::Red],
    })
}

/// A planeswalker no printed card is, for {R} so a test casts it on its
/// first turn: loyalty 3, a +1, a −X and a −4.
const WALKER: &str = "Test Walker";

/// Planeswalkers whose loyalty abilities or printed loyalty the engine
/// refuses: a "+X", and a loyalty printed "X".
fn odd_walker(name: &str) -> Option<CardText> {
    let (oracle, loyalty) = match name {
        "Test Plus-X Walker" => ("+X: Draw a card.\n−1: Draw a card.", Some(3)),
        "Test X Walker" => ("+1: Draw a card.", None),
        _ => return None,
    };
    Some(CardText {
        oracle: Oracle::OneFace(oracle.into()),
        loyalty,
        name: name.into(),
        ..planeswalker(WALKER).expect("Test Walker")
    })
}

fn planeswalker(name: &str) -> Option<CardText> {
    if let Some(c) = odd_walker(name) {
        return Some(c);
    }
    (name == WALKER).then(|| CardText {
        name: name.into(),
        type_line: "Legendary Planeswalker — Test".into(),
        mana_cost: "{R}".into(),
        oracle: Oracle::OneFace(
            "+1: Test Walker deals 1 damage to any target.\n\
             −X: Exile each permanent with mana value X or less that's one or more colors.\n\
             −4: Draw a card."
                .into(),
        ),
        mana_value: 1,
        colors: vec![Color::Red],
        pt: None,
        defense: None,
        loyalty: Some(3),
        identity: vec![Color::Red],
    })
}

/// A modal spell's one mode, by its index in the text.
fn mode(k: u8) -> Modes {
    Modes::of([k]).expect("a mode")
}

/// Cards no printed card is, for a branch only they reach.
fn invented(name: &str) -> Option<CardText> {
    let (type_line, mana_cost, oracle, colors, power) = match name {
        // Kolaghan's Command and Atarka's Command for one mana, so a test
        // casts them on its first turn.
        // Its own cost change beside morph, which a face-down spell
        // hasn't (CR 708.2).
        "Test Morph Mauler" => (
            "Creature — Beast",
            "{3}{B}",
            "This spell costs {1} less to cast if an opponent controls no basic lands.\nMorph {2}{B}",
            vec![Color::Black],
            Some(pt(3, 3)),
        ),
        // An ability from a graveyard whose cost is more than mana, which
        // the engine doesn't offer.
        "Test Grave Climber" => (
            "Creature — Zombie",
            "{B}",
            "{1}, Pay 1 life: Return this card from your graveyard to your hand.",
            vec![Color::Black],
            Some(pt(1, 1)),
        ),
        // One limited by more than its timing.
        "Test Grave Hopper" => (
            "Creature — Zombie",
            "{B}",
            "{1}: Return this card from your graveyard to your hand. Activate only once each turn.",
            vec![Color::Black],
            Some(pt(1, 1)),
        ),
        // Twelve white mana at once, for two activations in one step.
        "Test White Cache" => (
            "Artifact",
            "{0}",
            "{T}: Add {W}{W}{W}{W}{W}{W}{W}{W}{W}{W}{W}{W}.",
            vec![],
            None,
        ),
        // One doing more than returning its card.
        "Test Grave Scholar" => (
            "Creature — Zombie",
            "{B}",
            "{1}: Return this card from your graveyard to your hand, then draw a card.",
            vec![Color::Black],
            Some(pt(1, 1)),
        ),
        // An upkeep-only ability of a permanent, for nothing.
        "Test Upkeep Totem" => (
            "Artifact",
            "{0}",
            "{0}: You gain 1 life. Activate only during your upkeep.",
            vec![],
            None,
        ),
        // A creature printed with no power or toughness, as "∞" reads.
        "Test Statue" => ("Artifact Creature — Golem", "{0}", "", vec![], None),
        // Volcanic Salvo's own cost change on a spell that needs no
        // target, for five mana.
        "Test Salvo" => (
            "Sorcery",
            "{4}{R}",
            "This spell costs {X} less to cast, where X is the total power of creatures you control.\nDraw a card.",
            vec![Color::Red],
            None,
        ),
        // Xantid Swarm's restriction on a blocker's trigger, whose
        // "defending player" the engine reads only of an attacker.
        "Test Blocking Swarm" => (
            "Creature — Insect",
            "{G}",
            "Whenever this creature blocks, defending player can't cast spells this turn.",
            vec![Color::Green],
            Some(pt(0, 1)),
        ),
        // Sky Tether's "loses" of hexproof, which no printed static says
        // but a "can't have" one does.
        "Test Unveiling" => (
            "Enchantment — Aura",
            "{U}",
            "Enchant creature\nEnchanted creature loses hexproof.",
            vec![Color::Blue],
            None,
        ),
        // Psychosis Crawler's count, of only some of the hand's cards.
        "Test Picky Crawler" => (
            "Artifact Creature — Phyrexian Horror",
            "{2}",
            "Test Picky Crawler's power and toughness are each equal to the number of creature cards in your hand.",
            vec![],
            None,
        ),
        // Katilda's Rising Dawn's protection from a creature type, printed.
        "Test Vampire Ward" => (
            "Creature — Human Knight",
            "{W}",
            "Protection from Vampires",
            vec![Color::White],
            Some(pt(2, 2)),
        ),
        "Test Spirit" => ("Creature — Spirit", "{W}", "", vec![Color::White], Some(pt(1, 1))),
        "Test Vampire" => (
            "Creature — Vampire",
            "{R}",
            "",
            vec![Color::Red],
            Some(pt(1, 1)),
        ),
        // Katilda's Rising Dawn's static, for one mana and without its
        // replacement.
        "Test Dawn" => (
            "Enchantment — Aura",
            "{W}",
            "Enchant creature\nEnchanted creature has flying, lifelink, and protection from Vampires, and it gets +X/+X, where X is the number of permanents you control that are Spirits and/or enchantments.",
            vec![Color::White],
            None,
        ),
        // An instruction's "if you control another Pirate", which no
        // source reads.
        "Test Plunder" => (
            "Sorcery",
            "{U}",
            "Draw a card. If you control another Pirate, draw a card.",
            vec![Color::Blue],
            None,
        ),
        // A "can't cast spells this turn" of mine, at instant speed.
        "Test Hush" => (
            "Instant",
            "{R}",
            "You can't cast spells this turn.",
            vec![Color::Red],
            None,
        ),
        // The same of a target player.
        "Test Gag" => (
            "Instant",
            "{R}",
            "Target player can't cast spells this turn.",
            vec![Color::Red],
            None,
        ),
        // Volcanic Salvo's word "target" naming two, and Choking
        // Tethers' naming four, each for one mana.
        "Test Volley" => (
            "Sorcery",
            "{R}",
            "This spell deals 2 damage to each of up to two target creatures and/or planeswalkers.",
            vec![Color::Red],
            None,
        ),
        "Test Tethers" => (
            "Instant",
            "{U}",
            "Tap up to four target creatures.",
            vec![Color::Blue],
            None,
        ),
        // Hagra Mauling's own cost change on a spell that needs no
        // target, for two mana.
        "Test Mauling" => (
            "Instant",
            "{1}{B}",
            "This spell costs {1} less to cast if an opponent controls no basic lands.\nDraw a card.",
            vec![Color::Black],
            None,
        ),
        // Eternalize on a characteristic-defining ability's power and
        // toughness, which the copy's 4/4 leaves out (CR 707.9d); no
        // printed card has both.
        "Eternal Lhurgoyf" => (
            "Creature — Lhurgoyf",
            "{1}{G}",
            "Eternal Lhurgoyf's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1.\nEternalize {G}",
            vec![Color::Green],
            Some(pt(0, 1)),
        ),
        // Embalm for a cost with an {X}, which no printed card has.
        "Embalmed Hound" => (
            "Creature — Dog",
            "{W}",
            "Embalm {X}{W}",
            vec![Color::White],
            Some(pt(1, 1)),
        ),
        // Squee's return from the graveyard, priced: a "may pay" around
        // the instruction that says where the ability works.
        "Priced Squee" => (
            "Creature — Goblin",
            "{B}",
            "At the beginning of your upkeep, you may pay {B}. If you do, return this card from your graveyard to your hand.",
            vec![Color::Black],
            Some(pt(1, 1)),
        ),
        // Enduring Curiosity's return, as an artifact, of an enchantment
        // with an enchantment type the engine knows no set of.
        "Shrine Revenant" => (
            "Enchantment — Shrine",
            "{G}",
            "When this enchantment dies, return it to the battlefield under its owner's control. It's an artifact.",
            vec![Color::Green],
            None,
        ),
        // Kardur, Doomscourge's dies trigger alone, and one on blockers
        // too, which no printed card's Insight reads whole.
        "Doomscourge Echo" => (
            "Creature — Demon",
            "{B}",
            "Whenever an attacking creature dies, each opponent loses 1 life and you gain 1 life.",
            vec![Color::Black],
            Some(pt(4, 3)),
        ),
        // Snuff Out's alternative cost under a condition on power, which
        // the lowering of a card's own condition (`card_you_control`)
        // keeps out, to what each permanent is by type and mana value.
        "Brutal Snuff" => (
            "Instant",
            "{3}{B}",
            "If you control a creature with power 4 or greater, you may pay 4 life rather than pay this spell's mana cost.\nDestroy target nonblack creature.",
            vec![Color::Black],
            None,
        ),
        // A dies trigger with an intervening "if", which no printed card
        // the engine runs has where its source can die beside the creature.
        "Goblin Tallyer" => (
            "Creature — Goblin",
            "{W}",
            "Whenever another Goblin dies, if you control a Plains, you gain 1 life.",
            vec![Color::White],
            Some(pt(1, 1)),
        ),
        // A dies trigger reading the type its source chose, which no
        // printed card the engine runs has.
        "Kindred Mourner" => (
            "Creature — Human",
            "{W}",
            "As this creature enters, choose a creature type.\nWhenever another creature of the chosen type dies, you gain 1 life.",
            vec![Color::White],
            Some(pt(1, 1)),
        ),
        // Electrodominance's cast from the hand narrowed to a kind of
        // spell, which `Effect::CastFromHand` doesn't read.
        "Narrow Dominance" => (
            "Instant",
            "{X}{R}{R}",
            "Narrow Dominance deals X damage to any target. You may cast a creature spell with mana value X or less from your hand without paying its mana cost.",
            vec![Color::Red],
            None,
        ),
        // A combat restriction as long as something `CombatRule` doesn't
        // read, which no printed card in the milestone has.
        "Bashful Hatchling" => (
            "Creature — Bird",
            "{G}",
            "This creature can't block as long as it has two or more +1/+1 counters on it.",
            vec![Color::Green],
            Some(pt(1, 1)),
        ),
        // An anthem over attackers and blockers, which no printed card
        // the engine runs has.
        "Shieldwall Banner" => (
            "Enchantment",
            "{W}",
            "Attacking or blocking creatures you control get +1/+1.",
            vec![Color::White],
            None,
        ),
        // Choking Sands' shape with an "if" on a narrower land than it
        // targets.
        "Narrow Sands" => (
            "Sorcery",
            "{B}",
            "Destroy target land. If that nonbasic land was a Desert, this spell deals 2 damage to the land's controller.",
            vec![Color::Black],
            None,
        ),
        // A "was" of a target spell, which may have left the stack.
        "Hindsight Denial" => (
            "Instant",
            "{U}",
            "Counter target spell. If it was red, you gain 2 life.",
            vec![Color::Blue],
            None,
        ),
        "Melee Witness" => (
            "Creature — Human",
            "{B}",
            "Whenever an attacking or blocking creature dies, you gain 1 life.",
            vec![Color::Black],
            Some(pt(1, 1)),
        ),
        // A land found entering with a counter whose rules (CR 122.1c)
        // the engine doesn't run.
        "Shielded Search" => (
            "Sorcery",
            "{G}",
            "Search your library for a basic land card, put it onto the battlefield with a shield counter on it, then shuffle.",
            vec![Color::Green],
            None,
        ),
        // A land found entering with a counter, whichever land it is.
        "Countered Search" => (
            "Sorcery",
            "{G}",
            "Search your library for a land card, put it onto the battlefield with a +1/+1 counter on it, then shuffle.",
            vec![Color::Green],
            None,
        ),
        // Cabal Ritual's threshold "instead" after a draw, which may
        // change the count.
        "Threshold Insight" => (
            "Sorcery",
            "{U}",
            "Draw a card.\nThreshold — Draw two cards instead if there are seven or more cards in your graveyard.",
            vec![Color::Blue],
            None,
        ),
        // A stun counter for one mana, on anything.
        "Stun Dart" => (
            "Instant",
            "{W}",
            "Put a stun counter on target permanent.",
            vec![Color::White],
            None,
        ),
        // A creature's control given at instant speed, for a red mana.
        "Instant Threat" => (
            "Instant",
            "{R}",
            "Target player gains control of target creature.",
            vec![Color::Red],
            None,
        ),
        // Kunoros, Hound of Athreos's two locks for no mana.
        // Underworld Breach's grant of escape for no mana, to instants or
        // to creatures only.
        "Instant Breach" => (
            "Enchantment",
            "{0}",
            "Each instant card in your graveyard has escape. The escape cost is equal to the card's mana cost plus exile three other cards from your graveyard.",
            vec![],
            None,
        ),
        // Sway of the Stars' life totals for no mana.
        "Zero Sway" => (
            "Sorcery",
            "{0}",
            "Each player's life total becomes 1.",
            vec![],
            None,
        ),
        // Creeping Tar Pit's "It can't be blocked this turn" on a
        // creature, for no mana.
        "Zero Shade" => (
            "Creature — Shade",
            "{0}",
            "{0}: This creature can't be blocked this turn.",
            vec![],
            Some(pt(2, 2)),
        ),
        // Biorhythm for no mana.
        "Zero Biorhythm" => (
            "Sorcery",
            "{0}",
            "Each player's life total becomes the number of creatures they control.",
            vec![],
            None,
        ),
        // Forbid's buyback on a spell for no mana with no target.
        "Zero Forbid" => (
            "Instant",
            "{0}",
            "Buyback—Discard two cards.\nYou gain 1 life.",
            vec![],
            None,
        ),
        "Creature Breach" => (
            "Enchantment",
            "{0}",
            "Each creature card in your graveyard has escape. The escape cost is equal to the card's mana cost plus exile three other cards from your graveyard.",
            vec![],
            None,
        ),
        "Graveyard Warden" => (
            "Creature — Dog",
            "{0}",
            "Creature cards in graveyards can't enter the battlefield.\nPlayers can't cast spells from graveyards.",
            vec![],
            Some(pt(1, 1)),
        ),
        // Reanimate's return, of an artifact card and with no life.
        "Artifact Raiser" => (
            "Sorcery",
            "{B}",
            "Put target artifact card from a graveyard onto the battlefield under your control.",
            vec![Color::Black],
            None,
        ),
        // A "Discard your hand" cost beside a target in a graveyard.
        "Hand Dump Raiser" => (
            "Artifact",
            "{1}",
            "{R}, Discard your hand: Return target creature card from your graveyard to the battlefield.",
            vec![],
            None,
        ),
        // Repeal's target on an ability with {X} in its activation cost.
        "Repeal Engine" => (
            "Artifact",
            "{0}",
            "{X}, {T}: Return target nonland permanent with mana value X to its owner's hand.",
            vec![],
            None,
        ),
        // Repeal's target on a trigger, which no cost sets an X for.
        "Trigger Repealer" => (
            "Creature — Wizard",
            "{1}{U}",
            "When this creature enters, return target nonland permanent with mana value X to its owner's hand.",
            vec![Color::Blue],
            Some(pt(1, 1)),
        ),
        // Phyrexian Totem's "if it's a creature", read of a creature that
        // has died by the time it resolves.
        "Martyred Elf" => (
            "Creature — Elf",
            "{G}",
            "Whenever this permanent is dealt damage, if it's a creature, you gain 2 life.",
            vec![Color::Green],
            Some(pt(1, 1)),
        ),
        // Hidden Gibbons on an Equipment, whose subtype the engine can't
        // tell goes with the artifact type it loses.
        "Hidden Gear" => (
            "Artifact — Equipment",
            "{1}",
            "When an opponent casts an instant spell, if this permanent is an artifact, it becomes a 4/4 Ape creature.",
            vec![],
            None,
        ),
        // The same until end of turn, activated.
        "Ape Gear" => (
            "Artifact — Equipment",
            "{1}",
            "{1}: This artifact becomes a 2/2 Ape creature until end of turn.",
            vec![],
            None,
        ),
        // Ramosian Sergeant's search for nothing to pay but a tap.
        "Rebel Beacon" => (
            "Artifact",
            "{0}",
            "{T}: Search your library for a Rebel permanent card with mana value 2 or less, put it onto the battlefield, then shuffle.",
            vec![],
            None,
        ),
        // Heartless Act the other way round: a target with a +1/+1
        // counter on it.
        // A counter put on a target in response (CR 608.2b).
        "Counter Gift" => (
            "Instant",
            "{B}",
            "Put a +1/+1 counter on target creature.",
            vec![Color::Black],
            None,
        ),
        "Counter Snuffer" => (
            "Instant",
            "{B}",
            "Destroy target creature with a +1/+1 counter on it.",
            vec![Color::Black],
            None,
        ),
        // Oblivion Stone's two abilities, cheap enough to cast in a turn.
        "Fate Marker" => (
            "Instant",
            "{0}",
            "Put a fate counter on target permanent.",
            vec![],
            None,
        ),
        // The other way round: each with a counter.
        "Counter Purge" => (
            "Sorcery",
            "{B}",
            "Destroy each creature with a +1/+1 counter on it.",
            vec![Color::Black],
            None,
        ),
        // Any kind: each with no counter at all.
        "Clean Sweep" => (
            "Sorcery",
            "{B}",
            "Destroy each creature with no counters on it.",
            vec![Color::Black],
            None,
        ),
        "Fate Sweep" => (
            "Sorcery",
            "{B}",
            "Destroy each nonland permanent without a fate counter on it, then remove all fate counters from all permanents.",
            vec![Color::Black],
            None,
        ),
        // Blast Zone's sweep with no charge counter, so mana value 0,
        // which every land has too.
        "Zero Zone" => (
            "Artifact",
            "{0}",
            "{T}, Sacrifice this artifact: Destroy each nonland permanent with mana value equal to the number of charge counters on this artifact.",
            vec![],
            None,
        ),
        // Blast Zone's "each nonland permanent" with no mana value.
        "Nonland Sweep" => (
            "Sorcery",
            "{B}",
            "Destroy each nonland permanent.",
            vec![Color::Black],
            None,
        ),
        // A one-drop with a counter on it, for Heartless Act's "with no
        // counters on it".
        "Countered Bear" => (
            "Creature — Bear",
            "{G}",
            "This creature enters with a +1/+1 counter on it.",
            vec![Color::Green],
            Some(pt(1, 1)),
        ),
        // "That player" of a step trigger that works from the graveyard.
        "Upkeep Haunt" => (
            "Creature — Spirit",
            "{B}",
            "At the beginning of each player's upkeep, if this card is in your graveyard, that player loses 1 life.",
            vec![Color::Black],
            Some(pt(1, 1)),
        ),
        // Syr Ginger's "as long as an opponent controls a planeswalker",
        // over a kind of permanent these tests can cast.
        "Envious Brute" => (
            "Creature — Ogre",
            "{R}",
            "This creature has haste as long as an opponent controls an artifact.",
            vec![Color::Red],
            Some(pt(2, 2)),
        ),
        // A search that can find an Aura (CR 303.4f).
        "Aura Beacon" => (
            "Artifact",
            "{0}",
            "{T}: Search your library for an enchantment card with mana value 3 or less, put it onto the battlefield, then shuffle.",
            vec![],
            None,
        ),
        // An exile from the hand by a quality only the layers carry.
        "Feathered Pitch" => (
            "Instant",
            "{0}",
            "As an additional cost to cast this spell, exile a card with flying from your hand.\nDraw a card.",
            vec![Color::Blue],
            None,
        ),
        // Envious Brute's condition over power, which the layers set.
        "Envious Giant" => (
            "Creature — Giant",
            "{R}",
            "This creature has haste as long as an opponent controls a creature with power 4 or greater.",
            vec![Color::Red],
            Some(pt(2, 2)),
        ),
        // A "creature dies" trigger, which no noncreature's dying sets off.
        "Grave Watcher" => (
            "Creature — Zombie",
            "{0}",
            "Whenever another creature dies, you gain 1 life.",
            vec![],
            Some(pt(1, 1)),
        ),
        // A Rebel that's no permanent card (CR 308.1).
        "Rebel Uprising" => (
            "Kindred Sorcery — Rebel",
            "{W}",
            "You gain 1 life.",
            vec![Color::White],
            None,
        ),
        // "Enters prepared" on a card with no prepare spell, which can't
        // become prepared (CR 722.3a).
        "Unprepared Bear" => (
            "Creature — Bear",
            "{G}",
            "This creature enters prepared.",
            vec![Color::Green],
            Some(pt(2, 2)),
        ),
        // "Colorless" beside a color, which no token is (CR 105.2c).
        "Two-Toned Maker" => (
            "Creature — Wizard",
            "{1}{W}",
            "When this creature enters, create a 1/1 white colorless Soldier creature token.",
            vec![Color::White],
            Some(pt(1, 1)),
        ),
        // Repeal's target, suspended: cast without paying its mana cost,
        // it has an X no one announced (CR 107.3b).
        "Suspended Repeal" => (
            "Sorcery",
            "{X}{U}",
            "Suspend 1—{U}\nReturn target nonland permanent with mana value X to its owner's hand.",
            vec![Color::Blue],
            None,
        ),
        // A filter over hexproof, which "hexproof from" would also
        // answer (CR 702.11e).
        "Hexproof Snipe" => (
            "Instant",
            "{R}",
            "Target creature without hexproof gets -1/-1 until end of turn.",
            vec![Color::Red],
            None,
        ),
        // Control of an Aura taken a turn after it entered: the same
        // object, so not one that entered this turn (CR 400.7).
        "Aura Heist" => (
            "Sorcery",
            "{U}",
            "Target player gains control of target enchantment.",
            vec![Color::Blue],
            None,
        ),
        // Shardmage's Rescue's condition on an Aura any player may
        // control, so its control can change and it stays.
        "Fleeting Boon" => (
            "Enchantment — Aura",
            "{G}",
            "Enchant creature\nAs long as this Aura entered this turn, enchanted creature gets +2/+2.",
            vec![Color::Green],
            None,
        ),
        // Drake Familiar's return, of anyone's enchantment.
        "Loose Familiar" => (
            "Creature — Drake",
            "{1}{U}",
            "Flying\nWhen this creature enters, sacrifice it unless you return an enchantment to its owner's hand.",
            vec![Color::Blue],
            Some(pt(2, 1)),
        ),
        // A Lair's return, of two lands.
        "Double Lair" => (
            "Land — Lair",
            "",
            "When this land enters, sacrifice it unless you return two non-Lair lands you control to their owner's hand.",
            vec![],
            None,
        ),
        // Earthquake's damage to its controller's opponents only.
        "Quake of Spite" => (
            "Sorcery",
            "{R}",
            "This spell deals 1 damage to each creature and each opponent.",
            vec![Color::Red],
            None,
        ),
        // Earthquake's damage beside a target player's.
        "Aimed Quake" => (
            "Sorcery",
            "{R}",
            "This spell deals 1 damage to each creature and target player.",
            vec![Color::Red],
            None,
        ),
        // "Entered this turn" of an object other than its source.
        "Fresh Glory" => (
            "Enchantment",
            "{W}",
            "As long as a creature entered this turn, creatures you control get +1/+1.",
            vec![Color::White],
            None,
        ),
        // A filter over a keyword the layers don't name.
        "Flash Snipe" => (
            "Instant",
            "{R}",
            "Target creature with flash gets -1/-1 until end of turn.",
            vec![Color::Red],
            None,
        ),
        // Akroma's Vengeance for one mana: a creature and the Aura on it
        // destroyed at once.
        "Cheap Vengeance" => (
            "Sorcery",
            "{W}",
            "Destroy all artifacts, creatures, and enchantments.",
            vec![Color::White],
            None,
        ),
        // Bomat Courier's return on a spell, which has no object to have
        // exiled anything with.
        "Courier's Recall" => (
            "Instant",
            "{R}",
            "Put all cards exiled with this spell into their owners' hands.",
            vec![Color::Red],
            None,
        ),
        // Abundant Growth granting Gaea's Cradle's ability, which counts.
        "Cradle Growth" => (
            "Enchantment — Aura",
            "{G}",
            "Enchant land\nEnchanted land has \"{T}: Add {G} for each creature you control.\"",
            vec![Color::Green],
            None,
        ),
        "Kolaghan's Quick Command" => (
            "Instant",
            "{R}",
            "Choose two —\n• Return target creature card from your graveyard to your hand.\n• Target player discards a card.\n• Destroy target artifact.\n• This spell deals 2 damage to any target.",
            vec![Color::Black, Color::Red],
            None,
        ),
        "Atarka's Quick Command" => (
            "Instant",
            "{R}",
            "Choose two —\n• Your opponents can't gain life this turn.\n• This spell deals 3 damage to each opponent.\n• You may put a land card from your hand onto the battlefield.\n• Creatures you control get +1/+1 and gain reach until end of turn.",
            vec![Color::Red, Color::Green],
            None,
        ),
        // A Command two of whose modes say "target player", as Primal
        // Command's do.
        "Two Player Command" => (
            "Sorcery",
            "{G}",
            "Choose two —\n• Target player gains 7 life.\n• Target player draws a card.\n• This spell deals 3 damage to each opponent.",
            vec![Color::Green],
            None,
        ),
        // Diregraf Colossus counting every graveyard, not its
        // controller's.
        "Every Yard Colossus" => (
            "Creature — Zombie Giant",
            "{2}{B}",
            "This creature enters with a +1/+1 counter on it for each Zombie card in all graveyards.",
            vec![Color::Black],
            Some(pt(2, 2)),
        ),
        // A predefined token not read yet (CR 111.10w), and one with more
        // said of it (CR 111.10).
        "Vibranium Test" => (
            "Sorcery",
            "{R}",
            "Create a Vibranium token.",
            vec![Color::Red],
            None,
        ),
        // Goblin Tinkerer's ability, its artifact dealing damage to each
        // creature, which another object's damage isn't read for yet.
        "Tinkerer Sweep Test" => (
            "Sorcery",
            "{R}",
            "Destroy target artifact. That artifact deals damage equal to its mana value to each creature.",
            vec![Color::Red],
            None,
        ),
        // A bonus for each permanent with a power, which layer 7c would
        // count half applied.
        "Power Count Test" => (
            "Creature — Bear",
            "{G}",
            "This creature gets +1/+1 for each creature you control with power 4 or greater.",
            vec![Color::Green],
            Some(pt(1, 1)),
        ),
        // Shark Typhoon's cast trigger alone, for one mana, apart from its
        // cycling.
        "Typhoon Test" => (
            "Enchantment",
            "{U}",
            "Whenever you cast a noncreature spell, create an X/X blue Shark creature token with flying, where X is that spell's mana value.",
            vec![Color::Blue],
            None,
        ),
        // "It" the enchanted creature, not the Aura whose static it is.
        "Attached Count Test" => (
            "Enchantment — Aura",
            "{W}",
            "Enchant creature\nEnchanted creature gets +1/+1 for each Aura attached to it.",
            vec![Color::White],
            None,
        ),
        // Shark Typhoon's cycle trigger on a cycling cost with no {X}, so
        // nothing sets the X it reads.
        "Cycled X Test" => (
            "Enchantment",
            "{U}",
            "Cycling {2}\nWhen you cycle this card, create an X/X blue Shark creature token with flying.",
            vec![Color::Blue],
            None,
        ),
        // A cycle trigger alone, without "or discard".
        "Cycle Watch Test" => (
            "Enchantment",
            "{1}{R}",
            "Whenever a player cycles a card, you gain 1 life.",
            vec![Color::Red],
            None,
        ),
        "Clue Test" => (
            "Sorcery",
            "{R}",
            "Create a Clue token.",
            vec![Color::Red],
            None,
        ),
        "Investigate Test" => ("Sorcery", "{R}", "Investigate.", vec![Color::Red], None),
        "Proliferate Test" => ("Sorcery", "{R}", "Proliferate.", vec![Color::Red], None),
        // Gaea's Blessing's shuffle, with exactly three.
        "Shuffle Exactly Test" => (
            "Sorcery",
            "{G}",
            "Target player shuffles three target cards from their graveyard into their library.",
            vec![Color::Green],
            None,
        ),
        "Mill Target Test" => (
            "Sorcery",
            "{R}",
            "Target player mills three cards.",
            vec![Color::Red],
            None,
        ),
        // Magma Spray's replacement, with somewhere other than exile.
        "Spray To Hand Test" => (
            "Instant",
            "{R}",
            "This spell deals 2 damage to target creature. If that creature would die this turn, return it to its owner's hand instead.",
            vec![Color::Red],
            None,
        ),
        "Investigate Opponent May Test" => (
            "Sorcery",
            "{R}",
            "Target opponent may investigate.",
            vec![Color::Red],
            None,
        ),
        "Investigate Player Test" => (
            "Sorcery",
            "{R}",
            "Target player investigates.",
            vec![Color::Red],
            None,
        ),
        "Powerstone Test" => (
            "Sorcery",
            "{R}",
            "Create a Powerstone token.",
            vec![Color::Red],
            None,
        ),
        "Flying Treasure Test" => (
            "Sorcery",
            "{R}",
            "Create a Treasure token with flying.",
            vec![Color::Red],
            None,
        ),
        // Sizzle and Overrun for one mana.
        "Quick Sizzle" => (
            "Sorcery",
            "{R}",
            "This spell deals 3 damage to each opponent.",
            vec![Color::Red],
            None,
        ),
        "Quick Overrun" => (
            "Sorcery",
            "{R}",
            "Creatures you control get +3/+3 and gain trample until end of turn.",
            vec![Color::Red],
            None,
        ),
        // "Choose one or both", which the engine doesn't run yet.
        "Either Command" => (
            "Instant",
            "{R}",
            "Choose one or both —\n• This spell deals 3 damage to each opponent.\n• Creatures you control get +1/+1 until end of turn.",
            vec![Color::Red],
            None,
        ),
        // A card back from the graveyard at instant speed.
        "Grave Churn" => (
            "Instant",
            "{0}",
            "Put target creature card from a graveyard onto the battlefield under your control.",
            vec![Color::Black],
            None,
        ),
        // Undying on a card that chooses as it enters.
        "Undying Shifter" => (
            "Creature — Shapeshifter",
            "{B}",
            "As this creature enters, choose a creature type.\nUndying",
            vec![Color::Black],
            Some(pt(1, 1)),
        ),
        // An additional cost beside an alternative cost: one paying life,
        // which adds to it, and one sacrificing, which can't.
        "Bloodfire Volley" => (
            "Instant",
            "{2}{R}",
            "As an additional cost to cast this spell, sacrifice a creature.\nYou may pay 3 life rather than pay this spell's mana cost.\nThis spell deals 3 damage to any target.",
            vec![Color::Red],
            None,
        ),
        "Mountain Volley" => (
            "Instant",
            "{2}{R}",
            "As an additional cost to cast this spell, sacrifice a creature.\nYou may sacrifice a Mountain rather than pay this spell's mana cost.\nThis spell deals 3 damage to any target.",
            vec![Color::Red],
            None,
        ),
        // An additional cost paying life beside an alternative that does.
        "Bloodprice Bolt" => (
            "Instant",
            "{2}{R}",
            "As an additional cost to cast this spell, pay 2 life.\nYou may pay 3 life rather than pay this spell's mana cost.\nThis spell deals 3 damage to any target.",
            vec![Color::Red],
            None,
        ),
        // Madness on a card whose additional cost may not be payable.
        "Rootwalla Glutton" => (
            "Creature — Lizard",
            "{2}{G}",
            "As an additional cost to cast this spell, sacrifice a creature.\nMadness {0}",
            vec![Color::Green],
            Some(pt(4, 4)),
        ),
        // An additional cost on a card that may be cast face down.
        "Hulking Shifter" => (
            "Creature — Shapeshifter",
            "{3}{R}",
            "As an additional cost to cast this spell, sacrifice a creature.\nMorph {2}{R}",
            vec![Color::Red],
            Some(pt(5, 5)),
        ),
        // Undying on a noncreature, which the engine doesn't return yet.
        "Undying Idol" => ("Artifact", "{1}", "Undying", Vec::new(), None),
        // Phyrexian Obliterator's trigger narrowed to some sources, which
        // the bare "a source" doesn't say.
        // Crag Saurian, too tough for my Obliterator to kill: it is still
        // on the battlefield when it changes control.
        "Stone Saurian" => (
            "Creature — Dinosaur",
            "{W}",
            "Whenever a source deals damage to this creature, that source's controller gains control of this creature.",
            vec![Color::White],
            Some(pt(1, 10)),
        ),
        // A Stone Saurian that pings, a permanent source of damage that
        // isn't combat's.
        "Pinging Saurian" => (
            "Creature — Dinosaur",
            "{W}",
            "Whenever a source deals damage to this creature, that source's controller gains control of this creature.\n{T}: This creature deals 1 damage to any target.",
            vec![Color::White],
            Some(pt(1, 10)),
        ),
        // A Shock at no cost, for a Swamp deck.
        "Saurian Spark" => (
            "Instant",
            "{0}",
            "This spell deals 1 damage to target creature.",
            vec![Color::Black],
            None,
        ),
        // Sanctum Weaver's mana in any combination of colors, which the
        // engine doesn't add: its ability dormant, not the card refused.
        "Combining Weaver" => (
            "Enchantment Creature — Dryad",
            "{1}{G}",
            "{T}: Add X mana in any combination of colors, where X is the number of enchantments you control.",
            vec![Color::Green],
            Some(pt(1, 1)),
        ),
        "Spiteful Obliterator" => (
            "Creature — Phyrexian Horror",
            "{B}",
            "Whenever a source an opponent controls deals damage to this creature, that source's controller sacrifices that many permanents of their choice.",
            vec![Color::Black],
            Some(pt(5, 5)),
        ),
        // Senu's exile trigger on another event, and with another effect:
        // read of a card in exile, neither is run.
        "Senu, Drawing Protector" => (
            "Legendary Creature — Bird Scout",
            "{1}{W}",
            "When a legendary creature you control attacks and isn't blocked, if this card is exiled, draw a card.",
            vec![Color::White],
            Some(pt(2, 1)),
        ),
        "Senu, Watchful Protector" => (
            "Legendary Creature — Bird Scout",
            "{1}{W}",
            "Whenever a legendary creature you control attacks, if this card is exiled, put it onto the battlefield attacking.",
            vec![Color::White],
            Some(pt(2, 1)),
        ),
        // A target and an "up to one" target beside it.
        "Twin Shrink Test" => (
            "Instant",
            "{W}",
            "Target creature gets -1/-1 until end of turn. Up to one target creature gets +1/+1 until end of turn.",
            vec![Color::White],
            None,
        ),
        // A colour chosen that nothing reads.
        "Idle Choice Test" => (
            "Instant",
            "{W}",
            "Choose a color. Target creature you control gets +1/+1 until end of turn.",
            vec![Color::White],
            None,
        ),
        // A colour chosen that its protection and something else read.
        "Twice Read Choice Test" => (
            "Instant",
            "{W}",
            "Choose a color. Target creature you control gains protection from the chosen color until end of turn. Creatures you control of the chosen color get +1/+1 until end of turn.",
            vec![Color::White],
            None,
        ),
        // Protection from a colour of my choice beside a bonus.
        "Bolstered Ward Test" => (
            "Instant",
            "{W}",
            "Target creature you control gets +1/+1 and gains protection from the color of your choice until end of turn.",
            vec![Color::White],
            None,
        ),
        // Life to lose at no cost, so a test reaches fateful hour.
        "Toll Test" => ("Sorcery", "{0}", "You lose 14 life.", Vec::new(), None),
        "Small Toll Test" => ("Sorcery", "{0}", "You lose 1 life.", Vec::new(), None),
        // An instead for my life after an instruction that changes it.
        "Toll Then Mend Test" => (
            "Sorcery",
            "{0}",
            "You lose 2 life. If you have 5 or less life, you gain 10 life instead.",
            Vec::new(),
            None,
        ),
        // Cruelclaw's Heist's permission without its gift or its filter,
        // so a land may be the card exiled.
        "Land Heist Test" => (
            "Sorcery",
            "{B}",
            "Target opponent reveals their hand. You choose a card from it. Exile that card. You may cast that card for as long as it remains exiled.",
            vec![Color::Black],
            None,
        ),
        // A gift whose promised part targets, which the casting would
        // have to choose only if it was promised (CR 702.174m).
        "Gifted Target Test" => (
            "Sorcery",
            "{B}",
            "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, they draw a card before its other effects.)\nIf the gift was promised, destroy target creature.",
            vec![Color::Black],
            None,
        ),
        // A gift on a permanent, a trigger as it enters (CR 702.174b).
        "Gifted Bear Test" => (
            "Creature — Bear",
            "{B}",
            "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, they draw a card before its other effects.)\nWhen this creature enters, you gain 2 life.",
            vec![Color::Black],
            Some(pt(2, 2)),
        ),
        // Titania's Command for one mana, so a test casts it on its
        // first turn.
        "Titania's Quick Command" => (
            "Sorcery",
            "{G}",
            "Choose two —\n• Exile target player's graveyard. You gain 1 life for each card exiled this way.\n• Search your library for up to two land cards, put them onto the battlefield tapped, then shuffle.\n• Create two 2/2 green Bear creature tokens.\n• Put two +1/+1 counters on each creature you control.",
            vec![Color::Green],
            None,
        ),
        // Wayward Guide-Beast's trigger for an artifact, which a test
        // controls none of, at one mana.
        "Artifact Guide-Beast Test" => (
            "Creature — Beast",
            "{R}",
            "Haste\nWhenever this creature deals combat damage to a player, return an artifact you control to its owner's hand.",
            vec![Color::Red],
            Some(pt(2, 2)),
        ),
        // "A land" with no one said to control it.
        "Anyone's Guide-Beast Test" => (
            "Creature — Beast",
            "{R}",
            "Haste\nWhenever this creature deals combat damage to a player, return a land to its owner's hand.",
            vec![Color::Red],
            Some(pt(2, 2)),
        ),
        // Oath of Nissa's last ability, for a creature spell, which the
        // engine casts as it doesn't yet a planeswalker.
        "Oath of Bears" => (
            "Legendary Enchantment",
            "{G}",
            "You may spend mana as though it were mana of any color to cast creature spells.",
            vec![Color::Green],
            None,
        ),
        // A green creature whose ability costs blue mana, as no printed
        // card's does.
        "Green Shade" => (
            "Creature — Shade",
            "{G}",
            "{U}: This creature gets +1/+1 until end of turn.",
            vec![Color::Green],
            Some(pt(1, 1)),
        ),
        // A creature with {X} in its cost and nothing else, as no printed
        // card is.
        "X Test Bear" => ("Creature — Bear", "{X}{W}", "", vec![Color::White], Some(pt(2, 2))),
        // "Whenever you tap … for mana" with a filter that isn't the land
        // itself, and an effect that isn't mana, as no printed card is.
        "Land Tithe" => (
            "Artifact",
            "{0}",
            "Whenever you tap a land for mana, you gain 1 life.",
            vec![],
            None,
        ),
        _ => return None,
    };
    Some(CardText {
        name: name.into(),
        type_line: type_line.into(),
        mana_cost: mana_cost.into(),
        oracle: Oracle::OneFace(oracle.into()),
        mana_value: u32::from(mana_cost != "{0}"),
        colors: colors.clone(),
        pt: power,
        defense: None,
        loyalty: None,
        identity: colors,
    })
}

/// Split cards, from Scryfall's own record of the card (its faces' text,
/// names, mana costs and type lines; its colours and mana value whole)
/// through `deck::text`, as the replay reads the bulk file.
fn split(name: &str) -> Option<CardText> {
    let json = match name {
        "Dead // Gone" => {
            r#"{"name":"Dead // Gone","layout":"split","colors":["R"],
            "type_line":"Instant // Instant","mana_cost":"{R} // {2}{R}","cmc":4.0,"faces":[
              {"name":"Dead","type_line":"Instant","mana_cost":"{R}",
               "oracle":"Dead deals 2 damage to target creature."},
              {"name":"Gone","type_line":"Instant","mana_cost":"{2}{R}",
               "oracle":"Return target creature you don't control to its owner's hand."}]}"#
        }
        "Fire // Ice" => {
            r#"{"name":"Fire // Ice","layout":"split","colors":["R","U"],
            "type_line":"Instant // Instant","mana_cost":"{1}{R} // {1}{U}","cmc":4.0,"faces":[
              {"name":"Fire","type_line":"Instant","mana_cost":"{1}{R}",
               "oracle":"Fire deals 2 damage divided as you choose among one or two targets."},
              {"name":"Ice","type_line":"Instant","mana_cost":"{1}{U}",
               "oracle":"Tap target permanent.\nDraw a card."}]}"#
        }
        _ => return None,
    };
    let card: chip_scryfall::index::Card = facet_json::from_str(json).expect("an index card");
    Some(deck::text(&card))
}

/// Cards with two faces, whose faces' own text the committed index,
/// built before faces kept it, joins; as Scryfall has them.
fn two_faced(name: &str) -> Option<CardText> {
    if let Some(card) = split(name) {
        return Some(card);
    }
    let face = |name: &str, type_line: &str, cost: &str, text: &str, mv, color, pt| CardText {
        name: name.into(),
        type_line: type_line.into(),
        mana_cost: cost.into(),
        oracle: Oracle::OneFace(text.into()),
        mana_value: mv,
        colors: Vec::from_iter(color),
        pt,
        defense: None,
        loyalty: None,
        identity: Vec::from_iter(color),
    };
    let (layout, front, back) = match name {
        "Pelakka Predation // Pelakka Caverns" => (
            TwoFaced::Modal,
            face(
                "Pelakka Predation",
                "Sorcery",
                "{2}{B}",
                "Target opponent reveals their hand. You choose a card from it with mana value 3 or greater. That player discards that card.",
                3,
                Some(Color::Black),
                None,
            ),
            face(
                "Pelakka Caverns",
                "Land",
                "",
                "This land enters tapped.\n{T}: Add {B}.",
                0,
                None,
                None,
            ),
        ),
        "Bonecrusher Giant // Stomp" => (
            TwoFaced::Adventure,
            face(
                "Bonecrusher Giant",
                "Creature — Giant",
                "{2}{R}",
                "Whenever this creature becomes the target of a spell, this creature deals 2 damage to that spell's controller.",
                3,
                Some(Color::Red),
                Some(pt(4, 3)),
            ),
            face(
                "Stomp",
                "Instant — Adventure",
                "{1}{R}",
                "Damage can't be prevented this turn. Stomp deals 2 damage to any target.",
                2,
                Some(Color::Red),
                None,
            ),
        ),
        "Scalding Viper // Steam Clean" => (
            TwoFaced::Adventure,
            face(
                "Scalding Viper",
                "Creature — Elemental Snake",
                "{1}{R}",
                "Whenever an opponent casts a spell with mana value 3 or less, this creature deals 1 damage to that player.",
                2,
                Some(Color::Red),
                Some(pt(2, 1)),
            ),
            face(
                "Steam Clean",
                "Sorcery — Adventure",
                "{1}{U}",
                "Return target nonland permanent to its owner's hand.",
                2,
                Some(Color::Blue),
                None,
            ),
        ),
        "Delver of Secrets // Insectile Aberration" => (
            TwoFaced::Transforming,
            face(
                "Delver of Secrets",
                "Creature — Human Wizard",
                "{U}",
                "At the beginning of your upkeep, look at the top card of your library. You may reveal that card. If an instant or sorcery card is revealed this way, transform this creature.",
                1,
                Some(Color::Blue),
                Some(pt(1, 1)),
            ),
            // Its back face's mana value is its front's (CR 712.8e).
            face(
                "Insectile Aberration",
                "Creature — Human Insect",
                "",
                "Flying",
                1,
                Some(Color::Blue),
                Some(pt(3, 2)),
            ),
        ),
        // A creature that transforms into a planeswalker, as Kytheon,
        // Hero of Akros does, with no text of its own to run.
        "Test Squire // Test Knight-Walker" => (
            TwoFaced::Transforming,
            face(
                "Test Squire",
                "Legendary Creature — Human Soldier",
                "{W}",
                "",
                1,
                Some(Color::White),
                Some(pt(1, 1)),
            ),
            CardText {
                loyalty: Some(3),
                ..face(
                    "Test Knight-Walker",
                    "Legendary Planeswalker — Test",
                    "",
                    "+1: Draw a card.",
                    1,
                    Some(Color::White),
                    None,
                )
            },
        ),
        "Concealing Curtains // Revealing Eye" => (
            TwoFaced::Transforming,
            face(
                "Concealing Curtains",
                "Creature — Wall",
                "{B}",
                "Defender\n{2}{B}: Transform this creature. Activate only as a sorcery.",
                1,
                Some(Color::Black),
                Some(pt(0, 4)),
            ),
            face(
                "Revealing Eye",
                "Creature — Eye Horror",
                "",
                "Menace\nWhen this creature transforms into Revealing Eye, target opponent \
                 reveals their hand. You may choose a nonland card from it. If you do, that \
                 player discards that card, then draws a card.",
                1,
                Some(Color::Black),
                Some(pt(3, 4)),
            ),
        ),
        "Katilda, Dawnhart Martyr // Katilda's Rising Dawn" => (
            TwoFaced::Transforming,
            face(
                "Katilda, Dawnhart Martyr",
                "Legendary Creature — Spirit Warlock",
                "{1}{W}{W}",
                "Flying, lifelink, protection from Vampires\nKatilda's power and toughness \
                 are each equal to the number of permanents you control that are Spirits \
                 and/or enchantments.\nDisturb {3}{W}{W} (You may cast this card from your \
                 graveyard transformed for its disturb cost.)",
                3,
                Some(Color::White),
                Some(pt(0, 0)),
            ),
            face(
                "Katilda's Rising Dawn",
                "Legendary Enchantment — Aura",
                "",
                "Enchant creature\nEnchanted creature has flying, lifelink, and protection \
                 from Vampires, and it gets +X/+X, where X is the number of permanents you \
                 control that are Spirits and/or enchantments.\nIf Katilda's Rising Dawn \
                 would be put into a graveyard from anywhere, exile it instead.",
                3,
                Some(Color::White),
                None,
            ),
        ),
        "Invasion of Ixalan // Belligerent Regisaur" => (
            TwoFaced::Transforming,
            CardText {
                defense: Some(4),
                loyalty: None,
                ..face(
                    "Invasion of Ixalan",
                    "Battle — Siege",
                    "{1}{G}",
                    "When this Siege enters, look at the top five cards of your library. You may reveal a permanent card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.",
                    2,
                    Some(Color::Green),
                    None,
                )
            },
            face(
                "Belligerent Regisaur",
                "Creature — Dinosaur",
                "",
                "Trample\nWhenever you cast a spell, this creature gains indestructible until end of turn.",
                2,
                Some(Color::Green),
                Some(pt(4, 3)),
            ),
        ),
        "Goblin Glasswright // Craft with Pride" => (
            TwoFaced::Prepare,
            face(
                "Goblin Glasswright",
                "Creature — Goblin Sorcerer",
                "{1}{R}",
                "This creature enters prepared. (While it's prepared, you may cast a copy of its spell. Doing so unprepares it.)",
                2,
                Some(Color::Red),
                Some(pt(2, 2)),
            ),
            face(
                "Craft with Pride",
                "Sorcery",
                "{R}",
                "Create a Treasure token. (It's an artifact with \"{T}, Sacrifice this token: Add one mana of any color.\")",
                1,
                Some(Color::Red),
                None,
            ),
        ),
        "Scheming Silvertongue // Sign in Blood" => (
            TwoFaced::Prepare,
            face(
                "Scheming Silvertongue",
                "Creature — Vampire Warlock",
                "{1}{B}",
                "Flying, lifelink\nAt the beginning of your second main phase, if you gained 2 or more life this turn, this creature becomes prepared. (While it's prepared, you may cast a copy of its spell. Doing so unprepares it.)",
                2,
                Some(Color::Black),
                Some(pt(1, 3)),
            ),
            face(
                "Sign in Blood",
                "Sorcery",
                "{B}{B}",
                "Target player draws two cards and loses 2 life.",
                2,
                Some(Color::Black),
                None,
            ),
        ),
        // Invented: "enters prepared" on a card whose second face is an
        // Adventure, no prepare spell (CR 722.3a).
        "Prepared Adventurer // Small Errand" => (
            TwoFaced::Adventure,
            face(
                "Prepared Adventurer",
                "Creature — Human",
                "{G}",
                "This creature enters prepared.",
                1,
                Some(Color::Green),
                Some(pt(1, 1)),
            ),
            face(
                "Small Errand",
                "Sorcery — Adventure",
                "{G}",
                "Draw a card.",
                1,
                Some(Color::Green),
                None,
            ),
        ),
        // Invented: a prepare spell that is a creature spell, whose copy
        // would resolve into a permanent.
        "Bear Preparer // Prepared Bear" => (
            TwoFaced::Prepare,
            face(
                "Bear Preparer",
                "Creature — Bear",
                "{G}",
                "This creature enters prepared.",
                1,
                Some(Color::Green),
                Some(pt(1, 1)),
            ),
            face(
                "Prepared Bear",
                "Creature — Bear",
                "{G}",
                "",
                1,
                Some(Color::Green),
                Some(pt(2, 2)),
            ),
        ),
        _ => return None,
    };
    CardText::two_faced(name.into(), layout, front, back)
}

/// A 60-card library of these cards, in these numbers.
fn deck(cards: &[(&str, usize)]) -> DeckCards {
    DeckCards {
        hidden: 0,
        companion: None,
        commander: Vec::new(),
        library: cards
            .iter()
            .flat_map(|(n, k)| (0..*k).map(|_| card(n)))
            .collect(),
    }
}

/// A constructed game, from the first seed that deals me at least as many
/// of each card as `wants` says.
fn deal(me: &[(&str, usize)], them: &[(&str, usize)], wants: &[(&str, usize)]) -> Game {
    deal_both(me, them, wants, &[])
}

/// As `deal`, and them at least as many as `they_want` says.
fn deal_both(
    me: &[(&str, usize)],
    them: &[(&str, usize)],
    wants: &[(&str, usize)],
    they_want: &[(&str, usize)],
) -> Game {
    for seed in 0..500 {
        let game = Game::start(Setup {
            format: Format::Constructed,
            decks: vec![deck(me), deck(them)],
            mulligans: false,
            seed,
        })
        .unwrap();
        let has = |p: PlayerId, wants: &[(&str, usize)]| {
            wants
                .iter()
                .all(|(w, k)| named(&game, game.player(p).hand(), w) >= *k)
        };
        if has(ME, wants) && has(THEM, they_want) {
            let mut game = game;
            pass_until(&mut game, ME, Step::PrecombatMain);
            return game;
        }
    }
    panic!("no seed deals {wants:?}")
}

fn in_hand(game: &Game, p: PlayerId, name: &str) -> Option<CardId> {
    game.player(p)
        .hand()
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == name))
}

fn named(game: &Game, cards: &imbl::Vector<CardId>, name: &str) -> usize {
    cards
        .iter()
        .filter(|c| game.card(**c).is_some_and(|t| t.name == name))
        .count()
}

fn step(game: &mut Game, a: Answer) -> Decision {
    game.step(a).unwrap_or_else(|e| panic!("{e}"))
}

/// Pass until `who` has priority in their own `step`, discarding the
/// first cards in hand to hand size.
fn pass_until(game: &mut Game, who: PlayerId, s: Step) {
    for _ in 0..1000 {
        match game.decision() {
            Decision::Priority { player, .. }
                if player == who && game.active() == who && game.step_now() == s =>
            {
                return;
            }
            Decision::Discard { count, hand, .. } => {
                step(game, Answer::Discard(hand[..count].to_vec()));
            }
            Decision::Attackers { .. } => {
                step(game, Answer::Attack(vec![]));
            }
            Decision::Blockers { .. } => {
                step(game, Answer::Block(vec![]));
            }
            // Nothing begins the game on the battlefield unless a test
            // says so (CR 103.6).
            Decision::OpeningHand { .. } => {
                step(game, Answer::Begin(vec![]));
            }
            _ => {
                step(game, Answer::Act(Action::Pass));
            }
        }
    }
    panic!("never reached {s:?}")
}

/// Pass to my next turn's precombat main phase.
fn my_next_main(game: &mut Game) {
    pass_until(game, THEM, Step::Upkeep);
    pass_until(game, ME, Step::PrecombatMain);
}

/// Play a land of this name from my hand.
fn play(game: &mut Game, name: &str) {
    play_as(game, ME, name)
}

fn play_as(game: &mut Game, p: PlayerId, name: &str) {
    let c = in_hand(game, p, name).expect("in hand");
    step(game, Answer::Act(Action::PlayLand(c)));
}

/// Cast this card from my hand, choose these targets if it has any, and
/// pay with the first payment that taps what pays it.
fn cast(game: &mut Game, name: &str, targets: Option<Vec<Target>>) {
    cast_as(game, ME, name, targets)
}

fn cast_as(game: &mut Game, p: PlayerId, name: &str, targets: Option<Vec<Target>>) {
    let c = in_hand(game, p, name).expect("in hand");
    cast_card(game, c, targets)
}

/// Cast this card, wherever it is, as `cast_as` does.
fn cast_card(game: &mut Game, c: CardId, targets: Option<Vec<Target>>) {
    let mut d = step(game, Answer::Act(Action::Cast(c)));
    if let Some(t) = targets {
        assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
        d = step(game, Answer::Targets(t));
    }
    loop {
        let Decision::Pay { actions, .. } = d else {
            return;
        };
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
}

/// Both players pass once: the top of the stack resolves (CR 608.1).
fn resolve(game: &mut Game) -> Decision {
    step(game, Answer::Act(Action::Pass));
    step(game, Answer::Act(Action::Pass))
}

fn creature(game: &Game, name: &str) -> Option<chancellor_of_the_spires::model::ObjectId> {
    game.permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == name))
        .map(|(id, _)| *id)
}

/// Brain Maggot cast on my second turn, its enters trigger targeting them,
/// their hand of Grizzly Bears and Forests revealed.
fn brain_maggot_on_their_hand() -> Game {
    let mut game = deal_both(
        &[("Swamp", 30), ("Brain Maggot", 30)],
        &[
            ("Mountain", 20),
            ("Lightning Bolt", 20),
            ("Grizzly Bears", 20),
        ],
        &[("Swamp", 2), ("Brain Maggot", 1)],
        &[("Mountain", 1), ("Lightning Bolt", 1), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Brain Maggot", None);
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    game
}

/// CR 610.3, 701.20a: Brain Maggot's "target opponent reveals their hand
/// and you choose a nonland card from it. Exile that card until this
/// creature leaves the battlefield." Their Grizzly Bears is exiled, and
/// once their Lightning Bolt kills the Maggot it returns to their hand.
#[test]
fn brain_maggot_exiles_a_card_until_it_leaves_and_it_returns_to_hand() {
    let mut game = brain_maggot_on_their_hand();
    let Decision::ChooseFromHand {
        legal,
        may: false,
        then: HandChoice::ExileUntilLeaves,
        ..
    } = resolve(&mut game)
    else {
        panic!("{:?}", game.decision())
    };
    let bears = *legal
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Grizzly Bears")
        .expect("dealt");
    step(&mut game, Answer::Pick(Some(bears)));
    assert!(game.exile().contains(&bears));
    assert!(!game.player(THEM).hand().contains(&bears));
    let maggot = creature(&game, "Brain Maggot").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(maggot)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Brain Maggot").is_none());
    assert!(!game.exile().contains(&bears));
    assert!(game.player(THEM).hand().contains(&bears));
}

/// CR 610.3b: the Maggot Bolted in response to its trigger has left
/// before the card would be exiled, so the card chosen doesn't move.
#[test]
fn brain_maggot_gone_before_its_trigger_resolves_exiles_nothing() {
    let mut game = brain_maggot_on_their_hand();
    let maggot = creature(&game, "Brain Maggot").expect("entered");
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(maggot)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Brain Maggot").is_none());
    let Decision::ChooseFromHand { legal, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let bears = *legal
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Grizzly Bears")
        .expect("dealt");
    step(&mut game, Answer::Pick(Some(bears)));
    assert!(!game.exile().contains(&bears));
    assert!(game.player(THEM).hand().contains(&bears));
}

/// Vendilion Clique on the battlefield, its enters trigger targeting
/// their hand of Forests and Grizzly Bears, resolved to its choice.
fn clique_looking_at_their_hand() -> Game {
    let mut game = deal_both(
        &[("Island", 30), ("Vendilion Clique", 30)],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Island", 3), ("Vendilion Clique", 1)],
        &[("Forest", 1), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Vendilion Clique", None);
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    game
}

/// CR 701.20e, 608.2d, 608.2c, 400.3: Vendilion Clique's "look at target
/// player's hand. You may choose a nonland card from it. If you do, that
/// player reveals the chosen card, puts it on the bottom of their library,
/// then draws a card." I choose their Grizzly Bears: it goes to the
/// bottom of their library and they draw. A land isn't a choice.
#[test]
fn vendilion_clique_bottoms_the_card_chosen_and_its_owner_draws() {
    let mut game = clique_looking_at_their_hand();
    let Decision::ChooseFromHand {
        player,
        whose,
        hand,
        legal,
        unsure,
        may: true,
        then: HandChoice::Chosen(_),
    } = resolve(&mut game)
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, whose, unsure), (ME, THEM, 0));
    assert!(legal
        .iter()
        .all(|c| game.card(*c).unwrap().name == "Grizzly Bears"));
    let forest = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Forest")
        .expect("dealt");
    assert!(game.step(Answer::Pick(Some(forest))).is_err());
    let bears = legal[0];
    let size = game.player(THEM).hand().len();
    let library = game.player(THEM).library().len();
    step(&mut game, Answer::Pick(Some(bears)));
    assert_eq!(game.player(THEM).library().back(), Some(&bears));
    assert!(!game.player(THEM).hand().contains(&bears));
    // The card bottomed, one drawn from the top: the same size.
    assert_eq!(game.player(THEM).hand().len(), size);
    assert_eq!(game.player(THEM).library().len(), library);
    assert!(game.stack().is_empty());
}

/// CR 608.2d: the choice is a "may", so I may choose nothing though a
/// nonland card is there, and then "if you do" isn't followed: nothing
/// moves and no one draws.
#[test]
fn vendilion_clique_choosing_nothing_draws_nothing() {
    let mut game = clique_looking_at_their_hand();
    let Decision::ChooseFromHand { legal, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert!(!legal.is_empty());
    let hand = game.player(THEM).hand().clone();
    let library = game.player(THEM).library().len();
    step(&mut game, Answer::Pick(None));
    assert_eq!(game.player(THEM).hand(), &hand);
    assert_eq!(game.player(THEM).library().len(), library);
    assert!(game.stack().is_empty());
}

/// Salt Vampire's "When this creature enters, look at target opponent's
/// hand. You may choose a nonland card from it. If you do, that player
/// exiles that card, then draws a card.": the exile acts on a card still
/// in a hand, which is no permanent, so it is refused by name rather than
/// read as a permanent that isn't there, leaving only the draw.
#[test]
fn a_card_chosen_from_a_hand_acted_on_as_a_permanent_is_refused() {
    let (refused, _) = Game::reads(&card("Salt Vampire"));
    let refused = refused.expect("refused");
    assert_eq!(refused.node, "a card in a hand acted on as a permanent");
}

/// CR 608.2d: Thoughtseize's "You choose a nonland card from it" is no
/// "may": with a nonland card there, choosing none is refused.
#[test]
fn thoughtseize_may_not_choose_nothing_when_a_card_matches() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
        &[("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Thoughtseize", Some(vec![Target::Player(THEM)]));
    let Decision::ChooseFromHand {
        legal, may: false, ..
    } = resolve(&mut game)
    else {
        panic!("{:?}", game.decision())
    };
    assert!(!legal.is_empty());
    assert!(game.step(Answer::Pick(None)).is_err());
}

/// CR 601.2c, 701.20a, 701.9a, 119.3, 608.2n: Thoughtseize targets a
/// player as it is cast; resolving, their hand is revealed, I choose a
/// nonland card of it, they discard it, and I lose 2 life. A land is
/// never a legal choice. The spell then goes to my graveyard.
#[test]
fn thoughtseize_discards_the_nonland_card_chosen_from_the_revealed_hand() {
    let mut game = deal(
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[("Forest", 50), ("Grizzly Bears", 10)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Thoughtseize", Some(vec![Target::Player(THEM)]));
    let Decision::ChooseFromHand {
        player,
        whose,
        legal,
        hand,
        unsure,
        may: false,
        then: HandChoice::Discard,
    } = resolve(&mut game)
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, whose, unsure), (ME, THEM, 0));
    assert_eq!(hand.len(), 7);
    assert!(legal
        .iter()
        .all(|c| game.card(*c).unwrap().name == "Grizzly Bears"));
    // A land is not a nonland card.
    let forest = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Forest")
        .expect("a Forest in a hand of 50 Forests");
    assert!(game.step(Answer::Pick(Some(forest))).is_err());
    match legal.first() {
        Some(bears) => {
            step(&mut game, Answer::Pick(Some(*bears)));
            assert_eq!(
                named(&game, game.player(THEM).graveyard(), "Grizzly Bears"),
                1
            );
            assert_eq!(game.player(THEM).hand().len(), 6);
        }
        // No nonland card: nothing is chosen (CR 701.20a).
        None => {
            step(&mut game, Answer::Pick(None));
        }
    }
    assert_eq!(game.player(ME).life(), 18);
    assert_eq!(named(&game, game.player(ME).graveyard(), "Thoughtseize"), 1);
    assert!(game.stack().is_empty());
}

/// CR 120.3a, 120.3e, 704.5g, 115.4: Lightning Bolt deals 3 damage to any
/// target, a player losing that much life, a creature having it marked and
/// dying of it as state-based actions are checked.
#[test]
fn lightning_bolt_hits_a_player_or_kills_a_creature() {
    let mut game = deal(
        &[
            ("Forest", 15),
            ("Mountain", 15),
            ("Birds of Paradise", 10),
            ("Lightning Bolt", 20),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 1),
            ("Mountain", 1),
            ("Birds of Paradise", 1),
            ("Lightning Bolt", 1),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Birds of Paradise", None);
    resolve(&mut game);
    let birds = creature(&game, "Birds of Paradise").expect("Birds entered");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    // The legal targets are both players and the creature (CR 115.4).
    let c = in_hand(&game, ME, "Lightning Bolt").unwrap();
    let Decision::Targets { slots, .. } = game.clone().step(Answer::Act(Action::Cast(c))).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        slots,
        vec![vec![
            Target::Player(ME),
            Target::Player(THEM),
            Target::Object(birds)
        ]]
    );
    let mut at_them = game.clone();
    cast(
        &mut at_them,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut at_them);
    assert_eq!(at_them.player(THEM).life(), 17);
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(birds)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Birds of Paradise").is_none());
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Birds of Paradise"),
        1
    );
}

/// CR 608.2b: a spell whose only target is illegal as it resolves doesn't
/// resolve, and does nothing. Two Bolts at one Birds: the second cast
/// resolves first and kills it, and the first finds its target gone (a
/// permanent that leaves is a new object, CR 400.7) and leaves my life
/// as it was.
#[test]
fn a_spell_whose_target_is_gone_does_nothing() {
    let mut game = deal(
        &[
            ("Forest", 10),
            ("Mountain", 20),
            ("Birds of Paradise", 5),
            ("Lightning Bolt", 25),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 1),
            ("Birds of Paradise", 1),
            ("Mountain", 2),
            ("Lightning Bolt", 2),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Birds of Paradise", None);
    resolve(&mut game);
    let birds = creature(&game, "Birds of Paradise").unwrap();
    // Two turns of land drops for two Mountains.
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    let life = game.player(THEM).life();
    for _ in 0..2 {
        cast(
            &mut game,
            "Lightning Bolt",
            Some(vec![Target::Object(birds)]),
        );
    }
    assert_eq!(game.stack().len(), 2);
    resolve(&mut game);
    assert!(creature(&game, "Birds of Paradise").is_none());
    resolve(&mut game);
    assert!(game.stack().is_empty());
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Lightning Bolt"),
        2
    );
    assert_eq!(game.player(THEM).life(), life);
}

/// CR 701.22a, 121.2: Preordain looks at the top two, puts one on the
/// bottom, and draws the other.
#[test]
fn preordain_scries_two_then_draws() {
    let mut game = deal(
        &[("Island", 30), ("Preordain", 30)],
        &[("Forest", 60)],
        &[("Island", 1), ("Preordain", 1)],
    );
    play(&mut game, "Island");
    cast(&mut game, "Preordain", None);
    let Decision::Scry { player, cards } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, cards.len()), (ME, 2));
    let library = game.player(ME).library().clone();
    assert_eq!(cards, library.iter().take(2).copied().collect::<Vec<_>>());
    // Every card looked at goes somewhere, once.
    assert!(game
        .step(Answer::Scry {
            top: vec![cards[0]],
            bottom: vec![],
        })
        .is_err());
    let hand = game.player(ME).hand().len();
    step(
        &mut game,
        Answer::Scry {
            top: vec![cards[1]],
            bottom: vec![cards[0]],
        },
    );
    assert!(game.player(ME).hand().contains(&cards[1]));
    assert_eq!(game.player(ME).hand().len(), hand + 1);
    assert_eq!(game.player(ME).library().back(), Some(&cards[0]));
}

/// CR 603.2, 603.3, 603.6a, 122.1: Champion of the Parish triggers when
/// another Human I control enters, not when it enters itself; the
/// ability goes on the stack the next time a player would receive
/// priority, and resolving puts a +1/+1 counter on it.
#[test]
fn champion_of_the_parish_grows_when_another_human_enters() {
    let mut game = deal(
        &[
            ("Plains", 30),
            ("Champion of the Parish", 15),
            ("Elite Vanguard", 15),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 2),
            ("Champion of the Parish", 1),
            ("Elite Vanguard", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Champion of the Parish", None);
    resolve(&mut game);
    let champion = creature(&game, "Champion of the Parish").unwrap();
    assert!(game.stack().is_empty(), "it doesn't see itself enter");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Elite Vanguard", None);
    resolve(&mut game);
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger { object, controller: ME, .. }) if *object == Some(champion)
    ));
    resolve(&mut game);
    assert_eq!(game.characteristics()[&champion].pt, Some(pt(2, 2)));
}

/// CR 603.2, 603.6a: Ayara's "Whenever this or another black creature you
/// control enters" is one ability that triggers as it enters itself and as
/// a black Child of Night enters, and not as a green Grizzly Bears does.
#[test]
fn ayara_triggers_as_it_or_another_black_creature_enters() {
    let mut game = deal(
        &[
            ("Swamp", 20),
            ("Forest", 15),
            ("Ayara, First of Locthwain", 10),
            ("Grizzly Bears", 5),
            ("Child of Night", 10),
        ],
        &[("Island", 60)],
        &[
            ("Swamp", 3),
            ("Forest", 1),
            ("Ayara, First of Locthwain", 1),
            ("Grizzly Bears", 1),
            ("Child of Night", 1),
        ],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Ayara, First of Locthwain", None);
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "it sees itself enter");
    resolve(&mut game);
    assert_eq!((game.player(ME).life(), game.player(THEM).life()), (21, 19));
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    assert!(game.stack().is_empty(), "a green creature: no trigger");
    cast(&mut game, "Child of Night", None);
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "another black creature");
    resolve(&mut game);
    assert_eq!((game.player(ME).life(), game.player(THEM).life()), (22, 18));
}

/// CR 603.2: Ayara's "black creature you control" doesn't see a black
/// creature an opponent controls enter.
#[test]
fn ayara_doesnt_trigger_on_an_opponents_black_creature() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Ayara, First of Locthwain", 30)],
        &[("Swamp", 30), ("Child of Night", 30)],
        &[("Swamp", 3), ("Ayara, First of Locthwain", 1)],
        &[("Swamp", 2), ("Child of Night", 1)],
    );
    for _ in 0..2 {
        play(&mut game, "Swamp");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Swamp");
        pass_until(&mut game, ME, Step::PrecombatMain);
    }
    play(&mut game, "Swamp");
    cast(&mut game, "Ayara, First of Locthwain", None);
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(&mut game, THEM, "Child of Night", None);
    resolve(&mut game);
    assert!(creature(&game, "Child of Night").is_some());
    assert!(game.stack().is_empty(), "their black creature: no trigger");
    assert_eq!(game.player(THEM).life(), 19);
}

/// CR 603.2, 111.1: Arahbo's "Whenever Arahbo or another nontoken Cat you
/// control enters" triggers as it enters, and not as the Cat token it
/// makes enters, though that token is another Cat I control.
#[test]
fn arahbo_doesnt_trigger_on_its_own_cat_token() {
    let mut game = deal(
        &[("Plains", 30), ("Arahbo, the First Fang", 30)],
        &[("Island", 60)],
        &[("Plains", 3), ("Arahbo, the First Fang", 1)],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Arahbo, the First Fang", None);
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "it sees itself enter");
    resolve(&mut game);
    assert_eq!(game.permanents().len(), 5, "three Plains, Arahbo, a Cat");
    assert!(game.stack().is_empty(), "a token Cat: no trigger");
}

/// CR 800.4a, 104.3c: in a game of three, the player who drew from an
/// empty library has left it, and Ayara's "each opponent loses 1 life"
/// is the one opponent left's alone.
#[test]
fn each_opponent_is_each_one_still_in_the_game() {
    const GONE: PlayerId = PlayerId(2);
    let mut game = (0..500)
        .map(|seed| {
            Game::start(Setup {
                format: Format::Constructed,
                decks: vec![
                    deck(&[("Swamp", 30), ("Ayara, First of Locthwain", 30)]),
                    deck(&[("Island", 60)]),
                    deck(&[("Island", 7)]),
                ],
                mulligans: false,
                seed,
            })
            .unwrap()
        })
        .find(|g| {
            named(g, g.player(ME).hand(), "Swamp") >= 3
                && named(g, g.player(ME).hand(), "Ayara, First of Locthwain") >= 1
        })
        .expect("a seed deals three Swamps and Ayara");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    assert!(game.player(GONE).has_left(), "drew from an empty library");
    cast(&mut game, "Ayara, First of Locthwain", None);
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(
        [ME, THEM, GONE].map(|q| game.player(q).life()),
        [21, 19, 20]
    );
}

/// CR 603.6a, 701.22a: Temple of Deceit's "When this land enters, scry
/// 1" triggers as it is played and asks me to scry.
#[test]
fn a_temple_scries_as_it_enters() {
    let mut game = deal(
        &[("Temple of Deceit", 60)],
        &[("Forest", 60)],
        &[("Temple of Deceit", 1)],
    );
    play(&mut game, "Temple of Deceit");
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger { controller: ME, .. })
    ));
    let Decision::Scry { cards, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(cards.len(), 1);
    step(
        &mut game,
        Answer::Scry {
            top: vec![],
            bottom: cards.clone(),
        },
    );
    assert_eq!(game.player(ME).library().back(), Some(&cards[0]));
}

/// Pass until the active player declares attackers (CR 508.1).
fn to_attackers(
    game: &mut Game,
) -> (
    Vec<chancellor_of_the_spires::model::ObjectId>,
    Vec<PlayerId>,
) {
    for _ in 0..100 {
        match game.decision() {
            Decision::Attackers { can, defenders, .. } => return (can, defenders),
            _ => {
                step(game, Answer::Act(Action::Pass));
            }
        }
    }
    panic!("no declaration of attackers")
}

/// Pass, without blocking, until combat is over.
fn through_combat(game: &mut Game) {
    while game.step_now() <= Step::EndOfCombat {
        match game.decision() {
            Decision::Blockers { .. } => step(game, Answer::Block(vec![])),
            _ => step(game, Answer::Act(Action::Pass)),
        };
    }
}

fn pt_of(
    game: &Game,
    id: chancellor_of_the_spires::model::ObjectId,
) -> chancellor_of_the_spires::model::Pt {
    game.characteristics()[&id].pt.unwrap()
}

/// CR 302.6, 508.1a, 508.1f, 510.1b, 120.3a: a creature that came under
/// my control this turn can't attack; next turn it attacks, taps, and
/// unblocked deals its power to the player it attacks.
#[test]
fn an_unblocked_creature_deals_its_power_to_the_player() {
    let mut game = deal(
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Forest", 60)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    // Summoning sick: no creature can attack, so nothing is asked.
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 20);
    my_next_main(&mut game);
    let (can, defenders) = to_attackers(&mut game);
    assert_eq!((can, defenders), (vec![bears], vec![THEM]));
    step(&mut game, Answer::Attack(vec![(bears, THEM)]));
    assert!(game.permanents()[&bears].tapped);
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
}

/// CR 510.2, 603.2, 701.9b: Hypnotic Specter's combat damage to an
/// opponent triggers, and that player discards a card at random: chance's
/// pick, which the decision says, of their hand.
#[test]
fn hypnotic_specter_makes_the_opponent_it_damages_discard_at_random() {
    let mut game = deal(
        &[("Swamp", 40), ("Hypnotic Specter", 20)],
        &[("Forest", 60)],
        &[("Swamp", 3), ("Hypnotic Specter", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Hypnotic Specter", None);
    resolve(&mut game);
    let specter = creature(&game, "Hypnotic Specter").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(specter, THEM)]));
    let hand = game.player(THEM).hand().clone();
    let d = (0..20)
        .find_map(|_| match game.decision() {
            d @ Decision::Discard { .. } => Some(d),
            Decision::Blockers { .. } => {
                step(&mut game, Answer::Block(vec![]));
                None
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
                None
            }
        })
        .expect("a discard");
    let Decision::Discard {
        player,
        count,
        random,
        hand: from,
    } = d
    else {
        unreachable!()
    };
    assert_eq!((player, count, random), (THEM, 1, true));
    assert_eq!(from, hand.iter().copied().collect::<Vec<_>>());
    assert_eq!(game.player(THEM).life(), 18);
    step(&mut game, Answer::Discard(vec![from[0]]));
    assert!(game.player(THEM).graveyard().contains(&from[0]));
}

/// The next decision to discard, passing and declaring no attackers or
/// blockers until it comes.
fn next_discard(game: &mut Game) -> (PlayerId, usize, bool, Vec<CardId>) {
    for _ in 0..200 {
        match game.decision() {
            Decision::Discard {
                player,
                count,
                random,
                hand,
            } => return (player, count, random, hand),
            Decision::Attackers { .. } => {
                step(game, Answer::Attack(vec![]));
            }
            Decision::Blockers { .. } => {
                step(game, Answer::Block(vec![]));
            }
            _ => {
                step(game, Answer::Act(Action::Pass));
            }
        }
    }
    panic!("no discard")
}

/// CR 102.1, 603.2b, 701.9b: Bottomless Pit's "At the beginning of each
/// player's upkeep, that player discards a card at random." makes the
/// player whose upkeep it is discard: them on their turn, then me on mine.
#[test]
fn bottomless_pit_makes_the_player_whose_upkeep_it_is_discard() {
    let mut game = deal(
        &[("Swamp", 40), ("Bottomless Pit", 20)],
        &[("Forest", 60)],
        &[("Swamp", 3), ("Bottomless Pit", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Bottomless Pit", None);
    resolve(&mut game);
    let (player, count, random, hand) = next_discard(&mut game);
    assert_eq!((player, count, random), (THEM, 1, true));
    assert_eq!((game.active(), game.step_now()), (THEM, Step::Upkeep));
    step(&mut game, Answer::Discard(vec![hand[0]]));
    assert!(game.player(THEM).graveyard().contains(&hand[0]));
    let (player, _, random, hand) = next_discard(&mut game);
    assert_eq!((player, random), (ME, true));
    assert_eq!((game.active(), game.step_now()), (ME, Step::Upkeep));
    step(&mut game, Answer::Discard(vec![hand[0]]));
    assert!(game.player(ME).graveyard().contains(&hand[0]));
}

/// CR 102.1, 113.6b, 603.4: a step trigger that works from its card's
/// graveyard names the player whose turn it is as "that player" too: the
/// Haunt discarded to hand size makes them lose 1 life on their upkeep,
/// then me on mine.
#[test]
fn a_graveyard_step_trigger_names_the_player_whose_turn_it_is() {
    let mut game = deal(
        &[("Upkeep Haunt", 60)],
        &[("Island", 60)],
        &[("Upkeep Haunt", 7)],
    );
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::Upkeep);
    assert_eq!(game.player(ME).graveyard().len(), 1);
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    assert_eq!(game.player(ME).life(), 20);
    pass_until(&mut game, ME, Step::Upkeep);
    assert_eq!(game.player(ME).graveyard().len(), 1);
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 19);
    assert_eq!(game.player(THEM).life(), 19);
}

/// CR 113.6m, 108.4a, 503.1a: Squee's upkeep trigger works from my
/// graveyard, where its effect moves it out of, and nowhere else: in my
/// hand it does nothing, and discarded to hand size it triggers at my next
/// upkeep and may return to my hand.
#[test]
fn squee_returns_from_the_graveyard_at_my_upkeep() {
    let mut game = deal(
        &[("Squee, Goblin Nabob", 60)],
        &[("Island", 60)],
        &[("Squee, Goblin Nabob", 7)],
    );
    my_next_main(&mut game);
    assert!(game.stack().is_empty(), "nothing triggers from the hand");
    assert_eq!(game.player(ME).hand().len(), 8);
    pass_until(&mut game, THEM, Step::Upkeep);
    let squee = game.player(ME).graveyard()[0];
    assert_eq!(game.player(ME).hand().len(), 7);
    pass_until(&mut game, ME, Step::Upkeep);
    assert_eq!(game.stack().len(), 1);
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::May { player: ME, .. }), "{d:?}");
    step(&mut game, Answer::May(true));
    assert!(game.player(ME).hand().contains(&squee));
    assert!(game.player(ME).graveyard().is_empty());
}

/// Whether `c` is offered to be cast for its mana cost now.
fn offered_cast(game: &Game, c: CardId) -> bool {
    matches!(game.decision(), Decision::Priority { actions, .. }
        if actions.contains(&Action::Cast(c)))
}

/// My first Gravecrawler, cast and Bolted into my graveyard on their
/// turn, and my next main phase.
fn bolted_gravecrawler(game: &mut Game) -> CardId {
    play(game, "Swamp");
    let first = in_hand(game, ME, "Gravecrawler").expect("dealt");
    cast(game, "Gravecrawler", None);
    resolve(game);
    let on = creature(game, "Gravecrawler").expect("entered");
    pass_until(game, THEM, Step::PrecombatMain);
    play_as(game, THEM, "Mountain");
    cast_as(game, THEM, "Lightning Bolt", Some(vec![Target::Object(on)]));
    resolve(game);
    assert!(game.player(ME).graveyard().contains(&first));
    pass_until(game, ME, Step::PrecombatMain);
    first
}

/// CR 601.3, 113.6f: Gravecrawler's "You may cast this card from your
/// graveyard as long as you control a Zombie" works from my graveyard,
/// for its mana cost: not while I control no Zombie, and once another
/// Gravecrawler is on the battlefield, it is offered and cast from there.
#[test]
fn gravecrawler_is_cast_from_the_graveyard_while_i_control_a_zombie() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Gravecrawler", 30)],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[("Swamp", 2), ("Gravecrawler", 2)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    let first = bolted_gravecrawler(&mut game);
    assert!(!offered_cast(&game, first), "no Zombie yet");
    play(&mut game, "Swamp");
    let second = in_hand(&game, ME, "Gravecrawler").expect("dealt");
    cast_card(&mut game, second, None);
    resolve(&mut game);
    assert!(offered_cast(&game, first), "a Zombie now");
    cast_card(&mut game, first, None);
    assert!(!game.player(ME).graveyard().contains(&first));
    resolve(&mut game);
    let crawlers = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Gravecrawler"))
        .count();
    assert_eq!(crawlers, 2);
}

/// CR 101.2: Kunoros's "Players can't cast spells from graveyards" (on a
/// Graveyard Warden) takes back Gravecrawler's permission: offered with a
/// Zombie, it isn't once the Warden enters.
#[test]
fn a_graveyard_lock_stops_gravecrawler_being_cast_from_the_graveyard() {
    let mut game = deal_both(
        &[
            ("Swamp", 30),
            ("Gravecrawler", 20),
            ("Graveyard Warden", 10),
        ],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[("Swamp", 2), ("Gravecrawler", 2), ("Graveyard Warden", 1)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    let first = bolted_gravecrawler(&mut game);
    play(&mut game, "Swamp");
    let second = in_hand(&game, ME, "Gravecrawler").expect("dealt");
    cast_card(&mut game, second, None);
    resolve(&mut game);
    assert!(offered_cast(&game, first), "a Zombie now");
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    assert!(creature(&game, "Graveyard Warden").is_some());
    assert!(matches!(
        game.decision(),
        Decision::Priority { player: ME, .. }
    ));
    assert!(!offered_cast(&game, first), "the graveyards are closed");
}

/// CR 101.2, 702.34a: Cabal Therapy's flashback, a cast from my graveyard,
/// isn't offered past "Players can't cast spells from graveyards", though
/// the Graveyard Warden is a creature to sacrifice for it.
#[test]
fn a_graveyard_lock_stops_flashback() {
    let mut game = deal_both(
        &[
            ("Swamp", 20),
            ("Cabal Therapy", 20),
            ("Graveyard Warden", 20),
        ],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Swamp", 1), ("Cabal Therapy", 1), ("Graveyard Warden", 1)],
        &[],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Cabal Therapy", Some(vec![Target::Player(THEM)]));
    resolve(&mut game);
    step(&mut game, Answer::Name(Box::new(card("Grizzly Bears"))));
    let therapy = game.player(ME).graveyard()[0];
    assert_eq!(game.card(therapy).unwrap().name, "Cabal Therapy");
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    assert!(creature(&game, "Graveyard Warden").is_some());
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::CastAlternative(c, _) if *c == therapy)));
}

/// The control for `a_graveyard_lock_stops_flashback`: the same game with
/// a creature that locks nothing offers the flashback.
#[test]
fn flashback_is_offered_with_a_creature_and_no_graveyard_lock() {
    let mut game = deal_both(
        &[("Swamp", 20), ("Cabal Therapy", 20), ("Ornithopter", 20)],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Swamp", 1), ("Cabal Therapy", 1), ("Ornithopter", 1)],
        &[],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Cabal Therapy", Some(vec![Target::Player(THEM)]));
    resolve(&mut game);
    step(&mut game, Answer::Name(Box::new(card("Grizzly Bears"))));
    let therapy = game.player(ME).graveyard()[0];
    cast(&mut game, "Ornithopter", None);
    resolve(&mut game);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(actions
        .iter()
        .any(|a| matches!(a, Action::CastAlternative(c, _) if *c == therapy)));
}

/// CR 101.2, 702.93a: undying's return is a creature card entering from a
/// graveyard: past a Graveyard Warden, the Bolted Geralf's Messenger stays.
#[test]
fn undying_doesnt_return_past_a_graveyard_lock() {
    let mut game = deal_both(
        &[
            ("Swamp", 30),
            ("Geralf's Messenger", 20),
            ("Graveyard Warden", 10),
        ],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[
            ("Swamp", 3),
            ("Geralf's Messenger", 1),
            ("Graveyard Warden", 1),
        ],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Geralf's Messenger", None);
    resolve_targeting_them(&mut game);
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    let messenger = creature(&game, "Geralf's Messenger").unwrap();
    let card = game.permanents()[&messenger].card;
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(messenger)]),
    );
    resolve_targeting_them(&mut game);
    assert!(creature(&game, "Geralf's Messenger").is_none());
    assert!(game.player(ME).graveyard().contains(&card));
}

/// CR 601.3: "as long as you control a Zombie" counts only mine: their
/// Diregraf Ghoul, and my Grizzly Bears, which is no Zombie, don't let
/// Gravecrawler be cast from my graveyard.
#[test]
fn gravecrawler_isnt_cast_from_the_graveyard_by_their_zombie_or_my_bear() {
    let mut game = deal_both(
        &[
            ("Swamp", 20),
            ("Forest", 20),
            ("Gravecrawler", 10),
            ("Grizzly Bears", 10),
        ],
        &[
            ("Mountain", 15),
            ("Swamp", 15),
            ("Lightning Bolt", 15),
            ("Diregraf Ghoul", 15),
        ],
        &[
            ("Swamp", 1),
            ("Forest", 2),
            ("Gravecrawler", 1),
            ("Grizzly Bears", 1),
        ],
        &[
            ("Mountain", 1),
            ("Swamp", 1),
            ("Lightning Bolt", 1),
            ("Diregraf Ghoul", 1),
        ],
    );
    let first = bolted_gravecrawler(&mut game);
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(&mut game, THEM, "Diregraf Ghoul", None);
    resolve(&mut game);
    assert!(creature(&game, "Diregraf Ghoul").is_some());
    pass_until(&mut game, ME, Step::PrecombatMain);
    assert!(!offered_cast(&game, first), "their Zombie isn't mine");
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    assert!(creature(&game, "Grizzly Bears").is_some());
    assert!(!offered_cast(&game, first), "my Bear is no Zombie");
}

/// CR 113.6b: Anger's haste works while it is in my graveyard, and the
/// engine runs it from there, so once it is discarded the game goes on,
/// its haste waiting on a Mountain I never control here.
#[test]
fn anger_in_a_graveyard_is_run_from_there() {
    let mut game = deal(&[("Anger", 60)], &[("Island", 60)], &[("Anger", 7)]);
    my_next_main(&mut game);
    let mut refused = None;
    for _ in 0..200 {
        let answer = match game.decision() {
            Decision::Discard { count, hand, .. } => Answer::Discard(hand[..count].to_vec()),
            Decision::Attackers { .. } => Answer::Attack(vec![]),
            _ => Answer::Act(Action::Pass),
        };
        if let Err(r) = game.step(answer) {
            refused = Some(r);
            break;
        }
        if !game.player(ME).graveyard().is_empty() {
            break;
        }
    }
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(
        game.player(ME).graveyard().len(),
        1,
        "discarded to hand size"
    );
    for _ in 0..20 {
        let answer = match game.decision() {
            Decision::Discard { count, hand, .. } => Answer::Discard(hand[..count].to_vec()),
            Decision::Attackers { .. } => Answer::Attack(vec![]),
            _ => Answer::Act(Action::Pass),
        };
        assert!(game.step(answer).is_ok(), "goes on with Anger there");
    }
}

/// CR 509.1a, 702.9b, 510.1c–d, 704.5g: Grizzly Bears can't block Storm
/// Crow, which flies; blocking Grizzly Bears they trade, each dealt
/// lethal damage.
#[test]
fn blocks_obey_flying_and_blocked_creatures_trade() {
    let mut game = deal_both(
        &[
            ("Forest", 20),
            ("Island", 20),
            ("Grizzly Bears", 10),
            ("Storm Crow", 10),
        ],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[
            ("Forest", 2),
            ("Island", 1),
            ("Grizzly Bears", 1),
            ("Storm Crow", 1),
        ],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Storm Crow", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let theirs = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let crow = creature(&game, "Storm Crow").unwrap();
    let (can, _) = to_attackers(&mut game);
    assert_eq!(can, vec![crow], "my Bears are summoning sick");
    step(&mut game, Answer::Attack(vec![(crow, THEM)]));
    let blockers = loop {
        match game.decision() {
            Decision::Blockers { player, can, .. } => {
                assert_eq!(player, THEM);
                break can;
            }
            _ => step(&mut game, Answer::Act(Action::Pass)),
        };
    };
    assert_eq!(blockers, vec![theirs]);
    assert!(game.step(Answer::Block(vec![(theirs, crow)])).is_err());
    step(&mut game, Answer::Block(vec![]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    my_next_main(&mut game);
    let mine = game
        .permanents()
        .iter()
        .find(|(id, p)| **id != theirs && game.card(p.card).unwrap().name == "Grizzly Bears")
        .map(|(id, _)| *id)
        .unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(mine, THEM), (crow, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(theirs, mine)]));
    through_combat(&mut game);
    assert!(!game.permanents().contains_key(&mine));
    assert!(!game.permanents().contains_key(&theirs));
    assert_eq!(game.player(THEM).life(), 18);
}

/// CR 702.39a, 509.1c, 615.1a: Deftblade Elite attacks and provokes the
/// Grizzly Bears, which then must block it, no block at all being
/// illegal; its "{1}{W}: Prevent all combat damage that would be dealt to
/// and dealt by this creature this turn" leaves both alive.
#[test]
fn provoke_makes_its_target_block_and_deftblade_prevents_the_damage() {
    let mut game = deal_both(
        &[("Plains", 40), ("Deftblade Elite", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Plains", 3), ("Deftblade Elite", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Deftblade Elite", None);
    resolve(&mut game);
    let elite = creature(&game, "Deftblade Elite").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    to_attackers(&mut game);
    let d = step(&mut game, Answer::Attack(vec![(elite, THEM)]));
    let Decision::Targets { player, slots, .. } = d else {
        panic!("provoke's target: {d:?}")
    };
    assert_eq!(player, ME);
    assert_eq!(
        slots,
        vec![vec![Target::Object(bears)]],
        "a creature THEM controls"
    );
    step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::May { .. }), "{d:?}");
    step(&mut game, Answer::May(true));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(game.step(Answer::Block(vec![])).is_err(), "it must block");
    step(&mut game, Answer::Block(vec![(bears, elite)]));
    let mut d = activate(&mut game, elite);
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap_or_else(|| panic!("a way to pay: {actions:?}"));
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    through_combat(&mut game);
    assert!(game.permanents().contains_key(&elite));
    assert!(game.permanents().contains_key(&bears));
    assert_eq!(game.permanents()[&bears].damage, 0);
}

/// CR 509.3c, 603.2c, 613.1b, 506.4, 302.6: Goblin Cadets' "Whenever this
/// creature blocks or becomes blocked, target opponent gains control of
/// it" triggers once as Grizzly Bears block it; resolving, its controller's
/// opponent controls it, it leaves combat, so neither deals the other
/// damage, and it is sick under its new controller.
#[test]
fn goblin_cadets_changes_control_when_it_becomes_blocked() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Goblin Cadets", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Mountain", 1), ("Goblin Cadets", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Cadets", None);
    resolve(&mut game);
    let cadets = creature(&game, "Goblin Cadets").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(cadets, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    let d = step(&mut game, Answer::Block(vec![(bears, cadets)]));
    let Decision::Targets { player, .. } = d else {
        panic!("a target opponent: {d:?}")
    };
    assert_eq!(player, ME);
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    assert_eq!(
        game.pending().len() + game.stack().len(),
        1,
        "it triggers once"
    );
    resolve(&mut game);
    assert_eq!(game.characteristics()[&cadets].controller, THEM);
    assert!(game.attacks().is_empty(), "removed from combat");
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 20);
    assert!(game.permanents().contains_key(&bears));
    assert!(game.permanents().contains_key(&cadets));
    assert_eq!(game.permanents()[&cadets].since, game.turn());
}

/// CR 305.6, 613.1d: Prismatic Omen's "Lands you control are every basic
/// land type in addition to their other types" makes my Forests Mountains
/// and Islands too, with each type's mana ability, and leaves their lands
/// alone.
#[test]
fn prismatic_omen_makes_my_lands_every_basic_land_type() {
    use chancellor_of_the_spires::model::{Ability, BasicLandType, Subtype};
    let mut game = deal_both(
        &[("Forest", 40), ("Prismatic Omen", 20)],
        &[("Forest", 60)],
        &[("Forest", 2), ("Prismatic Omen", 1)],
        &[("Forest", 1)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Prismatic Omen", None);
    resolve(&mut game);
    let chars = game.characteristics();
    let lands: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).unwrap().name == "Forest")
        .map(|(id, _)| (*id, chars[id].controller))
        .collect();
    assert_eq!(lands.len(), 3);
    for (id, controller) in lands {
        let c = &chars[&id];
        let mine = controller == ME;
        for t in [BasicLandType::Mountain, BasicLandType::Island] {
            assert_eq!(c.subtypes.contains(&Subtype::BasicLand(t)), mine);
            assert_eq!(c.abilities.contains(&Ability::Intrinsic(t)), mine);
        }
        assert!(c
            .abilities
            .contains(&Ability::Intrinsic(BasicLandType::Forest)));
    }
}

/// CR 603.6a: Hour of Promise puts two Valakuts onto the battlefield at
/// once, Mountains under Prismatic Omen, so each sees both enter: four
/// triggers, with five Forests and the other Valakut each time.
#[test]
fn two_permanents_entering_at_once_each_see_the_other() {
    let valakut = "Valakut, the Molten Pinnacle";
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Prismatic Omen", 10),
            ("Hour of Promise", 10),
            (valakut, 10),
        ],
        &[("Forest", 60)],
        &[("Forest", 5), ("Prismatic Omen", 1), ("Hour of Promise", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Prismatic Omen", None);
    resolve(&mut game);
    for _ in 0..3 {
        my_next_main(&mut game);
        play(&mut game, "Forest");
    }
    // Each Forest taps for any colour now; green pays all of it.
    let hour = in_hand(&game, ME, "Hour of Promise").unwrap();
    let mut d = step(&mut game, Answer::Act(Action::Cast(hour)));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(a, Payment::Mana(m)
                        if m.ability == chancellor_of_the_spires::model::Ability::Intrinsic(
                            chancellor_of_the_spires::model::BasicLandType::Forest))
                })
            })
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    let mut d = resolve(&mut game);
    for _ in 0..2 {
        let Decision::Search { known, .. } = d else {
            panic!("{d:?}")
        };
        let v = known
            .iter()
            .copied()
            .find(|c| game.card(*c).is_some_and(|t| t.name == valakut))
            .expect("a Valakut in the library");
        d = step(&mut game, Answer::Find(Found::Card(v)));
    }
    let mut triggers = 0;
    loop {
        d = match game.decision() {
            Decision::Targets { .. } => {
                triggers += 1;
                step(&mut game, Answer::Targets(vec![Target::Player(THEM)]))
            }
            Decision::Order { triggers: t, .. } => {
                step(&mut game, Answer::Order((0..t.len()).collect()))
            }
            _ => break,
        };
    }
    let _ = d;
    assert_eq!(triggers, 4);
}

/// CR 510.4, 702.7b: Youthful Knight's first strike deals its damage in a
/// step of its own, so the Grizzly Bears blocking it die before they deal
/// theirs.
#[test]
fn first_strike_kills_the_blocker_first() {
    let mut game = deal_both(
        &[("Plains", 40), ("Youthful Knight", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Plains", 2), ("Youthful Knight", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Youthful Knight", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    let knight = creature(&game, "Youthful Knight").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(knight, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(bears, knight)]));
    let mut steps = Vec::new();
    while game.step_now() <= Step::EndOfCombat {
        steps.push(game.step_now());
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(steps.contains(&Step::FirstStrikeDamage));
    assert!(!game.permanents().contains_key(&bears));
    assert!(game.permanents().contains_key(&knight));
    assert_eq!(game.permanents()[&knight].damage, 0);
}

/// CR 702.83a, 506.5, 603.3, 514.2: Noble Hierarch's exalted triggers when
/// a creature I control attacks alone, which gets +1/+1 until end of turn,
/// and is a 2/2 again after cleanup.
#[test]
fn exalted_pumps_a_creature_attacking_alone_until_end_of_turn() {
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Noble Hierarch", 15),
            ("Grizzly Bears", 15),
        ],
        &[("Forest", 60)],
        &[("Forest", 2), ("Noble Hierarch", 1), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Noble Hierarch", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(bears, THEM)]));
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger { triggering: Some(t), .. }) if *t == bears
    ));
    resolve(&mut game);
    assert_eq!(pt_of(&game, bears), pt(3, 3));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 17);
    pass_until(&mut game, THEM, Step::Upkeep);
    assert_eq!(pt_of(&game, bears), pt(2, 2));
}

/// CR 702.108a, 601.2i: Monastery Swiftspear's prowess triggers as I cast
/// Lightning Bolt, a noncreature spell, and resolves first, above it.
#[test]
fn prowess_triggers_on_a_noncreature_spell() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Monastery Swiftspear", 15),
            ("Lightning Bolt", 15),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 2),
            ("Monastery Swiftspear", 1),
            ("Lightning Bolt", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Monastery Swiftspear", None);
    resolve(&mut game);
    let spear = creature(&game, "Monastery Swiftspear").unwrap();
    assert!(
        game.stack().is_empty(),
        "a creature spell isn't noncreature"
    );
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    assert_eq!(game.stack().len(), 2);
    resolve(&mut game);
    assert_eq!(pt_of(&game, spear), pt(2, 3));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 17);
}

/// CR 603.2: Brineborn Cutthroat's "Whenever you cast a spell during an
/// opponent's turn" says whose turn as part of its event. A Lightning Bolt
/// cast in my own main phase doesn't trigger it, one cast in their upkeep
/// does, and the counter makes it 3/2.
#[test]
fn a_cast_trigger_during_an_opponents_turn() {
    let mut game = deal(
        &[
            ("Island", 20),
            ("Mountain", 20),
            ("Brineborn Cutthroat", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Island", 1),
            ("Mountain", 2),
            ("Brineborn Cutthroat", 1),
            ("Lightning Bolt", 2),
        ],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Brineborn Cutthroat", None);
    resolve(&mut game);
    let cutthroat = creature(&game, "Brineborn Cutthroat").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    assert_eq!(game.stack().len(), 1, "my own turn: no trigger");
    resolve(&mut game);
    assert_eq!(pt_of(&game, cutthroat), pt(2, 1));
    pass_until(&mut game, THEM, Step::Upkeep);
    step(&mut game, Answer::Act(Action::Pass));
    assert!(matches!(
        game.decision(),
        Decision::Priority { player: ME, .. }
    ));
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    assert_eq!(game.stack().len(), 2, "their turn: it triggers");
    resolve(&mut game);
    assert_eq!(pt_of(&game, cutthroat), pt(3, 2));
}

/// CR 603.2, 105.2: Quirion Dryad's "Whenever you cast a spell that's
/// white, blue, black, or red" triggers on a red Lightning Bolt and not on
/// a green Giant Growth.
#[test]
fn a_cast_trigger_on_a_spell_that_is_one_of_its_colours() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Mountain", 20),
            ("Quirion Dryad", 10),
            ("Lightning Bolt", 5),
            ("Giant Growth", 5),
        ],
        &[("Island", 60)],
        &[
            ("Forest", 2),
            ("Mountain", 1),
            ("Quirion Dryad", 1),
            ("Lightning Bolt", 1),
            ("Giant Growth", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Quirion Dryad", None);
    resolve(&mut game);
    let dryad = creature(&game, "Quirion Dryad").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Giant Growth", Some(vec![Target::Object(dryad)]));
    assert_eq!(game.stack().len(), 1, "green: no trigger");
    resolve(&mut game);
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    assert_eq!(game.stack().len(), 2, "red: it triggers");
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(pt_of(&game, dryad), pt(5, 5));
}

/// CR 508.3a, 113.7a: Scorch Spitter's "Whenever this creature attacks,
/// it deals 1 damage to the player or planeswalker it's attacking".
#[test]
fn an_attack_trigger_damages_the_player_attacked() {
    let mut game = deal(
        &[("Mountain", 40), ("Scorch Spitter", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Scorch Spitter", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Scorch Spitter", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let spitter = creature(&game, "Scorch Spitter").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(spitter, THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
}

/// CR 603.2, 120.3e, 113.7a: Jackal Pup's "Whenever this creature is dealt
/// damage, it deals that much damage to you": Lightning Bolt kills it,
/// and its trigger, triggered as the damage was dealt, still deals its
/// controller 3, the amount of the event.
#[test]
fn jackal_pup_deals_its_controller_the_damage_it_is_dealt() {
    let mut game = deal(
        &[("Mountain", 30), ("Jackal Pup", 15), ("Lightning Bolt", 15)],
        &[("Forest", 60)],
        &[("Mountain", 2), ("Jackal Pup", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Jackal Pup", None);
    resolve(&mut game);
    let pup = creature(&game, "Jackal Pup").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Lightning Bolt", Some(vec![Target::Object(pup)]));
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&pup));
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger {
            amount: Some(3),
            ..
        })
    ));
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 17);
}

/// CR 608.2h, 605.3b: Cloudpost's "Add {C} for each Locus on the
/// battlefield" counts every Locus, "on the battlefield" naming the zone a
/// permanent filter reads already.
#[test]
fn cloudpost_taps_for_each_locus_on_the_battlefield() {
    let mut game = deal(
        &[("Cloudpost", 30), ("Forest", 30)],
        &[("Forest", 60)],
        &[("Cloudpost", 2)],
    );
    play(&mut game, "Cloudpost");
    my_next_main(&mut game);
    play(&mut game, "Cloudpost");
    my_next_main(&mut game);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    let adds: Vec<ManaPool> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) => Some(m.adds),
            _ => None,
        })
        .collect();
    let two = ManaPool::of([Mana::Colorless, Mana::Colorless]);
    assert_eq!(adds, vec![two, two], "each Cloudpost adds {{C}}{{C}}");
}

/// Goblin Lackey attacks unblocked and deals damage to a player, so its
/// trigger resolves: until the combat damage step's priority, passing.
fn lackey_connects(game: &mut Game) -> CardId {
    play(game, "Mountain");
    cast(game, "Goblin Lackey", None);
    resolve(game);
    my_next_main(game);
    let lackey = creature(game, "Goblin Lackey").unwrap();
    to_attackers(game);
    step(game, Answer::Attack(vec![(lackey, THEM)]));
    for _ in 0..20 {
        if let Decision::May { card, .. } = game.decision() {
            return card;
        }
        match game.decision() {
            Decision::Blockers { .. } => step(game, Answer::Block(vec![])),
            _ => step(game, Answer::Act(Action::Pass)),
        };
    }
    panic!("Goblin Lackey's trigger never asked")
}

/// CR 120.3, 510.2, 603.2, 603.5, 608.2d: Goblin Lackey's "Whenever this
/// creature deals damage to a player, you may put a Goblin permanent card
/// from your hand onto the battlefield" triggers on its combat damage; as
/// it resolves I choose to, and choose a Goblin, never a land.
#[test]
fn goblin_lackey_may_put_a_goblin_from_hand_onto_the_battlefield() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Goblin Lackey", 15),
            ("Mogg Fanatic", 15),
        ],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Goblin Lackey", 1), ("Mogg Fanatic", 1)],
    );
    let lackey = lackey_connects(&mut game);
    assert_eq!(game.card(lackey).unwrap().name, "Goblin Lackey");
    assert_eq!(game.player(THEM).life(), 19);
    let fanatic = in_hand(&game, ME, "Mogg Fanatic").unwrap();
    let Decision::PutFromHand { legal, unsure, .. } = step(&mut game, Answer::May(true)) else {
        panic!("a card to choose")
    };
    assert_eq!(unsure, 0);
    assert!(legal.contains(&fanatic));
    let mountain = in_hand(&game, ME, "Mountain");
    if let Some(m) = mountain {
        assert!(!legal.contains(&m), "a land isn't a Goblin");
        assert!(game.clone().step(Answer::Pick(Some(m))).is_err());
    }
    assert!(game.clone().step(Answer::Pick(None)).is_err());
    step(&mut game, Answer::Pick(Some(fanatic)));
    assert!(creature(&game, "Mogg Fanatic").is_some());
    assert!(in_hand(&game, ME, "Mogg Fanatic") != Some(fanatic));
}

/// CR 603.5: declining the "may", nothing is put onto the battlefield.
#[test]
fn goblin_lackey_may_be_declined() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Goblin Lackey", 15),
            ("Mogg Fanatic", 15),
        ],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Goblin Lackey", 1), ("Mogg Fanatic", 1)],
    );
    lackey_connects(&mut game);
    step(&mut game, Answer::May(false));
    assert!(creature(&game, "Mogg Fanatic").is_none());
    assert!(matches!(game.decision(), Decision::Priority { .. }));
}

/// CR 107.1c, 101.4, 110.2a: Tempting Wurm's enters trigger has its
/// opponent choose any number of the artifact, creature, enchantment and
/// land cards of their hand, none included; an instant isn't one. What
/// they choose enters under their control, all at once, so Soul Warden
/// sees the Grizzly Bears beside it enter (CR 603.6a).
#[test]
fn tempting_wurm_lets_its_opponent_put_permanents_from_their_hand() {
    let mut game = deal_both(
        &[("Forest", 30), ("Tempting Wurm", 30)],
        &[
            ("Island", 15),
            ("Grizzly Bears", 15),
            ("Soul Warden", 15),
            ("Lightning Bolt", 15),
        ],
        &[("Forest", 2), ("Tempting Wurm", 1)],
        &[
            ("Island", 1),
            ("Grizzly Bears", 1),
            ("Soul Warden", 1),
            ("Lightning Bolt", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Tempting Wurm", None);
    resolve(&mut game);
    let d = resolve(&mut game);
    let Decision::ChooseMatching {
        player,
        cards,
        up_to,
        total_mana_value,
        ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert_eq!(player, THEM);
    assert_eq!(cards.len(), game.player(THEM).hand().len());
    assert_eq!((up_to as usize, total_mana_value), (cards.len(), None));
    let theirs = |name: &str| in_hand(&game, THEM, name).expect("in their hand");
    let (island, bears, warden, bolt) = (
        theirs("Island"),
        theirs("Grizzly Bears"),
        theirs("Soul Warden"),
        theirs("Lightning Bolt"),
    );
    assert!(matches!(
        game.step(Answer::Finds(vec![Found::Card(bears), Found::Card(bolt)])),
        Err(Rejected::Illegal(_))
    ));
    let mut none = game.clone();
    step(&mut none, Answer::Finds(vec![]));
    assert!(creature(&none, "Grizzly Bears").is_none());
    step(
        &mut game,
        Answer::Finds(vec![
            Found::Card(island),
            Found::Card(bears),
            Found::Card(warden),
        ]),
    );
    let chars = game.characteristics();
    for name in ["Island", "Grizzly Bears", "Soul Warden"] {
        let id = creature(&game, name).unwrap_or_else(|| panic!("{name} entered"));
        assert_eq!(chars[&id].controller, THEM, "{name}");
    }
    assert!(in_hand(&game, THEM, "Lightning Bolt").is_some());
    assert_eq!(
        chars[&creature(&game, "Tempting Wurm").unwrap()].controller,
        ME
    );
    // Soul Warden's trigger, for the Bears only: it doesn't see itself.
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 21);
    assert!(game.stack().is_empty());
}

/// A card whose characteristics can't be read may or may not be a
/// permanent card, so Tempting Wurm's opponent choosing it is refused by
/// name, never rejected as one the filter doesn't match.
#[test]
fn a_card_the_layers_cant_read_is_refused_not_unmatched() {
    let mut game = deal_both(
        &[("Forest", 30), ("Tempting Wurm", 30)],
        &[("Island", 30), (UNREADABLE, 30)],
        &[("Forest", 2), ("Tempting Wurm", 1)],
        &[(UNREADABLE, 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Tempting Wurm", None);
    resolve(&mut game);
    let d = resolve(&mut game);
    assert!(
        matches!(d, Decision::ChooseMatching { player: THEM, .. }),
        "{d:?}"
    );
    let gizmo = in_hand(&game, THEM, UNREADABLE).expect("in their hand");
    let refused = game.step(Answer::Finds(vec![Found::Card(gizmo)]));
    assert!(
        matches!(&refused, Err(Rejected::Refused { card, .. }) if card == UNREADABLE),
        "{refused:?}"
    );
}

/// CR 101.4, 110.2a, 608.2d: Show and Tell has each player, the active
/// player first, choose up to one artifact, creature, enchantment or land
/// card of their hand; two is too many and none is the "may" declined.
/// What is chosen enters once both have chosen, under the control of the
/// player who put it.
#[test]
fn show_and_tell_has_each_player_put_up_to_one_card_from_their_hand() {
    let mut game = deal_both(
        &[("Island", 30), ("Show and Tell", 15), ("Grizzly Bears", 15)],
        &[("Forest", 30), ("Craw Wurm", 30)],
        &[("Island", 3), ("Show and Tell", 1), ("Grizzly Bears", 2)],
        &[("Craw Wurm", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Show and Tell", None);
    let d = resolve(&mut game);
    let Decision::ChooseMatching { player, up_to, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!((player, up_to), (ME, 1));
    let bears: Vec<CardId> = game
        .player(ME)
        .hand()
        .iter()
        .copied()
        .filter(|c| game.card(*c).is_some_and(|t| t.name == "Grizzly Bears"))
        .collect();
    assert!(matches!(
        game.step(Answer::Finds(
            bears.iter().map(|c| Found::Card(*c)).collect()
        )),
        Err(Rejected::Illegal(_))
    ));
    let d = step(&mut game, Answer::Finds(vec![Found::Card(bears[0])]));
    let Decision::ChooseMatching { player, up_to, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!((player, up_to), (THEM, 1));
    assert!(
        creature(&game, "Grizzly Bears").is_none(),
        "not before both choose"
    );
    step(&mut game, Answer::Finds(vec![]));
    let chars = game.characteristics();
    assert_eq!(
        chars[&creature(&game, "Grizzly Bears").unwrap()].controller,
        ME
    );
    assert!(creature(&game, "Craw Wurm").is_none());
    assert!(in_hand(&game, THEM, "Craw Wurm").is_some());
    assert!(in_hand(&game, ME, "Grizzly Bears").is_some());
}

/// Pass until a "may" is asked, and say whose card's.
fn to_may(game: &mut Game) -> CardId {
    for _ in 0..200 {
        match game.decision() {
            Decision::May { card, .. } => return card,
            Decision::Discard { count, hand, .. } => {
                step(game, Answer::Discard(hand[..count].to_vec()));
            }
            Decision::Attackers { .. } => {
                step(game, Answer::Attack(vec![]));
            }
            _ => {
                step(game, Answer::Act(Action::Pass));
            }
        }
    }
    panic!("no may")
}

/// CR 503.1a, 603.5, 608.2h: Aether Vial's "At the beginning of your
/// upkeep, you may put a charge counter on this artifact" triggers in my
/// upkeep and not theirs; with one counter, its "{T}: You may put a
/// creature card with mana value equal to the number of charge counters
/// on this artifact from your hand onto the battlefield" offers Goblin
/// Lackey, mana value 1, and not Grizzly Bears, 2.
#[test]
fn aether_vial_counts_up_in_my_upkeep_and_puts_a_creature_of_that_mana_value() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Aether Vial", 10),
            ("Goblin Lackey", 10),
            ("Grizzly Bears", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 1),
            ("Aether Vial", 1),
            ("Goblin Lackey", 1),
            ("Grizzly Bears", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Aether Vial", None);
    resolve(&mut game);
    let vial_card = to_may(&mut game);
    assert_eq!(game.card(vial_card).unwrap().name, "Aether Vial");
    assert_eq!((game.active(), game.step_now()), (ME, Step::Upkeep));
    step(&mut game, Answer::May(true));
    let vial = creature(&game, "Aether Vial").unwrap();
    let charge = chancellor_of_the_spires::model::Counter::Named("charge".into());
    assert_eq!(game.counters_on(vial, &charge), 1);
    pass_until(&mut game, ME, Step::PrecombatMain);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    let activate = actions
        .iter()
        .find_map(|a| match a {
            Action::Activate(x) if x.source == vial => Some(*x),
            _ => None,
        })
        .expect("Vial's ability is offered");
    step(&mut game, Answer::Act(Action::Activate(activate)));
    step(&mut game, Answer::Act(Action::Pass));
    assert!(matches!(
        step(&mut game, Answer::Act(Action::Pass)),
        Decision::May { .. }
    ));
    let Decision::PutFromHand { legal, .. } = step(&mut game, Answer::May(true)) else {
        panic!("a card to choose")
    };
    let lackey = in_hand(&game, ME, "Goblin Lackey").unwrap();
    assert!(legal.contains(&lackey));
    let bears = in_hand(&game, ME, "Grizzly Bears").unwrap();
    assert!(!legal.contains(&bears));
    step(&mut game, Answer::Pick(Some(lackey)));
    assert!(creature(&game, "Goblin Lackey").is_some());
}

/// CR 503.1a, 701.20a, 119.3: Dark Confidant's "At the beginning of your
/// upkeep, reveal the top card of your library and put that card into your
/// hand. You lose life equal to its mana value." A deck file's cards are
/// known, so nothing is asked to name the card revealed.
#[test]
fn dark_confidant_reveals_the_top_card_into_hand_and_costs_its_mana_value() {
    let mut game = deal(
        &[("Swamp", 30), ("Dark Confidant", 30)],
        &[("Forest", 60)],
        &[("Swamp", 2), ("Dark Confidant", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Dark Confidant", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, ME, Step::Upkeep);
    let top = game.player(ME).library()[0];
    let mv = if game.card(top).unwrap().name == "Dark Confidant" {
        2
    } else {
        0
    };
    let hand = game.player(ME).hand().len();
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand + 1);
    assert!(game.player(ME).hand().contains(&top));
    assert_eq!(game.player(ME).life(), 20 - mv);
}

/// CR 508.1m, 701.20a: Goblin Guide's "Whenever this creature attacks,
/// defending player reveals the top card of their library. If it's a land
/// card, that player puts it into their hand."
#[test]
fn goblin_guide_shows_the_defender_s_top_card_and_a_land_goes_to_hand() {
    for (theirs, to_hand) in [("Forest", true), ("Grizzly Bears", false)] {
        let mut game = deal(
            &[("Mountain", 30), ("Goblin Guide", 30)],
            &[(theirs, 60)],
            &[("Mountain", 1), ("Goblin Guide", 1)],
        );
        play(&mut game, "Mountain");
        cast(&mut game, "Goblin Guide", None);
        resolve(&mut game);
        let guide = creature(&game, "Goblin Guide").unwrap();
        to_attackers(&mut game);
        let top = game.player(THEM).library()[0];
        let hand = game.player(THEM).hand().len();
        step(&mut game, Answer::Attack(vec![(guide, THEM)]));
        resolve(&mut game);
        assert_eq!(game.player(THEM).hand().contains(&top), to_hand, "{theirs}");
        assert_eq!(game.player(THEM).hand().len(), hand + usize::from(to_hand));
    }
}

/// CR 401.4: Impulse looks at the top four, puts the one chosen into my
/// hand and the other three on the bottom in the order I give.
#[test]
fn impulse_takes_one_of_four_and_bottoms_the_rest_in_order() {
    let mut game = deal(
        &[("Island", 30), ("Impulse", 30)],
        &[("Forest", 60)],
        &[("Island", 2), ("Impulse", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Impulse", None);
    let four: Vec<CardId> = game.player(ME).library().iter().take(4).copied().collect();
    let Decision::ChooseAmong { cards, n, .. } = resolve(&mut game) else {
        panic!("a choice of one")
    };
    assert_eq!((cards.clone(), n), (four.clone(), 1));
    assert!(game.clone().step(Answer::Choose(vec![])).is_err());
    let Decision::Arrange { cards, top, .. } = step(&mut game, Answer::Choose(vec![four[2]]))
    else {
        panic!("an order for the rest")
    };
    assert_eq!((cards, top), (vec![four[0], four[1], four[3]], false));
    step(&mut game, Answer::Arrange(vec![four[3], four[0], four[1]]));
    assert!(game.player(ME).hand().contains(&four[2]));
    let library = game.player(ME).library();
    let bottom: Vec<CardId> = library.iter().skip(library.len() - 3).copied().collect();
    assert_eq!(bottom, vec![four[3], four[0], four[1]]);
    assert_eq!(game.bottomed(), 3);
}

/// CR 700.3: Fact or Fiction reveals the top five, the opponent separates
/// them into two piles, either of which may be empty (CR 700.3d), and I
/// put the one I choose into my hand and the other into my graveyard.
/// Each card goes into exactly one pile (CR 700.3a).
#[test]
fn fact_or_fiction_an_opponent_separates_the_five_and_i_take_a_pile() {
    let mut game = deal(
        &[("Island", 30), ("Fact or Fiction", 30)],
        &[("Forest", 60)],
        &[("Island", 4), ("Fact or Fiction", 1)],
    );
    for _ in 0..3 {
        play(&mut game, "Island");
        my_next_main(&mut game);
    }
    play(&mut game, "Island");
    cast(&mut game, "Fact or Fiction", None);
    let five: Vec<CardId> = game.player(ME).library().iter().take(5).copied().collect();
    let Decision::SeparatePiles { player, cards } = resolve(&mut game) else {
        panic!("piles to separate")
    };
    assert_eq!((player, cards), (THEM, five.clone()));
    let mine = in_hand(&game, ME, "Island").unwrap();
    assert!(game.clone().step(Answer::Piles(vec![mine])).is_err());
    assert!(game
        .clone()
        .step(Answer::Piles(vec![five[0], five[0]]))
        .is_err());
    let Decision::ChoosePile { player, piles } = step(&mut game, Answer::Piles(vec![five[3]]))
    else {
        panic!("a pile to choose")
    };
    let rest = vec![five[0], five[1], five[2], five[4]];
    assert_eq!((player, piles.clone()), (ME, [vec![five[3]], rest.clone()]));
    let hand = game.player(ME).hand().len();
    step(&mut game, Answer::Pile(1));
    assert_eq!(game.player(ME).hand().len(), hand + 4);
    assert!(rest.iter().all(|c| game.player(ME).hand().contains(c)));
    assert!(game.player(ME).graveyard().contains(&five[3]));
}

/// CR 401.4: Sleight of Hand looks at the top two, puts the one chosen
/// into my hand and the other on the bottom, no order to give for one.
#[test]
fn sleight_of_hand_takes_one_of_two_and_bottoms_the_other() {
    let mut game = deal(
        &[("Island", 30), ("Sleight of Hand", 30)],
        &[("Forest", 60)],
        &[("Island", 1), ("Sleight of Hand", 1)],
    );
    play(&mut game, "Island");
    cast(&mut game, "Sleight of Hand", None);
    let two: Vec<CardId> = game.player(ME).library().iter().take(2).copied().collect();
    let Decision::ChooseAmong { cards, n, .. } = resolve(&mut game) else {
        panic!("a choice of one")
    };
    assert_eq!((cards, n), (two.clone(), 1));
    step(&mut game, Answer::Choose(vec![two[1]]));
    assert!(game.player(ME).hand().contains(&two[1]));
    assert_eq!(game.player(ME).library().back(), Some(&two[0]));
    assert_eq!(game.bottomed(), 1);
}

/// CR 400.3: Strategic Planning looks at the top three, puts the one
/// chosen into my hand and the other two into my graveyard.
#[test]
fn strategic_planning_takes_one_of_three_and_puts_the_rest_in_the_graveyard() {
    let mut game = deal(
        &[("Island", 30), ("Strategic Planning", 30)],
        &[("Forest", 60)],
        &[("Island", 2), ("Strategic Planning", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Strategic Planning", None);
    let three: Vec<CardId> = game.player(ME).library().iter().take(3).copied().collect();
    let Decision::ChooseAmong { cards, n, .. } = resolve(&mut game) else {
        panic!("a choice of one")
    };
    assert_eq!((cards, n), (three.clone(), 1));
    step(&mut game, Answer::Choose(vec![three[0]]));
    assert!(game.player(ME).hand().contains(&three[0]));
    let graveyard = game.player(ME).graveyard();
    assert!(graveyard.contains(&three[1]) && graveyard.contains(&three[2]));
    assert!(!game.player(ME).library().contains(&three[1]));
    assert_eq!(game.bottomed(), 0);
}

/// CR 103.6, 103.6a, 702.11c, 115.4: after the mulligans, Leyline of
/// Sanctity in my opening hand may begin the game on the battlefield;
/// then I have hexproof, and their Duress can't target me.
#[test]
fn leyline_of_sanctity_begins_on_the_battlefield_and_gives_its_player_hexproof() {
    let mut found = None;
    for seed in 0..200 {
        let game = Game::start(Setup {
            format: Format::Constructed,
            decks: vec![
                deck(&[("Leyline of Sanctity", 20), ("Plains", 40)]),
                deck(&[("Swamp", 40), ("Duress", 20)]),
            ],
            mulligans: false,
            seed,
        })
        .unwrap();
        if named(&game, game.player(THEM).hand(), "Duress") > 0 {
            found = Some(game);
            break;
        }
    }
    let mut game = found.expect("a seed");
    let Decision::OpeningHand { player, cards } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    assert!(!cards.is_empty());
    assert!(game
        .clone()
        .step(Answer::Begin(vec![cards[0], cards[0]]))
        .is_err());
    step(&mut game, Answer::Begin(vec![cards[0]]));
    assert_eq!(game.turn(), 1);
    assert!(creature(&game, "Leyline of Sanctity").is_some());
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    let duress = in_hand(&game, THEM, "Duress").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    assert!(
        !actions.contains(&Action::Cast(duress)),
        "Duress's only legal target is themselves, and it targets an opponent"
    );
}

/// CR 611.3a: Wild Nacatl's "This creature gets +1/+1 as long as you
/// control a Mountain" applies once a Mountain is played, read from its
/// Oracle text.
#[test]
fn wild_nacatl_grows_while_its_controller_controls_a_mountain() {
    let mut game = deal(
        &[("Forest", 20), ("Mountain", 20), ("Wild Nacatl", 20)],
        &[("Forest", 60)],
        &[("Forest", 1), ("Mountain", 1), ("Wild Nacatl", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Wild Nacatl", None);
    resolve(&mut game);
    let cat = creature(&game, "Wild Nacatl").unwrap();
    assert_eq!(pt_of(&game, cat), pt(1, 1));
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    assert_eq!(pt_of(&game, cat), pt(2, 2));
}

/// CR 701.13a, 608.2h: Swords to Plowshares exiles its target, and "its
/// controller gains life equal to its power" reads the creature as it
/// last existed.
#[test]
fn swords_to_plowshares_exiles_and_its_controller_gains_its_power() {
    let mut game = deal_both(
        &[("Plains", 40), ("Swords to Plowshares", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Plains", 1), ("Swords to Plowshares", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    cast(
        &mut game,
        "Swords to Plowshares",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Grizzly Bears").is_none());
    assert_eq!(named(&game, game.exile(), "Grizzly Bears"), 1);
    assert_eq!(game.player(THEM).life(), 22);
}

/// CR 701.6a, 115.5: Counterspell targets a spell on the stack, never
/// itself, and the spell countered goes to its owner's graveyard unresolved.
#[test]
fn counterspell_counters_a_spell_on_the_stack() {
    let mut game = deal_both(
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Island", 40), ("Counterspell", 20)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
        &[("Island", 2), ("Counterspell", 1)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let before = named(&game, game.player(ME).graveyard(), "Grizzly Bears");
    cast(&mut game, "Grizzly Bears", None);
    let bears = game.stack().iter().find_map(|o| match o {
        StackObject::Spell { card, .. } => Some(*card),
        _ => None,
    });
    step(&mut game, Answer::Act(Action::Pass));
    let counter = in_hand(&game, THEM, "Counterspell").unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Cast(counter)))
    else {
        panic!("Counterspell's target")
    };
    assert_eq!(slots, vec![vec![Target::Spell(bears.unwrap())]]);
    let mut d = step(
        &mut game,
        Answer::Targets(vec![Target::Spell(bears.unwrap())]),
    );
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert!(game.stack().is_empty());
    assert!(creature(&game, "Grizzly Bears").is_none());
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Grizzly Bears"),
        before + 1
    );
}

/// CR 700.4, 603.6c, 603.10a: Festering Goblin's "When this creature
/// dies, target creature gets -1/-1 until end of turn" triggers though it
/// is gone, looking back at it as it last existed: Bolted, it shrinks my
/// other Festering Goblin, which dies too.
#[test]
fn festering_goblin_triggers_as_it_dies() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Festering Goblin", 20)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Swamp", 2), ("Festering Goblin", 2)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Festering Goblin", None);
    resolve(&mut game);
    let first = creature(&game, "Festering Goblin").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Festering Goblin", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(first)]),
    );
    let Decision::Targets { player, slots, .. } = resolve(&mut game) else {
        panic!("the dies trigger's target")
    };
    assert_eq!(player, ME);
    let second = creature(&game, "Festering Goblin").unwrap();
    assert_eq!(slots, vec![vec![Target::Object(second)]]);
    step(&mut game, Answer::Targets(vec![Target::Object(second)]));
    resolve(&mut game);
    assert!(creature(&game, "Festering Goblin").is_none());
}

/// CR 608.2d, 701.23a, 701.24a: Path to Exile exiles its target, and its
/// controller, not the caster, may search their library for a basic land
/// card, put it onto the battlefield tapped, and shuffle.
#[test]
fn path_to_exile_lets_the_creature_s_controller_search_for_a_basic_land() {
    let mut game = deal_both(
        &[("Plains", 40), ("Path to Exile", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Plains", 1), ("Path to Exile", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    cast(
        &mut game,
        "Path to Exile",
        Some(vec![Target::Object(bears)]),
    );
    let Decision::May { player, .. } = resolve(&mut game) else {
        panic!("their may")
    };
    assert_eq!(player, THEM);
    assert_eq!(named(&game, game.exile(), "Grizzly Bears"), 1);
    let Decision::Search { player, known, .. } = step(&mut game, Answer::May(true)) else {
        panic!("their search")
    };
    assert_eq!(player, THEM);
    let lands = game.permanents().len();
    step(&mut game, Answer::Find(Found::Card(known[0])));
    assert_eq!(game.permanents().len(), lands + 1);
    let (_, forest) = game
        .permanents()
        .iter()
        .find(|(_, p)| p.card == known[0])
        .unwrap();
    assert!(forest.tapped);
    assert_eq!(
        game.characteristics()
            .values()
            .filter(|c| c.controller == THEM)
            .count(),
        3
    );
}

/// CR 111.1–111.4, 111.7, 704.5d: Khalni Garden's "create a 0/1 green
/// Plant creature token" makes a token its controller owns, named Plant
/// Token; Bolted, it is put into the graveyard and ceases to exist there.
#[test]
fn khalni_garden_makes_a_plant_token_that_ceases_to_exist_off_the_battlefield() {
    let mut game = deal_both(
        &[("Khalni Garden", 30), ("Forest", 30)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Khalni Garden", 1)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Khalni Garden");
    resolve(&mut game);
    let plant = creature(&game, "Plant Token").expect("a Plant token");
    let chars = &game.characteristics()[&plant];
    assert_eq!(chars.pt, Some(pt(0, 1)));
    assert!(chars
        .colors
        .contains(&chancellor_of_the_spires::model::Color::Green));
    assert_eq!(chars.controller, ME);
    let graveyard = game.player(ME).graveyard().len();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(plant)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Plant Token").is_none());
    assert_eq!(game.player(ME).graveyard().len(), graveyard);
    assert_eq!(game.created(), 0, "a new turn");
}

/// CR 702.16b, 702.16e, 702.16f: Silver Knight's protection from red. A
/// red spell can't target it, a red creature can't block it, and the
/// damage a red creature it blocks would deal it is prevented.
#[test]
fn protection_from_red_stops_targets_blocks_and_damage() {
    let mut game = deal_both(
        &[("Plains", 40), ("Silver Knight", 20)],
        &[("Mountain", 40), ("Hill Giant", 10), ("Lightning Bolt", 10)],
        &[("Plains", 2), ("Silver Knight", 1)],
        &[("Mountain", 4), ("Hill Giant", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Silver Knight", None);
    resolve(&mut game);
    let knight = creature(&game, "Silver Knight").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    let bolt = in_hand(&game, THEM, "Lightning Bolt").unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Cast(bolt))) else {
        panic!("Bolt targets")
    };
    assert!(!slots[0].contains(&Target::Object(knight)));
    assert!(slots[0].contains(&Target::Player(ME)));
    let mut d = step(&mut game, Answer::Targets(vec![Target::Player(ME)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 17);
    for _ in 0..2 {
        pass_until(&mut game, THEM, Step::Upkeep);
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
    }
    cast_as(&mut game, THEM, "Hill Giant", None);
    resolve(&mut game);
    let giant = creature(&game, "Hill Giant").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(knight, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(game.step(Answer::Block(vec![(giant, knight)])).is_err());
    step(&mut game, Answer::Block(vec![]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    // Until it untaps in my untap step.
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(giant, ME)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(knight, giant)]));
    while game.step_now() < Step::EndOfCombat {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert_eq!(game.permanents()[&knight].damage, 0, "prevented");
    assert_eq!(game.permanents()[&giant].damage, 2, "first strike");
}

/// What casting this card would cost now, the cast taken back (CR 733.1).
fn owed_for(game: &mut Game, p: PlayerId, name: &str) -> String {
    let c = in_hand(game, p, name).expect("in hand");
    let mut d = step(game, Answer::Act(Action::Cast(c)));
    if let Decision::Targets { slots, .. } = &d {
        let t = slots.iter().map(|s| s[0]).collect();
        d = step(game, Answer::Targets(t));
    }
    let Decision::Pay { owed, .. } = d else {
        panic!("{d:?}")
    };
    step(game, Answer::Pay(Payment::Cancel));
    owed.to_string()
}

/// CR 601.2f, 118.7a: Goblin Warchief's "Goblin spells you cast cost {1}
/// less" takes from the generic component only, and Thalia's
/// "Noncreature spells cost {1} more" taxes my spells as hers.
#[test]
fn cost_changes_add_and_take_generic_mana() {
    let mut game = deal_both(
        &[
            ("Mountain", 30),
            ("Goblin Warchief", 10),
            ("Goblin Piker", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Plains", 40), ("Thalia, Guardian of Thraben", 20)],
        &[
            ("Mountain", 3),
            ("Goblin Warchief", 2),
            ("Goblin Piker", 1),
            ("Lightning Bolt", 1),
        ],
        &[("Plains", 2), ("Thalia, Guardian of Thraben", 1)],
    );
    assert_eq!(owed_for(&mut game, ME, "Lightning Bolt"), "{R}");
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    assert_eq!(owed_for(&mut game, ME, "Goblin Piker"), "{1}{R}");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Thalia, Guardian of Thraben", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    assert_eq!(owed_for(&mut game, ME, "Lightning Bolt"), "{1}{R}");
    cast(&mut game, "Goblin Warchief", None);
    resolve(&mut game);
    assert_eq!(owed_for(&mut game, ME, "Goblin Piker"), "{R}");
    assert_eq!(owed_for(&mut game, ME, "Goblin Warchief"), "{R}{R}");
    assert_eq!(owed_for(&mut game, ME, "Lightning Bolt"), "{1}{R}");
}

/// CR 608.2h, 506.4: Goblin Piledriver's attack trigger counts the other
/// attacking Goblins as it resolves, +2/+0 for each.
#[test]
fn goblin_piledriver_grows_for_each_other_attacking_goblin() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Goblin Piledriver", 15),
            ("Goblin Piker", 15),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 3),
            ("Goblin Piledriver", 1),
            ("Goblin Piker", 1),
        ],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Piledriver", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Piker", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let driver = creature(&game, "Goblin Piledriver").unwrap();
    let piker = creature(&game, "Goblin Piker").unwrap();
    to_attackers(&mut game);
    step(
        &mut game,
        Answer::Attack(vec![(driver, THEM), (piker, THEM)]),
    );
    resolve(&mut game);
    assert_eq!(pt_of(&game, driver), pt(3, 2));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 15);
    my_next_main(&mut game);
    assert_eq!(pt_of(&game, driver), pt(1, 2), "until end of turn");
}

/// Void (CR 207.2c): Plasma Bolt deals 2 damage, or 3 instead once a
/// nonland permanent has left the battlefield this turn, Mogg Fanatic
/// sacrificed (CR 701.21a); a land played doesn't count, nor does the
/// turn before.
#[test]
fn plasma_bolt_deals_three_once_a_nonland_permanent_left_this_turn() {
    let mut game = deal(
        &[("Mountain", 20), ("Plasma Bolt", 20), ("Mogg Fanatic", 20)],
        &[("Forest", 60)],
        &[("Mountain", 3), ("Plasma Bolt", 2), ("Mogg Fanatic", 2)],
    );
    let sacrifice = |game: &mut Game| {
        cast(game, "Mogg Fanatic", None);
        resolve(game);
        let fanatic = creature(game, "Mogg Fanatic").unwrap();
        activate(game, fanatic);
        step(game, Answer::Targets(vec![Target::Player(THEM)]));
        resolve(game);
    };
    play(&mut game, "Mountain");
    sacrifice(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Plasma Bolt", Some(vec![Target::Player(THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 17, "the Fanatic left last turn");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    sacrifice(&mut game);
    assert_eq!(game.player(THEM).life(), 16);
    cast(&mut game, "Plasma Bolt", Some(vec![Target::Player(THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 13, "the Fanatic left this turn");
}

/// Void counts a nonland permanent only: a land that left the
/// battlefield this turn, Evolving Wilds sacrificed for its search (CR
/// 701.21a), leaves Plasma Bolt at 2 damage.
#[test]
fn plasma_bolt_deals_two_when_only_a_land_left_this_turn() {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Evolving Wilds", 20),
            ("Plasma Bolt", 20),
        ],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Evolving Wilds", 1), ("Plasma Bolt", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Evolving Wilds");
    let wilds = creature(&game, "Evolving Wilds").expect("on the battlefield");
    activate(&mut game, wilds);
    assert!(matches!(resolve(&mut game), Decision::Search { .. }));
    step(&mut game, Answer::Find(Found::Nothing));
    assert!(creature(&game, "Evolving Wilds").is_none(), "sacrificed");
    cast(&mut game, "Plasma Bolt", Some(vec![Target::Player(THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 18, "only a land left");
}

/// Void's "or a spell was warped this turn" never holds in a game the
/// engine runs, because it refuses every card with warp (CR 702.185c), so
/// Plasma Bolt's lowering reads only the other half.
#[test]
fn a_warp_card_is_refused() {
    // A vanilla creature but for warp, so nothing else refuses it first.
    let warp = CardText {
        oracle: Oracle::OneFace("Warp {R}".into()),
        ..card("Raging Goblin")
    };
    let (refused, _) = Game::reads(&warp);
    assert_eq!(refused.expect("refused").node, "keyword warp");
}

/// CR 102.1, 603.2b: "that player" of a step trigger is the player whose
/// turn it is only in a step of each player's or each opponent's, and only
/// where the instructions name no player for each of several, who "that
/// player" is there. Both of those refuse it by name, and the same
/// instruction in a step of each player's runs.
#[test]
fn that_player_of_a_step_is_refused_where_it_could_be_another() {
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        type_line: "Enchantment".into(),
        pt: None,
        ..card("Bottomless Pit")
    };
    for text in [
        "At the beginning of each player's upkeep, each opponent loses 1 life unless that player pays {1}.",
        "At the beginning of your upkeep, that player discards a card at random.",
    ] {
        let (refused, _) = Game::reads(&with(text));
        assert_eq!(refused.expect(text).node, "Player::That", "{text}");
    }
    let (refused, _) = Game::reads(&with(
        "At the beginning of each player's upkeep, that player discards a card at random.",
    ));
    assert!(refused.is_none(), "{refused:?}");
}

/// My first activated ability `source` offers, activated.
fn activate(game: &mut Game, source: chancellor_of_the_spires::model::ObjectId) -> Decision {
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let a = actions
        .iter()
        .find(|a| matches!(a, Action::Activate(x) if x.source == source))
        .copied()
        .expect("offered");
    step(game, Answer::Act(a))
}

/// CR 406.3, 607.2a, 602.2b, 701.9a: Bomat Courier's "Whenever this
/// creature attacks, exile the top card of your library face down" and
/// "{R}, Discard your hand, Sacrifice this creature: Put all cards exiled
/// with this creature into their owners' hands". Each Courier has its own
/// cache: the one that never attacked returns nothing, and my hand
/// discarded for it leaves the other's card in exile. The one that
/// attacked returns its card to my hand after its cost discards the rest.
#[test]
fn bomat_courier_returns_only_the_cards_it_exiled_face_down() {
    let mut game = deal(
        &[("Mountain", 30), ("Bomat Courier", 30)],
        &[("Forest", 60)],
        &[("Mountain", 2), ("Bomat Courier", 2)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Bomat Courier", None);
    resolve(&mut game);
    let first = creature(&game, "Bomat Courier").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Bomat Courier", None);
    resolve(&mut game);
    let second = game
        .permanents()
        .iter()
        .find(|(id, p)| {
            **id != first && game.card(p.card).is_some_and(|t| t.name == "Bomat Courier")
        })
        .map(|(id, _)| *id)
        .unwrap();
    let top = game.player(ME).library()[0];
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(first, THEM)]));
    resolve(&mut game);
    assert!(game.exiled_face_down(top), "exiled face down");
    assert!(!game.player(ME).library().contains(&top));
    through_combat(&mut game);

    let hand = game.player(ME).hand().clone();
    assert!(!hand.is_empty());
    let d = activate(&mut game, second);
    pay_all(&mut game, d);
    resolve(&mut game);
    assert!(game.exiled_face_down(top), "the other Courier's card stays");
    assert!(game.player(ME).hand().is_empty(), "my hand discarded");
    for c in &hand {
        assert!(game.player(ME).graveyard().contains(c));
    }

    my_next_main(&mut game);
    for c in game.player(ME).hand().clone() {
        let t = game.card(c).unwrap().name.clone();
        if t == "Mountain" {
            step(&mut game, Answer::Act(Action::PlayLand(c)));
            break;
        }
    }
    let d = activate(&mut game, first);
    pay_all(&mut game, d);
    resolve(&mut game);
    assert!(!game.exile().contains(&top));
    assert_eq!(
        game.player(ME).hand().iter().collect::<Vec<_>>(),
        vec![&top]
    );
    assert!(creature(&game, "Bomat Courier").is_none());
}

/// CR 601.2c, 601.2h: the engine discards a hand paid as a cost before
/// the ability's targets are chosen, so one beside a target card in a
/// graveyard would offer the cards just discarded: refused by name.
#[test]
fn a_hand_discarded_beside_a_graveyard_target_is_refused() {
    let game = deal(
        &[("Mountain", 30), ("Hand Dump Raiser", 30)],
        &[("Forest", 60)],
        &[("Hand Dump Raiser", 1)],
    );
    let c = in_hand(&game, ME, "Hand Dump Raiser").unwrap();
    assert_eq!(
        game.activation_refusal(c).expect("refused").node,
        "an activation cost moving cards to a graveyard beside a target card in a graveyard"
    );
}

/// CR 607.2a: "cards exiled with this" reads the cards an object's own
/// abilities exiled, and a spell resolving is no such object: refused by
/// name as it resolves rather than returning nothing.
#[test]
fn cards_exiled_with_a_spell_are_refused() {
    let mut game = deal(
        &[("Mountain", 30), ("Courier's Recall", 30)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Courier's Recall", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Courier's Recall", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(refusal.node, "ExiledWithToHands with no object")
        }
        other => panic!("{other:?}"),
    }
}

/// CR 602.2b, 601.2c, 701.21a: Mogg Fanatic's "Sacrifice this creature:
/// It deals 1 damage to any target" chooses its target as it is
/// activated, and deals the damage as it last existed.
#[test]
fn mogg_fanatic_sacrifices_itself_to_deal_one_damage_to_a_target() {
    let mut game = deal(
        &[("Mountain", 40), ("Mogg Fanatic", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Mogg Fanatic", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Mogg Fanatic", None);
    resolve(&mut game);
    let fanatic = creature(&game, "Mogg Fanatic").unwrap();
    let Decision::Targets { slots, .. } = activate(&mut game, fanatic) else {
        panic!("a target")
    };
    assert!(slots[0].contains(&Target::Player(THEM)));
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    assert!(
        !game.permanents().contains_key(&fanatic),
        "sacrificed as a cost"
    );
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
}

/// CR 602.2b, 601.2c, 601.2h: Wasteland's "{T}, Sacrifice this land:
/// Destroy target nonbasic land." chooses its target before its cost is
/// paid, so the Wasteland is still on the battlefield, untapped, and can
/// target itself; paid, it is gone, and the ability does nothing as it
/// resolves (CR 608.2b).
#[test]
fn wasteland_can_target_itself_as_its_costs_come_after_its_targets() {
    let mut game = deal(
        &[("Wasteland", 1), ("Mountain", 59)],
        &[("Forest", 60)],
        &[("Wasteland", 1)],
    );
    play(&mut game, "Wasteland");
    let wasteland = creature(&game, "Wasteland").expect("on the battlefield");
    let Decision::Targets { slots, .. } = activate(&mut game, wasteland) else {
        panic!("a target: {:?}", game.decision())
    };
    assert!(slots[0].contains(&Target::Object(wasteland)), "itself");
    assert!(
        game.permanents().contains_key(&wasteland) && !game.permanents()[&wasteland].tapped,
        "nothing paid yet"
    );
    step(&mut game, Answer::Targets(vec![Target::Object(wasteland)]));
    assert!(
        !game.permanents().contains_key(&wasteland),
        "sacrificed as a cost"
    );
    resolve(&mut game);
    assert_eq!(game.player(ME).graveyard().len(), 1);
}

/// CR 602.2b, 601.2h, 701.21a: Siege-Gang Commander's "{1}{R}, Sacrifice
/// a Goblin: It deals 2 damage to any target" takes its target, then its
/// mana, then a Goblin of its controller's, itself one of them; with no
/// Goblin left it can't be activated.
#[test]
fn siege_gang_commander_sacrifices_a_goblin_for_two_damage() {
    let mut game = deal(
        &[("Mountain", 56), ("Siege-Gang Commander", 4)],
        &[("Forest", 60)],
        &[("Mountain", 6), ("Siege-Gang Commander", 1)],
    );
    play(&mut game, "Mountain");
    for _ in 0..4 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    cast(&mut game, "Siege-Gang Commander", None);
    resolve(&mut game);
    resolve(&mut game);
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    let sgc = creature(&game, "Siege-Gang Commander").unwrap();
    let goblins: Vec<_> = game
        .characteristics()
        .iter()
        .filter(|(_, c)| c.controller == ME && c.is(CardType::Creature))
        .map(|(o, _)| *o)
        .collect();
    assert_eq!(goblins.len(), 4, "itself and three tokens");
    let Decision::Targets { .. } = activate(&mut game, sgc) else {
        panic!("a target: {:?}", game.decision())
    };
    let mut d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    let Decision::Sacrifice { count, legal, .. } = d else {
        panic!("a sacrifice: {d:?}")
    };
    assert_eq!(count, 1);
    assert_eq!(
        legal
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>(),
        goblins.iter().copied().collect(),
        "any Goblin of mine, itself too"
    );
    assert!(
        game.clone().step(Answer::Sacrifice(vec![])).is_err(),
        "one Goblin, not none"
    );
    step(&mut game, Answer::Sacrifice(vec![sgc]));
    assert!(
        !game.permanents().contains_key(&sgc),
        "sacrificed as a cost"
    );
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 18, "as it last existed");
}

/// Whether an ability of `source` is offered now.
fn offers_activation(game: &Game, source: chancellor_of_the_spires::model::ObjectId) -> bool {
    matches!(game.decision(), Decision::Priority { actions, .. }
        if actions.iter().any(|a| matches!(a, Action::Activate(x) if x.source == source)))
}

/// CR 602.5d, 602.2b, 601.2h, 110.2a: Recurring Nightmare's "Sacrifice a
/// creature, Return this enchantment to its owner's hand: Return target
/// creature card from your graveyard to the battlefield. Activate only as
/// a sorcery": not on their turn, its target only a creature card in my
/// graveyard, and as it is activated it goes back to my hand and a
/// creature of mine is sacrificed; the card returns under my control.
#[test]
fn recurring_nightmare_trades_a_creature_for_one_in_my_graveyard() {
    let mut game = deal_both(
        &[
            ("Swamp", 30),
            ("Child of Night", 15),
            ("Recurring Nightmare", 15),
        ],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[
            ("Swamp", 4),
            ("Child of Night", 2),
            ("Recurring Nightmare", 1),
        ],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let first = in_hand(&game, ME, "Child of Night").expect("dealt");
    cast_card(&mut game, first, None);
    resolve(&mut game);
    let on = creature(&game, "Child of Night").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(on)]),
    );
    resolve(&mut game);
    assert!(game.player(ME).graveyard().contains(&first));
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    let nightmare_card = in_hand(&game, ME, "Recurring Nightmare").expect("dealt");
    cast(&mut game, "Recurring Nightmare", None);
    resolve(&mut game);
    let nightmare = creature(&game, "Recurring Nightmare").expect("entered");
    assert!(
        !offers_activation(&game, nightmare),
        "no creature to sacrifice"
    );
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let second = in_hand(&game, ME, "Child of Night").expect("dealt");
    cast_card(&mut game, second, None);
    resolve(&mut game);
    let fodder = creature(&game, "Child of Night").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    step(&mut game, Answer::Act(Action::Pass));
    assert!(
        matches!(game.decision(), Decision::Priority { player: ME, .. }),
        "{:?}",
        game.decision()
    );
    assert!(
        !offers_activation(&game, nightmare),
        "only as a sorcery, so not on their turn"
    );
    pass_until(&mut game, ME, Step::PrecombatMain);
    let Decision::Targets { slots, .. } = activate(&mut game, nightmare) else {
        panic!("a target: {:?}", game.decision())
    };
    assert_eq!(
        slots[0],
        vec![Target::Card(first)],
        "a creature card of mine"
    );
    let d = step(&mut game, Answer::Targets(vec![Target::Card(first)]));
    assert!(
        game.player(ME).hand().contains(&nightmare_card),
        "returned as a cost"
    );
    let Decision::Sacrifice { legal, .. } = d else {
        panic!("a sacrifice: {d:?}")
    };
    assert_eq!(legal, vec![fodder]);
    step(&mut game, Answer::Sacrifice(vec![fodder]));
    assert!(game.player(ME).graveyard().contains(&second));
    resolve(&mut game);
    assert!(!game.player(ME).graveyard().contains(&first));
    assert_eq!(
        game.characteristics()[&creature_of(&game, first)].controller,
        ME
    );
}

/// CR 113.6m: Summoned Dromedary's "{1}{W}: Return this card from your
/// graveyard to your hand. Activate only as a sorcery." functions only in
/// its graveyard, where the engine offers it, so the card isn't refused.
/// And CR 601.2c, 601.2h: Priest of Fell Rites's
/// "Sacrifice this creature: Return target creature card from your
/// graveyard …" chooses its target before the Priest is in the
/// graveyard, which the engine, sacrificing first, can't, so it refuses.
#[test]
fn activated_abilities_whose_source_moves_out_of_order_are_refused() {
    let priest = CardText {
        oracle: Oracle::OneFace(
            "{T}, Pay 3 life, Sacrifice this creature: Return target creature card from \
             your graveyard to the battlefield. Activate only as a sorcery."
                .into(),
        ),
        ..card("Priest of Fell Rites")
    };
    let game = Game::start(Setup {
        format: Format::Constructed,
        decks: vec![
            DeckCards {
                hidden: 0,
                companion: None,
                commander: Vec::new(),
                library: (0..30)
                    .flat_map(|_| [card("Summoned Dromedary"), priest.clone()])
                    .collect(),
            },
            deck(&[("Island", 60)]),
        ],
        mulligans: false,
        seed: 0,
    })
    .unwrap();
    let refusal = |name: &str| {
        let c = game
            .player(ME)
            .library()
            .iter()
            .chain(game.player(ME).hand().iter())
            .copied()
            .find(|c| game.card(*c).is_some_and(|t| t.name == name))
            .expect("dealt");
        game.activation_refusal(c)
    };
    let node = |name: &str| refusal(name).expect("refused").node;
    assert!(refusal("Summoned Dromedary").is_none());
    assert_eq!(
        node("Priest of Fell Rites"),
        "an activation cost moving cards to a graveyard beside a target card in a graveyard"
    );
}

/// CR 118.3, 601.2h: under Opalescence Recurring Nightmare is a creature,
/// but it returns to my hand as part of the cost, so it can't also be the
/// creature sacrificed: with no other creature it isn't offered.
#[test]
fn recurring_nightmare_cant_sacrifice_itself_under_opalescence() {
    let mut game = deal_both(
        &[
            ("Swamp", 20),
            ("Plains", 20),
            ("Child of Night", 7),
            ("Opalescence", 7),
            ("Recurring Nightmare", 6),
        ],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[
            ("Swamp", 2),
            ("Plains", 2),
            ("Child of Night", 1),
            ("Opalescence", 1),
            ("Recurring Nightmare", 1),
        ],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Child of Night", None);
    resolve(&mut game);
    let on = creature(&game, "Child of Night").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(on)]),
    );
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Opalescence", None);
    resolve(&mut game);
    my_next_main(&mut game);
    cast(&mut game, "Recurring Nightmare", None);
    resolve(&mut game);
    let nightmare = creature(&game, "Recurring Nightmare").expect("entered");
    assert!(
        game.characteristics()[&nightmare].is(CardType::Creature),
        "a creature under Opalescence"
    );
    assert!(
        !offers_activation(&game, nightmare),
        "nothing else to sacrifice"
    );
}

/// CR 303.4f: an Aura put onto the battlefield from a graveyard is
/// attached as it enters to what its controller chooses, which isn't
/// asked, so "return target enchantment card from your graveyard to the
/// battlefield" refuses when its target is Holy Strength.
#[test]
fn an_aura_returned_from_a_graveyard_is_refused() {
    let unearth = CardText {
        name: "Enchantment Recall".into(),
        oracle: Oracle::OneFace(
            "Return target enchantment card from your graveyard to the battlefield.".into(),
        ),
        ..card("Zombify")
    };
    let mine = |seed| {
        let mut library = Vec::new();
        for (c, k) in [
            (card("Swamp"), 20),
            (card("Plains"), 20),
            (card("Child of Night"), 7),
            (card("Holy Strength"), 7),
            (unearth.clone(), 6),
        ] {
            library.extend((0..k).map(|_| c.clone()));
        }
        Game::start(Setup {
            format: Format::Constructed,
            decks: vec![
                DeckCards {
                    hidden: 0,
                    companion: None,
                    commander: Vec::new(),
                    library,
                },
                deck(&[("Mountain", 30), ("Lightning Bolt", 30)]),
            ],
            mulligans: false,
            seed,
        })
        .unwrap()
    };
    let mut game = (0..500)
        .map(mine)
        .find(|g| {
            [
                ("Swamp", 2),
                ("Plains", 2),
                ("Child of Night", 1),
                ("Holy Strength", 1),
                ("Enchantment Recall", 1),
            ]
            .iter()
            .all(|(n, k)| named(g, g.player(ME).hand(), n) >= *k)
                && named(g, g.player(THEM).hand(), "Mountain") >= 1
                && named(g, g.player(THEM).hand(), "Lightning Bolt") >= 1
        })
        .expect("a seed deals them");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Child of Night", None);
    resolve(&mut game);
    let child = creature(&game, "Child of Night").expect("entered");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let aura = in_hand(&game, ME, "Holy Strength").expect("dealt");
    cast(
        &mut game,
        "Holy Strength",
        Some(vec![Target::Object(child)]),
    );
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(child)]),
    );
    resolve(&mut game);
    assert!(game.player(ME).graveyard().contains(&aura), "gone with it");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    cast(
        &mut game,
        "Enchantment Recall",
        Some(vec![Target::Card(aura)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Holy Strength");
            assert_eq!(refusal.node, "FromGraveyardToBattlefield of an Aura");
        }
        other => panic!("{other:?}"),
    }
}

/// The permanent a card is on the battlefield as.
fn creature_of(game: &Game, c: CardId) -> chancellor_of_the_spires::model::ObjectId {
    game.permanents()
        .iter()
        .find(|(_, p)| p.card == c)
        .map(|(id, _)| *id)
        .expect("on the battlefield")
}

/// CR 601.2h, 733.1: paying Siege-Gang Commander's {1}{R} with Skirk
/// Prospector's "Sacrifice a Goblin: Add {R}", the Prospector can't
/// sacrifice the last Goblin the ability's own cost needs, which would
/// leave that cost unpaid and the activation reversed.
#[test]
fn a_mana_ability_cant_sacrifice_what_the_cost_still_needs() {
    let mut game = deal(
        &[
            ("Mountain", 52),
            ("Siege-Gang Commander", 4),
            ("Skirk Prospector", 4),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 5),
            ("Siege-Gang Commander", 1),
            ("Skirk Prospector", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Skirk Prospector", None);
    resolve(&mut game);
    // Five for the Commander, one for the ability's {1}.
    for _ in 0..5 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    // Paid with Mountains, not the Prospector.
    let c = in_hand(&game, ME, "Siege-Gang Commander").unwrap();
    let mut d = step(&mut game, Answer::Act(Action::Cast(c)));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| matches!(a, Payment::Mana(m) if m.sacrifices.is_none()))
            })
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    // Its enters trigger waits on the stack: no tokens yet.
    let sgc = creature(&game, "Siege-Gang Commander").unwrap();
    let skirk = creature(&game, "Skirk Prospector").unwrap();
    let Decision::Targets { .. } = activate(&mut game, sgc) else {
        panic!("a target: {:?}", game.decision())
    };
    let d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    let Decision::Pay { actions, .. } = d else {
        panic!("{d:?}")
    };
    let skirk_sacrificing = |actions: &[Payment], o| {
        actions
            .iter()
            .find(|a| matches!(a, Payment::Mana(m) if m.source == skirk && m.sacrifices == Some(o)))
            .copied()
    };
    let first = skirk_sacrificing(&actions, sgc).expect("two Goblins: one may go for mana");
    let Decision::Pay { actions, .. } = step(&mut game, Answer::Pay(first)) else {
        panic!("{:?}", game.decision())
    };
    assert!(
        skirk_sacrificing(&actions, skirk).is_none(),
        "the last Goblin is the cost's"
    );
    let mut d = game.decision();
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| matches!(a, Payment::Mana(m) if m.sacrifices.is_none()))
            })
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    let Decision::Sacrifice { legal, .. } = d else {
        panic!("a sacrifice: {d:?}")
    };
    assert_eq!(legal, vec![skirk]);
}

/// CR 602.2b, 701.21a: Ravenous Baloth's "Sacrifice a Beast: You gain 4
/// life", with no mana or target, asks for the Beast straight away.
#[test]
fn ravenous_baloth_sacrifices_a_beast_for_four_life() {
    let mut game = deal(
        &[("Forest", 40), ("Ravenous Baloth", 20)],
        &[("Forest", 60)],
        &[("Forest", 4), ("Ravenous Baloth", 1)],
    );
    play(&mut game, "Forest");
    for _ in 0..3 {
        my_next_main(&mut game);
        play(&mut game, "Forest");
    }
    cast(&mut game, "Ravenous Baloth", None);
    resolve(&mut game);
    let baloth = creature(&game, "Ravenous Baloth").unwrap();
    let Decision::Sacrifice { count, legal, .. } = activate(&mut game, baloth) else {
        panic!("a sacrifice: {:?}", game.decision())
    };
    assert_eq!((count, legal), (1, vec![baloth]));
    step(&mut game, Answer::Sacrifice(vec![baloth]));
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 24);
}

/// CR 602.2b, 118.3: Triskelion enters with three +1/+1 counters (CR
/// 614.1c), and "Remove a +1/+1 counter from this creature: It deals 1
/// damage to any target" takes one off as each activation is paid, once
/// its target is chosen; with none left it can't be activated.
#[test]
fn triskelion_removes_a_counter_for_each_damage() {
    use chancellor_of_the_spires::model::Counter;
    let mut game = deal(
        &[("Mountain", 40), ("Triskelion", 20)],
        &[("Forest", 60)],
        &[("Mountain", 6), ("Triskelion", 1)],
    );
    play(&mut game, "Mountain");
    for _ in 0..5 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    cast(&mut game, "Triskelion", None);
    resolve(&mut game);
    let trisk = creature(&game, "Triskelion").unwrap();
    assert_eq!(game.counters_on(trisk, &Counter::PlusOne), 3);
    for left in [2, 1, 0] {
        let Decision::Targets { .. } = activate(&mut game, trisk) else {
            panic!("a target: {:?}", game.decision())
        };
        assert_eq!(
            game.counters_on(trisk, &Counter::PlusOne),
            left + 1,
            "paid after its target is chosen (CR 601.2c, 601.2h)"
        );
        step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
        assert_eq!(game.counters_on(trisk, &Counter::PlusOne), left, "paid");
        resolve(&mut game);
    }
    assert_eq!(game.player(THEM).life(), 17);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(
        !actions
            .iter()
            .any(|a| matches!(a, Action::Activate(x) if x.source == trisk)),
        "no counter left to remove"
    );
}

/// CR 702.193a, 702.193b: Quicksilver's power-up costs {4}{R} less its
/// {R} the turn it entered, so {4}; its "+1/+1 counter and a double
/// strike counter" give it double strike (CR 122.1b, 613.1f), and it is
/// activated only once.
#[test]
fn quicksilver_powers_up_once_for_less_the_turn_it_entered() {
    use chancellor_of_the_spires::model::{Counter, Keyword};
    let mut game = deal(
        &[("Mountain", 40), ("Quicksilver, Brash Blur", 20)],
        &[("Forest", 60)],
        &[("Mountain", 5), ("Quicksilver, Brash Blur", 1)],
    );
    play(&mut game, "Mountain");
    for _ in 0..4 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    cast(&mut game, "Quicksilver, Brash Blur", None);
    resolve(&mut game);
    let qs = creature(&game, "Quicksilver, Brash Blur").unwrap();
    let mut d = activate(&mut game, qs);
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!((owed.generic, owed.shards.len()), (4, 0), "{owed:?}");
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(game.counters_on(qs, &Counter::PlusOne), 1);
    assert_eq!(
        game.counters_on(qs, &Counter::Keyword(Keyword::DoubleStrike)),
        1
    );
    let chars = &game.characteristics()[&qs];
    assert!(chars.has(Keyword::DoubleStrike));
    assert_eq!((pt_of(&game, qs).power, pt_of(&game, qs).toughness), (2, 2));
    my_next_main(&mut game);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(
        !actions
            .iter()
            .any(|a| matches!(a, Action::Activate(x) if x.source == qs)),
        "only once"
    );
}

/// CR 602.2b, 601.2g–h, 701.26a: Rishadan Port's "{1}, {T}: Tap target
/// land" has its target chosen, then its {1} paid from another land.
#[test]
fn rishadan_port_pays_one_to_tap_a_land() {
    let mut game = deal_both(
        &[("Rishadan Port", 20), ("Mountain", 40)],
        &[("Forest", 60)],
        &[("Rishadan Port", 1), ("Mountain", 1)],
        &[("Forest", 1)],
    );
    play(&mut game, "Rishadan Port");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    let port = creature(&game, "Rishadan Port").unwrap();
    let forest = creature(&game, "Forest").unwrap();
    let Decision::Targets { slots, .. } = activate(&mut game, port) else {
        panic!("a target")
    };
    assert!(slots[0].contains(&Target::Object(forest)));
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(forest)]));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(owed.to_string(), "{1}");
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    assert!(game.permanents()[&port].tapped);
    resolve(&mut game);
    assert!(game.permanents()[&forest].tapped);
}

/// CR 205.1b, 613.4b, 514.2: Mishra's Factory becomes a 2/2 Assembly-
/// Worker artifact creature until end of turn, still a land.
#[test]
fn mishras_factory_becomes_a_creature_that_is_still_a_land_until_end_of_turn() {
    use chancellor_of_the_spires::model::CardType;
    let mut game = deal(
        &[("Mishra's Factory", 20), ("Mountain", 40)],
        &[("Forest", 60)],
        &[("Mishra's Factory", 1), ("Mountain", 1)],
    );
    play(&mut game, "Mishra's Factory");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let factory = creature(&game, "Mishra's Factory").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    let becomes = actions
        .iter()
        .find(|a| matches!(a, Action::Activate(x) if x.source == factory))
        .copied()
        .expect("{1}: becomes a creature");
    let mut d = step(&mut game, Answer::Act(becomes));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| matches!(a, Payment::Mana(m) if m.source != factory))
            })
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    let now = &game.characteristics()[&factory];
    assert!(now.is(CardType::Land) && now.is(CardType::Artifact) && now.is(CardType::Creature));
    assert_eq!(now.pt, Some(pt(2, 2)));
    let (can, _) = to_attackers(&mut game);
    assert!(can.contains(&factory), "a land since my turn began");
    step(&mut game, Answer::Attack(vec![(factory, THEM)]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    pass_until(&mut game, THEM, Step::Upkeep);
    let now = &game.characteristics()[&factory];
    assert!(!now.is(CardType::Creature) && now.pt.is_none());
}

/// CR 605.3a, 601.2g–h: Gruul Signet's "{1}, {T}: Add {R}{G}" is offered
/// once the pool can pay its {1}, and pays it from the pool, so two
/// Mountains and the Signet cast Grizzly Bears.
#[test]
fn a_signet_spends_mana_from_the_pool_to_add_two() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Gruul Signet", 15),
            ("Grizzly Bears", 15),
        ],
        &[("Forest", 60)],
        &[("Mountain", 2), ("Gruul Signet", 1), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Gruul Signet", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let signet = creature(&game, "Gruul Signet").unwrap();
    let bears = in_hand(&game, ME, "Grizzly Bears").unwrap();
    let Decision::Pay { actions, .. } = step(&mut game, Answer::Act(Action::Cast(bears))) else {
        panic!()
    };
    let by_signet = |actions: &[Payment]| {
        actions
            .iter()
            .find(|a| matches!(a, Payment::Mana(m) if m.source == signet))
            .copied()
    };
    assert_eq!(
        by_signet(&actions),
        None,
        "nothing in the pool to pay {{1}}"
    );
    let mountain = actions
        .iter()
        .find(|a| matches!(a, Payment::Mana(_)))
        .copied()
        .unwrap();
    let Decision::Pay { actions, .. } = step(&mut game, Answer::Pay(mountain)) else {
        panic!()
    };
    let signet_mana = by_signet(&actions).expect("offered with {R} in the pool");
    let Decision::Pay { actions, .. } = step(&mut game, Answer::Pay(signet_mana)) else {
        panic!()
    };
    assert_eq!(game.player(ME).pool().to_string(), "{R}{G}");
    let spend = actions
        .iter()
        .find(|a| matches!(a, Payment::Spend(_)))
        .copied()
        .unwrap();
    step(&mut game, Answer::Pay(spend));
    resolve(&mut game);
    assert!(creature(&game, "Grizzly Bears").is_some());
}

/// CR 601.2i, 603.2: Eidolon of the Great Revel triggers on any player's
/// spell with mana value 3 or less, and deals 2 damage to its caster.
#[test]
fn eidolon_of_the_great_revel_damages_whoever_casts_a_cheap_spell() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Eidolon of the Great Revel", 20)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Mountain", 2), ("Eidolon of the Great Revel", 1)],
        &[("Mountain", 2), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    cast(&mut game, "Eidolon of the Great Revel", None);
    resolve(&mut game);
    assert_eq!(
        game.player(ME).life(),
        20,
        "not on the battlefield as it was cast"
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Player(ME)]),
    );
    // The trigger goes on the stack above the Bolt and resolves first.
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 17);
}

/// CR 702.18a, 702.12b: Argothian Enchantress's shroud keeps a Bolt from
/// targeting it, and Darksteel Myr's indestructible keeps lethal damage
/// from destroying it.
#[test]
fn shroud_stops_targets_and_indestructible_survives_lethal_damage() {
    let mut game = deal_both(
        &[
            ("Forest", 20),
            ("Mountain", 20),
            ("Argothian Enchantress", 10),
            ("Darksteel Myr", 10),
        ],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[
            ("Forest", 2),
            ("Mountain", 1),
            ("Argothian Enchantress", 1),
            ("Darksteel Myr", 1),
        ],
        &[("Mountain", 3), ("Lightning Bolt", 2)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Argothian Enchantress", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    cast(&mut game, "Darksteel Myr", None);
    resolve(&mut game);
    let enchantress = creature(&game, "Argothian Enchantress").unwrap();
    let myr = creature(&game, "Darksteel Myr").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    let bolt = in_hand(&game, THEM, "Lightning Bolt").unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Cast(bolt))) else {
        panic!("Bolt targets")
    };
    assert!(!slots[0].contains(&Target::Object(enchantress)));
    assert!(slots[0].contains(&Target::Object(myr)));
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(myr)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(game.permanents()[&myr].damage, 3);
    assert!(game.permanents().contains_key(&myr), "indestructible");
}

/// CR 702.28b: Soltari Priest's shadow: Grizzly Bears can't block it.
#[test]
fn a_creature_with_shadow_is_blocked_only_by_shadow() {
    let mut game = deal_both(
        &[("Plains", 40), ("Soltari Priest", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Plains", 2), ("Soltari Priest", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    cast(&mut game, "Soltari Priest", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    pass_until(&mut game, ME, Step::PrecombatMain);
    let priest = creature(&game, "Soltari Priest").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(priest, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(game.step(Answer::Block(vec![(bears, priest)])).is_err());
}

/// Attacks THEM with `attacker` and passes until THEM declares blockers.
fn attack_to_blockers(game: &mut Game, attacker: ObjectId) {
    to_attackers(game);
    step(game, Answer::Attack(vec![(attacker, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(game, Answer::Act(Action::Pass));
    }
}

/// CR 509.1b: Stromkirk Noble's "This creature can't be blocked by
/// Humans.": Champion of the Parish, a Human, can't block it; Savannah
/// Lions, a Cat, can.
#[test]
fn a_creature_that_cant_be_blocked_by_humans_is_blocked_by_a_cat() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Stromkirk Noble", 20)],
        &[
            ("Plains", 30),
            ("Champion of the Parish", 15),
            ("Savannah Lions", 15),
        ],
        &[("Mountain", 1), ("Stromkirk Noble", 1)],
        &[
            ("Plains", 2),
            ("Champion of the Parish", 1),
            ("Savannah Lions", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Stromkirk Noble", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Champion of the Parish", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Savannah Lions", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    let noble = creature(&game, "Stromkirk Noble").unwrap();
    let champion = creature(&game, "Champion of the Parish").unwrap();
    let lions = creature(&game, "Savannah Lions").unwrap();
    attack_to_blockers(&mut game, noble);
    assert!(game
        .clone()
        .step(Answer::Block(vec![(champion, noble)]))
        .is_err());
    assert!(game
        .clone()
        .step(Answer::Block(vec![(champion, noble), (lions, noble)]))
        .is_err());
    assert!(game.step(Answer::Block(vec![(lions, noble)])).is_ok());
}

/// CR 509.1b: Slither Blade's "This creature can't be blocked.".
#[test]
fn a_creature_that_cant_be_blocked_is_blocked_by_none() {
    let mut game = deal_both(
        &[("Island", 40), ("Slither Blade", 20)],
        &[("Forest", 40), ("Llanowar Elves", 20)],
        &[("Island", 2), ("Slither Blade", 1)],
        &[("Forest", 1), ("Llanowar Elves", 1)],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Llanowar Elves", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Island");
    cast(&mut game, "Slither Blade", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    pass_until(&mut game, ME, Step::PrecombatMain);
    let blade = creature(&game, "Slither Blade").unwrap();
    let elves = creature(&game, "Llanowar Elves").unwrap();
    attack_to_blockers(&mut game, blade);
    assert!(game
        .clone()
        .step(Answer::Block(vec![(elves, blade)]))
        .is_err());
    assert!(game.step(Answer::Block(vec![])).is_ok());
}

/// CR 509.1b: Silhana Ledgewalker's "This creature can't be blocked
/// except by creatures with flying.": Birds of Paradise can block it,
/// Llanowar Elves can't.
#[test]
fn a_creature_blocked_only_by_flyers_is_blocked_by_a_flyer() {
    let mut game = deal_both(
        &[("Forest", 40), ("Silhana Ledgewalker", 20)],
        &[
            ("Forest", 30),
            ("Llanowar Elves", 15),
            ("Birds of Paradise", 15),
        ],
        &[("Forest", 2), ("Silhana Ledgewalker", 1)],
        &[
            ("Forest", 2),
            ("Llanowar Elves", 1),
            ("Birds of Paradise", 1),
        ],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Llanowar Elves", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Silhana Ledgewalker", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Birds of Paradise", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    let silhana = creature(&game, "Silhana Ledgewalker").unwrap();
    let elves = creature(&game, "Llanowar Elves").unwrap();
    let birds = creature(&game, "Birds of Paradise").unwrap();
    attack_to_blockers(&mut game, silhana);
    assert!(game
        .clone()
        .step(Answer::Block(vec![(elves, silhana)]))
        .is_err());
    assert!(game
        .clone()
        .step(Answer::Block(vec![(birds, silhana), (elves, silhana)]))
        .is_err());
    assert!(game.step(Answer::Block(vec![(birds, silhana)])).is_ok());
}

/// CR 106.3, 608.2c: Dark Ritual's "Add {B}{B}{B}" puts the mana in its
/// controller's pool as it resolves.
#[test]
fn dark_ritual_adds_three_black_mana() {
    let mut game = deal(
        &[("Swamp", 40), ("Dark Ritual", 20)],
        &[("Forest", 60)],
        &[("Swamp", 1), ("Dark Ritual", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Dark Ritual", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).pool().to_string(), "{B}{B}{B}");
}

/// CR 608.2c, 120.3: Thalia's Lieutenant puts a +1/+1 counter on each
/// other Human I control as it enters, and Pyroclasm deals 2 damage to
/// each creature at once.
#[test]
fn an_instruction_acts_on_each_permanent_a_filter_matches() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Champion of the Parish", 15),
            ("Thalia's Lieutenant", 15),
        ],
        &[("Mountain", 40), ("Pyroclasm", 20)],
        &[
            ("Plains", 2),
            ("Champion of the Parish", 1),
            ("Thalia's Lieutenant", 1),
        ],
        &[("Mountain", 2), ("Pyroclasm", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Champion of the Parish", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    cast(&mut game, "Thalia's Lieutenant", None);
    resolve(&mut game);
    // Both triggers: Champion's for another Human, the Lieutenant's own.
    for _ in 0..4 {
        match game.decision() {
            Decision::Order { triggers, .. } => {
                step(&mut game, Answer::Order((0..triggers.len()).collect()));
            }
            _ if !game.stack().is_empty() => {
                resolve(&mut game);
            }
            _ => break,
        }
    }
    let champion = creature(&game, "Champion of the Parish").unwrap();
    let lieutenant = creature(&game, "Thalia's Lieutenant").unwrap();
    assert_eq!(pt_of(&game, champion), pt(3, 3));
    assert_eq!(pt_of(&game, lieutenant), pt(1, 1));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Pyroclasm", None);
    resolve(&mut game);
    assert!(game.permanents().contains_key(&champion));
    assert!(!game.permanents().contains_key(&lieutenant));
}

/// CR 602.5: Fanatic of Rhonas's "{T}: Add {G}{G}{G}{G}. Activate only if
/// you control a creature with power 4 or greater" is offered only once
/// Giant Growth makes it a 4/7.
#[test]
fn a_mana_ability_limited_by_what_you_control_is_offered_only_then() {
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Fanatic of Rhonas", 15),
            ("Giant Growth", 15),
        ],
        &[("Mountain", 60)],
        &[("Forest", 4), ("Fanatic of Rhonas", 1), ("Giant Growth", 1)],
    );
    for _ in 0..3 {
        play(&mut game, "Forest");
        my_next_main(&mut game);
    }
    play(&mut game, "Forest");
    cast(&mut game, "Fanatic of Rhonas", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let fanatic = creature(&game, "Fanatic of Rhonas").unwrap();
    let adds = |game: &Game| -> Vec<String> {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!()
        };
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m) if m.source == fanatic => Some(m.adds.to_string()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(adds(&game), vec!["{G}"]);
    cast(
        &mut game,
        "Giant Growth",
        Some(vec![Target::Object(fanatic)]),
    );
    resolve(&mut game);
    assert_eq!(adds(&game), vec!["{G}", "{G}{G}{G}{G}"]);
}

/// CR 602.5, 400.7: Mirrex's "{T}: Add one mana of any color. Activate
/// only if this land entered this turn." is offered the turn it is played
/// and not the turn after, when only its "{T}: Add {C}." is.
#[test]
fn a_mana_ability_limited_to_the_turn_its_land_entered() {
    let mut game = deal(
        &[("Mirrex", 30), ("Island", 30)],
        &[("Mountain", 60)],
        &[("Mirrex", 1), ("Island", 1)],
    );
    play(&mut game, "Mirrex");
    let mirrex = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Mirrex"))
        .map(|(id, _)| *id)
        .unwrap();
    let adds = |game: &Game| -> Vec<String> {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!()
        };
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m) if m.source == mirrex => Some(m.adds.to_string()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(adds(&game), vec!["{C}", "{W}", "{U}", "{B}", "{R}", "{G}"]);
    my_next_main(&mut game);
    assert_eq!(adds(&game), vec!["{C}"]);
}

/// CR 115.1, 608.2b: Last Breath's "Exile target creature with power 2 or
/// less. Its controller gains 4 life." can target Grizzly Bears, a 2/2; made
/// a 5/5 by Giant Growth in response, the Bears is an illegal target as
/// Last Breath resolves, so nothing is exiled and no life is gained.
#[test]
fn a_target_by_its_power_is_checked_again_as_the_spell_resolves() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Plains", 20),
            ("Grizzly Bears", 5),
            ("Giant Growth", 5),
            ("Last Breath", 10),
        ],
        &[("Mountain", 60)],
        &[
            ("Forest", 2),
            ("Plains", 2),
            ("Grizzly Bears", 1),
            ("Giant Growth", 1),
            ("Last Breath", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let bears = creature(&game, "Grizzly Bears").unwrap();
    let c = in_hand(&game, ME, "Last Breath").unwrap();
    let Decision::Targets { slots, .. } = game.clone().step(Answer::Act(Action::Cast(c))).unwrap()
    else {
        panic!()
    };
    assert_eq!(slots, vec![vec![Target::Object(bears)]]);
    // CR 601.2c: a 5/5 is no target for it, so it can't be cast.
    let mut pumped = game.clone();
    cast(
        &mut pumped,
        "Giant Growth",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut pumped);
    assert!(pumped.clone().step(Answer::Act(Action::Cast(c))).is_err());
    cast(&mut game, "Last Breath", Some(vec![Target::Object(bears)]));
    let mut unpumped = game.clone();
    resolve(&mut unpumped);
    assert!(creature(&unpumped, "Grizzly Bears").is_none());
    assert_eq!(unpumped.player(ME).life(), 24);
    cast(&mut game, "Giant Growth", Some(vec![Target::Object(bears)]));
    resolve(&mut game);
    assert_eq!(pt_of(&game, bears), pt(5, 5));
    resolve(&mut game);
    assert!(game.permanents().contains_key(&bears));
    assert_eq!(game.player(ME).life(), 20);
}

/// CR 106.1a: Black Lotus's "Add three mana of any one color" is three of
/// one color chosen, five ways, never a mix.
#[test]
fn three_mana_of_any_one_color() {
    let mut game = deal(
        &[("Black Lotus", 30), ("Island", 30)],
        &[("Mountain", 60)],
        &[("Black Lotus", 1), ("Island", 1)],
    );
    cast(&mut game, "Black Lotus", None);
    resolve(&mut game);
    let lotus = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Black Lotus"))
        .map(|(id, _)| *id)
        .unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    let adds: Vec<String> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if m.source == lotus => Some(m.adds.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(
        adds,
        vec![
            "{W}{W}{W}",
            "{U}{U}{U}",
            "{B}{B}{B}",
            "{R}{R}{R}",
            "{G}{G}{G}"
        ]
    );
}

/// CR 305.1, 614.15: River of Tears adds {U}, or {B} instead once I've
/// played a land this turn: itself, the turn it's played, and the Island
/// played the turn after, but not before that Island.
#[test]
fn river_of_tears_adds_black_once_a_land_is_played() {
    let mut game = deal(
        &[("River of Tears", 30), ("Island", 30)],
        &[("Mountain", 60)],
        &[("River of Tears", 1), ("Island", 1)],
    );
    play(&mut game, "River of Tears");
    let river = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "River of Tears")
        })
        .map(|(id, _)| *id)
        .unwrap();
    let adds = |game: &Game| -> Vec<String> {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!()
        };
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m) if m.source == river => Some(m.adds.to_string()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(adds(&game), vec!["{B}"]);
    my_next_main(&mut game);
    assert_eq!(adds(&game), vec!["{U}"]);
    play(&mut game, "Island");
    assert_eq!(adds(&game), vec!["{B}"]);
}

/// CR 508.3a, 603.3d: Hired Claw's "Whenever you attack with one or more
/// Lizards" triggers once as it attacks, and deals the opponent it
/// targets 1 damage.
#[test]
fn hired_claw_triggers_when_its_controller_attacks_with_a_lizard() {
    let mut game = deal(
        &[("Mountain", 40), ("Hired Claw", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Hired Claw", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Hired Claw", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let claw = creature(&game, "Hired Claw").unwrap();
    to_attackers(&mut game);
    let d = step(&mut game, Answer::Attack(vec![(claw, THEM)]));
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(slots, vec![vec![Target::Player(THEM)]]);
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
}

/// CR 608.2h, 603.2: Valley Rotcaller's "Whenever this creature attacks,
/// each opponent loses X life and you gain X life, where X is the number
/// of other Squirrels, Bats, Lizards, and Rats you control" counts Bog
/// Rats and Dakmor Bat, but not Cyclopean Mummy, a Zombie, itself, a
/// Squirrel, nor the opponent's Bog Rats.
#[test]
fn valley_rotcaller_drains_for_each_other_creature_of_its_types() {
    let mut game = deal_both(
        &[
            ("Swamp", 30),
            ("Bog Rats", 5),
            ("Dakmor Bat", 5),
            ("Cyclopean Mummy", 10),
            ("Valley Rotcaller", 10),
        ],
        &[("Swamp", 40), ("Bog Rats", 20)],
        &[
            ("Swamp", 3),
            ("Bog Rats", 1),
            ("Dakmor Bat", 1),
            ("Cyclopean Mummy", 1),
            ("Valley Rotcaller", 1),
        ],
        &[("Swamp", 1), ("Bog Rats", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Bog Rats", None);
    resolve(&mut game);
    // Theirs, a Rat no one but its controller counts.
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(&mut game, THEM, "Bog Rats", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Valley Rotcaller", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Dakmor Bat", None);
    resolve(&mut game);
    my_next_main(&mut game);
    cast(&mut game, "Cyclopean Mummy", None);
    resolve(&mut game);
    let rotcaller = creature(&game, "Valley Rotcaller").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(rotcaller, THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    assert_eq!(game.player(ME).life(), 22);
}

/// CR 603.7a–c: Portent's "Draw a card at the beginning of the next
/// turn's upkeep" is a delayed trigger: it waits for the opponent's
/// upkeep, then triggers once.
#[test]
fn portent_draws_at_the_next_turns_upkeep() {
    let mut game = deal(
        &[("Island", 40), ("Portent", 20)],
        &[("Forest", 60)],
        &[("Island", 1), ("Portent", 1)],
    );
    play(&mut game, "Island");
    cast(&mut game, "Portent", Some(vec![Target::Player(ME)]));
    step(&mut game, Answer::Act(Action::Pass));
    let mut d = step(&mut game, Answer::Act(Action::Pass));
    loop {
        d = match d {
            Decision::Arrange { cards, .. } => step(&mut game, Answer::Arrange(cards)),
            Decision::May { .. } => step(&mut game, Answer::May(false)),
            _ => break,
        };
    }
    let hand = game.player(ME).hand().len();
    pass_until(&mut game, THEM, Step::Upkeep);
    assert_eq!(game.stack().len(), 1, "the delayed trigger");
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand + 1);
    pass_until(&mut game, ME, Step::PrecombatMain);
    pass_until(&mut game, THEM, Step::Upkeep);
    assert!(game.stack().is_empty(), "it triggers once");
}

/// CR 701.20a, 401.4: Goblin Ringleader reveals the top four cards of my
/// library, puts the Goblins among them into my hand and the rest on the
/// bottom in the order I choose.
#[test]
fn goblin_ringleader_takes_the_goblins_it_reveals() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Goblin Ringleader", 10),
            ("Goblin Piker", 20),
        ],
        &[("Forest", 60)],
        &[("Mountain", 4), ("Goblin Ringleader", 1)],
    );
    for _ in 0..3 {
        play(&mut game, "Mountain");
        my_next_main(&mut game);
    }
    play(&mut game, "Mountain");
    let top: Vec<CardId> = game.player(ME).library().iter().take(4).copied().collect();
    let goblins: Vec<CardId> = top
        .iter()
        .copied()
        .filter(|c| game.card(*c).unwrap().type_line.contains("Goblin"))
        .collect();
    cast(&mut game, "Goblin Ringleader", None);
    resolve(&mut game);
    let mut d = resolve(&mut game);
    if let Decision::Arrange { cards, .. } = d {
        assert_eq!(cards.len(), 4 - goblins.len());
        d = step(&mut game, Answer::Arrange(cards));
    }
    let _ = d;
    for g in &goblins {
        assert!(game.player(ME).hand().contains(g));
    }
    let library = game.player(ME).library();
    for c in top.iter().filter(|c| !goblins.contains(c)) {
        assert!(
            library.iter().rev().take(4).any(|x| x == c),
            "on the bottom"
        );
    }
}

/// CR 201.4a, 701.23a–b, 701.24a, 121.1: Unmoored Ego names a card, then
/// finds up to four of that name among the target opponent's graveyard,
/// hand and library, none of another name and none twice. Those found are
/// exiled, the library shuffled, and its owner draws one for each of their
/// hand's, not for the library's.
#[test]
fn unmoored_ego_exiles_up_to_four_of_the_name_and_redraws_the_hands() {
    let mut game = deal_both(
        &[("Swamp", 15), ("Island", 15), ("Unmoored Ego", 30)],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Swamp", 2), ("Island", 1), ("Unmoored Ego", 1)],
        &[("Grizzly Bears", 2), ("Forest", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Unmoored Ego", Some(vec![Target::Player(THEM)]));
    let Decision::ChooseName { player, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    let Decision::SearchNamed {
        player,
        whose,
        up_to,
        hand,
        library,
        ..
    } = step(&mut game, Answer::Name(Box::new(card("Grizzly Bears"))))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, whose, up_to), (ME, THEM, 4));
    let bears_in_hand = named(&game, game.player(THEM).hand(), "Grizzly Bears");
    assert!(bears_in_hand >= 2);
    assert_eq!(hand.len(), bears_in_hand);
    let forest = in_hand(&game, THEM, "Forest").expect("dealt");
    let finds = |cards: &[CardId]| cards.iter().map(|c| Found::Card(*c)).collect::<Vec<_>>();
    // Another name, the same card twice, or five, are no answer.
    for wrong in [
        vec![Found::Card(forest)],
        finds(&[hand[0], hand[0]]),
        finds(&[hand[0], hand[1], library[0], library[1], library[2]]),
    ] {
        assert!(game.clone().step(Answer::Finds(wrong)).is_err());
    }
    let library_before = game.player(THEM).library().len();
    let hand_before = game.player(THEM).hand().len();
    let exiled_before = game.exile().len();
    let shuffled = game.shuffled();
    step(
        &mut game,
        Answer::Finds(finds(&[hand[0], hand[1], library[0], library[1]])),
    );
    assert_eq!(game.exile().len(), exiled_before + 4);
    for c in [hand[0], hand[1], library[0], library[1]] {
        assert!(game.exile().contains(&c));
    }
    // Two found in the hand, two drawn for them; none for the library's.
    assert_eq!(game.player(THEM).hand().len(), hand_before);
    assert_eq!(game.player(THEM).library().len(), library_before - 4);
    assert_eq!(game.shuffled(), shuffled + 1);
}

/// CR 614.12a, 201.4, 602.5, 605.1a: Pithing Needle's name is chosen
/// before it enters, and the activated abilities of sources with that name
/// aren't offered but their mana abilities are: Mishra's Factory's {1} on
/// the battlefield, Gempalm Incinerator's cycling in the hand. Another name
/// bans neither.
#[test]
fn pithing_needle_bans_the_activated_abilities_of_the_name_it_chose() {
    for (name, factory_banned, cycling_banned) in [
        ("Mishra's Factory", true, false),
        ("Gempalm Incinerator", false, true),
        ("Grizzly Bears", false, false),
    ] {
        let mut game = deal(
            &[
                ("Mountain", 30),
                ("Mishra's Factory", 10),
                ("Pithing Needle", 10),
                ("Gempalm Incinerator", 10),
            ],
            &[("Forest", 60)],
            &[
                ("Mishra's Factory", 1),
                ("Mountain", 3),
                ("Pithing Needle", 1),
                ("Gempalm Incinerator", 1),
            ],
        );
        play(&mut game, "Mishra's Factory");
        my_next_main(&mut game);
        play(&mut game, "Mountain");
        my_next_main(&mut game);
        play(&mut game, "Mountain");
        cast(&mut game, "Pithing Needle", None);
        let Decision::ChooseName { player, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        assert_eq!(player, ME);
        assert!(creature(&game, "Pithing Needle").is_none(), "not there yet");
        // One face's name, which a two-faced card's whole text doesn't say.
        assert!(matches!(
            game.clone().step(Answer::Name(Box::new(card(
                "Aberrant Researcher // Perfected Form"
            )))),
            Err(Rejected::Refused { .. })
        ));
        step(&mut game, Answer::Name(Box::new(card(name))));
        let needle = creature(&game, "Pithing Needle").expect("entered");
        assert_eq!(game.permanents()[&needle].named.as_deref(), Some(name));
        my_next_main(&mut game);
        play(&mut game, "Mountain");
        let factory = creature(&game, "Mishra's Factory").unwrap();
        let gempalm = in_hand(&game, ME, "Gempalm Incinerator").unwrap();
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        let activates = actions
            .iter()
            .any(|a| matches!(a, Action::Activate(x) if x.source == factory));
        let taps = actions
            .iter()
            .any(|a| matches!(a, Action::Mana(m) if m.source == factory));
        let cycles = actions.contains(&Action::Cycle(gempalm));
        assert_eq!(activates, !factory_banned, "{name}");
        assert!(taps, "{name}: a mana ability stays");
        assert_eq!(cycles, !cycling_banned, "{name}");
    }
}

/// CR 201.4a, 701.20a, 701.9a, 702.34a, 118.9, 601.2h: Cabal Therapy
/// names a nonland card, a land's name refused; their hand is revealed and
/// every card of that name discarded. From my graveyard it is cast again
/// for its flashback cost, sacrificing a creature as the rest of its cost
/// is paid, and exiled as it resolves rather than put back.
#[test]
fn cabal_therapy_names_a_card_and_flashes_back_for_a_creature() {
    let mut game = deal_both(
        &[("Swamp", 20), ("Cabal Therapy", 20), ("Typhoid Rats", 20)],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Swamp", 1), ("Cabal Therapy", 1), ("Typhoid Rats", 1)],
        &[("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    // No creature to sacrifice, so no flashback offered yet.
    cast(&mut game, "Cabal Therapy", Some(vec![Target::Player(THEM)]));
    let Decision::ChooseName { player, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    assert!(game
        .step(Answer::Name(Box::new(CardText::basic("Forest"))))
        .is_err());
    let bears = named(&game, game.player(THEM).hand(), "Grizzly Bears");
    assert!(bears > 0);
    step(&mut game, Answer::Name(Box::new(card("Grizzly Bears"))));
    assert_eq!(named(&game, game.player(THEM).hand(), "Grizzly Bears"), 0);
    assert_eq!(
        named(&game, game.player(THEM).graveyard(), "Grizzly Bears"),
        bears
    );
    assert_eq!(game.discarded(), bears as u32);
    let therapy = game.player(ME).graveyard()[0];
    assert_eq!(game.card(therapy).unwrap().name, "Cabal Therapy");
    let flashback = |game: &Game| match game.decision() {
        Decision::Priority { actions, .. } => actions
            .into_iter()
            .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == therapy)),
        _ => None,
    };
    assert_eq!(flashback(&game), None);

    // With a creature on the battlefield, it is offered from the graveyard.
    my_next_main(&mut game);
    let rats = in_hand(&game, ME, "Typhoid Rats").expect("dealt");
    step(&mut game, Answer::Act(Action::Cast(rats)));
    while let Decision::Pay { actions, .. } = game.decision() {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    let Some(fb) = flashback(&game) else {
        panic!("flashback offered: {:?}", game.decision())
    };
    step(&mut game, Answer::Act(fb));
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    // Its flashback cost has no mana: {0}, paid from the empty pool.
    let Decision::Pay { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    assert!(actions.contains(&Payment::Spend(ManaPool::default())));
    let Decision::Sacrifice { count, legal, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((count, legal.len()), (1, 1));
    step(&mut game, Answer::Sacrifice(legal.clone()));
    assert_eq!(named(&game, game.player(ME).graveyard(), "Typhoid Rats"), 1);
    let Decision::ChooseName { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Name(Box::new(card("Grizzly Bears"))));
    // Exiled, not back in the graveyard (CR 702.34a).
    assert!(game.exile().contains(&therapy));
    assert!(!game.player(ME).graveyard().contains(&therapy));
}

/// CR 702.149a: Hopeful Initiate's training triggers when it attacks with
/// a creature of greater power, Watchwolf, and puts a +1/+1 counter on it;
/// attacking alone, it doesn't.
#[test]
fn training_grows_a_creature_attacking_beside_a_bigger_one() {
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Forest", 20),
            ("Hopeful Initiate", 10),
            ("Watchwolf", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 1),
            ("Forest", 1),
            ("Hopeful Initiate", 1),
            ("Watchwolf", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Hopeful Initiate", None);
    resolve(&mut game);
    let initiate = creature(&game, "Hopeful Initiate").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(initiate, THEM)]));
    assert!(game.stack().is_empty(), "alone, no training");
    through_combat(&mut game);
    pass_until(&mut game, ME, Step::PostcombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Watchwolf", None);
    resolve(&mut game);
    let wolf = creature(&game, "Watchwolf").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(
        &mut game,
        Answer::Attack(vec![(initiate, THEM), (wolf, THEM)]),
    );
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert_eq!(pt_of(&game, initiate), pt(2, 3));
}

/// CR 508.3a: Boros Elite's battalion triggers when it is declared as an
/// attacker beside at least two other creatures ([self-and-another]):
/// beside one Savannah Lions it doesn't, beside two it gets +2/+2.
#[test]
fn battalion_triggers_beside_two_other_attackers() {
    let mut game = deal(
        &[("Plains", 30), ("Savannah Lions", 20), ("Boros Elite", 10)],
        &[("Forest", 60)],
        &[("Plains", 3), ("Boros Elite", 1), ("Savannah Lions", 2)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Boros Elite", None);
    resolve(&mut game);
    let elite = creature(&game, "Boros Elite").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let first = creature(&game, "Savannah Lions").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(
        &mut game,
        Answer::Attack(vec![(elite, THEM), (first, THEM)]),
    );
    assert!(game.stack().is_empty(), "beside one other, no battalion");
    through_combat(&mut game);
    pass_until(&mut game, ME, Step::PostcombatMain);
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let lions: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(id, p)| {
            **id != first
                && game
                    .card(p.card)
                    .is_some_and(|t| t.name == "Savannah Lions")
        })
        .map(|(id, _)| *id)
        .collect();
    let [second] = lions[..] else {
        panic!("one more Savannah Lions: {lions:?}");
    };
    to_attackers(&mut game);
    step(
        &mut game,
        Answer::Attack(vec![(elite, THEM), (first, THEM), (second, THEM)]),
    );
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert_eq!(pt_of(&game, elite), pt(3, 3));
}

/// CR 603.4: Valakut's "if you control at least five other Mountains" is
/// checked as a Mountain enters, counting the Mountains other than that
/// one: the sixth Mountain triggers it, the fifth doesn't.
#[test]
fn valakut_triggers_only_with_five_other_mountains() {
    let mut game = deal(
        &[("Mountain", 40), ("Valakut, the Molten Pinnacle", 20)],
        &[("Forest", 60)],
        &[("Valakut, the Molten Pinnacle", 1), ("Mountain", 1)],
    );
    play(&mut game, "Valakut, the Molten Pinnacle");
    for turn in 1..=6 {
        my_next_main(&mut game);
        let Some(m) = in_hand(&game, ME, "Mountain") else {
            return;
        };
        step(&mut game, Answer::Act(Action::PlayLand(m)));
        let triggered =
            !game.stack().is_empty() || matches!(game.decision(), Decision::Targets { .. });
        assert_eq!(triggered, turn == 6, "Mountain number {turn}");
    }
    let Decision::Targets { slots, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(slots[0].contains(&Target::Player(THEM)));
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    let Decision::May { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::May(true));
    assert_eq!(game.player(THEM).life(), 17);
}

/// Fabled Passage: the basic land found enters tapped, then is untapped
/// only if its controller controls four or more lands as that instruction
/// is followed, the land found among them (CR 608.2c).
#[test]
fn fabled_passage_untaps_the_land_it_finds_with_four_lands() {
    let mut game = deal(
        &[("Forest", 40), ("Fabled Passage", 20)],
        &[("Forest", 60)],
        &[("Forest", 3), ("Fabled Passage", 2)],
    );
    let crack = |game: &mut Game| {
        let passage = creature(game, "Fabled Passage").unwrap();
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        let a = actions
            .iter()
            .find(|a| matches!(a, Action::Activate(x) if x.source == passage))
            .copied()
            .expect("offered");
        step(game, Answer::Act(a));
        let Decision::Search { known, .. } = resolve(game) else {
            panic!("{:?}", game.decision())
        };
        step(game, Answer::Find(Found::Card(known[0])));
        game.permanents()
            .values()
            .find(|p| p.card == known[0])
            .unwrap()
            .tapped
    };
    play(&mut game, "Fabled Passage");
    assert!(crack(&mut game), "one land: it stays tapped");
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Forest");
    }
    my_next_main(&mut game);
    play(&mut game, "Fabled Passage");
    assert!(!crack(&mut game), "four lands: untapped");
}

/// CR 602.5b, 605.1a, 122.1a: Wall of Roots's "Put a -0/-1 counter on
/// this creature: Add {G}. Activate only once each turn" is a mana
/// ability without {T}, so it is activated the turn it enters, the counter
/// shrinking it, and not again that turn; next turn it is.
#[test]
fn wall_of_roots_adds_mana_once_each_turn_for_a_counter() {
    let mut game = deal(
        &[("Forest", 40), ("Wall of Roots", 20)],
        &[("Forest", 60)],
        &[("Forest", 2), ("Wall of Roots", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Wall of Roots", None);
    resolve(&mut game);
    let wall = creature(&game, "Wall of Roots").unwrap();
    let roots = |game: &Game| match game.decision() {
        Decision::Priority { actions, .. } => actions
            .into_iter()
            .find(|a| matches!(a, Action::Mana(m) if m.source == wall)),
        _ => None,
    };
    let a = roots(&game).expect("offered while summoning sick");
    step(&mut game, Answer::Act(a));
    assert_eq!(game.player(ME).pool().total(), 1);
    assert_eq!(pt_of(&game, wall), pt(0, 4));
    assert_eq!(roots(&game), None);
    my_next_main(&mut game);
    assert!(roots(&game).is_some());
}

/// Razorkin Needlehead's "Whenever an opponent draws a card, this creature
/// deals 1 damage to them": the opponent's draw step draw triggers it, a
/// draw of mine doesn't.
#[test]
fn razorkin_needlehead_punishes_an_opponent_s_draw() {
    let mut game = deal(
        &[("Mountain", 40), ("Razorkin Needlehead", 20)],
        &[("Forest", 60)],
        &[("Mountain", 2), ("Razorkin Needlehead", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Razorkin Needlehead", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::Draw);
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    my_next_main(&mut game);
    assert_eq!(game.player(ME).life(), 20);
}

/// CR 605.1a, 701.21a: Skirk Prospector's "Sacrifice a Goblin: Add {R}"
/// is offered once for each Goblin I control, itself among them, and the
/// one chosen goes to the graveyard as the mana is added.
#[test]
fn skirk_prospector_sacrifices_a_goblin_for_mana() {
    let mut game = deal(
        &[("Mountain", 40), ("Skirk Prospector", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Skirk Prospector", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Skirk Prospector", None);
    resolve(&mut game);
    let skirk = creature(&game, "Skirk Prospector").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let sac: Vec<ManaActivation> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if m.source == skirk => Some(*m),
            _ => None,
        })
        .collect();
    assert_eq!(sac.len(), 1);
    assert_eq!(sac[0].sacrifices, Some(skirk));
    step(&mut game, Answer::Act(Action::Mana(sac[0])));
    assert_eq!(game.player(ME).pool().total(), 1);
    assert_eq!(creature(&game, "Skirk Prospector"), None);
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Skirk Prospector"),
        1
    );
}

/// Quest for Pure Flame's "Whenever a source you control deals damage to
/// an opponent, you may put a quest counter on this enchantment": my
/// Lightning Bolt at them triggers it, a spell being a source too (CR
/// 120.3); Bolt at my own face doesn't.
#[test]
fn quest_for_pure_flame_counts_damage_my_sources_deal_an_opponent() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Quest for Pure Flame", 10),
            ("Lightning Bolt", 20),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 2),
            ("Quest for Pure Flame", 1),
            ("Lightning Bolt", 2),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Quest for Pure Flame", None);
    resolve(&mut game);
    let quest = creature(&game, "Quest for Pure Flame").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Lightning Bolt", Some(vec![Target::Player(ME)]));
    resolve(&mut game);
    assert!(game.stack().is_empty());
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1);
    let Decision::May { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::May(true));
    let quest_counter = chancellor_of_the_spires::model::Counter::Named("quest".into());
    assert_eq!(game.counters_on(quest, &quest_counter), 1);
}

/// Quest for Pure Flame's "Remove four quest counters from this
/// enchantment and sacrifice it: If any source you control would deal
/// damage to a permanent or player this turn, it deals double that damage
/// to that permanent or player instead": a replacement effect (CR 614.1a)
/// on my sources' damage to anyone, me too, which ends in cleanup (CR
/// 514.2).
#[test]
fn quest_for_pure_flame_doubles_my_sources_damage_this_turn() {
    let mut game = deal(
        &[
            ("Mountain", 6),
            ("Quest for Pure Flame", 2),
            ("Lightning Bolt", 52),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 3),
            ("Quest for Pure Flame", 1),
            ("Lightning Bolt", 3),
        ],
    );
    let bolt_them = |game: &mut Game| {
        cast(game, "Lightning Bolt", Some(vec![Target::Player(THEM)]));
        resolve(game);
        if let Decision::May { .. } = resolve(game) {
            step(game, Answer::May(true));
        }
    };
    play(&mut game, "Mountain");
    cast(&mut game, "Quest for Pure Flame", None);
    resolve(&mut game);
    let quest = creature(&game, "Quest for Pure Flame").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    bolt_them(&mut game);
    bolt_them(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    bolt_them(&mut game);
    bolt_them(&mut game);
    let quest_counter = chancellor_of_the_spires::model::Counter::Named("quest".into());
    assert_eq!(game.counters_on(quest, &quest_counter), 4);
    assert_eq!(game.player(THEM).life(), 8);
    activate(&mut game, quest);
    resolve(&mut game);
    assert_eq!(creature(&game, "Quest for Pure Flame"), None, "sacrificed");
    cast(&mut game, "Lightning Bolt", Some(vec![Target::Player(ME)]));
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 14, "my own face, doubled");
    my_next_main(&mut game);
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 5, "ended in cleanup");
}

/// Quest for Pure Flame doubles only damage from sources its controller
/// controls: their Lightning Bolt, a spell they cast and so control (CR
/// 112.2), deals me 3.
#[test]
fn quest_for_pure_flame_leaves_an_opponents_spell_alone() {
    let mut game = deal_both(
        &[
            ("Mountain", 6),
            ("Quest for Pure Flame", 2),
            ("Lightning Bolt", 52),
        ],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[
            ("Mountain", 3),
            ("Quest for Pure Flame", 1),
            ("Lightning Bolt", 3),
        ],
        &[("Mountain", 2), ("Lightning Bolt", 1)],
    );
    let bolt_them = |game: &mut Game| {
        cast(game, "Lightning Bolt", Some(vec![Target::Player(THEM)]));
        resolve(game);
        if let Decision::May { .. } = resolve(game) {
            step(game, Answer::May(true));
        }
    };
    let their_turn = |game: &mut Game| {
        pass_until(game, THEM, Step::PrecombatMain);
        play_as(game, THEM, "Mountain");
        pass_until(game, ME, Step::PrecombatMain);
    };
    play(&mut game, "Mountain");
    cast(&mut game, "Quest for Pure Flame", None);
    resolve(&mut game);
    let quest = creature(&game, "Quest for Pure Flame").unwrap();
    their_turn(&mut game);
    play(&mut game, "Mountain");
    bolt_them(&mut game);
    bolt_them(&mut game);
    their_turn(&mut game);
    play(&mut game, "Mountain");
    bolt_them(&mut game);
    bolt_them(&mut game);
    activate(&mut game, quest);
    resolve(&mut game);
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Player(ME)]),
    );
    resolve(&mut game);
    assert_eq!(
        game.player(ME).life(),
        17,
        "their source isn't one I control"
    );
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 2, "mine is doubled");
}

/// CR 507.1: Luminarch Aspirant's "At the beginning of combat on your
/// turn, put a +1/+1 counter on target creature you control" triggers in
/// my beginning of combat step, not theirs.
#[test]
fn luminarch_aspirant_grows_a_creature_at_the_beginning_of_my_combat() {
    let mut game = deal(
        &[("Plains", 40), ("Luminarch Aspirant", 20)],
        &[("Forest", 60)],
        &[("Plains", 2), ("Luminarch Aspirant", 1)],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Luminarch Aspirant", None);
    resolve(&mut game);
    let aspirant = creature(&game, "Luminarch Aspirant").unwrap();
    step(&mut game, Answer::Act(Action::Pass));
    let d = step(&mut game, Answer::Act(Action::Pass));
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(slots, vec![vec![Target::Object(aspirant)]]);
    step(&mut game, Answer::Targets(vec![Target::Object(aspirant)]));
    resolve(&mut game);
    assert_eq!(pt_of(&game, aspirant), pt(2, 2));
    pass_until(&mut game, THEM, Step::PostcombatMain);
    assert_eq!(pt_of(&game, aspirant), pt(2, 2));
}

/// City of Brass's "Whenever this land becomes tapped, it deals 1 damage to
/// you" triggers when it is tapped for mana (CR 701.26a), and Outcaster
/// Trailblazer's "add one mana of any color" is the colour chosen as it
/// resolves (CR 106.3).
#[test]
fn city_of_brass_hurts_when_tapped_and_a_trigger_adds_mana_of_a_colour_chosen() {
    let mut game = deal(
        &[("City of Brass", 30), ("Outcaster Trailblazer", 30)],
        &[("Forest", 60)],
        &[("City of Brass", 3), ("Outcaster Trailblazer", 1)],
    );
    play(&mut game, "City of Brass");
    let city = creature(&game, "City of Brass").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let tap = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == city))
        .copied()
        .unwrap();
    step(&mut game, Answer::Act(tap));
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 19);
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "City of Brass");
    }
    let trailblazer = in_hand(&game, ME, "Outcaster Trailblazer").unwrap();
    step(&mut game, Answer::Act(Action::Cast(trailblazer)));
    while let Decision::Pay { actions, .. } = game.decision() {
        let green = game.player(ME).pool().get(Mana::Green) > 0;
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| matches!(a, Payment::Mana(m) if green || m.adds.get(Mana::Green) > 0))
            })
            .copied()
            .expect("a way to pay");
        step(&mut game, Answer::Pay(pay));
    }
    // The three Cities' triggers, then the Trailblazer, then its own.
    loop {
        match game.decision() {
            Decision::Order { triggers, .. } => {
                step(&mut game, Answer::Order((0..triggers.len()).collect()));
            }
            Decision::Priority { .. } if !game.stack().is_empty() => {
                resolve(&mut game);
            }
            _ => break,
        }
    }
    assert_eq!(game.player(ME).life(), 16);
    let Decision::ChooseMana { options, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(options.len(), 5);
    step(&mut game, Answer::Mana(options[1]));
    assert_eq!(game.player(ME).pool().total(), 1);
}

/// Forbidden Orchard's "Whenever you tap this land for mana, target
/// opponent creates a 1/1 colorless Spirit creature token." triggers on
/// its mana ability, with {T} in its cost, making mana (CR 106.12,
/// 106.12a), and the opponent who creates the Spirit owns and controls it
/// (CR 111.2).
#[test]
fn forbidden_orchard_tapped_for_mana_gives_an_opponent_a_spirit() {
    let mut game = deal(
        &[("Forbidden Orchard", 60)],
        &[("Forest", 60)],
        &[("Forbidden Orchard", 1)],
    );
    play(&mut game, "Forbidden Orchard");
    let orchard = creature(&game, "Forbidden Orchard").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let tap = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == orchard))
        .copied()
        .unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(tap)) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Player(THEM)]]);
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    assert_eq!(game.stack().len(), 1);
    assert_eq!(game.player(ME).pool().total(), 1);
    resolve(&mut game);
    let spirit = creature(&game, "Spirit Token").expect("a Spirit token");
    let chars = game.characteristics();
    assert_eq!(chars[&spirit].controller, THEM);
    assert_eq!(game.owner(game.permanents()[&spirit].card), THEM);
    assert_eq!(pt_of(&game, spirit), pt(1, 1));
}

/// Groundchuck & Dirtbag's "Whenever you tap a land for mana, add {G}."
/// is a triggered mana ability (CR 605.1b), which never goes on the stack
/// (CR 605.4a): the engine refuses it rather than put it there.
#[test]
fn a_you_tap_for_mana_trigger_that_adds_mana_is_refused() {
    let (refused, _) = Game::reads(&card("Groundchuck & Dirtbag"));
    assert_eq!(
        refused.expect("refused").node,
        "a triggered mana ability on tapping for mana"
    );
}

/// Gaea's Cradle with no creature, enchanted by Wild Growth: the {G} it
/// makes is Wild Growth's, and the Cradle's own ability made none, so it
/// wasn't tapped for mana for "Whenever you tap a land for mana" (CR
/// 106.12a, 605.1b).
#[test]
fn mana_another_ability_adds_is_not_the_lands_own() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Gaea's Cradle", 20),
            ("Wild Growth", 10),
            ("Land Tithe", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 1),
            ("Gaea's Cradle", 1),
            ("Wild Growth", 1),
            ("Land Tithe", 1),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Land Tithe", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Gaea's Cradle");
    let cradle = creature(&game, "Gaea's Cradle").unwrap();
    cast(&mut game, "Wild Growth", Some(vec![Target::Object(cradle)]));
    while !game.stack().is_empty() {
        resolve(&mut game);
    }
    let aura = creature(&game, "Wild Growth").expect("Wild Growth entered");
    assert_eq!(game.attached_to(aura), Some(cradle));
    assert_eq!(game.player(ME).life(), 21, "the Forest was tapped for mana");
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let tap = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == cradle))
        .copied()
        .expect("the Cradle activates");
    step(&mut game, Answer::Act(tap));
    assert_eq!(game.player(ME).pool().total(), 1, "Wild Growth's {{G}}");
    assert!(
        game.stack().is_empty(),
        "the Cradle made no mana of its own"
    );
}

/// A token is made by you or a target player; Beast Within's "Its
/// controller creates a 3/3 green Beast creature token." names a player
/// the lowering doesn't follow yet, and refuses by name.
#[test]
fn a_token_created_by_another_player_is_refused() {
    let (refused, _) = Game::reads(&card("Beast Within"));
    assert_eq!(
        refused.expect("refused").node,
        "a token created by Player::ControllerOf"
    );
}

/// "Whenever you tap a land for mana": a land its controller taps, not one
/// an opponent taps (CR 602.2, 106.12), and only when the ability makes
/// mana (CR 106.12a): Gaea's Cradle with no creature makes none.
#[test]
fn you_tap_for_mana_is_not_an_opponent_tapping() {
    let mut game = deal_both(
        &[("Forest", 30), ("Gaea's Cradle", 10), ("Land Tithe", 20)],
        &[("Forest", 60)],
        &[("Forest", 1), ("Gaea's Cradle", 1), ("Land Tithe", 1)],
        &[("Forest", 2)],
    );
    cast(&mut game, "Land Tithe", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    let theirs = creature(&game, "Forest").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let tap = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == theirs))
        .copied()
        .unwrap();
    step(&mut game, Answer::Act(tap));
    assert!(game.stack().is_empty(), "their Forest is not mine to tap");
    my_next_main(&mut game);
    play(&mut game, "Gaea's Cradle");
    let cradle = creature(&game, "Gaea's Cradle").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let tap = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == cradle))
        .copied()
        .expect("Gaea's Cradle activates with no creature");
    assert!(matches!(tap, Action::Mana(m) if m.adds.is_empty()));
    step(&mut game, Answer::Act(tap));
    assert!(
        game.stack().is_empty(),
        "no mana made, so not tapped for mana"
    );
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let mine = game
        .permanents()
        .iter()
        .find(|(id, p)| {
            game.card(p.card).is_some_and(|t| t.name == "Forest")
                && game.characteristics()[*id].controller == ME
        })
        .map(|(id, _)| *id)
        .unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let tap = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == mine))
        .copied()
        .unwrap();
    step(&mut game, Answer::Act(tap));
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 21);
}

/// CR 118.12a: Mana Leak counters the spell unless its controller pays
/// {3}; declining, it is countered, and paying, it resolves.
#[test]
fn mana_leak_counters_unless_its_controller_pays() {
    for pays in [false, true] {
        let mut game = deal_both(
            &[("Island", 40), ("Mana Leak", 20)],
            &[("Forest", 40), ("Grizzly Bears", 20)],
            &[("Island", 2), ("Mana Leak", 1)],
            &[("Forest", 5), ("Grizzly Bears", 1)],
        );
        play(&mut game, "Island");
        for _ in 0..4 {
            pass_until(&mut game, THEM, Step::PrecombatMain);
            play_as(&mut game, THEM, "Forest");
            my_next_main(&mut game);
            if in_hand(&game, ME, "Island").is_some() {
                play(&mut game, "Island");
            }
        }
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Forest");
        let bears = in_hand(&game, THEM, "Grizzly Bears").unwrap();
        cast_as(&mut game, THEM, "Grizzly Bears", None);
        // They pass priority to me with Bears on the stack.
        step(&mut game, Answer::Act(Action::Pass));
        let leak = in_hand(&game, ME, "Mana Leak").unwrap();
        cast(&mut game, "Mana Leak", Some(vec![Target::Spell(bears)]));
        let Decision::PayUnless {
            player,
            owed,
            actions,
            ..
        } = resolve(&mut game)
        else {
            panic!("{:?}", game.decision())
        };
        assert_eq!((player, owed.generic), (THEM, 3));
        if pays {
            let mut actions = actions;
            loop {
                let pay = actions
                    .iter()
                    .find(|a| matches!(a, Payment::Spend(_)))
                    .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
                    .copied()
                    .expect("three Forests untapped");
                let d = step(&mut game, Answer::Pay(pay));
                match d {
                    Decision::PayUnless { actions: a, .. } => actions = a,
                    _ => break,
                }
            }
            resolve(&mut game);
            assert!(creature(&game, "Grizzly Bears").is_some());
            assert!(game.countered().is_empty());
        } else {
            step(&mut game, Answer::Pay(Payment::Cancel));
            assert!(game.player(THEM).graveyard().contains(&bears));
            assert!(game.stack().is_empty());
            // CR 701.6a: the record the replay checks a log's
            // "counters [Grizzly Bears] with [Mana Leak]" against.
            assert_eq!(
                game.countered().iter().copied().collect::<Vec<_>>(),
                vec![(bears, leak)]
            );
        }
    }
}

/// As `pass_until`, declining every "may" on the way.
fn pass_until_declining(game: &mut Game, who: PlayerId, s: Step) {
    for _ in 0..1000 {
        match game.decision() {
            Decision::May { .. } => {
                step(game, Answer::May(false));
            }
            Decision::Priority { player, .. }
                if player == who && game.active() == who && game.step_now() == s =>
            {
                return;
            }
            Decision::Discard { count, hand, .. } => {
                step(game, Answer::Discard(hand[..count].to_vec()));
            }
            Decision::Attackers { .. } => {
                step(game, Answer::Attack(vec![]));
            }
            Decision::Blockers { .. } => {
                step(game, Answer::Block(vec![]));
            }
            _ => {
                step(game, Answer::Act(Action::Pass));
            }
        }
    }
    panic!("never reached {s:?}")
}

/// CR 608.2h, 118.12a: Circular Logic counters the spell unless its
/// controller pays {1} for each card in Circular Logic's controller's
/// graveyard, counted as it resolves, with Circular Logic itself still on
/// the stack (CR 608.2n).
#[test]
fn circular_logic_asks_one_for_each_card_in_its_controllers_graveyard() {
    for pays in [false, true] {
        let mut game = deal_both(
            &[("Island", 40), ("Circular Logic", 20)],
            &[("Forest", 40), ("Grizzly Bears", 20)],
            &[("Island", 2), ("Circular Logic", 1)],
            &[("Forest", 5), ("Grizzly Bears", 1)],
        );
        play(&mut game, "Island");
        let mut islands = 1;
        // Three Islands and no more, so the cleanup discards the rest.
        for _ in 0..2 {
            pass_until_declining(&mut game, THEM, Step::PrecombatMain);
            if in_hand(&game, THEM, "Forest").is_some() {
                play_as(&mut game, THEM, "Forest");
            }
            // A Circular Logic the cleanup discards is exiled by its
            // madness (CR 702.35a), and not cast: it goes to the graveyard.
            pass_until_declining(&mut game, THEM, Step::Upkeep);
            pass_until_declining(&mut game, ME, Step::PrecombatMain);
            if islands < 3 && in_hand(&game, ME, "Island").is_some() {
                play(&mut game, "Island");
                islands += 1;
            }
        }
        pass_until_declining(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Forest");
        let mine = game.player(ME).graveyard().len() as u32;
        assert!(mine > 0, "the cleanup discarded");
        assert_ne!(mine, game.player(THEM).graveyard().len() as u32);
        let bears = in_hand(&game, THEM, "Grizzly Bears").unwrap();
        cast_as(&mut game, THEM, "Grizzly Bears", None);
        step(&mut game, Answer::Act(Action::Pass));
        cast(
            &mut game,
            "Circular Logic",
            Some(vec![Target::Spell(bears)]),
        );
        let Decision::PayUnless {
            player,
            owed,
            actions,
            ..
        } = resolve(&mut game)
        else {
            panic!("{:?}", game.decision())
        };
        assert_eq!((player, owed.generic), (THEM, mine));
        if pays {
            let mut actions = actions;
            loop {
                let pay = actions
                    .iter()
                    .find(|a| matches!(a, Payment::Spend(_)))
                    .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
                    .copied()
                    .expect("Forests untapped");
                match step(&mut game, Answer::Pay(pay)) {
                    Decision::PayUnless { actions: a, .. } => actions = a,
                    _ => break,
                }
            }
            resolve(&mut game);
            assert!(creature(&game, "Grizzly Bears").is_some());
        } else {
            step(&mut game, Answer::Pay(Payment::Cancel));
            assert!(game.player(THEM).graveyard().contains(&bears));
        }
    }
}

/// CR 702.30a: echo triggers in the upkeep after the permanent came under
/// its controller's control, and it is sacrificed unless the echo is paid;
/// a turn later it doesn't trigger again.
#[test]
fn echo_is_paid_or_the_permanent_sacrificed_in_the_next_upkeep() {
    for pays in [false, true] {
        let mut game = deal(
            &[("Mountain", 40), ("Goblin Patrol", 20)],
            &[("Forest", 60)],
            &[("Mountain", 2), ("Goblin Patrol", 1)],
        );
        play(&mut game, "Mountain");
        cast(&mut game, "Goblin Patrol", None);
        resolve(&mut game);
        pass_until(&mut game, ME, Step::Upkeep);
        assert_eq!(game.stack().len(), 1, "echo triggers");
        let Decision::PayUnless { actions, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        if pays {
            let tap = actions
                .iter()
                .find(|a| matches!(a, Payment::Mana(_)))
                .copied()
                .unwrap();
            let Decision::PayUnless { actions, .. } = step(&mut game, Answer::Pay(tap)) else {
                panic!("{:?}", game.decision())
            };
            let spend = actions
                .iter()
                .find(|a| matches!(a, Payment::Spend(_)))
                .copied()
                .unwrap();
            step(&mut game, Answer::Pay(spend));
            assert!(creature(&game, "Goblin Patrol").is_some());
            my_next_main(&mut game);
            pass_until(&mut game, THEM, Step::Upkeep);
            pass_until(&mut game, ME, Step::Upkeep);
            assert!(game.stack().is_empty(), "no echo a turn later");
        } else {
            step(&mut game, Answer::Pay(Payment::Cancel));
            assert_eq!(creature(&game, "Goblin Patrol"), None);
        }
    }
}

/// CR 118.12a, 701.9a: Masticore's "At the beginning of your upkeep,
/// sacrifice this creature unless you discard a card": a card discarded
/// keeps it, and declining sacrifices it.
#[test]
fn masticore_is_sacrificed_in_the_upkeep_unless_a_card_is_discarded() {
    for discards in [false, true] {
        let mut game = deal(
            &[("Mountain", 40), ("Masticore", 20)],
            &[("Forest", 60)],
            &[("Mountain", 4), ("Masticore", 1)],
        );
        for _ in 0..3 {
            play(&mut game, "Mountain");
            my_next_main(&mut game);
        }
        play(&mut game, "Mountain");
        cast(&mut game, "Masticore", None);
        resolve(&mut game);
        assert!(creature(&game, "Masticore").is_some());
        pass_until(&mut game, THEM, Step::Upkeep);
        pass_until(&mut game, ME, Step::Upkeep);
        assert_eq!(game.stack().len(), 1, "its upkeep trigger");
        let hand = game.player(ME).hand().len();
        let Decision::DiscardUnless {
            player,
            legal,
            unsure,
            ..
        } = resolve(&mut game)
        else {
            panic!("{:?}", game.decision())
        };
        assert_eq!((player, legal.len(), unsure), (ME, hand, 0));
        if discards {
            step(&mut game, Answer::Pick(Some(legal[0])));
            assert!(creature(&game, "Masticore").is_some());
            assert_eq!(game.player(ME).hand().len(), hand - 1);
            assert!(game.player(ME).graveyard().contains(&legal[0]));
        } else {
            step(&mut game, Answer::Pick(None));
            assert_eq!(creature(&game, "Masticore"), None);
            assert_eq!(game.player(ME).hand().len(), hand);
        }
    }
}

/// CR 118.12a, 701.21a: Phyrexian Dreadnought's "sacrifice it unless you
/// sacrifice any number of creatures with total power 12 or greater":
/// Grizzly Bears alone are too little, Dreadnought itself is enough, and
/// sacrificing nothing has it sacrificed.
#[test]
fn phyrexian_dreadnought_is_sacrificed_unless_twelve_power_is() {
    for pays in [false, true] {
        let mut game = deal(
            &[
                ("Forest", 30),
                ("Grizzly Bears", 15),
                ("Phyrexian Dreadnought", 15),
            ],
            &[("Mountain", 60)],
            &[
                ("Forest", 2),
                ("Grizzly Bears", 1),
                ("Phyrexian Dreadnought", 1),
            ],
        );
        play(&mut game, "Forest");
        my_next_main(&mut game);
        play(&mut game, "Forest");
        cast(&mut game, "Grizzly Bears", None);
        resolve(&mut game);
        let bears = creature(&game, "Grizzly Bears").unwrap();
        my_next_main(&mut game);
        cast(&mut game, "Phyrexian Dreadnought", None);
        resolve(&mut game);
        let dreadnought = creature(&game, "Phyrexian Dreadnought").unwrap();
        assert_eq!(game.stack().len(), 1, "its enters trigger");
        let Decision::SacrificeUnless { legal, power, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        assert_eq!(power, 12);
        assert!(legal.contains(&bears) && legal.contains(&dreadnought));
        assert!(game.clone().step(Answer::Sacrifice(vec![bears])).is_err());
        let paid = if pays { vec![dreadnought] } else { vec![] };
        step(&mut game, Answer::Sacrifice(paid));
        assert_eq!(creature(&game, "Phyrexian Dreadnought"), None);
        assert_eq!(creature(&game, "Grizzly Bears"), Some(bears));
    }
}

/// CR 701.6a, 113.1c: Stifle counters Phyrexian Dreadnought's enters
/// trigger, an ability on the stack, so it is never sacrificed; with
/// nothing on the stack it has nothing to target and isn't offered (CR
/// 601.2c).
#[test]
fn stifle_counters_phyrexian_dreadnoughts_trigger() {
    let mut game = deal(
        &[
            ("Island", 30),
            ("Phyrexian Dreadnought", 15),
            ("Stifle", 15),
        ],
        &[("Mountain", 60)],
        &[("Island", 2), ("Phyrexian Dreadnought", 1), ("Stifle", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let stifle = in_hand(&game, ME, "Stifle").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(
        !actions.contains(&Action::Cast(stifle)),
        "nothing to target"
    );
    cast(&mut game, "Phyrexian Dreadnought", None);
    resolve(&mut game);
    let Some(StackObject::Trigger { seq, .. }) = game.stack().back().cloned() else {
        panic!("its enters trigger: {:?}", game.stack())
    };
    let Decision::Targets { slots, .. } =
        step(&mut game.clone(), Answer::Act(Action::Cast(stifle)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Ability(seq)]]);
    cast(&mut game, "Stifle", Some(vec![Target::Ability(seq)]));
    resolve(&mut game);
    assert!(game.stack().is_empty(), "the trigger is countered");
    assert!(game.player(ME).graveyard().contains(&stifle));
    assert!(creature(&game, "Phyrexian Dreadnought").is_some());
}

/// Solitary Confinement: its upkeep trigger asks for a discard (CR
/// 118.12a); while it is on the battlefield its controller skips their
/// draw step (CR 614.10), can't be targeted (CR 702.18a) and is dealt no
/// damage (CR 615.1a); sacrificed in the upkeep, the draw step is theirs
/// again (CR 614.10).
#[test]
fn solitary_confinement_skips_the_draw_gives_shroud_and_prevents_damage() {
    for discards in [true, false] {
        let mut game = deal_both(
            &[("Plains", 40), ("Solitary Confinement", 20)],
            &[("Mountain", 30), ("Jackal Pup", 15), ("Lightning Bolt", 15)],
            &[("Plains", 3), ("Solitary Confinement", 1)],
            &[("Mountain", 1), ("Jackal Pup", 1), ("Lightning Bolt", 1)],
        );
        play(&mut game, "Plains");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
        cast_as(&mut game, THEM, "Jackal Pup", None);
        resolve(&mut game);
        let pup = creature(&game, "Jackal Pup").unwrap();
        my_next_main(&mut game);
        play(&mut game, "Plains");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        to_attackers(&mut game);
        step(&mut game, Answer::Attack(vec![(pup, ME)]));
        through_combat(&mut game);
        assert_eq!(game.player(ME).life(), 18, "before it");
        my_next_main(&mut game);
        play(&mut game, "Plains");
        cast(&mut game, "Solitary Confinement", None);
        resolve(&mut game);
        assert!(creature(&game, "Solitary Confinement").is_some());
        pass_until(&mut game, THEM, Step::PrecombatMain);
        let bolt = in_hand(&game, THEM, "Lightning Bolt").unwrap();
        let Decision::Targets { slots, .. } =
            step(&mut game.clone(), Answer::Act(Action::Cast(bolt)))
        else {
            panic!("{:?}", game.decision())
        };
        assert!(!slots[0].contains(&Target::Player(ME)), "I have shroud");
        assert!(slots[0].contains(&Target::Player(THEM)));
        to_attackers(&mut game);
        step(&mut game, Answer::Attack(vec![(pup, ME)]));
        through_combat(&mut game);
        assert_eq!(game.player(ME).life(), 18, "its damage prevented");
        pass_until(&mut game, ME, Step::Upkeep);
        let Decision::DiscardUnless { legal, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        let hand = game.player(ME).hand().len();
        let answer = if discards { Some(legal[0]) } else { None };
        step(&mut game, Answer::Pick(answer));
        pass_until(&mut game, ME, Step::PrecombatMain);
        if discards {
            assert!(creature(&game, "Solitary Confinement").is_some());
            assert_eq!(game.player(ME).hand().len(), hand - 1, "no draw");
        } else {
            assert_eq!(creature(&game, "Solitary Confinement"), None);
            assert_eq!(game.player(ME).hand().len(), hand + 1, "drew");
        }
    }
}

/// CR 702.29a, 603.3: Gempalm Incinerator's "When you cycle this card,
/// you may have it deal X damage to target creature, where X is the
/// number of Goblins on the battlefield" triggers from the graveyard it is
/// discarded to, above the cycling, and counts the Goblins as it resolves.
#[test]
fn gempalm_incinerator_counts_goblins_when_cycled() {
    let mut game = deal_both(
        &[
            ("Mountain", 30),
            ("Gempalm Incinerator", 15),
            ("Raging Goblin", 15),
        ],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[
            ("Mountain", 3),
            ("Gempalm Incinerator", 1),
            ("Raging Goblin", 2),
        ],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let gempalm = in_hand(&game, ME, "Gempalm Incinerator").unwrap();
    step(&mut game, Answer::Act(Action::Cycle(gempalm)));
    while let Decision::Pay { actions, .. } = game.decision() {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        step(&mut game, Answer::Pay(pay));
    }
    let Decision::Targets { slots, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(slots[0].contains(&Target::Object(bears)));
    step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    assert_eq!(game.stack().len(), 2);
    let Decision::May { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::May(true));
    // Two Goblins, 2 damage: the Bears die.
    assert_eq!(creature(&game, "Grizzly Bears"), None);
}

/// CR 614.1c, 122.6, 118.3: Gemstone Mine enters with three mining
/// counters, each activation takes one off for a mana of any colour, and
/// the one that leaves none sacrifices it.
#[test]
fn gemstone_mine_runs_out_of_mining_counters() {
    let mut game = deal(
        &[("Gemstone Mine", 60)],
        &[("Forest", 60)],
        &[("Gemstone Mine", 1)],
    );
    play(&mut game, "Gemstone Mine");
    let mine = creature(&game, "Gemstone Mine").unwrap();
    let mining = chancellor_of_the_spires::model::Counter::Named("mining".into());
    assert_eq!(game.counters_on(mine, &mining), 3);
    for left in [2, 1, 0] {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        let tap = actions
            .iter()
            .find(|a| matches!(a, Action::Mana(m) if m.source == mine))
            .copied()
            .expect("offered while it has a counter and is untapped");
        step(&mut game, Answer::Act(tap));
        if left > 0 {
            assert_eq!(game.counters_on(mine, &mining), left);
            my_next_main(&mut game);
        }
    }
    assert_eq!(creature(&game, "Gemstone Mine"), None);
}

/// CR 305.2a: with Exploration I may play a second land this turn, not a
/// third.
#[test]
fn exploration_lets_me_play_an_additional_land() {
    let mut game = deal(
        &[("Forest", 40), ("Exploration", 20)],
        &[("Forest", 60)],
        &[("Forest", 3), ("Exploration", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Exploration", None);
    resolve(&mut game);
    play(&mut game, "Forest");
    assert!(in_hand(&game, ME, "Forest").is_some());
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(!actions.iter().any(|a| matches!(a, Action::PlayLand(_))));
}

/// CR 602.5, 602.5b: Hired Claw's "{1}{R}: Put a +1/+1 counter on this
/// creature. Activate only if an opponent lost life this turn and only once
/// each turn" isn't offered until they have lost life, then once.
#[test]
fn hired_claw_grows_once_after_an_opponent_lost_life() {
    let mut game = deal(
        &[("Mountain", 40), ("Hired Claw", 10), ("Lightning Bolt", 10)],
        &[("Forest", 60)],
        &[("Mountain", 3), ("Hired Claw", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Hired Claw", None);
    resolve(&mut game);
    let claw = creature(&game, "Hired Claw").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let grow = |game: &Game| match game.decision() {
        Decision::Priority { actions, .. } => actions
            .into_iter()
            .find(|a| matches!(a, Action::Activate(x) if x.source == claw)),
        _ => None,
    };
    assert_eq!(grow(&game), None, "no one has lost life");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    let a = grow(&game).expect("they lost life");
    step(&mut game, Answer::Act(a));
    while let Decision::Pay { actions, .. } = game.decision() {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(pt_of(&game, claw), pt(2, 3));
    assert_eq!(grow(&game), None, "once each turn");
}

/// CR 601.2f: Temur Battlecrier's "During your turn, spells you cast cost
/// {1} less to cast for each creature you control with power 4 or
/// greater" counts itself, a 4/3, so Grizzly Bears costs {G}.
#[test]
fn temur_battlecrier_discounts_my_spells_for_each_big_creature() {
    let mut game = deal(
        &[
            ("Forest", 15),
            ("Island", 15),
            ("Mountain", 15),
            ("Temur Battlecrier", 8),
            ("Grizzly Bears", 7),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 2),
            ("Island", 1),
            ("Mountain", 1),
            ("Temur Battlecrier", 1),
            ("Grizzly Bears", 1),
        ],
    );
    assert_eq!(owed_for(&mut game, ME, "Grizzly Bears"), "{1}{G}");
    for land in ["Forest", "Island"] {
        play(&mut game, land);
        my_next_main(&mut game);
    }
    play(&mut game, "Mountain");
    cast(&mut game, "Temur Battlecrier", None);
    resolve(&mut game);
    assert_eq!(owed_for(&mut game, ME, "Grizzly Bears"), "{G}");
}

/// CR 701.9a, 608.2c: Gerrard's Verdict's "Target player discards two
/// cards. You gain 3 life for each land card discarded this way" counts
/// the lands among the two they chose.
#[test]
fn gerrards_verdict_gains_life_for_each_land_discarded() {
    let mut game = deal_both(
        &[("Plains", 20), ("Swamp", 20), ("Gerrard's Verdict", 20)],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Plains", 1), ("Swamp", 1), ("Gerrard's Verdict", 1)],
        &[("Forest", 1), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(
        &mut game,
        "Gerrard's Verdict",
        Some(vec![Target::Player(THEM)]),
    );
    let Decision::Discard { player, hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, THEM);
    let forest = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Forest")
        .unwrap();
    let bears = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Grizzly Bears")
        .unwrap();
    step(&mut game, Answer::Discard(vec![forest, bears]));
    assert_eq!(game.player(ME).life(), 23);
}

/// CR 601.2b, 702.33a, 702.33d: Burst Lightning's "Kicker {4}" is
/// announced as it is cast, adds {4} to its cost, and "If this spell was
/// kicked, it deals 4 damage instead" has the spell deal 4 to the target
/// it chose, rather than 2.
#[test]
fn burst_lightning_deals_four_if_kicked_and_two_if_not() {
    let mut game = deal(
        &[("Mountain", 40), ("Burst Lightning", 20)],
        &[("Forest", 60)],
        &[("Mountain", 5), ("Burst Lightning", 2)],
    );
    play(&mut game, "Mountain");
    for _ in 0..4 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    let bolt = in_hand(&game, ME, "Burst Lightning").unwrap();
    let kick = |game: &mut Game, kicked: bool| {
        let d = step(game, Answer::Act(Action::Cast(bolt)));
        let Decision::Kicker { cost, .. } = d else {
            panic!("{d:?}")
        };
        assert_eq!(cost.to_string(), "{4}");
        let d = step(game, Answer::Kick(kicked));
        assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
        let Decision::Pay { owed, .. } = step(game, Answer::Targets(vec![Target::Player(THEM)]))
        else {
            panic!()
        };
        owed.to_string()
    };
    let mut unkicked = game.clone();
    assert_eq!(kick(&mut unkicked, false), "{R}");
    let mut kicked = game.clone();
    assert_eq!(kick(&mut kicked, true), "{4}{R}");
    for (game, life) in [(&mut unkicked, 18), (&mut kicked, 16)] {
        while let Decision::Pay { actions, .. } = game.decision() {
            let pay = actions
                .iter()
                .find(|a| matches!(a, Payment::Spend(_)))
                .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
                .copied()
                .unwrap();
            step(game, Answer::Pay(pay));
        }
        resolve(game);
        assert_eq!(game.player(THEM).life(), life);
    }
}

/// CR 303.4a, 608.3c, 605.1b, 605.4a: Wild Growth targets a land as it is
/// cast and enters attached to it, and the land then taps for an
/// additional {G}, added at once; CR 704.5m: when the land is destroyed,
/// the Aura is attached to nothing and goes to the graveyard.
#[test]
fn wild_growth_enchants_a_land_that_then_taps_for_two() {
    let mut game = deal_both(
        &[("Forest", 40), ("Wild Growth", 20)],
        &[("Mountain", 40), ("Stone Rain", 20)],
        &[("Forest", 2), ("Wild Growth", 1)],
        &[("Mountain", 3), ("Stone Rain", 1)],
    );
    play(&mut game, "Forest");
    let forest = creature(&game, "Forest").expect("a Forest");
    let growth = in_hand(&game, ME, "Wild Growth").unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Cast(growth))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Object(forest)]]);
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(forest)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    let aura = creature(&game, "Wild Growth").expect("Wild Growth entered");
    assert_eq!(game.attached_to(aura), Some(forest));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    // The enchanted Forest makes {G}{G}, the other {G}.
    let mut made: Vec<(chancellor_of_the_spires::model::ObjectId, u32)> = game
        .mana_options(ME)
        .iter()
        .map(|a| (a.source, a.adds.total()))
        .collect();
    made.sort();
    assert_eq!(made.len(), 2);
    assert!(made.contains(&(forest, 2)), "{made:?}");
    let to = game
        .mana_options(ME)
        .into_iter()
        .find(|a| a.source == forest)
        .unwrap();
    step(&mut game, Answer::Act(Action::Mana(to)));
    assert_eq!(game.player(ME).pool().total(), 2);
    // Stone Rain destroys it, and Wild Growth follows (CR 704.5m).
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Stone Rain",
        Some(vec![Target::Object(forest)]),
    );
    resolve(&mut game);
    assert!(game.permanents().get(&forest).is_none());
    assert!(creature(&game, "Wild Growth").is_none());
    assert_eq!(named(&game, game.player(ME).graveyard(), "Wild Growth"), 1);
}

/// CR 504.1, 504.2, 121.2, 119.4: Sylvan Library's "At the beginning of
/// your draw step, you may draw two additional cards. If you do, choose
/// two cards in your hand drawn this turn. For each of those cards, pay 4
/// life or put the card on top of your library." Taken, it offers the
/// three cards drawn this turn and none from before; the first chosen is
/// paid for and stays, the second goes back on top.
#[test]
fn sylvan_library_keeps_a_card_for_4_life_and_puts_the_other_back() {
    let mut game = deal(
        &[("Forest", 30), ("Sylvan Library", 30)],
        &[("Island", 60)],
        &[("Forest", 2), ("Sylvan Library", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Sylvan Library", None);
    resolve(&mut game);
    let before: Vec<CardId> = game.player(ME).hand().iter().copied().collect();
    let library = to_may(&mut game);
    assert_eq!(game.card(library).unwrap().name, "Sylvan Library");
    assert_eq!((game.active(), game.step_now()), (ME, Step::Draw));
    let Decision::ChooseAmong { cards, n, .. } = step(&mut game, Answer::May(true)) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((cards.len(), n), (3, 2));
    assert!(cards.iter().all(|c| !before.contains(c)));
    let (kept, back) = (cards[0], cards[2]);
    let Decision::PayLifeOr { player, life, .. } =
        step(&mut game, Answer::Choose(vec![kept, back]))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, life), (ME, 4));
    assert!(matches!(
        step(&mut game, Answer::PayLife(true)),
        Decision::PayLifeOr { .. }
    ));
    step(&mut game, Answer::PayLife(false));
    assert_eq!(game.player(ME).life(), 16);
    assert!(game.player(ME).hand().contains(&kept));
    assert!(game.player(ME).hand().contains(&cards[1]));
    assert!(!game.player(ME).hand().contains(&back));
    assert_eq!(game.player(ME).library().front(), Some(&back));
}

/// The activations of `source` offered to me now.
fn equips(game: &Game, source: chancellor_of_the_spires::model::ObjectId) -> Vec<Activation> {
    match game.decision() {
        Decision::Priority { actions, .. } => actions
            .iter()
            .filter_map(|a| match a {
                Action::Activate(x) if x.source == source => Some(*x),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// CR 702.6a, 602.5d, 301.5c, 704.5n: Bonesplitter's "Equip {1}" is
/// "{1}: Attach this permanent to target creature you control. Activate
/// only as a sorcery": not offered with a spell on the stack, it attaches
/// it to Grizzly Bears, which gets +2/+0, and when the Bears die it stays
/// on the battlefield unattached.
#[test]
fn bonesplitter_equips_at_sorcery_speed_and_stays_when_its_creature_dies() {
    let mut game = deal_both(
        &[("Forest", 30), ("Bonesplitter", 15), ("Grizzly Bears", 15)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Forest", 3), ("Bonesplitter", 1), ("Grizzly Bears", 1)],
        &[("Lightning Bolt", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Bonesplitter", None);
    resolve(&mut game);
    let splitter = creature(&game, "Bonesplitter").unwrap();
    assert!(equips(&game, splitter).is_empty(), "no creature to equip");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    assert!(equips(&game, splitter).is_empty(), "the stack isn't empty");
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    let [equip] = equips(&game, splitter)[..] else {
        panic!("equip is offered")
    };
    let mut d = step(&mut game, Answer::Act(Action::Activate(equip)));
    if matches!(d, Decision::Targets { .. }) {
        d = step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    }
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(game.attached_to(splitter), Some(bears));
    assert_eq!(pt_of(&game, bears), pt(4, 2));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Grizzly Bears").is_none());
    assert_eq!(game.attached_to(splitter), None);
    assert!(creature(&game, "Bonesplitter").is_some());
}

/// CR 103.6b, 603.7, 702.10: Chancellor of the Forge revealed from the
/// opening hand stays there, and at the beginning of the first upkeep, the
/// starting player's of turn 1, its delayed trigger creates a 1/1 red
/// Phyrexian Goblin with haste.
#[test]
fn chancellor_of_the_forge_revealed_makes_a_hasty_goblin_at_the_first_upkeep() {
    let mut found = None;
    for seed in 0..200 {
        let game = Game::start(Setup {
            format: Format::Constructed,
            decks: vec![
                deck(&[("Chancellor of the Forge", 20), ("Mountain", 40)]),
                deck(&[("Forest", 60)]),
            ],
            mulligans: false,
            seed,
        })
        .unwrap();
        if named(&game, game.player(ME).hand(), "Chancellor of the Forge") > 0 {
            found = Some(game);
            break;
        }
    }
    let mut game = found.expect("a seed");
    let Decision::OpeningHand { player, cards } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    step(&mut game, Answer::Begin(vec![cards[0]]));
    assert!(game.player(ME).hand().contains(&cards[0]));
    assert_eq!((game.turn(), game.step_now()), (1, Step::Upkeep));
    assert_eq!(game.stack().len(), 1, "the delayed trigger");
    resolve(&mut game);
    let goblins: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name.contains("Phyrexian Goblin"))
        })
        .map(|(id, _)| *id)
        .collect();
    let [goblin] = goblins[..] else {
        panic!("one token: {goblins:?}")
    };
    let chars = &game.characteristics()[&goblin];
    assert_eq!(chars.pt, Some(pt(1, 1)));
    assert!(chars.has(chancellor_of_the_spires::model::Keyword::Haste));
}

/// CR 118.9, 701.21a, 701.23a, 701.23d: Flare of Cultivation cast by
/// sacrificing a nontoken green creature rather than paying its mana
/// cost, then "Search your library for up to two basic land cards, reveal
/// those cards, put one onto the battlefield tapped and the other into
/// your hand": the second search can't find the card the first did, and
/// of the two, the one chosen enters tapped and the other goes to hand.
#[test]
fn flare_of_cultivation_sacrifices_an_elf_and_finds_two_lands() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Island", 20),
            ("Flare of Cultivation", 10),
            ("Llanowar Elves", 10),
        ],
        &[("Swamp", 60)],
        &[
            ("Forest", 1),
            ("Flare of Cultivation", 1),
            ("Llanowar Elves", 1),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Llanowar Elves", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let flare = in_hand(&game, ME, "Flare of Cultivation").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let alt = actions
        .into_iter()
        .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == flare))
        .expect("the sacrifice is offered");
    step(&mut game, Answer::Act(alt));
    if matches!(game.decision(), Decision::Pay { .. }) {
        step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::Sacrifice { legal, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(legal, vec![creature(&game, "Llanowar Elves").unwrap()]);
    step(&mut game, Answer::Sacrifice(legal));
    let Decision::Search { known, reveals, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert!(reveals);
    let by_name = |game: &Game, known: &[CardId], n: &str| {
        known
            .iter()
            .copied()
            .find(|c| game.card(*c).is_some_and(|t| t.name == n))
            .unwrap()
    };
    let island = by_name(&game, &known, "Island");
    let Decision::Search { known, .. } = step(&mut game, Answer::Find(Found::Card(island))) else {
        panic!("{:?}", game.decision())
    };
    assert!(!known.contains(&island), "found already");
    assert!(game
        .clone()
        .step(Answer::Find(Found::Card(island)))
        .is_err());
    let forest = by_name(&game, &known, "Forest");
    let Decision::ChooseAmong { cards, n, .. } = step(&mut game, Answer::Find(Found::Card(forest)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((cards, n), (vec![island, forest], 1));
    step(&mut game, Answer::Choose(vec![forest]));
    assert!(game.player(ME).hand().contains(&island));
    let entered = game
        .permanents()
        .iter()
        .find(|(_, p)| p.card == forest)
        .map(|(_, p)| p.tapped);
    assert_eq!(entered, Some(true));
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Llanowar Elves"),
        1
    );
}

/// CR 608.2h, 121.2: Accumulated Knowledge counts the cards named
/// Accumulated Knowledge in all graveyards as it resolves, itself still on
/// the stack and so not one of them: the first draws one, the second two.
#[test]
fn accumulated_knowledge_draws_one_more_for_each_in_a_graveyard() {
    let mut game = deal(
        &[("Island", 30), ("Accumulated Knowledge", 30)],
        &[("Forest", 60)],
        &[("Island", 2), ("Accumulated Knowledge", 2)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let hand = game.player(ME).hand().len();
    cast(&mut game, "Accumulated Knowledge", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand);
    my_next_main(&mut game);
    let hand = game.player(ME).hand().len();
    cast(&mut game, "Accumulated Knowledge", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand + 1);
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Accumulated Knowledge"),
        2
    );
}

/// CR 207.2c, 611.3a: threshold, an ability word, so Nimble Mongoose gets +2/+2 while
/// there are seven or more cards in its controller's graveyard, read as
/// the layers apply, here the cards discarded to hand size.
#[test]
fn threshold_grows_nimble_mongoose_from_the_seventh_card_in_the_graveyard() {
    let mut game = deal(
        &[("Forest", 30), ("Nimble Mongoose", 30)],
        &[("Forest", 60)],
        &[("Forest", 1), ("Nimble Mongoose", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Nimble Mongoose", None);
    resolve(&mut game);
    let mongoose = creature(&game, "Nimble Mongoose").unwrap();
    while game.player(ME).graveyard().len() < 6 {
        assert_eq!(pt_of(&game, mongoose), pt(1, 1));
        my_next_main(&mut game);
    }
    assert_eq!(pt_of(&game, mongoose), pt(1, 1));
    my_next_main(&mut game);
    assert_eq!(game.player(ME).graveyard().len(), 7);
    assert_eq!(pt_of(&game, mongoose), pt(3, 3));
}

/// CR 118.9, 601.2h: Gush cast for its alternative cost returns two
/// Islands its caster controls to their owner's hand, a tapped one too,
/// and pays no mana; it isn't offered with fewer than two.
#[test]
fn gush_returns_two_islands_rather_than_pay_its_mana_cost() {
    let mut game = deal(
        &[("Island", 40), ("Gush", 20)],
        &[("Swamp", 60)],
        &[("Island", 2), ("Gush", 1)],
    );
    let gush = in_hand(&game, ME, "Gush").unwrap();
    let offered = |game: &Game| {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        actions
            .into_iter()
            .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == gush))
    };
    play(&mut game, "Island");
    assert!(offered(&game).is_none(), "one Island isn't two");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let hand = game.player(ME).hand().len();
    let alt = offered(&game).expect("offered");
    step(&mut game, Answer::Act(alt));
    if matches!(game.decision(), Decision::Pay { .. }) {
        step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::ReturnToHand { count, legal, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((count, legal.len()), (2, 2));
    step(&mut game, Answer::ReturnToHand(legal));
    assert_eq!(game.returned(), 2);
    resolve(&mut game);
    // Gush gone, two Islands back and two cards drawn.
    assert_eq!(game.player(ME).hand().len(), hand - 1 + 2 + 2);
    assert!(named(&game, game.player(ME).hand(), "Island") >= 2);
    assert!(game.permanents().is_empty());
}

/// CR 614.12a, 607.2d, 205.3m: Engineered Plague's creature type is chosen
/// before it enters, only a creature type, and "the chosen type" is that
/// one: Grizzly Bears, a Bear, gets -1/-1.
#[test]
fn engineered_plague_shrinks_the_creature_type_chosen_as_it_enters() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Engineered Plague", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Swamp", 3), ("Engineered Plague", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Engineered Plague", None);
    let Decision::ChooseCreatureType { player, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    assert!(
        creature(&game, "Engineered Plague").is_none(),
        "not there yet"
    );
    assert!(game.step(Answer::CreatureType("Island".into())).is_err());
    step(&mut game, Answer::CreatureType("Bear".into()));
    assert_eq!(pt_of(&game, bears), pt(1, 1));
}

/// CR 613.4c, 613.1f, 205.3m: Kaheera's "Each other creature you control
/// that's a Cat, Elemental, Nightmare, Dinosaur, or Beast gets +1/+1 and
/// has vigilance" pumps Savannah Lions, a Cat, and Raptor Companion, a
/// Dinosaur, but not Benevolent Bodyguard, a Human Cleric, nor Kaheera
/// itself.
#[test]
fn kaheera_pumps_only_the_other_creatures_of_its_types() {
    use chancellor_of_the_spires::model::Keyword;
    let mut game = deal(
        &[
            ("Plains", 30),
            ("Savannah Lions", 10),
            ("Benevolent Bodyguard", 5),
            ("Raptor Companion", 5),
            ("Kaheera, the Orphanguard", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 3),
            ("Savannah Lions", 1),
            ("Benevolent Bodyguard", 1),
            ("Raptor Companion", 1),
            ("Kaheera, the Orphanguard", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let lions = creature(&game, "Savannah Lions").unwrap();
    assert_eq!(pt_of(&game, lions), pt(2, 1));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Kaheera, the Orphanguard", None);
    resolve(&mut game);
    let kaheera = creature(&game, "Kaheera, the Orphanguard").unwrap();
    assert_eq!(pt_of(&game, lions), pt(3, 2));
    assert!(game.characteristics()[&lions].has(Keyword::Vigilance));
    assert_eq!(pt_of(&game, kaheera), pt(3, 2));
    my_next_main(&mut game);
    cast(&mut game, "Raptor Companion", None);
    resolve(&mut game);
    // A Dinosaur, the fourth of its types.
    let raptor = creature(&game, "Raptor Companion").unwrap();
    assert_eq!(pt_of(&game, raptor), pt(4, 2));
    cast(&mut game, "Benevolent Bodyguard", None);
    resolve(&mut game);
    let bodyguard = creature(&game, "Benevolent Bodyguard").unwrap();
    assert_eq!(pt_of(&game, bodyguard), pt(1, 1));
    assert!(!game.characteristics()[&bodyguard].has(Keyword::Vigilance));
}

/// Brenard's "creature you control that's a Food or a Golem" names Food,
/// an artifact type (CR 205.3g), which no creature type would match: the
/// filter refuses rather than read it as one.
#[test]
fn a_creature_filter_thats_a_noncreature_subtype_is_refused() {
    let text = CardText {
        oracle: Oracle::OneFace(
            "Each other creature you control that's a Food or a Golem gets +1/+1.".into(),
        ),
        ..card("Kaheera, the Orphanguard")
    };
    let (refused, _) = Game::reads(&text);
    assert_eq!(refused.expect("refused").node, "ThatIs");
}

/// Plague Engineer's "Creatures of the chosen type your opponents control
/// get -1/-1" spares its controller's own.
#[test]
fn plague_engineer_shrinks_only_the_opponents_creatures_of_the_chosen_type() {
    let mut game = deal_both(
        &[
            ("Swamp", 20),
            ("Forest", 10),
            ("Plague Engineer", 15),
            ("Grizzly Bears", 15),
        ],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[
            ("Swamp", 2),
            ("Forest", 1),
            ("Plague Engineer", 1),
            ("Grizzly Bears", 1),
        ],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let mine = creature(&game, "Grizzly Bears").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let theirs = game
        .permanents()
        .iter()
        .find(|(id, p)| {
            **id != mine && game.card(p.card).is_some_and(|t| t.name == "Grizzly Bears")
        })
        .map(|(id, _)| *id)
        .unwrap();
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Plague Engineer", None);
    resolve(&mut game);
    step(&mut game, Answer::CreatureType("Bear".into()));
    assert_eq!(pt_of(&game, theirs), pt(1, 1));
    assert_eq!(pt_of(&game, mine), pt(2, 2));
}

/// Cast `name` from my hand face down by its morph ability, paying with
/// the first payment as `cast` does: a face-down spell on the stack.
fn cast_face_down(game: &mut Game, name: &str) -> CardId {
    let c = in_hand(game, ME, name).expect("in hand");
    let mut d = step(game, Answer::Act(Action::CastFaceDown(c)));
    while let Decision::Pay { actions, owed, .. } = d {
        assert_eq!(
            owed.to_string(),
            "{3}",
            "CR 702.37c: {{3}} rather than its mana cost"
        );
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
    c
}

/// Turn the face-down permanent face up for its morph cost, paying as
/// `cast` does.
fn turn_face_up(game: &mut Game, id: chancellor_of_the_spires::model::ObjectId) -> Decision {
    let mut d = step(game, Answer::Act(Action::TurnFaceUp(id)));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
    d
}

fn face_down_of(game: &Game, card: CardId) -> chancellor_of_the_spires::model::ObjectId {
    game.permanents()
        .iter()
        .find(|(_, p)| p.card == card)
        .map(|(id, _)| *id)
        .expect("on the battlefield")
}

/// CR 702.37c, 708.2a, 702.37e, 708.8: Exalted Angel cast face down for
/// {3} is a 2/2 creature with no abilities or mana value, which attacks
/// without its lifelink-like trigger; turned face up for {2}{W}{W} without
/// the stack, it is the same creature, a 4/5 flier that can still attack,
/// and "Whenever this creature deals damage, you gain that much life"
/// gains me the 4 it deals.
#[test]
fn exalted_angel_face_down_is_a_2_2_until_turned_face_up_for_its_morph_cost() {
    let mut game = deal(
        &[("Plains", 40), ("Exalted Angel", 20)],
        &[("Forest", 60)],
        &[("Plains", 4), ("Exalted Angel", 1)],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let angel = cast_face_down(&mut game, "Exalted Angel");
    assert!(game.face_down_on_stack(angel));
    resolve(&mut game);
    let id = face_down_of(&game, angel);
    assert!(game.permanents()[&id].face_down);
    let chars = &game.characteristics()[&id];
    assert_eq!(chars.pt, Some(pt(2, 2)));
    assert!(chars.abilities.is_empty() && chars.colors.is_empty() && chars.subtypes.is_empty());
    assert_eq!(chars.mana_value, 0);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let (can, _) = to_attackers(&mut game);
    assert_eq!(can, vec![id]);
    step(&mut game, Answer::Attack(vec![(id, THEM)]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    assert_eq!(game.player(ME).life(), 20, "face down it has no trigger");
    // Postcombat, with four untapped Plains.
    let d = turn_face_up(&mut game, id);
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert!(
        game.stack().is_empty(),
        "CR 702.37e: it doesn't use the stack"
    );
    assert!(!game.permanents()[&id].face_down);
    assert_eq!(pt_of(&game, id), pt(4, 5));
    my_next_main(&mut game);
    let (can, _) = to_attackers(&mut game);
    assert_eq!(
        can,
        vec![id],
        "the same object, under my control since before"
    );
    step(&mut game, Answer::Attack(vec![(id, THEM)]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 14);
    assert_eq!(game.player(ME).life(), 24);
}

/// CR 702.37e, 603.2: Nantuko Vigilante's "When this creature is turned
/// face up, destroy target artifact or enchantment" triggers as it is
/// turned face up, and only an artifact or an enchantment is a legal
/// target: Sol Ring is, a Forest isn't.
#[test]
fn nantuko_vigilante_turned_face_up_destroys_an_artifact() {
    let mut game = deal_both(
        &[("Forest", 40), ("Nantuko Vigilante", 20)],
        &[("Forest", 40), ("Sol Ring", 20)],
        &[("Forest", 4), ("Nantuko Vigilante", 1)],
        &[("Forest", 1), ("Sol Ring", 1)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Sol Ring", None);
    resolve(&mut game);
    let ring = creature(&game, "Sol Ring").expect("Sol Ring");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let vigilante = cast_face_down(&mut game, "Nantuko Vigilante");
    resolve(&mut game);
    let id = face_down_of(&game, vigilante);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let Decision::Targets { slots, .. } = turn_face_up(&mut game, id) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Object(ring)]]);
    step(&mut game, Answer::Targets(vec![Target::Object(ring)]));
    resolve(&mut game);
    assert!(creature(&game, "Sol Ring").is_none());
    assert_eq!(pt_of(&game, id), pt(3, 2));
}

/// Pay for the spell being cast with the first payment offered that
/// spends or taps, until it is paid.
fn pay(game: &mut Game, mut d: Decision) {
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
}

fn offered(game: &Game) -> Vec<Action> {
    match game.decision() {
        Decision::Priority { actions, .. } => actions,
        d => panic!("{d:?}"),
    }
}

/// CR 712.12, 712.8f, 712.11b–c, 712.8a: a modal double-faced card is
/// played as a land by its land face, which is up on the battlefield
/// and alone has characteristics there; its other face, a sorcery, is
/// cast by itself, and back in a graveyard the card is its front face.
#[test]
fn a_modal_double_faced_card_is_played_or_cast_by_either_face() {
    const PELAKKA: &str = "Pelakka Predation // Pelakka Caverns";
    let mut game = deal_both(
        &[("Swamp", 30), (PELAKKA, 30)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Swamp", 2), (PELAKKA, 2)],
        &[("Grizzly Bears", 1)],
    );
    let first = in_hand(&game, ME, PELAKKA).unwrap();
    let actions = offered(&game);
    // A sorcery face is no land, and a land face is never cast.
    assert!(actions.contains(&Action::PlayBack(first)));
    assert!(!actions.contains(&Action::PlayLand(first)));
    assert!(!actions.contains(&Action::CastBack(first)));
    step(&mut game, Answer::Act(Action::PlayBack(first)));
    let (id, perm) = game
        .permanents()
        .iter()
        .find(|(_, p)| p.card == first)
        .map(|(id, p)| (*id, p.clone()))
        .unwrap();
    assert!(perm.tapped, "Pelakka Caverns enters tapped");
    assert_eq!(game.side_up(first), Side::Back);
    let now = &game.characteristics()[&id];
    assert!(now.is(CardType::Land) && !now.is(CardType::Sorcery));
    assert_eq!(now.mana_value, 0);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let second = in_hand(&game, ME, PELAKKA).unwrap();
    assert!(offered(&game).contains(&Action::Cast(second)));
    let d = step(&mut game, Answer::Act(Action::Cast(second)));
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    let d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    pay(&mut game, d);
    let Decision::ChooseFromHand { legal, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    // Mana value 3 or greater: a Forest and Grizzly Bears are neither.
    assert!(legal.is_empty());
    step(&mut game, Answer::Pick(None));
    assert_eq!(named(&game, game.player(ME).graveyard(), PELAKKA), 1);
    assert_eq!(game.side_up(second), Side::Front);
}

/// CR 709.3a, 601.2c: a split card is cast by one half, and only that
/// half is evaluated. Dead targets a creature, so with none on the
/// battlefield it isn't offered, though the card's halves together are
/// an instant with no target of their own. (Gone the engine can't run,
/// and a card it can't run is offered to be refused by name as it is
/// cast.)
#[test]
fn a_split_card_is_cast_only_as_a_half_that_can_be() {
    const DEAD: &str = "Dead // Gone";
    let game = deal_both(
        &[("Mountain", 30), (DEAD, 30)],
        &[("Swamp", 60)],
        &[("Mountain", 1), (DEAD, 1)],
        &[],
    );
    let mut game = game;
    play(&mut game, "Mountain");
    let dead = in_hand(&game, ME, DEAD).unwrap();
    let actions = offered(&game);
    assert!(!actions.contains(&Action::Cast(dead)), "{actions:?}");
}

/// CR 709.3b, 709.4: Ice cast is Ice alone on the stack, its half's
/// name; resolved, the card in the graveyard is Fire // Ice again.
#[test]
fn a_split_card_is_its_half_on_the_stack_and_whole_after() {
    const FIRE: &str = "Fire // Ice";
    let mut game = deal_both(
        &[("Island", 30), (FIRE, 30)],
        &[("Swamp", 60)],
        &[("Island", 2), (FIRE, 1)],
        &[],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let ice = in_hand(&game, ME, FIRE).unwrap();
    assert_eq!(game.face_name(ice), Some(FIRE));
    let island = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Island"))
        .map(|(o, _)| *o)
        .unwrap();
    let d = step(&mut game, Answer::Act(Action::CastBack(ice)));
    let d = match d {
        Decision::Targets { .. } => step(&mut game, Answer::Targets(vec![Target::Object(island)])),
        d => panic!("{d:?}"),
    };
    pay(&mut game, d);
    assert_eq!(game.face_name(ice), Some("Ice"));
    assert_eq!(game.side_up(ice), Side::Back);
    resolve(&mut game);
    assert!(game.player(ME).graveyard().contains(&ice));
    assert_eq!(game.face_name(ice), Some(FIRE));
}

/// CR 709.3a: each half is evaluated by itself. Before any permanent
/// is on the battlefield, Fire ("one or two targets") may be cast at a
/// player and Ice ("Tap target permanent.") may not.
#[test]
fn each_half_of_a_split_card_is_evaluated_by_itself() {
    const FIRE: &str = "Fire // Ice";
    let game = deal_both(
        &[("Island", 30), (FIRE, 30)],
        &[("Swamp", 60)],
        &[(FIRE, 1)],
        &[],
    );
    assert!(game.permanents().is_empty());
    let fire = in_hand(&game, ME, FIRE).unwrap();
    let actions = offered(&game);
    assert!(actions.contains(&Action::Cast(fire)), "{actions:?}");
    assert!(!actions.contains(&Action::CastBack(fire)), "{actions:?}");
}

/// CR 709.4, 709.4b: in a hand a split card has both halves' mana costs
/// together, so Dead // Gone is mana value 4 there, and Pelakka
/// Predation's "a card from it with mana value 3 or greater" may choose
/// it, where Dead alone ({R}) or Gone ({2}{R}) is less.
#[test]
fn a_split_card_in_a_hand_has_its_halves_mana_value_together() {
    const DEAD: &str = "Dead // Gone";
    const PELAKKA: &str = "Pelakka Predation // Pelakka Caverns";
    let mut game = deal_both(
        &[("Mountain", 30), (DEAD, 30)],
        &[("Swamp", 40), (PELAKKA, 20)],
        &[("Mountain", 1), (DEAD, 1)],
        &[("Swamp", 3), (PELAKKA, 1)],
    );
    play(&mut game, "Mountain");
    for _ in 0..2 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Swamp");
        my_next_main(&mut game);
    }
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    let pelakka = in_hand(&game, THEM, PELAKKA).unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(pelakka)));
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    let d = step(&mut game, Answer::Targets(vec![Target::Player(ME)]));
    pay(&mut game, d);
    let Decision::ChooseFromHand { legal, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let split: Vec<CardId> = game
        .player(ME)
        .hand()
        .iter()
        .copied()
        .filter(|c| game.card(*c).is_some_and(|t| t.name == DEAD))
        .collect();
    assert!(!split.is_empty());
    assert_eq!(legal, split);
}

/// CR 709.4a: a split card has both its halves' names, and a player who
/// names one names the card: Cabal Therapy naming Gone discards each
/// Dead // Gone from the hand.
#[test]
fn a_split_card_is_called_by_either_half_s_name() {
    const DEAD: &str = "Dead // Gone";
    let mut game = deal_both(
        &[("Swamp", 30), ("Cabal Therapy", 30)],
        &[("Mountain", 30), (DEAD, 30)],
        &[("Swamp", 1), ("Cabal Therapy", 1)],
        &[(DEAD, 1)],
    );
    let held = named(&game, game.player(THEM).hand(), DEAD);
    play(&mut game, "Swamp");
    cast(&mut game, "Cabal Therapy", Some(vec![Target::Player(THEM)]));
    resolve(&mut game);
    let gone = card(DEAD).face(Side::Back).unwrap();
    assert_eq!(gone.name, "Gone");
    step(&mut game, Answer::Name(Box::new(gone)));
    assert_eq!(named(&game, game.player(THEM).hand(), DEAD), 0);
    assert_eq!(named(&game, game.player(THEM).graveyard(), DEAD), held);
}

/// CR 715.3, 715.3b, 715.3d, 715.4: an adventurer card cast as its
/// Adventure has only the Adventure's characteristics and instructions,
/// is exiled as it resolves rather than put into a graveyard, and its
/// caster may cast the creature from exile afterwards, its normal
/// characteristics.
#[test]
fn an_adventure_resolves_into_exile_and_the_creature_is_cast_from_there() {
    const VIPER: &str = "Scalding Viper // Steam Clean";
    let mut game = deal_both(
        &[("Island", 20), ("Mountain", 20), (VIPER, 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Island", 2), ("Mountain", 2), (VIPER, 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let held = named(&game, game.player(THEM).hand(), "Grizzly Bears");
    let viper = in_hand(&game, ME, VIPER).unwrap();
    assert!(offered(&game).contains(&Action::CastBack(viper)));
    let d = step(&mut game, Answer::Act(Action::CastBack(viper)));
    // On the stack it is Steam Clean, a sorcery of mana value 2.
    assert_eq!(game.side_up(viper), Side::Back);
    let d = match d {
        Decision::Targets { .. } => step(&mut game, Answer::Targets(vec![Target::Object(bears)])),
        d => panic!("{d:?}"),
    };
    pay(&mut game, d);
    resolve(&mut game);
    assert!(creature(&game, "Grizzly Bears").is_none());
    assert_eq!(
        named(&game, game.player(THEM).hand(), "Grizzly Bears"),
        held + 1
    );
    assert_eq!(named(&game, game.exile(), VIPER), 1);
    assert_eq!(game.adventuring(ME).collect::<Vec<_>>(), vec![viper]);
    assert_eq!(game.side_up(viper), Side::Front);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let actions = offered(&game);
    assert!(actions.contains(&Action::Cast(viper)));
    // Not as an Adventure again from exile (CR 715.3d).
    assert!(!actions.contains(&Action::CastBack(viper)));
    let d = step(&mut game, Answer::Act(Action::Cast(viper)));
    pay(&mut game, d);
    resolve(&mut game);
    let id = creature(&game, VIPER).expect("Scalding Viper on the battlefield");
    assert_eq!(game.characteristics()[&id].pt, Some(pt(2, 1)));
    assert_eq!(game.exile().len(), 0);
    assert_eq!(game.adventuring(ME).count(), 0);
}

const GLASSWRIGHT: &str = "Goblin Glasswright // Craft with Pride";

/// CR 722.3, 722.3a, 722.3c, 601.2i, 704.5e: a preparation card's prepare
/// spell is never cast from hand. Entered prepared, it has a copy of that
/// spell in exile, which its controller may cast at the spell's timing
/// and for its cost; casting it unprepares the permanent, and the copy,
/// resolved, ceases to exist.
#[test]
fn a_creature_that_enters_prepared_lets_its_controller_cast_a_copy_of_its_spell() {
    let mut game = deal(
        &[("Mountain", 40), (GLASSWRIGHT, 20)],
        &[("Forest", 60)],
        &[("Mountain", 3), (GLASSWRIGHT, 1)],
    );
    let glasswright = in_hand(&game, ME, GLASSWRIGHT).unwrap();
    play(&mut game, "Mountain");
    // {R} up, and Craft with Pride costs {R}: still not cast from hand.
    let actions = offered(&game);
    assert!(!actions.contains(&Action::CastBack(glasswright)));
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, GLASSWRIGHT, None);
    resolve(&mut game);
    assert!(creature(&game, GLASSWRIGHT).is_some());
    let copies = game.prepared(ME);
    let [copy] = copies.as_slice() else {
        panic!("{copies:?}")
    };
    let copy = *copy;
    assert_eq!(game.card(copy).unwrap().name, "Craft with Pride");
    assert!(game.exile().contains(&copy));
    assert!(game.prepared(THEM).is_empty());
    let treasures = |game: &Game| {
        game.permanents()
            .values()
            .filter(|p| {
                game.card(p.card)
                    .is_some_and(|t| t.name == "Treasure Token")
            })
            .count()
    };
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    assert!(offered(&game).contains(&Action::Cast(copy)));
    let d = step(&mut game, Answer::Act(Action::Cast(copy)));
    // Unprepared as it becomes cast (CR 601.2i).
    assert!(game.prepared(ME).is_empty());
    pay(&mut game, d);
    resolve(&mut game);
    assert_eq!(treasures(&game), 1);
    // Resolved, the copy is in no zone (CR 704.5e), nor cast again.
    assert!(!game.exile().contains(&copy));
    assert!(!game.player(ME).graveyard().contains(&copy));
    assert!(!offered(&game).contains(&Action::Cast(copy)));
}

/// CR 722.3c: the copy stays in exile only while its permanent is on the
/// battlefield prepared; the permanent gone, it ceases to exist and can't
/// be cast.
#[test]
fn a_prepared_permanent_that_leaves_takes_its_copy_with_it() {
    let mut game = deal_both(
        &[("Mountain", 40), (GLASSWRIGHT, 20)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Mountain", 2), (GLASSWRIGHT, 1)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, GLASSWRIGHT, None);
    resolve(&mut game);
    let id = creature(&game, GLASSWRIGHT).unwrap();
    let copy = game.prepared(ME)[0];
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(id)]),
    );
    resolve(&mut game);
    assert!(creature(&game, GLASSWRIGHT).is_none());
    assert!(game.prepared(ME).is_empty());
    assert!(!game.exile().contains(&copy));
}

/// CR 722.3a: a permanent with no prepare spell can't become prepared,
/// whatever its text says: a card of one face, or of two whose second is
/// an Adventure.
#[test]
fn a_creature_with_no_prepare_spell_doesnt_become_prepared() {
    for bear in ["Unprepared Bear", "Prepared Adventurer // Small Errand"] {
        let mut game = deal(
            &[("Forest", 40), (bear, 20)],
            &[("Forest", 60)],
            &[("Forest", 1), (bear, 1)],
        );
        play(&mut game, "Forest");
        let exiled = game.exile().len();
        cast(&mut game, bear, None);
        resolve(&mut game);
        assert!(creature(&game, bear).is_some(), "{bear}");
        assert!(game.prepared(ME).is_empty(), "{bear}");
        assert_eq!(game.exile().len(), exiled, "{bear}");
    }
}

/// CR 722.2b: a permanent copying a preparation card has its prepare
/// spell among the copied values, which the engine's don't keep: refused
/// as it would enter prepared, not entered unprepared.
#[test]
fn a_copy_of_a_card_with_a_prepare_spell_is_refused() {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Island", 20),
            (GLASSWRIGHT, 10),
            ("Phantasmal Image", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 1),
            ("Island", 1),
            (GLASSWRIGHT, 1),
            ("Phantasmal Image", 1),
        ],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, GLASSWRIGHT, None);
    resolve(&mut game);
    let glasswright = creature(&game, GLASSWRIGHT).unwrap();
    my_next_main(&mut game);
    cast(&mut game, "Phantasmal Image", None);
    let d = resolve(&mut game);
    let Decision::EnterAsCopy { of, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(of, vec![glasswright]);
    match game.step(Answer::Copy(Some(glasswright))) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(refusal.node, "a copy that may have a prepare spell")
        }
        other => panic!("{other:?}"),
    }
}

/// A prepare spell that is a permanent spell would resolve as a copy of
/// a card onto the battlefield, which the engine doesn't make: refused
/// as it would be prepared.
#[test]
fn a_prepare_spell_that_is_a_creature_is_refused() {
    let mut game = deal(
        &[("Forest", 40), ("Bear Preparer // Prepared Bear", 20)],
        &[("Forest", 60)],
        &[("Forest", 1), ("Bear Preparer // Prepared Bear", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Bear Preparer // Prepared Bear", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(
                refusal.node,
                "a prepare spell that isn't an instant or sorcery"
            )
        }
        other => panic!("{other:?}"),
    }
}

/// CR 701.27a, 712.8d–e, 712.18, 613.7g, 701.20a: Delver of Secrets
/// looks at the top card in its controller's upkeep and may reveal it;
/// an instant revealed transforms it into Insectile Aberration, the same
/// permanent with only its back face's characteristics but its front's
/// mana value. A land revealed, or nothing revealed, leaves it as it is.
#[test]
fn delver_of_secrets_transforms_when_it_reveals_an_instant() {
    const DELVER: &str = "Delver of Secrets // Insectile Aberration";
    let mut transformed = 0;
    let mut stayed = 0;
    for seed in 0..16 {
        let Ok(mut game) = Game::start(Setup {
            format: Format::Constructed,
            decks: vec![
                deck(&[("Island", 30), (DELVER, 10), ("Lightning Bolt", 20)]),
                deck(&[("Forest", 60)]),
            ],
            mulligans: false,
            seed,
        }) else {
            continue;
        };
        let hand = game.player(ME).hand().clone();
        if named(&game, &hand, DELVER) == 0 || named(&game, &hand, "Island") == 0 {
            continue;
        }
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Island");
        cast(&mut game, DELVER, None);
        resolve(&mut game);
        let id = creature(&game, DELVER).unwrap();
        let card = game.permanents()[&id].card;
        pass_until(&mut game, THEM, Step::PrecombatMain);
        let mut top = None;
        loop {
            match game.decision() {
                Decision::May { player, .. } => {
                    assert_eq!(player, ME);
                    top = game.player(ME).library().front().copied();
                    step(&mut game, Answer::May(true));
                }
                Decision::Priority { .. } if game.step_now() == Step::Draw => break,
                Decision::Discard { count, hand, .. } => {
                    step(&mut game, Answer::Discard(hand[..count].to_vec()));
                }
                Decision::Attackers { .. } => {
                    step(&mut game, Answer::Attack(vec![]));
                }
                Decision::Blockers { .. } => {
                    step(&mut game, Answer::Block(vec![]));
                }
                _ => {
                    step(&mut game, Answer::Act(Action::Pass));
                }
            }
        }
        let top = top.expect("its upkeep trigger asked");
        let instant = game.card(top).unwrap().name == "Lightning Bolt";
        let now = &game.characteristics()[&id];
        if instant {
            transformed += 1;
            assert_eq!(game.side_up(card), Side::Back);
            assert_eq!(game.face_name(card), Some("Insectile Aberration"));
            assert_eq!(now.pt, Some(pt(3, 2)));
            assert_eq!(now.mana_value, 1);
            assert!(game.permanents().contains_key(&id), "the same object");
        } else {
            stayed += 1;
            assert_eq!(game.side_up(card), Side::Front);
            assert_eq!(now.pt, Some(pt(1, 1)));
        }
    }
    assert!(transformed > 0 && stayed > 0, "{transformed} {stayed}");
}

/// The mana abilities offered to me now, by what each adds.
fn mana_offered(game: &Game) -> Vec<ManaPool> {
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) => Some(m.adds),
            _ => None,
        })
        .collect()
}

fn permanent_of(game: &Game, card: CardId) -> chancellor_of_the_spires::model::ObjectId {
    game.permanents()
        .iter()
        .find(|(_, p)| p.card == card)
        .map(|(id, _)| *id)
        .expect("on the battlefield")
}

/// CR 707.5, 614.1c, 614.12a: Vesuva may enter tapped as a copy of any
/// land on the battlefield, chosen before it enters; as a copy of
/// Cloudpost it is a Locus named Cloudpost, so each Cloudpost counts two
/// Loci. Declined, it enters untapped as itself, with nothing to tap for.
#[test]
fn vesuva_enters_tapped_as_a_copy_of_cloudpost_or_as_itself() {
    for copies in [true, false] {
        let mut game = deal(
            &[("Cloudpost", 20), ("Vesuva", 20), ("Forest", 20)],
            &[("Forest", 60)],
            &[("Cloudpost", 1), ("Vesuva", 1)],
        );
        play(&mut game, "Cloudpost");
        let cloudpost = creature(&game, "Cloudpost").unwrap();
        my_next_main(&mut game);
        let vesuva = in_hand(&game, ME, "Vesuva").unwrap();
        let d = step(&mut game, Answer::Act(Action::PlayLand(vesuva)));
        let Decision::EnterAsCopy {
            player, of, may, ..
        } = d
        else {
            panic!("{d:?}")
        };
        assert_eq!((player, may), (ME, true));
        assert_eq!(of, vec![cloudpost], "only a land, and not itself");
        step(&mut game, Answer::Copy(copies.then_some(cloudpost)));
        let id = permanent_of(&game, vesuva);
        assert_eq!(game.permanents()[&id].tapped, copies);
        let now = &game.characteristics()[&id];
        let locus = now
            .subtypes
            .iter()
            .any(|s| format!("{s:?}").contains("Locus"));
        assert_eq!(locus, copies);
        let name = game.card(vesuva).unwrap().name.clone();
        assert_eq!(name, if copies { "Cloudpost" } else { "Vesuva" });
        my_next_main(&mut game);
        let two = ManaPool::of([Mana::Colorless, Mana::Colorless]);
        let one = ManaPool::of([Mana::Colorless]);
        if copies {
            assert_eq!(mana_offered(&game), vec![two, two], "two Loci");
        } else {
            assert_eq!(mana_offered(&game), vec![one], "Vesuva adds nothing");
        }
    }
}

/// CR 707.5: Vesuva entering as a copy of Glimmerpost has its "When this
/// land enters" trigger, which counts both Loci.
#[test]
fn vesuva_as_glimmerpost_triggers_as_it_enters() {
    let mut game = deal(
        &[("Glimmerpost", 20), ("Vesuva", 20), ("Forest", 20)],
        &[("Forest", 60)],
        &[("Glimmerpost", 1), ("Vesuva", 1)],
    );
    play(&mut game, "Glimmerpost");
    resolve(&mut game);
    my_next_main(&mut game);
    let life = game.player(ME).life();
    let glimmerpost = creature(&game, "Glimmerpost").unwrap();
    let vesuva = in_hand(&game, ME, "Vesuva").unwrap();
    step(&mut game, Answer::Act(Action::PlayLand(vesuva)));
    step(&mut game, Answer::Copy(Some(glimmerpost)));
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), life + 2, "two Loci");
    assert_eq!(game.card(vesuva).unwrap().name, "Glimmerpost");
}

/// CR 707.4, 707.9a, 613.2a: Thespian's Stage becomes a copy of target
/// land, except it has that ability: a Cloudpost, the same permanent, that
/// can still become a copy of something else.
#[test]
fn thespians_stage_becomes_a_copy_of_cloudpost_and_keeps_its_ability() {
    let mut game = deal(
        &[("Cloudpost", 15), ("Thespian's Stage", 15), ("Forest", 30)],
        &[("Forest", 60)],
        &[("Cloudpost", 1), ("Thespian's Stage", 1), ("Forest", 2)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Cloudpost");
    my_next_main(&mut game);
    play(&mut game, "Thespian's Stage");
    let stage = creature(&game, "Thespian's Stage").unwrap();
    let card = game.permanents()[&stage].card;
    let cloudpost = creature(&game, "Cloudpost").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    let becomes = actions
        .iter()
        .find(|a| matches!(a, Action::Activate(x) if x.source == stage))
        .copied()
        .expect("its copy ability");
    let d = step(&mut game, Answer::Act(becomes));
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert!(slots[0].contains(&Target::Object(cloudpost)));
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(cloudpost)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| {
                actions.iter().find(
                    |a| matches!(a, Payment::Mana(m) if m.source != stage && m.source != cloudpost),
                )
            })
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert!(game.permanents().contains_key(&stage), "the same permanent");
    let text = game.card(card).unwrap();
    assert_eq!(text.name, "Cloudpost");
    let Oracle::OneFace(rules) = &text.oracle else {
        panic!()
    };
    assert!(rules.contains("becomes a copy of target land"), "{rules}");
    my_next_main(&mut game);
    let two = ManaPool::of([Mana::Colorless, Mana::Colorless]);
    let offered = mana_offered(&game);
    assert_eq!(
        offered.iter().filter(|m| **m == two).count(),
        2,
        "{offered:?}"
    );
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, Action::Activate(x) if x.source == stage)),
        "it still has the ability that made it a copy"
    );
}

/// CR 602.2b, 601.2h, 701.9a: Survival of the Fittest's "{G}, Discard a
/// creature card" discards one chosen among the creature cards in hand as
/// it is paid, then its mana; the search finds a creature card into hand.
#[test]
fn survival_of_the_fittest_discards_a_creature_card_to_search_for_one() {
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Survival of the Fittest", 10),
            ("Llanowar Elves", 20),
        ],
        &[("Swamp", 60)],
        &[
            ("Forest", 2),
            ("Survival of the Fittest", 1),
            ("Llanowar Elves", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Survival of the Fittest", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let survival = creature(&game, "Survival of the Fittest").expect("on the battlefield");
    let elves = in_hand(&game, ME, "Llanowar Elves").expect("dealt");
    let Decision::PayCards {
        count, legal, how, ..
    } = activate(&mut game, survival)
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(
        (count, how),
        (1, chancellor_of_the_spires::lower::PaidWith::Discard)
    );
    // Only creature cards: no Forest.
    assert!(legal
        .iter()
        .all(|c| game.card(*c).is_some_and(|t| t.name == "Llanowar Elves")));
    let mut d = step(&mut game, Answer::Choose(vec![elves]));
    assert!(game.player(ME).graveyard().contains(&elves));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a Forest");
        d = step(&mut game, Answer::Pay(pay));
    }
    let hand = game.player(ME).hand().len();
    let Decision::Search { known, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let found = known
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Llanowar Elves"))
        .expect("an Elves in the library");
    step(&mut game, Answer::Find(Found::Card(found)));
    assert_eq!(game.player(ME).hand().len(), hand + 1);
    assert!(game.player(ME).hand().contains(&found));
}

/// CR 602.2b, 601.2h: Grim Lavamancer's "{R}, {T}, Exile two cards from
/// your graveyard" isn't offered with one card there; with two it exiles
/// them as it is paid and deals 2 damage to its target.
#[test]
fn grim_lavamancer_exiles_two_cards_from_the_graveyard_to_deal_two_damage() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Grim Lavamancer", 10),
            ("Lightning Bolt", 20),
        ],
        &[("Swamp", 60)],
        &[
            ("Mountain", 2),
            ("Grim Lavamancer", 1),
            ("Lightning Bolt", 2),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Grim Lavamancer", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let lavamancer = creature(&game, "Grim Lavamancer").expect("on the battlefield");
    let offered = |game: &Game| {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        actions
            .iter()
            .any(|a| matches!(a, Action::Activate(x) if x.source == lavamancer))
    };
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    assert_eq!(game.player(ME).graveyard().len(), 1);
    assert!(!offered(&game), "one card in the graveyard isn't two");
    my_next_main(&mut game);
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    assert!(offered(&game));
    let Decision::Targets { .. } = activate(&mut game, lavamancer) else {
        panic!("{:?}", game.decision())
    };
    let Decision::PayCards { count, legal, .. } =
        step(&mut game, Answer::Targets(vec![Target::Player(THEM)]))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((count, legal.len()), (2, 2));
    let mut d = step(&mut game, Answer::Choose(legal));
    assert!(game.player(ME).graveyard().is_empty());
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a Mountain");
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 20 - 3 - 3 - 2);
}

/// CR 702.62a, 116.2f: Rift Bolt suspended for {R} is exiled with a time
/// counter, without the stack; at my next upkeep the counter comes off,
/// and as the last does I may cast it without paying its mana cost,
/// choosing its target then.
#[test]
fn rift_bolt_suspended_is_cast_free_at_my_next_upkeep() {
    let mut game = deal(
        &[("Mountain", 40), ("Rift Bolt", 20)],
        &[("Swamp", 60)],
        &[("Mountain", 1), ("Rift Bolt", 1)],
    );
    play(&mut game, "Mountain");
    let bolt = in_hand(&game, ME, "Rift Bolt").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(actions.contains(&Action::Suspend(bolt)));
    let mut d = step(&mut game, Answer::Act(Action::Suspend(bolt)));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a Mountain");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert!(game.stack().is_empty(), "a special action");
    assert_eq!(game.suspended().get(&bolt), Some(&1));
    assert!(game.exile().contains(&bolt));
    pass_until(&mut game, THEM, Step::Upkeep);
    // My upkeep: the counter's trigger, then the last one's "may".
    for _ in 0..40 {
        match game.decision() {
            Decision::May { card, .. } => {
                assert_eq!(card, bolt);
                break;
            }
            Decision::Discard { count, hand, .. } => {
                step(&mut game, Answer::Discard(hand[..count].to_vec()));
            }
            Decision::Attackers { .. } => {
                step(&mut game, Answer::Attack(vec![]));
            }
            Decision::Blockers { .. } => {
                step(&mut game, Answer::Block(vec![]));
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    }
    assert!(game.may_cast_suspended());
    let Decision::Targets { .. } = step(&mut game, Answer::May(true)) else {
        panic!("{:?}", game.decision())
    };
    let mut d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .copied()
            .expect("nothing to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert!(game.suspended().is_empty());
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 17);
    assert!(game.player(ME).graveyard().contains(&bolt));
}

/// CR 702.24a: cumulative upkeep puts an age counter on its permanent at
/// each of its controller's upkeeps, then asks the cost once for each age
/// counter: Elephant Grass's {1} paid in the first upkeep, {2} owed in the
/// second, and declined, sacrificing it.
#[test]
fn cumulative_upkeep_asks_its_cost_for_each_age_counter() {
    let mut game = deal(
        &[("Forest", 40), ("Elephant Grass", 20)],
        &[("Forest", 60)],
        &[("Forest", 1), ("Elephant Grass", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Elephant Grass", None);
    resolve(&mut game);
    let grass = creature(&game, "Elephant Grass").unwrap();
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, ME, Step::Upkeep);
    assert_eq!(game.stack().len(), 1, "cumulative upkeep triggers");
    let Decision::PayUnless { owed, actions, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(owed.to_string(), "{1}");
    let tap = actions
        .iter()
        .find(|a| matches!(a, Payment::Mana(_)))
        .copied()
        .unwrap();
    let Decision::PayUnless { actions, .. } = step(&mut game, Answer::Pay(tap)) else {
        panic!("{:?}", game.decision())
    };
    let spend = actions
        .iter()
        .find(|a| matches!(a, Payment::Spend(_)))
        .copied()
        .unwrap();
    step(&mut game, Answer::Pay(spend));
    assert!(game.permanents().contains_key(&grass));
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, ME, Step::Upkeep);
    let Decision::PayUnless { owed, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(owed.to_string(), "{2}", "two age counters");
    step(&mut game, Answer::Pay(Payment::Cancel));
    assert!(!game.permanents().contains_key(&grass));
}

/// CR 508.1c, 508.1h–j: Elephant Grass's "Black creatures can't attack
/// you" makes an attack by Walking Corpse illegal, and "Nonblack creatures
/// can't attack you unless their controller pays {2} for each creature
/// they control that's attacking you" makes Grizzly Bears's cost {2},
/// paid by tapping two lands, after which it attacks and deals its damage.
#[test]
fn elephant_grass_stops_black_attackers_and_taxes_the_rest() {
    let mut game = deal_both(
        &[
            ("Swamp", 20),
            ("Forest", 20),
            ("Walking Corpse", 10),
            ("Grizzly Bears", 10),
        ],
        &[("Forest", 40), ("Elephant Grass", 20)],
        &[
            ("Swamp", 1),
            ("Forest", 3),
            ("Walking Corpse", 1),
            ("Grizzly Bears", 1),
        ],
        &[("Forest", 3), ("Elephant Grass", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Walking Corpse", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Elephant Grass", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    let corpse = creature(&game, "Walking Corpse").unwrap();
    let bears = creature(&game, "Grizzly Bears").unwrap();
    to_attackers(&mut game);
    assert!(
        game.step(Answer::Attack(vec![(corpse, THEM)])).is_err(),
        "a black creature can't attack"
    );
    let Decision::PayAttack { owed, actions, .. } =
        step(&mut game, Answer::Attack(vec![(bears, THEM)]))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(owed.to_string(), "{2}");
    let mut actions = actions;
    for _ in 0..2 {
        let tap = actions
            .iter()
            .find(|a| matches!(a, Payment::Mana(_)))
            .copied()
            .unwrap();
        let Decision::PayAttack { actions: next, .. } = step(&mut game, Answer::Pay(tap)) else {
            panic!("{:?}", game.decision())
        };
        actions = next;
    }
    let spend = actions
        .iter()
        .find(|a| matches!(a, Payment::Spend(_)))
        .copied()
        .unwrap();
    step(&mut game, Answer::Pay(spend));
    assert_eq!(game.attacks(), vec![(bears, THEM)]);
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
}

/// CR 508.1d: Bloodrock Cyclops's "This creature attacks each combat if
/// able.": a declaration leaving it out, able to attack, is illegal.
#[test]
fn a_creature_that_attacks_each_combat_must_attack() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Bloodrock Cyclops", 20)],
        &[("Forest", 60)],
        &[("Mountain", 3), ("Bloodrock Cyclops", 1)],
        &[("Forest", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Bloodrock Cyclops", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let cyclops = creature(&game, "Bloodrock Cyclops").unwrap();
    to_attackers(&mut game);
    let Decision::Attackers { must, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(must, vec![cyclops]);
    assert!(matches!(
        game.clone().step(Answer::Attack(vec![])),
        Err(Rejected::Illegal(_))
    ));
    step(&mut game, Answer::Attack(vec![(cyclops, THEM)]));
    assert_eq!(game.attacks(), vec![(cyclops, THEM)]);
}

/// CR 508.1d: "If a creature can't attack unless a player pays a cost,
/// that player is not required to pay that cost": under Elephant Grass's
/// "Nonblack creatures can't attack you unless their controller pays {2}
/// for each creature they control that's attacking you.", Bloodrock
/// Cyclops may stay home.
#[test]
fn a_creature_that_attacks_each_combat_need_not_pay_to() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Bloodrock Cyclops", 20)],
        &[("Forest", 40), ("Elephant Grass", 20)],
        &[("Mountain", 3), ("Bloodrock Cyclops", 1)],
        &[("Forest", 1), ("Elephant Grass", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    cast(&mut game, "Bloodrock Cyclops", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(&mut game, THEM, "Elephant Grass", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    let (can, _) = to_attackers(&mut game);
    assert_eq!(can.len(), 1, "the Cyclops can attack, for {{2}}");
    step(&mut game, Answer::Attack(vec![]));
    assert!(game.attacks().is_empty());
}

/// CR 702.29e: Eternal Dragon's plainscycling discards it for {2} and
/// searches for a Plains card, revealed, which goes to the hand; the
/// search offers only Plains.
#[test]
fn plainscycling_searches_for_a_plains_into_the_hand() {
    let mut game = deal(
        &[("Plains", 20), ("Island", 20), ("Eternal Dragon", 20)],
        &[("Forest", 60)],
        &[("Island", 2), ("Eternal Dragon", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let dragon = in_hand(&game, ME, "Eternal Dragon").unwrap();
    step(&mut game, Answer::Act(Action::Cycle(dragon)));
    while let Decision::Pay { actions, .. } = game.decision() {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        step(&mut game, Answer::Pay(pay));
    }
    assert!(game.player(ME).graveyard().contains(&dragon));
    let Decision::Search { known, reveals, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert!(reveals);
    assert!(!known.is_empty());
    assert!(known
        .iter()
        .all(|c| game.card(*c).is_some_and(|t| t.name == "Plains")));
    let plains = known[0];
    step(&mut game, Answer::Find(Found::Card(plains)));
    assert!(game.player(ME).hand().contains(&plains));
}

/// Whether a priority decision offers an ability of `card` from its
/// owner's graveyard.
fn offers_from_graveyard(game: &Game, card: CardId) -> bool {
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    actions
        .iter()
        .any(|a| matches!(a, Action::ActivateFromGraveyard(c, _) if *c == card))
}

/// CR 113.6m, 602.5, 503.1: Eternal Dragon's "{3}{W}{W}: Return this card
/// from your graveyard to your hand. Activate only during your upkeep."
/// functions only in its owner's graveyard, and is offered there in my
/// upkeep, never in a main phase nor in their turn; it goes on the stack,
/// its card staying put until it resolves.
#[test]
fn eternal_dragon_returns_from_my_graveyard_only_in_my_upkeep() {
    let mut game = deal(
        &[("Plains", 40), ("Eternal Dragon", 20)],
        &[("Island", 60)],
        &[("Plains", 5), ("Eternal Dragon", 1)],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let dragon = in_hand(&game, ME, "Eternal Dragon").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cycle(dragon)));
    pay_all(&mut game, d);
    let Decision::Search { known, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Find(Found::Card(known[0])));
    assert!(game.player(ME).graveyard().contains(&dragon));
    for _ in 0..3 {
        my_next_main(&mut game);
        assert!(!offers_from_graveyard(&game, dragon), "not in a main phase");
        play(&mut game, "Plains");
    }
    pass_until(&mut game, THEM, Step::Upkeep);
    let d = step(&mut game, Answer::Act(Action::Pass));
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert_eq!(game.step_now(), Step::Upkeep);
    assert!(!offers_from_graveyard(&game, dragon), "not in their upkeep");
    pass_until(&mut game, ME, Step::Upkeep);
    assert!(offers_from_graveyard(&game, dragon), "in my upkeep");
    let Decision::Priority { actions, .. } = game.decision() else {
        unreachable!()
    };
    let a = *actions
        .iter()
        .find(|a| matches!(a, Action::ActivateFromGraveyard(..)))
        .unwrap();
    let d = step(&mut game, Answer::Act(a));
    pay_all(&mut game, d);
    assert_eq!(game.stack().len(), 1);
    assert!(
        game.player(ME).graveyard().contains(&dragon),
        "until it resolves"
    );
    resolve(&mut game);
    assert!(game.player(ME).hand().contains(&dragon));
    assert!(!game.player(ME).graveyard().contains(&dragon));
}

/// CR 400.7: Eternal Dragon's ability activated twice, the second
/// returning it to my hand, and the card cycled back into my graveyard
/// before the first resolves: a new object there, which the first doesn't
/// return.
#[test]
fn eternal_dragon_back_in_the_graveyard_is_a_new_object() {
    let mut game = deal(
        &[
            ("Plains", 40),
            ("Eternal Dragon", 10),
            ("Test White Cache", 10),
        ],
        &[("Island", 60)],
        &[
            ("Plains", 2),
            ("Eternal Dragon", 1),
            ("Test White Cache", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Test White Cache", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let dragon = in_hand(&game, ME, "Eternal Dragon").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cycle(dragon)));
    pay_all(&mut game, d);
    let Decision::Search { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Find(Found::Nothing));
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, ME, Step::Upkeep);
    let cache = permanent_named(&game, "Test White Cache");
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let tap = *actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == cache))
        .expect("the cache taps");
    step(&mut game, Answer::Act(tap));
    let from_graveyard = |game: &Game| {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        *actions
            .iter()
            .find(|a| matches!(a, Action::ActivateFromGraveyard(c, _) if *c == dragon))
            .expect("offered")
    };
    for _ in 0..2 {
        let a = from_graveyard(&game);
        let d = step(&mut game, Answer::Act(a));
        pay_all(&mut game, d);
    }
    assert_eq!(game.stack().len(), 2);
    resolve(&mut game);
    assert!(
        game.player(ME).hand().contains(&dragon),
        "the second returned it"
    );
    let d = step(&mut game, Answer::Act(Action::Cycle(dragon)));
    pay_all(&mut game, d);
    let Decision::Search { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Find(Found::Nothing));
    assert!(game.player(ME).graveyard().contains(&dragon));
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert!(game.stack().is_empty());
    assert!(
        game.player(ME).graveyard().contains(&dragon),
        "a new object, which the first doesn't return"
    );
}

/// CR 113.6m: an ability moving its card out of a graveyard whose cost is
/// more than mana, that is limited by more than its timing, or that does
/// more than return its card, is carried and never offered.
#[test]
fn an_ability_from_a_graveyard_costing_more_than_mana_is_carried() {
    let (refused, dormant) = Game::reads(&card("Test Grave Climber"));
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(
        dormant,
        vec!["an activated ability: an activation cost other than mana from a graveyard"]
    );
    let (refused, dormant) = Game::reads(&card("Test Grave Hopper"));
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(
        dormant,
        vec!["an activated ability: an activated ability from a graveyard limited by more than timing"]
    );
    let (refused, dormant) = Game::reads(&card("Test Grave Scholar"));
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(
        dormant,
        vec!["an activated ability: an activated ability from a graveyard doing more than returning its card"]
    );
    let (refused, dormant) = Game::reads(&card("Eternal Dragon"));
    assert!(refused.is_none(), "{refused:?}");
    assert!(dormant.is_empty(), "{dormant:?}");
}

/// CR 602.5, 503.1: a permanent's "Activate only during your upkeep" is
/// offered in its controller's upkeep, and not in their main phase.
#[test]
fn an_upkeep_only_ability_is_offered_only_in_your_upkeep() {
    let mut game = deal(
        &[("Plains", 40), ("Test Upkeep Totem", 20)],
        &[("Island", 60)],
        &[("Test Upkeep Totem", 1)],
    );
    cast(&mut game, "Test Upkeep Totem", None);
    resolve(&mut game);
    let totem = permanent_named(&game, "Test Upkeep Totem");
    let offered = |game: &Game| {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        actions
            .iter()
            .any(|a| matches!(a, Action::Activate(x) if x.source == totem))
    };
    assert!(!offered(&game), "not in my main phase");
    pass_until(&mut game, THEM, Step::Upkeep);
    let d = step(&mut game, Answer::Act(Action::Pass));
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert_eq!(game.step_now(), Step::Upkeep);
    assert!(!offered(&game), "not in their upkeep");
    pass_until(&mut game, ME, Step::Upkeep);
    assert!(offered(&game), "in my upkeep");
    let d = activate(&mut game, totem);
    pay_all(&mut game, d);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 21);
}

/// CR 701.23a-b: Demonic Tutor's "Search your library for a card, put
/// that card into your hand, then shuffle." names no quality, so any card
/// of the library can be found: a creature as well as a land.
#[test]
fn demonic_tutor_finds_any_card() {
    let mut game = deal(
        &[("Swamp", 20), ("Grizzly Bears", 20), ("Demonic Tutor", 20)],
        &[("Forest", 60)],
        &[("Swamp", 2), ("Demonic Tutor", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Demonic Tutor", None);
    let Decision::Search { known, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let named = |n: &str| {
        known
            .iter()
            .copied()
            .find(|c| game.card(*c).is_some_and(|t| t.name == n))
    };
    assert!(named("Swamp").is_some());
    let bears = named("Grizzly Bears").expect("a creature card is found too");
    step(&mut game, Answer::Find(Found::Card(bears)));
    assert!(game.player(ME).hand().contains(&bears));
}

/// CR 608.2h: Powder Keg's "Destroy each artifact and creature with mana
/// value equal to the number of fuse counters on this artifact" counts
/// the counters as it resolves, on the Keg as it last existed, sacrificed
/// to pay: one fuse counter destroys Raging Goblin, of mana value 1, and
/// not Grizzly Bears, of 2.
#[test]
fn powder_keg_destroys_what_its_fuse_counters_count() {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Forest", 20),
            ("Raging Goblin", 5),
            ("Grizzly Bears", 5),
            ("Powder Keg", 10),
        ],
        &[("Island", 60)],
        &[
            ("Mountain", 1),
            ("Forest", 2),
            ("Raging Goblin", 1),
            ("Grizzly Bears", 1),
            ("Powder Keg", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Powder Keg", None);
    resolve(&mut game);
    let keg_card = to_may(&mut game);
    assert_eq!(game.card(keg_card).unwrap().name, "Powder Keg");
    step(&mut game, Answer::May(true));
    let keg = creature(&game, "Powder Keg").unwrap();
    let fuse = chancellor_of_the_spires::model::Counter::named("fuse");
    assert_eq!(game.counters_on(keg, &fuse), 1);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    let activate = actions
        .iter()
        .find_map(|a| match a {
            Action::Activate(x) if x.source == keg => Some(*x),
            _ => None,
        })
        .expect("the Keg's ability is offered");
    step(&mut game, Answer::Act(Action::Activate(activate)));
    assert!(!game.permanents().contains_key(&keg), "sacrificed to pay");
    resolve(&mut game);
    assert_eq!(creature(&game, "Raging Goblin"), None);
    assert!(creature(&game, "Grizzly Bears").is_some());
}

/// CR 505.1b, 603.4, 115.6, 607.2a: Veteran Survivor's "at the beginning
/// of your second main phase, if this creature is tapped, exile up to one
/// target card from a graveyard" triggers only after it attacked, may
/// target nothing, and the cards it exiles are the ones "as long as there
/// are three or more cards exiled with this creature" counts: with three
/// it is a 5/4 with hexproof. Their graveyard fills with the Islands they
/// discard to hand size.
#[test]
fn veteran_survivor_counts_the_cards_its_own_trigger_exiled() {
    use chancellor_of_the_spires::model::Keyword;
    let mut game = deal(
        &[("Plains", 30), ("Veteran Survivor", 30)],
        &[("Island", 60)],
        &[("Plains", 2), ("Veteran Survivor", 1)],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Veteran Survivor", None);
    resolve(&mut game);
    let survivor = creature(&game, "Veteran Survivor").unwrap();
    // Not attacking: untapped, so no trigger in the second main phase.
    pass_until(&mut game, ME, Step::PostcombatMain);
    assert!(game.stack().is_empty());
    // Attack, then pass to the second main phase's trigger.
    let attack_and_aim = |game: &mut Game, pick: &dyn Fn(&[Target]) -> Target| {
        my_next_main(game);
        while !matches!(game.decision(), Decision::Attackers { .. }) {
            step(game, Answer::Act(Action::Pass));
        }
        step(game, Answer::Attack(vec![(survivor, THEM)]));
        loop {
            match game.decision() {
                Decision::Targets { slots, .. } => {
                    assert_eq!(game.step_now(), Step::PostcombatMain);
                    let t = pick(&slots[0]);
                    step(game, Answer::Targets(vec![t]));
                    return resolve(game);
                }
                Decision::Blockers { .. } => {
                    step(game, Answer::Block(vec![]));
                }
                _ => {
                    step(game, Answer::Act(Action::Pass));
                }
            }
        }
    };
    let first_card = |slots: &[Target]| {
        assert!(slots.contains(&Target::Nothing));
        *slots
            .iter()
            .find(|t| matches!(t, Target::Card(_)))
            .expect("an Island in their graveyard")
    };
    // Up to one: none chosen exiles nothing.
    attack_and_aim(&mut game, &|_| Target::Nothing);
    assert!(game.exile().is_empty());
    for k in 1..=3 {
        assert_eq!(game.characteristics()[&survivor].pt, Some(pt(2, 1)));
        attack_and_aim(&mut game, &first_card);
        assert_eq!(game.exile().len(), k);
    }
    let chars = &game.characteristics()[&survivor];
    assert_eq!(chars.pt, Some(pt(5, 4)));
    assert!(chars.has(Keyword::Hexproof));
}

/// CR 115.1, 202.3: Smother's "target creature with mana value 3 or
/// less" offers their Dusk Legion Zealot, of mana value 2, and not my
/// Hollow Dogs, of 5, and destroys what it targets.
#[test]
fn smother_targets_only_a_creature_of_mana_value_3_or_less() {
    let mut game = deal_both(
        &[
            ("Swamp", 30),
            ("Dark Ritual", 10),
            ("Hollow Dogs", 10),
            ("Smother", 10),
        ],
        &[("Swamp", 40), ("Dusk Legion Zealot", 20)],
        &[
            ("Swamp", 2),
            ("Dark Ritual", 2),
            ("Hollow Dogs", 1),
            ("Smother", 1),
        ],
        &[("Swamp", 2), ("Dusk Legion Zealot", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    for _ in 0..2 {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    cast(&mut game, "Hollow Dogs", None);
    resolve(&mut game);
    let dogs = creature(&game, "Hollow Dogs").expect("cast off two rituals");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(&mut game, THEM, "Dusk Legion Zealot", None);
    resolve(&mut game);
    let zealot = creature(&game, "Dusk Legion Zealot").expect("theirs");
    my_next_main(&mut game);
    let smother = in_hand(&game, ME, "Smother").unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Cast(smother)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Object(zealot)]]);
    assert!(!slots[0].contains(&Target::Object(dogs)));
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(zealot)]));
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    resolve(&mut game);
    assert_eq!(creature(&game, "Dusk Legion Zealot"), None);
    assert!(creature(&game, "Hollow Dogs").is_some());
}

/// CR 120.2b, 120.3a: Price of Progress deals each player damage equal
/// to twice the nonbasic lands that player controls, each counted for
/// themselves: my one Rishadan Port is 2 to me, their two are 4 to them.
#[test]
fn price_of_progress_counts_each_players_own_nonbasic_lands() {
    let mut game = deal_both(
        &[
            ("Mountain", 20),
            ("Rishadan Port", 20),
            ("Price of Progress", 20),
        ],
        &[("Rishadan Port", 40), ("Forest", 20)],
        &[
            ("Mountain", 1),
            ("Rishadan Port", 1),
            ("Price of Progress", 1),
        ],
        &[("Rishadan Port", 2)],
    );
    play(&mut game, "Rishadan Port");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Rishadan Port");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Rishadan Port");
    pass_until(&mut game, ME, Step::PrecombatMain);
    let (mine, theirs) = (game.player(ME).life(), game.player(THEM).life());
    cast(&mut game, "Price of Progress", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), mine - 2);
    assert_eq!(game.player(THEM).life(), theirs - 4);
}

/// CR 702.8a, 601.2f, 101.2, 701.6a: with Cunning Nightbonder out, my
/// Ambush Viper, a spell with flash, costs {G} rather than {1}{G}, and
/// their Counterspell doesn't counter it.
#[test]
fn cunning_nightbonder_makes_flash_spells_cheaper_and_uncounterable() {
    let mut game = deal_both(
        &[
            ("Island", 20),
            ("Forest", 20),
            ("Cunning Nightbonder", 10),
            ("Ambush Viper", 10),
        ],
        &[("Island", 40), ("Counterspell", 20)],
        &[
            ("Island", 2),
            ("Forest", 1),
            ("Cunning Nightbonder", 1),
            ("Ambush Viper", 1),
        ],
        &[("Island", 2), ("Counterspell", 1)],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Island");
    cast(&mut game, "Cunning Nightbonder", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    let viper = in_hand(&game, ME, "Ambush Viper").unwrap();
    let Decision::Pay { owed, .. } = game.clone().step(Answer::Act(Action::Cast(viper))).unwrap()
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(owed.generic, 0, "{{1}}{{G}} less {{1}}");
    cast(&mut game, "Ambush Viper", None);
    // I pass priority to them with the Viper on the stack.
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Counterspell",
        Some(vec![Target::Spell(viper)]),
    );
    resolve(&mut game);
    assert!(game
        .stack()
        .iter()
        .any(|o| matches!(o, StackObject::Spell { card, .. } if *card == viper)));
    resolve(&mut game);
    assert!(creature(&game, "Ambush Viper").is_some());
}

/// CR 113.6g, 101.2, 701.6a: Abrupt Decay's "This spell can't be
/// countered." works on the stack: their Counterspell resolves and
/// counters nothing, and Decay destroys their Ornithopter.
#[test]
fn abrupt_decay_cant_be_countered() {
    let mut game = deal_both(
        &[("Swamp", 20), ("Forest", 20), ("Abrupt Decay", 20)],
        &[("Island", 40), ("Ornithopter", 10), ("Counterspell", 10)],
        &[("Swamp", 1), ("Forest", 1), ("Abrupt Decay", 1)],
        &[("Island", 2), ("Ornithopter", 1), ("Counterspell", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Ornithopter", None);
    resolve(&mut game);
    let thopter = creature(&game, "Ornithopter").expect("theirs");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    pass_until(&mut game, ME, Step::PrecombatMain);
    let decay = in_hand(&game, ME, "Abrupt Decay").unwrap();
    cast(
        &mut game,
        "Abrupt Decay",
        Some(vec![Target::Object(thopter)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Counterspell",
        Some(vec![Target::Spell(decay)]),
    );
    resolve(&mut game);
    assert!(game
        .stack()
        .iter()
        .any(|o| matches!(o, StackObject::Spell { card, .. } if *card == decay)));
    resolve(&mut game);
    assert!(creature(&game, "Ornithopter").is_none());
}

/// CR 708.2, 113.6g: Akroma, Angel of Fury cast face down is a 2/2 with
/// no text, so its "This spell can't be countered." says nothing, and
/// their Counterspell counters it.
#[test]
fn a_face_down_spell_has_no_cant_be_countered() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Akroma, Angel of Fury", 20)],
        &[("Island", 40), ("Counterspell", 20)],
        &[("Mountain", 3), ("Akroma, Angel of Fury", 1)],
        &[("Island", 2), ("Counterspell", 1)],
    );
    play(&mut game, "Mountain");
    for _ in 0..2 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Island");
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Mountain");
    }
    let akroma = cast_face_down(&mut game, "Akroma, Angel of Fury");
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Counterspell",
        Some(vec![Target::Spell(akroma)]),
    );
    resolve(&mut game);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert!(game.player(ME).graveyard().contains(&akroma));
}

/// "Can't be countered" said of other spells than itself, outside a cost
/// change, is still refused by name.
#[test]
fn other_spells_cant_be_countered_is_refused() {
    let text = CardText {
        oracle: Oracle::OneFace("Creature spells you control can't be countered.".into()),
        type_line: "Enchantment".into(),
        pt: None,
        ..card("Abrupt Decay")
    };
    let (refused, _) = Game::reads(&text);
    assert_eq!(refused.expect("refused").node, "Restrict");
}

/// CR 601.2b, 700.2a: Red Elemental Blast's mode is chosen as it is cast,
/// before its target; with no blue spell on the stack only "Destroy
/// target blue permanent" can be chosen, and it destroys their Flying
/// Men.
#[test]
fn red_elemental_blast_offers_only_a_mode_with_a_legal_target() {
    let mut game = deal_both(
        &[("Mountain", 30), ("Red Elemental Blast", 30)],
        &[("Island", 40), ("Flying Men", 20)],
        &[("Mountain", 1), ("Red Elemental Blast", 1)],
        &[("Island", 1), ("Flying Men", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Flying Men", None);
    resolve(&mut game);
    let men = creature(&game, "Flying Men").expect("theirs");
    pass_until(&mut game, ME, Step::PrecombatMain);
    let blast = in_hand(&game, ME, "Red Elemental Blast").unwrap();
    let Decision::Mode { modes, .. } = step(&mut game, Answer::Act(Action::Cast(blast))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(modes, vec![mode(1)]);
    assert!(game.clone().step(Answer::Mode(mode(0))).is_err());
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Mode(mode(1))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Object(men)]]);
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(men)]));
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    resolve(&mut game);
    assert_eq!(creature(&game, "Flying Men"), None);
}

/// Their Flying Men, with no counter, and their Countered Bear, which
/// entered with a +1/+1 counter, with me in my main phase holding one of
/// each of `spells` and `swamps` Swamps out (two at least).
fn men_and_a_countered_bear(spells: &[&str], swamps: usize) -> (Game, ObjectId, ObjectId) {
    let mut mine = vec![("Swamp", 30)];
    let mut wants = vec![("Swamp", swamps)];
    for spell in spells {
        mine.push((*spell, 10));
        wants.push((*spell, 1));
    }
    let mut game = deal_both(
        &mine,
        &[
            ("Island", 20),
            ("Forest", 20),
            ("Flying Men", 10),
            ("Countered Bear", 10),
        ],
        &wants,
        &[
            ("Island", 1),
            ("Forest", 1),
            ("Flying Men", 1),
            ("Countered Bear", 1),
        ],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Flying Men", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Countered Bear", None);
    resolve(&mut game);
    let men = creature(&game, "Flying Men").expect("theirs");
    let bear = creature(&game, "Countered Bear").expect("theirs");
    assert_eq!(game.counters_on(bear, &Counter::PlusOne), 1);
    pass_until(&mut game, ME, Step::PrecombatMain);
    for _ in 2..swamps {
        play(&mut game, "Swamp");
        my_next_main(&mut game);
    }
    (game, men, bear)
}

/// CR 109.3, 601.2c: Heartless Act's "Destroy target creature with no
/// counters on it." can target their Flying Men but not their Countered
/// Bear, which has a +1/+1 counter, and destroys the Men.
#[test]
fn heartless_act_targets_only_a_creature_with_no_counters() {
    let (mut game, men, bear) = men_and_a_countered_bear(&["Heartless Act"], 2);
    let act = in_hand(&game, ME, "Heartless Act").unwrap();
    let Decision::Mode { .. } = step(&mut game, Answer::Act(Action::Cast(act))) else {
        panic!("{:?}", game.decision())
    };
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Mode(mode(0))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Object(men)]]);
    assert!(game
        .clone()
        .step(Answer::Targets(vec![Target::Object(bear)]))
        .is_err());
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(men)]));
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    resolve(&mut game);
    assert_eq!(creature(&game, "Flying Men"), None);
    assert_eq!(creature(&game, "Countered Bear"), Some(bear));
}

/// "Target creature with a +1/+1 counter on it": the Bear, never the Men.
#[test]
fn a_target_with_a_counter_of_a_kind_needs_one() {
    let (mut game, men, bear) = men_and_a_countered_bear(&["Counter Snuffer"], 2);
    let snuffer = in_hand(&game, ME, "Counter Snuffer").unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Cast(snuffer)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Object(bear)]]);
    assert!(game
        .clone()
        .step(Answer::Targets(vec![Target::Object(men)]))
        .is_err());
}

/// CR 608.2b: Heartless Act targets their Flying Men, and with it on the
/// stack a +1/+1 counter is put on the Men: as it resolves its only target
/// is illegal, so it doesn't resolve and the Men stay.
#[test]
fn heartless_act_does_nothing_to_a_target_given_a_counter_in_response() {
    let (mut game, men, _) = men_and_a_countered_bear(&["Heartless Act", "Counter Gift"], 3);
    let act = in_hand(&game, ME, "Heartless Act").unwrap();
    let Decision::Mode { .. } = step(&mut game, Answer::Act(Action::Cast(act))) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Mode(mode(0)));
    let d = step(&mut game, Answer::Targets(vec![Target::Object(men)]));
    pay_all(&mut game, d);
    cast(&mut game, "Counter Gift", Some(vec![Target::Object(men)]));
    resolve(&mut game);
    assert_eq!(game.counters_on(men, &Counter::PlusOne), 1);
    resolve(&mut game);
    assert_eq!(creature(&game, "Flying Men"), Some(men));
    assert!(game
        .player(ME)
        .graveyard()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Heartless Act")));
}

/// "Destroy each creature with a +1/+1 counter on it.": their Countered
/// Bear goes, their Flying Men stay.
#[test]
fn each_creature_with_a_counter_is_only_those_with_one() {
    let (mut game, men, _) = men_and_a_countered_bear(&["Counter Purge"], 2);
    cast(&mut game, "Counter Purge", None);
    resolve(&mut game);
    assert_eq!(creature(&game, "Countered Bear"), None);
    assert_eq!(creature(&game, "Flying Men"), Some(men));
}

/// "Destroy each creature with no counters on it.", of any kind: their
/// Flying Men go, their Countered Bear, with a +1/+1 counter, stays.
#[test]
fn each_creature_with_no_counters_spares_one_with_any() {
    let (mut game, _, bear) = men_and_a_countered_bear(&["Clean Sweep"], 2);
    cast(&mut game, "Clean Sweep", None);
    resolve(&mut game);
    assert_eq!(creature(&game, "Flying Men"), None);
    assert_eq!(creature(&game, "Countered Bear"), Some(bear));
}

fn modes(ks: &[u8]) -> Modes {
    Modes::of(ks.iter().copied()).expect("modes")
}

/// CR 700.2a, 700.2c, 700.2d: Kolaghan's Command's "Choose two —" offers
/// each pair of modes whose targets can all be chosen, never one mode
/// alone or one twice: with no artifact and no creature card in my
/// graveyard, only "Target player discards a card" and the 2 damage.
/// CR 608.2c: the pair's instructions in the order written, a target for
/// each, so they discard a card and their Flying Men die.
#[test]
fn kolaghans_command_chooses_two_modes_and_follows_both() {
    let mut game = deal_both(
        &[("Mountain", 30), ("Kolaghan's Quick Command", 30)],
        &[("Island", 40), ("Flying Men", 20)],
        &[("Mountain", 1), ("Kolaghan's Quick Command", 1)],
        &[("Island", 1), ("Flying Men", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Flying Men", None);
    resolve(&mut game);
    let men = creature(&game, "Flying Men").expect("theirs");
    pass_until(&mut game, ME, Step::PrecombatMain);
    let their_hand = game.player(THEM).hand().len();
    let command = in_hand(&game, ME, "Kolaghan's Quick Command").unwrap();
    let Decision::Mode { modes: offered, .. } = step(&mut game, Answer::Act(Action::Cast(command)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(offered, vec![modes(&[1, 3])]);
    assert!(
        game.clone().step(Answer::Mode(mode(1))).is_err(),
        "one mode"
    );
    assert!(
        game.clone().step(Answer::Mode(modes(&[1, 2, 3]))).is_err(),
        "three"
    );
    assert!(
        game.clone().step(Answer::Mode(modes(&[1, 2]))).is_err(),
        "no artifact"
    );
    assert!(
        game.clone().step(Answer::Mode(modes(&[0, 1]))).is_err(),
        "no creature card in my graveyard"
    );
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Mode(modes(&[1, 3]))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(
        slots.len(),
        2,
        "a target for each mode, in the order written"
    );
    assert!(slots[0].contains(&Target::Player(THEM)));
    assert!(
        !slots[0].contains(&Target::Object(men)),
        "the first is a player's"
    );
    assert!(slots[1].contains(&Target::Object(men)));
    let mut d = step(
        &mut game,
        Answer::Targets(vec![Target::Player(THEM), Target::Object(men)]),
    );
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    let mut d = resolve(&mut game);
    while let Decision::Discard { hand, count, .. } = d {
        d = step(&mut game, Answer::Discard(hand[..count].to_vec()));
    }
    assert_eq!(game.player(THEM).hand().len(), their_hand - 1);
    assert_eq!(creature(&game, "Flying Men"), None);
}

/// CR 700.2a, 608.2c: Atarka's Command choosing its damage and its
/// anthem deals 3 damage to each opponent and gives my creatures +1/+1;
/// a pair with a mode the engine can't run is offered and refused by
/// name as it is chosen.
#[test]
fn atarkas_command_follows_the_two_modes_chosen() {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Goblin Guide", 20),
            ("Atarka's Quick Command", 20),
        ],
        &[("Island", 60)],
        &[
            ("Mountain", 2),
            ("Goblin Guide", 1),
            ("Atarka's Quick Command", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Guide", None);
    resolve(&mut game);
    let guide = creature(&game, "Goblin Guide").expect("mine");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let command = in_hand(&game, ME, "Atarka's Quick Command").unwrap();
    let Decision::Mode { modes: offered, .. } = step(&mut game, Answer::Act(Action::Cast(command)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(offered.len(), 6, "each pair of four: {offered:?}");
    let refused = game.clone().step(Answer::Mode(modes(&[0, 1])));
    assert!(
        matches!(refused, Err(Rejected::Refused { .. })),
        "{refused:?}"
    );
    let life = game.player(THEM).life();
    let mut d = step(&mut game, Answer::Mode(modes(&[1, 3])));
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), life - 3);
    assert_eq!(pt_of(&game, guide), pt(3, 3));
}

/// CR 120.3a, 102.2: "deals 3 damage to each opponent" takes 3 life from
/// them and none from its caster.
#[test]
fn sizzle_deals_damage_to_each_opponent_only() {
    let mut game = deal(
        &[("Mountain", 30), ("Quick Sizzle", 30)],
        &[("Island", 60)],
        &[("Mountain", 1), ("Quick Sizzle", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Quick Sizzle", None);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 17);
    assert_eq!(game.player(ME).life(), 20);
}

/// CR 611.2c: "Creatures you control get +3/+3 and gain trample until
/// end of turn", a bare plural, is each creature I control as it
/// resolves, and not theirs.
#[test]
fn a_bare_plural_pumps_each_creature_its_filter_matches() {
    let mut game = deal_both(
        &[
            ("Mountain", 30),
            ("Goblin Guide", 15),
            ("Quick Overrun", 15),
        ],
        &[("Mountain", 40), ("Goblin Guide", 20)],
        &[("Mountain", 2), ("Goblin Guide", 1), ("Quick Overrun", 1)],
        &[("Mountain", 1), ("Goblin Guide", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Guide", None);
    resolve(&mut game);
    let mine = creature(&game, "Goblin Guide").expect("mine");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Goblin Guide", None);
    resolve(&mut game);
    let theirs = *game
        .permanents()
        .iter()
        .find(|(o, p)| **o != mine && game.card(p.card).is_some_and(|t| t.name == "Goblin Guide"))
        .expect("theirs")
        .0;
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    cast(&mut game, "Quick Overrun", None);
    resolve(&mut game);
    assert_eq!(pt_of(&game, mine), pt(5, 5));
    use chancellor_of_the_spires::model::{Ability, Keyword};
    assert!(game.characteristics()[&mine]
        .abilities
        .contains(&Ability::Keyword(Keyword::Trample)));
    assert_eq!(pt_of(&game, theirs), pt(2, 2));
}

/// CR 700.2d: two modes that each say "target player" are two targets,
/// which may be different players; a pair the engine would give one slot
/// is refused by name as it is chosen, not cast with one player for both.
#[test]
fn two_modes_each_naming_a_target_player_are_refused_not_merged() {
    let mut game = deal(
        &[("Forest", 30), ("Two Player Command", 30)],
        &[("Island", 60)],
        &[("Forest", 1), ("Two Player Command", 1)],
    );
    play(&mut game, "Forest");
    let c = in_hand(&game, ME, "Two Player Command").unwrap();
    let Decision::Mode { modes: offered, .. } = step(&mut game, Answer::Act(Action::Cast(c)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(
        offered,
        vec![modes(&[0, 1]), modes(&[0, 2]), modes(&[1, 2])]
    );
    match game.clone().step(Answer::Mode(modes(&[0, 1]))) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(refusal.node, "a modal spell's modes sharing a target")
        }
        other => panic!("{other:?}"),
    }
    // A pair with one target player is two modes' worth of instructions.
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Mode(modes(&[0, 2]))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots.len(), 1);
}

/// "Choose one or both —" is refused by name, not read as "choose one".
#[test]
fn a_modal_spell_choosing_one_or_both_is_refused() {
    let game = deal(
        &[("Mountain", 30), ("Either Command", 30)],
        &[("Island", 60)],
        &[("Either Command", 1)],
    );
    let c = in_hand(&game, ME, "Either Command").unwrap();
    let refusal = game.refusal(c).expect("refused");
    assert!(refusal.node.contains("choosing OneOrBoth"), "{refusal:?}");
}

/// CR 608.2c, 700.2a: Pyroblast's "Destroy target permanent if it's
/// blue" may target any permanent, and does nothing to one that isn't
/// blue as it resolves: their Island stays, their Flying Men don't.
#[test]
fn pyroblast_destroys_its_target_only_if_it_is_blue() {
    let mut game = deal_both(
        &[("Mountain", 30), ("Pyroblast", 30)],
        &[("Island", 40), ("Flying Men", 20)],
        &[("Mountain", 1), ("Pyroblast", 2)],
        &[("Island", 1), ("Flying Men", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Flying Men", None);
    resolve(&mut game);
    let island = creature(&game, "Island").expect("their land");
    let men = creature(&game, "Flying Men").expect("theirs");
    let blast = |game: &mut Game, at: chancellor_of_the_spires::model::ObjectId| {
        pass_until(game, ME, Step::PrecombatMain);
        let pyro = in_hand(game, ME, "Pyroblast").unwrap();
        let Decision::Mode { modes, .. } = step(game, Answer::Act(Action::Cast(pyro))) else {
            panic!("{:?}", game.decision())
        };
        assert_eq!(modes, vec![mode(1)], "no spell on the stack to counter");
        let Decision::Targets { slots, .. } = step(game, Answer::Mode(mode(1))) else {
            panic!("{:?}", game.decision())
        };
        assert!(slots[0].contains(&Target::Object(at)));
        let mut d = step(game, Answer::Targets(vec![Target::Object(at)]));
        while let Decision::Pay { actions, .. } = d {
            d = step(game, Answer::Pay(actions[0]));
        }
        resolve(game);
    };
    blast(&mut game, island);
    assert!(game.permanents().contains_key(&island), "not blue");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    blast(&mut game, men);
    assert_eq!(creature(&game, "Flying Men"), None);
}

/// CR 604.3, 613.4a, 613.4c, 205.2a: Tarmogoyf's power is the number of
/// card types among cards in all graveyards, its toughness that plus 1,
/// in layer 7a, before Giant Growth's +3/+3 in 7c: their discarded Island
/// makes it 1/2, and Giant Growth in my graveyard once it has resolved
/// adds instant, so 2/3 and 5/6 with the pump.
#[test]
fn tarmogoyf_counts_card_types_in_graveyards_before_a_pump() {
    let mut game = deal(
        &[("Forest", 30), ("Tarmogoyf", 15), ("Giant Growth", 15)],
        &[("Island", 60)],
        &[("Forest", 2), ("Tarmogoyf", 1), ("Giant Growth", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Tarmogoyf", None);
    resolve(&mut game);
    let goyf = creature(&game, "Tarmogoyf").unwrap();
    let theirs = game.player(THEM).graveyard().len();
    assert!(theirs > 0, "they discarded to hand size");
    assert_eq!(game.characteristics()[&goyf].pt, Some(pt(1, 2)));
    my_next_main(&mut game);
    cast(&mut game, "Giant Growth", Some(vec![Target::Object(goyf)]));
    resolve(&mut game);
    assert_eq!(game.characteristics()[&goyf].pt, Some(pt(5, 6)));
}

/// A card in a graveyard the engine can't see (Strategic Planning put two
/// cards of my library into my graveyard, never named) could be one whose
/// ability works there (CR 113.6b), and Tarmogoyf would count it (CR
/// 604.3): the game refuses to go on rather than read it as nothing.
#[test]
fn a_hidden_card_in_a_graveyard_is_refused() {
    let mut game = planned(
        &[
            ("Forest", 5),
            ("Island", 5),
            ("Tarmogoyf", 5),
            ("Strategic Planning", 5),
        ],
        false,
    );
    assert!(
        game.player(ME)
            .graveyard()
            .iter()
            .any(|c| game.card(*c).is_none()),
        "a hidden card in my graveyard"
    );
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(refusal.node, "a hidden card in a graveyard")
        }
        other => panic!("{other:?}"),
    }
}

/// Strategic Planning on the second turn, the card kept a known one where
/// there is one, so two hidden cards go to my graveyard where they can.
fn planned(known: &[(&'static str, usize)], presume: bool) -> Game {
    let mut game = (0..2000)
        .map(|seed| {
            Game::start(Setup {
                format: Format::Constructed,
                decks: vec![
                    DeckCards {
                        hidden: 40,
                        companion: None,
                        ..deck(known)
                    },
                    deck(&[("Island", 60)]),
                ],
                mulligans: false,
                seed,
            })
            .unwrap()
        })
        .find(|g| {
            known
                .iter()
                .all(|(n, _)| named(g, g.player(ME).hand(), n) >= 1)
        })
        .expect("a seed deals one of each");
    if presume {
        game.presume_graveyard_inert();
    }
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Strategic Planning", None);
    let three: Vec<CardId> = game.player(ME).library().iter().take(3).copied().collect();
    resolve(&mut game);
    let mut by_hidden = three.clone();
    by_hidden.sort_by_key(|c| game.card(*c).is_none());
    step(&mut game, Answer::Choose(vec![by_hidden[0]]));
    game
}

/// A caller may presume a card no one named in a graveyard has no ability
/// that works there (CR 113.6b, 113.6m), as a replay does, whose log would
/// show one working: the game goes on, keeping each card it presumed, and
/// naming one later as a card with such an ability (Squee's return at its
/// owner's upkeep) is refused, as is a count of the graveyard by name.
#[test]
fn a_hidden_card_in_a_graveyard_presumed_inert_goes_on() {
    let mut game = planned(
        &[
            ("Forest", 5),
            ("Island", 5),
            ("Accumulated Knowledge", 5),
            ("Strategic Planning", 5),
        ],
        true,
    );
    let hidden: Vec<CardId> = game
        .player(ME)
        .graveyard()
        .iter()
        .copied()
        .filter(|c| game.card(*c).is_none())
        .collect();
    assert!(!hidden.is_empty(), "a hidden card in my graveyard");
    assert!(hidden.iter().all(|c| game.presumed().contains(c)));
    assert!(matches!(
        game.clone().reveal(hidden[0], card("Squee, Goblin Nabob")),
        Err(Unnameable::WorksInGraveyard(_))
    ));
    assert!(matches!(
        game.clone().reveal(hidden[0], card("Anger")),
        Err(Unnameable::WorksInGraveyard(_))
    ));
    // Eternalize works there only as it is activated, which no one did
    // while the card was hidden (CR 702.129a).
    assert_eq!(
        game.clone().reveal(hidden[0], card("Fanatic of Rhonas")),
        Ok(())
    );
    assert_eq!(game.clone().reveal(hidden[0], card("Island")), Ok(()));
    // Accumulated Knowledge counts the cards of its name in all graveyards,
    // and can't count one it can't see.
    my_next_main(&mut game);
    cast(&mut game, "Accumulated Knowledge", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Accumulated Knowledge");
            assert_eq!(refusal.node, "Amount::CardsInGraveyards");
        }
        other => panic!("{other:?}"),
    }
}

/// CR 614.1c, 122.6, 109.5: Diregraf Colossus's "This creature enters
/// with a +1/+1 counter on it for each Zombie card in your graveyard"
/// counts the Zombie cards in its controller's graveyard as it enters: my
/// Gravecrawler, not the Thoughtseize and Dark Ritual beside it, nor
/// their Gravecrawler.
#[test]
fn diregraf_colossus_enters_with_a_counter_for_each_zombie_card_in_my_graveyard() {
    let mut game = deal_both(
        &[
            ("Swamp", 25),
            ("Thoughtseize", 5),
            ("Gravecrawler", 10),
            ("Dark Ritual", 10),
            ("Diregraf Colossus", 10),
        ],
        &[
            ("Mountain", 30),
            ("Lightning Bolt", 20),
            ("Gravecrawler", 10),
        ],
        &[
            ("Swamp", 3),
            ("Thoughtseize", 1),
            ("Gravecrawler", 1),
            ("Dark Ritual", 1),
            ("Diregraf Colossus", 1),
        ],
        &[("Mountain", 2), ("Lightning Bolt", 1), ("Gravecrawler", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Thoughtseize", Some(vec![Target::Player(THEM)]));
    let Decision::ChooseFromHand { hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let theirs = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Gravecrawler")
        .expect("dealt");
    step(&mut game, Answer::Pick(Some(theirs)));
    assert!(game.player(THEM).graveyard().contains(&theirs));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    cast(&mut game, "Gravecrawler", None);
    resolve(&mut game);
    let mine = creature(&game, "Gravecrawler").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(mine)]),
    );
    resolve(&mut game);
    assert_eq!(named(&game, game.player(ME).graveyard(), "Gravecrawler"), 1);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    cast(&mut game, "Dark Ritual", None);
    resolve(&mut game);
    cast(&mut game, "Diregraf Colossus", None);
    resolve(&mut game);
    let colossus = creature(&game, "Diregraf Colossus").expect("entered");
    assert_eq!(game.counters_on(colossus, &Counter::PlusOne), 1);
}

/// CR 604.3, 614.1c: a changeling card is every creature type in a
/// graveyard too, which the engine doesn't read, so Colossus entering
/// beside Changeling Outcast is refused rather than count it as no Zombie.
#[test]
fn diregraf_colossus_cant_count_a_changeling_card_in_my_graveyard() {
    let mut game = deal_both(
        &[
            ("Swamp", 40),
            ("Changeling Outcast", 10),
            ("Diregraf Colossus", 10),
        ],
        &[("Swamp", 40), ("Thoughtseize", 20)],
        &[
            ("Swamp", 3),
            ("Changeling Outcast", 1),
            ("Diregraf Colossus", 1),
        ],
        &[("Swamp", 1), ("Thoughtseize", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(
        &mut game,
        THEM,
        "Thoughtseize",
        Some(vec![Target::Player(ME)]),
    );
    let Decision::ChooseFromHand { hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let outcast = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Changeling Outcast")
        .expect("dealt");
    step(&mut game, Answer::Pick(Some(outcast)));
    assert!(game.player(ME).graveyard().contains(&outcast));
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Diregraf Colossus", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Diregraf Colossus");
            assert_eq!(
                refusal.node,
                "EntersWithCounters for each card in a graveyard"
            );
        }
        other => panic!("{other:?}"),
    }
}

/// CR 614.1c: a Colossus returned from my graveyard counts itself there,
/// as the zones were just before it moved, which the engine can't, having
/// taken it out first: refused rather than one counter short.
#[test]
fn diregraf_colossus_reanimated_from_my_graveyard_is_refused() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Reanimate", 10), ("Diregraf Colossus", 10)],
        &[("Swamp", 40), ("Thoughtseize", 20)],
        &[("Swamp", 3), ("Reanimate", 1), ("Diregraf Colossus", 1)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(
        &mut game,
        THEM,
        "Thoughtseize",
        Some(vec![Target::Player(ME)]),
    );
    let Decision::ChooseFromHand { hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let colossus = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Diregraf Colossus")
        .expect("dealt");
    step(&mut game, Answer::Pick(Some(colossus)));
    pass_until(&mut game, ME, Step::PrecombatMain);
    cast(&mut game, "Reanimate", Some(vec![Target::Card(colossus)]));
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Diregraf Colossus");
            assert_eq!(
                refusal.node,
                "FromGraveyardToBattlefield of a card counting its own graveyard"
            );
        }
        other => panic!("{other:?}"),
    }
}

/// CR 101.2: past a Graveyard Warden the Colossus can't enter, so what
/// its entering would count is never asked: it stays, and Reanimate's
/// life is still lost, where without the lock the engine refuses.
#[test]
fn diregraf_colossus_reanimated_past_a_graveyard_lock_stays() {
    let mut game = deal_both(
        &[
            ("Swamp", 40),
            ("Reanimate", 10),
            ("Diregraf Colossus", 5),
            ("Graveyard Warden", 5),
        ],
        &[("Swamp", 40), ("Thoughtseize", 20)],
        &[
            ("Swamp", 1),
            ("Reanimate", 1),
            ("Diregraf Colossus", 1),
            ("Graveyard Warden", 1),
        ],
        &[("Swamp", 1), ("Thoughtseize", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(
        &mut game,
        THEM,
        "Thoughtseize",
        Some(vec![Target::Player(ME)]),
    );
    let Decision::ChooseFromHand { hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let colossus = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Diregraf Colossus")
        .expect("dealt");
    step(&mut game, Answer::Pick(Some(colossus)));
    pass_until(&mut game, ME, Step::PrecombatMain);
    let life = game.player(ME).life();
    cast(&mut game, "Reanimate", Some(vec![Target::Card(colossus)]));
    resolve(&mut game);
    assert!(game.player(ME).graveyard().contains(&colossus));
    assert!(creature(&game, "Diregraf Colossus").is_none());
    assert_eq!(game.player(ME).life(), life - 3);
}

/// CR 109.5, 614.1c: their Colossus, reanimated under my control, counts
/// my graveyard, which it never was in: it enters, with none.
#[test]
fn diregraf_colossus_reanimated_from_their_graveyard_counts_mine() {
    let mut game = deal(
        &[("Swamp", 30), ("Reanimate", 30)],
        &[("Diregraf Colossus", 60)],
        &[("Swamp", 1), ("Reanimate", 1)],
    );
    play(&mut game, "Swamp");
    // They play no land, so their hand overflows into their graveyard.
    my_next_main(&mut game);
    let theirs = game
        .player(THEM)
        .graveyard()
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Diregraf Colossus"))
        .expect("discarded to hand size");
    cast(&mut game, "Reanimate", Some(vec![Target::Card(theirs)]));
    resolve(&mut game);
    let id = creature(&game, "Diregraf Colossus").expect("on the battlefield");
    assert_eq!(game.characteristics()[&id].controller, ME);
    assert_eq!(game.counters_on(id, &Counter::PlusOne), 0);
}

/// Counters for each card in a graveyard other than its controller's
/// alone are refused by name, not counted from theirs.
#[test]
fn entering_with_counters_for_each_card_in_all_graveyards_is_refused() {
    let game = deal(
        &[("Swamp", 30), ("Every Yard Colossus", 30)],
        &[("Island", 60)],
        &[("Every Yard Colossus", 1)],
    );
    let c = in_hand(&game, ME, "Every Yard Colossus").unwrap();
    let refusal = game.refusal(c).expect("refused");
    assert!(
        refusal
            .node
            .contains("EntersWithCounters for each of other than cards in your graveyard"),
        "{refusal:?}"
    );
}

/// CR 614.1c: a Colossus entering beside a hidden card in its controller's
/// graveyard can't count the Zombies there, and is refused rather than
/// read as none.
#[test]
fn diregraf_colossus_cant_count_a_hidden_card_in_my_graveyard() {
    let mut game = planned(
        &[
            ("Forest", 4),
            ("Island", 4),
            ("Swamp", 4),
            ("Diregraf Colossus", 4),
            ("Strategic Planning", 4),
        ],
        true,
    );
    assert!(game
        .player(ME)
        .graveyard()
        .iter()
        .any(|c| game.card(*c).is_none()));
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Diregraf Colossus", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Diregraf Colossus");
            assert_eq!(
                refusal.node,
                "EntersWithCounters for each card in a graveyard"
            );
        }
        other => panic!("{other:?}"),
    }
}

/// Once its owner has shown Anger, whose haste works from a graveyard
/// unseen by the log (CR 113.6b), a hidden card in that graveyard may be
/// another Anger: the presumption doesn't hold, and the game refuses.
#[test]
fn a_hidden_card_isnt_presumed_inert_beside_a_shown_graveyard_static() {
    let mut game = planned(
        &[
            ("Forest", 5),
            ("Island", 5),
            ("Anger", 5),
            ("Strategic Planning", 5),
        ],
        true,
    );
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "a hidden card");
            assert_eq!(
                refusal.node,
                "a hidden card in a graveyard beside a graveyard static"
            );
            assert!(refusal.why.contains("113.6b"), "{}", refusal.why);
        }
        other => panic!("{other:?}"),
    }
}

/// CR 702.14c: Goblin King gives my Raging Goblin mountainwalk, so while
/// they control a Mountain their Raging Goblin can't block it.
#[test]
fn mountainwalk_cant_be_blocked_while_they_control_a_mountain() {
    let mut game = deal_both(
        &[("Mountain", 30), ("Goblin King", 15), ("Raging Goblin", 15)],
        &[("Mountain", 40), ("Raging Goblin", 20)],
        &[("Mountain", 4), ("Goblin King", 1), ("Raging Goblin", 1)],
        &[("Mountain", 1), ("Raging Goblin", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    let theirs = creature(&game, "Raging Goblin").expect("theirs");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin King", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    let mine = game
        .permanents()
        .iter()
        .find(|(id, p)| {
            **id != theirs && game.card(p.card).is_some_and(|t| t.name == "Raging Goblin")
        })
        .map(|(id, _)| *id)
        .expect("mine");
    while !matches!(game.decision(), Decision::Attackers { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Attack(vec![(mine, THEM)]));
    while !matches!(game.decision(), Decision::Blockers { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    let Decision::Blockers { can, .. } = game.decision() else {
        unreachable!("waited for it")
    };
    assert!(can.contains(&theirs), "untapped, it could block another");
    assert!(game
        .clone()
        .step(Answer::Block(vec![(theirs, mine)]))
        .is_err());
    step(&mut game, Answer::Block(vec![]));
}

/// CR 508.3d, 508.4: Adeline's "Whenever you attack" triggers as Raging
/// Goblin attacks, and its token enters tapped and attacking the
/// opponent, never declared, so Adeline doesn't trigger again; combat
/// deals both creatures' damage.
#[test]
fn adeline_makes_a_token_attacking_each_opponent_when_you_attack() {
    let mut game = deal(
        &[
            ("Plains", 30),
            ("Mountain", 10),
            ("Adeline, Resplendent Cathar", 10),
            ("Raging Goblin", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 3),
            ("Mountain", 1),
            ("Adeline, Resplendent Cathar", 1),
            ("Raging Goblin", 1),
        ],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Adeline, Resplendent Cathar", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(goblin, THEM)]));
    assert_eq!(game.stack().len(), 1, "one trigger, for the attack");
    resolve(&mut game);
    assert!(game.stack().is_empty(), "the token never attacked");
    let token = creature(&game, "Human Token").expect("the token");
    assert!(game.permanents()[&token].tapped);
    assert!(game.attacks().contains(&(token, THEM)));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
}

/// CR 702.21a: Flowering of the White Tree gives Isamaru ward {1}, so
/// their Lightning Bolt targeting it triggers ward, and the Bolt is
/// countered unless they pay {1}; paid, it resolves and Isamaru, 4/3,
/// dies. My own spell targeting it wouldn't trigger it.
#[test]
fn ward_counters_an_opponents_spell_unless_they_pay() {
    for pays in [false, true] {
        let mut game = deal_both(
            &[
                ("Plains", 40),
                ("Isamaru, Hound of Konda", 10),
                ("Flowering of the White Tree", 10),
            ],
            &[("Mountain", 40), ("Lightning Bolt", 20)],
            &[
                ("Plains", 2),
                ("Isamaru, Hound of Konda", 1),
                ("Flowering of the White Tree", 1),
            ],
            &[("Mountain", 2), ("Lightning Bolt", 1)],
        );
        play(&mut game, "Plains");
        cast(&mut game, "Isamaru, Hound of Konda", None);
        resolve(&mut game);
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
        my_next_main(&mut game);
        play(&mut game, "Plains");
        cast(&mut game, "Flowering of the White Tree", None);
        resolve(&mut game);
        let isamaru = creature(&game, "Isamaru, Hound of Konda").unwrap();
        assert_eq!(game.characteristics()[&isamaru].pt, Some(pt(4, 3)));
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
        let bolt = in_hand(&game, THEM, "Lightning Bolt").unwrap();
        cast_as(
            &mut game,
            THEM,
            "Lightning Bolt",
            Some(vec![Target::Object(isamaru)]),
        );
        assert_eq!(game.stack().len(), 2, "ward triggered over the Bolt");
        let Decision::PayUnless {
            player,
            owed,
            actions,
            ..
        } = resolve(&mut game)
        else {
            panic!("{:?}", game.decision())
        };
        assert_eq!((player, owed.generic), (THEM, 1));
        if pays {
            let mut actions = actions;
            loop {
                let pay = actions
                    .iter()
                    .find(|a| matches!(a, Payment::Spend(_)))
                    .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
                    .copied()
                    .expect("a Mountain untapped");
                match step(&mut game, Answer::Pay(pay)) {
                    Decision::PayUnless { actions: a, .. } => actions = a,
                    _ => break,
                }
            }
            resolve(&mut game);
            assert!(creature(&game, "Isamaru, Hound of Konda").is_none());
        } else {
            step(&mut game, Answer::Pay(Payment::Cancel));
            assert!(game.player(THEM).graveyard().contains(&bolt));
            assert!(game.stack().is_empty());
            assert!(creature(&game, "Isamaru, Hound of Konda").is_some());
        }
    }
}

/// Pay what `d` asks, tapping lands named `first` before any other.
fn pay_tapping_first(game: &mut Game, mut d: Decision, first: &str) {
    while let Decision::Pay { actions, .. } = d {
        let named = |a: &&Payment| match a {
            Payment::Mana(m) => game
                .permanents()
                .get(&m.source)
                .and_then(|p| game.card(p.card))
                .is_some_and(|t| t.name == first),
            _ => false,
        };
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(named))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
}

/// The permission casts offered to me now.
fn permitted(game: &Game) -> Vec<(CardId, chancellor_of_the_spires::model::ObjectId)> {
    match game.decision() {
        Decision::Priority {
            player: ME,
            actions,
        } => actions
            .iter()
            .filter_map(|a| match a {
                Action::CastPermitted(c, by, _) => Some((*c, *by)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// CR 101.2: Kunoros's "Players can't cast spells from graveyards" (on a
/// Graveyard Warden) takes back Lurrus's permission too: the Bolted
/// Spectral Sailor it offers is no longer offered once the Warden enters.
#[test]
fn a_graveyard_lock_stops_lurrus_permission() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Island", 10),
            ("Spectral Sailor", 10),
            ("Lurrus of the Dream-Den", 5),
            ("Graveyard Warden", 5),
        ],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[
            ("Plains", 2),
            ("Island", 1),
            ("Spectral Sailor", 1),
            ("Lurrus of the Dream-Den", 1),
            ("Graveyard Warden", 1),
        ],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Island");
    let sailor = in_hand(&game, ME, "Spectral Sailor").expect("dealt");
    cast_card(&mut game, sailor, None);
    resolve(&mut game);
    let on = creature(&game, "Spectral Sailor").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(on)]),
    );
    resolve(&mut game);
    assert!(game.player(ME).graveyard().contains(&sailor));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let lurrus = in_hand(&game, ME, "Lurrus of the Dream-Den").expect("dealt");
    let d = step(&mut game, Answer::Act(Action::Cast(lurrus)));
    pay_tapping_first(&mut game, d, "Plains");
    resolve(&mut game);
    let lurrus = creature(&game, "Lurrus of the Dream-Den").expect("entered");
    assert_eq!(permitted(&game), vec![(sailor, lurrus)]);
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    assert!(creature(&game, "Graveyard Warden").is_some());
    assert!(matches!(
        game.decision(),
        Decision::Priority { player: ME, .. }
    ));
    assert_eq!(permitted(&game), Vec::new(), "the graveyards are closed");
}

/// CR 601.3: Lurrus of the Dream-Den's "Once during each of your turns,
/// you may cast a permanent spell with mana value 2 or less from your
/// graveyard." My Bolted Spectral Sailor is offered from my graveyard once
/// Lurrus is on the battlefield, Opt (an instant) never. Cast from there
/// and Bolted again, it waits for my next turn, and in their turn Sailor's
/// flash doesn't let Lurrus's permission cast it.
#[test]
fn lurrus_lets_one_permanent_spell_be_cast_from_my_graveyard_each_of_my_turns() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Island", 10),
            ("Spectral Sailor", 10),
            ("Opt", 5),
            ("Lurrus of the Dream-Den", 5),
        ],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[
            ("Plains", 3),
            ("Island", 1),
            ("Spectral Sailor", 1),
            ("Opt", 1),
            ("Lurrus of the Dream-Den", 1),
        ],
        &[("Mountain", 1), ("Lightning Bolt", 2)],
    );
    let bolt = |game: &mut Game, on| {
        cast_as(game, THEM, "Lightning Bolt", Some(vec![Target::Object(on)]));
        resolve(game);
    };
    play(&mut game, "Island");
    let sailor = in_hand(&game, ME, "Spectral Sailor").expect("dealt");
    cast_card(&mut game, sailor, None);
    resolve(&mut game);
    let on = creature(&game, "Spectral Sailor").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    bolt(&mut game, on);
    assert!(game.player(ME).graveyard().contains(&sailor));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let opt = in_hand(&game, ME, "Opt").expect("dealt");
    cast_card(&mut game, opt, None);
    if let Decision::Scry { cards, .. } = resolve(&mut game) {
        step(
            &mut game,
            Answer::Scry {
                top: cards,
                bottom: vec![],
            },
        );
    }
    assert!(game.player(ME).graveyard().contains(&opt));
    assert!(permitted(&game).is_empty(), "no Lurrus yet");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let lurrus = in_hand(&game, ME, "Lurrus of the Dream-Den").expect("dealt");
    let d = step(&mut game, Answer::Act(Action::Cast(lurrus)));
    pay_tapping_first(&mut game, d, "Plains");
    resolve(&mut game);
    let lurrus = creature(&game, "Lurrus of the Dream-Den").expect("entered");
    assert_eq!(
        permitted(&game),
        vec![(sailor, lurrus)],
        "the Sailor, not Opt"
    );
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let cast = actions
        .iter()
        .copied()
        .find(|a| matches!(a, Action::CastPermitted(c, ..) if *c == sailor))
        .expect("offered");
    let d = step(&mut game, Answer::Act(cast));
    pay_tapping_first(&mut game, d, "Island");
    assert!(!game.player(ME).graveyard().contains(&sailor));
    resolve(&mut game);
    let on = creature(&game, "Spectral Sailor").expect("entered again");
    // Bolted in my turn: back in my graveyard, the permission used.
    step(&mut game, Answer::Act(Action::Pass));
    assert!(
        matches!(game.decision(), Decision::Priority { player: THEM, .. }),
        "{:?}",
        game.decision()
    );
    bolt(&mut game, on);
    assert!(game.player(ME).graveyard().contains(&sailor));
    assert_eq!(game.active(), ME);
    assert_eq!(permitted(&game), Vec::new(), "once a turn");
    // Their turn: Sailor's flash would let it be cast now, but Lurrus's
    // permission is in my turns only.
    pass_until(&mut game, THEM, Step::PrecombatMain);
    step(&mut game, Answer::Act(Action::Pass));
    assert!(
        matches!(game.decision(), Decision::Priority { player: ME, .. }),
        "{:?}",
        game.decision()
    );
    assert_eq!(game.active(), THEM);
    assert_eq!(permitted(&game), Vec::new(), "not in their turn");
    my_next_main(&mut game);
    assert_eq!(permitted(&game), vec![(sailor, lurrus)], "my next turn");
}

/// CR 202.3e, 601.2e: a creature with {X} in its cost has X 0 in my
/// graveyard, where Lurrus's permission reads it, and what I choose on the
/// stack, which the permission would bound; its cast by the permission is
/// refused by name.
#[test]
fn lurrus_refuses_a_spell_with_x_by_name() {
    let mut game = deal_both(
        &[
            ("Plains", 40),
            ("X Test Bear", 10),
            ("Lurrus of the Dream-Den", 10),
        ],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[
            ("Plains", 3),
            ("X Test Bear", 1),
            ("Lurrus of the Dream-Den", 1),
        ],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Plains");
    let bear = in_hand(&game, ME, "X Test Bear").expect("dealt");
    cast_x(&mut game, bear, 0, vec![]);
    resolve(&mut game);
    let on = creature(&game, "X Test Bear").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(on)]),
    );
    resolve(&mut game);
    assert!(game.player(ME).graveyard().contains(&bear));
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Plains");
    }
    cast(&mut game, "Lurrus of the Dream-Den", None);
    resolve(&mut game);
    let lurrus = creature(&game, "Lurrus of the Dream-Den").expect("entered");
    assert_eq!(permitted(&game), vec![(bear, lurrus)]);
    let refused = game.step(Answer::Act(Action::CastPermitted(
        bear,
        lurrus,
        match game.decision() {
            Decision::Priority { actions, .. } => actions
                .iter()
                .find_map(|a| match a {
                    Action::CastPermitted(_, _, n) => Some(*n),
                    _ => None,
                })
                .expect("offered"),
            d => panic!("{d:?}"),
        },
    )));
    assert!(
        matches!(&refused, Err(Rejected::Refused { card, .. }) if card == "X Test Bear"),
        "{:?}",
        refused.err()
    );
}

/// CR 702.139a, 116.2g: Lurrus of the Dream-Den revealed as my companion
/// stays outside the game, offered only in my main phase with the stack
/// empty; {3} puts it into my hand without the stack, and only once.
#[test]
fn a_companion_is_put_into_hand_for_three_once_a_game() {
    let mut companion = deck(&[("Plains", 60)]);
    companion.companion = Some(card("Lurrus of the Dream-Den"));
    let mut game = Game::start(Setup {
        format: Format::Constructed,
        decks: vec![companion, deck(&[("Swamp", 60)])],
        mulligans: false,
        seed: 0,
    })
    .unwrap();
    let lurrus = game.player(ME).companion().expect("revealed");
    assert!(!game.player(ME).hand().contains(&lurrus));
    let offered = |game: &Game| match game.decision() {
        Decision::Priority { player, actions } => {
            player == ME && actions.contains(&Action::Companion(lurrus))
        }
        _ => false,
    };
    pass_until(&mut game, ME, Step::Upkeep);
    assert!(!offered(&game), "not outside a main phase");
    pass_until(&mut game, ME, Step::PrecombatMain);
    assert!(offered(&game));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(
        !actions.contains(&Action::Companion(lurrus)),
        "not in another's turn"
    );
    for _ in 0..3 {
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Plains");
        pass_until(&mut game, THEM, Step::Upkeep);
    }
    pass_until(&mut game, ME, Step::PrecombatMain);
    let mut d = step(&mut game, Answer::Act(Action::Companion(lurrus)));
    let mut paid = 0;
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a Plains");
        paid += matches!(pay, Payment::Mana(_)) as u32;
        d = step(&mut game, Answer::Pay(pay));
    }
    assert_eq!(paid, 3, "{{3}}");
    assert!(game.stack().is_empty(), "a special action");
    assert!(game.player(ME).hand().contains(&lurrus));
    assert!(game.player(ME).companion().is_none());
    assert!(!offered(&game), "once a game");
}

/// CR 702.139a: only a card with a companion ability is revealed as one.
#[test]
fn a_card_without_companion_is_no_companion() {
    let mut forest = deck(&[("Forest", 60)]);
    forest.companion = Some(card("Grizzly Bears"));
    let set_up = Game::start(Setup {
        format: Format::Constructed,
        decks: vec![forest, deck(&[("Swamp", 60)])],
        mulligans: false,
        seed: 0,
    });
    assert!(matches!(set_up, Err(SetupError::NotACompanion(n)) if n == "Grizzly Bears"));
}

/// CR 702.170a–b, 116.2k: Outcaster Trailblazer plotted for {2}{G} in my
/// main phase is exiled without the stack; it can't be cast from exile the
/// turn it became plotted, and on my next turn it is cast without paying
/// its mana cost (CR 702.170d).
#[test]
fn a_plotted_card_is_cast_free_on_a_later_turn() {
    let mut game = deal(
        &[("Forest", 40), ("Outcaster Trailblazer", 20)],
        &[("Swamp", 60)],
        &[("Forest", 3), ("Outcaster Trailblazer", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let trailblazer = in_hand(&game, ME, "Outcaster Trailblazer").unwrap();
    let mut d = step(&mut game, Answer::Act(Action::Plot(trailblazer)));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a Forest");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert!(game.stack().is_empty(), "a special action");
    assert!(game.exile().contains(&trailblazer));
    assert!(game.plotted().any(|(c, _)| c == trailblazer));
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(
        !actions.contains(&Action::CastPlotted(trailblazer)),
        "not the turn it became plotted"
    );
    my_next_main(&mut game);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(actions.contains(&Action::CastPlotted(trailblazer)));
    let mut d = step(&mut game, Answer::Act(Action::CastPlotted(trailblazer)));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .copied()
            .expect("nothing to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert!(game.plotted().next().is_none());
    assert!(!game.exile().contains(&trailblazer));
    resolve(&mut game);
    assert!(creature(&game, "Outcaster Trailblazer").is_some());
}

/// CR 707.9a–b, 707.5: Phantasmal Image entering as a copy of Mogg
/// Fanatic is a Mogg Fanatic that is an Illusion too and has "When this
/// creature becomes the target of a spell or ability, sacrifice it."; the
/// Fanatic it copied aiming at it makes it trigger, and it is sacrificed
/// before the damage (CR 603.2c, 603.3).
#[test]
fn phantasmal_image_copies_and_is_sacrificed_as_it_becomes_a_target() {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Island", 20),
            ("Mogg Fanatic", 10),
            ("Phantasmal Image", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 1),
            ("Island", 1),
            ("Mogg Fanatic", 1),
            ("Phantasmal Image", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Mogg Fanatic", None);
    resolve(&mut game);
    let fanatic = creature(&game, "Mogg Fanatic").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Island");
    let image = in_hand(&game, ME, "Phantasmal Image").unwrap();
    cast(&mut game, "Phantasmal Image", None);
    let d = resolve(&mut game);
    let Decision::EnterAsCopy { of, may, .. } = d else {
        panic!("{d:?}")
    };
    assert!(may);
    assert_eq!(of, vec![fanatic]);
    step(&mut game, Answer::Copy(Some(fanatic)));
    let copy = permanent_of(&game, image);
    assert_eq!(game.card(image).unwrap().name, "Mogg Fanatic");
    let now = &game.characteristics()[&copy];
    let has = |t: &str| now.subtypes.iter().any(|s| format!("{s:?}").contains(t));
    assert!(has("Goblin") && has("Illusion"), "{:?}", now.subtypes);
    let Decision::Targets { .. } = activate(&mut game, fanatic) else {
        panic!("a target")
    };
    step(&mut game, Answer::Targets(vec![Target::Object(copy)]));
    assert_eq!(
        game.stack().len(),
        2,
        "the Fanatic's ability and the Image's trigger"
    );
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&copy), "sacrificed");
    assert!(game.player(ME).graveyard().contains(&image));
    assert_eq!(game.card(image).unwrap().name, "Phantasmal Image");
}

/// CR 701.13a, 406.2: Tormod's Crypt, sacrificed as its cost, exiles every
/// card in the target player's graveyard, itself among them by then.
#[test]
fn tormods_crypt_exiles_a_graveyard_and_itself_in_it() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Mogg Fanatic", 15),
            ("Tormod's Crypt", 15),
        ],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Mogg Fanatic", 1), ("Tormod's Crypt", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Mogg Fanatic", None);
    resolve(&mut game);
    let fanatic = creature(&game, "Mogg Fanatic").unwrap();
    let Decision::Targets { .. } = activate(&mut game, fanatic) else {
        panic!("a target")
    };
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(ME).graveyard().len(), 1);
    cast(&mut game, "Tormod's Crypt", None);
    resolve(&mut game);
    let crypt = creature(&game, "Tormod's Crypt").unwrap();
    let Decision::Targets { slots, .. } = activate(&mut game, crypt) else {
        panic!("a target")
    };
    assert!(slots[0].contains(&Target::Player(ME)));
    step(&mut game, Answer::Targets(vec![Target::Player(ME)]));
    assert_eq!(game.player(ME).graveyard().len(), 2, "the Crypt sacrificed");
    resolve(&mut game);
    assert!(game.player(ME).graveyard().is_empty());
    assert_eq!(game.exile().len(), 2);
}

/// CR 107.3i, 608.2h, 503.1a: Graveborn Muse's "At the beginning of your
/// upkeep, you draw X cards and lose X life, where X is the number of
/// Zombies you control", the Muse a Zombie itself, so two with Walking
/// Corpse.
#[test]
fn graveborn_muse_draws_and_costs_life_for_each_zombie() {
    let mut game = deal(
        &[
            ("Swamp", 30),
            ("Graveborn Muse", 15),
            ("Walking Corpse", 15),
        ],
        &[("Forest", 60)],
        &[("Swamp", 5), ("Graveborn Muse", 1), ("Walking Corpse", 1)],
    );
    for _ in 0..3 {
        play(&mut game, "Swamp");
        my_next_main(&mut game);
    }
    play(&mut game, "Swamp");
    cast(&mut game, "Graveborn Muse", None);
    resolve(&mut game);
    my_next_main(&mut game);
    assert_eq!(game.player(ME).life(), 19, "one Zombie at this upkeep");
    play(&mut game, "Swamp");
    cast(&mut game, "Walking Corpse", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, ME, Step::Upkeep);
    let hand = game.player(ME).hand().len();
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand + 2);
    assert_eq!(game.player(ME).life(), 17);
}

/// CR 101.4, 701.13a: Yarok's Fenlurker's "When this creature enters,
/// each opponent exiles a card from their hand": the opponent chooses
/// which, and nothing of mine is asked.
#[test]
fn yaroks_fenlurker_has_each_opponent_exile_a_card_of_their_choosing() {
    let mut game = deal(
        &[("Swamp", 30), ("Yarok's Fenlurker", 30)],
        &[("Forest", 60)],
        &[("Swamp", 2), ("Yarok's Fenlurker", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Yarok's Fenlurker", None);
    let mine = game.player(ME).hand().len();
    let theirs = game.player(THEM).hand().len();
    resolve(&mut game);
    resolve(&mut game);
    let Decision::ExileFromHand { player, hand } = game.decision() else {
        panic!("a card to exile, not {:?}", game.decision())
    };
    assert_eq!(player, THEM);
    assert_eq!(hand.len(), theirs);
    assert!(
        game.clone()
            .step(Answer::Pick(Some(game.player(ME).hand()[0])))
            .is_err(),
        "only a card of their own hand"
    );
    assert!(
        game.clone().step(Answer::Pick(None)).is_err(),
        "a card, with one in hand"
    );
    step(&mut game, Answer::Pick(Some(hand[0])));
    assert_eq!(game.player(THEM).hand().len(), theirs - 1);
    assert_eq!(game.player(ME).hand().len(), mine);
    assert!(game.exile().contains(&hand[0]));
}

/// CR 508.1c: Topiary Stomper's "This creature can't attack or block
/// unless you control seven or more lands", with six it can't, with seven
/// it can.
#[test]
fn topiary_stomper_attacks_only_with_seven_lands() {
    let mut game = deal(
        &[("Forest", 50), ("Topiary Stomper", 10)],
        &[("Forest", 60)],
        &[("Forest", 6), ("Topiary Stomper", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Topiary Stomper", None);
    while !matches!(game.decision(), Decision::Search { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    let Decision::Search { known, .. } = game.decision() else {
        unreachable!()
    };
    step(&mut game, Answer::Find(Found::Card(known[0])));
    let stomper = creature(&game, "Topiary Stomper").unwrap();
    // With no creature that can attack, the engine asks for no
    // declaration (CR 508.1a).
    for lands in [5, 6] {
        my_next_main(&mut game);
        play(&mut game, "Forest");
        while game.step_now() != Step::End {
            assert!(
                !matches!(game.decision(), Decision::Attackers { .. }),
                "an attack with {lands} lands"
            );
            step(&mut game, Answer::Act(Action::Pass));
        }
    }
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let (can, _) = to_attackers(&mut game);
    assert_eq!(can, vec![stomper], "with seven lands");
}

/// CR 509.1b: Topiary Stomper's "can't attack or block unless you control
/// seven or more lands" keeps it from blocking with four: no block of
/// Raging Goblin is asked for, and the Goblin deals its damage. Seven
/// lands lifting it is the attack test's, the same check.
#[test]
fn topiary_stomper_cant_block_with_four_lands() {
    let mut game = deal_both(
        &[("Forest", 50), ("Topiary Stomper", 10)],
        &[("Mountain", 50), ("Raging Goblin", 10)],
        &[("Forest", 3), ("Topiary Stomper", 1)],
        &[("Mountain", 1), ("Raging Goblin", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Topiary Stomper", None);
    while !matches!(game.decision(), Decision::Search { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    let Decision::Search { known, .. } = game.decision() else {
        unreachable!()
    };
    step(&mut game, Answer::Find(Found::Card(known[0])));
    let stomper = creature(&game, "Topiary Stomper").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    let life = game.player(ME).life();
    while !matches!(game.decision(), Decision::Attackers { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Attack(vec![(goblin, ME)]));
    // With no creature that can block, the engine asks for no
    // declaration (CR 509.1a).
    while game.step_now() <= Step::EndOfCombat {
        assert!(
            !matches!(game.decision(), Decision::Blockers { .. }),
            "a block with four lands"
        );
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(game.permanents().contains_key(&stomper));
    assert_eq!(game.player(ME).life(), life - 1);
}

/// CR 608.2d, 701.26b: Frantic Search's "Untap up to three lands" asks
/// its caster, as it resolves after the discard, which of the tapped lands
/// to untap: no more than three, none twice and none untapped, and those
/// chosen untap.
#[test]
fn frantic_search_untaps_up_to_three_tapped_lands() {
    let mut game = deal(
        &[("Island", 50), ("Frantic Search", 10)],
        &[("Island", 60)],
        &[("Island", 4), ("Frantic Search", 1)],
    );
    play(&mut game, "Island");
    for _ in 0..3 {
        my_next_main(&mut game);
        play(&mut game, "Island");
    }
    cast(&mut game, "Frantic Search", None);
    let Decision::Discard { hand, count, .. } = resolve(&mut game) else {
        panic!("the discard first")
    };
    let d = step(&mut game, Answer::Discard(hand[..count].to_vec()));
    let Decision::UntapUpTo { player, n, legal } = d else {
        panic!("{d:?}")
    };
    assert_eq!(
        (player, n, legal.len()),
        (ME, 3, 3),
        "the three tapped Islands"
    );
    let untapped = game
        .permanents()
        .iter()
        .find(|(_, p)| !p.tapped)
        .map(|(id, _)| *id)
        .expect("the fourth Island");
    assert!(game.clone().step(Answer::Untap(vec![untapped])).is_err());
    assert!(game
        .clone()
        .step(Answer::Untap(vec![legal[0], legal[0]]))
        .is_err());
    step(&mut game, Answer::Untap(legal[..2].to_vec()));
    assert!(!game.permanents()[&legal[0]].tapped);
    assert!(!game.permanents()[&legal[1]].tapped);
    assert!(game.permanents()[&legal[2]].tapped);
}

/// The payments offered once `name` is cast and every untapped land I
/// control is tapped for mana.
fn cast_tapping_all(game: &mut Game, name: &str, targets: Option<Vec<Target>>) -> Vec<Payment> {
    let c = in_hand(game, ME, name).expect("in hand");
    let mut d = step(game, Answer::Act(Action::Cast(c)));
    if let Some(t) = targets {
        d = step(game, Answer::Targets(t));
    }
    loop {
        let Decision::Pay { actions, .. } = d else {
            panic!("{d:?}")
        };
        let Some(tap) = actions.iter().find(|a| matches!(a, Payment::Mana(_))) else {
            return actions;
        };
        d = step(game, Answer::Pay(*tap));
    }
}

/// CR 107.4f, 119.4, 601.2h: a Phyrexian symbol is paid with one mana of
/// its colour or 2 life. Vault Skirge's {1}{B/P} with one Swamp is paid
/// only with 2 life; Dismember's {1}{B/P}{B/P} with two is paid with 2
/// life and both, or 4 life and one, the other left in the pool.
#[test]
fn phyrexian_mana_is_paid_with_its_colour_or_two_life() {
    let mut game = deal(
        &[("Swamp", 30), ("Vault Skirge", 15), ("Dismember", 15)],
        &[("Forest", 60)],
        &[("Swamp", 2), ("Vault Skirge", 1), ("Dismember", 1)],
    );
    play(&mut game, "Swamp");
    let offered = cast_tapping_all(&mut game, "Vault Skirge", None);
    let b = ManaPool::of([Mana::Black]);
    assert!(
        !offered.iter().any(|a| matches!(a, Payment::Spend(_))),
        "{offered:?}"
    );
    assert!(
        offered.contains(&Payment::SpendPayingLife(b, 2)),
        "{offered:?}"
    );
    step(&mut game, Answer::Pay(Payment::SpendPayingLife(b, 2)));
    assert_eq!(game.player(ME).life(), 18);
    resolve(&mut game);
    let skirge = creature(&game, "Vault Skirge").expect("resolved");

    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let offered = cast_tapping_all(&mut game, "Dismember", Some(vec![Target::Object(skirge)]));
    let bb = ManaPool::of([Mana::Black, Mana::Black]);
    assert!(
        offered.contains(&Payment::SpendPayingLife(bb, 2)),
        "{offered:?}"
    );
    assert!(
        offered.contains(&Payment::SpendPayingLife(b, 4)),
        "{offered:?}"
    );
    step(&mut game, Answer::Pay(Payment::SpendPayingLife(b, 4)));
    assert_eq!(game.player(ME).life(), 14);
    assert_eq!(*game.player(ME).pool(), b, "one {{B}} left");
    resolve(&mut game);
    assert!(creature(&game, "Vault Skirge").is_none(), "-5/-5");
}

/// CR 610.3, 610.3c: Banisher Priest exiles their Grizzly Bears until it
/// leaves the battlefield; bolted, it dies and the Bears return under
/// their owner's control.
#[test]
fn banisher_priest_exiles_until_it_leaves_the_battlefield() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Mountain", 10),
            ("Banisher Priest", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[
            ("Plains", 3),
            ("Mountain", 1),
            ("Banisher Priest", 1),
            ("Lightning Bolt", 1),
        ],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    let card = game.permanents()[&bears].card;
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Banisher Priest", None);
    let d = resolve(&mut game);
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(slots, vec![vec![Target::Object(bears)]]);
    step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    resolve(&mut game);
    assert!(creature(&game, "Grizzly Bears").is_none());
    let priest = creature(&game, "Banisher Priest").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(priest)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Banisher Priest").is_none());
    let back = creature(&game, "Grizzly Bears").expect("returned");
    assert_eq!(game.permanents()[&back].card, card);
    assert_eq!(game.characteristics()[&back].controller, THEM);
}

/// CR 610.3, 303.4c: Sheltered by Ghosts exiles their Grizzly Bears until
/// it leaves the battlefield; the creature it enchants bolted, the Aura
/// is put into the graveyard as a state-based action (CR 704.5m) and the
/// Bears return under their owner's control.
#[test]
fn sheltered_by_ghosts_returns_what_it_exiled_when_its_creature_dies() {
    let mut game = deal_both(
        &[
            ("Plains", 20),
            ("Mountain", 20),
            ("Raging Goblin", 7),
            ("Sheltered by Ghosts", 7),
            ("Lightning Bolt", 6),
        ],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[
            ("Plains", 2),
            ("Mountain", 2),
            ("Raging Goblin", 1),
            ("Sheltered by Ghosts", 1),
            ("Lightning Bolt", 1),
        ],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    let card = game.permanents()[&bears].card;
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(
        &mut game,
        "Sheltered by Ghosts",
        Some(vec![Target::Object(goblin)]),
    );
    let d = resolve(&mut game);
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(slots, vec![vec![Target::Object(bears)]]);
    step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    resolve(&mut game);
    assert!(creature(&game, "Grizzly Bears").is_none(), "exiled");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(goblin)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Raging Goblin").is_none());
    assert!(
        creature(&game, "Sheltered by Ghosts").is_none(),
        "the Aura is gone"
    );
    let back = creature(&game, "Grizzly Bears").expect("returned");
    assert_eq!(game.permanents()[&back].card, card);
    assert_eq!(game.characteristics()[&back].controller, THEM);
}

/// CR 702.190a, 509.1h, 601.2h: Michelangelo's Technique's sneak is
/// offered only in its caster's declare blockers step, returning an
/// unblocked attacking creature of theirs to hand rather than paying its
/// mana cost. Resolving, it looks at the top eight cards and puts up to
/// two creature cards of total mana value 6 or less onto the battlefield
/// (CR 202.3): a land, three cards or a total of 8 aren't legal choices.
/// The rest go on the bottom.
#[test]
fn michelangelos_technique_sneaks_in_for_an_unblocked_attacker() {
    let mut game = deal(
        &[
            ("Forest", 24),
            ("Grizzly Bears", 12),
            ("Craw Wurm", 12),
            ("Michelangelo's Technique", 12),
        ],
        &[("Island", 60)],
        &[
            ("Forest", 4),
            ("Grizzly Bears", 1),
            ("Michelangelo's Technique", 1),
        ],
    );
    let technique = in_hand(&game, ME, "Michelangelo's Technique").unwrap();
    let sneak = |game: &Game| {
        let Decision::Priority { actions, .. } = game.decision() else {
            return None;
        };
        actions
            .into_iter()
            .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == technique))
    };
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    assert!(sneak(&game).is_none(), "not in a main phase");
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(bears, THEM)]));
    assert!(sneak(&game).is_none(), "not before blockers are declared");
    while game.step_now() < Step::DeclareBlockers {
        match game.decision() {
            Decision::Blockers { .. } => step(&mut game, Answer::Block(vec![])),
            _ => step(&mut game, Answer::Act(Action::Pass)),
        };
    }
    let alt = sneak(&game).expect("offered in my declare blockers step");
    let mut d = step(&mut game, Answer::Act(alt));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("four Forests pay {3}{G}");
        d = step(&mut game, Answer::Pay(pay));
    }
    let Decision::ReturnToHand { count, legal, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!((count, legal.clone()), (1, vec![bears]));
    step(&mut game, Answer::ReturnToHand(legal));
    assert!(in_hand(&game, ME, "Grizzly Bears").is_some());
    let library = game.player(ME).library().len();
    let d = resolve(&mut game);
    let Decision::ChooseMatching {
        cards,
        up_to,
        total_mana_value,
        ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert_eq!((cards.len(), up_to, total_mana_value), (8, 2, Some(6)));
    let of = |name: &str| -> Vec<CardId> {
        cards
            .iter()
            .copied()
            .filter(|c| game.card(*c).is_some_and(|t| t.name == name))
            .collect()
    };
    let (forests, bears_seen, wurms) = (of("Forest"), of("Grizzly Bears"), of("Craw Wurm"));
    let illegal = |game: &mut Game, chosen: &[CardId]| {
        let finds = chosen.iter().map(|c| Found::Card(*c)).collect();
        assert!(
            matches!(game.step(Answer::Finds(finds)), Err(Rejected::Illegal(_))),
            "{chosen:?}"
        );
    };
    let forest = *forests.first().expect("a Forest among the eight");
    let wurm = *wurms.first().expect("a Craw Wurm among the eight");
    let bear = *bears_seen.first().expect("a Grizzly Bears among the eight");
    illegal(&mut game, &[forest]);
    illegal(&mut game, &[wurm, bear]);
    if let [a, b, ..] = bears_seen.as_slice() {
        illegal(&mut game, &[*a, *b, wurm]);
    }
    step(&mut game, Answer::Finds(vec![Found::Card(wurm)]));
    assert!(creature(&game, "Craw Wurm").is_some());
    // The other seven on the bottom, the library one card shorter.
    let lib = game.player(ME).library();
    assert_eq!(lib.len(), library - 1);
    let mut bottom: Vec<CardId> = lib.iter().rev().take(7).copied().collect();
    let mut rest: Vec<CardId> = cards.into_iter().filter(|c| *c != wurm).collect();
    bottom.sort();
    rest.sort();
    assert_eq!(bottom, rest);
}

/// CR 700.2c, 608.2c: Archdruid's Charm's first mode finds a creature or
/// land card, put onto the battlefield tapped if it's a land card and
/// otherwise into the hand; casting it chooses no target, though another
/// mode has two.
#[test]
fn archdruids_charm_puts_a_land_found_onto_the_battlefield_and_a_creature_in_hand() {
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Grizzly Bears", 15),
            ("Archdruid's Charm", 15),
        ],
        &[("Island", 60)],
        &[("Forest", 3), ("Archdruid's Charm", 2)],
    );
    let charm = |game: &mut Game, find: &str| -> CardId {
        let c = in_hand(game, ME, "Archdruid's Charm").unwrap();
        let Decision::Mode { modes, .. } = step(game, Answer::Act(Action::Cast(c))) else {
            panic!("{:?}", game.decision())
        };
        assert!(modes.contains(&mode(0)), "{modes:?}");
        let mut d = step(game, Answer::Mode(mode(0)));
        while let Decision::Pay { actions, .. } = d {
            d = step(game, Answer::Pay(actions[0]));
        }
        let Decision::Search { known, .. } = resolve(game) else {
            panic!("{:?}", game.decision())
        };
        let found = *known
            .iter()
            .find(|k| game.card(**k).is_some_and(|t| t.name == find))
            .expect("in the library");
        step(game, Answer::Find(Found::Card(found)));
        found
    };
    play(&mut game, "Forest");
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Forest");
    }
    let forest = charm(&mut game, "Forest");
    let entered = game
        .permanents()
        .values()
        .find(|p| p.card == forest)
        .expect("a land card: onto the battlefield");
    assert!(entered.tapped);
    my_next_main(&mut game);
    let bears = charm(&mut game, "Grizzly Bears");
    assert!(
        game.player(ME).hand().contains(&bears),
        "otherwise: the hand"
    );
    assert!(!game.permanents().values().any(|p| p.card == bears));
}

/// CR 608.2c: Coiling Oracle's "reveal the top card of your library. If
/// it's a land card, put it onto the battlefield. Otherwise, put that card
/// into your hand": the "otherwise" only when the "if" didn't hold, each
/// card it reveals going to just one of the two places.
#[test]
fn coiling_oracle_puts_a_land_onto_the_battlefield_and_otherwise_into_hand() {
    let mut game = deal(
        &[("Forest", 15), ("Island", 15), ("Coiling Oracle", 30)],
        &[("Island", 60)],
        &[("Forest", 1), ("Island", 1), ("Coiling Oracle", 2)],
    );
    play(&mut game, "Forest");
    for _ in 0..2 {
        my_next_main(&mut game);
        if in_hand(&game, ME, "Island").is_some() {
            play(&mut game, "Island");
        }
        let top = *game.player(ME).library().front().expect("a library");
        cast(&mut game, "Coiling Oracle", None);
        resolve(&mut game);
        resolve(&mut game);
        let land = game.card(top).expect("revealed").type_line.contains("Land");
        let entered = game.permanents().values().any(|p| p.card == top);
        let held = game.player(ME).hand().contains(&top);
        assert_eq!((entered, held), (land, !land), "one place, by what it is");
    }
}

/// CR 118.9, 107.3a, 601.2h: Blazing Shoal cast by exiling a red card
/// with mana value X from the hand rather than paying its mana cost: X is
/// that card's mana value, 12 for Volcanic Salvo, so Raging Goblin gets
/// +12/+0.
#[test]
fn blazing_shoal_exiles_a_red_card_from_hand_and_its_mana_value_is_x() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Raging Goblin", 10),
            ("Blazing Shoal", 10),
            ("Volcanic Salvo", 10),
        ],
        &[("Island", 60)],
        &[
            ("Mountain", 1),
            ("Raging Goblin", 1),
            ("Blazing Shoal", 1),
            ("Volcanic Salvo", 1),
        ],
    );
    let shoal = in_hand(&game, ME, "Blazing Shoal").unwrap();
    let salvo = in_hand(&game, ME, "Volcanic Salvo").unwrap();
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let alt = actions
        .into_iter()
        .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == shoal))
        .expect("offered");
    let mut d = step(&mut game, Answer::Act(alt));
    if let Decision::Targets { .. } = d {
        d = step(&mut game, Answer::Targets(vec![Target::Object(goblin)]));
    }
    if let Decision::Pay { .. } = d {
        d = step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::PayCards { count, legal, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(count, 1);
    assert!(legal.contains(&salvo));
    assert!(!legal.contains(&shoal), "on the stack");
    step(&mut game, Answer::Choose(vec![salvo]));
    assert!(game.exile().contains(&salvo));
    resolve(&mut game);
    assert_eq!(game.characteristics()[&goblin].pt, Some(pt(13, 1)));
}

/// CR 118.9, 102.1: Force of Virtue's "If it's not your turn, you may
/// exile a white card from your hand rather than pay this spell's mana
/// cost." In my own turn it isn't offered, with no land to pay for it; in
/// theirs it is, paid by exiling my other Force of Virtue, and it resolves.
#[test]
fn force_of_virtues_exile_is_offered_only_when_it_isnt_your_turn() {
    let mut game = deal_both(
        &[("Island", 30), ("Force of Virtue", 30)],
        &[("Swamp", 60)],
        &[("Force of Virtue", 2)],
        &[],
    );
    let offered = |game: &Game| -> Option<Action> {
        let Decision::Priority { player, actions } = game.decision() else {
            return None;
        };
        assert_eq!(player, ME);
        actions
            .into_iter()
            .find(|a| matches!(a, Action::CastAlternative(c, _) if game.card(*c).unwrap().name == "Force of Virtue"))
    };
    assert_eq!(game.active(), ME);
    assert!(offered(&game).is_none(), "my turn");
    pass_until(&mut game, THEM, Step::Upkeep);
    step(&mut game, Answer::Act(Action::Pass));
    assert_eq!(game.active(), THEM);
    let alt = offered(&game).expect("their turn");
    let Action::CastAlternative(force, _) = alt else {
        unreachable!()
    };
    let mut d = step(&mut game, Answer::Act(alt));
    if let Decision::Pay { .. } = d {
        d = step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::PayCards { count, legal, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(count, 1);
    assert!(!legal.contains(&force), "on the stack");
    let other = legal[0];
    assert_eq!(game.card(other).unwrap().name, "Force of Virtue");
    step(&mut game, Answer::Choose(vec![other]));
    assert!(game.exile().contains(&other));
    resolve(&mut game);
    assert!(creature(&game, "Force of Virtue").is_some());
}

/// CR 107.3a, 704.5f: Sickening Shoal's "-X/-X", X the mana value of the
/// black card it exiled, Grave Titan's 6: their Grizzly Bears dies.
#[test]
fn sickening_shoal_gives_minus_x_minus_x_for_the_card_it_exiled() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Sickening Shoal", 10), ("Grave Titan", 10)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Swamp", 3), ("Sickening Shoal", 1), ("Grave Titan", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let shoal = in_hand(&game, ME, "Sickening Shoal").expect("one kept");
    let titan = in_hand(&game, ME, "Grave Titan").expect("one kept");
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let alt = actions
        .iter()
        .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == shoal))
        .copied()
        .expect("offered");
    let mut d = step(&mut game, Answer::Act(alt));
    if let Decision::Targets { .. } = d {
        d = step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    }
    if let Decision::Pay { .. } = d {
        d = step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::PayCards { legal, .. } = d else {
        panic!("{d:?}")
    };
    assert!(legal.contains(&titan));
    step(&mut game, Answer::Choose(vec![titan]));
    resolve(&mut game);
    assert_eq!(creature(&game, "Grizzly Bears"), None, "2/2 at -6/-6");
}

/// CR 701.9b, 608.2h, 608.2g: Malcolm's combat damage puts a chorus
/// counter on it, draws and discards the card its controller chooses; the
/// cast of that card waits on four chorus counters, which three hits don't
/// reach; at the fourth it may be declined, and taken it refuses by name,
/// since this engine doesn't cast a card while an instruction resolves.
#[test]
fn malcolm_discards_the_card_chosen_and_refuses_the_free_cast_at_four_counters() {
    let mut game = deal(
        &[("Island", 40), ("Malcolm, Alluring Scoundrel", 20)],
        &[("Forest", 60)],
        &[("Island", 2), ("Malcolm, Alluring Scoundrel", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Malcolm, Alluring Scoundrel", None);
    resolve(&mut game);
    let malcolm = creature(&game, "Malcolm, Alluring Scoundrel").unwrap();
    for hit in 1..=4u32 {
        my_next_main(&mut game);
        to_attackers(&mut game);
        step(&mut game, Answer::Attack(vec![(malcolm, THEM)]));
        let d = (0..20)
            .find_map(|_| match game.decision() {
                d @ Decision::Discard { .. } => Some(d),
                Decision::Blockers { .. } => {
                    step(&mut game, Answer::Block(vec![]));
                    None
                }
                _ => {
                    step(&mut game, Answer::Act(Action::Pass));
                    None
                }
            })
            .expect("a discard");
        let Decision::Discard {
            player,
            count,
            random,
            hand,
        } = d
        else {
            unreachable!()
        };
        assert_eq!((player, count, random), (ME, 1, false));
        assert_eq!(
            game.counters_on(
                malcolm,
                &chancellor_of_the_spires::model::Counter::Named("chorus".into())
            ),
            hit
        );
        let card = *hand.last().unwrap();
        match game.step(Answer::Discard(vec![card])) {
            Ok(_) if hit < 4 => {
                assert!(game.player(ME).graveyard().contains(&card));
                assert!(game.stack().is_empty());
                through_combat(&mut game);
            }
            Ok(Decision::May { player: ME, .. }) if hit == 4 => {
                assert!(game.player(ME).graveyard().contains(&card));
                let mut declined = game.clone();
                declined.step(Answer::May(false)).unwrap();
                assert!(declined.player(ME).graveyard().contains(&card));
                match game.step(Answer::May(true)) {
                    Err(Rejected::Refused { card, refusal }) => {
                        assert_eq!(card, "Malcolm, Alluring Scoundrel");
                        assert_eq!(refusal.node, "CastWithoutPaying");
                    }
                    r => panic!("{r:?}"),
                }
                return;
            }
            r => panic!("hit {hit}: {r:?}"),
        }
    }
    panic!("the fourth hit refuses");
}

/// Whether `source` offers an ability other than a mana ability now.
fn activatable(game: &Game, source: chancellor_of_the_spires::model::ObjectId) -> bool {
    match game.decision() {
        Decision::Priority { actions, .. } => actions
            .iter()
            .any(|a| matches!(a, Action::Activate(x) if x.source == source)),
        _ => false,
    }
}

/// CR 602.5: Weathered Wayfarer's "Activate only if an opponent controls
/// more lands than you" is offered only once they have more.
#[test]
fn weathered_wayfarer_searches_only_while_an_opponent_has_more_lands() {
    let mut game = deal_both(
        &[("Plains", 50), ("Weathered Wayfarer", 10)],
        &[("Forest", 60)],
        &[("Plains", 1), ("Weathered Wayfarer", 1)],
        &[("Forest", 2)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Weathered Wayfarer", None);
    resolve(&mut game);
    let wayfarer = creature(&game, "Weathered Wayfarer").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    assert!(!activatable(&game, wayfarer), "one land each");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    assert!(activatable(&game, wayfarer), "two lands to my one");
}

/// CR 602.5, 207.2c: Barbarian Ring's threshold ability is offered only
/// with seven or more cards in its controller's graveyard.
#[test]
fn barbarian_ring_deals_its_damage_only_at_threshold() {
    let mut game = deal(
        &[("Mountain", 50), ("Barbarian Ring", 10)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Barbarian Ring", 1)],
    );
    play(&mut game, "Barbarian Ring");
    let ring = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Barbarian Ring")
        })
        .map(|(o, _)| *o)
        .unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    for _ in 0..20 {
        let cards = game.player(ME).graveyard().len();
        assert_eq!(
            activatable(&game, ring),
            cards >= 7,
            "{cards} in the graveyard"
        );
        if cards >= 7 {
            return;
        }
        my_next_main(&mut game);
    }
    panic!("never reached threshold");
}

/// Pays what an activation owes with the first payment offered each time.
fn pay_all(game: &mut Game, mut d: Decision) -> Decision {
    while let Decision::Pay { actions, .. } = &d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
    d
}

fn untapped_lands(game: &Game, p: PlayerId) -> usize {
    game.permanents()
        .values()
        .filter(|perm| {
            game.owner(perm.card) == p
                && !perm.tapped
                && game
                    .card(perm.card)
                    .is_some_and(|t| ["Forest", "Swamp", "Mountain"].contains(&t.name.as_str()))
        })
        .count()
}

/// CR 602.2b, 107.3a: Pernicious Deed's "{X}, Sacrifice this
/// enchantment" announces X as it is activated, costs X mana, and
/// destroys each artifact, creature and enchantment of mana value X or
/// less: Llanowar Elves at 1, not Grizzly Bears at 2.
#[test]
fn pernicious_deed_destroys_up_to_the_x_announced_as_it_was_activated() {
    let mut game = deal_both(
        &[("Forest", 25), ("Swamp", 25), ("Pernicious Deed", 10)],
        &[
            ("Forest", 30),
            ("Llanowar Elves", 15),
            ("Grizzly Bears", 15),
        ],
        &[("Forest", 2), ("Swamp", 1), ("Pernicious Deed", 1)],
        &[("Forest", 2), ("Llanowar Elves", 1), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Llanowar Elves", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Pernicious Deed", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    my_next_main(&mut game);
    if let Some(land) = ["Forest", "Swamp"]
        .into_iter()
        .find(|l| in_hand(&game, ME, l).is_some())
    {
        play(&mut game, land);
    }
    let lands = untapped_lands(&game, ME);
    let deed = creature(&game, "Pernicious Deed").unwrap();
    let d = activate(&mut game, deed);
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    let d = step(&mut game, Answer::X(1));
    pay_all(&mut game, d);
    assert_eq!(untapped_lands(&game, ME), lands - 1, "X is one mana");
    resolve(&mut game);
    assert!(creature(&game, "Llanowar Elves").is_none(), "mana value 1");
    assert!(creature(&game, "Grizzly Bears").is_some(), "mana value 2");
    assert!(creature(&game, "Pernicious Deed").is_none(), "sacrificed");
}

/// CR 107.3a, 107.3i: Blast Zone's "{X}{X}, {T}: Put X charge counters on
/// this land" costs X twice over for the one X announced.
#[test]
fn blast_zone_pays_its_x_twice_and_puts_x_charge_counters() {
    let mut game = deal(
        &[("Mountain", 40), ("Blast Zone", 20)],
        &[("Forest", 60)],
        &[("Mountain", 2), ("Blast Zone", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Blast Zone");
    let zone = creature(&game, "Blast Zone").unwrap();
    let charge = chancellor_of_the_spires::model::Counter::Named("charge".into());
    assert_eq!(game.counters_on(zone, &charge), 1, "enters with one");
    let d = activate(&mut game, zone);
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    let d = step(&mut game, Answer::X(1));
    pay_all(&mut game, d);
    assert_eq!(untapped_lands(&game, ME), 0, "{{X}}{{X}} at 1 is two mana");
    resolve(&mut game);
    assert_eq!(game.counters_on(zone, &charge), 2);
}

/// CR 608.2h: Blast Zone's "Destroy each nonland permanent with mana value
/// equal to the number of charge counters on this land." counts the one
/// charge counter it entered with, on the land as it last existed,
/// sacrificed to pay: Raging Goblin, of mana value 1, is destroyed, and
/// Grizzly Bears, of 2, and the lands, all 0, stay.
#[test]
fn blast_zone_destroys_each_nonland_permanent_of_its_counters_mana_value() {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Forest", 20),
            ("Raging Goblin", 5),
            ("Grizzly Bears", 5),
            ("Blast Zone", 10),
        ],
        &[("Island", 60)],
        &[
            ("Mountain", 1),
            ("Forest", 2),
            ("Raging Goblin", 1),
            ("Grizzly Bears", 1),
            ("Blast Zone", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Blast Zone");
    let zone = creature(&game, "Blast Zone").unwrap();
    let lands = game
        .permanents()
        .keys()
        .filter(|o| game.characteristics()[o].is(CardType::Land))
        .count();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    let blast = actions
        .iter()
        .find(|a| {
            matches!(a, Action::Activate(x) if x.source == zone)
                && !matches!(
                    game.clone().step(Answer::Act(**a)),
                    Ok(Decision::AnnounceX { .. })
                )
        })
        .copied()
        .expect("the destroy ability is offered");
    let d = step(&mut game, Answer::Act(blast));
    pay_all(&mut game, d);
    assert!(!game.permanents().contains_key(&zone), "sacrificed to pay");
    resolve(&mut game);
    assert_eq!(creature(&game, "Raging Goblin"), None);
    assert!(creature(&game, "Grizzly Bears").is_some());
    let left = game
        .permanents()
        .keys()
        .filter(|o| game.characteristics()[o].is(CardType::Land))
        .count();
    assert_eq!(left, lands - 1, "only the Zone, sacrificed");
}

/// "Each nonland permanent with mana value equal to the number of charge
/// counters on this artifact", with none: Ornithopter, of mana value 0,
/// is destroyed, and the Swamp, of 0 too, stays, being a land.
#[test]
fn a_sweep_of_nonland_permanents_by_mana_value_leaves_the_lands() {
    let mut game = deal(
        &[("Swamp", 30), ("Ornithopter", 10), ("Zero Zone", 10)],
        &[("Island", 60)],
        &[("Swamp", 1), ("Ornithopter", 1), ("Zero Zone", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Ornithopter", None);
    resolve(&mut game);
    cast(&mut game, "Zero Zone", None);
    resolve(&mut game);
    let zone = creature(&game, "Zero Zone").unwrap();
    let swamp = creature(&game, "Swamp").unwrap();
    let d = activate(&mut game, zone);
    pay_all(&mut game, d);
    resolve(&mut game);
    assert_eq!(creature(&game, "Ornithopter"), None);
    assert_eq!(creature(&game, "Swamp"), Some(swamp));
}

/// "Destroy each nonland permanent.": Raging Goblin and their Flying Men
/// go, the lands stay.
#[test]
fn destroy_each_nonland_permanent_leaves_the_lands() {
    let mut game = deal_both(
        &[
            ("Swamp", 20),
            ("Mountain", 20),
            ("Raging Goblin", 10),
            ("Nonland Sweep", 10),
        ],
        &[("Island", 40), ("Flying Men", 20)],
        &[
            ("Swamp", 1),
            ("Mountain", 1),
            ("Raging Goblin", 1),
            ("Nonland Sweep", 1),
        ],
        &[("Island", 1), ("Flying Men", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Flying Men", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    cast(&mut game, "Nonland Sweep", None);
    resolve(&mut game);
    assert_eq!(creature(&game, "Raging Goblin"), None);
    assert_eq!(creature(&game, "Flying Men"), None);
    for land in ["Swamp", "Mountain", "Island"] {
        assert!(creature(&game, land).is_some(), "{land}");
    }
}

/// Oblivion Stone's "Destroy each nonland permanent without a fate counter
/// on it, then remove all fate counters from all permanents.": my Raging
/// Goblin, given a fate counter, stays and loses it; their Flying Men,
/// with none, go; the lands stay.
#[test]
fn a_fate_counter_saves_a_permanent_from_oblivion_stones_sweep() {
    let fate = Counter::named("fate");
    let mut game = deal_both(
        &[
            ("Mountain", 15),
            ("Swamp", 15),
            ("Raging Goblin", 10),
            ("Fate Marker", 10),
            ("Fate Sweep", 10),
        ],
        &[("Island", 40), ("Flying Men", 20)],
        &[
            ("Mountain", 1),
            ("Swamp", 1),
            ("Raging Goblin", 1),
            ("Fate Marker", 1),
            ("Fate Sweep", 1),
        ],
        &[("Island", 1), ("Flying Men", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Flying Men", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    let goblin = creature(&game, "Raging Goblin").unwrap();
    cast(&mut game, "Fate Marker", Some(vec![Target::Object(goblin)]));
    resolve(&mut game);
    assert_eq!(game.counters_on(goblin, &fate), 1);
    cast(&mut game, "Fate Sweep", None);
    resolve(&mut game);
    assert_eq!(creature(&game, "Raging Goblin"), Some(goblin));
    assert_eq!(game.counters_on(goblin, &fate), 0, "removed after");
    assert_eq!(creature(&game, "Flying Men"), None);
    for land in ["Mountain", "Swamp", "Island"] {
        assert!(creature(&game, land).is_some(), "{land}");
    }
}

/// CR 110.2a, 608.2h: Reanimate puts a creature card from a graveyard onto
/// the battlefield under its caster's control, whoever owns it, and its
/// caster loses life equal to its mana value: 6 for an opponent's Craw
/// Wurm.
#[test]
fn reanimate_returns_a_creature_card_and_costs_its_mana_value_in_life() {
    let mut game = deal(
        &[("Swamp", 30), ("Reanimate", 30)],
        &[("Craw Wurm", 60)],
        &[("Swamp", 1), ("Reanimate", 1)],
    );
    play(&mut game, "Swamp");
    // They play no land, so their hand overflows into their graveyard.
    my_next_main(&mut game);
    let wurm = game
        .player(THEM)
        .graveyard()
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Craw Wurm"))
        .expect("discarded to hand size");
    let life = game.player(ME).life();
    cast(&mut game, "Reanimate", Some(vec![Target::Card(wurm)]));
    resolve(&mut game);
    let id = creature(&game, "Craw Wurm").expect("on the battlefield");
    assert_eq!(game.characteristics()[&id].controller, ME);
    assert_eq!(game.owner(wurm), THEM);
    assert!(!game.player(THEM).graveyard().contains(&wurm));
    assert_eq!(game.player(ME).life(), life - 6);
}

/// CR 101.2: Kunoros's "Creature cards in graveyards can't enter the
/// battlefield" (on a Graveyard Warden): Reanimate's Craw Wurm stays in
/// their graveyard, and I still lose 6 life, the rest of the instruction.
#[test]
fn a_creature_card_reanimated_past_a_graveyard_lock_stays() {
    let mut game = deal(
        &[("Swamp", 30), ("Reanimate", 20), ("Graveyard Warden", 10)],
        &[("Craw Wurm", 60)],
        &[("Swamp", 1), ("Reanimate", 1), ("Graveyard Warden", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let wurm = game
        .player(THEM)
        .graveyard()
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Craw Wurm"))
        .expect("discarded to hand size");
    let life = game.player(ME).life();
    cast(&mut game, "Reanimate", Some(vec![Target::Card(wurm)]));
    resolve(&mut game);
    assert!(creature(&game, "Craw Wurm").is_none());
    assert!(game.player(THEM).graveyard().contains(&wurm));
    assert_eq!(game.player(ME).life(), life - 6);
}

/// CR 101.2: the lock is on creature cards: an artifact card that is no
/// creature still enters past it.
#[test]
fn a_noncreature_card_returns_past_a_creature_graveyard_lock() {
    let mut game = deal(
        &[
            ("Swamp", 30),
            ("Artifact Raiser", 20),
            ("Graveyard Warden", 10),
        ],
        &[("Mind Stone", 60)],
        &[
            ("Swamp", 1),
            ("Artifact Raiser", 1),
            ("Graveyard Warden", 1),
        ],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let stone = game
        .player(THEM)
        .graveyard()
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Mind Stone"))
        .expect("discarded to hand size");
    cast(
        &mut game,
        "Artifact Raiser",
        Some(vec![Target::Card(stone)]),
    );
    resolve(&mut game);
    assert!(!game.player(THEM).graveyard().contains(&stone));
    assert!(creature(&game, "Mind Stone").is_some());
}

/// CR 400.3, 608.2h: Condemn puts the attacking creature on the bottom of
/// its owner's library, and its controller gains life equal to its
/// toughness as it last existed: 1 for Savannah Lions.
#[test]
fn condemn_bottoms_an_attacker_and_its_controller_gains_its_toughness() {
    let mut game = deal_both(
        &[("Plains", 40), ("Savannah Lions", 20)],
        &[("Plains", 40), ("Condemn", 20)],
        &[("Plains", 1), ("Savannah Lions", 1)],
        &[("Plains", 1), ("Condemn", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    let card = game.permanents()[&lions].card;
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    my_next_main(&mut game);
    // CR 508.1k: not yet attacking, so no target for it.
    step(&mut game, Answer::Act(Action::Pass));
    let Decision::Priority { player, actions } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, THEM);
    assert!(
        !actions.iter().any(|a| matches!(a, Action::Cast(c)
            if game.card(*c).is_some_and(|t| t.name == "Condemn"))),
        "Condemn offered with no attacking creature"
    );
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(lions, THEM)]));
    while !matches!(game.decision(), Decision::Priority { player, .. } if player == THEM) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    let life = game.player(ME).life();
    cast_as(
        &mut game,
        THEM,
        "Condemn",
        Some(vec![Target::Object(lions)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Savannah Lions").is_none());
    assert_eq!(game.player(ME).library().back(), Some(&card));
    assert_eq!(game.player(ME).life(), life + 1);
}

/// CR 400.3, 121.1: Azorius Charm's "Put target attacking or blocking
/// creature on top of its owner's library." puts my attacking Savannah
/// Lions on top of my library, the card I draw next.
#[test]
fn azorius_charm_puts_an_attacker_on_top_of_its_owners_library() {
    let mut game = deal_both(
        &[("Plains", 40), ("Savannah Lions", 20)],
        &[("Plains", 20), ("Island", 20), ("Azorius Charm", 20)],
        &[("Plains", 1), ("Savannah Lions", 1)],
        &[("Plains", 1), ("Island", 1), ("Azorius Charm", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    let card = game.permanents()[&lions].card;
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(lions, THEM)]));
    while !matches!(game.decision(), Decision::Priority { player, .. } if player == THEM) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    let charm = in_hand(&game, THEM, "Azorius Charm").unwrap();
    let Decision::Mode { .. } = step(&mut game, Answer::Act(Action::Cast(charm))) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Mode(mode(2)));
    let d = step(&mut game, Answer::Targets(vec![Target::Object(lions)]));
    pay_all(&mut game, d);
    resolve(&mut game);
    assert!(creature(&game, "Savannah Lions").is_none());
    assert_eq!(game.player(ME).library().front(), Some(&card));
    assert_ne!(game.player(ME).library().back(), Some(&card));
}

/// CR 509.1g, 508.1k: Azorius Charm's third mode targets "attacking or
/// blocking": their Wall of Wood only once it blocks, and as combat ends
/// neither it nor my attacking Savannah Lions (CR 511.3).
#[test]
fn azorius_charm_targets_a_blocker_but_no_creature_out_of_combat() {
    let mut game = deal_both(
        &[
            ("Plains", 20),
            ("Island", 20),
            ("Savannah Lions", 10),
            ("Azorius Charm", 10),
        ],
        &[("Forest", 40), ("Wall of Wood", 20)],
        &[
            ("Plains", 1),
            ("Island", 1),
            ("Savannah Lions", 1),
            ("Azorius Charm", 1),
        ],
        &[("Forest", 1), ("Wall of Wood", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let mine = creature(&game, "Savannah Lions").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Wall of Wood", None);
    resolve(&mut game);
    let theirs = creature(&game, "Wall of Wood").unwrap();
    let card = game.permanents()[&theirs].card;
    my_next_main(&mut game);
    play(&mut game, "Island");
    let charm = in_hand(&game, ME, "Azorius Charm").unwrap();
    let mut before = game.clone();
    let Decision::Mode { .. } = step(&mut before, Answer::Act(Action::Cast(charm))) else {
        panic!("{:?}", before.decision())
    };
    assert!(
        before.step(Answer::Mode(mode(2))).is_err(),
        "a target out of combat"
    );
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(mine, THEM)]));
    while !matches!(game.decision(), Decision::Blockers { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(theirs, mine)]));
    while !matches!(game.decision(), Decision::Priority { player, .. } if player == ME) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    let mut after = game.clone();
    through_combat(&mut after);
    while !matches!(after.decision(), Decision::Priority { player, .. } if player == ME) {
        step(&mut after, Answer::Act(Action::Pass));
    }
    assert!(after.permanents().contains_key(&mine) && after.permanents().contains_key(&theirs));
    let Decision::Mode { .. } = step(&mut after, Answer::Act(Action::Cast(charm))) else {
        panic!("{:?}", after.decision())
    };
    assert!(
        after.step(Answer::Mode(mode(2))).is_err(),
        "a target after combat"
    );
    let Decision::Mode { .. } = step(&mut game, Answer::Act(Action::Cast(charm))) else {
        panic!("{:?}", game.decision())
    };
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Mode(mode(2))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(
        slots,
        vec![vec![Target::Object(mine), Target::Object(theirs)]]
    );
    let d = step(&mut game, Answer::Targets(vec![Target::Object(theirs)]));
    pay_all(&mut game, d);
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&theirs));
    assert_eq!(game.player(THEM).library().front(), Some(&card));
}

/// CR 608.2h: Choking Sands' "Destroy target non-Swamp land. If that land
/// was nonbasic, Choking Sands deals 2 damage to the land's controller."
/// reads the destroyed land as it last existed: 2 damage to them for their
/// Tundra, none for their Plains, and 2 for their Darksteel Citadel, which
/// survives and is read as it is.
#[test]
fn choking_sands_reads_the_destroyed_land_as_it_last_existed() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Choking Sands", 20)],
        &[("Plains", 20), ("Tundra", 10), ("Darksteel Citadel", 10)],
        &[("Swamp", 4), ("Choking Sands", 1)],
        &[("Plains", 1), ("Tundra", 1), ("Darksteel Citadel", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Tundra");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Darksteel Citadel");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let named = |game: &Game, name: &str| {
        game.permanents()
            .iter()
            .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == name))
            .map(|(id, _)| *id)
            .unwrap()
    };
    // Darksteel Citadel is indestructible: still there, read as it is.
    for (land, damage, stays) in [
        ("Tundra", 2, false),
        ("Plains", 0, false),
        ("Darksteel Citadel", 2, true),
    ] {
        let mut game = game.clone();
        let id = named(&game, land);
        let life = game.player(THEM).life();
        cast(&mut game, "Choking Sands", Some(vec![Target::Object(id)]));
        resolve(&mut game);
        assert_eq!(game.permanents().contains_key(&id), stays, "{land}");
        assert_eq!(game.player(THEM).life(), life - damage, "{land}");
    }
}

const GIANT: &str = "Bonecrusher Giant // Stomp";

/// The Giant on my battlefield by turn three, Silver Knight (protection
/// from red, first strike) on theirs, and my fifth Mountain played.
fn giant_against_the_knight() -> (
    Game,
    chancellor_of_the_spires::model::ObjectId,
    chancellor_of_the_spires::model::ObjectId,
) {
    let mut game = deal_both(
        &[("Mountain", 40), (GIANT, 20)],
        &[("Plains", 40), ("Silver Knight", 20)],
        &[("Mountain", 5), (GIANT, 2)],
        &[("Plains", 2), ("Silver Knight", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Silver Knight", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, GIANT, None);
    resolve(&mut game);
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    let giant = creature(&game, GIANT).unwrap();
    let knight = creature(&game, "Silver Knight").unwrap();
    (game, giant, knight)
}

/// CR 615.12, 702.16e, 514.2: after Stomp's "Damage can't be prevented
/// this turn", Silver Knight's protection from red still applies but
/// prevents nothing, so blocking Bonecrusher Giant it is dealt the
/// Giant's 4 and dies.
#[test]
fn stomp_lets_damage_through_protection_this_turn() {
    let (mut game, giant, knight) = giant_against_the_knight();
    let stomp = in_hand(&game, ME, GIANT).unwrap();
    let d = step(&mut game, Answer::Act(Action::CastBack(stomp)));
    let d = match d {
        Decision::Targets { .. } => step(&mut game, Answer::Targets(vec![Target::Player(THEM)])),
        d => panic!("{d:?}"),
    };
    pay(&mut game, d);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(giant, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(knight, giant)]));
    while game.step_now() < Step::EndOfCombat {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(!game.permanents().contains_key(&knight), "not prevented");
    assert_eq!(game.permanents()[&giant].damage, 2, "first strike");
}

/// CR 603.2, 115.1: Bonecrusher Giant becoming the target of a spell, my
/// own Stomp, deals 2 damage to that spell's controller, me; then Stomp
/// deals it 2.
#[test]
fn bonecrusher_giant_damages_the_controller_of_a_spell_targeting_it() {
    let (mut game, giant, _) = giant_against_the_knight();
    let stomp = in_hand(&game, ME, GIANT).unwrap();
    let d = step(&mut game, Answer::Act(Action::CastBack(stomp)));
    let d = match d {
        Decision::Targets { .. } => step(&mut game, Answer::Targets(vec![Target::Object(giant)])),
        d => panic!("{d:?}"),
    };
    pay(&mut game, d);
    assert_eq!(game.stack().len(), 2, "Stomp and the Giant's trigger");
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 18);
    resolve(&mut game);
    assert_eq!(game.permanents()[&giant].damage, 2);
}

/// CR 608.2c, 608.2h: Ghastly Demise destroys its target only if the
/// target's toughness is at most the number of cards in my graveyard, as
/// it resolves. The first, with my graveyard empty, leaves Savannah Lions
/// (toughness 1); the second, with the first in it, destroys them.
#[test]
fn ghastly_demise_destroys_only_what_my_graveyard_outnumbers() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Ghastly Demise", 20)],
        &[("Plains", 40), ("Savannah Lions", 20)],
        &[("Swamp", 2), ("Ghastly Demise", 2)],
        &[("Plains", 1), ("Savannah Lions", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Savannah Lions", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let lions = creature(&game, "Savannah Lions").unwrap();
    cast(
        &mut game,
        "Ghastly Demise",
        Some(vec![Target::Object(lions)]),
    );
    resolve(&mut game);
    assert_eq!(game.player(ME).graveyard().len(), 1);
    assert!(creature(&game, "Savannah Lions").is_some());
    cast(
        &mut game,
        "Ghastly Demise",
        Some(vec![Target::Object(lions)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Savannah Lions").is_none());
}

/// CR 702.33d, 608.2c: Overload destroys an artifact with mana value 2 or
/// less, or 5 or less if it was kicked. Su-Chi, mana value 4, survives it
/// unkicked and is destroyed by it kicked.
#[test]
fn overload_kicked_destroys_a_bigger_artifact() {
    let mut game = deal(
        &[("Mountain", 40), ("Overload", 10), ("Su-Chi", 10)],
        &[("Forest", 60)],
        &[("Mountain", 5), ("Overload", 1), ("Su-Chi", 1)],
    );
    play(&mut game, "Mountain");
    for _ in 0..3 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    cast(&mut game, "Su-Chi", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let su_chi = creature(&game, "Su-Chi").unwrap();
    let overload = in_hand(&game, ME, "Overload").unwrap();
    for (kicked, survives) in [(false, true), (true, false)] {
        let mut game = game.clone();
        let d = step(&mut game, Answer::Act(Action::Cast(overload)));
        assert!(matches!(d, Decision::Kicker { .. }), "{d:?}");
        step(&mut game, Answer::Kick(kicked));
        let mut d = step(&mut game, Answer::Targets(vec![Target::Object(su_chi)]));
        while let Decision::Pay { actions, .. } = d {
            let pay = actions
                .iter()
                .find(|a| matches!(a, Payment::Spend(_)))
                .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
                .copied()
                .unwrap();
            d = step(&mut game, Answer::Pay(pay));
        }
        resolve(&mut game);
        assert_eq!(
            creature(&game, "Su-Chi").is_some(),
            survives,
            "kicked {kicked}"
        );
    }
}

const GATEKEEPER: &str = "Gatekeeper of Malakir";

/// CR 603.4, 400.7d, 702.33d: Gatekeeper of Malakir's "When this creature
/// enters, if it was kicked, target player sacrifices a creature of their
/// choice" triggers only off the kicked spell it was: kicked, their
/// Savannah Lions is sacrificed; unkicked, nothing triggers.
#[test]
fn gatekeeper_triggers_only_if_the_spell_was_kicked() {
    let mut game = deal_both(
        &[("Swamp", 40), (GATEKEEPER, 20)],
        &[("Plains", 40), ("Savannah Lions", 20)],
        &[("Swamp", 3), (GATEKEEPER, 1)],
        &[("Plains", 1), ("Savannah Lions", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Savannah Lions", None);
    resolve(&mut game);
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Swamp");
    }
    let gatekeeper = in_hand(&game, ME, GATEKEEPER).unwrap();
    for kicked in [false, true] {
        let mut game = game.clone();
        let d = step(&mut game, Answer::Act(Action::Cast(gatekeeper)));
        assert!(matches!(d, Decision::Kicker { .. }), "{d:?}");
        let mut d = step(&mut game, Answer::Kick(kicked));
        while let Decision::Pay { actions, .. } = d {
            let pay = actions
                .iter()
                .find(|a| matches!(a, Payment::Spend(_)))
                .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
                .copied()
                .unwrap();
            d = step(&mut game, Answer::Pay(pay));
        }
        let d = resolve(&mut game);
        assert!(creature(&game, GATEKEEPER).is_some());
        if !kicked {
            assert!(game.stack().is_empty(), "no trigger unkicked: {d:?}");
            assert!(creature(&game, "Savannah Lions").is_some());
            continue;
        }
        let Decision::Targets { slots, .. } = d else {
            panic!("its trigger's target: {d:?}")
        };
        assert!(slots[0].contains(&Target::Player(THEM)), "{slots:?}");
        step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
        let d = resolve(&mut game);
        if let Decision::Sacrifice { legal, .. } = d {
            step(&mut game, Answer::Sacrifice(legal));
        }
        assert!(creature(&game, "Savannah Lions").is_none(), "sacrificed");
    }
}

/// CR 603.4, 608.2h: Gatekeeper of Malakir's "if it was kicked" is read
/// again as its trigger resolves, of Gatekeeper as it last existed once a
/// Lightning Bolt has killed it in response: it was kicked, so their
/// Savannah Lions is still sacrificed.
#[test]
fn gatekeeper_killed_in_response_was_still_kicked() {
    let mut game = deal_both(
        &[
            ("Swamp", 30),
            ("Mountain", 10),
            (GATEKEEPER, 10),
            ("Lightning Bolt", 10),
        ],
        &[("Plains", 40), ("Savannah Lions", 20)],
        &[
            ("Swamp", 3),
            ("Mountain", 1),
            (GATEKEEPER, 1),
            ("Lightning Bolt", 1),
        ],
        &[("Plains", 1), ("Savannah Lions", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Savannah Lions", None);
    resolve(&mut game);
    for land in ["Swamp", "Swamp", "Mountain"] {
        my_next_main(&mut game);
        play(&mut game, land);
    }
    let gatekeeper = in_hand(&game, ME, GATEKEEPER).unwrap();
    step(&mut game, Answer::Act(Action::Cast(gatekeeper)));
    let mut d = step(&mut game, Answer::Kick(true));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Mana(m) if format!("{m:?}").contains("Swamp")))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Spend(_))))
            .copied()
            .unwrap_or_else(|| panic!("{actions:?}"));
        d = step(&mut game, Answer::Pay(pay));
    }
    let Decision::Targets { .. } = resolve(&mut game) else {
        panic!("its trigger's target: {:?}", game.decision())
    };
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    let on_battlefield = creature(&game, GATEKEEPER).unwrap();
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(on_battlefield)]),
    );
    resolve(&mut game);
    assert!(creature(&game, GATEKEEPER).is_none(), "bolted");
    assert_eq!(game.stack().len(), 1, "its trigger still waits");
    let d = resolve(&mut game);
    if let Decision::Sacrifice { legal, .. } = d {
        step(&mut game, Answer::Sacrifice(legal));
    }
    assert!(creature(&game, "Savannah Lions").is_none(), "sacrificed");
}

const RAUBAHN: &str = "Raubahn, Bull of Ala Mhigo";

/// CR 702.21a–b, 119.4: Raubahn's "Ward—Pay life equal to Raubahn's
/// power" counters their Lightning Bolt unless they pay 2 life, its power
/// as the ward resolves; paid, the Bolt resolves and Raubahn, 2/2, dies.
#[test]
fn raubahns_ward_asks_life_equal_to_its_power() {
    for pays in [false, true] {
        let mut game = deal_both(
            &[("Mountain", 40), (RAUBAHN, 20)],
            &[("Mountain", 40), ("Lightning Bolt", 20)],
            &[("Mountain", 2), (RAUBAHN, 1)],
            &[("Mountain", 2), ("Lightning Bolt", 1)],
        );
        play(&mut game, "Mountain");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
        my_next_main(&mut game);
        play(&mut game, "Mountain");
        cast(&mut game, RAUBAHN, None);
        resolve(&mut game);
        let raubahn = creature(&game, RAUBAHN).unwrap();
        pass_until(&mut game, THEM, Step::PrecombatMain);
        let bolt = in_hand(&game, THEM, "Lightning Bolt").unwrap();
        cast_as(
            &mut game,
            THEM,
            "Lightning Bolt",
            Some(vec![Target::Object(raubahn)]),
        );
        assert_eq!(game.stack().len(), 2, "ward triggered over the Bolt");
        let Decision::PayLifeOr { player, life, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        assert_eq!((player, life), (THEM, 2));
        step(&mut game, Answer::PayLife(pays));
        if pays {
            assert_eq!(game.player(THEM).life(), 18);
            resolve(&mut game);
            assert!(creature(&game, RAUBAHN).is_none());
        } else {
            assert_eq!(game.player(THEM).life(), 20);
            assert!(game.player(THEM).graveyard().contains(&bolt));
            assert!(game.stack().is_empty());
            assert!(creature(&game, RAUBAHN).is_some());
        }
    }
}

/// CR 701.3a, 115.6: Raubahn attacking attaches up to one target
/// Equipment I control, Bonesplitter, to target attacking creature,
/// itself, which then has +2/+0.
#[test]
fn raubahn_attacking_attaches_an_equipment_to_an_attacker() {
    let mut game = deal(
        &[("Mountain", 40), (RAUBAHN, 10), ("Bonesplitter", 10)],
        &[("Forest", 60)],
        &[("Mountain", 3), (RAUBAHN, 1), ("Bonesplitter", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, RAUBAHN, None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Bonesplitter", None);
    resolve(&mut game);
    let raubahn = creature(&game, RAUBAHN).unwrap();
    let splitter = creature(&game, "Bonesplitter").unwrap();
    to_attackers(&mut game);
    let d = step(&mut game, Answer::Attack(vec![(raubahn, THEM)]));
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(
        slots,
        vec![
            vec![Target::Object(splitter), Target::Nothing],
            vec![Target::Object(raubahn)]
        ]
    );
    step(
        &mut game,
        Answer::Targets(vec![Target::Object(splitter), Target::Object(raubahn)]),
    );
    resolve(&mut game);
    assert_eq!(game.characteristics()[&raubahn].pt, Some(pt(4, 2)));
}

/// CR 406.3, 611.2a, 305.2a, 514.2: Escape to the Wilds exiles the top
/// five cards of its caster's library, which they may play until the end
/// of their next turn, and gives them one more land this turn. A land of
/// those five is played as the turn's extra land, a second isn't; a spell
/// of them is cast from exile; and none is offered after their next turn.
#[test]
fn escape_to_the_wilds_lets_its_caster_play_the_exiled_cards_until_their_next_turn_ends() {
    let mut game = deal_both(
        &[
            ("Mountain", 20),
            ("Forest", 20),
            ("Escape to the Wilds", 4),
            ("Grizzly Bears", 16),
        ],
        &[("Forest", 30), ("Craw Wurm", 30)],
        &[("Mountain", 3), ("Forest", 2), ("Escape to the Wilds", 1)],
        &[],
    );
    for land in ["Mountain", "Forest", "Mountain", "Forest"] {
        play(&mut game, land);
        my_next_main(&mut game);
    }
    play(&mut game, "Mountain");
    let top: Vec<CardId> = game.player(ME).library().iter().take(5).copied().collect();
    cast(&mut game, "Escape to the Wilds", None);
    resolve(&mut game);
    assert!(top.iter().all(|c| game.exile().contains(c)));
    let mut playable: Vec<CardId> = game.may_play(ME).collect();
    playable.sort();
    let mut exiled = top.clone();
    exiled.sort();
    assert_eq!(playable, exiled);
    let is = |game: &Game, c: &CardId, name: &str| game.card(*c).is_some_and(|t| t.name == name);
    let lands: Vec<CardId> = top
        .iter()
        .copied()
        .filter(|c| is(&game, c, "Mountain") || is(&game, c, "Forest"))
        .collect();
    assert!(lands.len() >= 2, "the seed exiles two lands: {lands:?}");
    let offered = |game: &Game| {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        actions
    };
    assert!(offered(&game).contains(&Action::PlayLand(lands[0])));
    step(&mut game, Answer::Act(Action::PlayLand(lands[0])));
    assert!(!game.exile().contains(&lands[0]));
    assert!(
        !offered(&game).contains(&Action::PlayLand(lands[1])),
        "two lands this turn are all"
    );
    // Its next turn, the permission still holds, and a land is played
    // from exile as that turn's land.
    my_next_main(&mut game);
    assert!(offered(&game).contains(&Action::PlayLand(lands[1])));
    let bears = *top
        .iter()
        .find(|c| is(&game, c, "Grizzly Bears"))
        .expect("the seed exiles a Grizzly Bears");
    assert!(offered(&game).contains(&Action::Cast(bears)));
    step(&mut game, Answer::Act(Action::PlayLand(lands[1])));
    assert!(
        !offered(&game)
            .iter()
            .any(|a| matches!(a, Action::PlayLand(_))),
        "one land this turn, the extra one ended"
    );
    cast_card(&mut game, bears, None);
    assert!(!game.exile().contains(&bears));
    assert!(!game.may_play(ME).any(|c| c == bears));
    // After it, none is.
    my_next_main(&mut game);
    assert_eq!(game.may_play(ME).count(), 0);
}

/// Pass while a spell or ability is on the stack, or a trigger waits to
/// go on it, stopping at any other decision.
fn settle(game: &mut Game) -> Decision {
    loop {
        match game.decision() {
            Decision::Priority { .. } if !game.stack().is_empty() || !game.pending().is_empty() => {
                step(game, Answer::Act(Action::Pass));
            }
            d => return d,
        }
    }
}

/// CR 701.21a, 101.3: Phyrexian Negator's "Whenever this creature is dealt
/// damage, sacrifice that many permanents". Two Lightning Bolts: the first
/// has its controller choose three of their permanents as it resolves;
/// the second kills it, and they sacrifice as many as they have left, the
/// one Swamp they kept or none.
#[test]
fn phyrexian_negator_has_its_controller_sacrifice_that_many_permanents() {
    for swamps in [3, 4] {
        let mut game = deal_both(
            &[("Swamp", 40), ("Phyrexian Negator", 20)],
            &[("Mountain", 40), ("Lightning Bolt", 20)],
            &[("Swamp", swamps), ("Phyrexian Negator", 1)],
            &[("Mountain", 2), ("Lightning Bolt", 2)],
        );
        play(&mut game, "Swamp");
        for _ in 1..swamps {
            pass_until(&mut game, THEM, Step::PrecombatMain);
            play_as(&mut game, THEM, "Mountain");
            my_next_main(&mut game);
            play(&mut game, "Swamp");
        }
        cast(&mut game, "Phyrexian Negator", None);
        resolve(&mut game);
        let negator = creature(&game, "Phyrexian Negator").unwrap();
        pass_until(&mut game, THEM, Step::PrecombatMain);
        cast_as(
            &mut game,
            THEM,
            "Lightning Bolt",
            Some(vec![Target::Object(negator)]),
        );
        cast_as(
            &mut game,
            THEM,
            "Lightning Bolt",
            Some(vec![Target::Object(negator)]),
        );
        resolve(&mut game);
        let d = settle(&mut game);
        let Decision::Sacrifice {
            player,
            count,
            legal,
            cost,
            ..
        } = d
        else {
            panic!("the first trigger's sacrifice: {d:?}")
        };
        assert_eq!((player, count, cost), (ME, 3, false));
        assert_eq!(legal.len(), swamps + 1, "my Swamps and the Negator");
        assert_eq!(
            game.resolving(),
            Some(game.permanents()[&negator].card),
            "its trigger is resolving"
        );
        let lands: Vec<_> = legal.iter().copied().filter(|o| *o != negator).collect();
        assert!(
            game.clone()
                .step(Answer::Sacrifice(lands[..2].to_vec()))
                .is_err(),
            "exactly three"
        );
        step(&mut game, Answer::Sacrifice(lands[..3].to_vec()));
        let d = settle(&mut game);
        assert!(!game.permanents().contains_key(&negator), "six damage");
        if swamps == 3 {
            assert!(
                matches!(d, Decision::Priority { .. }),
                "nothing left: {d:?}"
            );
        } else {
            let Decision::Sacrifice {
                player,
                count,
                legal,
                ..
            } = d
            else {
                panic!("the second trigger's sacrifice: {d:?}")
            };
            assert_eq!((player, count), (ME, 1), "three asked, one left");
            assert_eq!(legal, vec![lands[3]]);
            step(&mut game, Answer::Sacrifice(legal));
        }
        assert!(game
            .permanents()
            .values()
            .all(|p| game.owner(p.card) == THEM));
    }
}

/// CR 702.86a, 508.5: Eldrazi Ravager's annihilator 1 has the player it
/// attacks sacrifice a permanent of their choice, and still the player it
/// attacked once two Lightning Bolts kill it in response.
#[test]
fn annihilator_has_the_defending_player_sacrifice_a_permanent() {
    let mut game = deal_both(
        &[("Wastes", 40), ("Eldrazi Ravager", 20)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Wastes", 2), ("Eldrazi Ravager", 1)],
        &[("Mountain", 2), ("Lightning Bolt", 2)],
    );
    let wastes = |game: &Game| {
        game.permanents()
            .values()
            .filter(|p| game.card(p.card).unwrap().name == "Wastes")
            .count()
    };
    play(&mut game, "Wastes");
    for _ in 0..30 {
        if wastes(&game) == 6 {
            break;
        }
        pass_until(&mut game, THEM, Step::PrecombatMain);
        if in_hand(&game, THEM, "Mountain").is_some() {
            play_as(&mut game, THEM, "Mountain");
        }
        my_next_main(&mut game);
        if in_hand(&game, ME, "Wastes").is_some() {
            play(&mut game, "Wastes");
        }
    }
    assert_eq!(wastes(&game), 6);
    cast(&mut game, "Eldrazi Ravager", None);
    resolve(&mut game);
    let ravager = creature(&game, "Eldrazi Ravager").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(ravager, THEM)]));
    let d = settle(&mut game);
    let Decision::Sacrifice {
        player,
        count,
        legal,
        cost,
        ..
    } = d
    else {
        panic!("annihilator's sacrifice: {d:?}")
    };
    assert_eq!((player, count, cost), (THEM, 1, false));
    let theirs = |game: &Game| {
        game.permanents()
            .iter()
            .filter(|(_, p)| game.owner(p.card) == THEM)
            .map(|(id, _)| *id)
            .collect::<Vec<_>>()
    };
    assert_eq!(legal, theirs(&game), "any permanent of theirs");
    let before = legal.len();
    step(&mut game, Answer::Sacrifice(vec![legal[0]]));
    assert_eq!(theirs(&game).len(), before - 1);
    through_combat(&mut game);
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(ravager, THEM)]));
    // The trigger on the stack, they kill it in response.
    loop {
        match game.decision() {
            Decision::Priority { player: THEM, .. } if !game.stack().is_empty() => break,
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    }
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(ravager)]),
    );
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(ravager)]),
    );
    resolve(&mut game);
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&ravager));
    let before = theirs(&game).len();
    let d = settle(&mut game);
    let Decision::Sacrifice { player, legal, .. } = d else {
        panic!("annihilator's sacrifice, its creature gone: {d:?}")
    };
    assert_eq!(player, THEM, "the player it attacked");
    step(&mut game, Answer::Sacrifice(vec![legal[0]]));
    assert_eq!(theirs(&game).len(), before - 1);
}

/// CR 701.21a: Springbloom Druid's "you may sacrifice a land. If you do,
/// search …" is refused by name: a "may"'s sacrifice pays for what
/// follows, and as many lands as there are, none, would not.
#[test]
fn a_may_s_sacrifice_is_refused() {
    let game = deal_both(
        &[("Forest", 40), ("Springbloom Druid", 20)],
        &[("Forest", 60)],
        &[("Springbloom Druid", 1)],
        &[],
    );
    let druid = in_hand(&game, ME, "Springbloom Druid").unwrap();
    let refusal = game.refusal(druid).expect("refused");
    assert_eq!(refusal.node, "sacrificing permanents as a \"may\"");
}

/// CR 702.74a, 113.6k, 603.4: Nulldrifter cast for its evoke cost: its
/// "When you cast this spell, draw two cards" triggers from the stack and
/// resolves before it, and as it enters its evoke trigger sacrifices it.
/// Cast for its mana cost, it draws the same and stays.
#[test]
fn nulldrifter_draws_as_it_is_cast_and_is_sacrificed_when_evoked() {
    let mut game = deal_both(
        &[("Island", 40), ("Nulldrifter", 20)],
        &[("Mountain", 60)],
        &[("Island", 3), ("Nulldrifter", 2)],
        &[],
    );
    let islands = |game: &Game| {
        game.permanents()
            .values()
            .filter(|p| game.card(p.card).unwrap().name == "Island")
            .count()
    };
    let to_islands = |game: &mut Game, n: usize| {
        for _ in 0..30 {
            if islands(game) == n {
                return;
            }
            my_next_main(game);
            if in_hand(game, ME, "Island").is_some() {
                play(game, "Island");
            }
        }
        panic!("never {n} Islands");
    };
    play(&mut game, "Island");
    to_islands(&mut game, 3);
    let drifter = in_hand(&game, ME, "Nulldrifter").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let evoke = actions
        .into_iter()
        .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == drifter))
        .expect("its evoke cost is offered");
    let hand = game.player(ME).hand().len();
    let mut d = step(&mut game, Answer::Act(evoke));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert_eq!(islands(&game), 3);
    assert_eq!(
        game.pending().len() + game.stack().len(),
        2,
        "it and its cast trigger"
    );
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand - 1 + 2);
    assert_eq!(game.stack().len(), 1, "Nulldrifter still on the stack");
    resolve(&mut game);
    assert!(creature(&game, "Nulldrifter").is_some(), "it enters");
    assert_eq!(
        game.pending().len() + game.stack().len(),
        1,
        "evoke's trigger"
    );
    settle(&mut game);
    assert!(creature(&game, "Nulldrifter").is_none());
    assert!(game.player(ME).graveyard().contains(&drifter));

    to_islands(&mut game, 7);
    let hand = game.player(ME).hand().len();
    cast(&mut game, "Nulldrifter", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand - 1 + 2);
    resolve(&mut game);
    settle(&mut game);
    assert!(
        creature(&game, "Nulldrifter").is_some(),
        "not evoked, it stays"
    );
}

/// CR 400.7, 702.74a: the evoked Nulldrifter is sacrificed, and Reanimate
/// returning it makes a new object, whose evoke cost no one paid: it stays.
#[test]
fn an_evoked_creature_reanimated_isnt_sacrificed_again() {
    let mut game = deal_both(
        &[
            ("Island", 30),
            ("Swamp", 10),
            ("Nulldrifter", 10),
            ("Reanimate", 10),
        ],
        &[("Mountain", 60)],
        &[
            ("Island", 3),
            ("Swamp", 1),
            ("Nulldrifter", 1),
            ("Reanimate", 1),
        ],
        &[],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let drifter = in_hand(&game, ME, "Nulldrifter").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let evoke = actions
        .into_iter()
        .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == drifter))
        .expect("its evoke cost is offered");
    let mut d = step(&mut game, Answer::Act(evoke));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    settle(&mut game);
    assert!(
        game.player(ME).graveyard().contains(&drifter),
        "evoked away"
    );
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Reanimate", Some(vec![Target::Card(drifter)]));
    resolve(&mut game);
    settle(&mut game);
    assert!(
        creature(&game, "Nulldrifter").is_some(),
        "a new object stays"
    );
}

/// CR 702.35a, 608.2g: Careful Study's discard of Basking Rootwalla exiles
/// it instead, and its trigger asks its owner whether to cast it for its
/// madness cost: taken, it is cast from exile and enters; declined, it
/// goes to the graveyard. The Island discarded beside it goes there either
/// way.
#[test]
fn a_card_with_madness_is_exiled_as_it_is_discarded_and_may_be_cast() {
    for take in [true, false] {
        let mut game = deal(
            &[
                ("Island", 30),
                ("Careful Study", 10),
                ("Basking Rootwalla", 20),
            ],
            &[("Island", 60)],
            &[
                ("Island", 2),
                ("Careful Study", 1),
                ("Basking Rootwalla", 1),
            ],
        );
        play(&mut game, "Island");
        cast(&mut game, "Careful Study", None);
        let Decision::Discard { count, .. } = resolve(&mut game) else {
            panic!("the discard")
        };
        assert_eq!(count, 2);
        let walla = in_hand(&game, ME, "Basking Rootwalla").unwrap();
        let island = in_hand(&game, ME, "Island").unwrap();
        step(&mut game, Answer::Discard(vec![walla, island]));
        assert!(game.exile().contains(&walla), "exiled, not discarded");
        assert!(!game.player(ME).graveyard().contains(&walla));
        assert!(game.player(ME).graveyard().contains(&island));
        let d = resolve(&mut game);
        assert_eq!(
            d,
            Decision::May {
                player: ME,
                card: walla
            }
        );
        let d = step(&mut game, Answer::May(take));
        if take {
            assert!(matches!(d, Decision::Pay { .. }), "{d:?}");
            assert!(!game.exile().contains(&walla));
            // Taken back, the cast is the "may" asked again (CR 733.1).
            let d = step(&mut game, Answer::Pay(Payment::Cancel));
            assert_eq!(
                d,
                Decision::May {
                    player: ME,
                    card: walla
                }
            );
            assert!(game.exile().contains(&walla));
            let mut d = step(&mut game, Answer::May(true));
            while let Decision::Pay { actions, .. } = d {
                d = step(&mut game, Answer::Pay(actions[0]));
            }
            assert!(!game.exile().contains(&walla));
            assert_eq!(game.stack().len(), 1, "the Rootwalla spell");
            resolve(&mut game);
            assert!(creature(&game, "Basking Rootwalla").is_some());
        } else {
            assert!(game.exile().is_empty());
            assert!(game.player(ME).graveyard().contains(&walla));
            assert!(creature(&game, "Basking Rootwalla").is_none());
        }
    }
}

/// Careful Study cast and resolved to its discard, these two cards of my
/// hand discarded.
fn study_discarding(game: &mut Game, first: &str, second: &str) -> Result<Decision, Rejected> {
    play(game, "Island");
    cast(game, "Careful Study", None);
    let Decision::Discard { .. } = resolve(game) else {
        panic!("the discard")
    };
    let a = in_hand(game, ME, first).unwrap();
    let b = game
        .player(ME)
        .hand()
        .iter()
        .copied()
        .find(|c| *c != a && game.card(*c).is_some_and(|t| t.name == second))
        .unwrap();
    game.step(Answer::Discard(vec![a, b]))
}

/// CR 514.3a, 702.35a: Basking Rootwalla discarded to hand size in the
/// cleanup step is exiled, and its trigger goes on the stack then, its
/// owner getting priority in that cleanup step.
#[test]
fn a_madness_card_discarded_to_hand_size_triggers_in_the_cleanup_step() {
    let mut game = deal(
        &[("Island", 30), ("Basking Rootwalla", 30)],
        &[("Island", 60)],
        &[("Basking Rootwalla", 1)],
    );
    my_next_main(&mut game);
    let walla = in_hand(&game, ME, "Basking Rootwalla").unwrap();
    let mut d = game.decision();
    for _ in 0..50 {
        if let Decision::Discard { .. } = d {
            break;
        }
        d = step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(matches!(d, Decision::Discard { count: 1, .. }), "{d:?}");
    let d = step(&mut game, Answer::Discard(vec![walla]));
    assert!(game.exile().contains(&walla));
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert_eq!(game.step_now(), Step::Cleanup);
    assert_eq!(game.active(), ME);
    let d = resolve(&mut game);
    assert_eq!(
        d,
        Decision::May {
            player: ME,
            card: walla
        }
    );
}

/// CR 608.2g, 117.3b: my Rootwalla discarded to their Thoughtseize is cast
/// as its trigger resolves on their turn, and then they, the active
/// player, get priority, not I who cast it.
#[test]
fn after_a_madness_cast_the_active_player_gets_priority() {
    let mut game = deal_both(
        &[("Island", 30), ("Basking Rootwalla", 30)],
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[("Basking Rootwalla", 1)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(
        &mut game,
        THEM,
        "Thoughtseize",
        Some(vec![Target::Player(ME)]),
    );
    let Decision::ChooseFromHand { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let walla = in_hand(&game, ME, "Basking Rootwalla").unwrap();
    step(&mut game, Answer::Pick(Some(walla)));
    assert!(game.exile().contains(&walla));
    let d = resolve(&mut game);
    assert_eq!(
        d,
        Decision::May {
            player: ME,
            card: walla
        }
    );
    let mut d = step(&mut game, Answer::May(true));
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    assert!(
        matches!(d, Decision::Priority { player: THEM, .. }),
        "{d:?}"
    );
    assert_eq!(game.stack().len(), 1, "the Rootwalla spell");
}

/// CR 702.35a: Avacyn's Judgment's "Madness {X}{R}" is a cost the engine
/// can't pay, so the card is refused; discarding it is refused too, since
/// its madness would replace that discard.
#[test]
fn discarding_a_refused_card_with_madness_is_refused() {
    let mut game = deal(
        &[
            ("Island", 30),
            ("Careful Study", 10),
            ("Avacyn's Judgment", 20),
        ],
        &[("Island", 60)],
        &[
            ("Island", 1),
            ("Careful Study", 1),
            ("Avacyn's Judgment", 2),
        ],
    );
    let refused = study_discarding(&mut game, "Avacyn's Judgment", "Avacyn's Judgment");
    match refused {
        Err(Rejected::Refused { card, .. }) => assert_eq!(card, "Avacyn's Judgment"),
        r => panic!("{r:?}"),
    }
}

/// CR 601.2c, 702.35a: Just the Wind discarded with no creature on the
/// battlefield to target can't be cast as its trigger resolves, so it goes to the
/// graveyard even when its owner would cast it.
#[test]
fn a_madness_spell_with_no_legal_target_goes_to_the_graveyard() {
    let mut game = deal(
        &[("Island", 30), ("Careful Study", 10), ("Just the Wind", 20)],
        &[("Island", 60)],
        &[("Island", 2), ("Careful Study", 1), ("Just the Wind", 1)],
    );
    study_discarding(&mut game, "Just the Wind", "Island").unwrap();
    assert_eq!(named(&game, game.exile(), "Just the Wind"), 1);
    let Decision::May { card, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::May(true));
    assert!(game
        .stack()
        .iter()
        .all(|o| !matches!(o, StackObject::Spell { card: c, .. } if *c == card)));
    assert!(game.player(ME).graveyard().contains(&card));
    assert!(!game.exile().contains(&card));
}

/// CR 608.2d, 701.20a, 401.4: Commune with Dinosaurs looks at the top five,
/// and "You may reveal a Dinosaur or land card from among them and put it
/// into your hand" is a choice of up to one card the filter matches, that
/// card revealed: chosen, it goes to the hand and the other four to the
/// bottom; none chosen, the "may" declined, all five go there. A card the
/// filter doesn't match can't be chosen.
#[test]
fn commune_with_dinosaurs_puts_a_land_from_among_five_into_the_hand() {
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Grizzly Bears", 10),
            ("Commune with Dinosaurs", 20),
        ],
        &[("Forest", 60)],
        &[("Forest", 1), ("Commune with Dinosaurs", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Commune with Dinosaurs", None);
    let top: Vec<CardId> = game.player(ME).library().iter().take(5).copied().collect();
    let d = resolve(&mut game);
    let Decision::ChooseMatching {
        player,
        cards,
        up_to,
        reveals,
        ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert_eq!((player, up_to, reveals), (ME, 1, true));
    assert_eq!(cards, top);
    let named = |game: &Game, n: &str| {
        top.iter()
            .copied()
            .find(|c| game.card(*c).unwrap().name == n)
    };
    let other = top
        .iter()
        .copied()
        .find(|c| game.card(*c).unwrap().name != "Forest")
        .expect("a card not a land among the five");
    assert!(matches!(
        game.clone().step(Answer::Finds(vec![Found::Card(other)])),
        Err(Rejected::Illegal(_))
    ));
    let to_bottom = |game: &mut Game, mut d: Decision| {
        for _ in 0..5 {
            match d {
                Decision::Arrange { cards, .. } => d = step(game, Answer::Arrange(cards)),
                _ => return d,
            }
        }
        d
    };
    let hand = game.player(ME).hand().len();
    let mut none = game.clone();
    let d = step(&mut none, Answer::Finds(vec![]));
    to_bottom(&mut none, d);
    assert_eq!(none.player(ME).hand().len(), hand);
    let library = none.player(ME).library();
    assert!(top
        .iter()
        .all(|c| library.iter().skip(library.len() - 5).any(|x| x == c)));
    let forest = named(&game, "Forest").expect("a Forest among five, of 30 in 60");
    let d = step(&mut game, Answer::Finds(vec![Found::Card(forest)]));
    to_bottom(&mut game, d);
    assert_eq!(game.player(ME).hand().len(), hand + 1);
    assert!(game.player(ME).hand().contains(&forest));
    let library = game.player(ME).library();
    let bottom: Vec<CardId> = library.iter().skip(library.len() - 4).copied().collect();
    assert!(top
        .iter()
        .filter(|c| **c != forest)
        .all(|c| bottom.contains(c)));
}

/// CR 602.2b, 601.2h, 602.5b: Quirion Ranger's "Return a Forest you
/// control to its owner's hand: Untap target creature. Activate only once
/// each turn": its target chosen, then a Forest of mine returned, never an
/// Island or the Ranger itself; once a turn, and not with no Forest.
#[test]
fn quirion_ranger_returns_a_forest_to_untap_a_creature() {
    let mut game = deal(
        &[("Forest", 30), ("Island", 10), ("Quirion Ranger", 20)],
        &[("Island", 60)],
        &[("Forest", 1), ("Island", 1), ("Quirion Ranger", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Quirion Ranger", None);
    resolve(&mut game);
    let ranger = creature(&game, "Quirion Ranger").expect("entered");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let forest = creature(&game, "Forest").expect("on the battlefield");
    let Decision::Targets { slots, .. } = activate(&mut game, ranger) else {
        panic!("a target: {:?}", game.decision())
    };
    assert!(slots[0].contains(&Target::Object(ranger)));
    step(&mut game, Answer::Targets(vec![Target::Object(ranger)]));
    let Decision::ReturnToHand { count, legal, .. } = game.decision() else {
        panic!("a Forest to return: {:?}", game.decision())
    };
    assert_eq!(
        (count, legal),
        (1, vec![forest]),
        "a Forest, no Island or Ranger"
    );
    let forests = named(&game, game.player(ME).hand(), "Forest");
    step(&mut game, Answer::ReturnToHand(vec![forest]));
    assert!(
        !game.permanents().contains_key(&forest),
        "returned as a cost"
    );
    assert_eq!(named(&game, game.player(ME).hand(), "Forest"), forests + 1);
    assert!(!offers_activation(&game, ranger), "once each turn");
    resolve(&mut game);
    my_next_main(&mut game);
    assert!(!offers_activation(&game, ranger), "no Forest to return");
    play(&mut game, "Forest");
    assert!(
        offers_activation(&game, ranger),
        "a Forest again, a new turn"
    );
}

/// One cost returning permanents and sacrificing another, or its source,
/// could take the same permanent both ways, which the engine doesn't
/// order: the ability is carried, never offered, its node named, rather
/// than paid one way.
#[test]
fn a_cost_returning_and_sacrificing_is_never_offered() {
    let both = CardText {
        oracle: Oracle::OneFace(
            "Sacrifice a creature, Return a land you control to its owner's hand: Draw a card."
                .into(),
        ),
        ..card("Grizzly Bears")
    };
    let (refused, dormant) = Game::reads(&both);
    assert!(refused.is_none(), "{refused:?}");
    assert!(
        dormant
            .iter()
            .any(|d| d.contains("returning permanents and leaving another way")),
        "{dormant:?}"
    );
}

/// The Birchlore Rangers activations offered now, each with the
/// permanents its cost taps.
fn birchlore_taps(game: &Game) -> Vec<ManaActivation> {
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let birchlore = creature(game, "Birchlore Rangers").unwrap();
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if m.source == birchlore => Some(*m),
            _ => None,
        })
        .collect()
}

/// CR 602.2b, 701.26a, 302.6: Birchlore Rangers's "Tap two untapped Elves
/// you control: Add one mana of any color" taps itself and Llanowar Elves
/// the turn it is cast, its cost not being its own {T}; and once they are
/// tapped, neither Elf makes mana again.
#[test]
fn birchlore_rangers_taps_two_elves_for_any_color() {
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Llanowar Elves", 15),
            ("Birchlore Rangers", 15),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 2),
            ("Llanowar Elves", 1),
            ("Birchlore Rangers", 1),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Llanowar Elves", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Birchlore Rangers", None);
    resolve(&mut game);
    let birchlore = creature(&game, "Birchlore Rangers").unwrap();
    let llanowar = creature(&game, "Llanowar Elves").unwrap();
    let offered = birchlore_taps(&game);
    assert_eq!(offered.len(), 5, "one for each color: {offered:?}");
    let mut both = vec![birchlore, llanowar];
    both.sort();
    assert!(offered.iter().all(|m| m.taps.ids() == both.as_slice()));
    let blue = *offered
        .iter()
        .find(|m| m.adds == ManaPool::of([Mana::Blue]))
        .unwrap();
    step(&mut game, Answer::Act(Action::Mana(blue)));
    assert_eq!(*game.player(ME).pool(), ManaPool::of([Mana::Blue]));
    assert!(game.permanents()[&birchlore].tapped);
    assert!(game.permanents()[&llanowar].tapped);
    assert!(birchlore_taps(&game).is_empty());
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::Mana(m) if m.source == llanowar)));
}

/// Birchlore Rangers counts only Elves: beside Grizzly Bears, a Bear, it
/// is one Elf and can't pay its cost (CR 601.2h).
#[test]
fn birchlore_rangers_wont_tap_what_isnt_an_elf() {
    let mut game = deal(
        &[
            ("Forest", 30),
            ("Grizzly Bears", 15),
            ("Birchlore Rangers", 15),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 3),
            ("Grizzly Bears", 1),
            ("Birchlore Rangers", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Birchlore Rangers", None);
    resolve(&mut game);
    assert!(birchlore_taps(&game).is_empty());
}

/// Heritage Druid's "Tap three untapped Elves you control: Add {G}{G}{G}"
/// takes three of four Elves, once for each three.
#[test]
fn heritage_druid_taps_any_three_of_four_elves() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Heritage Druid", 20),
            ("Birchlore Rangers", 20),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 3),
            ("Heritage Druid", 1),
            ("Birchlore Rangers", 3),
        ],
    );
    for _ in 0..3 {
        play(&mut game, "Forest");
        cast(&mut game, "Birchlore Rangers", None);
        resolve(&mut game);
        my_next_main(&mut game);
    }
    cast(&mut game, "Heritage Druid", None);
    resolve(&mut game);
    let druid = creature(&game, "Heritage Druid").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let taps: Vec<&[_]> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if m.source == druid => Some(m.taps.ids()),
            _ => None,
        })
        .collect();
    assert_eq!(taps.len(), 4, "four ways to choose three of four");
    assert!(taps.iter().all(|t| t.len() == 3));
}

/// CR 701.26a: Drum Elf's "{T}, Tap an untapped Elf you control" taps
/// itself for its {T}, so the other Elf is another: beside Llanowar
/// Elves, that one, and alone, none.
#[test]
fn a_cost_tapping_its_source_taps_another_beside_it() {
    let mut game = deal(
        &[("Forest", 30), ("Llanowar Elves", 15), ("Drum Elf", 15)],
        &[("Forest", 60)],
        &[("Forest", 2), ("Llanowar Elves", 1), ("Drum Elf", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Drum Elf", None);
    resolve(&mut game);
    let drum = creature(&game, "Drum Elf").unwrap();
    let offered = |game: &Game| -> Vec<ManaActivation> {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Mana(m) if m.source == drum => Some(*m),
                _ => None,
            })
            .collect()
    };
    my_next_main(&mut game);
    assert!(offered(&game).is_empty(), "{:?}", offered(&game));
    play(&mut game, "Forest");
    cast(&mut game, "Llanowar Elves", None);
    resolve(&mut game);
    let llanowar = creature(&game, "Llanowar Elves").unwrap();
    let taps: Vec<Vec<_>> = offered(&game)
        .iter()
        .map(|m| m.taps.ids().to_vec())
        .collect();
    assert_eq!(taps, vec![vec![llanowar]]);
}

/// Answers the target decisions the stack asks along the way with the
/// chooser's opponent, passing priority until it is empty.
fn resolve_targeting_them(game: &mut Game) {
    for _ in 0..20 {
        match game.decision() {
            Decision::Targets { player, .. } => {
                let them = if player == ME { THEM } else { ME };
                step(game, Answer::Targets(vec![Target::Player(them)]));
            }
            Decision::Priority { .. } if !game.stack().is_empty() => {
                step(game, Answer::Act(Action::Pass));
            }
            _ => return,
        }
    }
    panic!("the stack never emptied: {:?}", game.decision());
}

/// CR 702.93a, 603.10a, 614.1c: Geralf's Messenger's undying. Bolted, it
/// had no +1/+1 counter, so it returns under its owner's control with
/// one, tapped, and its enters trigger makes me lose 2 life again. Bolted
/// again it had one, so it stays in the graveyard.
#[test]
fn geralf_s_messenger_returns_once_by_undying() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Geralf's Messenger", 20)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Swamp", 3), ("Geralf's Messenger", 1)],
        &[("Mountain", 2), ("Lightning Bolt", 2)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Geralf's Messenger", None);
    resolve_targeting_them(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    let first = creature(&game, "Geralf's Messenger").unwrap();
    let card = game.permanents()[&first].card;
    assert!(game.permanents()[&first].tapped);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(first)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    resolve_targeting_them(&mut game);
    let back = creature(&game, "Geralf's Messenger").expect("returned by undying");
    assert_ne!(back, first, "a new object");
    assert_eq!(game.permanents()[&back].card, card);
    assert_eq!(game.characteristics()[&back].controller, ME);
    assert_eq!(game.counters_on(back, &Counter::PlusOne), 1);
    assert!(game.permanents()[&back].tapped, "it enters tapped");
    assert_eq!(game.player(THEM).life(), 16, "its enters trigger again");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(back)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    assert!(
        game.stack().is_empty(),
        "with its counter, undying doesn't trigger (CR 603.4)"
    );
    assert!(creature(&game, "Geralf's Messenger").is_none());
    assert!(game.player(ME).graveyard().contains(&card));
    assert!(game.stack().is_empty());
}

/// CR 702.79a: Kitchen Finks's persist returns it with a -1/-1 counter,
/// a 2/1 that gains me 2 life again; Bolted with that counter on it, it
/// stays dead.
#[test]
fn kitchen_finks_returns_once_by_persist() {
    let mut game = deal_both(
        &[("Forest", 40), ("Kitchen Finks", 20)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Forest", 3), ("Kitchen Finks", 1)],
        &[("Mountain", 2), ("Lightning Bolt", 2)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Kitchen Finks", None);
    resolve_targeting_them(&mut game);
    assert_eq!(game.player(ME).life(), 22);
    let first = creature(&game, "Kitchen Finks").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(first)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    resolve_targeting_them(&mut game);
    let back = creature(&game, "Kitchen Finks").expect("returned by persist");
    assert_eq!(game.counters_on(back, &Counter::MinusOne), 1);
    assert_eq!(game.counters_on(back, &Counter::PlusOne), 0);
    assert_eq!(game.characteristics()[&back].pt, Some(pt(2, 1)));
    assert_eq!(game.player(ME).life(), 24);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(back)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    resolve_targeting_them(&mut game);
    assert!(creature(&game, "Kitchen Finks").is_none());
}

/// CR 400.7e: undying finds the card its creature became in the
/// graveyard and no later one. In response to its first undying, the
/// Messenger is reanimated and Bolted, returns by a second undying with a
/// +1/+1 counter and is Bolted again: the card in the graveyard is a new
/// object, which the first undying doesn't return.
#[test]
fn undying_finds_no_card_that_left_the_graveyard_and_came_back() {
    let mut game = deal_both(
        &[
            ("Swamp", 40),
            ("Geralf's Messenger", 10),
            ("Grave Churn", 10),
        ],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Swamp", 3), ("Geralf's Messenger", 1), ("Grave Churn", 1)],
        &[("Mountain", 3), ("Lightning Bolt", 3)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Geralf's Messenger", None);
    resolve_targeting_them(&mut game);
    let card = game.permanents()[&creature(&game, "Geralf's Messenger").unwrap()].card;
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    let bolt = |game: &mut Game| {
        let m = creature(game, "Geralf's Messenger").expect("on the battlefield");
        cast_as(game, THEM, "Lightning Bolt", Some(vec![Target::Object(m)]));
        step(game, Answer::Act(Action::Pass));
        step(game, Answer::Act(Action::Pass));
    };
    // The first undying on the stack, which I respond to.
    bolt(&mut game);
    assert_eq!(game.stack().len(), 1);
    step(&mut game, Answer::Act(Action::Pass));
    cast(&mut game, "Grave Churn", Some(vec![Target::Card(card)]));
    step(&mut game, Answer::Act(Action::Pass));
    let d = step(&mut game, Answer::Act(Action::Pass));
    let Decision::Targets { .. } = d else {
        panic!("its enters trigger: {d:?}")
    };
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    // The second undying, above it, returns the Messenger.
    bolt(&mut game);
    assert_eq!(game.stack().len(), 3);
    step(&mut game, Answer::Act(Action::Pass));
    let d = step(&mut game, Answer::Act(Action::Pass));
    let Decision::Targets { .. } = d else {
        panic!("its enters trigger: {d:?}")
    };
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    let last = creature(&game, "Geralf's Messenger").expect("returned by undying");
    assert_eq!(game.counters_on(last, &Counter::PlusOne), 1);
    bolt(&mut game);
    assert!(creature(&game, "Geralf's Messenger").is_none());
    resolve_targeting_them(&mut game);
    assert!(game.stack().is_empty());
    assert!(game.player(ME).graveyard().contains(&card));
    assert!(creature(&game, "Geralf's Messenger").is_none());
}

/// Undying on a card that chooses a creature type as it enters: the
/// counter isn't carried through that choice yet, so the return is
/// refused by name.
#[test]
fn undying_refuses_a_card_with_a_choice_as_it_enters() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Undying Shifter", 20)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Swamp", 1), ("Undying Shifter", 1)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Undying Shifter", None);
    step(&mut game, Answer::Act(Action::Pass));
    let d = step(&mut game, Answer::Act(Action::Pass));
    let Decision::ChooseCreatureType { .. } = d else {
        panic!("{d:?}")
    };
    step(&mut game, Answer::CreatureType("Goblin".into()));
    let shifter = creature(&game, "Undying Shifter").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(shifter)]),
    );
    let e = loop {
        match game.step(Answer::Act(Action::Pass)) {
            Ok(_) => assert!(!game.stack().is_empty(), "never refused"),
            Err(e) => break e,
        }
    };
    assert!(
        e.to_string()
            .contains("can't carry what it returns with through"),
        "{e}"
    );
}

/// CR 702.93a, 108.3: undying returns the card under its owner's control.
/// My Messenger, dead for good with its counter, is reanimated by them
/// and Bolted: the trigger is theirs, and the Messenger comes back to me.
#[test]
fn undying_returns_the_card_under_its_owner_s_control() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Geralf's Messenger", 20)],
        &[
            ("Mountain", 40),
            ("Grave Churn", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Swamp", 3), ("Geralf's Messenger", 1)],
        &[("Mountain", 3), ("Grave Churn", 1), ("Lightning Bolt", 3)],
    );
    play(&mut game, "Swamp");
    for _ in 0..2 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
        my_next_main(&mut game);
        play(&mut game, "Swamp");
    }
    cast(&mut game, "Geralf's Messenger", None);
    resolve_targeting_them(&mut game);
    let card = game.permanents()[&creature(&game, "Geralf's Messenger").unwrap()].card;
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    let bolt = |game: &mut Game| {
        let m = creature(game, "Geralf's Messenger").expect("on the battlefield");
        cast_as(game, THEM, "Lightning Bolt", Some(vec![Target::Object(m)]));
        step(game, Answer::Act(Action::Pass));
        step(game, Answer::Act(Action::Pass));
        resolve_targeting_them(game);
    };
    bolt(&mut game);
    bolt(&mut game);
    assert!(creature(&game, "Geralf's Messenger").is_none());
    cast_as(
        &mut game,
        THEM,
        "Grave Churn",
        Some(vec![Target::Card(card)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    resolve_targeting_them(&mut game);
    let theirs = creature(&game, "Geralf's Messenger").expect("reanimated");
    assert_eq!(game.characteristics()[&theirs].controller, THEM);
    assert_eq!(game.player(ME).life(), 18, "their enters trigger, at me");
    bolt(&mut game);
    let back = creature(&game, "Geralf's Messenger").expect("returned by undying");
    assert_eq!(game.characteristics()[&back].controller, ME);
    assert_eq!(game.counters_on(back, &Counter::PlusOne), 1);
}

/// CR 704.5q: Kitchen Finks back by persist with a -1/-1 counter, given a
/// +1/+1 counter, has neither; Bolted again, persist returns it again.
#[test]
fn plus_and_minus_counters_annihilate_so_persist_returns_again() {
    let mut game = deal_both(
        &[("Forest", 40), ("Kitchen Finks", 10), ("Battlegrowth", 10)],
        &[("Mountain", 40), ("Lightning Bolt", 20)],
        &[("Forest", 4), ("Kitchen Finks", 1), ("Battlegrowth", 1)],
        &[("Mountain", 2), ("Lightning Bolt", 2)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Kitchen Finks", None);
    resolve_targeting_them(&mut game);
    let first = creature(&game, "Kitchen Finks").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(first)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    resolve_targeting_them(&mut game);
    let back = creature(&game, "Kitchen Finks").expect("returned by persist");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Battlegrowth", Some(vec![Target::Object(back)]));
    resolve(&mut game);
    assert_eq!(game.counters_on(back, &Counter::MinusOne), 0);
    assert_eq!(game.counters_on(back, &Counter::PlusOne), 0);
    assert_eq!(game.characteristics()[&back].pt, Some(pt(3, 2)));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(back)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    resolve_targeting_them(&mut game);
    let again = creature(&game, "Kitchen Finks").expect("returned by persist again");
    assert_eq!(game.counters_on(again, &Counter::MinusOne), 1);
}

/// CR 702.93a: undying on a noncreature permanent triggers as it is put
/// into a graveyard (CR 700.4), and the engine doesn't return a
/// noncreature with it yet: refused by name rather than run untested.
#[test]
fn undying_on_a_noncreature_is_refused() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Undying Idol", 20)],
        &[("Mountain", 40), ("Shatter", 20)],
        &[("Swamp", 1), ("Undying Idol", 1)],
        &[("Mountain", 2), ("Shatter", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Undying Idol", None);
    resolve(&mut game);
    let idol = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Undying Idol"))
        .map(|(id, _)| *id)
        .expect("on the battlefield");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Shatter", Some(vec![Target::Object(idol)]));
    step(&mut game, Answer::Act(Action::Pass));
    let e = game.step(Answer::Act(Action::Pass)).unwrap_err();
    assert!(e.to_string().contains("undying or persist"), "{e}");
}

/// My first offered action matching `f`.
fn offered_where(game: &Game, f: impl Fn(&Action) -> bool) -> Option<Action> {
    let Decision::Priority { actions, .. } = game.decision() else {
        return None;
    };
    actions.into_iter().find(|a| f(a))
}

/// CR 118.8, 601.2f, 601.2h: Reckless Abandon's additional cost. With no
/// creature it isn't offered; with Raging Goblin, casting it sacrifices
/// the Goblin and it deals 4 damage to them.
#[test]
fn reckless_abandon_sacrifices_a_creature_as_it_is_cast() {
    let mut game = deal(
        &[
            ("Mountain", 40),
            ("Raging Goblin", 10),
            ("Reckless Abandon", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 2),
            ("Raging Goblin", 1),
            ("Reckless Abandon", 1),
        ],
    );
    play(&mut game, "Mountain");
    let reckless = in_hand(&game, ME, "Reckless Abandon").unwrap();
    assert!(!offered_cast(&game, reckless), "no creature to sacrifice");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    assert!(offered_cast(&game, reckless));
    let mut d = step(&mut game, Answer::Act(Action::Cast(reckless)));
    if let Decision::Targets { .. } = d {
        d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    }
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    let Decision::Sacrifice { legal, count, .. } = d else {
        panic!("its additional cost: {d:?}")
    };
    assert_eq!((count, legal.clone()), (1, vec![goblin]));
    step(&mut game, Answer::Sacrifice(legal));
    assert!(creature(&game, "Raging Goblin").is_none());
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 16);
}

/// CR 118.9d: an alternative cost has the additional cost added to it.
/// Bloodfire Volley for 3 life isn't offered with no creature to
/// sacrifice; with one it costs the life and the creature.
#[test]
fn an_alternative_cost_has_the_additional_cost_added() {
    let mut game = deal(
        &[
            ("Mountain", 40),
            ("Raging Goblin", 10),
            ("Bloodfire Volley", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 1),
            ("Raging Goblin", 1),
            ("Bloodfire Volley", 1),
        ],
    );
    let volley = in_hand(&game, ME, "Bloodfire Volley").unwrap();
    let alt = |a: &Action| matches!(a, Action::CastAlternative(c, _) if *c == volley);
    assert!(
        offered_where(&game, alt).is_none(),
        "no creature to sacrifice"
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    let a = offered_where(&game, alt).expect("the life cost, with the sacrifice");
    let mut d = step(&mut game, Answer::Act(a));
    if let Decision::Targets { .. } = d {
        d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    }
    if let Decision::Pay { .. } = d {
        d = step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::Sacrifice { legal, .. } = d else {
        panic!("its additional cost: {d:?}")
    };
    assert_eq!(legal, vec![goblin]);
    step(&mut game, Answer::Sacrifice(legal));
    assert_eq!(game.player(ME).life(), 17);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 17);
}

/// An alternative cost that sacrifices beside an additional cost that
/// sacrifices too is one total cost the game can't hold: that
/// alternative isn't offered, the mana cost still is.
#[test]
fn an_alternative_cost_clashing_with_the_additional_cost_is_dormant() {
    let mut game = deal(
        &[
            ("Mountain", 40),
            ("Raging Goblin", 10),
            ("Mountain Volley", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 3),
            ("Raging Goblin", 1),
            ("Mountain Volley", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let volley = in_hand(&game, ME, "Mountain Volley").unwrap();
    assert!(offered_cast(&game, volley));
    assert!(offered_where(
        &game,
        |a| matches!(a, Action::CastAlternative(c, _) if *c == volley)
    )
    .is_none());
}

/// CR 702.37c: cast face down, a card has no text, so no additional cost:
/// Hulking Shifter for {3} sacrifices nothing though a creature could be.
#[test]
fn a_face_down_spell_pays_no_additional_cost() {
    let mut game = deal(
        &[
            ("Mountain", 40),
            ("Raging Goblin", 10),
            ("Hulking Shifter", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 4),
            ("Raging Goblin", 1),
            ("Hulking Shifter", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Mountain");
    }
    cast_face_down(&mut game, "Hulking Shifter");
    assert!(
        matches!(game.decision(), Decision::Priority { .. }),
        "{:?}",
        game.decision()
    );
    resolve(&mut game);
    assert!(creature(&game, "Raging Goblin").is_some());
}

/// Suspend's and plot's casts pay nothing but their mana here, so an
/// additional cost on a card with either is refused by name.
#[test]
fn an_additional_cost_on_a_card_cast_for_free_is_refused() {
    let rift = CardText {
        oracle: Oracle::OneFace(
            "As an additional cost to cast this spell, sacrifice a creature.\nSuspend 1—{R}\nThis spell deals 3 damage to any target."
                .into(),
        ),
        ..card("Rift Bolt")
    };
    let (refused, _) = Game::reads(&rift);
    assert_eq!(
        refused.expect("refused").node,
        "an additional cost of a card cast for free"
    );
    let (fine, _) = Game::reads(&card("Reckless Abandon"));
    assert!(fine.is_none(), "{fine:?}");
}

/// CR 601.2f: an alternative cost's life and the additional cost's add:
/// Bloodprice Bolt for 3 life costs 5 in all.
#[test]
fn life_paid_by_an_alternative_and_an_additional_cost_adds_up() {
    let mut game = deal(
        &[("Mountain", 40), ("Bloodprice Bolt", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Bloodprice Bolt", 1)],
    );
    let bolt = in_hand(&game, ME, "Bloodprice Bolt").unwrap();
    let a = offered_where(
        &game,
        |a| matches!(a, Action::CastAlternative(c, _) if *c == bolt),
    )
    .expect("the life cost");
    let mut d = step(&mut game, Answer::Act(a));
    if let Decision::Targets { .. } = d {
        d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    }
    if let Decision::Pay { .. } = d {
        step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    assert_eq!(game.player(ME).life(), 15);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 17);
}

/// CR 702.35a, 601.2h: a madness card whose additional cost can't be paid
/// isn't cast, though its owner would: it goes to the graveyard.
#[test]
fn a_madness_card_whose_additional_cost_can_t_be_paid_goes_to_the_graveyard() {
    let mut game = deal(
        &[
            ("Island", 30),
            ("Careful Study", 10),
            ("Rootwalla Glutton", 20),
        ],
        &[("Island", 60)],
        &[
            ("Island", 2),
            ("Careful Study", 1),
            ("Rootwalla Glutton", 1),
        ],
    );
    play(&mut game, "Island");
    cast(&mut game, "Careful Study", None);
    let Decision::Discard { .. } = resolve(&mut game) else {
        panic!("the discard")
    };
    let glutton = in_hand(&game, ME, "Rootwalla Glutton").unwrap();
    let island = in_hand(&game, ME, "Island").unwrap();
    step(&mut game, Answer::Discard(vec![glutton, island]));
    assert!(game.exile().contains(&glutton));
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::May { .. }), "{d:?}");
    let d = step(&mut game, Answer::May(true));
    assert!(!matches!(d, Decision::Sacrifice { .. }), "{d:?}");
    assert!(game.player(ME).graveyard().contains(&glutton));
    assert!(game.stack().is_empty());
}

/// A plot card, a second additional cost and one of mana are refused by
/// name, never cast paying less than they cost.
#[test]
fn additional_costs_the_game_can_t_pay_are_refused() {
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        ..card("Lightning Bolt")
    };
    let node = |text: &str| Game::reads(&with(text)).0.expect("refused").node;
    assert_eq!(
        node("As an additional cost to cast this spell, sacrifice a creature.\nPlot {R}\nThis spell deals 3 damage to any target."),
        "an additional cost of a card cast for free"
    );
    assert_eq!(
        node("As an additional cost to cast this spell, sacrifice a creature.\nAs an additional cost to cast this spell, pay 2 life.\nThis spell deals 3 damage to any target."),
        "a second additional cost"
    );
    assert_eq!(
        node("As an additional cost to cast this spell, pay {1}.\nThis spell deals 3 damage to any target."),
        "an additional cost of mana"
    );
}

const OBLITERATOR: &str = "Phyrexian Obliterator";

/// My Obliterator on the battlefield on my turn four, their four lands of
/// `land` played and `them` cast on their first `cast_on` turns.
fn obliterator_against(land: &str, them: &str, they_want: usize, cast_on: usize) -> Game {
    let mut game = deal_both(
        &[("Swamp", 40), (OBLITERATOR, 20)],
        &[(land, 40), (them, 20)],
        &[("Swamp", 4), (OBLITERATOR, 1)],
        &[(land, 4), (them, they_want)],
    );
    for turn in 0..4 {
        if turn > 0 {
            my_next_main(&mut game);
        }
        play(&mut game, "Swamp");
        if turn == 3 {
            cast(&mut game, OBLITERATOR, None);
            resolve(&mut game);
        }
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, land);
        if turn < cast_on {
            cast_as(&mut game, THEM, them, None);
            resolve(&mut game);
        }
    }
    game
}

/// CR 120.2b, 603.2, 701.21a: their Lightning Bolt deals 3 damage to my
/// Phyrexian Obliterator, and that source's controller, they, sacrifice
/// three permanents of their choice, not I.
#[test]
fn obliterator_makes_the_controller_of_the_source_sacrifice_that_many() {
    let mut game = obliterator_against("Mountain", "Lightning Bolt", 1, 0);
    let obliterator = creature(&game, OBLITERATOR).unwrap();
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(obliterator)]),
    );
    resolve(&mut game);
    assert_eq!(game.permanents()[&obliterator].damage, 3);
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger {
            amount: Some(3),
            ..
        })
    ));
    resolve(&mut game);
    let Decision::Sacrifice {
        player,
        count,
        legal,
        ..
    } = game.decision()
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, count, legal.len()), (THEM, 3, 4));
    let before = named(&game, game.player(THEM).graveyard(), "Mountain");
    step(&mut game, Answer::Sacrifice(legal[..3].to_vec()));
    assert_eq!(
        named(&game, game.player(THEM).graveyard(), "Mountain"),
        before + 3
    );
    assert!(game.permanents().contains_key(&obliterator));
}

/// CR 510.2, 603.2c: two Savannah Lions blocking my Obliterator each deal
/// it 2 at once, two occurrences of "a source deals damage to this
/// creature", so it triggers twice, 2 each; the Lions it deals damage to
/// trigger nothing.
#[test]
fn obliterator_triggers_once_for_each_source_that_damages_it() {
    let mut game = obliterator_against("Plains", "Savannah Lions", 2, 2);
    let obliterator = creature(&game, OBLITERATOR).unwrap();
    let lions: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Savannah Lions")
        })
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(lions.len(), 2);
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(obliterator, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(
        &mut game,
        Answer::Block(lions.iter().map(|l| (*l, obliterator)).collect()),
    );
    loop {
        match game.decision() {
            // 1 to each Lion and 3 tramples over.
            Decision::Assign { .. } => {
                step(&mut game, Answer::Assign(vec![1, 1, 3]));
                break;
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    }
    // Mine, in either order.
    if let Decision::Order { triggers, .. } = game.decision() {
        step(&mut game, Answer::Order((0..triggers.len()).collect()));
    }
    let triggers: Vec<_> = game
        .stack()
        .iter()
        .filter_map(|o| match o {
            StackObject::Trigger { amount, .. } => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(triggers, vec![Some(2), Some(2)]);
    assert_eq!(game.permanents()[&obliterator].damage, 4);
    assert_eq!(game.player(THEM).life(), 17);
}

/// "A source an opponent controls deals damage to this creature" narrows
/// the source, which lowering doesn't read: refused by name, not run as
/// any source.
#[test]
fn a_narrowed_source_damaging_this_creature_is_refused() {
    let game = deal(
        &[("Swamp", 40), ("Spiteful Obliterator", 20)],
        &[("Forest", 60)],
        &[("Spiteful Obliterator", 1)],
    );
    let c = in_hand(&game, ME, "Spiteful Obliterator").unwrap();
    let refusal = game.refusal(c).expect("refused");
    assert!(refusal.node.contains("DealsDamageTo"), "{}", refusal.node);
}

/// CR 608.2h, 603.3b: my Obliterator attacks and their Stone Saurian
/// blocks, each dealing the other damage. Their Saurian's trigger goes on
/// the stack above mine and gives me the Saurian first, so as mine
/// resolves "that source's controller" is me, and I sacrifice the 1, not
/// they.
#[test]
fn obliterator_reads_that_sources_controller_as_it_resolves() {
    let mut game = obliterator_against("Plains", "Stone Saurian", 1, 1);
    let obliterator = creature(&game, OBLITERATOR).unwrap();
    let saurian = creature(&game, "Stone Saurian").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(obliterator, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(saurian, obliterator)]));
    while game.stack().len() < 2 {
        match game.decision() {
            Decision::Assign { .. } => step(&mut game, Answer::Assign(vec![5, 0])),
            _ => step(&mut game, Answer::Act(Action::Pass)),
        };
    }
    resolve(&mut game);
    assert_eq!(game.characteristics()[&saurian].controller, ME);
    resolve(&mut game);
    let Decision::Sacrifice { player, count, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, count), (ME, 1));
}

/// CR 608.2h: their Pinging Saurian pings my Obliterator, and with the
/// trigger on the stack my Saurian Spark makes me the Saurian's
/// controller. As the trigger resolves, "that source's controller" is
/// the Saurian's controller now: me.
#[test]
fn obliterator_reads_the_controller_of_a_pinger_as_it_resolves() {
    let mut game = deal_both(
        &[("Swamp", 36), (OBLITERATOR, 12), ("Saurian Spark", 12)],
        &[("Plains", 40), ("Pinging Saurian", 20)],
        &[("Swamp", 4), (OBLITERATOR, 1), ("Saurian Spark", 1)],
        &[("Plains", 4), ("Pinging Saurian", 1)],
    );
    for turn in 0..4 {
        if turn > 0 {
            my_next_main(&mut game);
        }
        play(&mut game, "Swamp");
        if turn == 3 {
            cast(&mut game, OBLITERATOR, None);
            resolve(&mut game);
        }
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Plains");
        if turn == 0 {
            cast_as(&mut game, THEM, "Pinging Saurian", None);
            resolve(&mut game);
        }
    }
    let obliterator = creature(&game, OBLITERATOR).unwrap();
    let saurian = creature(&game, "Pinging Saurian").unwrap();
    let Decision::Targets { .. } = activate(&mut game, saurian) else {
        panic!("{:?}", game.decision())
    };
    step(
        &mut game,
        Answer::Targets(vec![Target::Object(obliterator)]),
    );
    resolve(&mut game);
    assert_eq!(game.permanents()[&obliterator].damage, 1);
    assert_eq!(game.stack().len(), 1, "Obliterator's trigger");
    step(&mut game, Answer::Act(Action::Pass));
    cast(
        &mut game,
        "Saurian Spark",
        Some(vec![Target::Object(saurian)]),
    );
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(game.characteristics()[&saurian].controller, ME);
    resolve(&mut game);
    let Decision::Sacrifice { player, count, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, count), (ME, 1));
}

/// CR 106.1a, 107.3, 605.3b: with two Sanctum Weavers on my
/// battlefield, an enchantment each, and four Forests, which aren't, a
/// Weaver taps for X = 2 mana of any one color: one way for each color,
/// all of it that color.
#[test]
fn sanctum_weaver_adds_one_color_for_each_enchantment() {
    let mut game = deal(
        &[("Forest", 40), ("Sanctum Weaver", 20)],
        &[("Plains", 60)],
        &[("Forest", 4), ("Sanctum Weaver", 2)],
    );
    play(&mut game, "Forest");
    for turn in 1..4 {
        my_next_main(&mut game);
        play(&mut game, "Forest");
        if turn < 3 {
            cast(&mut game, "Sanctum Weaver", None);
            resolve(&mut game);
        }
    }
    let weavers: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Sanctum Weaver")
        })
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(weavers.len(), 2);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let mut adds: Vec<ManaPool> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if m.source == weavers[0] => Some(m.adds),
            _ => None,
        })
        .collect();
    adds.sort_by_key(|p| format!("{p}"));
    let mut want: Vec<ManaPool> = [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ]
    .into_iter()
    .map(|c| ManaPool::of([Mana::of_color(c), Mana::of_color(c)]))
    .collect();
    want.sort_by_key(|p| format!("{p}"));
    assert_eq!(adds, want);
}

/// Mana "where X is" a count in another shape than Sanctum Weaver's, in
/// any combination of colors, is no mana ability the engine adds: the card
/// still runs, that ability never offered.
#[test]
fn another_where_x_mana_ability_is_left_dormant() {
    let mut game = deal(
        &[("Forest", 40), ("Combining Weaver", 20)],
        &[("Plains", 60)],
        &[("Forest", 2), ("Combining Weaver", 1)],
    );
    let c = in_hand(&game, ME, "Combining Weaver").unwrap();
    assert!(game.refusal(c).is_none(), "{:?}", game.refusal(c));
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Combining Weaver", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let weaver = creature(&game, "Combining Weaver").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::Mana(m) if m.source == weaver)));
}

const ISAMARU: &str = "Isamaru, Hound of Konda";

/// A one-drop `attacker` and Senu, Keen-Eyed Protector on my battlefield,
/// Senu having been mine since my last turn: Senu exiled by its own "{T},
/// Exile Senu: You gain 2 life and scry 2" if `exiled`, then my precombat
/// main.
fn senu_and(
    attacker: &str,
    exiled: bool,
    them: &[(&str, usize)],
    they_want: &[(&str, usize)],
) -> Game {
    let mut game = deal_both(
        &[
            ("Plains", 40),
            ("Senu, Keen-Eyed Protector", 10),
            (attacker, 10),
        ],
        them,
        &[
            ("Plains", 2),
            ("Senu, Keen-Eyed Protector", 1),
            (attacker, 1),
        ],
        they_want,
    );
    play(&mut game, "Plains");
    cast(&mut game, attacker, None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Senu, Keen-Eyed Protector", None);
    resolve(&mut game);
    my_next_main(&mut game);
    if exiled {
        let senu = creature(&game, "Senu, Keen-Eyed Protector").unwrap();
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("priority")
        };
        let activate = actions
            .iter()
            .find_map(|a| match a {
                Action::Activate(x) if x.source == senu => Some(*x),
                _ => None,
            })
            .expect("Senu's ability is offered");
        step(&mut game, Answer::Act(Action::Activate(activate)));
        let Decision::Scry { cards, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        step(
            &mut game,
            Answer::Scry {
                top: cards,
                bottom: vec![],
            },
        );
        assert!(creature(&game, "Senu, Keen-Eyed Protector").is_none());
        assert_eq!(game.player(ME).life(), 22);
    }
    game
}

/// CR 509.3g, 113.6b, 603.4, 508.4, 508.4d: Senu, Keen-Eyed Protector's
/// "When a legendary creature you control attacks and isn't blocked, if
/// this card is exiled, put it onto the battlefield attacking" triggers
/// from exile once no blocker is declared for Isamaru, and Senu enters
/// attacking the defending player, unblocked, dealing its 2 with
/// Isamaru's 2.
#[test]
fn senu_enters_attacking_from_exile_when_a_legendary_creature_is_unblocked() {
    let mut game = senu_and(ISAMARU, true, &[("Forest", 60)], &[]);
    let senu_card = *game
        .exile()
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Senu, Keen-Eyed Protector")
        .expect("Senu in exile");
    let isamaru = creature(&game, "Isamaru, Hound of Konda").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(isamaru, THEM)]));
    while game.step_now() < Step::DeclareBlockers {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert_eq!(
        game.pending().len() + game.stack().len(),
        1,
        "it triggers once"
    );
    resolve(&mut game);
    assert!(!game.exile().contains(&senu_card));
    let senu = creature(&game, "Senu, Keen-Eyed Protector").expect("Senu entered");
    assert!(
        game.attacks().contains(&(senu, THEM)),
        "{:?}",
        game.attacks()
    );
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 16);
}

/// CR 113.6b: on the battlefield Senu's ability does nothing, so Isamaru
/// unblocked triggers nothing.
#[test]
fn senu_on_the_battlefield_doesnt_trigger() {
    let mut game = senu_and(ISAMARU, false, &[("Forest", 60)], &[]);
    let isamaru = creature(&game, "Isamaru, Hound of Konda").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(isamaru, THEM)]));
    while game.step_now() < Step::DeclareBlockers {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert_eq!(game.pending().len() + game.stack().len(), 0);
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
}

/// CR 509.1h, 509.3g: a blocker declared for Isamaru, it isn't unblocked,
/// and Senu stays in exile.
#[test]
fn senu_stays_exiled_when_the_legendary_creature_is_blocked() {
    let mut game = senu_and(
        ISAMARU,
        true,
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    let isamaru = creature(&game, "Isamaru, Hound of Konda").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(isamaru, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(bears, isamaru)]));
    assert_eq!(game.pending().len() + game.stack().len(), 0);
    through_combat(&mut game);
    assert!(creature(&game, "Senu, Keen-Eyed Protector").is_none());
    assert!(game
        .exile()
        .iter()
        .any(|c| game.card(*c).unwrap().name == "Senu, Keen-Eyed Protector"));
}

/// CR 509.3g: Savannah Lions isn't legendary, so its attacking unblocked
/// leaves Senu in exile.
#[test]
fn senu_ignores_a_nonlegendary_creature_unblocked() {
    let mut game = senu_and("Savannah Lions", true, &[("Forest", 60)], &[]);
    let lions = creature(&game, "Savannah Lions").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(lions, THEM)]));
    while game.step_now() < Step::DeclareBlockers {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert_eq!(game.pending().len() + game.stack().len(), 0);
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    assert!(creature(&game, "Senu, Keen-Eyed Protector").is_none());
}

/// CR 113.6b: an ability that functions in exile is read of a card
/// that is no permanent, so one doing other than entering attacking, or
/// triggering on another event, is refused by name.
#[test]
fn an_exile_trigger_doing_or_waiting_for_anything_else_is_refused() {
    for (name, node) in [
        (
            "Senu, Drawing Protector",
            "doing other than entering attacking",
        ),
        ("Senu, Watchful Protector", "a trigger in exile on"),
    ] {
        let game = deal(
            &[("Plains", 40), (name, 20)],
            &[("Forest", 60)],
            &[(name, 1)],
        );
        let c = in_hand(&game, ME, name).unwrap();
        let refusal = game.refusal(c).expect("refused");
        assert!(refusal.node.contains(node), "{name}: {}", refusal.node);
    }
}

/// CR 603.4, 400.7: Isamaru and Thalia unblocked trigger Senu twice; the
/// first puts it onto the battlefield, Swords to Plowshares exiles it
/// again, a new object, and the second trigger finds the card it
/// triggered from gone, so Senu stays in exile.
#[test]
fn senu_exiled_again_isnt_the_card_its_second_trigger_returns() {
    const THALIA: &str = "Thalia, Guardian of Thraben";
    const SWORDS: &str = "Swords to Plowshares";
    const SENU: &str = "Senu, Keen-Eyed Protector";
    let mut game = deal(
        &[
            ("Plains", 30),
            (SENU, 10),
            (ISAMARU, 10),
            (THALIA, 5),
            (SWORDS, 5),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 3),
            (SENU, 1),
            (ISAMARU, 1),
            (THALIA, 1),
            (SWORDS, 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, ISAMARU, None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, SENU, None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, THALIA, None);
    resolve(&mut game);
    let senu = creature(&game, SENU).unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    let activate = actions
        .iter()
        .find_map(|a| match a {
            Action::Activate(x) if x.source == senu => Some(*x),
            _ => None,
        })
        .expect("Senu's ability is offered");
    step(&mut game, Answer::Act(Action::Activate(activate)));
    let Decision::Scry { cards, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(
        &mut game,
        Answer::Scry {
            top: cards,
            bottom: vec![],
        },
    );
    my_next_main(&mut game);
    let isamaru = creature(&game, ISAMARU).unwrap();
    let thalia = creature(&game, THALIA).unwrap();
    to_attackers(&mut game);
    step(
        &mut game,
        Answer::Attack(vec![(isamaru, THEM), (thalia, THEM)]),
    );
    while game.stack().len() < 2 {
        match game.decision() {
            Decision::Order { triggers, .. } => {
                step(&mut game, Answer::Order((0..triggers.len()).collect()))
            }
            _ => step(&mut game, Answer::Act(Action::Pass)),
        };
    }
    assert_eq!(game.step_now(), Step::DeclareBlockers);
    resolve(&mut game);
    let senu = creature(&game, SENU).expect("the first trigger returned Senu");
    assert_eq!(game.stack().len(), 1);
    cast(&mut game, SWORDS, Some(vec![Target::Object(senu)]));
    resolve(&mut game);
    assert!(creature(&game, SENU).is_none());
    assert_eq!(game.stack().len(), 1);
    resolve(&mut game);
    assert!(
        creature(&game, SENU).is_none(),
        "the second trigger did nothing"
    );
    assert!(game
        .exile()
        .iter()
        .any(|c| game.card(*c).unwrap().name == SENU));
}

/// The creatures I may declare as attackers this turn, none once the
/// declaration is passed over, as the engine does when none can.
fn may_attack(game: &mut Game) -> Vec<chancellor_of_the_spires::model::ObjectId> {
    let turn = game.turn();
    while game.turn() == turn && game.step_now() <= Step::DeclareAttackers {
        if let Decision::Attackers { can, .. } = game.decision() {
            return can;
        }
        step(game, Answer::Act(Action::Pass));
    }
    vec![]
}

const GOBLIN: &str = "Raging Goblin";

/// Mogg Conscripts and a Raging Goblin, each mine since an earlier turn,
/// so a declaration of attackers is always offered, and my precombat
/// main with a Mountain to spend on `other`.
fn conscripts_with(other: &str) -> Game {
    let mut game = deal(
        &[
            ("Mountain", 36),
            ("Mogg Conscripts", 8),
            (GOBLIN, 8),
            ("Lightning Bolt", 8),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 3),
            ("Mogg Conscripts", 1),
            (GOBLIN, if other == GOBLIN { 2 } else { 1 }),
            (other, 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Mogg Conscripts", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, GOBLIN, None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    game
}

/// CR 508.1c: Mogg Conscripts's "This creature can't attack unless
/// you've cast a creature spell this turn" keeps it home while the
/// Goblin may attack, until I cast another Raging Goblin, and the next
/// turn it is kept home again.
#[test]
fn mogg_conscripts_attacks_only_once_i_cast_a_creature_spell_this_turn() {
    let mut game = conscripts_with(GOBLIN);
    let conscripts = creature(&game, "Mogg Conscripts").unwrap();
    let goblin = creature(&game, GOBLIN).unwrap();
    let can = may_attack(&mut game.clone());
    assert!(
        can.contains(&goblin) && !can.contains(&conscripts),
        "{can:?}"
    );
    cast(&mut game, GOBLIN, None);
    resolve(&mut game);
    let can = may_attack(&mut game);
    assert!(can.contains(&conscripts), "{can:?}");
    step(&mut game, Answer::Attack(vec![(conscripts, THEM)]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    my_next_main(&mut game);
    let can = may_attack(&mut game);
    assert!(
        can.contains(&goblin) && !can.contains(&conscripts),
        "a new turn: {can:?}"
    );
}

/// CR 508.1c: a Lightning Bolt cast is no creature spell.
#[test]
fn mogg_conscripts_stays_home_after_a_noncreature_spell() {
    let mut game = conscripts_with("Lightning Bolt");
    let conscripts = creature(&game, "Mogg Conscripts").unwrap();
    let goblin = creature(&game, GOBLIN).unwrap();
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    let can = may_attack(&mut game);
    assert!(
        can.contains(&goblin) && !can.contains(&conscripts),
        "{can:?}"
    );
}

/// CR 111.10a, 111.4: Strike It Rich's "Create a Treasure token" makes a
/// colorless Treasure artifact named Treasure Token, whose "{T}, Sacrifice
/// this token: Add one mana of any color." adds each colour.
#[test]
fn strike_it_rich_creates_a_treasure_that_adds_any_color() {
    let mut game = deal(
        &[("Mountain", 40), ("Strike It Rich", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Strike It Rich", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Strike It Rich", None);
    resolve(&mut game);
    let (treasure, text) = game
        .permanents()
        .iter()
        .find_map(|(id, p)| {
            game.card(p.card)
                .filter(|t| t.name == "Treasure Token")
                .map(|t| (*id, t.clone()))
        })
        .expect("a Treasure Token");
    assert_eq!(text.type_line, "Artifact — Treasure");
    assert!(text.colors.is_empty());
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    let adds: Vec<String> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if m.source == treasure => Some(m.adds.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(adds, vec!["{W}", "{U}", "{B}", "{R}", "{G}"]);
}

/// CR 111.10: a predefined token the engine has no definition for, and
/// one its effect adds to, are refused by name, never made bare.
#[test]
fn a_predefined_token_unread_or_added_to_is_refused() {
    let game = deal(
        &[
            ("Mountain", 40),
            ("Vibranium Test", 10),
            ("Flying Treasure Test", 10),
        ],
        &[("Forest", 60)],
        &[("Vibranium Test", 1), ("Flying Treasure Test", 1)],
    );
    let c = in_hand(&game, ME, "Vibranium Test").unwrap();
    let r = game.refusal(c).expect("refused");
    assert!(r.node.contains("the predefined token vibranium"), "{r:?}");
    let c = in_hand(&game, ME, "Flying Treasure Test").unwrap();
    let r = game.refusal(c).expect("refused");
    assert!(
        r.node
            .contains("a predefined treasure token with more said of it"),
        "{r:?}"
    );
}

/// CR 111.10f: a Clue token's "{2}, Sacrifice this token: Draw a card."
/// is activated for two mana, the Clue sacrificed as its cost, and draws.
#[test]
fn a_clue_token_is_sacrificed_to_draw_a_card() {
    let mut game = deal(
        &[("Mountain", 40), ("Clue Test", 20)],
        &[("Forest", 60)],
        &[("Mountain", 3), ("Clue Test", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Clue Test", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let clue = *game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Clue Token"))
        .expect("a Clue Token")
        .0;
    let hand = game.player(ME).hand().len();
    let mut d = activate(&mut game, clue);
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap_or_else(|| panic!("a way to pay: {actions:?}"));
        d = step(&mut game, Answer::Pay(pay));
    }
    assert!(!game.permanents().contains_key(&clue), "sacrificed");
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand + 1);
}

/// CR 701.16a: "Investigate" means "Create a Clue token." Deduce's "Draw
/// a card. Investigate." draws, then makes one Clue Token, a colorless
/// Clue artifact (CR 111.10f).
#[test]
fn deduce_draws_a_card_and_investigates() {
    let mut game = deal(
        &[("Island", 40), ("Deduce", 20)],
        &[("Forest", 60)],
        &[("Island", 2), ("Deduce", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let hand = game.player(ME).hand().len();
    cast(&mut game, "Deduce", None);
    resolve(&mut game);
    assert_eq!(
        game.player(ME).hand().len(),
        hand,
        "Deduce left, a card drawn"
    );
    let clues: Vec<_> = game
        .permanents()
        .values()
        .filter_map(|p| game.card(p.card))
        .filter(|t| t.name == "Clue Token")
        .collect();
    assert_eq!(clues.len(), 1);
    assert_eq!(clues[0].type_line, "Artifact — Clue");
    assert!(clues[0].colors.is_empty());
}

/// "Investigate." alone makes a Clue for the spell's controller, its owner
/// (CR 111.2). "Target player investigates.", "Target opponent may
/// investigate." and another keyword action aren't read yet: refused by
/// name, never a Clue made for the caster.
#[test]
fn investigate_by_another_player_is_refused() {
    let mut game = deal(
        &[
            ("Mountain", 40),
            ("Investigate Test", 10),
            ("Investigate Player Test", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 1),
            ("Investigate Test", 1),
            ("Investigate Player Test", 1),
        ],
    );
    let c = in_hand(&game, ME, "Investigate Player Test").unwrap();
    let r = game.refusal(c).expect("refused");
    assert!(
        r.node.contains("a keyword action by Player::Target"),
        "{r:?}"
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Investigate Test", None);
    resolve(&mut game);
    let mine = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Clue Token"))
        .map(|p| game.owner(p.card))
        .collect::<Vec<_>>();
    assert_eq!(mine, vec![ME]);
}

/// CR 111.10h, 106.6: a Powerstone's "This mana can't be spent to cast a
/// nonartifact spell" isn't read yet, so what creates one is refused, never
/// given mana that pays for anything.
#[test]
fn a_powerstone_token_s_spending_limit_refuses_its_creator() {
    let (refused, _) = Game::reads(&card("Powerstone Test"));
    let r = refused.expect("refused");
    assert!(r.node.starts_with("a token: "), "{r:?}");
}

/// CR 120.2b, 608.2h: Goblin Tinkerer's "Destroy target artifact. That
/// artifact deals damage equal to its mana value to this creature."
/// The Sol Ring, destroyed first, deals the 1 damage as it last existed.
#[test]
fn goblin_tinkerer_is_dealt_damage_by_the_artifact_it_destroys() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Goblin Tinkerer", 20)],
        &[("Island", 40), ("Sol Ring", 20)],
        &[("Mountain", 3), ("Goblin Tinkerer", 1)],
        &[("Island", 1), ("Sol Ring", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Sol Ring", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Tinkerer", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let tinkerer = creature(&game, "Goblin Tinkerer").unwrap();
    let ring = creature(&game, "Sol Ring").unwrap();
    let card = game.permanents()[&tinkerer].card;
    assert_eq!(game.refusal(card), None);
    assert!(game.dormant(card).is_empty(), "{:?}", game.dormant(card));
    let Decision::Targets { slots, .. } = activate(&mut game, tinkerer) else {
        panic!("a target: {:?}", game.decision())
    };
    assert!(slots[0].contains(&Target::Object(ring)));
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(ring)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap_or_else(|| panic!("a way to pay: {actions:?}"));
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&ring), "destroyed");
    assert_eq!(game.permanents()[&tinkerer].damage, 1);
}

/// CR 120.2b, 608.2h, 704.5g: an indestructible Darksteel Ingot survives
/// Goblin Tinkerer's "Destroy target artifact" and still deals its 3
/// damage, lethal to the 1/2.
#[test]
fn goblin_tinkerer_dies_to_the_damage_of_an_artifact_it_cant_destroy() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Goblin Tinkerer", 20)],
        &[("Island", 40), ("Darksteel Ingot", 20)],
        &[("Mountain", 3), ("Goblin Tinkerer", 1)],
        &[("Island", 3), ("Darksteel Ingot", 1)],
    );
    for _ in 0..2 {
        play(&mut game, "Mountain");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Island");
        pass_until(&mut game, ME, Step::PrecombatMain);
    }
    cast(&mut game, "Goblin Tinkerer", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Darksteel Ingot", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    let tinkerer = creature(&game, "Goblin Tinkerer").unwrap();
    let ingot = creature(&game, "Darksteel Ingot").unwrap();
    let Decision::Targets { .. } = activate(&mut game, tinkerer) else {
        panic!("a target: {:?}", game.decision())
    };
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(ingot)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap_or_else(|| panic!("a way to pay: {actions:?}"));
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert!(game.permanents().contains_key(&ingot), "indestructible");
    assert!(creature(&game, "Goblin Tinkerer").is_none(), "dealt 3");
}

/// CR 120.2b: damage another object deals to each creature isn't read
/// yet, and is refused by name rather than dealt by the spell.
#[test]
fn damage_another_object_deals_to_each_is_refused() {
    let (refused, _) = Game::reads(&card("Tinkerer Sweep Test"));
    let r = refused.expect("refused");
    assert!(
        r.node.contains("damage another object deals to each"),
        "{r:?}"
    );
}

/// CR 601.2c, 601.2i, 615.1, 615.6: Favored Hoplite's "Heroic — Whenever
/// you cast a spell that targets this creature, put a +1/+1 counter on
/// this creature and prevent all damage that would be dealt to it this
/// turn." My own Lightning Bolt at it triggers heroic, which resolves
/// first, so the Bolt's 3 damage is prevented.
#[test]
fn favored_hoplite_s_heroic_prevents_the_damage_of_the_spell_that_targeted_it() {
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Mountain", 20),
            ("Favored Hoplite", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 1),
            ("Mountain", 1),
            ("Favored Hoplite", 1),
            ("Lightning Bolt", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Favored Hoplite", None);
    resolve(&mut game);
    let hoplite = creature(&game, "Favored Hoplite").unwrap();
    let card = game.permanents()[&hoplite].card;
    assert_eq!(game.refusal(card), None);
    assert!(game.dormant(card).is_empty(), "{:?}", game.dormant(card));
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(hoplite)]),
    );
    assert_eq!(game.stack().len(), 2, "heroic above the Bolt");
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger { .. })
    ));
    resolve(&mut game);
    assert_eq!(game.counters_on(hoplite, &Counter::PlusOne), 1);
    resolve(&mut game);
    assert!(game.stack().is_empty());
    assert_eq!(game.permanents()[&hoplite].damage, 0);
}

/// Heroic reads only my spells that target this creature: my Lightning
/// Bolt at the opponent's Raging Goblin, and the opponent's at Favored
/// Hoplite, trigger nothing, and the second kills it.
#[test]
fn favored_hoplite_s_heroic_ignores_other_targets_and_other_casters() {
    let mut game = deal_both(
        &[
            ("Plains", 20),
            ("Mountain", 20),
            ("Favored Hoplite", 10),
            ("Lightning Bolt", 10),
        ],
        &[
            ("Mountain", 40),
            ("Raging Goblin", 10),
            ("Lightning Bolt", 10),
        ],
        &[
            ("Plains", 1),
            ("Mountain", 1),
            ("Favored Hoplite", 1),
            ("Lightning Bolt", 1),
        ],
        &[("Mountain", 2), ("Raging Goblin", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Favored Hoplite", None);
    resolve(&mut game);
    let hoplite = creature(&game, "Favored Hoplite").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(goblin)]),
    );
    assert_eq!(
        game.stack().len(),
        1,
        "no heroic for a spell at another creature"
    );
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&goblin));
    assert_eq!(game.counters_on(hoplite, &Counter::PlusOne), 0);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(hoplite)]),
    );
    assert_eq!(game.stack().len(), 1, "no heroic for the opponent's spell");
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&hoplite));
}

/// CR 707.9a: Artisan of Forms' "Heroic — Whenever you cast a spell that
/// targets this creature, you may have this creature become a copy of
/// target creature, except it has this ability." Copying Grizzly Bears, it
/// keeps heroic, which a second Giant Growth at it triggers again.
#[test]
fn artisan_of_forms_keeps_heroic_as_a_copy() {
    let mut game = deal_both(
        &[
            ("Island", 20),
            ("Forest", 20),
            ("Artisan of Forms", 10),
            ("Giant Growth", 10),
        ],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[
            ("Island", 2),
            ("Forest", 2),
            ("Artisan of Forms", 1),
            ("Giant Growth", 2),
        ],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Artisan of Forms", None);
    resolve(&mut game);
    let artisan = creature(&game, "Artisan of Forms").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(
        &mut game,
        "Giant Growth",
        Some(vec![Target::Object(artisan)]),
    );
    let Decision::Targets { slots, .. } = game.decision() else {
        panic!("heroic's target: {:?}", game.decision())
    };
    assert!(slots[0].contains(&Target::Object(bears)));
    step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::May { .. }), "{d:?}");
    step(&mut game, Answer::May(true));
    resolve(&mut game);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    let card = game.permanents()[&artisan].card;
    assert_eq!(
        game.characteristics()[&artisan].pt,
        Some(pt(5, 5)),
        "Grizzly Bears' 2/2, grown"
    );
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(
        &mut game,
        "Giant Growth",
        Some(vec![Target::Object(artisan)]),
    );
    assert!(
        matches!(game.decision(), Decision::Targets { .. }),
        "heroic again, as a copy: {:?} {:?}",
        game.decision(),
        game.refusal(card)
    );
}

/// CR 613.4c: Wight of the Reliquary's "This creature gets +1/+1 for each
/// creature card in your graveyard", counted as layer 7c is reached. The
/// Lightning Bolt in my graveyard isn't a creature card and the Grizzly
/// Bears it killed are in the opponent's graveyard, so neither counts;
/// my own Bears, bolted, do.
#[test]
fn wight_of_the_reliquary_counts_only_creature_cards_in_its_controller_s_graveyard() {
    let mut game = deal_both(
        &[
            ("Swamp", 10),
            ("Forest", 10),
            ("Mountain", 10),
            ("Wight of the Reliquary", 10),
            ("Grizzly Bears", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[
            ("Swamp", 1),
            ("Forest", 1),
            ("Mountain", 1),
            ("Wight of the Reliquary", 1),
            ("Grizzly Bears", 1),
            ("Lightning Bolt", 2),
        ],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Wight of the Reliquary", None);
    resolve(&mut game);
    let wight = creature(&game, "Wight of the Reliquary").unwrap();
    let card = game.permanents()[&wight].card;
    assert_eq!(game.refusal(card), None);
    assert_eq!(game.characteristics()[&wight].pt, Some(pt(2, 2)));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let theirs = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(theirs)]),
    );
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&theirs));
    assert_eq!(
        game.characteristics()[&wight].pt,
        Some(pt(2, 2)),
        "a Bolt in my graveyard and a creature card in theirs"
    );
    my_next_main(&mut game);
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let mine = game
        .permanents()
        .iter()
        .find(|(id, p)| {
            **id != wight && game.card(p.card).is_some_and(|t| t.name == "Grizzly Bears")
        })
        .map(|(id, _)| *id)
        .unwrap();
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(mine)]),
    );
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&mine));
    assert_eq!(game.characteristics()[&wight].pt, Some(pt(3, 3)));
}

/// CR 613.4c, 109.5: Blanchwood Armor's "Enchanted creature gets +1/+1 for
/// each Forest you control" counts the Forests of the Aura's controller,
/// not the opponent's, and again as a Forest enters.
#[test]
fn blanchwood_armor_counts_its_controller_s_forests() {
    let mut game = deal_both(
        &[
            ("Forest", 40),
            ("Grizzly Bears", 10),
            ("Blanchwood Armor", 10),
        ],
        &[("Forest", 60)],
        &[("Forest", 4), ("Grizzly Bears", 1), ("Blanchwood Armor", 1)],
        &[("Forest", 3)],
    );
    for _ in 0..2 {
        play(&mut game, "Forest");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Forest");
        my_next_main(&mut game);
    }
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(
        &mut game,
        "Blanchwood Armor",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    assert_eq!(
        game.characteristics()[&bears].pt,
        Some(pt(5, 5)),
        "three Forests"
    );
    my_next_main(&mut game);
    play(&mut game, "Forest");
    assert_eq!(
        game.characteristics()[&bears].pt,
        Some(pt(6, 6)),
        "four Forests"
    );
}

/// CR 604.3, 613.4a: Boneyard Wurm's "power and toughness are each equal
/// to the number of creature cards in your graveyard": one, my bolted
/// Grizzly Bears.
#[test]
fn boneyard_wurm_counts_creature_cards_in_your_graveyard() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Mountain", 20),
            ("Grizzly Bears", 10),
            ("Boneyard Wurm", 5),
            ("Lightning Bolt", 5),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 2),
            ("Mountain", 1),
            ("Grizzly Bears", 1),
            ("Boneyard Wurm", 1),
            ("Lightning Bolt", 1),
        ],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    cast(&mut game, "Boneyard Wurm", None);
    resolve(&mut game);
    let wurm = creature(&game, "Boneyard Wurm").unwrap();
    assert_eq!(game.characteristics()[&wurm].pt, Some(pt(1, 1)));
}

/// A static bonus for each permanent with a power is refused by name:
/// counted inside layer 7c, it would read power half applied.
#[test]
fn a_bonus_for_each_permanent_with_a_power_is_refused() {
    let game = deal(
        &[("Forest", 40), ("Power Count Test", 20)],
        &[("Forest", 60)],
        &[("Power Count Test", 1)],
    );
    let c = in_hand(&game, ME, "Power Count Test").unwrap();
    let r = game.refusal(c).expect("refused");
    assert!(
        r.node.contains("a bonus for each permanent with a power"),
        "{r:?}"
    );
}

/// Resolve the top of the stack, declining each "may" it asks.
fn resolve_declining(game: &mut Game) {
    let mut d = resolve(game);
    while let Decision::May { .. } = d {
        d = step(game, Answer::May(false));
    }
}

/// CR 613.4c, 303.4b, 301.5a: Kor Spiritdancer's "This creature gets
/// +2/+2 for each Aura attached to it" counts the Auras attached to
/// Spiritdancer itself: not an Aura attached to another creature, and not
/// an Equipment attached to it.
#[test]
fn kor_spiritdancer_counts_only_the_auras_attached_to_it() {
    let mut game = deal(
        &[
            ("Plains", 36),
            ("Kor Spiritdancer", 6),
            ("Holy Strength", 6),
            ("Savannah Lions", 6),
            ("Bonesplitter", 6),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 2),
            ("Kor Spiritdancer", 1),
            ("Holy Strength", 2),
            ("Savannah Lions", 1),
            ("Bonesplitter", 1),
        ],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Kor Spiritdancer", None);
    resolve(&mut game);
    let kor = creature(&game, "Kor Spiritdancer").unwrap();
    assert_eq!(pt_of(&game, kor), pt(0, 2));
    my_next_main(&mut game);
    cast(&mut game, "Holy Strength", Some(vec![Target::Object(kor)]));
    resolve_declining(&mut game);
    resolve(&mut game);
    assert_eq!(pt_of(&game, kor), pt(3, 6), "+1/+2 and +2/+2 for it");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    my_next_main(&mut game);
    cast(
        &mut game,
        "Holy Strength",
        Some(vec![Target::Object(lions)]),
    );
    resolve_declining(&mut game);
    resolve(&mut game);
    assert_eq!(pt_of(&game, lions), pt(3, 3));
    assert_eq!(pt_of(&game, kor), pt(3, 6), "the Lions' Aura isn't Kor's");
    cast(&mut game, "Bonesplitter", None);
    resolve(&mut game);
    let splitter = creature(&game, "Bonesplitter").unwrap();
    my_next_main(&mut game);
    let [equip] = equips(&game, splitter)[..] else {
        panic!("equip is offered")
    };
    let mut d = step(&mut game, Answer::Act(Action::Activate(equip)));
    if matches!(d, Decision::Targets { .. }) {
        d = step(&mut game, Answer::Targets(vec![Target::Object(kor)]));
    }
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(game.attached_to(splitter), Some(kor));
    assert_eq!(pt_of(&game, kor), pt(5, 6), "an Equipment isn't an Aura");
}

/// "For each Aura attached to it" said of the enchanted creature counts
/// what is attached to that creature, not to the Aura whose static it is:
/// refused by name.
#[test]
fn a_bonus_for_each_aura_attached_to_another_object_is_refused() {
    let game = deal(
        &[("Plains", 40), ("Attached Count Test", 20)],
        &[("Forest", 60)],
        &[("Attached Count Test", 1)],
    );
    let c = in_hand(&game, ME, "Attached Count Test").unwrap();
    let r = game.refusal(c).expect("refused");
    assert!(
        r.node
            .contains("counting what is attached to another object"),
        "{r:?}"
    );
}

/// Answer a scry by keeping every card on top.
fn scry_keep(game: &mut Game, d: Decision) {
    let Decision::Scry { cards, .. } = d else {
        panic!("a scry, not {d:?}")
    };
    step(
        game,
        Answer::Scry {
            top: cards,
            bottom: vec![],
        },
    );
}

/// CR 702.29a, 702.29d, 701.9a, 603.2c: Curator of Mysteries's
/// "Whenever you cycle or discard another card, scry 1" triggers once for
/// a card cycled, though cycling discards it, and once for each card its
/// controller discards; not for a card an opponent discards.
#[test]
fn curator_of_mysteries_scries_once_for_each_card_cycled_or_discarded() {
    let mut game = deal_both(
        &[
            ("Island", 48),
            ("Curator of Mysteries", 6),
            ("Lonely Sandbar", 6),
        ],
        &[("Swamp", 40), ("Mind Rot", 20)],
        &[
            ("Island", 5),
            ("Curator of Mysteries", 1),
            ("Lonely Sandbar", 1),
        ],
        &[("Swamp", 5), ("Mind Rot", 2)],
    );
    for _ in 0..4 {
        play(&mut game, "Island");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Swamp");
        pass_until(&mut game, ME, Step::PrecombatMain);
    }
    cast(&mut game, "Curator of Mysteries", None);
    resolve(&mut game);
    assert!(creature(&game, "Curator of Mysteries").is_some());
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Island");
    let sandbar = in_hand(&game, ME, "Lonely Sandbar").unwrap();
    step(&mut game, Answer::Act(Action::Cycle(sandbar)));
    while let Decision::Pay { actions, .. } = game.decision() {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        step(&mut game, Answer::Pay(pay));
    }
    assert_eq!(game.stack().len(), 2, "cycling and one scry, not two");
    let d = resolve(&mut game);
    scry_keep(&mut game, d);
    resolve(&mut game);
    assert!(game.stack().is_empty());

    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(&mut game, THEM, "Mind Rot", Some(vec![Target::Player(ME)]));
    let Decision::Discard { player, hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    step(&mut game, Answer::Discard(hand[..2].to_vec()));
    let Decision::Order { triggers, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(triggers.len(), 2, "a scry for each card discarded");
    step(&mut game, Answer::Order(vec![0, 1]));
    assert_eq!(game.stack().len(), 2);
    for _ in 0..2 {
        let d = resolve(&mut game);
        scry_keep(&mut game, d);
    }
    assert!(game.stack().is_empty());

    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Mind Rot",
        Some(vec![Target::Player(THEM)]),
    );
    let Decision::Discard { player, hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, THEM);
    step(&mut game, Answer::Discard(hand[..2].to_vec()));
    assert!(game.stack().is_empty(), "their discards aren't mine");
}

/// CR 702.29a, 701.9a: "Whenever a player cycles a card" (Lightning
/// Rift's trigger, on an invented card) waits for a cycle, and a discard
/// that pays no cycling cost isn't one.
#[test]
fn a_cycle_trigger_triggers_on_a_cycle_and_not_on_a_discard() {
    let mut game = deal_both(
        &[
            ("Mountain", 48),
            ("Cycle Watch Test", 6),
            ("Forgotten Cave", 6),
        ],
        &[("Swamp", 40), ("Mind Rot", 20)],
        &[
            ("Mountain", 3),
            ("Cycle Watch Test", 1),
            ("Forgotten Cave", 1),
        ],
        &[("Swamp", 3), ("Mind Rot", 1)],
    );
    for t in 0..3 {
        play(&mut game, "Mountain");
        if t == 1 {
            cast(&mut game, "Cycle Watch Test", None);
            resolve(&mut game);
        }
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Swamp");
        if t < 2 {
            pass_until(&mut game, ME, Step::PrecombatMain);
        }
    }
    cast_as(&mut game, THEM, "Mind Rot", Some(vec![Target::Player(ME)]));
    let Decision::Discard { player, hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    let cave = in_hand(&game, ME, "Forgotten Cave").unwrap();
    let two: Vec<_> = hand
        .iter()
        .copied()
        .filter(|c| *c != cave)
        .take(2)
        .collect();
    step(&mut game, Answer::Discard(two));
    assert!(
        matches!(game.decision(), Decision::Priority { .. }) && game.stack().is_empty(),
        "a discard isn't a cycle: {:?}",
        game.decision()
    );
    pass_until(&mut game, ME, Step::PrecombatMain);
    step(&mut game, Answer::Act(Action::Cycle(cave)));
    while let Decision::Pay { actions, .. } = game.decision() {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        step(&mut game, Answer::Pay(pay));
    }
    assert_eq!(game.stack().len(), 2, "cycling and its trigger");
}

/// CR 701.9a: Megrim's "Whenever an opponent discards a card, this
/// enchantment deals 2 damage to that player" triggers once for each card
/// an opponent discards, and the damage is dealt to the one who
/// discarded; not for my own discards.
#[test]
fn megrim_damages_the_opponent_for_each_card_they_discard() {
    let mut game = deal(
        &[("Swamp", 36), ("Megrim", 12), ("Mind Rot", 12)],
        &[("Forest", 60)],
        &[("Swamp", 3), ("Megrim", 1), ("Mind Rot", 2)],
    );
    for _ in 0..2 {
        play(&mut game, "Swamp");
        my_next_main(&mut game);
    }
    play(&mut game, "Swamp");
    cast(&mut game, "Megrim", None);
    resolve(&mut game);
    my_next_main(&mut game);
    // Their discards to hand size, never playing a land, triggered it too.
    let life = game.player(THEM).life();
    assert!(life < 20);
    cast(&mut game, "Mind Rot", Some(vec![Target::Player(THEM)]));
    let Decision::Discard { player, hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, THEM);
    step(&mut game, Answer::Discard(hand[..2].to_vec()));
    if let Decision::Order { triggers, .. } = game.decision() {
        step(&mut game, Answer::Order((0..triggers.len()).collect()));
    }
    assert_eq!(game.stack().len(), 2, "one for each card");
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), life - 4);
    my_next_main(&mut game);
    cast(&mut game, "Mind Rot", Some(vec![Target::Player(ME)]));
    let Decision::Discard { player, hand, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    step(&mut game, Answer::Discard(hand[..2].to_vec()));
    assert!(game.stack().is_empty(), "my discards aren't an opponent's");
    assert_eq!(game.player(ME).life(), 20);
}

/// CR 602.2b, 601.2h, 701.21a: Wight of the Reliquary's "{T}, Sacrifice
/// another creature: Search your library for a land card, put it onto the
/// battlefield tapped, then shuffle" isn't offered while it is my only
/// creature, and once it isn't, the sacrifice is of another creature,
/// never the Wight itself.
#[test]
fn wight_of_the_reliquary_sacrifices_another_creature_and_never_itself() {
    let mut game = deal(
        &[
            ("Forest", 16),
            ("Swamp", 12),
            ("Island", 12),
            ("Wight of the Reliquary", 8),
            ("Grizzly Bears", 12),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 2),
            ("Swamp", 1),
            ("Island", 1),
            ("Wight of the Reliquary", 1),
            ("Grizzly Bears", 1),
        ],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Wight of the Reliquary", None);
    resolve(&mut game);
    let wight = creature(&game, "Wight of the Reliquary").unwrap();
    my_next_main(&mut game);
    assert!(
        !offers_activation(&game, wight),
        "no other creature to sacrifice"
    );
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    assert!(offers_activation(&game, wight));
    let mut d = activate(&mut game, wight);
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    let Decision::Sacrifice { count, legal, .. } = d else {
        panic!("a sacrifice: {d:?}")
    };
    assert_eq!((count, legal), (1, vec![bears]), "another creature");
    assert!(
        game.clone().step(Answer::Sacrifice(vec![wight])).is_err(),
        "not itself"
    );
    step(&mut game, Answer::Sacrifice(vec![bears]));
    assert!(!game.permanents().contains_key(&bears));
    assert!(game.permanents().contains_key(&wight));
}

/// CR 111.1, 707.2, 603.7c, 513.2: Devastating Onslaught for X = 1 makes
/// one token copy of Goblin Piker, which gains haste until end of turn
/// (the Piker has none of its own) and is sacrificed at this turn's end
/// step, the next to begin; the Piker it copied stays.
#[test]
fn devastating_onslaught_copies_a_creature_and_sacrifices_only_the_copies() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Goblin Piker", 15),
            ("Devastating Onslaught", 15),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 3),
            ("Goblin Piker", 1),
            ("Devastating Onslaught", 1),
        ],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Piker", None);
    resolve(&mut game);
    let piker = creature(&game, "Goblin Piker").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let onslaught = in_hand(&game, ME, "Devastating Onslaught").unwrap();
    assert_eq!(game.refusal(onslaught), None);
    let owed = cast_x(&mut game, onslaught, 1, vec![Target::Object(piker)]);
    assert_eq!(owed, cost("{2}{R}"), "{{X}}{{X}}{{R}} at 1");
    resolve(&mut game);
    let pikers: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Goblin Piker"))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(pikers.len(), 2, "the Piker and one copy");
    let token = *pikers.iter().find(|id| **id != piker).unwrap();
    let chars = game.characteristics();
    assert!(chars[&token].has(chancellor_of_the_spires::model::Keyword::Haste));
    assert!(!chars[&piker].has(chancellor_of_the_spires::model::Keyword::Haste));
    assert_eq!(chars[&token].pt, Some(pt(2, 1)));
    let (can, _) = to_attackers(&mut game);
    assert!(can.contains(&token), "with haste");
    step(&mut game, Answer::Attack(vec![]));
    while game.step_now() != Step::End {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(game.permanents().contains_key(&token), "until the end step");
    while game.step_now() == Step::End {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(!game.permanents().contains_key(&token), "sacrificed");
    assert!(
        game.permanents().contains_key(&piker),
        "the Piker it copied stays"
    );
}

fn cost(printed: &str) -> chancellor_of_the_spires::mana::ManaCost {
    chancellor_of_the_spires::mana::ManaCost::parse(printed)
        .unwrap()
        .unwrap()
}

/// Cast this card for its mana cost announcing `x` (CR 601.2b, 107.3a),
/// then choose these targets and pay as `cast_card` does. What it owed.
fn cast_x(
    game: &mut Game,
    c: CardId,
    x: u32,
    targets: Vec<Target>,
) -> chancellor_of_the_spires::mana::ManaCost {
    let d = step(game, Answer::Act(Action::Cast(c)));
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    let mut d = step(game, Answer::X(x));
    if !targets.is_empty() {
        assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
        d = step(game, Answer::Targets(targets));
    }
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    let owed = owed.clone();
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
    owed
}

/// CR 107.3a, 107.4b, 202.3e: Sickening Shoal cast for its mana cost
/// announces X, each {X} costing that much more, and on the stack its
/// mana value counts the X: Spell Snare's "mana value 2" can target it
/// at X = 0 and not at X = 1. Its -X/-X is that X.
#[test]
fn a_spell_cast_for_an_x_in_its_mana_cost_has_that_x_on_the_stack() {
    let mut game = deal_both(
        &[
            ("Forest", 15),
            ("Swamp", 25),
            ("Grizzly Bears", 10),
            ("Sickening Shoal", 10),
        ],
        &[("Island", 40), ("Spell Snare", 20)],
        &[
            ("Forest", 1),
            ("Swamp", 3),
            ("Grizzly Bears", 1),
            ("Sickening Shoal", 2),
        ],
        &[("Island", 2), ("Spell Snare", 2)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let shoal = in_hand(&game, ME, "Sickening Shoal").unwrap();
    assert_eq!(game.refusal(shoal), None);
    let owed = cast_x(&mut game, shoal, 0, vec![Target::Object(bears)]);
    assert_eq!(owed, cost("{B}{B}"), "{{X}}{{B}}{{B}} at 0");
    step(&mut game, Answer::Act(Action::Pass));
    let snare = in_hand(&game, THEM, "Spell Snare").unwrap();
    assert!(offered_cast(&game, snare), "mana value 2 at X = 0");
    step(&mut game, Answer::Act(Action::Pass));
    assert_eq!(game.characteristics()[&bears].pt, Some(pt(2, 2)));
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let shoal = in_hand(&game, ME, "Sickening Shoal").unwrap();
    let owed = cast_x(&mut game, shoal, 1, vec![Target::Object(bears)]);
    assert_eq!(owed, cost("{1}{B}{B}"), "at 1");
    step(&mut game, Answer::Act(Action::Pass));
    assert!(!offered_cast(&game, snare), "mana value 3 at X = 1");
    step(&mut game, Answer::Act(Action::Pass));
    assert_eq!(game.characteristics()[&bears].pt, Some(pt(1, 1)), "-1/-1");
}

/// CR 106.1a, 605.3b: Cascading Cataracts's "{5}, {T}: Add five mana in
/// any combination of colors", with five green mana in the pool, offers
/// each of the 126 ways to make five mana of the colors once, and five
/// red is one: what it adds replaces the five spent.
#[test]
fn cascading_cataracts_adds_five_mana_in_any_combination_of_colors() {
    let mut game = deal(
        &[("Forest", 40), ("Cascading Cataracts", 20)],
        &[("Plains", 60)],
        &[("Forest", 5), ("Cascading Cataracts", 1)],
    );
    play(&mut game, "Forest");
    for _ in 0..4 {
        my_next_main(&mut game);
        play(&mut game, "Forest");
    }
    my_next_main(&mut game);
    play(&mut game, "Cascading Cataracts");
    let cataracts = creature(&game, "Cascading Cataracts").unwrap();
    let forests: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Forest"))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(forests.len(), 5);
    for f in forests {
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        let tap = actions
            .iter()
            .find(|a| matches!(a, Action::Mana(m) if m.source == f))
            .cloned()
            .expect("a Forest taps for mana");
        step(&mut game, Answer::Act(tap));
    }
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let mut adds: Vec<ManaPool> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if m.source == cataracts && m.adds.total() == 5 => Some(m.adds),
            _ => None,
        })
        .collect();
    assert_eq!(adds.len(), 126);
    adds.sort();
    adds.dedup();
    assert_eq!(adds.len(), 126, "each way once");
    let red = actions
        .iter()
        .find(|a| {
            matches!(a, Action::Mana(m) if m.source == cataracts
                && m.adds == ManaPool::of([Mana::Red; 5]))
        })
        .cloned()
        .expect("five red");
    step(&mut game, Answer::Act(red));
    assert_eq!(*game.player(ME).pool(), ManaPool::of([Mana::Red; 5]));
}
/// CR 603.7c, 603.7e: Pyric Salamander's "Sacrifice this creature at the
/// beginning of the next end step" follows the Salamander whose ability
/// made it: at this turn's end step it is sacrificed.
#[test]
fn pyric_salamander_is_sacrificed_at_the_next_end_step() {
    let mut game = deal(
        &[("Mountain", 40), ("Pyric Salamander", 20)],
        &[("Forest", 60)],
        &[("Mountain", 3), ("Pyric Salamander", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Pyric Salamander", None);
    resolve(&mut game);
    let salamander = creature(&game, "Pyric Salamander").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let d = activate(&mut game, salamander);
    pay_all(&mut game, d);
    resolve(&mut game);
    assert_eq!(game.characteristics()[&salamander].pt, Some(pt(2, 1)));
    let (_, _) = to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![]));
    while game.step_now() != Step::End {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(
        game.permanents().contains_key(&salamander),
        "until the end step"
    );
    while game.step_now() == Step::End {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(!game.permanents().contains_key(&salamander), "sacrificed");
    assert!(game
        .player(ME)
        .graveyard()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Pyric Salamander")));
}

/// CR 603.7c: Mogg Cannon's "Destroy that creature at the beginning of
/// the next end step" names the ability's target, which a delayed trigger
/// here doesn't keep: the ability is refused, never offered to destroy
/// nothing.
#[test]
fn a_delayed_trigger_naming_a_target_is_refused() {
    let mut game = deal(
        &[("Mountain", 40), ("Mogg Cannon", 10), ("Goblin Piker", 10)],
        &[("Forest", 60)],
        &[("Mountain", 2), ("Mogg Cannon", 1), ("Goblin Piker", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Mogg Cannon", None);
    resolve(&mut game);
    let cannon = creature(&game, "Mogg Cannon").unwrap();
    my_next_main(&mut game);
    cast(&mut game, "Goblin Piker", None);
    resolve(&mut game);
    assert!(creature(&game, "Goblin Piker").is_some());
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::Activate(x) if x.source == cannon)));
}

const INVASION: &str = "Invasion of Ixalan // Belligerent Regisaur";

/// The battle on the battlefield of this name.
fn battle_named(game: &Game, name: &str) -> chancellor_of_the_spires::model::ObjectId {
    game.permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == name))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("{name} entered"))
}

/// CR 310.4b, 310.12a: a Siege enters with its printed defense in
/// defense counters, its one opponent its protector. CR 110.4a: Invasion
/// of Ixalan's "You may reveal a permanent card from among them and put it
/// into your hand" offers a land among the five, never an instant.
#[test]
fn invasion_of_ixalan_enters_protected_and_reveals_only_a_permanent_card() {
    let mut game = deal(
        &[("Forest", 20), (INVASION, 20), ("Lightning Bolt", 20)],
        &[("Island", 60)],
        &[("Forest", 2), (INVASION, 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, INVASION, None);
    resolve(&mut game);
    let siege = battle_named(&game, INVASION);
    assert_eq!(game.permanents()[&siege].protector, Some(THEM));
    assert_eq!(game.counters_on(siege, &Counter::named("defense")), 4);
    let d = resolve(&mut game);
    let Decision::ChooseMatching { cards, up_to, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!((cards.len(), up_to), (5, 1));
    let is = |c: &CardId, name: &str| game.card(*c).is_some_and(|t| t.name == name);
    let bolt = cards
        .iter()
        .find(|c| is(c, "Lightning Bolt"))
        .expect("a Bolt among the five");
    // A Forest or another Invasion: each a permanent card.
    let permanent = cards
        .iter()
        .find(|c| !is(c, "Lightning Bolt"))
        .expect("a permanent card among the five");
    assert!(matches!(
        game.clone().step(Answer::Finds(vec![Found::Card(*bolt)])),
        Err(Rejected::Illegal(_))
    ));
    let permanent = *permanent;
    step(&mut game, Answer::Finds(vec![Found::Card(permanent)]));
    assert!(game.player(ME).hand().contains(&permanent));
}

/// CR 120.3h: damage dealt to a battle removes that many defense
/// counters. CR 310.12b: its last one removed, a Siege is exiled and cast
/// transformed, which the engine refuses by name rather than leave it
/// there at 0 defense (CR 704.5v).
#[test]
fn damage_to_a_siege_removes_defense_counters_and_its_last_is_refused() {
    let mut game = deal(
        &[("Mountain", 30), ("Test Siege", 10), ("Lightning Bolt", 20)],
        &[("Island", 60)],
        &[("Mountain", 3), ("Test Siege", 1), ("Lightning Bolt", 2)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Test Siege", None);
    resolve(&mut game);
    let siege = battle_named(&game, "Test Siege");
    assert_eq!(game.permanents()[&siege].protector, Some(THEM));
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(siege)]),
    );
    resolve(&mut game);
    assert_eq!(game.counters_on(siege, &Counter::named("defense")), 1);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(siege)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Test Siege");
            assert_eq!(refusal.node, "Siege");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(game.counters_on(siege, &Counter::named("defense")), 1);
}

/// CR 310.9a: a battle of no battle type has its own rules for its
/// protector, which no battle the engine runs needs yet: it is refused.
#[test]
fn a_battle_that_isnt_a_siege_is_refused() {
    let mut game = deal(
        &[("Mountain", 30), ("Test Battle", 30)],
        &[("Island", 60)],
        &[("Mountain", 1), ("Test Battle", 1)],
    );
    play(&mut game, "Mountain");
    let c = in_hand(&game, ME, "Test Battle").unwrap();
    match game.step(Answer::Act(Action::Cast(c))) {
        Err(Rejected::Refused { refusal, .. }) => assert_eq!(refusal.node, "Battle"),
        other => panic!("{other:?}"),
    }
}

/// CR 614.1a, 608.2c, 207.2c: Gather the Townsfolk makes two Humans, or
/// five instead while its caster has 5 or less life as it resolves, and
/// never both. Six life is still two.
#[test]
fn gather_the_townsfolk_makes_five_humans_instead_at_five_life_or_less() {
    let mut game = deal(
        &[
            ("Plains", 40),
            ("Gather the Townsfolk", 10),
            ("Toll Test", 5),
            ("Small Toll Test", 5),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 2),
            ("Gather the Townsfolk", 3),
            ("Toll Test", 1),
            ("Small Toll Test", 1),
        ],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    assert_eq!(game.player(ME).life(), 20);
    cast(&mut game, "Gather the Townsfolk", None);
    resolve(&mut game);
    assert_eq!(game.created(), 2, "two at 20 life");

    my_next_main(&mut game);
    cast(&mut game, "Toll Test", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 6);
    cast(&mut game, "Gather the Townsfolk", None);
    resolve(&mut game);
    assert_eq!(game.created(), 2, "two at 6 life");

    my_next_main(&mut game);
    cast(&mut game, "Small Toll Test", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 5);
    cast(&mut game, "Gather the Townsfolk", None);
    resolve(&mut game);
    assert_eq!(game.created(), 5, "five instead at 5 life, not seven");
}

/// An instead asked of my life after an instruction that changes it is
/// refused by name, not asked twice with two answers.
#[test]
fn an_instead_for_my_life_after_losing_life_is_refused() {
    let game = deal(
        &[("Plains", 40), ("Toll Then Mend Test", 20)],
        &[("Forest", 60)],
        &[("Toll Then Mend Test", 1)],
    );
    let c = in_hand(&game, ME, "Toll Then Mend Test").unwrap();
    let r = game.refusal(c).expect("refused");
    assert!(r.node.contains("an instead, for your life"), "{r:?}");
}

/// CR 601.2a, 614.1a, 702.34a: Plunder the Trollshaws draws one from my
/// hand, and two instead cast from my graveyard for its flashback cost.
#[test]
fn plunder_the_trollshaws_draws_two_instead_cast_from_a_graveyard() {
    let mut game = deal(
        &[("Island", 40), ("Plunder the Trollshaws", 20)],
        &[("Forest", 60)],
        &[("Island", 4), ("Plunder the Trollshaws", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let plunder = in_hand(&game, ME, "Plunder the Trollshaws").unwrap();
    let hand = game.player(ME).hand().len();
    cast(&mut game, "Plunder the Trollshaws", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand, "one cast, one drawn");
    assert!(game.player(ME).graveyard().contains(&plunder));
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Island");
    }
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let fb = actions
        .into_iter()
        .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == plunder))
        .expect("flashback offered");
    let hand = game.player(ME).hand().len();
    step(&mut game, Answer::Act(fb));
    while let Decision::Pay { actions, .. } = game.decision() {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert_eq!(
        game.player(ME).hand().len(),
        hand + 2,
        "two drawn, not three"
    );
    assert!(game.exile().contains(&plunder));
}

fn protected_from(game: &Game, o: chancellor_of_the_spires::model::ObjectId) -> Vec<Color> {
    use chancellor_of_the_spires::model::{Ability, Keyword, Quality};
    game.characteristics()[&o]
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Keyword(Keyword::Protection(Quality::Color(c))) => Some(*c),
            _ => None,
        })
        .collect()
}

/// CR 105.4, 608.2d, 702.16a, 514.2: Brave the Elements has me choose a
/// colour as it resolves, and only the white creatures I control gain
/// protection from it, until end of turn.
#[test]
fn brave_the_elements_protects_only_white_creatures_from_the_color_chosen() {
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Forest", 10),
            ("Savannah Lions", 10),
            ("Grizzly Bears", 10),
            ("Brave the Elements", 10),
        ],
        &[("Mountain", 60)],
        &[
            ("Plains", 2),
            ("Forest", 1),
            ("Savannah Lions", 1),
            ("Grizzly Bears", 1),
            ("Brave the Elements", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Brave the Elements", None);
    let Decision::ChooseColor { player, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, ME);
    step(&mut game, Answer::Color(Color::Red));
    let lions = creature(&game, "Savannah Lions").unwrap();
    let bears = creature(&game, "Grizzly Bears").unwrap();
    assert_eq!(protected_from(&game, lions), vec![Color::Red]);
    assert_eq!(protected_from(&game, bears), vec![], "not white");
    pass_until(&mut game, THEM, Step::Upkeep);
    assert_eq!(protected_from(&game, lions), vec![], "until end of turn");
}

/// CR 105.4, 608.2d: Benevolent Bodyguard's target gains protection from
/// the colour chosen as the ability resolves, and from no other.
#[test]
fn benevolent_bodyguard_protects_its_target_from_the_color_chosen() {
    for chosen in [Color::Black, Color::Green] {
        let mut game = deal(
            &[
                ("Plains", 30),
                ("Savannah Lions", 15),
                ("Benevolent Bodyguard", 15),
            ],
            &[("Mountain", 60)],
            &[
                ("Plains", 2),
                ("Savannah Lions", 1),
                ("Benevolent Bodyguard", 1),
            ],
        );
        play(&mut game, "Plains");
        cast(&mut game, "Savannah Lions", None);
        resolve(&mut game);
        my_next_main(&mut game);
        play(&mut game, "Plains");
        cast(&mut game, "Benevolent Bodyguard", None);
        resolve(&mut game);
        let lions = creature(&game, "Savannah Lions").unwrap();
        let guard = creature(&game, "Benevolent Bodyguard").unwrap();
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        let activate = actions
            .iter()
            .find_map(|a| match a {
                Action::Activate(x) if x.source == guard => Some(*x),
                _ => None,
            })
            .expect("the Bodyguard's ability is offered");
        let mut d = step(&mut game, Answer::Act(Action::Activate(activate)));
        loop {
            d = match d {
                Decision::Targets { .. } => {
                    step(&mut game, Answer::Targets(vec![Target::Object(lions)]))
                }
                Decision::Pay { actions, .. } => step(&mut game, Answer::Pay(actions[0])),
                _ => break,
            };
        }
        assert!(
            creature(&game, "Benevolent Bodyguard").is_none(),
            "sacrificed"
        );
        let Decision::ChooseColor { player, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        assert_eq!(player, ME);
        step(&mut game, Answer::Color(chosen));
        assert_eq!(protected_from(&game, lions), vec![chosen]);
    }
}

/// A colour chosen that anything but one protection grant reads, and
/// protection from it beside another change, are refused by name, not
/// run as the grant alone.
#[test]
fn a_color_choice_beside_anything_but_its_protection_is_refused() {
    for (name, node) in [
        ("Idle Choice Test", "Effect::Choose"),
        ("Twice Read Choice Test", "OfChosenColor"),
        ("Bolstered Ward Test", "Effect::Modify"),
    ] {
        let game = deal(
            &[("Plains", 40), (name, 20)],
            &[("Forest", 60)],
            &[(name, 1)],
        );
        let c = in_hand(&game, ME, name).unwrap();
        let r = game.refusal(c).expect(name);
        assert_eq!(r.node, node, "{name}");
    }
}

/// CR 608.2b, 115.6: a spell whose one target left, its "up to one" slot
/// empty, leaves the stack without resolving, as one with no target legal.
#[test]
fn a_spell_whose_target_left_beside_an_empty_up_to_one_slot_fizzles() {
    let mut game = deal(
        &[
            ("Plains", 30),
            ("Benevolent Bodyguard", 15),
            ("Twin Shrink Test", 15),
        ],
        &[("Mountain", 60)],
        &[
            ("Plains", 2),
            ("Benevolent Bodyguard", 2),
            ("Twin Shrink Test", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Benevolent Bodyguard", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Benevolent Bodyguard", None);
    resolve(&mut game);
    let guards: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Benevolent Bodyguard")
        })
        .map(|(id, _)| *id)
        .collect();
    let [doomed, other] = guards[..] else {
        panic!("{guards:?}")
    };
    let shrink = in_hand(&game, ME, "Twin Shrink Test").unwrap();
    let mut d = step(&mut game, Answer::Act(Action::Cast(shrink)));
    loop {
        d = match d {
            Decision::Targets { .. } => step(
                &mut game,
                Answer::Targets(vec![Target::Object(doomed), Target::Nothing]),
            ),
            Decision::Pay { actions, .. } => step(&mut game, Answer::Pay(actions[0])),
            _ => break,
        };
    }
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let sacrifice = actions
        .iter()
        .find_map(|a| match a {
            Action::Activate(x) if x.source == doomed => Some(*x),
            _ => None,
        })
        .expect("the Bodyguard's ability");
    let mut d = step(&mut game, Answer::Act(Action::Activate(sacrifice)));
    loop {
        d = match d {
            Decision::Targets { .. } => {
                step(&mut game, Answer::Targets(vec![Target::Object(other)]))
            }
            Decision::Pay { actions, .. } => step(&mut game, Answer::Pay(actions[0])),
            _ => break,
        };
    }
    let Decision::ChooseColor { .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    step(&mut game, Answer::Color(Color::Red));
    assert!(game.fizzled().is_empty());
    resolve(&mut game);
    assert!(game.stack().is_empty());
    assert_eq!(game.fizzled().len(), 1, "it left without resolving");
}

/// Cast Cruelclaw's Heist from my hand at them, promising its gift to
/// `gift`, and pay for it.
fn cast_heist(game: &mut Game, gift: Option<PlayerId>) {
    let c = in_hand(game, ME, "Cruelclaw's Heist").expect("in hand");
    let d = step(game, Answer::Act(Action::Cast(c)));
    let Decision::Gift {
        player, opponents, ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert_eq!((player, opponents), (ME, vec![THEM]));
    // CR 702.174a: only an opponent is chosen.
    assert!(game.clone().step(Answer::Gift(Some(ME))).is_err());
    step(game, Answer::Gift(gift));
    let d = step(game, Answer::Targets(vec![Target::Player(THEM)]));
    pay(game, d);
}

/// Their hand's card named `name` chosen from it, as the Heist resolves.
fn heist_takes(game: &mut Game, name: &str) -> CardId {
    let d = resolve(game);
    let Decision::ChooseFromHand {
        legal,
        then: HandChoice::Exile(_),
        ..
    } = d
    else {
        panic!("{d:?}")
    };
    let c = *legal
        .iter()
        .find(|c| game.card(**c).is_some_and(|t| t.name == name))
        .unwrap_or_else(|| panic!("{name} among {legal:?}"));
    step(game, Answer::Pick(Some(c)));
    c
}

/// CR 702.174a, 702.174e, 702.174j, 701.13a, 611.2a, 118.14: Cruelclaw's
/// Heist with its gift promised has them draw first, then I exile a
/// nonland card of their hand, and may cast it for as long as it remains
/// exiled, my next turns too, paying its {1}{G} with Swamps.
#[test]
fn cruelclaws_heist_promised_lets_me_cast_the_card_it_exiled_with_mana_of_any_type() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Cruelclaw's Heist", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Swamp", 2), ("Cruelclaw's Heist", 1)],
        &[("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let before = game.player(THEM).hand().len();
    let library = game.player(THEM).library().len();
    cast_heist(&mut game, Some(THEM));
    let bears = heist_takes(&mut game, "Grizzly Bears");
    assert_eq!(game.player(THEM).library().len(), library - 1, "drew first");
    assert_eq!(
        game.player(THEM).hand().len(),
        before,
        "one drawn, one exiled"
    );
    assert!(game.exile().contains(&bears));
    assert_eq!(game.may_play(ME).collect::<Vec<_>>(), [bears]);
    // Still mine to cast two turns on, which "until the end of your next
    // turn" wouldn't be.
    my_next_main(&mut game);
    my_next_main(&mut game);
    assert!(offered(&game).contains(&Action::Cast(bears)));
    cast_card(&mut game, bears, None);
    resolve(&mut game);
    let id = creature(&game, "Grizzly Bears").expect("the Bears entered");
    assert_eq!(game.characteristics()[&id].controller, ME);
    assert_eq!(game.may_play(ME).count(), 0);
}

/// Without the gift they draw nothing, and the card is exiled with no
/// permission to cast it.
#[test]
fn cruelclaws_heist_unpromised_exiles_the_card_for_good() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Cruelclaw's Heist", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Swamp", 2), ("Cruelclaw's Heist", 1)],
        &[("Grizzly Bears", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let before = game.player(THEM).hand().len();
    let library = game.player(THEM).library().len();
    cast_heist(&mut game, None);
    let bears = heist_takes(&mut game, "Grizzly Bears");
    assert_eq!(game.player(THEM).library().len(), library);
    assert_eq!(game.player(THEM).hand().len(), before - 1);
    assert!(game.exile().contains(&bears));
    assert_eq!(game.may_play(ME).count(), 0);
}

/// CR 116.2a, 601.3: "you may cast that card" lets no land be played, where Escape
/// to the Wilds' "play" does.
#[test]
fn a_permission_to_cast_an_exiled_land_never_plays_it() {
    let mut game = deal(
        &[("Swamp", 40), ("Land Heist Test", 20)],
        &[("Forest", 60)],
        &[("Swamp", 1), ("Land Heist Test", 1)],
    );
    play(&mut game, "Swamp");
    cast(
        &mut game,
        "Land Heist Test",
        Some(vec![Target::Player(THEM)]),
    );
    let d = resolve(&mut game);
    let Decision::ChooseFromHand { ref legal, .. } = d else {
        panic!("{d:?}")
    };
    let forest = *legal.first().unwrap_or_else(|| panic!("{d:?}"));
    step(&mut game, Answer::Pick(Some(forest)));
    assert_eq!(game.may_play(ME).collect::<Vec<_>>(), [forest]);
    my_next_main(&mut game);
    assert!(!offered(&game).contains(&Action::PlayLand(forest)));
    assert!(!offered(&game).contains(&Action::Cast(forest)));
}

/// CR 118.14, 107.4f: a Phyrexian symbol paid by mana of any type or 2
/// life is no cost the engine pays, so casting Gut Shot from exile
/// that way is refused by name.
#[test]
fn a_phyrexian_symbol_paid_with_mana_of_any_type_is_refused() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Cruelclaw's Heist", 20)],
        &[("Mountain", 40), ("Gut Shot", 20)],
        &[("Swamp", 2), ("Cruelclaw's Heist", 1)],
        &[("Gut Shot", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast_heist(&mut game, Some(THEM));
    let shot = heist_takes(&mut game, "Gut Shot");
    match game.step(Answer::Act(Action::Cast(shot))) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(refusal.node, "mana of any type for a Phyrexian symbol")
        }
        other => panic!("{other:?}"),
    }
}

/// CR 702.174b, 702.174m: a permanent's gift, and a target chosen only if
/// the gift was promised, are refused by name.
#[test]
fn a_gift_the_engine_cannot_run_is_refused() {
    for (name, node) in [
        (
            "Gifted Target Test",
            "a target chosen only if the gift was promised",
        ),
        ("Gifted Bear Test", "gift on a permanent"),
    ] {
        let game = deal(
            &[("Swamp", 40), (name, 20)],
            &[("Forest", 60)],
            &[(name, 1)],
        );
        let c = in_hand(&game, ME, name).unwrap();
        let r = game.refusal(c).expect(name);
        assert_eq!(r.node, node, "{name}");
    }
}

/// Attack with `beast` and pass until the game asks something other than
/// priority or blockers, or the combat is over.
fn attack_until_asked(
    game: &mut Game,
    beast: chancellor_of_the_spires::model::ObjectId,
) -> Decision {
    to_attackers(game);
    step(game, Answer::Attack(vec![(beast, THEM)]));
    while game.step_now() <= Step::EndOfCombat {
        match game.decision() {
            Decision::Blockers { .. } => step(game, Answer::Block(vec![])),
            Decision::Priority { .. } => step(game, Answer::Act(Action::Pass)),
            d => return d,
        };
    }
    game.decision()
}

/// CR 608.2d, 400.3, 510.2, 603.2: Wayward Guide-Beast's "return a land
/// you control to its owner's hand" asks its controller, as it resolves,
/// which of their lands: never their creature, nor the opponent's land.
#[test]
fn wayward_guide_beast_returns_a_land_its_controller_chooses() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Wayward Guide-Beast", 20)],
        &[("Forest", 60)],
        &[("Mountain", 3), ("Wayward Guide-Beast", 1)],
        &[("Forest", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Wayward Guide-Beast", None);
    resolve(&mut game);
    let beast = creature(&game, "Wayward Guide-Beast").unwrap();
    let mountains: std::collections::BTreeSet<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).unwrap().name == "Mountain")
        .map(|(o, _)| *o)
        .collect();
    assert_eq!(mountains.len(), 3);
    let d = attack_until_asked(&mut game, beast);
    let Decision::ReturnToHand {
        player,
        count,
        legal,
        ..
    } = d
    else {
        panic!("a return: {d:?}")
    };
    assert_eq!((player, count), (ME, 1));
    assert_eq!(
        legal
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>(),
        mountains,
        "my lands, not my creature or their Forest"
    );
    let mountain = legal[0];
    let card = game.permanents()[&mountain].card;
    step(&mut game, Answer::ReturnToHand(vec![mountain]));
    assert!(game.player(ME).hand().contains(&card));
    assert!(!game.permanents().contains_key(&mountain));
    assert_eq!(game.player(THEM).life(), 18, "dealt its 2 damage");
}

/// CR 609.3: with nothing it can return, the instruction does nothing,
/// and nothing is asked.
#[test]
fn a_return_of_a_permanent_its_controller_has_none_of_asks_nothing() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Artifact Guide-Beast Test", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Artifact Guide-Beast Test", 1)],
        &[],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Artifact Guide-Beast Test", None);
    resolve(&mut game);
    let beast = creature(&game, "Artifact Guide-Beast Test").unwrap();
    let d = attack_until_asked(&mut game, beast);
    assert!(
        !matches!(d, Decision::ReturnToHand { .. }),
        "nothing to return: {d:?}"
    );
    assert_eq!(game.player(THEM).life(), 18);
    assert_eq!(game.step_now(), Step::PostcombatMain);
}

/// "Return a land to its owner's hand" says no one controls it, so whose
/// lands its controller chooses among is refused, not read as theirs.
#[test]
fn a_return_of_a_permanent_no_one_is_said_to_control_is_refused() {
    let (refused, _) = Game::reads(&card("Anyone's Guide-Beast Test"));
    assert_eq!(
        refused.expect("refused").node,
        "returning a permanent chosen from others than yours"
    );
}

/// Geothermal Kami's "you may return an enchantment you control to its
/// owner's hand. If you do, you gain 3 life": a "may"'s return is the
/// price of what follows, which returning none doesn't pay, so it is
/// refused rather than its life gained for nothing.
#[test]
fn a_may_s_return_is_refused() {
    let (refused, _) = Game::reads(&card("Geothermal Kami"));
    assert_eq!(
        refused.expect("refused").node,
        "returning a permanent as a \"may\""
    );
}

/// CR 701.13a, 406.2, 608.2c: Titania's Command's "Exile target player's
/// graveyard. You gain 1 life for each card exiled this way." gains a
/// life for each card that graveyard held, and an empty one gains none.
#[test]
fn titanias_command_gains_a_life_for_each_card_it_exiled() {
    let mut game = deal(
        &[("Forest", 40), ("Titania's Quick Command", 20)],
        &[("Island", 60)],
        &[("Forest", 1), ("Titania's Quick Command", 1)],
    );
    play(&mut game, "Forest");
    // They never play a land, so they discard to hand size each turn.
    my_next_main(&mut game);
    my_next_main(&mut game);
    let theirs: Vec<CardId> = game.player(THEM).graveyard().iter().copied().collect();
    assert!(theirs.len() >= 2, "{theirs:?}");
    assert!(game.player(ME).graveyard().is_empty());
    let cast_at = |game: &mut Game, whose: PlayerId| {
        let command = in_hand(game, ME, "Titania's Quick Command").unwrap();
        let Decision::Mode { .. } = step(game, Answer::Act(Action::Cast(command))) else {
            panic!("{:?}", game.decision())
        };
        step(game, Answer::Mode(modes(&[0, 2])));
        let mut d = step(game, Answer::Targets(vec![Target::Player(whose)]));
        while let Decision::Pay { actions, .. } = d {
            d = step(game, Answer::Pay(actions[0]));
        }
        resolve(game);
    };
    let mut empty = game.clone();
    cast_at(&mut game, THEM);
    assert_eq!(game.player(ME).life(), 20 + theirs.len() as i32);
    assert!(game.player(THEM).graveyard().is_empty());
    assert!(theirs.iter().all(|c| game.exile().contains(c)));
    cast_at(&mut empty, ME);
    assert_eq!(empty.player(ME).life(), 20, "none exiled, none gained");
}

/// "For each creature card exiled this way" counts only some of them,
/// which the engine doesn't, so it is refused rather than every card
/// counted.
#[test]
fn a_life_for_each_card_of_a_kind_exiled_is_refused() {
    let text = CardText {
        oracle: Oracle::OneFace(
            "Exile target player's graveyard. You gain 1 life for each creature card exiled this way.".into(),
        ),
        ..card("Titania's Quick Command")
    };
    let (refused, _) = Game::reads(&text);
    assert_eq!(
        refused.expect("counted every card").node,
        "a filter over a kind of object"
    );
}

/// "Each card exiled this way" after two instructions that exile could
/// mean the cards of either, and only one is bound, so it is refused
/// rather than counted short.
#[test]
fn cards_exiled_this_way_by_two_instructions_are_refused() {
    for text in [
        "Exile target creature. Exile target player's graveyard. You gain 1 life for each card exiled this way.",
        "Exile the top card of your library. Exile target player's graveyard. You gain 1 life for each card exiled this way.",
    ] {
        let card = CardText {
            oracle: Oracle::OneFace(text.into()),
            ..card("Titania's Quick Command")
        };
        let (refused, _) = Game::reads(&card);
        assert_eq!(
            refused.expect(text).node,
            "cards exiled this way by more than one instruction",
            "{text}"
        );
    }
}

/// CR 113.10, 613.1f, 605.1a: Abundant Growth's "Enchanted land has
/// \"{T}: Add one mana of any color.\"" is the Forest's own mana ability
/// while the Aura is attached, beside its intrinsic {G} (CR 305.6); once
/// Disenchant destroys the Aura, the Forest has only its {G}.
#[test]
fn abundant_growth_lets_its_land_tap_for_any_color_until_it_leaves() {
    use chancellor_of_the_spires::mana::Mana;
    let mut game = deal_both(
        &[("Forest", 40), ("Abundant Growth", 20)],
        &[("Plains", 40), ("Disenchant", 20)],
        &[("Forest", 2), ("Abundant Growth", 1)],
        &[("Plains", 3), ("Disenchant", 1)],
    );
    play(&mut game, "Forest");
    let forest = creature(&game, "Forest").expect("a Forest");
    let colors_made = |game: &Game| {
        let mut made: Vec<Mana> = game
            .mana_options(ME)
            .iter()
            .filter(|a| a.source == forest)
            .flat_map(|a| Mana::ALL.into_iter().filter(|m| a.adds.get(*m) > 0))
            .collect();
        made.sort();
        made.dedup();
        made
    };
    assert_eq!(colors_made(&game), vec![Mana::Green]);
    let hand = game.player(ME).hand().len();
    cast(
        &mut game,
        "Abundant Growth",
        Some(vec![Target::Object(forest)]),
    );
    resolve(&mut game);
    let aura = creature(&game, "Abundant Growth").expect("Abundant Growth entered");
    assert_eq!(game.attached_to(aura), Some(forest));
    // Its enters trigger drew a card, for the Aura that left the hand.
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand);
    my_next_main(&mut game);
    let any = colors_made(&game);
    assert_eq!(
        any,
        vec![Mana::White, Mana::Blue, Mana::Black, Mana::Red, Mana::Green],
        "{any:?}"
    );
    let blue = game
        .mana_options(ME)
        .into_iter()
        .find(|a| a.source == forest && a.adds.get(Mana::Blue) == 1)
        .unwrap();
    step(&mut game, Answer::Act(Action::Mana(blue)));
    assert!(game.permanents()[&forest].tapped);
    assert_eq!(game.player(ME).pool().total(), 1);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    pass_until(&mut game, ME, Step::PrecombatMain);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(
        &mut game,
        THEM,
        "Disenchant",
        Some(vec![Target::Object(aura)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Abundant Growth").is_none());
    assert_eq!(colors_made(&game), vec![Mana::Green]);
}

/// CR 605.1a: the engine runs what a static grants only as a mana ability
/// on the object that has it, so Elemental Mastery's granted token maker
/// is refused by name, and so is a granted mana ability activated once
/// each turn, whose activations it doesn't track apart from the land's own.
#[test]
fn a_granted_ability_the_engine_cant_run_is_refused() {
    let (refused, _) = Game::reads(&card("Elemental Mastery"));
    assert_eq!(
        refused.expect("refused").node,
        "a granted ability that isn't a mana ability"
    );
    let once = CardText {
        oracle: Oracle::OneFace(
            "Enchant land\nEnchanted land has \"{T}: Add one mana of any color. Activate only \
             once each turn.\""
                .into(),
        ),
        ..card("Abundant Growth")
    };
    let (refused, _) = Game::reads(&once);
    assert_eq!(
        refused.expect("refused").node,
        "a granted mana ability activated once each turn"
    );
}

/// CR 608.2h, 605.3b: a granted mana ability that adds mana for each
/// creature counts them as it is activated, as its own would, so what
/// the replay asks of the activation (`mana_counts_any`) reads the
/// granting Aura's text rather than the land's, which has none.
#[test]
fn a_granted_mana_ability_that_counts_says_so() {
    let mut game = deal(
        &[("Forest", 40), ("Cradle Growth", 20)],
        &[("Island", 60)],
        &[("Forest", 1), ("Cradle Growth", 1)],
    );
    play(&mut game, "Forest");
    let forest = creature(&game, "Forest").expect("a Forest");
    cast(
        &mut game,
        "Cradle Growth",
        Some(vec![Target::Object(forest)]),
    );
    resolve(&mut game);
    my_next_main(&mut game);
    let options = game.mana_options(ME);
    let on_forest: Vec<_> = options.iter().filter(|a| a.source == forest).collect();
    assert_eq!(on_forest.len(), 2, "{on_forest:?}");
    assert_eq!(
        on_forest.iter().filter(|a| game.mana_counts_any(a)).count(),
        1,
        "only the granted one counts"
    );
}

/// CR 613.4c, 613.1f: Ethereal Armor's "Enchanted creature gets +1/+1 for
/// each enchantment you control and has first strike" counts the
/// enchantments its controller controls, itself among them, and not an
/// artifact or an opponent's enchantment; the first strike is granted
/// beside the count.
#[test]
fn ethereal_armor_counts_your_enchantments_and_grants_first_strike() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Savannah Lions", 8),
            ("Ethereal Armor", 8),
            ("Holy Strength", 7),
            ("Bonesplitter", 7),
        ],
        &[("Plains", 40), ("Glorious Anthem", 20)],
        &[
            ("Plains", 3),
            ("Savannah Lions", 1),
            ("Ethereal Armor", 1),
            ("Holy Strength", 1),
            ("Bonesplitter", 1),
        ],
        &[("Plains", 3), ("Glorious Anthem", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    assert!(
        !game.characteristics()[&lions].has(chancellor_of_the_spires::model::Keyword::FirstStrike)
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    cast(
        &mut game,
        "Ethereal Armor",
        Some(vec![Target::Object(lions)]),
    );
    resolve(&mut game);
    assert_eq!(pt_of(&game, lions), pt(3, 2), "the Armor counts itself");
    assert!(
        game.characteristics()[&lions].has(chancellor_of_the_spires::model::Keyword::FirstStrike)
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    cast(&mut game, "Bonesplitter", None);
    resolve(&mut game);
    assert_eq!(pt_of(&game, lions), pt(3, 2), "an artifact isn't counted");
    cast(
        &mut game,
        "Holy Strength",
        Some(vec![Target::Object(lions)]),
    );
    resolve(&mut game);
    assert_eq!(pt_of(&game, lions), pt(5, 5), "+1/+2, and +2/+2 for two");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Glorious Anthem", None);
    resolve(&mut game);
    assert_eq!(game.permanents().len(), 11, "their Anthem is out");
    assert_eq!(
        pt_of(&game, lions),
        pt(5, 5),
        "their enchantment isn't mine"
    );
}

/// CR 608.2h, 202.3e, 111.1: Shark Typhoon's "create an X/X blue Shark
/// creature token with flying, where X is that spell's mana value" makes a
/// token as big as the spell cast, each its own size: a 3/3 for
/// Divination, a 0/0 for Mox Pearl that dies at once (CR 704.5f), and
/// none for a creature spell.
#[test]
fn a_shark_is_as_big_as_the_spell_cast() {
    let mut game = deal(
        &[
            ("Island", 30),
            ("Typhoon Test", 8),
            ("Divination", 8),
            ("Mox Pearl", 7),
            ("Ornithopter", 7),
        ],
        &[("Forest", 60)],
        &[
            ("Island", 3),
            ("Typhoon Test", 1),
            ("Divination", 1),
            ("Mox Pearl", 1),
            ("Ornithopter", 1),
        ],
    );
    let sharks = |game: &Game| {
        game.permanents()
            .iter()
            .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Shark Token"))
            .map(|(id, _)| pt_of(game, *id))
            .collect::<Vec<_>>()
    };
    play(&mut game, "Island");
    cast(&mut game, "Typhoon Test", None);
    resolve(&mut game);
    cast(&mut game, "Ornithopter", None);
    assert_eq!(
        game.stack().len(),
        1,
        "a creature spell: no trigger: {:?}",
        game.stack()
    );
    resolve(&mut game);
    cast(&mut game, "Mox Pearl", None);
    assert_eq!(game.stack().len(), 2, "the Mox and its trigger");
    resolve(&mut game);
    assert_eq!(game.created(), 1, "a Shark is made");
    assert!(sharks(&game).is_empty(), "a 0/0 Shark dies (CR 704.5f)");
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Divination", None);
    resolve(&mut game);
    assert_eq!(sharks(&game), vec![pt(3, 3)]);
    let shark = creature(&game, "Shark Token").unwrap();
    assert!(game.characteristics()[&shark].has(chancellor_of_the_spires::model::Keyword::Flying));
}

/// CR 702.29a, 107.3a, 107.3e: Shark Typhoon's "Cycling {X}{1}{U}"
/// announces X as it is cycled, and "When you cycle this card, create an
/// X/X blue Shark creature token with flying" makes a Shark that size: a
/// 2/2 for X = 2, paid with four lands, and a 0/0 for X = 0 that dies at
/// once (CR 704.5f), by the card's ruling.
#[test]
fn a_shark_typhoon_cycled_for_x_makes_an_x_x_shark() {
    let mut game = deal(
        &[("Island", 40), ("Shark Typhoon", 20)],
        &[("Forest", 60)],
        &[("Island", 4), ("Shark Typhoon", 2)],
    );
    let sharks = |game: &Game| {
        game.permanents()
            .iter()
            .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Shark Token"))
            .map(|(id, _)| pt_of(game, *id))
            .collect::<Vec<_>>()
    };
    play(&mut game, "Island");
    for _ in 0..3 {
        my_next_main(&mut game);
        play(&mut game, "Island");
    }
    let typhoon = in_hand(&game, ME, "Shark Typhoon").unwrap();
    let Decision::AnnounceX { card, .. } = step(&mut game, Answer::Act(Action::Cycle(typhoon)))
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(card, typhoon);
    let d = step(&mut game, Answer::X(2));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!((owed.generic, owed.shards.len()), (3, 1), "{{2}}{{1}}{{U}}");
    pay_all(&mut game, d);
    assert!(game.player(ME).graveyard().contains(&typhoon));
    resolve(&mut game);
    assert_eq!(sharks(&game), vec![pt(2, 2)]);
    let shark = creature(&game, "Shark Token").unwrap();
    assert!(game.characteristics()[&shark].has(chancellor_of_the_spires::model::Keyword::Flying));
    resolve(&mut game);
    my_next_main(&mut game);
    let typhoon = in_hand(&game, ME, "Shark Typhoon").unwrap();
    step(&mut game, Answer::Act(Action::Cycle(typhoon)));
    let d = step(&mut game, Answer::X(0));
    pay_all(&mut game, d);
    resolve(&mut game);
    assert_eq!(game.created(), 1, "a Shark is made this turn");
    assert_eq!(sharks(&game), vec![pt(2, 2)], "the 0/0 dies (CR 704.5f)");
}

/// CR 107.3e: a cycle trigger's X is the X of its cycling cost; one with
/// no {X} sets none, and the trigger is refused by name as it resolves
/// rather than making a 0/0.
#[test]
fn a_cycle_trigger_reading_an_x_its_cycling_cost_lacks_is_refused() {
    let mut game = deal(
        &[("Island", 40), ("Cycled X Test", 20)],
        &[("Forest", 60)],
        &[("Island", 2), ("Cycled X Test", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let card = in_hand(&game, ME, "Cycled X Test").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cycle(card)));
    assert!(matches!(d, Decision::Pay { .. }), "no X to announce: {d:?}");
    pay_all(&mut game, d);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Cycled X Test");
            assert_eq!(refusal.node, "an X no cycling cost set");
        }
        other => panic!("{other:?}"),
    }
}

/// CR 107.3f, 118.12: Decree of Justice's cycle trigger, "you may pay
/// {X}. If you do, create X 1/1 white Soldier creature tokens": X is
/// chosen as it resolves, then paid, and the tokens are as many as the X
/// paid. Declined, or the payment cancelled, nothing is made.
#[test]
fn a_decree_of_justice_cycled_makes_as_many_soldiers_as_the_x_paid() {
    let mut game = deal(
        &[("Plains", 40), ("Decree of Justice", 20)],
        &[("Forest", 60)],
        &[("Plains", 5), ("Decree of Justice", 2)],
    );
    let soldiers = |game: &Game| {
        game.permanents()
            .values()
            .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Soldier Token"))
            .count()
    };
    play(&mut game, "Plains");
    for _ in 0..4 {
        my_next_main(&mut game);
        play(&mut game, "Plains");
    }
    let decree = in_hand(&game, ME, "Decree of Justice").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cycle(decree)));
    pay_all(&mut game, d);
    let Decision::MayPayX { player, card } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, card), (ME, decree));
    let mut d = step(&mut game, Answer::X(2));
    let Decision::PayX { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(
        (owed.generic, owed.shards.len()),
        (2, 0),
        "{{X}} twice is {{2}}"
    );
    while let Decision::PayX { actions, .. } = &d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert_eq!(soldiers(&game), 2);
    assert_eq!(untapped_lands(&game, ME), 0);
    resolve(&mut game);

    my_next_main(&mut game);
    let decree = in_hand(&game, ME, "Decree of Justice").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cycle(decree)));
    pay_all(&mut game, d);
    assert!(matches!(resolve(&mut game), Decision::MayPayX { .. }));
    let d = step(&mut game, Answer::X(1));
    assert!(matches!(d, Decision::PayX { .. }), "{d:?}");
    step(&mut game, Answer::Pay(Payment::Cancel));
    assert_eq!(soldiers(&game), 2, "a cancelled payment makes none");
}

/// CR 118.12: a "may pay {X}" declined outright is passed over, what
/// follows "if you do" with it.
#[test]
fn a_decree_of_justice_declined_makes_no_soldier() {
    let mut game = deal(
        &[("Plains", 40), ("Decree of Justice", 20)],
        &[("Forest", 60)],
        &[("Plains", 3), ("Decree of Justice", 1)],
    );
    play(&mut game, "Plains");
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Plains");
    }
    let decree = in_hand(&game, ME, "Decree of Justice").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cycle(decree)));
    pay_all(&mut game, d);
    assert!(matches!(resolve(&mut game), Decision::MayPayX { .. }));
    let d = step(&mut game, Answer::May(false));
    assert!(matches!(d, Decision::Priority { .. }), "{d:?}");
    assert_eq!(game.created(), 0);
}

/// Only a "may pay {X}" that makes tokens is run: Vigil for the Lost's
/// "you may pay {X}. If you do, you gain X life" stays refused at the
/// payment, whose X the replay couldn't read back from a log.
#[test]
fn a_may_pay_x_for_life_is_refused() {
    let game = deal(
        &[("Plains", 30), ("Vigil for the Lost", 30)],
        &[("Island", 60)],
        &[("Vigil for the Lost", 1)],
    );
    let c = in_hand(&game, ME, "Vigil for the Lost").unwrap();
    let refusal = game.refusal(c).expect("refused");
    assert!(refusal.node.contains("Effect::Pay"), "{refusal:?}");
}

/// I cast Chain of Vapor on their Grizzly Bears, which they control from
/// two Forests: resolving, the Bears go to their hand.
fn chain_of_vapor_on_their_bears() -> Game {
    let mut game = deal_both(
        &[("Island", 40), ("Chain of Vapor", 20)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Island", 2), ("Chain of Vapor", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    cast(
        &mut game,
        "Chain of Vapor",
        Some(vec![Target::Object(bears)]),
    );
    game
}

/// CR 608.2c, 608.2d, 707.10: Chain of Vapor's "Then that permanent's
/// controller may sacrifice a land of their choice. If the player does,
/// they may copy this spell": the Bears' controller, not its caster, is
/// asked, though the Bears have left; they sacrifice the land they choose,
/// and a copy, which the engine doesn't make, refuses by name.
#[test]
fn chain_of_vapor_asks_the_bounced_permanents_controller_to_pay_a_land_for_a_copy() {
    let mut game = chain_of_vapor_on_their_bears();
    let bears = named(&game, game.player(THEM).hand(), "Grizzly Bears");
    let forests = named(&game, game.player(THEM).graveyard(), "Forest");
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::May { player: THEM, .. }), "{d:?}");
    assert_eq!(
        named(&game, game.player(THEM).hand(), "Grizzly Bears"),
        bears + 1
    );
    let d = step(&mut game, Answer::May(true));
    let Decision::Sacrifice {
        player: THEM,
        count: 1,
        legal,
        ..
    } = d
    else {
        panic!("a land to sacrifice: {d:?}")
    };
    assert_eq!(legal.len(), 2, "either Forest");
    let d = step(&mut game, Answer::Sacrifice(vec![legal[0]]));
    assert!(!game.permanents().contains_key(&legal[0]));
    assert_eq!(
        named(&game, game.player(THEM).graveyard(), "Forest"),
        forests + 1
    );
    assert!(matches!(d, Decision::May { player: THEM, .. }), "{d:?}");
    let mut declined = game.clone();
    let d = step(&mut declined, Answer::May(false));
    assert!(matches!(d, Decision::Priority { .. }), "{d:?}");
    match game.step(Answer::May(true)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Chain of Vapor");
            assert_eq!(refusal.node, "CopySelf");
        }
        r => panic!("{r:?}"),
    }
}

/// Declined, Chain of Vapor's sacrifice costs nothing and copies nothing.
#[test]
fn chain_of_vapor_declined_keeps_their_lands() {
    let mut game = chain_of_vapor_on_their_bears();
    let graveyard = game.player(THEM).graveyard().len();
    resolve(&mut game);
    let d = step(&mut game, Answer::May(false));
    assert!(matches!(d, Decision::Priority { .. }), "{d:?}");
    assert_eq!(game.player(THEM).graveyard().len(), graveyard);
    assert_eq!(
        game.permanents()
            .values()
            .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Forest"))
            .count(),
        2
    );
}

/// CR 608.2d: a player who controls no land can't choose to sacrifice
/// one, so they aren't asked; a Memnite, no land, doesn't pay.
#[test]
fn chain_of_vapor_doesnt_ask_a_player_with_no_land() {
    let mut game = deal_both(
        &[("Island", 40), ("Chain of Vapor", 20)],
        &[("Memnite", 60)],
        &[("Island", 1), ("Chain of Vapor", 1)],
        &[("Memnite", 2)],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(&mut game, THEM, "Memnite", None);
    resolve(&mut game);
    cast_as(&mut game, THEM, "Memnite", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let memnite = creature(&game, "Memnite").unwrap();
    cast(
        &mut game,
        "Chain of Vapor",
        Some(vec![Target::Object(memnite)]),
    );
    let in_hand = named(&game, game.player(THEM).hand(), "Memnite");
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::Priority { .. }), "{d:?}");
    assert_eq!(
        named(&game, game.player(THEM).hand(), "Memnite"),
        in_hand + 1
    );
    assert!(creature(&game, "Memnite").is_some(), "the other stays");
}

/// Play Secluded Courtyard from my hand, choosing `chosen` as it enters,
/// and tap it for its one mana of any color as `color`.
fn courtyard_for(game: &mut Game, chosen: &str, color: &str) {
    play(game, "Secluded Courtyard");
    let d = game.decision();
    let Decision::ChooseCreatureType { .. } = d else {
        panic!("{d:?}")
    };
    step(game, Answer::CreatureType(chosen.into()));
    let courtyard = creature(game, "Secluded Courtyard").expect("on the battlefield");
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    // Its {C} is the first; the colored mana is the second ability's.
    let colored = actions
        .iter()
        .filter(|a| matches!(a, Action::Mana(m) if m.source == courtyard && m.adds.to_string() == color))
        .copied()
        .collect::<Vec<_>>();
    let [a] = colored.as_slice() else {
        panic!("{colored:?}")
    };
    step(game, Answer::Act(*a));
}

fn spends(d: &Decision) -> Vec<String> {
    let Decision::Pay { actions, .. } = d else {
        panic!("{d:?}")
    };
    actions
        .iter()
        .filter_map(|a| match a {
            Payment::Spend(m) => Some(m.to_string()),
            _ => None,
        })
        .collect()
}

/// CR 106.6: Secluded Courtyard's "{T}: Add one mana of any color. Spend
/// this mana only to cast a creature spell of the chosen type or activate
/// an ability of a creature source of the chosen type", Human chosen. Its
/// {W} can't pay for Savannah Lions, a Cat, and pays for Elite Vanguard, a
/// Human. With a Plains's {W} beside it, the Courtyard's is spent on the
/// Human first, leaving the Plains's to cast the Cat; and what is left
/// empties at the step's end (CR 106.4).
#[test]
fn secluded_courtyard_s_mana_pays_only_for_a_creature_of_the_chosen_type() {
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Secluded Courtyard", 10),
            ("Elite Vanguard", 10),
            ("Savannah Lions", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 1),
            ("Secluded Courtyard", 1),
            ("Elite Vanguard", 2),
            ("Savannah Lions", 1),
        ],
    );
    courtyard_for(&mut game, "Human", "{W}");
    assert_eq!(game.player(ME).held().to_string(), "{W}");
    assert!(game.player(ME).pool().is_empty());
    let lions = in_hand(&game, ME, "Savannah Lions").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(lions)));
    assert!(spends(&d).is_empty(), "a Cat: {:?}", spends(&d));
    assert!(game.spendable(ME).is_empty());
    step(&mut game, Answer::Pay(Payment::Cancel));
    assert_eq!(game.player(ME).held().to_string(), "{W}");
    let vanguard = in_hand(&game, ME, "Elite Vanguard").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(vanguard)));
    assert_eq!(spends(&d), ["{W}"]);
    assert_eq!(game.spendable(ME).to_string(), "{W}");
    step(
        &mut game,
        Answer::Pay(Payment::Spend(ManaPool::of([Mana::White]))),
    );
    assert!(game.player(ME).held().is_empty());
    resolve(&mut game);
    assert!(creature(&game, "Elite Vanguard").is_some());

    my_next_main(&mut game);
    play(&mut game, "Plains");
    let courtyard = creature(&game, "Secluded Courtyard").unwrap();
    let plains = creature(&game, "Plains").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    for a in actions.iter().filter(|a| {
        matches!(a, Action::Mana(m)
            if m.adds.to_string() == "{W}" && (m.source == plains || m.source == courtyard))
    }) {
        step(&mut game, Answer::Act(*a));
    }
    assert_eq!(game.player(ME).held().to_string(), "{W}");
    assert_eq!(game.player(ME).pool().to_string(), "{W}");
    let vanguard = in_hand(&game, ME, "Elite Vanguard").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(vanguard)));
    assert_eq!(spends(&d), ["{W}"]);
    step(
        &mut game,
        Answer::Pay(Payment::Spend(ManaPool::of([Mana::White]))),
    );
    assert!(game.player(ME).held().is_empty(), "the Courtyard's spent");
    assert_eq!(game.player(ME).pool().to_string(), "{W}");
    resolve(&mut game);
    let lions = in_hand(&game, ME, "Savannah Lions").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(lions)));
    assert_eq!(spends(&d), ["{W}"]);

    let mut later = game.clone();
    step(&mut later, Answer::Pay(Payment::Cancel));
    my_next_main(&mut later);
    let Decision::Priority { actions, .. } = later.decision() else {
        panic!()
    };
    let a = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == courtyard && m.adds.to_string() == "{G}"))
        .copied()
        .unwrap();
    step(&mut later, Answer::Act(a));
    assert_eq!(later.player(ME).held().to_string(), "{G}");
    pass_until(&mut later, ME, Step::BeginningOfCombat);
    assert!(later.player(ME).held().is_empty(), "emptied (CR 106.4)");
}

/// CR 106.6, 602.2b: the Courtyard's mana pays for an ability of a
/// creature source of the chosen type, Flamekin Brawler's "{R}: This
/// creature gets +1/+0 until end of turn" with Elemental chosen, and not
/// with Goblin chosen.
#[test]
fn secluded_courtyard_s_mana_pays_for_an_ability_of_a_source_of_the_chosen_type() {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Secluded Courtyard", 10),
            ("Flamekin Brawler", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 2),
            ("Secluded Courtyard", 1),
            ("Flamekin Brawler", 1),
        ],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Flamekin Brawler", None);
    resolve(&mut game);
    let brawler = creature(&game, "Flamekin Brawler").expect("resolved");
    my_next_main(&mut game);
    for (chosen, paid) in [("Elemental", vec!["{R}"]), ("Goblin", vec![])] {
        let mut game = game.clone();
        courtyard_for(&mut game, chosen, "{R}");
        let d = activate(&mut game, brawler);
        assert_eq!(spends(&d), paid, "{chosen}");
    }
}

/// CR 106.6: only the one restriction is read, a spell and a source of one
/// card type. Pillar of the Paruns's "Spend this mana only to cast a
/// multicolored spell" and Cavern of Souls's "… and that spell can't be
/// countered" are refused by name, not read as mana for anything.
#[test]
fn mana_spent_only_some_other_way_is_refused() {
    for (name, node) in [
        (
            "Pillar of the Paruns",
            "mana spent only on some other use (CR 106.6)",
        ),
        ("Cavern of Souls", "a mana ability limited by SpendOnly"),
    ] {
        let (refused, _) = Game::reads(&card(name));
        assert_eq!(refused.expect(name).node, node, "{name}");
    }
}

/// CR 106.6: Fabrication Foundry's "{T}: Add {W}. Spend this mana only to
/// cast an artifact spell or activate an ability of an artifact source",
/// with no type chosen: its {W} pays for Sol Ring and not for Savannah
/// Lions.
#[test]
fn fabrication_foundry_s_mana_pays_only_for_an_artifact() {
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Fabrication Foundry", 10),
            ("Sol Ring", 10),
            ("Savannah Lions", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 2),
            ("Fabrication Foundry", 1),
            ("Sol Ring", 1),
            ("Savannah Lions", 1),
        ],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Fabrication Foundry", None);
    resolve(&mut game);
    let foundry = creature(&game, "Fabrication Foundry").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    let a = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == foundry))
        .copied()
        .expect("its mana ability");
    step(&mut game, Answer::Act(a));
    assert_eq!(game.player(ME).held().to_string(), "{W}");
    let lions = in_hand(&game, ME, "Savannah Lions").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(lions)));
    assert!(spends(&d).is_empty(), "{:?}", spends(&d));
    step(&mut game, Answer::Pay(Payment::Cancel));
    let ring = in_hand(&game, ME, "Sol Ring").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(ring)));
    assert_eq!(spends(&d), ["{W}"]);
}

/// CR 115.1, 115.6: Aang's Iceberg's "When this enchantment enters, exile
/// up to one other target nonland permanent until this enchantment leaves
/// the battlefield": its targets are Memnite or none, never the Iceberg,
/// itself a nonland permanent, nor a land; Memnite chosen is exiled.
#[test]
fn aang_s_iceberg_exiles_up_to_one_other_nonland_permanent() {
    let mut game = deal(
        &[("Plains", 30), ("Aang's Iceberg", 15), ("Memnite", 15)],
        &[("Forest", 60)],
        &[("Plains", 3), ("Aang's Iceberg", 1), ("Memnite", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Memnite", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Aang's Iceberg", None);
    step(&mut game, Answer::Act(Action::Pass));
    let d = step(&mut game, Answer::Act(Action::Pass));
    let Decision::Targets { slots, .. } = d else {
        panic!("its enters trigger: {d:?}")
    };
    let memnite = creature(&game, "Memnite").unwrap();
    let iceberg = creature(&game, "Aang's Iceberg").expect("entered");
    let [slot] = slots.as_slice() else {
        panic!("{slots:?}")
    };
    assert!(slot.contains(&Target::Object(memnite)), "{slot:?}");
    assert!(slot.contains(&Target::Nothing), "{slot:?}");
    assert!(!slot.contains(&Target::Object(iceberg)), "not itself");
    assert_eq!(slot.len(), 2, "no land: {slot:?}");
    step(&mut game, Answer::Targets(vec![Target::Object(memnite)]));
    resolve(&mut game);
    assert!(creature(&game, "Memnite").is_none());
}

/// CR 115.3: "other target" after a target before it (Rally Maneuver's
/// "Target creature gets +2/+0 … Up to one other target creature gets
/// +0/+2") is other than that target, a rule on choosing not read yet, so
/// refused by name; only a permanent's own enters trigger naming no target
/// before reads "other" against itself.
#[test]
fn an_other_target_after_another_target_is_refused() {
    let (refused, _) = Game::reads(&card("Rally Maneuver"));
    assert_eq!(
        refused.expect("refused").node,
        "an other target, other than a target before it"
    );
}

/// CR 609.4b: "You may spend mana as though it were mana of any color to
/// cast creature spells", Oath of Nissa's for a creature: with it, a
/// Forest's {G} pays Merfolk of the Pearl Trident's {U}, and not
/// Opt's, an instant. Without it, neither. A Phyrexian symbol under
/// it is refused by name (Porcelain Legionnaire's {2}{W/P}).
#[test]
fn mana_spent_as_though_any_color_pays_for_a_spell_of_the_type_said() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Oath of Bears", 10),
            ("Merfolk of the Pearl Trident", 10),
            ("Opt", 10),
            ("Porcelain Legionnaire", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 2),
            ("Oath of Bears", 1),
            ("Merfolk of the Pearl Trident", 1),
            ("Opt", 1),
            ("Porcelain Legionnaire", 1),
        ],
    );
    play(&mut game, "Forest");
    let mut without = game.clone();
    for (name, paid) in [
        ("Merfolk of the Pearl Trident", <&[&str]>::default()),
        ("Opt", &[]),
    ] {
        let mut g = without.clone();
        let c = in_hand(&g, ME, name).unwrap();
        let tap = forest_mana(&g);
        step(&mut g, Answer::Act(Action::Mana(tap)));
        let d = step(&mut g, Answer::Act(Action::Cast(c)));
        assert_eq!(spends(&d), paid, "without: {name}");
    }
    let legionnaire = in_hand(&without, ME, "Porcelain Legionnaire").unwrap();
    assert!(without.step(Answer::Act(Action::Cast(legionnaire))).is_ok());

    cast(&mut game, "Oath of Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    for (name, paid) in [
        (
            "Merfolk of the Pearl Trident",
            ["{G}"].as_slice() as &[&str],
        ),
        ("Opt", &[]),
    ] {
        let mut g = game.clone();
        let c = in_hand(&g, ME, name).unwrap();
        let tap = forest_mana(&g);
        step(&mut g, Answer::Act(Action::Mana(tap)));
        let d = step(&mut g, Answer::Act(Action::Cast(c)));
        assert_eq!(spends(&d), paid, "with: {name}");
        if !paid.is_empty() {
            // CR 609.4b: the {G} spent is still green mana, and pays.
            step(
                &mut g,
                Answer::Pay(Payment::Spend(ManaPool::of([Mana::Green]))),
            );
            assert!(g.player(ME).pool().is_empty());
            resolve(&mut g);
            assert!(creature(&g, name).is_some(), "{name} resolved");
        }
    }
    let legionnaire = in_hand(&game, ME, "Porcelain Legionnaire").unwrap();
    let err = game
        .step(Answer::Act(Action::Cast(legionnaire)))
        .expect_err("refused");
    assert!(
        err.to_string()
            .contains("a Phyrexian symbol with mana spent as though it were any color"),
        "{err}"
    );
}

/// CR 609.4b: the permission is to cast creature spells. Under my Oath of
/// Bears, a Forest's {G} doesn't pay Green Shade's "{U}: This creature
/// gets +1/+1 until end of turn", an ability, not a spell.
#[test]
fn mana_spent_as_though_any_color_doesnt_pay_an_ability() {
    let mut game = deal(
        &[("Forest", 20), ("Oath of Bears", 10), ("Green Shade", 10)],
        &[("Forest", 60)],
        &[("Forest", 3), ("Oath of Bears", 1), ("Green Shade", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Oath of Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Green Shade", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let shade = creature(&game, "Green Shade").unwrap();
    let tap = forest_mana(&game);
    step(&mut game, Answer::Act(Action::Mana(tap)));
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    if let Some(a) = actions
        .iter()
        .find(|a| matches!(a, Action::Activate(x) if x.source == shade))
        .copied()
    {
        let d = step(&mut game, Answer::Act(a));
        assert_eq!(
            spends(&d),
            <Vec<String>>::new(),
            "{{G}} pays no {{U}} ability"
        );
    }
}

/// CR 609.4b: "You may spend mana" is the permission of the permanent's
/// controller. Under their Oath of Bears, my Forest's {G} doesn't pay
/// Merfolk of the Pearl Trident's {U}.
#[test]
fn mana_spent_as_though_any_color_is_only_its_controller_s() {
    let mut game = deal_both(
        &[("Forest", 30), ("Merfolk of the Pearl Trident", 30)],
        &[("Forest", 30), ("Oath of Bears", 30)],
        &[("Forest", 1), ("Merfolk of the Pearl Trident", 1)],
        &[("Forest", 1), ("Oath of Bears", 1)],
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Oath of Bears", None);
    resolve(&mut game);
    assert!(
        creature(&game, "Oath of Bears").is_some(),
        "their Oath resolved"
    );
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    let merfolk = in_hand(&game, ME, "Merfolk of the Pearl Trident").unwrap();
    let tap = forest_mana(&game);
    step(&mut game, Answer::Act(Action::Mana(tap)));
    let d = step(&mut game, Answer::Act(Action::Cast(merfolk)));
    assert_eq!(spends(&d), <Vec<String>>::new());
}

/// The action that taps an untapped Forest of mine for {G}.
fn forest_mana(game: &Game) -> chancellor_of_the_spires::game::ManaActivation {
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    actions
        .iter()
        .find_map(|a| match a {
            Action::Mana(m) if m.adds.to_string() == "{G}" => Some(*m),
            _ => None,
        })
        .expect("a Forest to tap")
}

/// CR 609.4b: Oath of Nissa's "You may spend mana as though it were mana
/// of any color to cast planeswalker spells" is read, no longer refused.
#[test]
fn oath_of_nissa_is_read() {
    let (refused, _) = Game::reads(&card("Oath of Nissa"));
    assert!(refused.is_none(), "{refused:?}");
}

/// Thoughtseize them, choosing the first card named `name` in their hand.
fn thoughtseize_them_for(game: &mut Game, name: &str) -> Result<Decision, Rejected> {
    play(game, "Swamp");
    cast(game, "Thoughtseize", Some(vec![Target::Player(THEM)]));
    let Decision::ChooseFromHand { hand, .. } = resolve(game) else {
        panic!("{:?}", game.decision())
    };
    let c = *hand
        .iter()
        .find(|c| game.card(**c).unwrap().name == name)
        .expect("dealt");
    game.step(Answer::Pick(Some(c)))
}

/// CR 603.6c, 108.4a, 701.24a: Kozilek, Butcher of Truth's "When Kozilek
/// is put into a graveyard from anywhere, its owner shuffles their
/// graveyard into their library" triggers as Thoughtseize discards it from
/// their hand, never having been on the battlefield, under its owner's
/// control; resolving, their graveyard goes into their library and mine
/// stays.
#[test]
fn kozilek_put_into_a_graveyard_from_a_hand_shuffles_it_into_the_library() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[("Forest", 50), ("Kozilek, Butcher of Truth", 10)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
        &[("Kozilek, Butcher of Truth", 1)],
    );
    let library = game.player(THEM).library().len();
    let shuffled = game.shuffled();
    thoughtseize_them_for(&mut game, "Kozilek, Butcher of Truth").unwrap();
    assert_eq!(
        named(
            &game,
            game.player(THEM).graveyard(),
            "Kozilek, Butcher of Truth"
        ),
        1
    );
    // The trigger goes on the stack as a player would next get priority.
    let kozilek = game.player(THEM).graveyard()[0];
    assert!(
        game.stack().iter().any(|o| matches!(o,
            StackObject::Trigger { source, controller, .. }
                if *source == kozilek && *controller == THEM)),
        "{:?}",
        game.stack()
    );
    resolve(&mut game);
    assert!(game.player(THEM).graveyard().is_empty());
    assert_eq!(game.player(THEM).library().len(), library + 1);
    assert!(game.player(THEM).library().contains(&kozilek));
    assert_eq!(game.shuffled(), shuffled + 1);
    assert_eq!(named(&game, game.player(ME).graveyard(), "Thoughtseize"), 1);
}

/// Grizzly Bears discarded the same way triggers nothing: the event is the
/// card's own going there.
#[test]
fn another_card_put_into_a_graveyard_triggers_no_kozilek() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[
            ("Forest", 40),
            ("Kozilek, Butcher of Truth", 10),
            ("Grizzly Bears", 10),
        ],
        &[("Swamp", 1), ("Thoughtseize", 1)],
        &[("Kozilek, Butcher of Truth", 1), ("Grizzly Bears", 1)],
    );
    thoughtseize_them_for(&mut game, "Grizzly Bears").unwrap();
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert_eq!(
        named(&game, game.player(THEM).graveyard(), "Grizzly Bears"),
        1
    );
}

/// CR 603.6c: Emrakul, the Aeons Torn's "When Emrakul is put into a
/// graveyard from anywhere" triggers as it is discarded, and the engine
/// can't run the card: the game refuses by name, rather than go on as if
/// nothing triggered.
#[test]
fn a_card_the_engine_cant_run_put_into_a_graveyard_where_it_triggers_is_refused() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[("Forest", 50), ("Emrakul, the Aeons Torn", 10)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
        &[("Emrakul, the Aeons Torn", 1)],
    );
    match thoughtseize_them_for(&mut game, "Emrakul, the Aeons Torn") {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Emrakul, the Aeons Torn");
            assert!(refusal.node.contains("going to a graveyard"), "{refusal:?}");
        }
        other => panic!("{other:?}"),
    }
}

/// CR 614.1a: Darksteel Colossus's "If Darksteel Colossus would be put
/// into a graveyard from anywhere, reveal Darksteel Colossus and shuffle it
/// into its owner's library instead" is a replacement the engine can't
/// run: discarded, the game refuses by name, rather than leave it in the
/// graveyard.
#[test]
fn a_card_the_engine_cant_run_whose_going_to_a_graveyard_is_replaced_is_refused() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[("Forest", 50), ("Darksteel Colossus", 10)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
        &[("Darksteel Colossus", 1)],
    );
    match thoughtseize_them_for(&mut game, "Darksteel Colossus") {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Darksteel Colossus");
            assert!(refusal.node.contains("going to a graveyard"), "{refusal:?}");
        }
        other => panic!("{other:?}"),
    }
}

/// CR 701.24a: Kozilek's "its owner shuffles their graveyard into their
/// library" takes every card of that graveyard, not only Kozilek: the
/// Grizzly Bears Thoughtseize discarded a turn before goes too.
#[test]
fn kozilek_shuffles_the_rest_of_its_owners_graveyard_in_with_it() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[
            ("Forest", 40),
            ("Kozilek, Butcher of Truth", 10),
            ("Grizzly Bears", 10),
        ],
        &[("Swamp", 2), ("Thoughtseize", 2)],
        &[("Kozilek, Butcher of Truth", 1), ("Grizzly Bears", 1)],
    );
    thoughtseize_them_for(&mut game, "Grizzly Bears").unwrap();
    let bears = game.player(THEM).graveyard()[0];
    my_next_main(&mut game);
    let library = game.player(THEM).library().len();
    thoughtseize_them_for(&mut game, "Kozilek, Butcher of Truth").unwrap();
    assert_eq!(game.player(THEM).graveyard().len(), 2);
    resolve(&mut game);
    assert!(game.player(THEM).graveyard().is_empty());
    assert_eq!(game.player(THEM).library().len(), library + 2);
    assert!(game.player(THEM).library().contains(&bears));
}

/// Three Forests of mine down, and their Thoughtseize discarding my Genesis
/// on their next turn.
fn genesis_discarded(game: &mut Game) -> CardId {
    play(game, "Forest");
    my_next_main(game);
    play(game, "Forest");
    my_next_main(game);
    play(game, "Forest");
    pass_until(game, THEM, Step::PrecombatMain);
    play_as(game, THEM, "Swamp");
    cast_as(game, THEM, "Thoughtseize", Some(vec![Target::Player(ME)]));
    let Decision::ChooseFromHand { legal, .. } = resolve(game) else {
        panic!("{:?}", game.decision())
    };
    let genesis = *legal
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Genesis")
        .expect("dealt");
    step(game, Answer::Pick(Some(genesis)));
    assert!(game.player(ME).graveyard().contains(&genesis));
    genesis
}

fn genesis_game() -> Game {
    deal_both(
        &[("Forest", 30), ("Genesis", 30)],
        &[("Swamp", 30), ("Thoughtseize", 30)],
        &[("Forest", 3), ("Genesis", 1)],
        &[("Swamp", 1), ("Thoughtseize", 1)],
    )
}

/// CR 113.6b, 603.4, 108.4a: Genesis's "At the beginning of your upkeep,
/// if this creature is in your graveyard, you may pay {2}{G}. If you do,
/// return target creature card from your graveyard to your hand" works
/// from my graveyard, its controller me, its owner: in my hand it does
/// nothing, and discarded it triggers at my upkeep, and paid for, returns
/// itself.
#[test]
fn genesis_in_my_graveyard_returns_a_creature_card_at_my_upkeep() {
    let mut game = genesis_game();
    let genesis = genesis_discarded(&mut game);
    // Its target is chosen as it is put on the stack at my upkeep.
    while !matches!(game.decision(), Decision::Targets { .. }) {
        assert!(game.active() == THEM || game.step_now() == Step::Untap);
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Targets(vec![Target::Card(genesis)]));
    assert_eq!(game.step_now(), Step::Upkeep);
    assert_eq!(game.stack().len(), 1);
    let d = resolve(&mut game);
    let Decision::PayUnless {
        player: ME,
        owed,
        pays_for: true,
        ..
    } = &d
    else {
        panic!("{d:?}")
    };
    assert_eq!(owed.to_string(), "{2}{G}");
    let mut d = d;
    while let Decision::PayUnless { actions, .. } = &d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert!(game.player(ME).hand().contains(&genesis));
    assert!(game.player(ME).graveyard().is_empty());
}

/// CR 118.12: declining to pay, nothing is returned.
#[test]
fn genesis_unpaid_returns_nothing() {
    let mut game = genesis_game();
    let genesis = genesis_discarded(&mut game);
    while !matches!(game.decision(), Decision::Targets { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Targets(vec![Target::Card(genesis)]));
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::PayUnless { .. }), "{d:?}");
    step(&mut game, Answer::Pay(Payment::Cancel));
    assert!(game.player(ME).graveyard().contains(&genesis));
    assert!(!game.player(ME).hand().contains(&genesis));
    assert!(game.stack().is_empty());
}

/// Genesis in my hand at my upkeep triggers nothing: the ability works
/// only from my graveyard (CR 113.6b).
#[test]
fn genesis_in_my_hand_triggers_nothing_at_my_upkeep() {
    let mut game = genesis_game();
    play(&mut game, "Forest");
    pass_until(&mut game, ME, Step::Upkeep);
    assert!(in_hand(&game, ME, "Genesis").is_some());
    assert!(game.stack().is_empty(), "{:?}", game.stack());
}

/// CR 603.4: the intervening "if" is checked again as the trigger
/// resolves: their Cremate exiling Genesis from my graveyard in response,
/// it is no longer there, and the ability does nothing, asking nothing.
#[test]
fn genesis_exiled_in_response_does_nothing() {
    let mut game = deal_both(
        &[("Forest", 30), ("Genesis", 30)],
        &[("Swamp", 30), ("Thoughtseize", 15), ("Cremate", 15)],
        &[("Forest", 3), ("Genesis", 1)],
        &[("Swamp", 2), ("Thoughtseize", 1), ("Cremate", 1)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    cast_as(
        &mut game,
        THEM,
        "Thoughtseize",
        Some(vec![Target::Player(ME)]),
    );
    let Decision::ChooseFromHand { legal, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let genesis = *legal
        .iter()
        .find(|c| game.card(**c).unwrap().name == "Genesis")
        .expect("dealt");
    step(&mut game, Answer::Pick(Some(genesis)));
    while !matches!(game.decision(), Decision::Targets { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Targets(vec![Target::Card(genesis)]));
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Cremate",
        Some(vec![Target::Card(genesis)]),
    );
    resolve(&mut game);
    assert!(game.exile().contains(&genesis));
    assert_eq!(game.stack().len(), 1);
    let d = resolve(&mut game);
    assert!(!matches!(d, Decision::PayUnless { .. }), "{d:?}");
    assert!(game.stack().is_empty());
    assert!(!game.player(ME).hand().contains(&genesis));
}

/// CR 113.6m: a "you may pay {B}. If you do, return this card from your
/// graveyard to your hand" works only from the graveyard, as Squee's
/// unpriced return does: on the battlefield at my upkeep it triggers
/// nothing.
#[test]
fn a_priced_return_from_the_graveyard_doesnt_trigger_on_the_battlefield() {
    let mut game = deal(
        &[("Swamp", 30), ("Priced Squee", 30)],
        &[("Island", 60)],
        &[("Swamp", 1), ("Priced Squee", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Priced Squee", None);
    resolve(&mut game);
    assert!(creature(&game, "Priced Squee").is_some());
    pass_until(&mut game, ME, Step::Upkeep);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
}

/// CR 113.6m: Masked Admirers' "Whenever you cast a creature spell, you
/// may pay {G}{G}. If you do, return this card from your graveyard to your
/// hand" works from the graveyard, where the engine looks for a trigger
/// only as a step begins: the card is refused by name, rather than read as
/// never triggering.
#[test]
fn a_graveyard_trigger_on_a_cast_is_refused() {
    let (refused, _) = Game::reads(&card("Masked Admirers"));
    let refused = refused.expect("refused");
    assert!(
        refused.node.contains("a trigger in a graveyard"),
        "{refused:?}"
    );
}

/// Grizzly Bears with `umbras` Spider Umbras on it, on my third turn, and
/// the opponent's hand of two `theirs`, their lands `land`, one a turn.
fn bears_with_umbras(
    umbras: usize,
    land: &str,
    theirs: &str,
) -> (Game, chancellor_of_the_spires::model::ObjectId) {
    let mut game = deal_both(
        &[("Forest", 30), ("Grizzly Bears", 15), ("Spider Umbra", 15)],
        &[(land, 40), (theirs, 20)],
        &[
            ("Forest", 3),
            ("Grizzly Bears", 1),
            ("Spider Umbra", umbras),
        ],
        &[(land, 3), (theirs, 2)],
    );
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, land);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, land);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    for _ in 0..umbras {
        cast(&mut game, "Spider Umbra", Some(vec![Target::Object(bears)]));
        resolve(&mut game);
    }
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, land);
    (game, bears)
}

/// CR 702.89a, 704.5g: lethal damage would destroy Grizzly Bears, so
/// Spider Umbra's umbra armor destroys the Umbra instead and removes the
/// Bears' damage.
#[test]
fn umbra_armor_saves_a_creature_from_lethal_damage() {
    let (mut game, bears) = bears_with_umbras(1, "Mountain", "Lightning Bolt");
    assert_eq!(pt_of(&game, bears), pt(3, 3));
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    assert!(game.permanents().contains_key(&bears), "the Bears stay");
    assert_eq!(game.permanents()[&bears].damage, 0, "its damage is removed");
    assert_eq!(pt_of(&game, bears), pt(2, 2));
    assert_eq!(named(&game, game.player(ME).graveyard(), "Spider Umbra"), 1);
}

/// CR 702.89a, 701.8a: an instruction destroying the Bears and its Umbra
/// at once still has the Umbra destroyed instead of the Bears.
#[test]
fn umbra_armor_saves_a_creature_destroyed_beside_its_aura() {
    let (mut game, bears) = bears_with_umbras(1, "Plains", "Cheap Vengeance");
    cast_as(&mut game, THEM, "Cheap Vengeance", None);
    resolve(&mut game);
    assert!(game.permanents().contains_key(&bears), "the Bears stay");
    assert_eq!(named(&game, game.player(ME).graveyard(), "Spider Umbra"), 1);
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Grizzly Bears"),
        0
    );
}

/// CR 704.5f: toughness 0 puts the Bears into the graveyard without
/// destroying it, so umbra armor has nothing to replace.
#[test]
fn umbra_armor_doesnt_save_a_creature_with_toughness_0() {
    let (mut game, bears) = bears_with_umbras(1, "Swamp", "Last Gasp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(
        &mut game,
        THEM,
        "Last Gasp",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&bears));
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Grizzly Bears"),
        1
    );
}

/// CR 616.1: two Umbras on the Bears are two replacement effects for its
/// destruction, whose controller chooses one, which the game can't ask.
#[test]
fn two_umbra_armors_on_one_creature_are_refused() {
    let (mut game, _) = bears_with_umbras(2, "Plains", "Cheap Vengeance");
    cast_as(&mut game, THEM, "Cheap Vengeance", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Grizzly Bears");
            assert_eq!(refusal.node, "two umbra armors on one permanent");
        }
        other => panic!("{other:?}"),
    }
}

/// CR 616.1, 704.5g: lethal damage to the Bears with two Umbras is the
/// same choice, refused rather than checked again and again.
#[test]
fn two_umbra_armors_against_lethal_damage_are_refused() {
    let (mut game, bears) = bears_with_umbras(2, "Mountain", "Lightning Bolt");
    assert_eq!(pt_of(&game, bears), pt(4, 4));
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    assert_eq!(game.permanents()[&bears].damage, 3, "not lethal yet");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(bears)]),
    );
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Grizzly Bears");
            assert_eq!(refusal.node, "two umbra armors on one permanent");
        }
        other => panic!("{other:?}"),
    }
}

/// Quicksand's "Target attacking creature without flying gets -1/-2 until
/// end of turn": of Grizzly Bears and Birds of Paradise attacking, only
/// the Bears, without flying, can be its target, and it dies.
#[test]
fn quicksand_targets_only_an_attacking_creature_without_flying() {
    let mut game = deal_both(
        &[
            ("Forest", 30),
            ("Grizzly Bears", 15),
            ("Birds of Paradise", 15),
        ],
        &[("Quicksand", 40)],
        &[
            ("Forest", 2),
            ("Grizzly Bears", 1),
            ("Birds of Paradise", 1),
        ],
        &[("Quicksand", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Birds of Paradise", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Quicksand");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    let birds = creature(&game, "Birds of Paradise").unwrap();
    let quicksand = creature(&game, "Quicksand").unwrap();
    to_attackers(&mut game);
    step(
        &mut game,
        Answer::Attack(vec![(bears, THEM), (birds, THEM)]),
    );
    let activate = loop {
        match game.decision() {
            Decision::Priority {
                player, actions, ..
            } if player == THEM => {
                break actions
                    .iter()
                    .find_map(|a| match a {
                        Action::Activate(x) if x.source == quicksand => Some(*x),
                        _ => None,
                    })
                    .expect("Quicksand's ability is offered");
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    };
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Activate(activate)))
    else {
        panic!("Quicksand targets")
    };
    assert!(slots[0].contains(&Target::Object(bears)));
    assert!(!slots[0].contains(&Target::Object(birds)), "it has flying");
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(bears)]));
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&bears), "1/0, it dies");
    assert!(game.permanents().contains_key(&birds));
}

/// A filter over hexproof, or over a keyword the layers carry unread, is
/// refused by name rather than read as no creature having it.
#[test]
fn a_filter_over_hexproof_or_an_unnamed_keyword_is_refused() {
    for (name, node) in [
        ("Hexproof Snipe", "WithoutKeyword"),
        ("Flash Snipe", "WithKeyword"),
        ("Fresh Glory", "AsLongAs(DidThisTurn)"),
        ("Aimed Quake", "damage to each and Player::"),
        ("Loose Familiar", "of a return to hand of anyone's"),
        ("Double Lair", "of a return to hand of several"),
    ] {
        let (refused, _) = Game::reads(&card(name));
        let refused = refused.unwrap_or_else(|| panic!("{name} refused"));
        assert!(refused.node.contains(node), "{name}: {refused:?}");
    }
}

/// Shardmage's Rescue's "As long as this Aura entered this turn, enchanted
/// creature has hexproof.": the Bears it enchants have hexproof the turn
/// it enters, and lose it as the next turn begins while keeping its
/// "Enchanted creature gets +1/+1." (CR 611.3a, 400.7).
#[test]
fn shardmages_rescue_gives_hexproof_only_the_turn_it_entered() {
    use chancellor_of_the_spires::model::Keyword;
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Plains", 20),
            ("Grizzly Bears", 10),
            ("Shardmage's Rescue", 10),
        ],
        &[("Mountain", 40)],
        &[
            ("Forest", 1),
            ("Plains", 2),
            ("Grizzly Bears", 1),
            ("Shardmage's Rescue", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(
        &mut game,
        "Shardmage's Rescue",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    let chars = &game.characteristics()[&bears];
    assert!(chars.has(Keyword::Hexproof), "it entered this turn");
    assert_eq!(chars.pt, Some(pt(3, 3)));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    let chars = &game.characteristics()[&bears];
    assert!(!chars.has(Keyword::Hexproof), "it entered last turn");
    assert_eq!(chars.pt, Some(pt(3, 3)));
}

/// Fleeting Boon (invented), "As long as this Aura entered this turn,
/// enchanted creature gets +2/+2.", taken by another player a turn after
/// it entered: a change of control isn't a zone change, so it is the
/// same object, which didn't enter this turn (CR 400.7).
#[test]
fn an_aura_taken_later_did_not_enter_this_turn() {
    let mut game = deal_both(
        &[("Forest", 30), ("Grizzly Bears", 15), ("Fleeting Boon", 15)],
        &[("Island", 30), ("Aura Heist", 10)],
        &[("Forest", 2), ("Grizzly Bears", 1), ("Fleeting Boon", 1)],
        &[("Island", 1), ("Aura Heist", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    cast(
        &mut game,
        "Fleeting Boon",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    assert_eq!(pt_of(&game, bears), pt(4, 4), "it entered this turn");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    assert_eq!(pt_of(&game, bears), pt(2, 2));
    let boon = creature(&game, "Fleeting Boon").unwrap();
    play_as(&mut game, THEM, "Island");
    cast_as(
        &mut game,
        THEM,
        "Aura Heist",
        Some(vec![Target::Player(THEM), Target::Object(boon)]),
    );
    resolve(&mut game);
    assert_eq!(game.characteristics()[&boon].controller, THEM);
    assert_eq!(pt_of(&game, bears), pt(2, 2), "its control changed, not it");
}

/// Darigaaz's Caldera's "When this land enters, sacrifice it unless you
/// return a non-Lair land you control to its owner's hand.": the Swamp is
/// the only land it may return, the Caldera being a Lair, and with none
/// it is sacrificed. Returned, the
/// Caldera stays; with the Swamp played again and the second Caldera's
/// return declined, that one is sacrificed (CR 118.12a).
#[test]
fn darigaazs_caldera_returns_a_non_lair_land_or_is_sacrificed() {
    let mut game = deal(
        &[("Swamp", 30), ("Darigaaz's Caldera", 30)],
        &[("Mountain", 60)],
        &[("Swamp", 1), ("Darigaaz's Caldera", 3)],
    );
    let lands = |game: &Game| {
        let mut names: Vec<String> = game
            .permanents()
            .values()
            .filter_map(|p| game.card(p.card).map(|t| t.name.clone()))
            .collect();
        names.sort();
        names
    };
    let until_return = |game: &mut Game| loop {
        match game.decision() {
            Decision::ReturnUnless { legal, count, .. } => break (legal, count),
            Decision::Priority { .. } => {
                step(game, Answer::Act(Action::Pass));
            }
            d => panic!("{d:?}"),
        }
    };
    // With no non-Lair land to return, it can't be paid (CR 118.3).
    play(&mut game, "Darigaaz's Caldera");
    while !game.stack().is_empty() {
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(lands(&game).is_empty());
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let swamp = creature(&game, "Swamp").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Darigaaz's Caldera");
    let (legal, count) = until_return(&mut game);
    assert_eq!((legal, count), (vec![swamp], 1), "the Caldera is a Lair");
    step(&mut game, Answer::ReturnToHand(vec![swamp]));
    assert_eq!(lands(&game), ["Darigaaz's Caldera"]);
    assert!(in_hand(&game, ME, "Swamp").is_some());
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let swamp = creature(&game, "Swamp").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Darigaaz's Caldera");
    let (legal, _) = until_return(&mut game);
    assert_eq!(legal, [swamp]);
    step(&mut game, Answer::ReturnToHand(Vec::new()));
    assert_eq!(lands(&game), ["Darigaaz's Caldera", "Swamp"]);
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Darigaaz's Caldera"),
        2
    );
}

/// Earthquake's "Earthquake deals X damage to each creature without
/// flying and each player.": with X 1, Llanowar Elves dies, Birds of
/// Paradise, with flying, isn't dealt any, and both players lose 1 life,
/// all dealt at once (CR 120.2b, 608.2f, 107.3a).
#[test]
fn earthquake_deals_x_to_each_creature_without_flying_and_each_player() {
    let mut game = deal(
        &[
            ("Forest", 15),
            ("Mountain", 15),
            ("Llanowar Elves", 10),
            ("Birds of Paradise", 10),
            ("Earthquake", 10),
        ],
        &[("Island", 60)],
        &[
            ("Forest", 1),
            ("Mountain", 2),
            ("Llanowar Elves", 1),
            ("Birds of Paradise", 1),
            ("Earthquake", 1),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Llanowar Elves", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Birds of Paradise", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let quake = in_hand(&game, ME, "Earthquake").unwrap();
    cast_x(&mut game, quake, 1, Vec::new());
    resolve(&mut game);
    assert!(creature(&game, "Llanowar Elves").is_none(), "1/1, it dies");
    assert!(creature(&game, "Birds of Paradise").is_some(), "it flies");
    assert_eq!(game.player(ME).life(), 19);
    assert_eq!(game.player(THEM).life(), 19);
}

/// Quake of Spite (invented), "This spell deals 1 damage to each creature
/// and each opponent.": my Llanowar Elves dies with theirs, and only they
/// lose life (CR 102.2, 120.2b, 608.2f).
#[test]
fn a_quake_to_each_opponent_spares_its_controller() {
    let mut game = deal_both(
        &[
            ("Forest", 20),
            ("Mountain", 20),
            ("Llanowar Elves", 10),
            ("Quake of Spite", 10),
        ],
        &[("Forest", 40), ("Llanowar Elves", 20)],
        &[
            ("Forest", 1),
            ("Mountain", 1),
            ("Llanowar Elves", 1),
            ("Quake of Spite", 1),
        ],
        &[("Forest", 1), ("Llanowar Elves", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Llanowar Elves", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Llanowar Elves", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Quake of Spite", None);
    resolve(&mut game);
    assert!(creature(&game, "Llanowar Elves").is_none(), "both die");
    assert_eq!(game.player(ME).life(), 20);
    assert_eq!(game.player(THEM).life(), 19);
}

/// CR 107.3a: Flash of Insight's "Look at the top X cards of your
/// library" looks at as many as the X announced for its mana cost: two at
/// X = 2, and none at X = 0, where "one of them" is none to choose.
#[test]
fn the_top_x_cards_are_as_many_as_the_x_announced() {
    for (x, islands) in [(2, 4), (0, 2)] {
        let mut game = deal(
            &[("Island", 30), ("Flash of Insight", 30)],
            &[("Forest", 60)],
            &[("Island", islands), ("Flash of Insight", 1)],
        );
        for _ in 1..islands {
            play(&mut game, "Island");
            my_next_main(&mut game);
        }
        play(&mut game, "Island");
        let flash = in_hand(&game, ME, "Flash of Insight").unwrap();
        cast_x(&mut game, flash, x, Vec::new());
        let top: Vec<CardId> = game.player(ME).library().iter().take(2).copied().collect();
        let hand = game.player(ME).hand().len();
        match resolve(&mut game) {
            Decision::ChooseAmong { cards, n, .. } => {
                assert_eq!(x, 2, "X = 0 looks at nothing");
                assert_eq!((cards, n), (top.clone(), 1));
                step(&mut game, Answer::Choose(vec![top[1]]));
                assert!(game.player(ME).hand().contains(&top[1]));
            }
            d => {
                assert_eq!(x, 0, "X = 2 looks at two: {d:?}");
                assert_eq!(game.player(ME).hand().len(), hand);
                assert_eq!(
                    game.player(ME)
                        .library()
                        .iter()
                        .take(2)
                        .copied()
                        .collect::<Vec<_>>(),
                    top
                );
            }
        }
    }
}

/// CR 608.2h: Vendetta's "You lose life equal to that creature's
/// toughness" reads the creature it destroyed as it last existed: Wall of
/// Blossoms, a 0/4, costs its caster 4 life, its toughness and not its
/// power.
#[test]
fn a_life_loss_equal_to_a_destroyed_creatures_toughness_reads_it_as_it_last_existed() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Swamp", 20),
            ("Wall of Blossoms", 10),
            ("Vendetta", 10),
        ],
        &[("Island", 60)],
        &[
            ("Forest", 1),
            ("Swamp", 2),
            ("Wall of Blossoms", 1),
            ("Vendetta", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Wall of Blossoms", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let wall = creature(&game, "Wall of Blossoms").expect("the wall");
    let life = game.player(ME).life();
    cast(&mut game, "Vendetta", Some(vec![Target::Object(wall)]));
    resolve(&mut game);
    assert!(creature(&game, "Wall of Blossoms").is_none(), "destroyed");
    assert_eq!(game.player(ME).life(), life - 4);
}

/// Them, with three Islands and Forbid in hand, and me with Grizzly Bears
/// on the stack: Forbid cast targeting it, its buyback announced as
/// `buy`, paid by discarding the first two cards it may, and paid for.
/// Returns the game with Forbid on the stack, and Forbid.
fn forbid_my_bears(me: &[(&str, usize)], wants: &[(&str, usize)], buy: bool) -> (Game, CardId) {
    let mut game = deal_both(
        me,
        &[("Island", 40), ("Forbid", 20)],
        wants,
        &[("Island", 3), ("Forbid", 1)],
    );
    play(&mut game, "Forest");
    for _ in 0..3 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Island");
        my_next_main(&mut game);
        if in_hand(&game, ME, "Island").is_some() {
            play(&mut game, "Island");
        } else {
            play(&mut game, "Forest");
        }
    }
    // Bears paid with a Forest first, so Islands are left for
    // Counterspell.
    let bears = in_hand(&game, ME, "Grizzly Bears").unwrap();
    let mut d = step(&mut game, Answer::Act(Action::Cast(bears)));
    while let Decision::Pay { actions, .. } = d {
        let forest = |a: &&Payment| match a {
            Payment::Mana(m) => game
                .card(game.permanents()[&m.source].card)
                .is_some_and(|t| t.name == "Forest"),
            _ => false,
        };
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(forest))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    let bears = game
        .stack()
        .iter()
        .find_map(|o| match o {
            StackObject::Spell { card, .. } => Some(*card),
            _ => None,
        })
        .unwrap();
    step(&mut game, Answer::Act(Action::Pass));
    let forbid = in_hand(&game, THEM, "Forbid").unwrap();
    let graveyard = game.player(THEM).graveyard().len();
    let d = step(&mut game, Answer::Act(Action::Cast(forbid)));
    let Decision::Buyback { cost, other, .. } = d else {
        panic!("{d:?}")
    };
    // "Buyback—Discard two cards.": no mana, two cards.
    assert_eq!(cost.to_string(), "{0}");
    assert_eq!(
        other.cards.as_ref().map(|c| c.count),
        Some(chancellor_of_the_spires::lower::CardCount::N(2))
    );
    let d = step(&mut game, Answer::Buyback(buy));
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    let mut d = step(&mut game, Answer::Targets(vec![Target::Spell(bears)]));
    let mut paid_cards = false;
    loop {
        d = match d {
            Decision::PayCards { count, legal, .. } => {
                assert_eq!(count, 2);
                assert!(!legal.contains(&forbid));
                paid_cards = true;
                step(&mut game, Answer::Choose(legal[..2].to_vec()))
            }
            Decision::Pay { actions, .. } => {
                let pay = actions
                    .iter()
                    .find(|a| matches!(a, Payment::Spend(_)))
                    .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
                    .copied()
                    .unwrap();
                step(&mut game, Answer::Pay(pay))
            }
            _ => break,
        };
    }
    assert_eq!(paid_cards, buy);
    // The two cards discarded, or none.
    assert_eq!(
        game.player(THEM).graveyard().len() - graveyard,
        if buy { 2 } else { 0 }
    );
    (game, forbid)
}

/// CR 702.27a, 601.2b, 601.2h: Forbid's "Buyback—Discard two cards." is
/// announced as it is cast and paid with it, two cards discarded; bought
/// back, Forbid goes to its owner's hand as it resolves, the spell it
/// countered to the graveyard (CR 701.6a). Not bought back, it goes to
/// the graveyard (CR 608.2n) and nothing is discarded.
#[test]
fn forbid_bought_back_returns_to_its_owners_hand_as_it_resolves() {
    let me = [("Forest", 40), ("Grizzly Bears", 20)];
    let wants = [("Forest", 2), ("Grizzly Bears", 1)];
    for buy in [true, false] {
        let (mut game, forbid) = forbid_my_bears(&me, &wants, buy);
        let bears = named(&game, game.player(ME).graveyard(), "Grizzly Bears");
        resolve(&mut game);
        assert!(game.stack().is_empty());
        assert_eq!(
            named(&game, game.player(ME).graveyard(), "Grizzly Bears"),
            bears + 1
        );
        assert_eq!(game.player(THEM).hand().contains(&forbid), buy);
        assert_eq!(game.player(THEM).graveyard().contains(&forbid), !buy);
    }
}

/// CR 702.27a: a spell bought back goes to its owner's hand only as it
/// resolves; Forbid bought back and countered by Counterspell goes to the
/// graveyard (CR 701.6a), its two cards discarded all the same.
#[test]
fn forbid_bought_back_and_countered_goes_to_the_graveyard() {
    let (mut game, forbid) = forbid_my_bears(
        &[
            ("Forest", 15),
            ("Island", 15),
            ("Grizzly Bears", 15),
            ("Counterspell", 15),
        ],
        &[
            ("Forest", 2),
            ("Island", 2),
            ("Grizzly Bears", 1),
            ("Counterspell", 1),
        ],
        true,
    );
    let graveyard = game.player(THEM).graveyard().len();
    // They pass with Forbid on the stack, and I answer it.
    step(&mut game, Answer::Act(Action::Pass));
    let counter = in_hand(&game, ME, "Counterspell").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(counter)));
    let Decision::Targets { .. } = d else {
        panic!("{d:?}")
    };
    let mut d = step(&mut game, Answer::Targets(vec![Target::Spell(forbid)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert!(game.player(THEM).graveyard().contains(&forbid));
    assert!(!game.player(THEM).hand().contains(&forbid));
    assert_eq!(game.player(THEM).graveyard().len(), graveyard + 1);
}

/// CR 702.27a, 601.2f: Capsize's "Buyback {3}" adds {3} to its cost when
/// announced, and bought back, Capsize returns to my hand as it resolves,
/// the Island it targeted with it.
#[test]
fn capsize_bought_back_costs_three_more_and_returns_to_hand() {
    let mut game = deal(
        &[("Island", 40), ("Capsize", 20)],
        &[("Forest", 60)],
        &[("Island", 5), ("Capsize", 1)],
    );
    play(&mut game, "Island");
    for _ in 0..5 {
        my_next_main(&mut game);
        if in_hand(&game, ME, "Island").is_some() {
            play(&mut game, "Island");
        }
    }
    let island = creature(&game, "Island").unwrap();
    let islands = named(&game, game.player(ME).hand(), "Island");
    let capsize = in_hand(&game, ME, "Capsize").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(capsize)));
    let Decision::Buyback { cost, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(cost.to_string(), "{3}");
    step(&mut game, Answer::Buyback(true));
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(island)]));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(owed.to_string(), "{4}{U}{U}");
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .unwrap();
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert!(game.player(ME).hand().contains(&capsize));
    assert_eq!(named(&game, game.player(ME).hand(), "Island"), islands + 1);
}

/// Sol Ring (mana value 1) and Mind Stone (2) on my battlefield, three
/// Islands, and Repeal in hand.
fn repeal_game() -> (
    Game,
    chancellor_of_the_spires::model::ObjectId,
    chancellor_of_the_spires::model::ObjectId,
) {
    let mut game = deal(
        &[
            ("Island", 30),
            ("Sol Ring", 10),
            ("Mind Stone", 10),
            ("Repeal", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Island", 3),
            ("Sol Ring", 1),
            ("Mind Stone", 1),
            ("Repeal", 1),
        ],
    );
    play(&mut game, "Island");
    cast(&mut game, "Sol Ring", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Mind Stone", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Island");
    let ring = permanent_named(&game, "Sol Ring");
    let stone = permanent_named(&game, "Mind Stone");
    (game, ring, stone)
}

fn permanent_named(game: &Game, name: &str) -> chancellor_of_the_spires::model::ObjectId {
    game.permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == name))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("{name} on the battlefield"))
}

/// CR 107.3a, 601.2b–c, 202.3: Repeal's "Return target nonland permanent
/// with mana value X to its owner's hand" reads the X announced before
/// its targets: X = 1 offers Sol Ring and no other, X = 2 Mind Stone, and
/// neither offers a land; X = 3, which no target has, isn't an answer.
/// Cast at X = 1, Sol Ring returns and a card is drawn.
#[test]
fn repeal_targets_only_a_nonland_permanent_whose_mana_value_is_its_x() {
    let (game, ring, stone) = repeal_game();
    let repeal = in_hand(&game, ME, "Repeal").unwrap();
    for (x, want) in [(1, ring), (2, stone)] {
        let mut g = game.clone();
        let d = step(&mut g, Answer::Act(Action::Cast(repeal)));
        assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
        let Decision::Targets { slots, .. } = step(&mut g, Answer::X(x)) else {
            panic!("{:?}", g.decision())
        };
        assert_eq!(slots, vec![vec![Target::Object(want)]], "X = {x}");
    }
    // CR 601.2: no nonland permanent has mana value 3, so X = 3 can't
    // be announced; X = 1 still can.
    let mut g = game.clone();
    step(&mut g, Answer::Act(Action::Cast(repeal)));
    assert!(g.step(Answer::X(3)).is_err(), "nothing has mana value 3");
    assert!(matches!(g.decision(), Decision::AnnounceX { .. }));
    assert!(matches!(
        step(&mut g, Answer::X(1)),
        Decision::Targets { .. }
    ));

    let mut game = game;
    let hand = game.player(ME).hand().len();
    let owed = cast_x(&mut game, repeal, 1, vec![Target::Object(ring)]);
    assert_eq!((owed.generic, owed.shards.len()), (1, 1), "{{1}}{{U}}");
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&ring));
    assert!(game.permanents().contains_key(&stone));
    assert_eq!(named(&game, game.player(ME).hand(), "Sol Ring"), 1);
    // Repeal left the hand, Sol Ring and a drawn card came in.
    assert_eq!(game.player(ME).hand().len(), hand + 1);
}

/// CR 608.2b, 107.3a, 708.2a: Repeal's target is checked again as it
/// resolves, against the X announced. A face-down Exalted Angel has mana
/// value 0, so Repeal at X = 0 can target it; turned face up in response
/// it has mana value 6, and Repeal, its only target illegal, doesn't
/// resolve: the Angel stays and no card is drawn. Left face down, it
/// returns to my hand.
#[test]
fn repeal_whose_target_no_longer_has_mana_value_x_does_nothing() {
    let mut game = deal(
        &[
            ("Plains", 25),
            ("Island", 15),
            ("Exalted Angel", 10),
            ("Repeal", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 2),
            ("Island", 1),
            ("Exalted Angel", 1),
            ("Repeal", 1),
        ],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let angel = cast_face_down(&mut game, "Exalted Angel");
    resolve(&mut game);
    let id = face_down_of(&game, angel);
    for _ in 0..2 {
        my_next_main(&mut game);
        let land = ["Plains", "Island"]
            .into_iter()
            .find(|l| in_hand(&game, ME, l).is_some())
            .expect("a land drawn");
        play(&mut game, land);
    }
    let repeal = in_hand(&game, ME, "Repeal").unwrap();

    let mut kept = game.clone();
    cast_x(&mut kept, repeal, 0, vec![Target::Object(id)]);
    resolve(&mut kept);
    assert!(!kept.permanents().contains_key(&id));
    assert!(kept.player(ME).hand().contains(&angel));

    let hand = game.player(ME).hand().len();
    cast_x(&mut game, repeal, 0, vec![Target::Object(id)]);
    let d = turn_face_up(&mut game, id);
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert_eq!(game.characteristics()[&id].mana_value, 6);
    resolve(&mut game);
    assert!(game.permanents().contains_key(&id), "the Angel stays");
    assert_eq!(
        game.player(ME).hand().len(),
        hand - 1,
        "Repeal left the hand and drew nothing"
    );
    assert!(game.player(ME).graveyard().contains(&repeal));
}

/// CR 107.3b: a Repeal cast without paying its mana cost has X 0, which
/// the engine doesn't set; its target "with mana value X" is refused by
/// name rather than read as no target.
#[test]
fn a_target_with_mana_value_x_cast_free_is_refused() {
    let mut game = deal(
        &[("Island", 40), ("Suspended Repeal", 20)],
        &[("Swamp", 60)],
        &[("Island", 1), ("Suspended Repeal", 1)],
    );
    play(&mut game, "Island");
    let repeal = in_hand(&game, ME, "Suspended Repeal").unwrap();
    let d = step(&mut game, Answer::Act(Action::Suspend(repeal)));
    pay_all(&mut game, d);
    pass_until(&mut game, THEM, Step::Upkeep);
    for _ in 0..40 {
        match game.decision() {
            Decision::May { card, .. } => {
                assert_eq!(card, repeal);
                break;
            }
            Decision::Discard { count, hand, .. } => {
                step(&mut game, Answer::Discard(hand[..count].to_vec()));
            }
            Decision::Attackers { .. } => {
                step(&mut game, Answer::Attack(vec![]));
            }
            Decision::Blockers { .. } => {
                step(&mut game, Answer::Block(vec![]));
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    }
    match game.step(Answer::May(true)) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(refusal.node, "a target with mana value X no cost set");
        }
        other => panic!("{other:?}"),
    }
}

/// CR 107.3a, 602.2b: an activated ability's "target nonland permanent
/// with mana value X" reads the X announced for its activation cost: at
/// X = 1 Sol Ring is its only target, the Engine itself (mana value 0)
/// isn't, and Sol Ring returns to my hand.
#[test]
fn an_ability_with_x_in_its_cost_targets_a_permanent_of_mana_value_x() {
    let mut game = deal(
        &[("Island", 20), ("Sol Ring", 20), ("Repeal Engine", 20)],
        &[("Forest", 60)],
        &[("Island", 2), ("Sol Ring", 1), ("Repeal Engine", 1)],
    );
    play(&mut game, "Island");
    cast(&mut game, "Sol Ring", None);
    resolve(&mut game);
    cast(&mut game, "Repeal Engine", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Island");
    let ring = permanent_named(&game, "Sol Ring");
    let engine = permanent_named(&game, "Repeal Engine");
    let d = activate(&mut game, engine);
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    assert!(game.step(Answer::X(2)).is_err(), "nothing has mana value 2");
    let Decision::Targets { slots, .. } = step(&mut game, Answer::X(1)) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots, vec![vec![Target::Object(ring)]]);
    let rings = named(&game, game.player(ME).hand(), "Sol Ring");
    let d = step(&mut game, Answer::Targets(vec![Target::Object(ring)]));
    pay_all(&mut game, d);
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&ring));
    assert_eq!(named(&game, game.player(ME).hand(), "Sol Ring"), rings + 1);
}

/// A trigger has no cost to set an X (CR 107.3a), so its "target
/// nonland permanent with mana value X" is refused by name, not read as
/// any X.
#[test]
fn a_trigger_targeting_a_permanent_with_mana_value_x_is_refused() {
    let (refused, _) = Game::reads(&card("Trigger Repealer"));
    let refused = refused.expect("refused");
    assert!(
        refused
            .node
            .contains("a target with mana value X no cost sets"),
        "{refused:?}"
    );
}

/// CR 608.2b, 107.3a: an ability's target is checked again as it
/// resolves against the X announced for its cost: Repeal Engine at X = 0
/// on a face-down Exalted Angel (mana value 0, CR 708.2a, 202.3a) does
/// nothing once the Angel is turned face up in response, a mana value 6.
#[test]
fn an_ability_whose_target_no_longer_has_mana_value_x_does_nothing() {
    let mut game = deal(
        &[
            ("Plains", 25),
            ("Island", 15),
            ("Exalted Angel", 10),
            ("Repeal Engine", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Plains", 2),
            ("Island", 1),
            ("Exalted Angel", 1),
            ("Repeal Engine", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Repeal Engine", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Island");
    let angel = cast_face_down(&mut game, "Exalted Angel");
    resolve(&mut game);
    let id = face_down_of(&game, angel);
    my_next_main(&mut game);
    let land = ["Plains", "Island"]
        .into_iter()
        .find(|l| in_hand(&game, ME, l).is_some())
        .expect("a land drawn");
    play(&mut game, land);
    let engine = permanent_named(&game, "Repeal Engine");

    let activated = |game: &mut Game| {
        let d = activate(game, engine);
        assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
        let Decision::Targets { slots, .. } = step(game, Answer::X(0)) else {
            panic!("{:?}", game.decision())
        };
        assert!(slots[0].contains(&Target::Object(id)), "{slots:?}");
        let d = step(game, Answer::Targets(vec![Target::Object(id)]));
        pay_all(game, d);
    };
    let mut kept = game.clone();
    activated(&mut kept);
    resolve(&mut kept);
    assert!(kept.player(ME).hand().contains(&angel), "left face down");

    activated(&mut game);
    let d = turn_face_up(&mut game, id);
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert_eq!(game.characteristics()[&id].mana_value, 6);
    resolve(&mut game);
    assert!(game.permanents().contains_key(&id), "the Angel stays");
}

/// CR 105.2c, 111.3: Whirler Rogue's "create two 1/1 colorless Thopter
/// artifact creature tokens with flying" makes two colorless artifact
/// creatures, Thopters with flying.
#[test]
fn whirler_rogue_makes_two_colorless_thopters() {
    let mut game = deal(
        &[("Island", 40), ("Whirler Rogue", 20)],
        &[("Forest", 60)],
        &[("Island", 4), ("Whirler Rogue", 1)],
    );
    play(&mut game, "Island");
    for _ in 0..3 {
        my_next_main(&mut game);
        play(&mut game, "Island");
    }
    cast(&mut game, "Whirler Rogue", None);
    resolve(&mut game);
    resolve(&mut game);
    let thopters: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Thopter Token"))
        .map(|(id, _)| game.characteristics()[id].clone())
        .collect();
    assert_eq!(thopters.len(), 2);
    for t in thopters {
        assert!(t.colors.is_empty(), "colorless: {:?}", t.colors);
        assert!(t.is(CardType::Artifact) && t.is(CardType::Creature));
        assert!(t.has(chancellor_of_the_spires::model::Keyword::Flying));
        assert_eq!(t.pt, Some(pt(1, 1)));
    }
}

/// CR 105.2c: a colorless object has no color, so a token said to be
/// white and colorless is refused by name rather than made either.
#[test]
fn a_token_both_colored_and_colorless_is_refused() {
    let (refused, _) = Game::reads(&card("Two-Toned Maker"));
    let refused = refused.expect("refused");
    assert_eq!(refused.node, "Colorless", "{refused:?}");
}

/// CR 614.1a, 700.4: Magma Spray's "If that creature would die this turn,
/// exile it instead" puts the creature it kills into exile, not its
/// owner's graveyard, so it never dies: Festering Goblin's "When this
/// creature dies, target creature gets -1/-1 until end of turn." doesn't
/// trigger (CR 603.2), and the Birds it would target stay.
#[test]
fn magma_spray_exiles_the_creature_it_kills() {
    let mut game = deal(
        &[
            ("Forest", 5),
            ("Swamp", 5),
            ("Mountain", 20),
            ("Birds of Paradise", 5),
            ("Festering Goblin", 5),
            ("Magma Spray", 20),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 1),
            ("Swamp", 1),
            ("Mountain", 1),
            ("Birds of Paradise", 1),
            ("Festering Goblin", 1),
            ("Magma Spray", 1),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Birds of Paradise", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Festering Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Festering Goblin").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Magma Spray", Some(vec![Target::Object(goblin)]));
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::Priority { .. }), "{d:?}");
    assert!(game.stack().is_empty());
    assert!(creature(&game, "Festering Goblin").is_none());
    assert!(creature(&game, "Birds of Paradise").is_some());
    assert_eq!(named(&game, game.exile(), "Festering Goblin"), 1);
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Festering Goblin"),
        0
    );
    assert_eq!(named(&game, game.player(ME).graveyard(), "Magma Spray"), 1);
}

/// Magma Spray's replacement waits all turn on the one creature it hit (a
/// 0/3 Caryatid, which 2 damage doesn't kill): dying to a Bolt later that
/// turn, it is exiled. Another creature dying that turn goes to the
/// graveyard, and so does the Caryatid dying the next turn, the effect
/// having ended in cleanup (CR 514.2).
#[test]
fn magma_sprays_exile_waits_the_turn_on_its_one_creature() {
    let mut game = deal(
        &[
            ("Forest", 10),
            ("Mountain", 20),
            ("Birds of Paradise", 5),
            ("Sylvan Caryatid", 5),
            ("Magma Spray", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Forest", 1),
            ("Mountain", 2),
            ("Birds of Paradise", 1),
            ("Sylvan Caryatid", 1),
            ("Magma Spray", 1),
            ("Lightning Bolt", 1),
        ],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Birds of Paradise", None);
    resolve(&mut game);
    let birds = creature(&game, "Birds of Paradise").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Sylvan Caryatid", None);
    resolve(&mut game);
    let caryatid = creature(&game, "Sylvan Caryatid").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Magma Spray",
        Some(vec![Target::Object(caryatid)]),
    );
    resolve(&mut game);
    assert_eq!(creature(&game, "Sylvan Caryatid"), Some(caryatid));

    let mut later = game.clone();
    cast(
        &mut later,
        "Lightning Bolt",
        Some(vec![Target::Object(caryatid)]),
    );
    resolve(&mut later);
    assert!(creature(&later, "Sylvan Caryatid").is_none());
    assert_eq!(named(&later, later.exile(), "Sylvan Caryatid"), 1);
    assert_eq!(
        named(&later, later.player(ME).graveyard(), "Sylvan Caryatid"),
        0
    );

    let mut other = game.clone();
    cast(
        &mut other,
        "Lightning Bolt",
        Some(vec![Target::Object(birds)]),
    );
    resolve(&mut other);
    assert!(creature(&other, "Birds of Paradise").is_none());
    assert_eq!(
        named(&other, other.player(ME).graveyard(), "Birds of Paradise"),
        1
    );
    assert_eq!(named(&other, other.exile(), "Birds of Paradise"), 0);

    my_next_main(&mut game);
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(caryatid)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Sylvan Caryatid").is_none());
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Sylvan Caryatid"),
        1
    );
    assert_eq!(named(&game, game.exile(), "Sylvan Caryatid"), 0);
}

/// Magma Spray's replacement reads "that creature or planeswalker" too
/// (Scorching Dragonfire), and refuses by name a death replaced by
/// anything but exile.
#[test]
fn a_death_this_turn_is_replaced_only_by_exile() {
    let (refused, _) = Game::reads(&card("Scorching Dragonfire"));
    assert!(refused.is_none(), "{refused:?}");
    // "If a creature dealt damage this way would die this turn" (Pillar
    // of Flame) names a creature other than one bound object named again
    // by its types.
    let (refused, _) = Game::reads(&card("Pillar of Flame"));
    let r = refused.expect("refused");
    assert!(
        r.node
            .contains("a death replaced of other than that one creature"),
        "{r:?}"
    );
    let (refused, _) = Game::reads(&card("Spray To Hand Test"));
    let r = refused.expect("refused");
    assert!(
        r.node
            .contains("a death this turn replaced by other than exile"),
        "{r:?}"
    );
}

/// CR 701.17a, 400.3: "Target player mills three cards." puts the top
/// three of that player's library into their own graveyard, in order, and
/// the caster's library is untouched.
#[test]
fn a_target_player_mills_the_top_of_their_library() {
    let mut game = deal(
        &[("Mountain", 40), ("Mill Target Test", 20)],
        &[("Forest", 60)],
        &[("Mountain", 1), ("Mill Target Test", 1)],
    );
    play(&mut game, "Mountain");
    let top: Vec<CardId> = game
        .player(THEM)
        .library()
        .iter()
        .take(3)
        .copied()
        .collect();
    let mine = game.player(ME).library().len();
    cast(
        &mut game,
        "Mill Target Test",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    let graveyard: Vec<CardId> = game.player(THEM).graveyard().iter().copied().collect();
    assert_eq!(graveyard, top);
    assert_eq!(game.milled().iter().copied().collect::<Vec<_>>(), top);
    assert_eq!(game.player(ME).library().len(), mine);
    assert!(game.player(THEM).library().iter().all(|c| !top.contains(c)));
}

/// Ainok Wayfarer's "mill three cards. You may put a land card from among
/// them into your hand.": the milled cards are what follows reads, which
/// the engine doesn't bind yet, refused by name.
#[test]
fn cards_milled_that_a_later_instruction_reads_are_refused() {
    let (refused, _) = Game::reads(&card("Ainok Wayfarer"));
    let r = refused.expect("refused");
    assert!(
        r.node
            .contains("cards milled that a later instruction reads"),
        "{r:?}"
    );
}

/// Mill three of their Forests, then reach a third land of mine: what
/// Gaea's Blessing's tests begin from.
fn blessing_after_their_mill() -> (Game, Vec<CardId>) {
    let mut game = deal(
        &[
            ("Mountain", 20),
            ("Forest", 20),
            ("Mill Target Test", 10),
            ("Gaea's Blessing", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 1),
            ("Forest", 2),
            ("Mill Target Test", 1),
            ("Gaea's Blessing", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Mill Target Test",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    let milled: Vec<CardId> = game.player(THEM).graveyard().iter().copied().collect();
    assert_eq!(milled.len(), 3);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    (game, milled)
}

/// CR 701.24a, 601.2c: Gaea's Blessing's "Target player shuffles up to
/// three target cards from their graveyard into their library." takes the
/// cards targeted from that player's graveyard into their library, an
/// empty "up to" slot taking none, and "Draw a card." draws for its
/// caster. Gaea's Blessing itself goes to my graveyard from the stack,
/// not my library, so its "When this card is put into your graveyard from
/// your library" doesn't trigger.
#[test]
fn gaeas_blessing_shuffles_the_cards_targeted_into_their_library() {
    let (mut game, milled) = blessing_after_their_mill();
    let library = game.player(THEM).library().len();
    let hand = game.player(ME).hand().len();
    cast(
        &mut game,
        "Gaea's Blessing",
        Some(vec![
            Target::Player(THEM),
            Target::Card(milled[0]),
            Target::Card(milled[2]),
            Target::Nothing,
        ]),
    );
    resolve(&mut game);
    // Their graveyard holds their cleanup's discards beside the mill.
    let graveyard = game.player(THEM).graveyard();
    assert!(graveyard.contains(&milled[1]));
    assert!(!graveyard.contains(&milled[0]) && !graveyard.contains(&milled[2]));
    assert_eq!(game.player(THEM).library().len(), library + 2);
    assert!(game.player(THEM).library().contains(&milled[0]));
    assert!(game.player(THEM).library().contains(&milled[2]));
    // Gaea's Blessing left my hand and drew one.
    assert_eq!(game.player(ME).hand().len(), hand);
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Gaea's Blessing"),
        1
    );
    assert!(game.stack().is_empty());
}

/// CR 601.2c: a card "from their graveyard" is in the graveyard of the
/// player targeted, and one word "target" can't take a card twice.
#[test]
fn gaeas_blessing_targets_only_distinct_cards_of_the_player_targeted() {
    let (mut game, milled) = blessing_after_their_mill();
    let blessing = in_hand(&game, ME, "Gaea's Blessing").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(blessing)));
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(slots.len(), 4);
    let mine = vec![
        Target::Player(ME),
        Target::Card(milled[0]),
        Target::Nothing,
        Target::Nothing,
    ];
    assert!(matches!(
        game.step(Answer::Targets(mine)),
        Err(Rejected::Illegal(_))
    ));
    let twice = vec![
        Target::Player(THEM),
        Target::Card(milled[0]),
        Target::Card(milled[0]),
        Target::Nothing,
    ];
    assert!(matches!(
        game.step(Answer::Targets(twice)),
        Err(Rejected::Illegal(_))
    ));
}

/// Gaea's Blessing's "When this card is put into your graveyard from your
/// library, shuffle your graveyard into your library." triggers on its
/// being milled, and shuffles every card of my graveyard into my library.
#[test]
fn gaeas_blessing_milled_shuffles_my_graveyard_into_my_library() {
    let me = [
        ("Mountain", 30),
        ("Mill Target Test", 10),
        ("Gaea's Blessing", 20),
    ];
    let mut game = (0..500)
        .map(|seed| {
            let mut g = Game::start(Setup {
                format: Format::Constructed,
                decks: vec![deck(&me), deck(&[("Forest", 60)])],
                mulligans: false,
                seed,
            })
            .unwrap();
            pass_until(&mut g, ME, Step::PrecombatMain);
            g
        })
        .find(|g| {
            let top: imbl::Vector<CardId> =
                g.player(ME).library().iter().take(3).copied().collect();
            named(g, g.player(ME).hand(), "Mountain") >= 1
                && named(g, g.player(ME).hand(), "Mill Target Test") >= 1
                && named(g, &top, "Gaea's Blessing") >= 1
        })
        .expect("a seed with Gaea's Blessing among my top three cards");
    play(&mut game, "Mountain");
    let library = game.player(ME).library().len();
    cast(
        &mut game,
        "Mill Target Test",
        Some(vec![Target::Player(ME)]),
    );
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "the trigger");
    resolve(&mut game);
    // Mill Target Test went from the stack, and the three milled, all
    // shuffled in.
    assert!(game.player(ME).graveyard().is_empty());
    assert_eq!(game.player(ME).library().len(), library + 1);
}

/// "Target player shuffles three target cards from their graveyard into
/// their library": whether three of that one player's cards can be chosen
/// is no one slot's legal list (CR 601.2c, 603.3d), refused by name.
#[test]
fn exactly_some_target_cards_from_a_target_players_graveyard_are_refused() {
    let (refused, _) = Game::reads(&card("Shuffle Exactly Test"));
    let r = refused.expect("refused");
    assert!(
        r.node
            .contains("exactly some target cards from a target player's graveyard"),
        "{r:?}"
    );
}

/// Equip `sword` to `to`, paying with the first payment found.
fn equip_to(
    game: &mut Game,
    sword: chancellor_of_the_spires::model::ObjectId,
    to: chancellor_of_the_spires::model::ObjectId,
) {
    let [equip] = equips(game, sword)[..] else {
        panic!("equip is offered")
    };
    let mut d = step(game, Answer::Act(Action::Activate(equip)));
    if matches!(d, Decision::Targets { .. }) {
        d = step(game, Answer::Targets(vec![Target::Object(to)]));
    }
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        d = step(game, Answer::Pay(pay));
    }
    resolve(game);
    assert_eq!(game.attached_to(sword), Some(to));
}

/// Two Grizzly Bears of mine, one wearing `sword`, both able to attack.
fn two_bears_one_with(
    sword_name: &str,
) -> (
    Game,
    chancellor_of_the_spires::model::ObjectId,
    chancellor_of_the_spires::model::ObjectId,
) {
    let mut game = deal(
        &[("Forest", 30), ("Grizzly Bears", 15), (sword_name, 15)],
        &[("Forest", 60)],
        &[("Forest", 4), ("Grizzly Bears", 2), (sword_name, 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, sword_name, None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let worn = creature(&game, "Grizzly Bears").unwrap();
    let sword = creature(&game, sword_name).unwrap();
    equip_to(&mut game, sword, worn);
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bare = game
        .permanents()
        .iter()
        .map(|(id, _)| *id)
        .find(|id| {
            *id != worn
                && game
                    .card(game.permanents()[id].card)
                    .is_some_and(|t| t.name == "Grizzly Bears")
        })
        .unwrap();
    my_next_main(&mut game);
    (game, worn, bare)
}

/// CR 510.2, 603.10: Sword of Fire and Ice's "Whenever equipped creature
/// deals combat damage to a player, this Equipment deals 2 damage to any
/// target and you draw a card." triggers once for the creature it is
/// attached to, never for the other attacker beside it, and its damage
/// and draw follow.
#[test]
fn sword_of_fire_and_ice_triggers_on_its_equipped_creature_alone() {
    let (mut game, worn, bare) = two_bears_one_with("Sword of Fire and Ice");
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(worn, THEM), (bare, THEM)]));
    let hand = game.player(ME).hand().len();
    let mut triggers = 0;
    while game.step_now() <= Step::EndOfCombat {
        match game.decision() {
            Decision::Blockers { .. } => {
                step(&mut game, Answer::Block(vec![]));
            }
            Decision::Targets { .. } => {
                triggers += 1;
                step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    }
    assert_eq!(triggers, 1);
    // Bears with the Sword's +2/+2 deal 4, the bare one 2, the Sword 2.
    assert_eq!(game.player(THEM).life(), 20 - 4 - 2 - 2);
    assert_eq!(game.player(ME).hand().len(), hand + 1);
}

/// CR 115.6: Sword of Light and Shadow's "you gain 3 life and you may
/// return up to one target creature card from your graveyard to your
/// hand" with no target chosen gains the life and returns nothing.
#[test]
fn sword_of_light_and_shadow_may_return_no_card() {
    let (mut game, worn, _) = two_bears_one_with("Sword of Light and Shadow");
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(worn, THEM)]));
    let hand = game.player(ME).hand().len();
    let mut chose = None;
    while game.step_now() <= Step::EndOfCombat {
        match game.decision() {
            Decision::Blockers { .. } => {
                step(&mut game, Answer::Block(vec![]));
            }
            Decision::Targets { slots, .. } => {
                chose = Some(slots.clone());
                step(&mut game, Answer::Targets(vec![Target::Nothing]));
            }
            Decision::May { .. } => {
                step(&mut game, Answer::May(true));
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    }
    assert_eq!(
        chose,
        Some(vec![vec![Target::Nothing]]),
        "no creature card in my graveyard"
    );
    assert_eq!(game.player(ME).life(), 23);
    assert_eq!(game.player(ME).hand().len(), hand);
    assert_eq!(game.player(THEM).life(), 16);
}

/// CR 701.23a, 110.4a, 202.3: Ramosian Sergeant's "Search your library for
/// a Rebel permanent card with mana value 2 or less" offers Amrou Scout
/// (a Rebel creature of mana value 2) and no other card: not Ramosian
/// Captain, a Rebel of mana value 3; not Grizzly Bears, no Rebel; not a
/// kindred Rebel sorcery, no permanent card. The Scout enters.
#[test]
fn a_search_for_a_rebel_permanent_card_finds_only_what_it_describes() {
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Amrou Scout", 10),
            ("Ramosian Captain", 10),
            ("Grizzly Bears", 10),
            ("Rebel Uprising", 9),
            ("Rebel Beacon", 1),
        ],
        &[("Forest", 60)],
        &[("Rebel Beacon", 1)],
    );
    cast(&mut game, "Rebel Beacon", None);
    resolve(&mut game);
    let beacon = permanent_named(&game, "Rebel Beacon");
    let d = activate(&mut game, beacon);
    let d = match d {
        Decision::Search { .. } => d,
        d => {
            pay_all(&mut game, d);
            resolve(&mut game)
        }
    };
    let Decision::Search { known, .. } = d else {
        panic!("{:?}", game.decision())
    };
    let names: std::collections::BTreeSet<String> = known
        .iter()
        .map(|c| game.card(*c).unwrap().name.clone())
        .collect();
    assert_eq!(
        names,
        std::collections::BTreeSet::from(["Amrou Scout".to_string()]),
    );
    step(&mut game, Answer::Find(Found::Card(known[0])));
    permanent_named(&game, "Amrou Scout");
}

/// CR 102.2, 604.2, 613.1f: Syr Ginger's "~ has trample, hexproof, and
/// haste as long as an opponent controls a planeswalker", read as Envious
/// Brute's "as long as an opponent controls an artifact": my own Sol Ring
/// gives it nothing, and it has haste once theirs is on the battlefield.
#[test]
fn as_long_as_an_opponent_controls_counts_only_their_permanents() {
    use chancellor_of_the_spires::model::Keyword;
    let mut game = deal_both(
        &[("Mountain", 30), ("Envious Brute", 15), ("Sol Ring", 15)],
        &[("Mountain", 40), ("Sol Ring", 20)],
        &[("Mountain", 2), ("Envious Brute", 1), ("Sol Ring", 1)],
        &[("Mountain", 1), ("Sol Ring", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Envious Brute", None);
    resolve(&mut game);
    let brute = creature(&game, "Envious Brute").unwrap();
    assert!(!game.characteristics()[&brute].has(Keyword::Haste));
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Sol Ring", None);
    resolve(&mut game);
    assert!(
        !game.characteristics()[&brute].has(Keyword::Haste),
        "my own artifact"
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Sol Ring", None);
    resolve(&mut game);
    assert!(game.characteristics()[&brute].has(Keyword::Haste));
}

/// Syr Ginger's own static is read, not refused.
#[test]
fn syr_ginger_reads_as_long_as_an_opponent_controls_a_planeswalker() {
    let (refused, _) = Game::reads(&card("Syr Ginger, the Meal Ender"));
    assert_eq!(refused, None);
}

/// CR 303.4f: an Aura a search puts onto the battlefield is attached as it
/// enters, to what its controller chooses, which the engine doesn't ask:
/// Holy Strength found by "an enchantment card with mana value 3 or less"
/// is refused by name, not left on the battlefield attached to nothing.
#[test]
fn an_aura_a_search_puts_onto_the_battlefield_is_refused() {
    let mut game = deal(
        &[("Plains", 40), ("Holy Strength", 19), ("Aura Beacon", 1)],
        &[("Forest", 60)],
        &[("Aura Beacon", 1)],
    );
    cast(&mut game, "Aura Beacon", None);
    resolve(&mut game);
    let beacon = permanent_named(&game, "Aura Beacon");
    let d = activate(&mut game, beacon);
    let d = match d {
        Decision::Search { .. } => d,
        d => {
            pay_all(&mut game, d);
            resolve(&mut game)
        }
    };
    let Decision::Search { known, .. } = d else {
        panic!("{:?}", game.decision())
    };
    let aura = *known
        .iter()
        .find(|c| game.card(**c).is_some_and(|t| t.name == "Holy Strength"))
        .expect("an enchantment card of mana value 1");
    match game.step(Answer::Find(Found::Card(aura))) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Holy Strength");
            assert_eq!(refusal.node, "ToBattlefield of an Aura");
        }
        other => panic!("{other:?}"),
    }
}

/// "Exile a card with flying from your hand": the cost is a card by more
/// than its types, which the engine doesn't read, so it refuses rather
/// than take any card.
#[test]
fn an_exile_from_hand_by_an_unread_quality_is_refused() {
    let (refused, _) = Game::reads(&card("Feathered Pitch"));
    assert!(refused.is_some(), "read as any card");
}

/// CR 700.4, 603.10a: Syr Ginger's "Whenever another artifact you control
/// is put into a graveyard from the battlefield, put a +1/+1 counter on ~
/// and scry 1" triggers on Mind Stone, no creature, sacrificed for its
/// card; Grave Watcher's "Whenever another creature dies" doesn't.
#[test]
fn syr_ginger_grows_when_a_noncreature_artifact_is_put_into_a_graveyard() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Mind Stone", 14),
            ("Grave Watcher", 2),
            ("Syr Ginger, the Meal Ender", 14),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 3),
            ("Mind Stone", 1),
            ("Grave Watcher", 1),
            ("Syr Ginger, the Meal Ender", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Grave Watcher", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Mind Stone", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Syr Ginger, the Meal Ender", None);
    resolve(&mut game);
    let ginger = creature(&game, "Syr Ginger, the Meal Ender").unwrap();
    assert_eq!(game.characteristics()[&ginger].pt, Some(pt(3, 1)));
    let stone = permanent_named(&game, "Mind Stone");
    let d = activate(&mut game, stone);
    pay_all(&mut game, d);
    assert!(!game.permanents().contains_key(&stone), "sacrificed");
    assert_eq!(
        game.stack().len(),
        2,
        "Mind Stone's draw and Ginger's trigger"
    );
    let Decision::Scry { cards, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(game.characteristics()[&ginger].pt, Some(pt(4, 2)));
    step(
        &mut game,
        Answer::Scry {
            top: cards.clone(),
            bottom: vec![],
        },
    );
    assert!(game.stack().len() <= 1, "Mind Stone's draw, if waiting");
}

/// "As long as an opponent controls a creature with power 4 or greater":
/// power is set by the layers the condition is read among, so it refuses,
/// as "as long as you control" over power does.
#[test]
fn as_long_as_an_opponent_controls_by_power_is_refused() {
    let (refused, _) = Game::reads(&card("Envious Giant"));
    assert_eq!(
        refused.map(|r| r.node),
        Some("a static's condition over power".to_string())
    );
}

/// Two Dark Rituals in my graveyard and three Swamps on the battlefield,
/// Skeletal Scrying in hand.
fn scrying_over_two_rituals() -> Game {
    let mut game = deal(
        &[("Swamp", 40), ("Dark Ritual", 10), ("Skeletal Scrying", 10)],
        &[("Island", 60)],
        &[("Swamp", 3), ("Dark Ritual", 2), ("Skeletal Scrying", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Dark Ritual", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    cast(&mut game, "Dark Ritual", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    assert_eq!(named(&game, game.player(ME).graveyard(), "Dark Ritual"), 2);
    game
}

/// CR 601.2b, 601.2h, 107.3a: Skeletal Scrying's "As an additional cost
/// to cast this spell, exile X cards from your graveyard." exiles as many
/// cards as the X announced, two for {2}{B}, and "You draw X cards and you
/// lose X life." draws two and loses two.
#[test]
fn skeletal_scrying_exiles_x_cards_from_the_graveyard_and_draws_x() {
    let mut game = scrying_over_two_rituals();
    let scrying = in_hand(&game, ME, "Skeletal Scrying").unwrap();
    let rituals: Vec<CardId> = game.player(ME).graveyard().iter().copied().collect();
    let life = game.player(ME).life();
    let d = step(&mut game, Answer::Act(Action::Cast(scrying)));
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    let d = step(&mut game, Answer::X(2));
    let d = pay_all(&mut game, d);
    let Decision::PayCards {
        count, legal, how, ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert_eq!(
        how,
        chancellor_of_the_spires::lower::PaidWith::ExileFromGraveyard
    );
    assert_eq!(count, 2);
    assert_eq!(legal.len(), 2);
    assert!(
        game.step(Answer::Choose(vec![rituals[0]])).is_err(),
        "X is 2"
    );
    step(&mut game, Answer::Choose(rituals.clone()));
    assert!(rituals.iter().all(|r| game.exile().contains(r)));
    let hand = game.player(ME).hand().len();
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand + 2);
    assert_eq!(game.player(ME).life(), life - 2);
}

/// CR 601.2h, 733.1: an X more than the graveyard's cards can't be paid,
/// a cast the engine doesn't undo, so it refuses by name as the cards are
/// to be paid, after the mana (CR 601.2g); an X it can pay is asked for.
#[test]
fn skeletal_scrying_refuses_more_x_than_its_graveyard_pays() {
    let mut game = deal(
        &[("Swamp", 40), ("Dark Ritual", 10), ("Skeletal Scrying", 10)],
        &[("Island", 60)],
        &[("Swamp", 3), ("Dark Ritual", 1), ("Skeletal Scrying", 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, "Dark Ritual", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let scrying = in_hand(&game, ME, "Skeletal Scrying").unwrap();
    let before = game.clone();
    step(&mut game, Answer::Act(Action::Cast(scrying)));
    let mut d = step(&mut game, Answer::X(2));
    let refused = loop {
        let Decision::Pay { actions, .. } = &d else {
            panic!("{d:?}")
        };
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .copied()
            .expect("a way to pay");
        match game.step(Answer::Pay(pay)) {
            Ok(next) => d = next,
            Err(e) => break e,
        }
    };
    match refused {
        Rejected::Refused { card, refusal } => {
            assert_eq!(card, "Skeletal Scrying");
            assert_eq!(refusal.node, "a cost of more cards than there are");
        }
        r => panic!("{r:?}"),
    }
    let mut game = before;
    step(&mut game, Answer::Act(Action::Cast(scrying)));
    let d = step(&mut game, Answer::X(1));
    let d = pay_all(&mut game, d);
    let Decision::PayCards { count, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(count, 1);
}

/// CR 107.3a: Harvest Pyre's "exile X cards from your graveyard" has no
/// {X} in its mana cost to announce it with, which the engine does only
/// for one, so it is refused; Flash of Insight's flashback "Exile X blue
/// cards from your graveyard" is left dormant, an X the engine announces
/// only for the mana cost.
#[test]
fn an_x_of_cards_without_an_x_in_the_mana_cost_is_refused() {
    let game = deal(
        &[
            ("Mountain", 30),
            ("Harvest Pyre", 15),
            ("Flash of Insight", 15),
        ],
        &[("Island", 60)],
        &[("Harvest Pyre", 1), ("Flash of Insight", 1)],
    );
    let pyre = in_hand(&game, ME, "Harvest Pyre").unwrap();
    assert_eq!(
        game.refusal(pyre).expect("refused").node,
        "an additional cost of X cards with no X in the mana cost"
    );
    let flash = in_hand(&game, ME, "Flash of Insight").unwrap();
    assert!(game.refusal(flash).is_none());
    assert!(
        Game::dormant_of(game.card(flash).unwrap())
            .iter()
            .any(|d| d.contains("a cost of X cards beside the mana cost's")),
        "{:?}",
        Game::dormant_of(game.card(flash).unwrap())
    );
}

/// CR 601.2h: Stitched Drake's "As an additional cost to cast this spell,
/// exile a creature card from your graveyard." Over a Lightning Bolt alone
/// it isn't offered; once Raging Goblin has died it is, and the cost
/// takes the Goblin, never the Bolt.
#[test]
fn stitched_drake_exiles_a_creature_card_from_the_graveyard() {
    let mut game = deal(
        &[
            ("Island", 20),
            ("Mountain", 20),
            ("Raging Goblin", 5),
            ("Lightning Bolt", 5),
            ("Stitched Drake", 10),
        ],
        &[("Swamp", 60)],
        &[
            ("Mountain", 1),
            ("Island", 2),
            ("Raging Goblin", 1),
            ("Lightning Bolt", 2),
            ("Stitched Drake", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Island");
    let drake = in_hand(&game, ME, "Stitched Drake").unwrap();
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Lightning Bolt"),
        1
    );
    assert!(
        !offered_cast(&game, drake),
        "no creature card in the graveyard"
    );
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(goblin)]),
    );
    resolve(&mut game);
    let dead = game
        .player(ME)
        .graveyard()
        .iter()
        .copied()
        .find(|c| game.card(*c).unwrap().name == "Raging Goblin")
        .expect("died");
    my_next_main(&mut game);
    if let Some(land) = ["Island", "Mountain"]
        .into_iter()
        .find(|l| in_hand(&game, ME, l).is_some())
    {
        play(&mut game, land);
    }
    assert!(offered_cast(&game, drake));
    let d = step(&mut game, Answer::Act(Action::Cast(drake)));
    let d = pay_all(&mut game, d);
    let Decision::PayCards { count, legal, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!((count, legal), (1, vec![dead]));
    step(&mut game, Answer::Choose(vec![dead]));
    assert!(game.exile().contains(&dead));
    resolve(&mut game);
    assert!(creature(&game, "Stitched Drake").is_some());
}

/// CR 107.3a: with an empty graveyard, X is 0 and the cost exiles none,
/// so Skeletal Scrying is still offered.
#[test]
fn skeletal_scrying_is_offered_over_an_empty_graveyard() {
    let mut game = deal(
        &[("Swamp", 40), ("Skeletal Scrying", 20)],
        &[("Island", 60)],
        &[("Swamp", 1), ("Skeletal Scrying", 1)],
    );
    play(&mut game, "Swamp");
    assert!(game.player(ME).graveyard().is_empty());
    let scrying = in_hand(&game, ME, "Skeletal Scrying").unwrap();
    assert!(offered_cast(&game, scrying));
    step(&mut game, Answer::Act(Action::Cast(scrying)));
    let d = step(&mut game, Answer::X(0));
    let d = pay_all(&mut game, d);
    let Decision::PayCards { count, legal, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!((count, legal.len()), (0, 0));
    step(&mut game, Answer::Choose(vec![]));
}

/// Their two Llanowar Elves and Grizzly Bears, and my four Pyrokinesis in
/// hand, one to exile for each other's alternative cost.
fn pyrokinesis_over_three() -> (Game, Vec<chancellor_of_the_spires::model::ObjectId>) {
    let mut game = deal_both(
        &[("Mountain", 30), ("Pyrokinesis", 30)],
        &[
            ("Forest", 40),
            ("Grizzly Bears", 10),
            ("Llanowar Elves", 10),
        ],
        &[("Mountain", 1), ("Pyrokinesis", 4)],
        &[("Forest", 3), ("Grizzly Bears", 1), ("Llanowar Elves", 2)],
    );
    play(&mut game, "Mountain");
    let pyro = in_hand(&game, ME, "Pyrokinesis").unwrap();
    assert!(
        !matches!(game.decision(), Decision::Priority { actions, .. }
            if actions.iter().any(|a| matches!(a, Action::CastAlternative(c, _) if *c == pyro))),
        "no creature to target"
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Llanowar Elves", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Llanowar Elves", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let mut theirs: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.owner(p.card) == THEM && game.card(p.card).is_some_and(|t| t.name != "Forest")
        })
        .map(|(o, _)| *o)
        .collect();
    theirs.sort_by_key(|o| game.card(game.permanents()[o].card).unwrap().name.clone());
    assert_eq!(theirs.len(), 3);
    (game, theirs)
}

/// Casts Pyrokinesis for its alternative cost, to its targets decision.
fn cast_pyrokinesis(game: &mut Game) -> Decision {
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let alt = actions
        .into_iter()
        .find(|a| {
            matches!(a, Action::CastAlternative(c, _)
                if game.card(*c).unwrap().name == "Pyrokinesis")
        })
        .expect("offered");
    step(game, Answer::Act(alt))
}

/// CR 601.2c–d, 120.3: Pyrokinesis's "deals 4 damage divided as you
/// choose among any number of target creatures": one creature isn't
/// chosen twice; the division gives each target at least 1 and sums to
/// 4; 2, 1 and 1 kill Grizzly Bears and both Llanowar Elves at once.
#[test]
fn pyrokinesis_divides_four_damage_among_its_targets() {
    let (mut game, theirs) = pyrokinesis_over_three();
    let [bears, elf1, elf2] = theirs[..] else {
        unreachable!()
    };
    let d = cast_pyrokinesis(&mut game);
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(
        slots.len(),
        4,
        "one target for each point of damage at most"
    );
    assert!(!slots[0].contains(&Target::Nothing), "one or more targets");
    let t = Target::Object;
    assert!(game
        .step(Answer::Targets(vec![
            t(bears),
            t(bears),
            Target::Nothing,
            Target::Nothing
        ]))
        .is_err());
    assert!(
        game.step(Answer::Targets(vec![
            t(bears),
            t(elf1),
            t(bears),
            Target::Nothing
        ]))
        .is_err(),
        "a later slot of the word"
    );
    let d = step(
        &mut game,
        Answer::Targets(vec![t(bears), t(elf1), t(elf2), Target::Nothing]),
    );
    let Decision::Divide { n, among, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!((n, among), (4, vec![t(bears), t(elf1), t(elf2)]));
    for wrong in [vec![3, 1], vec![2, 2, 0], vec![2, 1, 2]] {
        assert!(
            game.step(Answer::Divide(wrong.clone())).is_err(),
            "{wrong:?}"
        );
    }
    let mut d = step(&mut game, Answer::Divide(vec![2, 1, 1]));
    if let Decision::Pay { .. } = d {
        d = step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::PayCards { legal, .. } = d else {
        panic!("{d:?}")
    };
    step(&mut game, Answer::Choose(vec![legal[0]]));
    resolve(&mut game);
    for o in [bears, elf1, elf2] {
        assert!(!game.permanents().contains_key(&o), "dead");
    }
}

/// CR 601.2d: one target takes all 4, with no division to announce; a
/// 1/1 and a 2/2 left alone by the targets chosen live.
#[test]
fn pyrokinesis_with_one_target_deals_it_all() {
    let (mut game, theirs) = pyrokinesis_over_three();
    let [bears, elf1, elf2] = theirs[..] else {
        unreachable!()
    };
    cast_pyrokinesis(&mut game);
    let mut d = step(
        &mut game,
        Answer::Targets(vec![
            Target::Object(elf1),
            Target::Nothing,
            Target::Nothing,
            Target::Nothing,
        ]),
    );
    if let Decision::Pay { .. } = d {
        d = step(&mut game, Answer::Pay(Payment::Spend(ManaPool::default())));
    }
    let Decision::PayCards { legal, .. } = d else {
        panic!("{d:?}")
    };
    step(&mut game, Answer::Choose(vec![legal[0]]));
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&elf1));
    assert!(game.permanents().contains_key(&elf2));
    assert!(game.permanents().contains_key(&bears));
}

/// CR 601.2c–d, 115.4, 120.3: Forked Bolt's "deals 2 damage divided as
/// you choose among one or two targets": each a creature, player,
/// planeswalker or battle; one must be chosen, a second may be; no
/// player is chosen twice; 1 to the Bears and 1 to their controller.
#[test]
fn forked_bolt_divides_its_damage_among_a_creature_and_a_player() {
    let mut game = deal_both(
        &[("Mountain", 30), ("Forked Bolt", 30)],
        &[("Forest", 40), ("Grizzly Bears", 20)],
        &[("Mountain", 1), ("Forked Bolt", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    let bolt = in_hand(&game, ME, "Forked Bolt").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(bolt)));
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(slots.len(), 2, "one or two targets");
    assert!(!slots[0].contains(&Target::Nothing), "one or more targets");
    assert!(slots[1].contains(&Target::Nothing));
    assert!(slots[0].contains(&Target::Player(THEM)) && slots[0].contains(&Target::Object(bears)));
    // CR 115.4: no land is any target.
    let lands: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Forest"))
        .map(|(o, _)| Target::Object(*o))
        .collect();
    assert_eq!(lands.len(), 2);
    assert!(lands
        .iter()
        .all(|l| !slots[0].contains(l) && !slots[1].contains(l)));
    assert!(game
        .step(Answer::Targets(vec![
            Target::Player(THEM),
            Target::Player(THEM)
        ]))
        .is_err());
    let d = step(
        &mut game,
        Answer::Targets(vec![Target::Object(bears), Target::Player(THEM)]),
    );
    let Decision::Divide { n, among, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(
        (n, among),
        (2, vec![Target::Object(bears), Target::Player(THEM)])
    );
    let d = step(&mut game, Answer::Divide(vec![1, 1]));
    pay(&mut game, d);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    assert!(
        game.permanents().contains_key(&bears),
        "a 2/2 dealt 1 lives"
    );
}

/// A division the engine doesn't read is refused by name, not taken as
/// Forked Bolt's: Fiery Justice's "any number of targets" sets no most.
#[test]
fn a_division_among_any_number_of_any_targets_is_refused() {
    let justice = CardText {
        name: "Fiery Justice".into(),
        type_line: "Sorcery".into(),
        mana_cost: "{R}{G}{W}".into(),
        oracle: Oracle::OneFace(
            "Fiery Justice deals 5 damage divided as you choose among any number of targets. Target opponent gains 5 life.".into(),
        ),
        mana_value: 3,
        colors: vec![Color::White, Color::Red, Color::Green],
        pt: None,
        defense: None,
        loyalty: None,
        identity: vec![Color::White, Color::Red, Color::Green],
    };
    let (refused, _) = Game::reads(&justice);
    let refused = refused.expect("refused");
    assert!(
        refused.node.starts_with("damage divided among AnyTarget")
            && refused.node.contains("AnyAmount"),
        "{refused:?}"
    );
}

/// CR 608.2b: Pyrokinesis's targets Grizzly Bears for 3 and a Llanowar
/// Elves for 1, and a second Pyrokinesis cast above it kills that Elves
/// first: the Bears still takes its 3 and dies, the Elves gone is dealt
/// none, and the other Elves, never a target, lives.
#[test]
fn pyrokinesis_deals_a_target_gone_nothing_and_the_rest_their_shares() {
    let (mut game, theirs) = pyrokinesis_over_three();
    let [bears, elf1, elf2] = theirs[..] else {
        unreachable!()
    };
    let t = Target::Object;
    let pay = |game: &mut Game, mut d: Decision| {
        if let Decision::Pay { .. } = d {
            d = step(game, Answer::Pay(Payment::Spend(ManaPool::default())));
        }
        let Decision::PayCards { legal, .. } = d else {
            panic!("{d:?}")
        };
        step(game, Answer::Choose(vec![legal[0]]));
    };
    cast_pyrokinesis(&mut game);
    step(
        &mut game,
        Answer::Targets(vec![t(bears), t(elf1), Target::Nothing, Target::Nothing]),
    );
    let d = step(&mut game, Answer::Divide(vec![3, 1]));
    pay(&mut game, d);
    cast_pyrokinesis(&mut game);
    let d = step(
        &mut game,
        Answer::Targets(vec![
            t(elf1),
            Target::Nothing,
            Target::Nothing,
            Target::Nothing,
        ]),
    );
    pay(&mut game, d);
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&elf1));
    assert!(
        game.permanents().contains_key(&bears),
        "the first still waits"
    );
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&bears));
    assert!(game.permanents().contains_key(&elf2));
}

/// CR 601.2d: a division the engine announces only as a spell is cast,
/// so Dragonlord Atarka's enters trigger dividing 5 damage is refused.
#[test]
fn damage_divided_by_an_ability_is_refused() {
    let game = deal(
        &[("Mountain", 30), ("Dragonlord Atarka", 30)],
        &[("Island", 60)],
        &[("Dragonlord Atarka", 1)],
    );
    let atarka = in_hand(&game, ME, "Dragonlord Atarka").unwrap();
    let refused = game.refusal(atarka).expect("refused");
    assert!(
        refused.node.contains("damage divided by an ability"),
        "{refused:?}"
    );
}

/// A game begun with `leylines` Leyline of Hope on my battlefield, from
/// a hand holding them and `wants` (CR 103.6a), at my first main phase.
fn begun_with_leylines(leylines: usize, wants: &[(&str, usize)]) -> Game {
    for seed in 0..2000 {
        let mut game = Game::start(Setup {
            format: Format::Constructed,
            decks: vec![
                deck(&[
                    ("Leyline of Hope", 12),
                    ("Plains", 30),
                    ("Chaplain's Blessing", 8),
                    ("Memnite", 5),
                    ("Congregate", 5),
                ]),
                deck(&[("Island", 60)]),
            ],
            mulligans: false,
            seed,
        })
        .unwrap();
        let hand = game.player(ME).hand().clone();
        if named(&game, &hand, "Leyline of Hope") != leylines
            || !wants.iter().all(|(w, k)| named(&game, &hand, w) >= *k)
        {
            continue;
        }
        let Decision::OpeningHand { player, cards } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        assert_eq!(player, ME);
        step(&mut game, Answer::Begin(cards));
        pass_until(&mut game, ME, Step::PrecombatMain);
        assert_eq!(named(&game, game.player(ME).hand(), "Leyline of Hope"), 0);
        return game;
    }
    panic!("no seed deals {leylines} Leylines and {wants:?}")
}

/// CR 614.1a, 119.1, 103.4: Leyline of Hope's "If you would gain life, you
/// gain that much life plus 1 instead" makes Chaplain's Blessing's 5 a 6,
/// and "As long as you have at least 7 life more than your starting life
/// total, creatures you control get +2/+2" is off at 26 of a starting 20
/// and on at 32.
#[test]
fn leyline_of_hope_adds_one_to_each_gain_and_grows_creatures_at_seven_more() {
    let mut game = begun_with_leylines(
        1,
        &[("Plains", 1), ("Memnite", 1), ("Chaplain's Blessing", 2)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Memnite", None);
    resolve(&mut game);
    let memnite = creature(&game, "Memnite").unwrap();
    assert_eq!(game.player(ME).life(), 20);
    cast(&mut game, "Chaplain's Blessing", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 26, "5 plus 1");
    assert_eq!(
        game.characteristics()[&memnite].pt,
        Some(pt(1, 1)),
        "6 more"
    );
    my_next_main(&mut game);
    cast(&mut game, "Chaplain's Blessing", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 32);
    assert_eq!(
        game.characteristics()[&memnite].pt,
        Some(pt(3, 3)),
        "12 more"
    );
}

/// CR 614.1a, 616.1, 614.5: two Leylines of Hope each add 1, Chaplain's
/// Blessing's 5 a 7, which reaches 7 more than 20 at once, each Leyline's
/// +2/+2 on. Each applied once, by me, the gaining player.
#[test]
fn two_leylines_of_hope_each_add_one() {
    let mut game = begun_with_leylines(
        2,
        &[("Plains", 1), ("Memnite", 1), ("Chaplain's Blessing", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Memnite", None);
    resolve(&mut game);
    cast(&mut game, "Chaplain's Blessing", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 27);
    let memnite = creature(&game, "Memnite").unwrap();
    assert_eq!(game.characteristics()[&memnite].pt, Some(pt(5, 5)));
    let replaced = game.replaced();
    assert_eq!(replaced.len(), 2);
    assert_ne!(replaced[0].source, replaced[1].source);
    assert!(replaced.iter().all(|r| r.player == ME
        && game.card(r.source).unwrap().name == "Leyline of Hope"
        && game.reads_replacement(r.source)));
}

/// CR 119.10: Congregate with no creature on the battlefield gains 0 life,
/// no life gain event, so Leyline of Hope adds nothing to it.
#[test]
fn leyline_of_hope_adds_nothing_to_a_gain_of_zero() {
    let mut game = begun_with_leylines(1, &[("Plains", 4), ("Congregate", 1)]);
    for _ in 0..3 {
        play(&mut game, "Plains");
        my_next_main(&mut game);
    }
    play(&mut game, "Plains");
    assert!(game
        .characteristics()
        .values()
        .all(|c| !c.is(CardType::Creature)));
    cast(&mut game, "Congregate", Some(vec![Target::Player(ME)]));
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 20);
    assert!(game.replaced().is_empty(), "no event to replace");
}

/// CR 614.1a, 119.1: my Leyline of Hope and theirs, each begun on the
/// battlefield. Theirs adds nothing to my gain: Chaplain's Blessing's 5 is
/// 6, by mine alone. Twice is 32, and Memnite gets +2/+2; two Lightning
/// Bolts bring me to 26, below 7 more than 20, and it is 1/1 again.
#[test]
fn leyline_of_hope_is_its_controllers_alone_and_its_anthem_ends_below_seven_more() {
    let mut found = None;
    for seed in 0..5000 {
        let game = Game::start(Setup {
            format: Format::Constructed,
            decks: vec![
                deck(&[
                    ("Leyline of Hope", 12),
                    ("Plains", 30),
                    ("Chaplain's Blessing", 10),
                    ("Memnite", 8),
                ]),
                deck(&[
                    ("Leyline of Hope", 12),
                    ("Mountain", 30),
                    ("Lightning Bolt", 18),
                ]),
            ],
            mulligans: false,
            seed,
        })
        .unwrap();
        let mine = game.player(ME).hand().clone();
        let theirs = game.player(THEM).hand().clone();
        if named(&game, &mine, "Leyline of Hope") == 1
            && named(&game, &mine, "Plains") >= 1
            && named(&game, &mine, "Memnite") >= 1
            && named(&game, &mine, "Chaplain's Blessing") >= 2
            && named(&game, &theirs, "Leyline of Hope") == 1
            && named(&game, &theirs, "Mountain") >= 2
            && named(&game, &theirs, "Lightning Bolt") >= 2
        {
            found = Some(game);
            break;
        }
    }
    let mut game = found.expect("a seed");
    for _ in 0..2 {
        let Decision::OpeningHand { cards, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        step(&mut game, Answer::Begin(cards));
    }
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    cast(&mut game, "Memnite", None);
    resolve(&mut game);
    let memnite = creature(&game, "Memnite").unwrap();
    cast(&mut game, "Chaplain's Blessing", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 26, "5, and 1 for my Leyline only");
    let replaced = game.replaced();
    assert_eq!(replaced.len(), 1);
    assert_eq!(replaced[0].player, ME);
    let chars = game.characteristics();
    let mine = game
        .permanents()
        .iter()
        .find(|(id, x)| x.card == replaced[0].source && chars[id].controller == ME);
    assert!(mine.is_some(), "my Leyline's, not theirs");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    cast(&mut game, "Chaplain's Blessing", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 32);
    assert_eq!(game.characteristics()[&memnite].pt, Some(pt(3, 3)));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Player(ME)]),
    );
    resolve(&mut game);
    assert_eq!(game.characteristics()[&memnite].pt, Some(pt(3, 3)), "29");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Player(ME)]),
    );
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 26);
    assert_eq!(game.characteristics()[&memnite].pt, Some(pt(1, 1)));
}

/// A game in `format` whose opening hand holds Providence and as many
/// Leylines of Hope as `leylines`, each revealed or begun on the
/// battlefield (CR 103.6a–b), at the first upkeep with Providence's
/// delayed trigger on the stack.
fn providence_revealed(format: Format, leylines: usize) -> Game {
    for seed in 0..5000 {
        let mut game = Game::start(Setup {
            format,
            decks: vec![
                deck(&[("Providence", 10), ("Leyline of Hope", 10), ("Plains", 40)]),
                deck(&[("Island", 60)]),
            ],
            mulligans: false,
            seed,
        })
        .unwrap();
        let hand = game.player(ME).hand().clone();
        if named(&game, &hand, "Providence") != 1
            || named(&game, &hand, "Leyline of Hope") != leylines
        {
            continue;
        }
        let Decision::OpeningHand { cards, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        step(&mut game, Answer::Begin(cards));
        assert_eq!((game.turn(), game.step_now()), (1, Step::Upkeep));
        assert_eq!(game.stack().len(), 1, "the delayed trigger");
        return game;
    }
    panic!("no seed deals Providence and {leylines} Leylines")
}

/// CR 103.6b, 119.5: Providence's "at the beginning of the first upkeep,
/// your life total becomes 26": from 20, a gain of 6.
#[test]
fn providence_sets_twenty_to_twenty_six() {
    let mut game = providence_revealed(Format::Constructed, 0);
    assert_eq!(game.player(ME).life(), 20);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 26);
}

/// CR 119.5, 103.4c: from Commander's 40, a loss of 14.
#[test]
fn providence_sets_forty_to_twenty_six() {
    let mut game = providence_revealed(Format::Commander, 0);
    assert_eq!(game.player(ME).life(), 40);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 26);
}

/// CR 119.5, 614.1a: the 6 Providence gains is a gain, so Leyline of
/// Hope's "you gain that much life plus 1 instead" makes it 27, which
/// is 7 more than 20.
#[test]
fn providence_with_leyline_of_hope_gains_one_more() {
    let mut game = providence_revealed(Format::Constructed, 1);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 27);
}

/// CR 119.5, 614.1a, 103.4c: in Commander, 40 becoming 26 is a loss, which
/// Leyline of Hope leaves alone.
#[test]
fn providence_with_leyline_of_hope_loses_as_much_in_commander() {
    let mut game = providence_revealed(Format::Commander, 1);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 26);
}

fn tapped(game: &Game, id: chancellor_of_the_spires::model::ObjectId) -> bool {
    game.permanents()[&id].tapped
}

/// CR 502.3, 603.2: Goblin Sharpshooter's "This creature doesn't untap
/// during your untap step." keeps it tapped through my untap step while
/// the Mountain that paid for a Lightning Bolt untaps, and "Whenever a creature dies, untap this
/// creature." untaps it when Lightning Bolt kills Memnite.
#[test]
fn goblin_sharpshooter_stays_tapped_until_a_creature_dies() {
    let mut game = deal(
        &[
            ("Mountain", 25),
            ("Goblin Sharpshooter", 12),
            ("Memnite", 12),
            ("Lightning Bolt", 11),
        ],
        &[("Island", 60)],
        &[
            ("Mountain", 3),
            ("Goblin Sharpshooter", 1),
            ("Memnite", 1),
            ("Lightning Bolt", 2),
        ],
    );
    for _ in 0..2 {
        play(&mut game, "Mountain");
        my_next_main(&mut game);
    }
    play(&mut game, "Mountain");
    cast(&mut game, "Goblin Sharpshooter", None);
    resolve(&mut game);
    let shooter = creature(&game, "Goblin Sharpshooter").unwrap();
    my_next_main(&mut game);
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    resolve(&mut game);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    let ping = actions
        .iter()
        .find_map(|a| match a {
            Action::Activate(x) if x.source == shooter => Some(*x),
            _ => None,
        })
        .expect("its {T} ability is offered");
    let d = step(&mut game, Answer::Act(Action::Activate(ping)));
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 16);
    assert!(tapped(&game, shooter));
    let mountains: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Mountain"))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(mountains.len(), 3);
    assert!(mountains.iter().any(|m| tapped(&game, *m)), "Bolt's");
    my_next_main(&mut game);
    assert!(tapped(&game, shooter), "it doesn't untap in my untap step");
    assert!(mountains.iter().all(|m| !tapped(&game, *m)), "the rest do");
    cast(&mut game, "Memnite", None);
    resolve(&mut game);
    let memnite = creature(&game, "Memnite").unwrap();
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(memnite)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Memnite").is_none());
    assert!(tapped(&game, shooter), "its trigger waits on the stack");
    resolve(&mut game);
    assert!(!tapped(&game, shooter));
}

/// CR 502.3: "doesn't untap" said of another permanent, or of another
/// player's untap step, is refused by name.
#[test]
fn an_untap_restriction_on_another_permanent_is_refused() {
    for (text, node) in [
        (
            "Enchant creature\nEnchanted creature doesn't untap during its controller's untap step.",
            "an untap restriction on other than its own permanent",
        ),
        (
            "This creature doesn't untap during its controller's untap step.",
            "an untap restriction in ControllerOf's untap step",
        ),
    ] {
        let c = CardText {
            oracle: Oracle::OneFace(text.into()),
            ..card("Goblin Sharpshooter")
        };
        let (refused, _) = Game::reads(&c);
        let refused = refused.unwrap_or_else(|| panic!("{text}: refused"));
        assert!(refused.node.starts_with(node), "{text}: {}", refused.node);
    }
}

/// My `name` on the battlefield, and their Lightning Bolt cast at me in
/// their first main phase, its trigger on the stack if it triggered.
fn bolted_by_them(name: &str) -> Game {
    let mut game = deal_both(
        &[("Forest", 30), (name, 30)],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[("Forest", 1), (name, 1)],
        &[("Mountain", 2), ("Lightning Bolt", 2)],
    );
    play(&mut game, "Forest");
    cast(&mut game, name, None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Player(ME)]),
    );
    game
}

/// CR 603.4, 205.1a, 611.2a: Hidden Gibbons's "When an opponent casts an
/// instant spell, if this permanent is an enchantment, it becomes a 4/4
/// Ape creature." It is a 4/4 Ape creature from then on, no longer an
/// enchantment, so their next instant doesn't trigger it.
#[test]
fn hidden_gibbons_becomes_an_ape_for_good_and_triggers_no_more() {
    let mut game = bolted_by_them("Hidden Gibbons");
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger { .. })
    ));
    resolve(&mut game);
    let gibbons = creature(&game, "Hidden Gibbons").unwrap();
    let c = &game.characteristics()[&gibbons];
    assert_eq!(c.types, [CardType::Creature].into());
    assert_eq!(
        c.subtypes,
        [chancellor_of_the_spires::model::Subtype::Creature(
            "Ape".into()
        )]
        .into()
    );
    assert_eq!(c.pt, Some(pt(4, 4)));
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 17);
    my_next_main(&mut game);
    assert_eq!(game.characteristics()[&gibbons].pt, Some(pt(4, 4)), "still");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Player(ME)]),
    );
    assert_eq!(game.stack().len(), 1, "not an enchantment, no trigger");
}

/// CR 205.1a: card types set on an Equipment, whose subtype goes with its
/// artifact type only if the engine could tell that it does, are refused
/// as the trigger resolves.
#[test]
fn types_set_on_an_object_with_an_unknown_subtype_are_refused() {
    let mut game = bolted_by_them("Hidden Gear");
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger { .. })
    ));
    game.step(Answer::Act(Action::Pass)).unwrap();
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Hidden Gear");
            assert_eq!(
                refusal.node,
                "card types set on an object with a subtype of no set"
            );
        }
        other => panic!("{other:?}"),
    }
}

/// Opal Gargoyle's "When an opponent casts a creature spell, if this
/// permanent is an enchantment, it becomes a 2/2 Gargoyle creature with
/// flying." gives an ability beside the types it sets, and Opal
/// Acrolith's "{0}: This permanent becomes an enchantment." sets a
/// noncreature's, which would keep the power and toughness its other
/// ability set (CR 208.3): both refused.
#[test]
fn types_set_with_abilities_or_to_a_noncreature_are_refused() {
    let (refused, _) = Game::reads(&card("Opal Gargoyle"));
    assert_eq!(refused.expect("refused").node, "Effect::Becomes");
    let (refused, activated) = Game::reads(&card("Opal Acrolith"));
    assert!(refused.is_none(), "{refused:?}");
    assert!(
        activated.iter().any(|r| r.contains("Effect::Becomes")),
        "{activated:?}"
    );
}

/// CR 603.4, 608.2h: "if it's a creature", as its trigger resolves, read
/// of the creature as it last existed: Lightning Bolt kills the 1/1
/// before its trigger resolves, and I gain 2.
#[test]
fn an_intervening_card_type_is_read_of_a_source_that_has_left() {
    let mut game = deal_both(
        &[("Forest", 30), ("Martyred Elf", 30)],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[("Forest", 1), ("Martyred Elf", 1)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Martyred Elf", None);
    resolve(&mut game);
    let elf = creature(&game, "Martyred Elf").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(elf)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Martyred Elf").is_none(), "died");
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Trigger { .. })
    ));
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 22);
}

/// CR 205.1a: the same until end of turn, activated, is refused as it
/// resolves.
#[test]
fn types_set_until_end_of_turn_on_an_object_with_an_unknown_subtype_are_refused() {
    let mut game = deal(
        &[("Forest", 30), ("Ape Gear", 30)],
        &[("Island", 60)],
        &[("Forest", 2), ("Ape Gear", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Ape Gear", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let gear = creature(&game, "Ape Gear").unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("priority")
    };
    let becomes = actions
        .iter()
        .find_map(|a| match a {
            Action::Activate(x) if x.source == gear => Some(*x),
            _ => None,
        })
        .expect("its ability is offered");
    let mut d = step(&mut game, Answer::Act(Action::Activate(becomes)));
    while let Decision::Pay { actions, .. } = d {
        let pay = *actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .expect("a way to pay");
        d = step(&mut game, Answer::Pay(pay));
    }
    game.step(Answer::Act(Action::Pass)).unwrap();
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { refusal, .. }) => assert_eq!(
            refusal.node,
            "card types set on an object with a subtype of no set"
        ),
        other => panic!("{other:?}"),
    }
}

/// Enduring Curiosity on my side, after my fourth Island; their Plains,
/// Mountain and two Forests played, Soul Warden cast on their first turn,
/// Lightning Bolt and Naturalize in their hand.
fn enduring_curiosity_against_soul_warden() -> (Game, chancellor_of_the_spires::model::ObjectId) {
    let mut game = deal_both(
        &[("Island", 30), ("Enduring Curiosity", 30)],
        &[
            ("Plains", 10),
            ("Mountain", 10),
            ("Forest", 10),
            ("Soul Warden", 10),
            ("Lightning Bolt", 10),
            ("Naturalize", 10),
        ],
        &[("Island", 4), ("Enduring Curiosity", 1)],
        &[
            ("Plains", 1),
            ("Mountain", 1),
            ("Forest", 2),
            ("Soul Warden", 1),
            ("Lightning Bolt", 1),
            ("Naturalize", 1),
        ],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Soul Warden", None);
    resolve(&mut game);
    for land in ["Mountain", "Forest"] {
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Island");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, land);
    }
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Island");
    cast(&mut game, "Enduring Curiosity", None);
    resolve(&mut game);
    // Soul Warden's trigger on a creature entering.
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 21);
    let curiosity = creature(&game, "Enduring Curiosity").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    (game, curiosity)
}

/// CR 603.4, 603.10a, 400.7e, 611.2e, 205.1a: Enduring Curiosity's "When
/// Enduring Curiosity dies, if it was a creature, return it to the
/// battlefield under its owner's control. It's an enchantment. (It's not a
/// creature.)" Lightning Bolt kills it, and it returns an enchantment with
/// no creature types or power, which is so as it enters: their Soul
/// Warden, waiting for a creature to enter, doesn't see it. Naturalize then
/// destroys it, and as it was no creature as it died, it stays in my
/// graveyard.
#[test]
fn enduring_curiosity_returns_an_enchantment_once() {
    let (mut game, curiosity) = enduring_curiosity_against_soul_warden();
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(curiosity)]),
    );
    resolve(&mut game);
    assert!(
        matches!(game.stack().back(), Some(StackObject::Trigger { .. })),
        "its dies trigger: {:?}",
        game.stack()
    );
    resolve(&mut game);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert_eq!(game.player(THEM).life(), 21, "Soul Warden saw no creature");
    let back = creature(&game, "Enduring Curiosity").expect("returned");
    let chars = &game.characteristics()[&back];
    assert_eq!(
        chars.types.iter().copied().collect::<Vec<_>>(),
        vec![CardType::Enchantment]
    );
    assert!(chars.subtypes.is_empty(), "{:?}", chars.subtypes);
    assert_eq!(chars.pt, None);
    cast_as(
        &mut game,
        THEM,
        "Naturalize",
        Some(vec![Target::Object(back)]),
    );
    resolve(&mut game);
    assert!(creature(&game, "Enduring Curiosity").is_none());
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Enduring Curiosity"),
        1
    );
}

/// CR 205.1a: Shrine Revenant returns an artifact, which loses Shrine only
/// if Shrine is an enchantment type, a set the engine doesn't know: the
/// return is refused by name as Naturalize's destruction triggers it.
/// A bare return of such a card is refused alike: it may be an Aura's,
/// which would choose what it enchants (CR 303.4f).
#[test]
fn a_return_setting_types_of_a_card_with_a_subtype_of_no_set_is_refused() {
    let mut game = deal_both(
        &[("Forest", 30), ("Shrine Revenant", 30)],
        &[("Forest", 30), ("Naturalize", 30)],
        &[("Forest", 1), ("Shrine Revenant", 1)],
        &[("Forest", 2), ("Naturalize", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Shrine Revenant", None);
    resolve(&mut game);
    let shrine = creature(&game, "Shrine Revenant").expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(
        &mut game,
        THEM,
        "Naturalize",
        Some(vec![Target::Object(shrine)]),
    );
    resolve(&mut game);
    game.step(Answer::Act(Action::Pass)).unwrap();
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { refusal, .. }) => {
            assert_eq!(
                refusal.node,
                "ReturnDied of a card with a subtype of no set"
            )
        }
        other => panic!("{other:?}"),
    }
}

/// "If it was" is read only of a permanent's own dying, where it is as it
/// last existed (CR 603.10a), and only of a card type; and what it is as
/// it returns, only card types it has no size for.
#[test]
fn a_past_intervening_if_and_what_a_return_is_now_are_refused_beyond_a_card_type() {
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        ..card("Enduring Curiosity")
    };
    for (text, node) in [
        (
            "Whenever this creature attacks, if it was a creature, draw a card.",
            "an intervening if of Past of other than its own dying",
        ),
        (
            "When this creature dies, if it was tapped, draw a card.",
            "an intervening if of Past(Is)",
        ),
        (
            "When this creature dies, return it to the battlefield under its owner's control. It's a 1/1 Spirit creature.",
            "Effect::IsNow",
        ),
        (
            "When this creature dies, return it to the battlefield under its owner's control. It's an artifact in addition to its other types.",
            "Effect::IsNow",
        ),
        (
            "When this creature dies, return it to the battlefield under its owner's control. It's a red enchantment.",
            "Effect::IsNow",
        ),
        (
            "When this creature dies, return it to the battlefield under its owner's control. It's an artifact creature.",
            "Effect::IsNow",
        ),
        (
            "When this creature dies, return it to the battlefield under its owner's control. It's a land.",
            "Effect::IsNow",
        ),
        (
            "When this creature dies, return it to the battlefield under its owner's control. It's a creature.",
            "Effect::IsNow",
        ),
        (
            "When this creature dies, return it to the battlefield under its owner's control. It's a Spirit creature.",
            "Effect::IsNow",
        ),
        (
            "At the beginning of your upkeep, return it to the battlefield under its owner's control.",
            "Effect::Move",
        ),
        (
            "Whenever this creature attacks, return this creature to the battlefield under its owner's control.",
            "Effect::Move",
        ),
    ] {
        let (refused, _) = Game::reads(&with(text));
        assert_eq!(refused.expect(text).node, node, "{text}");
    }
    let (refused, _) = Game::reads(&with(
        "When this creature dies, return it to the battlefield under its owner's control.",
    ));
    assert!(refused.is_none(), "{refused:?}");
}

const SILVERTONGUE: &str = "Scheming Silvertongue // Sign in Blood";

/// Scheming Silvertongue cast on my second turn; on my third, `gain` cast
/// in my first main phase if any, then on to my second main phase.
fn silvertongue_in_second_main(gain: Option<&str>) -> Game {
    let mut game = deal_both(
        &[("Swamp", 30), (SILVERTONGUE, 15), ("Vampire Spawn", 15)],
        &[
            ("Mountain", 30),
            ("Lightning Bolt", 15),
            ("Instant Threat", 15),
        ],
        &[("Swamp", 3), (SILVERTONGUE, 1), ("Vampire Spawn", 1)],
        &[
            ("Mountain", 2),
            ("Lightning Bolt", 1),
            ("Instant Threat", 1),
        ],
    );
    play(&mut game, "Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    cast(&mut game, SILVERTONGUE, None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Swamp");
    if let Some(name) = gain {
        cast(&mut game, name, None);
        resolve(&mut game);
        // Its enters trigger.
        resolve(&mut game);
    }
    pass_until(&mut game, ME, Step::PostcombatMain);
    game
}

/// CR 603.4, 119.9, 722.3a: Scheming Silvertongue's "At the beginning of
/// your second main phase, if you gained 2 or more life this turn, this
/// creature becomes prepared." Vampire Spawn's 2 life is enough: it
/// triggers, and once it resolves the Silvertongue is prepared, a copy of
/// Sign in Blood made in exile.
#[test]
fn scheming_silvertongue_becomes_prepared_once_i_gained_two_life() {
    let mut game = silvertongue_in_second_main(Some("Vampire Spawn"));
    assert_eq!(game.player(ME).life(), 22);
    assert!(
        matches!(game.stack().back(), Some(StackObject::Trigger { .. })),
        "{:?}",
        game.stack()
    );
    assert_eq!(game.prepare_copies_made("Sign in Blood"), 0);
    resolve(&mut game);
    assert_eq!(game.prepare_copies_made("Sign in Blood"), 1);
}

/// With no life gained this turn, it doesn't trigger (CR 603.4).
#[test]
fn scheming_silvertongue_doesnt_trigger_without_life_gained() {
    let game = silvertongue_in_second_main(None);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert_eq!(game.prepare_copies_made("Sign in Blood"), 0);
}

/// CR 400.7: Lightning Bolt kills the Silvertongue with its trigger on
/// the stack; the trigger resolves, and nothing is prepared.
#[test]
fn scheming_silvertongue_bolted_in_response_isnt_prepared() {
    let mut game = silvertongue_in_second_main(Some("Vampire Spawn"));
    let silvertongue = creature(&game, SILVERTONGUE).expect("on the battlefield");
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Lightning Bolt",
        Some(vec![Target::Object(silvertongue)]),
    );
    resolve(&mut game);
    assert!(creature(&game, SILVERTONGUE).is_none());
    resolve(&mut game);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert_eq!(game.prepare_copies_made("Sign in Blood"), 0);
}

/// Life gained in my second main phase, after its trigger looked, counts
/// for that turn only: on my next turn, having gained none, it doesn't
/// trigger (CR 603.4).
#[test]
fn life_gained_last_turn_doesnt_count_this_turn() {
    let mut game = silvertongue_in_second_main(None);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    cast(&mut game, "Vampire Spawn", None);
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 22);
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, ME, Step::PostcombatMain);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert_eq!(game.prepare_copies_made("Sign in Blood"), 0);
}

/// CR 603.4: a trigger that works from a graveyard with an intervening
/// "if" the graveyard's scan doesn't read is refused, not left to never
/// trigger.
#[test]
fn a_graveyard_trigger_with_life_gained_is_refused() {
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        ..card("Vampire Spawn")
    };
    let (refused, _) = Game::reads(&with(
        "At the beginning of your end step, if you gained 3 or more life this turn, return this card from your graveyard to your hand.",
    ));
    assert_eq!(
        refused.expect("refused").node,
        "an intervening if of a trigger in a graveyard"
    );
}

/// CR 109.5, 603.4: "you" in its "if" is the trigger's controller as it
/// resolves: they take the Silvertongue with its trigger on the stack, and
/// it resolves for me, who gained the life, preparing it under them.
#[test]
fn scheming_silvertongue_s_trigger_reads_its_controller_s_life_gained() {
    let mut game = silvertongue_in_second_main(Some("Vampire Spawn"));
    let silvertongue = creature(&game, SILVERTONGUE).expect("on the battlefield");
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Instant Threat",
        Some(vec![Target::Player(THEM), Target::Object(silvertongue)]),
    );
    resolve(&mut game);
    assert_eq!(game.characteristics()[&silvertongue].controller, THEM);
    resolve(&mut game);
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    assert_eq!(game.prepare_copies_made("Sign in Blood"), 1);
}

/// The permanents of `p`'s whose card is named `name`, and whether each is
/// tapped.
fn tapped_named(game: &Game, p: PlayerId, name: &str) -> Vec<bool> {
    game.permanents()
        .iter()
        .filter(|(id, perm)| {
            game.characteristics()[*id].controller == p
                && game.card(perm.card).is_some_and(|t| t.name == name)
        })
        .map(|(_, perm)| perm.tapped)
        .collect()
}

/// CR 614.1d, 614.12: Authority of the Consuls' "Creatures your opponents
/// control enter tapped." replaces how another permanent enters: their
/// Elite Vanguard and both Soldier tokens Raise the Alarm creates enter
/// tapped, while their Plains, not a creature, and my own Elite Vanguard
/// enter untapped. Its "Whenever a creature an opponent controls enters,
/// you gain 1 life." sees each of their three creatures.
#[test]
fn authority_of_the_consuls_taps_only_what_its_opponents_creatures_are() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Authority of the Consuls", 15),
            ("Elite Vanguard", 15),
        ],
        &[
            ("Plains", 30),
            ("Elite Vanguard", 15),
            ("Raise the Alarm", 15),
        ],
        &[
            ("Plains", 2),
            ("Authority of the Consuls", 1),
            ("Elite Vanguard", 1),
        ],
        &[("Plains", 2), ("Elite Vanguard", 1), ("Raise the Alarm", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Authority of the Consuls", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    assert_eq!(
        tapped_named(&game, THEM, "Plains"),
        [false],
        "not a creature"
    );
    cast_as(&mut game, THEM, "Elite Vanguard", None);
    resolve(&mut game);
    assert_eq!(tapped_named(&game, THEM, "Elite Vanguard"), [true]);
    assert_eq!(game.stack().len(), 1, "Authority sees it enter");
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 21);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    cast(&mut game, "Elite Vanguard", None);
    resolve(&mut game);
    assert_eq!(tapped_named(&game, ME, "Elite Vanguard"), [false], "mine");
    assert!(game.stack().is_empty(), "nor is it an opponent's");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Raise the Alarm", None);
    resolve(&mut game);
    assert_eq!(
        tapped_named(&game, THEM, "Soldier Token"),
        [true, true],
        "tokens"
    );
    let Decision::Order { triggers, .. } = game.decision() else {
        panic!("one trigger for each token: {:?}", game.decision());
    };
    assert_eq!(triggers.len(), 2);
    step(&mut game, Answer::Order(vec![0, 1]));
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 23);
}

/// CR 708.3, 614.12: a face-down Exalted Angel has none of its own
/// abilities as it enters, but Authority of the Consuls' "Creatures your
/// opponents control enter tapped." sees the 2/2 creature it is and taps
/// it.
#[test]
fn authority_of_the_consuls_taps_a_face_down_creature() {
    let mut game = deal_both(
        &[("Plains", 40), ("Exalted Angel", 20)],
        &[("Plains", 30), ("Authority of the Consuls", 30)],
        &[("Plains", 3), ("Exalted Angel", 1)],
        &[("Plains", 1), ("Authority of the Consuls", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Authority of the Consuls", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let angel = cast_face_down(&mut game, "Exalted Angel");
    resolve(&mut game);
    let id = face_down_of(&game, angel);
    assert!(game.permanents()[&id].face_down);
    assert!(game.permanents()[&id].tapped, "it enters tapped");
}

/// CR 613.1d, 613.1f, 614.1d: under Opalescence, Authority of the Consuls
/// is a creature, and Humility's "All creatures lose all abilities" takes
/// its "Creatures your opponents control enter tapped." away, so their
/// Elite Vanguard enters untapped.
#[test]
fn authority_of_the_consuls_without_its_abilities_taps_nothing() {
    let mut game = deal_both(
        &[
            ("Plains", 40),
            ("Authority of the Consuls", 6),
            ("Opalescence", 7),
            ("Humility", 7),
        ],
        &[("Plains", 30), ("Elite Vanguard", 30)],
        &[
            ("Plains", 4),
            ("Authority of the Consuls", 1),
            ("Opalescence", 1),
            ("Humility", 1),
        ],
        &[("Elite Vanguard", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Authority of the Consuls", None);
    resolve(&mut game);
    for _ in 0..3 {
        my_next_main(&mut game);
        play(&mut game, "Plains");
    }
    cast(&mut game, "Opalescence", None);
    resolve(&mut game);
    for _ in 0..4 {
        my_next_main(&mut game);
        if in_hand(&game, ME, "Plains").is_some() {
            play(&mut game, "Plains");
        }
    }
    cast(&mut game, "Humility", None);
    resolve(&mut game);
    let authority = creature(&game, "Authority of the Consuls").unwrap();
    assert!(game.characteristics()[&authority].abilities.is_empty());
    pass_until(&mut game, THEM, Step::PrecombatMain);
    if in_hand(&game, THEM, "Plains").is_some() {
        play_as(&mut game, THEM, "Plains");
    }
    cast_as(&mut game, THEM, "Elite Vanguard", None);
    resolve(&mut game);
    assert_eq!(tapped_named(&game, THEM, "Elite Vanguard"), [false]);
}

/// CR 614.12: only effects that already exist modify how a permanent
/// enters. Show and Tell puts my Authority of the Consuls and their Elite
/// Vanguard onto the battlefield at once, so the Vanguard enters untapped.
#[test]
fn authority_of_the_consuls_entering_with_a_creature_doesnt_tap_it() {
    let mut game = deal_both(
        &[
            ("Island", 30),
            ("Show and Tell", 15),
            ("Authority of the Consuls", 15),
        ],
        &[("Plains", 30), ("Elite Vanguard", 30)],
        &[
            ("Island", 3),
            ("Show and Tell", 1),
            ("Authority of the Consuls", 1),
        ],
        &[("Elite Vanguard", 1)],
    );
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Show and Tell", None);
    resolve(&mut game);
    let authority = in_hand(&game, ME, "Authority of the Consuls").unwrap();
    step(&mut game, Answer::Finds(vec![Found::Card(authority)]));
    let vanguard = in_hand(&game, THEM, "Elite Vanguard").unwrap();
    step(&mut game, Answer::Finds(vec![Found::Card(vanguard)]));
    assert!(creature(&game, "Authority of the Consuls").is_some());
    assert_eq!(tapped_named(&game, THEM, "Elite Vanguard"), [false]);
}

/// CR 614.12: the replacement that applies is read off what already
/// exists, not off the entering permanent's own effect on others. Under
/// my Opalescence their Humility would be a creature, so my Authority of
/// the Consuls taps it, though Humility takes Authority's abilities away
/// once it is on the battlefield.
#[test]
fn authority_of_the_consuls_taps_a_humility_that_will_take_its_abilities() {
    let mut game = deal_both(
        &[
            ("Plains", 40),
            ("Authority of the Consuls", 10),
            ("Opalescence", 10),
        ],
        &[("Plains", 30), ("Humility", 30)],
        &[
            ("Plains", 4),
            ("Authority of the Consuls", 1),
            ("Opalescence", 1),
        ],
        &[("Plains", 4), ("Humility", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Authority of the Consuls", None);
    resolve(&mut game);
    for _ in 0..3 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Plains");
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Plains");
    }
    cast(&mut game, "Opalescence", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Humility", None);
    resolve(&mut game);
    let humility = creature(&game, "Humility").unwrap();
    assert!(game.permanents()[&humility].tapped, "it enters tapped");
    let authority = creature(&game, "Authority of the Consuls").unwrap();
    assert!(game.characteristics()[&authority].abilities.is_empty());
}

/// Magmatic Hellkite on my fourth turn, its enters trigger destroying
/// their Ancient Tomb, and the basic land they find, a Plains, entering
/// tapped with a stun counter on it. They hold Burst of Energy and two
/// untapped Plains; I have priority after the trigger.
fn hellkite_stuns_their_plains() -> (Game, ObjectId) {
    let mut game = deal_both(
        &[("Mountain", 40), ("Magmatic Hellkite", 20)],
        &[
            ("Plains", 30),
            ("Ancient Tomb", 10),
            ("Burst of Energy", 20),
        ],
        &[("Mountain", 4), ("Magmatic Hellkite", 1)],
        &[("Plains", 2), ("Ancient Tomb", 1), ("Burst of Energy", 2)],
    );
    play(&mut game, "Mountain");
    for land in ["Plains", "Plains", "Ancient Tomb"] {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, land);
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Mountain");
    }
    let tomb = creature(&game, "Ancient Tomb").unwrap();
    cast(&mut game, "Magmatic Hellkite", None);
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    step(&mut game, Answer::Targets(vec![Target::Object(tomb)]));
    let Decision::Search { player, known, .. } = resolve(&mut game) else {
        panic!("their search: {:?}", game.decision())
    };
    assert_eq!(player, THEM);
    assert!(creature(&game, "Ancient Tomb").is_none(), "destroyed");
    let plains = known
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Plains"))
        .unwrap();
    step(&mut game, Answer::Find(Found::Card(plains)));
    let id = face_down_of(&game, plains);
    assert!(game.permanents()[&id].tapped);
    assert_eq!(game.counters_on(id, &Counter::Stun), 1);
    (game, id)
}

/// CR 122.1d, 122.6, 502.3: the Plains Magmatic Hellkite's controller
/// found enters with a stun counter, so in their next untap step the
/// counter comes off instead of the Plains untapping, and it untaps in the
/// one after.
#[test]
fn magmatic_hellkite_s_stunned_land_skips_one_untap_step() {
    let (mut game, plains) = hellkite_stuns_their_plains();
    pass_until(&mut game, THEM, Step::Upkeep);
    assert!(game.permanents()[&plains].tapped, "stunned");
    assert_eq!(game.counters_on(plains, &Counter::Stun), 0);
    pass_until(&mut game, ME, Step::Upkeep);
    pass_until(&mut game, THEM, Step::Upkeep);
    assert!(!game.permanents()[&plains].tapped);
}

/// CR 122.1d: Burst of Energy's "Untap target permanent." on a stunned
/// Plains removes the stun counter instead; a second Burst untaps it.
#[test]
fn untapping_a_stunned_permanent_removes_a_stun_counter_instead() {
    let (mut game, plains) = hellkite_stuns_their_plains();
    let d = step(&mut game, Answer::Act(Action::Pass));
    assert!(
        matches!(d, Decision::Priority { player: THEM, .. }),
        "{d:?}"
    );
    cast_as(
        &mut game,
        THEM,
        "Burst of Energy",
        Some(vec![Target::Object(plains)]),
    );
    resolve(&mut game);
    assert!(game.permanents()[&plains].tapped, "the counter instead");
    assert_eq!(game.counters_on(plains, &Counter::Stun), 0);
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Burst of Energy",
        Some(vec![Target::Object(plains)]),
    );
    resolve(&mut game);
    assert!(!game.permanents()[&plains].tapped);
}

/// CR 122.1c: a shield counter has rules of its own, so a card putting a
/// permanent onto the battlefield with one is refused rather than given
/// a counter that does nothing.
#[test]
fn entering_with_a_counter_of_unknown_rules_is_refused() {
    let refused = Game::runs(&card("Shielded Search")).unwrap_err();
    assert_eq!(refused.node, "entering with a shield counter");
    Game::runs(&card("Magmatic Hellkite")).expect("a stun counter runs");
}

/// CR 508.1k, 509.1g, 511.3: "Attacking or blocking creatures you
/// control get +1/+1." pumps my Savannah Lions while it attacks and while
/// it blocks, and not out of combat.
#[test]
fn an_anthem_over_attacking_or_blocking_creatures_reads_combat() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Savannah Lions", 15),
            ("Shieldwall Banner", 15),
        ],
        &[("Plains", 40), ("Savannah Lions", 20)],
        &[
            ("Plains", 2),
            ("Savannah Lions", 1),
            ("Shieldwall Banner", 1),
        ],
        &[("Plains", 1), ("Savannah Lions", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let mine = creature(&game, "Savannah Lions").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Plains");
    cast_as(&mut game, THEM, "Savannah Lions", None);
    resolve(&mut game);
    let theirs = game
        .permanents()
        .iter()
        .find(|(id, p)| **id != mine && game.card(p.card).unwrap().name == "Savannah Lions")
        .map(|(id, _)| *id)
        .unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Shieldwall Banner", None);
    resolve(&mut game);
    assert_eq!(pt_of(&game, mine), pt(2, 1), "out of combat");
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(mine, THEM)]));
    assert_eq!(pt_of(&game, mine), pt(3, 2), "attacking");
    through_combat(&mut game);
    assert_eq!(pt_of(&game, mine), pt(2, 1), "after combat");
    // Untapped in my next untap step, to block on the turn after.
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    let (can, _) = to_attackers(&mut game);
    assert_eq!(can, vec![theirs]);
    step(&mut game, Answer::Attack(vec![(theirs, ME)]));
    while !matches!(game.decision(), Decision::Blockers { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(mine, theirs)]));
    assert_eq!(pt_of(&game, mine), pt(3, 2), "blocking");
    assert_eq!(pt_of(&game, theirs), pt(2, 1), "not mine");
}

/// "If that nonbasic land was a Desert" of a "target land": "that
/// nonbasic land" says more than the target does, so it isn't read as the
/// target and the card is refused.
#[test]
fn an_if_on_a_narrower_reference_than_its_target_is_refused() {
    let refused = Game::runs(&card("Narrow Sands")).unwrap_err();
    assert_eq!(
        refused.node,
        "a card bound as the ability was put on the stack"
    );
    Game::runs(&card("Choking Sands")).expect("its reference restates its target");
}

/// "If it was red", of a target spell: a spell countered has left
/// the stack, and no last known spell is read here, so it is refused.
#[test]
fn an_if_on_what_a_target_spell_was_is_refused() {
    let refused = Game::runs(&card("Hindsight Denial")).unwrap_err();
    assert_eq!(refused.node, "If(Past) of other than a target permanent");
}

/// Ionize's "Counter target spell. Ionize deals 2 damage to that spell's
/// controller.": the spell countered has left the stack, and its
/// controller isn't read from there, so it is refused rather than deal
/// none.
#[test]
fn damage_to_a_target_spells_controller_is_refused() {
    let refused = Game::runs(&card("Ionize")).unwrap_err();
    assert_eq!(
        refused.node,
        "damage to the controller of other than a target permanent"
    );
}

/// CR 603.10a: a dies trigger sees what died as it last existed, which
/// doesn't keep whether it was attacking or blocking. Kardur,
/// Doomscourge's "Whenever an attacking creature dies" refuses rather
/// than never trigger.
#[test]
fn a_dies_trigger_on_an_attacking_creature_is_refused() {
    for name in ["Doomscourge Echo", "Melee Witness"] {
        let refused = Game::runs(&card(name)).unwrap_err();
        assert_eq!(
            refused.node, "a dies trigger on a creature in combat",
            "{name}"
        );
    }
}

/// CR 122.1d, 701.26b: in response to nothing, after their Magmatic
/// Hellkite stunned the Island I found, Frantic Search's "Untap up to
/// three lands" chosen on it removes the stun counter instead, while the
/// other two Islands chosen untap.
#[test]
fn frantic_search_on_a_stunned_land_removes_the_counter_instead() {
    let mut game = deal_both(
        &[("Island", 30), ("Ancient Tomb", 10), ("Frantic Search", 20)],
        &[("Mountain", 40), ("Magmatic Hellkite", 20)],
        &[("Island", 3), ("Ancient Tomb", 1), ("Frantic Search", 1)],
        &[("Mountain", 4), ("Magmatic Hellkite", 1)],
    );
    for land in ["Island", "Island", "Island", "Ancient Tomb"] {
        play(&mut game, land);
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
        pass_until(&mut game, ME, Step::PrecombatMain);
    }
    pass_until(&mut game, THEM, Step::PrecombatMain);
    let tomb = creature(&game, "Ancient Tomb").unwrap();
    cast_as(&mut game, THEM, "Magmatic Hellkite", None);
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    step(&mut game, Answer::Targets(vec![Target::Object(tomb)]));
    let Decision::Search {
        player: ME, known, ..
    } = resolve(&mut game)
    else {
        panic!("my search: {:?}", game.decision())
    };
    let island = known
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Island"))
        .unwrap();
    step(&mut game, Answer::Find(Found::Card(island)));
    let stunned = face_down_of(&game, island);
    assert_eq!(game.counters_on(stunned, &Counter::Stun), 1);
    step(&mut game, Answer::Act(Action::Pass));
    cast(&mut game, "Frantic Search", None);
    let Decision::Discard { hand, count, .. } = resolve(&mut game) else {
        panic!("the discard first")
    };
    let d = step(&mut game, Answer::Discard(hand[..count].to_vec()));
    let Decision::UntapUpTo { legal, .. } = d else {
        panic!("{d:?}")
    };
    let chars = game.characteristics();
    let others: Vec<ObjectId> = legal
        .iter()
        .copied()
        .filter(|o| *o != stunned && chars[o].controller == ME)
        .collect();
    assert_eq!(others.len(), 3, "the three Islands it was cast with");
    step(
        &mut game,
        Answer::Untap(vec![stunned, others[0], others[1]]),
    );
    assert!(game.permanents()[&stunned].tapped, "the counter instead");
    assert_eq!(game.counters_on(stunned, &Counter::Stun), 0);
    assert!(!game.permanents()[&others[0]].tapped);
    assert!(!game.permanents()[&others[1]].tapped);
}

/// CR 122.1d: only a permanent that would become untapped has the stun
/// counter removed instead. Burst of Energy's "Untap target permanent." on
/// their untapped, stunned Forest leaves the counter on it.
#[test]
fn untapping_an_untapped_stunned_permanent_keeps_its_counter() {
    let mut game = deal_both(
        &[("Plains", 30), ("Stun Dart", 15), ("Burst of Energy", 15)],
        &[("Forest", 60)],
        &[("Plains", 2), ("Stun Dart", 1), ("Burst of Energy", 1)],
        &[("Forest", 1)],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    let forest = creature(&game, "Forest").unwrap();
    cast(&mut game, "Stun Dart", Some(vec![Target::Object(forest)]));
    resolve(&mut game);
    assert_eq!(game.counters_on(forest, &Counter::Stun), 1);
    cast(
        &mut game,
        "Burst of Energy",
        Some(vec![Target::Object(forest)]),
    );
    resolve(&mut game);
    assert!(!game.permanents()[&forest].tapped);
    assert_eq!(game.counters_on(forest, &Counter::Stun), 1, "kept");
}

/// CR 614.12a, 122.6: Temple Garden's "As this land enters, you may pay 2
/// life" is a choice made before it enters, which the engine doesn't ask
/// for a permanent entering with counters: refused by name, not entered
/// without the choice.
#[test]
fn a_land_choosing_as_it_enters_with_counters_is_refused() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Temple Garden", 20),
            ("Countered Search", 20),
        ],
        &[("Forest", 60)],
        &[("Forest", 1), ("Countered Search", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Countered Search", None);
    let Decision::Search { known, .. } = resolve(&mut game) else {
        panic!("{:?}", game.decision())
    };
    let garden = known
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == "Temple Garden"))
        .unwrap();
    match game.step(Answer::Find(Found::Card(garden))) {
        Err(Rejected::Refused { refusal, .. }) => assert_eq!(
            refusal.node,
            "ToBattlefield with counters of a card choosing as it enters"
        ),
        other => panic!("{other:?}"),
    }
}

/// Two Hooded Brawlers and a Grizzly Bears of mine on the battlefield, no
/// longer summoning sick, on my fifth turn, declared as attackers: at the
/// choice of which to exert.
fn brawlers_attack() -> (Game, [ObjectId; 3]) {
    let mut game = deal(
        &[
            ("Forest", 40),
            ("Hooded Brawler", 10),
            ("Grizzly Bears", 10),
        ],
        &[("Island", 60)],
        &[("Forest", 4), ("Hooded Brawler", 2), ("Grizzly Bears", 1)],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Hooded Brawler", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Forest");
    cast(&mut game, "Hooded Brawler", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let mut brawlers = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Hooded Brawler")
        })
        .map(|(id, _)| *id);
    let (a, b) = (brawlers.next().unwrap(), brawlers.next().unwrap());
    let bears = creature(&game, "Grizzly Bears").unwrap();
    to_attackers(&mut game);
    let d = step(
        &mut game,
        Answer::Attack(vec![(a, THEM), (b, THEM), (bears, THEM)]),
    );
    let Decision::Exert { player, can } = d else {
        panic!("{d:?}")
    };
    assert_eq!(player, ME);
    assert_eq!(can, vec![a, b], "the Bears has no exert");
    (game, [a, b, bears])
}

/// CR 701.43a, 701.43d, 607.2h: a Hooded Brawler exerted as it attacks
/// gets +2/+2 by its "When you do", and doesn't untap during my next
/// untap step, but does in the one after. The other, not exerted, gets
/// nothing and untaps.
#[test]
fn an_exerted_hooded_brawler_grows_and_skips_one_untap_step() {
    let (mut game, [a, b, _]) = brawlers_attack();
    step(&mut game, Answer::Exert(vec![a]));
    assert_eq!(game.stack().len(), 1, "one when-you-do: {:?}", game.stack());
    resolve(&mut game);
    assert_eq!(pt_of(&game, a), pt(5, 4));
    assert_eq!(pt_of(&game, b), pt(3, 2));
    my_next_main(&mut game);
    assert!(game.permanents()[&a].tapped, "exerted");
    assert!(!game.permanents()[&b].tapped);
    my_next_main(&mut game);
    assert!(
        !game.permanents()[&a].tapped,
        "its next untap step was the last"
    );
}

/// CR 508.1g: exerting is a choice; exerting none triggers nothing.
#[test]
fn hooded_brawlers_not_exerted_trigger_nothing() {
    let (mut game, [a, ..]) = brawlers_attack();
    step(&mut game, Answer::Exert(vec![]));
    assert!(game.stack().is_empty(), "{:?}", game.stack());
    my_next_main(&mut game);
    assert!(!game.permanents()[&a].tapped);
}

/// CR 701.43d: only a creature with an exert ability may be exerted.
#[test]
fn exerting_a_creature_without_exert_is_illegal() {
    let (mut game, [_, _, bears]) = brawlers_attack();
    assert!(game.step(Answer::Exert(vec![bears])).is_err());
}

/// CR 701.43d, 607.2h, 115.1: Glorybringer exerted as it attacks, its
/// "When you do, it deals 4 damage to target non-Dragon creature an
/// opponent controls" offers their Giant Spider but not their Dragon
/// Hatchling nor my own Mogg Fanatic, and kills the Spider, whose
/// toughness is 4.
#[test]
fn glorybringer_exerted_deals_4_damage_to_a_non_dragon_creature_of_theirs() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Glorybringer", 10), ("Mogg Fanatic", 10)],
        &[
            ("Mountain", 15),
            ("Forest", 15),
            ("Dragon Hatchling", 15),
            ("Giant Spider", 15),
        ],
        &[("Mountain", 5), ("Glorybringer", 1), ("Mogg Fanatic", 1)],
        &[
            ("Mountain", 2),
            ("Forest", 2),
            ("Dragon Hatchling", 1),
            ("Giant Spider", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Mogg Fanatic", None);
    resolve(&mut game);
    for k in 0..4 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, if k < 2 { "Mountain" } else { "Forest" });
        if k == 1 {
            cast_as(&mut game, THEM, "Dragon Hatchling", None);
            resolve(&mut game);
        }
        if k == 3 {
            cast_as(&mut game, THEM, "Giant Spider", None);
            resolve(&mut game);
        }
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Mountain");
    }
    cast(&mut game, "Glorybringer", None);
    resolve(&mut game);
    let glory = creature(&game, "Glorybringer").unwrap();
    let spider = creature(&game, "Giant Spider").unwrap();
    let hatchling = creature(&game, "Dragon Hatchling").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(glory, THEM)]));
    let d = step(&mut game, Answer::Exert(vec![glory]));
    let Decision::Targets { slots, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(
        slots,
        vec![vec![Target::Object(spider)]],
        "not {hatchling:?}"
    );
    step(&mut game, Answer::Targets(vec![Target::Object(spider)]));
    resolve(&mut game);
    assert!(creature(&game, "Giant Spider").is_none(), "4 damage");
    assert!(creature(&game, "Dragon Hatchling").is_some());
}

/// CR 701.43d: Trueheart Twins' own "You may exert this creature as it
/// attacks." runs, with no "when you do", but its "Whenever you exert a
/// creature" reads any creature its controller exerts, which isn't read
/// yet: the card is refused there, not given a trigger on itself alone.
#[test]
fn a_trigger_on_exerting_any_creature_is_refused() {
    let refused = Game::runs(&card("Trueheart Twins")).unwrap_err();
    assert_eq!(refused.node, "Trigger::When(Event::Exerts)");
    Game::runs(&card("Hooded Brawler")).expect("its own exert runs");
}

/// CR 122.1c, 122.6: a shield counter protects the permanent it is on,
/// a rule the engine doesn't run, so an instruction putting one (Boon of
/// Safety) or a creature entering with one (Dapper Shieldmate) is refused
/// rather than given a counter that does nothing. A counter whose name
/// no rule gives meaning still goes on (Oblivion Stone's fate counters).
#[test]
fn putting_a_counter_with_rules_the_engine_doesnt_run_is_refused() {
    let refused = Game::runs(&card("Boon of Safety")).unwrap_err();
    assert_eq!(refused.node, "putting a shield counter");
    let refused = Game::runs(&card("Dapper Shieldmate")).unwrap_err();
    assert_eq!(refused.node, "putting a shield counter");
    Game::runs(&card("Oblivion Stone")).expect("a fate counter has no rules of its own");
}

/// CR 122.1j: Dwalin, Weaponmaster's "Whenever Dwalin enters or attacks,
/// put a hone counter on each Equipment you control." puts one on my
/// Bonesplitter, which gives nothing while it is unattached, and once it
/// equips Dwalin gives +1/+0 beside its own +2/+0.
#[test]
fn a_hone_counter_on_an_equipment_gives_its_creature_plus_1_0() {
    let mut game = deal_both(
        &[
            ("Mountain", 30),
            ("Bonesplitter", 15),
            ("Dwalin, Weaponmaster", 15),
        ],
        &[("Island", 60)],
        &[
            ("Mountain", 3),
            ("Bonesplitter", 1),
            ("Dwalin, Weaponmaster", 1),
        ],
        &[],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Bonesplitter", None);
    resolve(&mut game);
    let splitter = creature(&game, "Bonesplitter").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Dwalin, Weaponmaster", None);
    resolve(&mut game);
    resolve(&mut game);
    assert_eq!(game.counters_on(splitter, &Counter::named("hone")), 1);
    let dwalin = creature(&game, "Dwalin, Weaponmaster").unwrap();
    assert_eq!(pt_of(&game, dwalin), pt(2, 1), "unattached");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    equip_to(&mut game, splitter, dwalin);
    assert_eq!(pt_of(&game, dwalin), pt(5, 1));
}

/// The escape casts offered to me now: each card and the permanent whose
/// grant allows it.
fn escapes(game: &Game) -> Vec<(CardId, ObjectId)> {
    match game.decision() {
        Decision::Priority {
            player: ME,
            actions,
        } => actions
            .iter()
            .filter_map(|a| match a {
                Action::CastEscape(c, by, _) => Some((*c, *by)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// My second turn: a Swamp and a Mountain, `rituals` Dark Rituals cast
/// off the Swamp and resolved, their mana in my pool, and Underworld
/// Breach in hand.
fn rituals_beside_breach(rituals: usize) -> Game {
    let mut game = deal(
        &[
            ("Swamp", 10),
            ("Mountain", 10),
            ("Dark Ritual", 30),
            ("Underworld Breach", 10),
        ],
        &[("Island", 60)],
        &[
            ("Swamp", 1),
            ("Mountain", 1),
            ("Dark Ritual", rituals),
            ("Underworld Breach", 1),
        ],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    for _ in 0..rituals {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Dark Ritual"),
        rituals
    );
    game
}

/// CR 702.138a, 613.1f, 118.9: Underworld Breach's "Each nonland card in
/// your graveyard has escape. The escape cost is equal to the card's mana
/// cost plus exile three other cards from your graveyard." Only once it is
/// on the battlefield is a Dark Ritual in my graveyard offered, for {B}
/// and three of the other Rituals exiled, never itself; and it goes back
/// to my graveyard as it resolves, its mana added.
#[test]
fn underworld_breach_grants_escape_to_the_cards_in_my_graveyard() {
    let mut game = rituals_beside_breach(4);
    assert!(escapes(&game).is_empty(), "no Breach yet");
    cast(&mut game, "Underworld Breach", None);
    resolve(&mut game);
    let breach = creature(&game, "Underworld Breach").expect("entered");
    let offered = escapes(&game);
    let graveyard: Vec<CardId> = game.player(ME).graveyard().iter().copied().collect();
    assert_eq!(offered.len(), 4, "each Ritual: {offered:?}");
    assert!(offered.iter().all(|(_, by)| *by == breach));
    let (ritual, _) = offered[0];
    let n = match game.decision() {
        Decision::Priority { actions, .. } => actions
            .iter()
            .find_map(|a| match a {
                Action::CastEscape(c, _, n) if *c == ritual => Some(*n),
                _ => None,
            })
            .expect("offered"),
        d => panic!("{d:?}"),
    };
    let d = step(
        &mut game,
        Answer::Act(Action::CastEscape(ritual, breach, n)),
    );
    let d = pay_all(&mut game, d);
    let Decision::PayCards {
        count, legal, how, ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert_eq!(
        how,
        chancellor_of_the_spires::lower::PaidWith::ExileFromGraveyard
    );
    assert_eq!(count, 3);
    assert!(!legal.contains(&ritual), "three other cards");
    assert_eq!(legal.len(), 3);
    step(&mut game, Answer::Choose(legal.clone()));
    assert!(legal.iter().all(|r| game.exile().contains(r)));
    assert!(graveyard.iter().all(|c| *c == ritual || legal.contains(c)));
    let pool = *game.player(ME).pool();
    resolve(&mut game);
    assert!(
        game.player(ME).graveyard().contains(&ritual),
        "escape exiles nothing as it resolves"
    );
    assert!(
        game.player(ME).pool().total() > pool.total(),
        "{{B}}{{B}}{{B}}"
    );
}

/// CR 601.2h: three other cards to exile are part of the cost, so with
/// only two Rituals beside the one cast, none is offered; and once the
/// Breach is sacrificed at the end step, none is offered either.
#[test]
fn underworld_breach_offers_no_escape_it_cannot_pay_or_once_it_is_gone() {
    let mut game = rituals_beside_breach(3);
    cast(&mut game, "Underworld Breach", None);
    resolve(&mut game);
    assert!(creature(&game, "Underworld Breach").is_some());
    assert!(escapes(&game).is_empty(), "two others only");

    let mut game = rituals_beside_breach(4);
    cast(&mut game, "Underworld Breach", None);
    resolve(&mut game);
    assert_eq!(escapes(&game).len(), 4);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    assert!(creature(&game, "Underworld Breach").is_none(), "sacrificed");
    my_next_main(&mut game);
    assert!(escapes(&game).is_empty());
}

/// My second turn: `x_spell` cast for X 0 on my first, off its `land`,
/// then three Dark Rituals off my second land, and Underworld Breach
/// cast off the Mountain and the Rituals' mana, resolved: `x_spell` and
/// three other cards in my graveyard.
fn x_spell_under_breach(x_spell: &str, land: &str, other: &str) -> (Game, CardId) {
    let mut game = deal(
        &[
            (land, 10),
            (other, 10),
            ("Dark Ritual", 25),
            (x_spell, 5),
            ("Underworld Breach", 10),
        ],
        &[("Island", 60)],
        &[
            (land, 1),
            (other, 1),
            ("Dark Ritual", 3),
            (x_spell, 1),
            ("Underworld Breach", 1),
        ],
    );
    play(&mut game, land);
    let spell = in_hand(&game, ME, x_spell).expect("dealt");
    let d = step(&mut game, Answer::Act(Action::Cast(spell)));
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    let mut d = step(&mut game, Answer::X(0));
    if matches!(d, Decision::Targets { .. }) {
        d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    }
    let d = pay_all(&mut game, d);
    if let Decision::PayCards { .. } = d {
        step(&mut game, Answer::Choose(Vec::new()));
    }
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, other);
    for _ in 0..3 {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    cast(&mut game, "Underworld Breach", None);
    resolve(&mut game);
    assert!(game.player(ME).graveyard().contains(&spell));
    (game, spell)
}

/// The action casting `card` for the escape a permanent grants it.
fn escape_of(game: &Game, card: CardId) -> Action {
    match game.decision() {
        Decision::Priority { actions, .. } => actions
            .iter()
            .copied()
            .find(|a| matches!(a, Action::CastEscape(c, ..) if *c == card))
            .unwrap_or_else(|| panic!("no escape for it in {actions:?}")),
        d => panic!("{d:?}"),
    }
}

/// CR 107.3a, 702.138a: the escape cost is the card's mana cost, {X} and
/// all, so Blaze cast for it announces its X as it would cast from hand.
#[test]
fn a_spell_cast_for_escape_announces_the_x_of_its_mana_cost() {
    let (mut game, blaze) = x_spell_under_breach("Blaze", "Mountain", "Swamp");
    let escape = escape_of(&game, blaze);
    let d = step(&mut game, Answer::Act(escape));
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
}

/// CR 118.8, 601.2f: Skeletal Scrying's "As an additional cost to cast
/// this spell, exile X cards from your graveyard" beside the escape cost's
/// "exile three other cards from your graveyard" is two exiles of cards
/// the engine can't pay together: offered, and refused by name as it is
/// cast, never left out unsaid.
#[test]
fn an_escape_beside_an_additional_cost_of_its_kind_is_refused() {
    let (mut game, scrying) = x_spell_under_breach("Skeletal Scrying", "Swamp", "Mountain");
    let escape = escape_of(&game, scrying);
    match game.step(Answer::Act(escape)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Skeletal Scrying");
            assert_eq!(
                refusal.node,
                "an escape cost beside an additional cost of its kind"
            );
        }
        r => panic!("{r:?}"),
    }
}

/// My first turn: a Swamp, four Dark Rituals cast off it and resolved,
/// and `breach` cast for {0} and resolved, `more` still in hand.
fn rituals_under(breach: &str, more: &[(&str, usize)]) -> Game {
    let mut me = vec![("Swamp", 10), ("Dark Ritual", 30), (breach, 10)];
    let mut wants = vec![("Swamp", 1), ("Dark Ritual", 4), (breach, 1)];
    for (name, k) in more {
        me.push((name, 10));
        wants.push((name, *k));
    }
    let mut game = deal(&me, &[("Island", 60)], &wants);
    play(&mut game, "Swamp");
    for _ in 0..4 {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    cast(&mut game, breach, None);
    resolve(&mut game);
    assert!(creature(&game, breach).is_some());
    game
}

/// CR 702.138a: a grant of escape to "each creature card in your
/// graveyard" gives none to the Dark Rituals there, though one to
/// instants gives each of them escape.
#[test]
fn a_grant_of_escape_gives_it_only_to_the_cards_it_names() {
    let game = rituals_under("Creature Breach", &[]);
    assert!(escapes(&game).is_empty(), "no creature card there");
    let game = rituals_under("Instant Breach", &[]);
    assert_eq!(escapes(&game).len(), 4);
}

/// CR 101.2: Kunoros's "Players can't cast spells from graveyards" (on a
/// Graveyard Warden) beats the escape a permanent grants.
#[test]
fn a_graveyard_lock_stops_a_grant_of_escape() {
    let mut game = rituals_under("Instant Breach", &[("Graveyard Warden", 1)]);
    assert_eq!(escapes(&game).len(), 4);
    cast(&mut game, "Graveyard Warden", None);
    resolve(&mut game);
    assert!(creature(&game, "Graveyard Warden").is_some());
    assert!(escapes(&game).is_empty(), "the graveyards are closed");
}

/// CR 702.138a: "Each instant card in your graveyard has escape" is said
/// of its controller's graveyard: their grant gives my Dark Rituals none.
#[test]
fn an_opponents_grant_of_escape_gives_my_cards_none() {
    let mut game = deal_both(
        &[("Swamp", 10), ("Dark Ritual", 50)],
        &[("Island", 30), ("Instant Breach", 30)],
        &[("Swamp", 1), ("Dark Ritual", 4)],
        &[("Instant Breach", 1)],
    );
    play(&mut game, "Swamp");
    for _ in 0..4 {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(&mut game, THEM, "Instant Breach", None);
    resolve(&mut game);
    assert!(creature(&game, "Instant Breach").is_some());
    my_next_main(&mut game);
    assert_eq!(named(&game, game.player(ME).graveyard(), "Dark Ritual"), 4);
    assert!(escapes(&game).is_empty(), "their Breach, not mine");
}

/// CR 601.2f, 702.27a: Forbid's "Buyback—Discard two cards" beside the
/// "exile three other cards from your graveyard" of an escape a grant
/// gives it moves cards twice, which the engine can't pay together: the
/// buyback is refused by name, never a panic, and the escape without it
/// still pays.
#[test]
fn a_buyback_beside_an_escape_of_its_kind_is_refused() {
    let mut game = deal(
        &[
            ("Swamp", 10),
            ("Dark Ritual", 30),
            ("Instant Breach", 10),
            ("Zero Forbid", 10),
        ],
        &[("Island", 60)],
        &[
            ("Swamp", 1),
            ("Dark Ritual", 3),
            ("Instant Breach", 1),
            ("Zero Forbid", 1),
        ],
    );
    play(&mut game, "Swamp");
    let forbid = in_hand(&game, ME, "Zero Forbid").expect("dealt");
    let d = step(&mut game, Answer::Act(Action::Cast(forbid)));
    assert!(matches!(d, Decision::Buyback { .. }), "{d:?}");
    let d = step(&mut game, Answer::Buyback(false));
    pay_all(&mut game, d);
    resolve(&mut game);
    for _ in 0..3 {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    cast(&mut game, "Instant Breach", None);
    resolve(&mut game);
    let escape = escape_of(&game, forbid);
    let d = step(&mut game, Answer::Act(escape));
    assert!(matches!(d, Decision::Buyback { .. }), "{d:?}");
    match game.step(Answer::Buyback(true)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Zero Forbid");
            assert_eq!(refusal.node, "a buyback beside a cost of its kind");
        }
        r => panic!("{r:?}"),
    }
    let d = step(&mut game, Answer::Buyback(false));
    let d = pay_all(&mut game, d);
    let Decision::PayCards { count, .. } = d else {
        panic!("{d:?}")
    };
    assert_eq!(count, 3, "the escape's exile alone");
}

/// My second turn: a Swamp and an Island, with Dark Ritual cast off the
/// Swamp on my first turn if `ritual_first_turn`, and on this one if
/// `ritual_now`, then Brain Freeze cast targeting them.
fn brain_freeze(ritual_first_turn: bool, ritual_now: bool) -> Game {
    let mut game = deal(
        &[
            ("Swamp", 10),
            ("Island", 10),
            ("Dark Ritual", 20),
            ("Brain Freeze", 20),
        ],
        &[("Island", 60)],
        &[
            ("Swamp", 1),
            ("Island", 1),
            ("Dark Ritual", 2),
            ("Brain Freeze", 1),
        ],
    );
    play(&mut game, "Swamp");
    if ritual_first_turn {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    my_next_main(&mut game);
    play(&mut game, "Island");
    if ritual_now {
        cast(&mut game, "Dark Ritual", None);
        resolve(&mut game);
    }
    cast(&mut game, "Brain Freeze", Some(vec![Target::Player(THEM)]));
    game
}

fn storm_triggers(game: &Game) -> usize {
    game.stack()
        .iter()
        .filter(|o| {
            matches!(o, StackObject::Trigger { source, .. }
            if game.card(*source).is_some_and(|t| t.name == "Brain Freeze"))
        })
        .count()
}

/// CR 702.40a: Brain Freeze's storm triggers as it is cast, and with no
/// spell cast before it this turn, its trigger copies nothing: the
/// spell alone resolves, "Target player mills three cards."
#[test]
fn storm_with_no_spell_cast_before_it_copies_nothing() {
    let mut game = brain_freeze(false, false);
    assert_eq!(storm_triggers(&game), 1, "{:?}", game.stack());
    assert_eq!(game.stack().len(), 2);
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "the trigger resolved, no copy");
    let library = game.player(THEM).library().len();
    let graveyard = game.player(THEM).graveyard().len();
    resolve(&mut game);
    assert_eq!(game.player(THEM).library().len(), library - 3);
    assert_eq!(game.player(THEM).graveyard().len(), graveyard + 3);
}

/// CR 702.40a: "each other spell that was cast before it this turn": a
/// Dark Ritual cast on my first turn is no spell of this one's.
#[test]
fn storm_counts_only_the_spells_cast_this_turn() {
    let mut game = brain_freeze(true, false);
    assert_eq!(storm_triggers(&game), 1);
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "no copy");
}

/// CR 702.40a, 707.10: with a Dark Ritual cast before it this turn, storm
/// makes one copy of Brain Freeze, which the engine can't make: refused by
/// name as the trigger resolves, never resolved as if it copied nothing.
#[test]
fn storm_with_a_spell_cast_before_it_is_refused() {
    let mut game = brain_freeze(false, true);
    assert_eq!(storm_triggers(&game), 1);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Brain Freeze");
            assert_eq!(refusal.node, "Storm");
        }
        r => panic!("{r:?}"),
    }
}

/// Cast a Zero Forbid from `p`'s hand without its buyback.
fn zero_forbid(game: &mut Game, p: PlayerId) {
    let c = in_hand(game, p, "Zero Forbid").expect("dealt");
    let d = step(game, Answer::Act(Action::Cast(c)));
    assert!(matches!(d, Decision::Buyback { .. }), "{d:?}");
    let d = step(game, Answer::Buyback(false));
    pay_all(game, d);
}

/// CR 702.40a: "cast before it": the count is taken as storm triggers, so
/// a spell cast in response to the trigger isn't one of its copies.
#[test]
fn storm_counts_the_spells_cast_before_it_as_it_triggers() {
    let mut game = deal(
        &[
            ("Swamp", 10),
            ("Island", 10),
            ("Zero Forbid", 20),
            ("Brain Freeze", 20),
        ],
        &[("Island", 60)],
        &[
            ("Swamp", 1),
            ("Island", 1),
            ("Zero Forbid", 1),
            ("Brain Freeze", 1),
        ],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Brain Freeze", Some(vec![Target::Player(THEM)]));
    assert_eq!(storm_triggers(&game), 1);
    zero_forbid(&mut game, ME);
    resolve(&mut game);
    assert_eq!(game.stack().len(), 2, "Brain Freeze and its trigger");
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "the trigger copied nothing");
}

/// CR 702.40a: "each other spell", anyone's: their Zero Forbid, cast
/// before my Brain Freeze in response to it, makes storm copy it once,
/// which is refused by name.
#[test]
fn storm_counts_an_opponents_spell() {
    let mut game = deal_both(
        &[("Swamp", 10), ("Island", 10), ("Brain Freeze", 40)],
        &[("Mountain", 30), ("Zero Forbid", 30)],
        &[("Swamp", 1), ("Island", 1), ("Brain Freeze", 1)],
        &[("Zero Forbid", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    zero_forbid(&mut game, THEM);
    let d = step(&mut game, Answer::Act(Action::Pass));
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    cast(&mut game, "Brain Freeze", Some(vec![Target::Player(THEM)]));
    assert_eq!(storm_triggers(&game), 1);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Brain Freeze");
            assert_eq!(refusal.node, "Storm");
        }
        r => panic!("{r:?}"),
    }
}

/// CR 119.5: Biorhythm's "Each player's life total becomes the number of
/// creatures they control", each counted for themselves: my two Memnites
/// make mine 2, and their one makes theirs 1.
#[test]
fn each_players_life_total_becomes_the_creatures_they_control() {
    let mut game = deal_both(
        &[("Swamp", 20), ("Memnite", 20), ("Zero Biorhythm", 20)],
        &[("Swamp", 30), ("Memnite", 30)],
        &[("Memnite", 2), ("Zero Biorhythm", 1)],
        &[("Memnite", 1)],
    );
    pass_until(&mut game, THEM, Step::PrecombatMain);
    cast_as(&mut game, THEM, "Memnite", None);
    resolve(&mut game);
    my_next_main(&mut game);
    for _ in 0..2 {
        cast(&mut game, "Memnite", None);
        resolve(&mut game);
    }
    assert_eq!(game.player(ME).life(), 20);
    cast(&mut game, "Zero Biorhythm", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 2);
    assert_eq!(game.player(THEM).life(), 1);
}

/// CR 119.5: a life total below what it becomes gains the difference:
/// both at 1 from "Each player's life total becomes 1", my two Memnites
/// then make mine 2, and their none makes theirs 0.
#[test]
fn a_life_total_raised_to_the_creatures_controlled_gains_the_difference() {
    let mut game = deal(
        &[
            ("Swamp", 20),
            ("Memnite", 20),
            ("Zero Sway", 10),
            ("Zero Biorhythm", 10),
        ],
        &[("Swamp", 60)],
        &[("Memnite", 2), ("Zero Sway", 1), ("Zero Biorhythm", 1)],
    );
    cast(&mut game, "Zero Sway", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 1);
    assert_eq!(game.player(THEM).life(), 1);
    for _ in 0..2 {
        cast(&mut game, "Memnite", None);
        resolve(&mut game);
    }
    cast(&mut game, "Zero Biorhythm", None);
    resolve(&mut game);
    assert_eq!(game.player(ME).life(), 2);
    assert_eq!(game.player(THEM).life(), 0);
}

/// CR 509.1b, 514.2: "This creature can't be blocked this turn": their
/// Grizzly Bears can't block it the turn it is activated, and can the
/// next, the restriction ended in cleanup.
#[test]
fn a_creature_that_cant_be_blocked_this_turn_is_blocked_the_next() {
    let mut game = deal_both(
        &[("Swamp", 30), ("Zero Shade", 30)],
        &[("Forest", 30), ("Grizzly Bears", 30)],
        &[("Zero Shade", 1)],
        &[("Forest", 2), ("Grizzly Bears", 1)],
    );
    cast(&mut game, "Zero Shade", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    let shade = creature(&game, "Zero Shade").unwrap();
    let d = activate(&mut game, shade);
    pay_all(&mut game, d);
    resolve(&mut game);
    attack_to_blockers(&mut game, shade);
    assert!(game.step(Answer::Block(vec![(bears, shade)])).is_err());
    step(&mut game, Answer::Block(vec![]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18);
    my_next_main(&mut game);
    attack_to_blockers(&mut game, shade);
    step(&mut game, Answer::Block(vec![(bears, shade)]));
}

/// CR 207.2c, 608.2c: Cabal Ritual's threshold "instead" paragraph: {B}{B}{B}
/// with six or fewer cards in my graveyard as it resolves, {B}{B}{B}{B}{B}
/// with seven or more, a hidden card discarded counted all the same.
#[test]
fn cabal_ritual_adds_five_instead_at_threshold() {
    let mut game = deal(
        &[("Swamp", 30), ("Cabal Ritual", 30)],
        &[("Forest", 60)],
        &[("Swamp", 2), ("Cabal Ritual", 1)],
    );
    play(&mut game, "Swamp");
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let mut seen = (false, false);
    for _ in 0..40 {
        if in_hand(&game, ME, "Cabal Ritual").is_some() {
            let before = game.player(ME).graveyard().len();
            cast(&mut game, "Cabal Ritual", None);
            resolve(&mut game);
            let pool = game.player(ME).pool().to_string();
            if before >= 7 {
                assert_eq!(pool, "{B}{B}{B}{B}{B}", "{before} in the graveyard");
                seen.1 = true;
            } else {
                assert_eq!(pool, "{B}{B}{B}", "{before} in the graveyard");
                seen.0 = true;
            }
            if seen.0 && seen.1 {
                return;
            }
        }
        my_next_main(&mut game);
    }
    panic!("never cast both ways: {seen:?}");
}

/// A threshold "instead" is asked once for each instruction it chooses
/// between, so only after one that moves no card to a graveyard: after a
/// draw, which dredge can replace with a mill (CR 702.52a), it is refused
/// by name.
#[test]
fn a_threshold_instead_after_a_draw_is_refused() {
    let game = deal(
        &[("Island", 30), ("Threshold Insight", 30)],
        &[("Forest", 60)],
        &[("Threshold Insight", 1)],
    );
    let c = in_hand(&game, ME, "Threshold Insight").unwrap();
    let refusal = game.refusal(c).expect("refused");
    assert_eq!(
        refusal.node,
        "an instead, for your graveyard, after what may change it"
    );
}

/// CR 115.7a: Misdirection changes my Lightning Bolt's target, as it
/// resolves, to one of the other targets legal for the Bolt, and the one
/// it becomes the target of becomes targeted, as the rulings on
/// Misdirection say: my Frost Walker's "When this creature becomes the
/// target of a spell or ability, sacrifice it." triggers.
#[test]
fn misdirection_s_new_target_becomes_the_target_of_the_spell() {
    let mut game = deal_both(
        &[
            ("Island", 20),
            ("Mountain", 20),
            ("Frost Walker", 10),
            ("Lightning Bolt", 10),
        ],
        &[("Island", 40), ("Misdirection", 20)],
        &[
            ("Island", 2),
            ("Mountain", 1),
            ("Frost Walker", 1),
            ("Lightning Bolt", 1),
        ],
        &[("Island", 5), ("Misdirection", 1)],
    );
    play(&mut game, "Island");
    for turn in 0..5 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Island");
        my_next_main(&mut game);
        match turn {
            0 => {
                play(&mut game, "Island");
                cast(&mut game, "Frost Walker", None);
                resolve(&mut game);
            }
            1 => play(&mut game, "Mountain"),
            _ => {}
        }
    }
    let walker = creature(&game, "Frost Walker").unwrap();
    let bolt = in_hand(&game, ME, "Lightning Bolt").unwrap();
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    assert_eq!(game.stack().len(), 1, "the Walker isn't its target");
    step(&mut game, Answer::Act(Action::Pass));
    cast_as(
        &mut game,
        THEM,
        "Misdirection",
        Some(vec![Target::Spell(bolt)]),
    );
    let Decision::ChangeTarget {
        player, options, ..
    } = resolve(&mut game)
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, THEM);
    assert!(options.contains(&Target::Object(walker)), "{options:?}");
    assert!(options.contains(&Target::Player(ME)), "{options:?}");
    assert!(!options.contains(&Target::Player(THEM)), "the target now");
    step(&mut game, Answer::NewTarget(Target::Object(walker)));
    assert!(
        matches!(game.stack().back(), Some(StackObject::Trigger { .. })),
        "the Walker's trigger: {:?}",
        game.stack()
    );
    assert!(game.stack().iter().any(|o| matches!(o,
        StackObject::Spell { card, targets, .. }
            if *card == bolt && *targets == vec![Target::Object(walker)])));
}

/// CR 701.59b settles only a player given the choice to collect evidence:
/// outside a "may", it is an instruction they may be unable to follow, and
/// is refused.
#[test]
fn collect_evidence_outside_a_may_is_refused() {
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        ..card("Lamplight Phoenix")
    };
    let (refused, _) = Game::reads(&with("When this creature enters, collect evidence 4."));
    assert_eq!(
        refused.expect("refused").node,
        "collect evidence outside a \"may\""
    );
    let (refused, _) = Game::reads(&with(
        "When this creature enters, you may collect evidence 4. If you do, draw a card.",
    ));
    assert!(refused.is_none(), "{refused:?}");
}

/// CR 602.2b, 601.2h, 400.7: "Sacrifice a creature: …the sacrificed
/// creature's power" reads the one permanent the cost sacrificed, as it
/// last existed. An instruction acting on that permanent, gone, is
/// refused rather than left to do nothing.
#[test]
fn the_sacrificed_creature_is_the_one_the_cost_sacrificed() {
    let (refused, _) = Game::reads(&card("Altar of Dementia"));
    assert!(refused.is_none(), "{refused:?}");
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        ..card("Altar of Dementia")
    };
    let (refused, dormant) =
        Game::reads(&with("Sacrifice a creature: Tap the sacrificed creature."));
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(
        dormant,
        ["an activated ability: an instruction acting on the sacrificed permanent"]
    );
}

/// CR 508.1c, 509.1b, 611.3a: Kirtar's Desire's "Enchanted creature can't
/// attack." and its threshold "Enchanted creature can't block as long as
/// there are seven or more cards in your graveyard". The Raging Goblin it
/// enchants is never offered as an attacker. It may block Savannah Lions
/// while the Desire's controller has fewer than seven cards in their
/// graveyard, and not once they have seven. The Goblin's controller plays
/// a land each turn, and has fewer than seven when the Aura's controller
/// has seven, so the count is the Aura controller's graveyard, not theirs.
/// The Lions, the Aura controller's own creature, attack: the filter is
/// the enchanted creature alone.
#[test]
fn kirtars_desire_stops_attacks_and_at_threshold_blocks() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Savannah Lions", 15),
            ("Kirtar's Desire", 15),
        ],
        &[("Mountain", 50), ("Raging Goblin", 10)],
        &[("Plains", 2), ("Savannah Lions", 1), ("Kirtar's Desire", 1)],
        &[("Mountain", 2), ("Raging Goblin", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    // Unenchanted, it has haste and may attack.
    while !matches!(game.decision(), Decision::Attackers { .. }) {
        step(&mut game, Answer::Act(Action::Pass));
    }
    let Decision::Attackers { can, .. } = game.decision() else {
        unreachable!()
    };
    assert_eq!(can, vec![goblin]);
    step(&mut game, Answer::Attack(vec![]));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(
        &mut game,
        "Kirtar's Desire",
        Some(vec![Target::Object(goblin)]),
    );
    resolve(&mut game);
    let desire = creature(&game, "Kirtar's Desire").expect("the Desire entered");
    assert_eq!(game.attached_to(desire), Some(goblin));
    // My combat: the Lions attack, and whether the Goblin may block.
    let attack = |game: &mut Game| {
        let (can, _) = to_attackers(game);
        assert_eq!(can, vec![lions], "my own creature isn't enchanted");
        step(game, Answer::Attack(vec![(lions, THEM)]));
        let mut offered = false;
        while game.step_now() <= Step::EndOfCombat {
            match game.decision() {
                Decision::Blockers { can, .. } => {
                    offered = can.contains(&goblin);
                    step(game, Answer::Block(vec![]));
                }
                Decision::Priority { .. } => {
                    step(game, Answer::Act(Action::Pass));
                }
                d => panic!("{d:?}"),
            }
        }
        offered
    };
    assert!(game.player(ME).graveyard().len() < 7);
    assert!(attack(&mut game), "no block below threshold");
    for _ in 0..30 {
        // Their turn: a land if they have one, and never an attack.
        pass_until(&mut game, THEM, Step::PrecombatMain);
        if in_hand(&game, THEM, "Mountain").is_some() {
            play_as(&mut game, THEM, "Mountain");
        }
        while game.active() == THEM {
            match game.decision() {
                Decision::Attackers { .. } => panic!("the enchanted Goblin offered to attack"),
                Decision::Discard { count, hand, .. } => {
                    step(&mut game, Answer::Discard(hand[..count].to_vec()));
                }
                _ => {
                    step(&mut game, Answer::Act(Action::Pass));
                }
            }
        }
        pass_until(&mut game, ME, Step::PrecombatMain);
        if game.player(ME).graveyard().len() >= 7 {
            assert!(game.player(THEM).graveyard().len() < 7);
            assert!(!attack(&mut game), "a block at threshold");
            return;
        }
    }
    panic!("never reached threshold");
}

/// A combat restriction under an "as long as" the game doesn't read
/// (CR 611.3a) is refused by name, never read as always or never.
#[test]
fn a_combat_restriction_as_long_as_an_unread_condition_is_refused() {
    let refused = Game::runs(&card("Bashful Hatchling")).unwrap_err();
    assert!(
        refused.node.starts_with("a combat restriction as long as"),
        "{}",
        refused.node
    );
}

/// CR 508.1c, 611.3a: Moat's "Creatures without flying can't attack."
/// restrains every player's creatures without flying, its controller's
/// too, and not one with flying: my Suntail Hawk attacks and my Savannah
/// Lions don't, and their Raging Goblin, with haste, isn't offered.
#[test]
fn moat_stops_creatures_without_flying_attacking() {
    let mut game = deal_both(
        &[
            ("Plains", 30),
            ("Savannah Lions", 10),
            ("Suntail Hawk", 10),
            ("Moat", 10),
        ],
        &[("Mountain", 50), ("Raging Goblin", 10)],
        &[
            ("Plains", 4),
            ("Savannah Lions", 1),
            ("Suntail Hawk", 1),
            ("Moat", 1),
        ],
        &[("Mountain", 1), ("Raging Goblin", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Suntail Hawk", None);
    resolve(&mut game);
    let hawk = creature(&game, "Suntail Hawk").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    let (can, _) = to_attackers(&mut game);
    assert_eq!(can.len(), 2, "both, before Moat: {can:?}");
    step(&mut game, Answer::Attack(vec![]));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Moat", None);
    resolve(&mut game);
    assert!(creature(&game, "Moat").is_some());
    let (can, _) = to_attackers(&mut game);
    assert_eq!(
        can,
        vec![hawk],
        "the Hawk flies, the Lions ({lions:?}) don't"
    );
    step(&mut game, Answer::Attack(vec![]));
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    while game.active() == THEM {
        match game.decision() {
            Decision::Attackers { .. } => panic!("the Goblin offered to attack past Moat"),
            Decision::Discard { count, hand, .. } => {
                step(&mut game, Answer::Discard(hand[..count].to_vec()));
            }
            _ => {
                step(&mut game, Answer::Act(Action::Pass));
            }
        }
    }
}

/// CR 603.10a, 701.8a: Wrath of God destroys three creatures at once, a
/// Raging Goblin that entered before Goblin Sharpshooter and one after,
/// and the Sharpshooter's "Whenever a creature dies, untap this
/// creature." triggers for each of the three, itself among them,
/// looking back at the battlefield as it was before the event: one Goblin
/// leaves before the Sharpshooter and one after.
#[test]
fn a_dies_trigger_sees_each_creature_that_dies_beside_it() {
    let mut game = deal_both(
        &[("Plains", 40), ("Wrath of God", 20)],
        &[
            ("Mountain", 40),
            ("Raging Goblin", 10),
            ("Goblin Sharpshooter", 10),
        ],
        &[("Plains", 4), ("Wrath of God", 1)],
        &[
            ("Mountain", 4),
            ("Raging Goblin", 2),
            ("Goblin Sharpshooter", 1),
        ],
    );
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Goblin Sharpshooter", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    my_next_main(&mut game);
    let creatures = |game: &Game| {
        game.permanents()
            .values()
            .filter(|p| {
                game.card(p.card)
                    .is_some_and(|t| t.name == "Raging Goblin" || t.name == "Goblin Sharpshooter")
            })
            .count()
    };
    assert_eq!(creatures(&game), 3);
    cast(&mut game, "Wrath of God", None);
    let d = resolve(&mut game);
    assert_eq!(creatures(&game), 0);
    let Decision::Order { player, triggers } = d else {
        panic!("{d:?}")
    };
    assert_eq!(player, THEM);
    assert_eq!(triggers.len(), 3, "one for each creature that died");
}

/// CR 603.10a: a dies trigger whose filter reads the type its source chose
/// looks back from a source that left beside the creature, and the type
/// chosen isn't kept as it last existed, so Wrath of God destroying the
/// invented Kindred Mourner with the Savannah Lions of its chosen type
/// refuses by name, rather than read the Lions as not of it. The Mourner
/// entered last and leaves first; leaving after the Lions, it would see
/// them die from the battlefield.
#[test]
fn a_dies_trigger_reading_a_source_gone_beside_it_is_refused() {
    let mut game = deal(
        &[
            ("Plains", 40),
            ("Kindred Mourner", 5),
            ("Savannah Lions", 5),
            ("Wrath of God", 10),
        ],
        &[("Mountain", 60)],
        &[
            ("Plains", 4),
            ("Kindred Mourner", 1),
            ("Savannah Lions", 1),
            ("Wrath of God", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Kindred Mourner", None);
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::ChooseCreatureType { .. }), "{d:?}");
    step(&mut game, Answer::CreatureType("Cat".into()));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Wrath of God", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { refusal, .. }) => assert_eq!(
            refusal.node,
            "a dies trigger relative to a source that left beside it"
        ),
        other => panic!("{other:?}"),
    }
}

/// CR 603.10a, 603.4: the invented Goblin Tallyer's "Whenever another
/// Goblin dies, if you control a Plains, you gain 1 life." Destroyed by
/// Wrath of God beside a Raging Goblin that entered before it, it leaves
/// first, and its intervening "if" would read the battlefield before the
/// event, which isn't kept: refused by name. Beside Savannah Lions, no
/// Goblin, it can't trigger, and nothing is refused.
#[test]
fn a_dies_trigger_with_an_if_from_a_source_gone_beside_it_is_refused() {
    for (other, refused) in [("Raging Goblin", true), ("Savannah Lions", false)] {
        let mut game = deal(
            &[
                ("Plains", 30),
                ("Mountain", 10),
                (other, 5),
                ("Goblin Tallyer", 5),
                ("Wrath of God", 10),
            ],
            &[("Swamp", 60)],
            &[
                ("Plains", 3),
                ("Mountain", 1),
                (other, 1),
                ("Goblin Tallyer", 1),
                ("Wrath of God", 1),
            ],
        );
        play(
            &mut game,
            if other == "Raging Goblin" {
                "Mountain"
            } else {
                "Plains"
            },
        );
        cast(&mut game, other, None);
        resolve(&mut game);
        my_next_main(&mut game);
        play(&mut game, "Plains");
        cast(&mut game, "Goblin Tallyer", None);
        resolve(&mut game);
        my_next_main(&mut game);
        play(&mut game, "Plains");
        my_next_main(&mut game);
        play(
            &mut game,
            if other == "Raging Goblin" {
                "Plains"
            } else {
                "Mountain"
            },
        );
        let life = game.player(ME).life();
        cast(&mut game, "Wrath of God", None);
        step(&mut game, Answer::Act(Action::Pass));
        match game.step(Answer::Act(Action::Pass)) {
            Err(Rejected::Refused { refusal, .. }) => {
                assert!(refused, "{other}: {refusal:?}");
                assert_eq!(
                    refusal.node,
                    "a dies trigger relative to a source that left beside it"
                );
            }
            Ok(d) => {
                assert!(!refused, "{other}: {d:?}");
                assert!(game.stack().is_empty(), "{other}: {:?}", game.stack());
                assert_eq!(game.player(ME).life(), life);
            }
            other => panic!("{other:?}"),
        }
    }
}

/// CR 118.9, 601.2b: Snuff Out's "If you control a Swamp, you may pay 4
/// life rather than pay this spell's mana cost." is offered only while its
/// caster controls a Swamp: not with a Plains, nor for their opponent's
/// Swamp. With one, it costs 4 life and no mana, and destroys the Raging
/// Goblin it targets.
#[test]
fn snuff_out_costs_4_life_only_while_you_control_a_swamp() {
    let mut game = deal_both(
        &[("Plains", 20), ("Swamp", 20), ("Snuff Out", 20)],
        &[("Swamp", 20), ("Mountain", 20), ("Raging Goblin", 20)],
        &[("Plains", 1), ("Swamp", 1), ("Snuff Out", 1)],
        &[("Swamp", 1), ("Mountain", 1), ("Raging Goblin", 1)],
    );
    // Whichever is in hand now: the first may be discarded to hand size.
    let offered = |game: &Game| {
        let snuff = in_hand(game, ME, "Snuff Out").expect("in hand");
        let Decision::Priority { actions, .. } = game.decision() else {
            panic!("{:?}", game.decision())
        };
        actions
            .into_iter()
            .find(|a| matches!(a, Action::CastAlternative(c, _) if *c == snuff))
    };
    play(&mut game, "Plains");
    assert!(offered(&game).is_none(), "a Plains isn't a Swamp");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Swamp");
    my_next_main(&mut game);
    assert!(offered(&game).is_none(), "their Swamp isn't mine");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Raging Goblin", None);
    resolve(&mut game);
    let goblin = creature(&game, "Raging Goblin").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Swamp");
    let alt = offered(&game).expect("offered with a Swamp");
    let mut d = step(&mut game, Answer::Act(alt));
    if matches!(d, Decision::Targets { .. }) {
        d = step(&mut game, Answer::Targets(vec![Target::Object(goblin)]));
    }
    while let Decision::Pay { actions, .. } = d {
        let pay = actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .copied()
            .expect("nothing to tap");
        d = step(&mut game, Answer::Pay(pay));
    }
    assert_eq!(game.player(ME).life(), 16);
    assert!(
        game.permanents().values().all(|p| !p.tapped),
        "no land tapped"
    );
    resolve(&mut game);
    assert!(creature(&game, "Raging Goblin").is_none());
}

/// CR 118.9: an alternative cost's "if you control" whose filter reads more
/// than what each permanent is, the invented Brutal Snuff's "a creature
/// with power 4 or greater", leaves the cost dormant by name rather than
/// offering it always or never.
#[test]
fn an_alternative_cost_under_a_condition_on_power_is_dormant() {
    let (refused, dormant) = Game::reads(&card("Brutal Snuff"));
    assert!(refused.is_none(), "{refused:?}");
    assert!(
        dormant
            .iter()
            .any(|d| d.contains("an alternative cost's condition")),
        "{dormant:?}"
    );
}

/// Three of four Mountains played, then Electrodominance cast for X = `x` at
/// them, both players passing so it resolves to its "You may cast a spell
/// with mana value X or less from your hand without paying its mana
/// cost.", Isamaru (mana value 1) and Grizzly Bears (2) in my hand.
fn electrodominance_resolving(x: u32) -> (Game, Decision) {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Electrodominance", 10),
            (ISAMARU, 10),
            ("Grizzly Bears", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 4),
            ("Electrodominance", 1),
            (ISAMARU, 1),
            ("Grizzly Bears", 1),
        ],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let electro = in_hand(&game, ME, "Electrodominance").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(electro)));
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    let d = step(&mut game, Answer::X(x));
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    let d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    pay_all(&mut game, d);
    let d = resolve(&mut game);
    (game, d)
}

/// CR 608.2g, 118.9: Electrodominance's "You may cast a spell with mana
/// value X or less from your hand without paying its mana cost." at X = 1
/// offers Isamaru and neither Grizzly Bears nor a land. Isamaru cast, it
/// is on the stack with no mana paid, Electrodominance finishes resolving
/// into the graveyard after its 1 damage, and the active player gets
/// priority; Isamaru then resolves.
#[test]
fn electrodominance_casts_a_card_of_mana_value_x_or_less_from_the_hand_as_it_resolves() {
    let (mut game, d) = electrodominance_resolving(1);
    let isamaru = in_hand(&game, ME, ISAMARU).unwrap();
    let Decision::CastFromHand {
        player,
        legal,
        unsure,
        ..
    } = d
    else {
        panic!("{d:?}")
    };
    assert_eq!(player, ME);
    assert!(legal.contains(&isamaru));
    assert!(in_hand(&game, ME, "Mountain").is_some(), "a land in hand");
    assert!(
        legal
            .iter()
            .all(|c| game.card(*c).is_some_and(|t| t.name == ISAMARU)),
        "mana value 1 only, and no land"
    );
    assert_eq!(unsure, 0);
    assert_eq!(game.player(THEM).life(), 19);
    let d = step(&mut game, Answer::Pick(Some(isamaru)));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(*owed, ManaCost::default(), "without paying its mana cost");
    let d = pay_all(&mut game, d);
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert!(matches!(
        game.stack().back(),
        Some(StackObject::Spell { card, .. }) if *card == isamaru
    ));
    assert_eq!(game.stack().len(), 1, "Electrodominance has left the stack");
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Electrodominance"),
        1
    );
    resolve(&mut game);
    assert!(creature(&game, ISAMARU).is_some());
    assert!(in_hand(&game, ME, "Grizzly Bears").is_some());
}

/// Grizzly Bears, of mana value 2, isn't a spell X = 1 lets me cast.
#[test]
fn electrodominance_refuses_a_card_of_mana_value_above_x() {
    let (mut game, _) = electrodominance_resolving(1);
    let bears = in_hand(&game, ME, "Grizzly Bears").unwrap();
    assert!(matches!(
        game.step(Answer::Pick(Some(bears))),
        Err(Rejected::Illegal(_))
    ));
}

/// CR 608.2d: none cast, Electrodominance finishes resolving, and the
/// hand is as it was.
#[test]
fn electrodominance_may_cast_nothing() {
    let (mut game, _) = electrodominance_resolving(1);
    let d = step(&mut game, Answer::Pick(None));
    assert!(matches!(d, Decision::Priority { player: ME, .. }), "{d:?}");
    assert!(game.stack().is_empty());
    assert_eq!(
        named(&game, game.player(ME).graveyard(), "Electrodominance"),
        1
    );
    assert!(in_hand(&game, ME, ISAMARU).is_some());
}

/// A cast from the hand of a kind of spell, "a creature spell", is
/// refused by name, never read as any spell.
#[test]
fn a_cast_from_the_hand_of_a_kind_of_spell_is_refused() {
    let refused = Game::runs(&card("Narrow Dominance")).unwrap_err();
    assert_eq!(
        refused.node, "a spell cast from a hand of a kind",
        "{refused:?}"
    );
}

/// My creature `name`, cast on my second turn and killed by their Doom
/// Blade on theirs, in my graveyard; and my next main phase.
fn bladed(game: &mut Game, land: &str, name: &str) -> CardId {
    play(game, land);
    pass_until(game, THEM, Step::PrecombatMain);
    play_as(game, THEM, "Swamp");
    pass_until(game, ME, Step::PrecombatMain);
    play(game, land);
    let c = in_hand(game, ME, name).expect("dealt");
    cast(game, name, None);
    resolve(game);
    let on = creature(game, name).expect("entered");
    pass_until(game, THEM, Step::PrecombatMain);
    play_as(game, THEM, "Swamp");
    cast_as(game, THEM, "Doom Blade", Some(vec![Target::Object(on)]));
    resolve(game);
    assert!(game.player(ME).graveyard().contains(&c));
    pass_until(game, ME, Step::PrecombatMain);
    c
}

fn offers(game: &Game, a: &Action) -> bool {
    matches!(game.decision(), Decision::Priority { actions, .. } if actions.contains(a))
}

/// The permanent of this name that isn't the card `not`: a token copy.
fn token_named(game: &Game, name: &str, not: CardId) -> ObjectId {
    *game
        .permanents()
        .iter()
        .find(|(_, p)| p.card != not && game.card(p.card).is_some_and(|t| t.name == name))
        .map(|(id, _)| id)
        .expect("a token of the name")
}

/// CR 702.129a, 707.9b, 202.3a, 602.5d: Fanatic of Rhonas's "Eternalize
/// {2}{G}{G}" works only from my graveyard and as a sorcery: not in my
/// upkeep, then in my main phase, the card exiled as its cost is paid.
/// Its token is a copy of the card but black, 4/4, with no mana cost and
/// a Zombie besides its Snake Druid.
#[test]
fn eternalize_exiles_the_card_for_a_black_4_4_zombie_copy() {
    let mut game = deal_both(
        &[("Forest", 30), ("Fanatic of Rhonas", 30)],
        &[("Swamp", 30), ("Doom Blade", 30)],
        &[("Forest", 4), ("Fanatic of Rhonas", 1)],
        &[("Swamp", 2), ("Doom Blade", 1)],
    );
    let fanatic = bladed(&mut game, "Forest", "Fanatic of Rhonas");
    let eternalize = Action::CopyFromGraveyard(fanatic);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    pass_until(&mut game, THEM, Step::Upkeep);
    pass_until(&mut game, ME, Step::Upkeep);
    assert!(!offers(&game, &eternalize), "not in my upkeep");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    assert!(offers(&game, &eternalize), "in my main phase");
    let d = step(&mut game, Answer::Act(eternalize));
    assert!(game.exile().contains(&fanatic), "exiled as the cost");
    assert!(!game.player(ME).graveyard().contains(&fanatic));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(*owed, cost("{2}{G}{G}"));
    pay_all(&mut game, d);
    assert!(
        creature(&game, "Fanatic of Rhonas").is_none(),
        "on the stack"
    );
    resolve(&mut game);
    let token = token_named(&game, "Fanatic of Rhonas", fanatic);
    let chars = &game.characteristics()[&token];
    assert_eq!(chars.pt, Some(pt(4, 4)));
    assert_eq!(chars.colors, [Color::Black].into_iter().collect());
    assert_eq!(chars.mana_value, 0);
    let subtypes: Vec<String> = chars.subtypes.iter().map(|t| format!("{t:?}")).collect();
    for t in ["Zombie", "Snake", "Druid"] {
        assert!(
            subtypes.iter().any(|s| s.contains(t)),
            "{t} in {subtypes:?}"
        );
    }
    assert!(game.exile().contains(&fanatic), "the card stays exiled");
}

/// CR 702.128a, 707.9b: Sacred Cat's "Embalm {W}" makes a white copy with
/// no mana cost, a Zombie Cat, its printed 1/1 and lifelink kept.
#[test]
fn embalm_makes_a_white_zombie_copy_with_its_own_size() {
    let mut game = deal_both(
        &[("Plains", 30), ("Sacred Cat", 30)],
        &[("Swamp", 30), ("Doom Blade", 30)],
        &[("Plains", 3), ("Sacred Cat", 1)],
        &[("Swamp", 2), ("Doom Blade", 1)],
    );
    let cat = bladed(&mut game, "Plains", "Sacred Cat");
    let d = step(&mut game, Answer::Act(Action::CopyFromGraveyard(cat)));
    pay_all(&mut game, d);
    resolve(&mut game);
    let token = token_named(&game, "Sacred Cat", cat);
    let chars = &game.characteristics()[&token];
    assert_eq!(chars.pt, Some(pt(1, 1)));
    assert_eq!(chars.colors, [Color::White].into_iter().collect());
    assert_eq!(chars.mana_value, 0);
    assert!(chars.has(chancellor_of_the_spires::model::Keyword::Lifelink));
    let subtypes: Vec<String> = chars.subtypes.iter().map(|t| format!("{t:?}")).collect();
    assert!(
        subtypes.iter().any(|s| s.contains("Zombie")),
        "{subtypes:?}"
    );
    assert!(subtypes.iter().any(|s| s.contains("Cat")), "{subtypes:?}");
}

/// CR 602.5, 702.128a: Pithing Needle naming Sacred Cat stops its embalm
/// in the graveyard; naming another card doesn't.
#[test]
fn pithing_needle_bans_embalm() {
    for (name, banned) in [("Sacred Cat", true), ("Grizzly Bears", false)] {
        let mut game = deal_both(
            &[("Plains", 30), ("Sacred Cat", 15), ("Pithing Needle", 15)],
            &[("Swamp", 30), ("Doom Blade", 30)],
            &[("Plains", 3), ("Sacred Cat", 1), ("Pithing Needle", 1)],
            &[("Swamp", 2), ("Doom Blade", 1)],
        );
        let cat = bladed(&mut game, "Plains", "Sacred Cat");
        cast(&mut game, "Pithing Needle", None);
        let Decision::ChooseName { .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        step(&mut game, Answer::Name(Box::new(card(name))));
        play(&mut game, "Plains");
        assert_eq!(
            offers(&game, &Action::CopyFromGraveyard(cat)),
            !banned,
            "{name}"
        );
    }
}

/// CR 707.9d: eternalize's 4/4 doesn't copy a characteristic-defining
/// ability that defines power and toughness, which the engine can't take
/// out of the card's text, so the copy is refused by name.
#[test]
fn eternalize_on_a_characteristic_defining_power_is_refused() {
    let lhurgoyf = invented("Eternal Lhurgoyf").unwrap();
    let blade = card("Doom Blade");
    let mut game = (0..500)
        .map(|seed| {
            Game::start(Setup {
                format: Format::Constructed,
                decks: vec![
                    DeckCards {
                        library: (0..30)
                            .map(|_| card("Forest"))
                            .chain((0..30).map(|_| lhurgoyf.clone()))
                            .collect(),
                        ..deck(&[])
                    },
                    deck(&[("Swamp", 30), ("Doom Blade", 30)]),
                ],
                mulligans: false,
                seed,
            })
            .unwrap()
        })
        .find(|g| {
            named(g, g.player(ME).hand(), "Forest") >= 3
                && named(g, g.player(ME).hand(), "Eternal Lhurgoyf") >= 1
                && named(g, g.player(THEM).hand(), "Swamp") >= 2
                && named(g, g.player(THEM).hand(), &blade.name) >= 1
        })
        .expect("a seed deals them");
    pass_until(&mut game, ME, Step::PrecombatMain);
    let goyf = bladed(&mut game, "Forest", "Eternal Lhurgoyf");
    let d = step(&mut game, Answer::Act(Action::CopyFromGraveyard(goyf)));
    pay_all(&mut game, d);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Eternal Lhurgoyf");
            assert_eq!(
                refusal.node,
                "a copy that sets what a characteristic-defining ability defines"
            );
        }
        other => panic!("{other:?}"),
    }
}

/// Embalm for a cost the engine can't pay, an {X}, is carried and never
/// offered, by its bare name, which a replay's line refuses by.
#[test]
fn embalm_for_an_x_is_carried_and_never_offered() {
    let hound = invented("Embalmed Hound").unwrap();
    assert!(!Game::copies_from_graveyard(&hound));
    assert_eq!(Game::dormant_of(&hound), vec!["embalm".to_string()]);
    assert!(Game::copies_from_graveyard(&card("Sacred Cat")));
}

/// The loyalty abilities `walker` offers now, by the cost their text
/// starts with: "+1", "−X", "−4".
fn loyalty_offered(game: &Game, walker: ObjectId) -> Vec<(String, Action)> {
    let Decision::Priority { actions, .. } = game.decision() else {
        return Vec::new();
    };
    let card = game.permanents()[&walker].card;
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Activate(x) if x.source == walker => {
                let Ability::Unread(n) = x.ability else {
                    return None;
                };
                let text = game.ability_text(card, n)?;
                Some((text.split_once(':')?.0.to_string(), *a))
            }
            _ => None,
        })
        .collect()
}

fn loyalty_ability(game: &Game, walker: ObjectId, cost: &str) -> Action {
    loyalty_offered(game, walker)
        .into_iter()
        .find(|(c, _)| c == cost)
        .unwrap_or_else(|| panic!("{cost} not offered"))
        .1
}

fn costs(game: &Game, walker: ObjectId) -> Vec<String> {
    loyalty_offered(game, walker)
        .into_iter()
        .map(|(c, _)| c)
        .collect()
}

/// CR 306.5b: a planeswalker enters with its printed loyalty in loyalty
/// counters. CR 606.3: its loyalty abilities are activated in its
/// controller's main phase with the stack empty, one of them a turn;
/// CR 606.4: a +1 puts a counter on it as it is activated. CR 606.6: its
/// −4 isn't offered with three on it.
#[test]
fn a_planeswalker_enters_with_its_loyalty_and_activates_one_loyalty_ability_a_turn() {
    let mut game = deal(
        &[("Mountain", 25), (WALKER, 20), ("Lightning Bolt", 15)],
        &[("Island", 60)],
        &[("Mountain", 2), (WALKER, 2), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, WALKER, None);
    resolve(&mut game);
    let walker = creature(&game, WALKER).expect("entered");
    assert_eq!(game.counters_on(walker, &Counter::loyalty()), 3);
    assert_eq!(costs(&game, walker), vec!["+1", "−X"]);
    let plus = loyalty_ability(&game, walker, "+1");
    let d = step(&mut game, Answer::Act(plus));
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    assert_eq!(game.counters_on(walker, &Counter::loyalty()), 4);
    resolve(&mut game);
    assert_eq!(game.player(THEM).life(), 19);
    assert!(costs(&game, walker).is_empty(), "one a turn");
    // My upkeep: not my main phase.
    pass_until(&mut game, ME, Step::Upkeep);
    assert!(costs(&game, walker).is_empty(), "my upkeep");
    pass_until(&mut game, ME, Step::PrecombatMain);
    assert_eq!(costs(&game, walker), vec!["+1", "−X", "−4"]);
    // A spell on the stack, none of them.
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Player(THEM)]),
    );
    assert!(costs(&game, walker).is_empty(), "the stack isn't empty");
    resolve(&mut game);
    // CR 606.4: the −4 takes all four off, and it dies (CR 704.5i).
    let hand = game.player(ME).hand().len();
    let minus = loyalty_ability(&game, walker, "−4");
    step(&mut game, Answer::Act(minus));
    assert!(!game.permanents().contains_key(&walker));
    resolve(&mut game);
    assert_eq!(game.player(ME).hand().len(), hand + 1);
    // In their main phase, with priority and the stack empty, a new one
    // of mine offers nothing: it isn't my turn.
    cast(&mut game, WALKER, None);
    resolve(&mut game);
    let walker = creature(&game, WALKER).expect("entered");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    step(&mut game, Answer::Act(Action::Pass));
    assert!(
        matches!(game.decision(), Decision::Priority { player: ME, .. }),
        "{:?}",
        game.decision()
    );
    assert_eq!(game.step_now(), Step::PrecombatMain);
    assert!(costs(&game, walker).is_empty(), "their turn");
}

/// CR 306.5b: a planeswalker enters with its printed loyalty; one printed
/// "X" has none the engine can give it, and is refused by name as it
/// would enter. A "+X" is carried and never offered. CR 306.5a: Ugin, the
/// Spirit Dragon's printed loyalty is the card index's 7.
#[test]
fn a_planeswalker_with_no_printed_loyalty_or_a_plus_x_is_refused_by_name() {
    assert_eq!(card("Ugin, the Spirit Dragon").loyalty, Some(7));
    let (refused, dormant) = Game::reads(&card("Test Plus-X Walker"));
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(dormant, vec!["a loyalty ability: a loyalty cost of +X"]);
    let mut game = deal(
        &[("Mountain", 30), ("Test X Walker", 30)],
        &[("Island", 60)],
        &[("Mountain", 1), ("Test X Walker", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Test X Walker", None);
    step(&mut game, Answer::Act(Action::Pass));
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Test X Walker");
            assert_eq!(refusal.node, "Planeswalker");
        }
        other => panic!("{other:?}"),
    }
}

/// A card that transforms into a planeswalker is refused whole: the
/// loyalty a face turned up enters with is read from no transforming
/// path yet.
#[test]
fn a_card_transforming_into_a_planeswalker_is_refused() {
    let (refused, _) = Game::reads(&card("Test Squire // Test Knight-Walker"));
    assert_eq!(
        refused.expect("refused").node,
        "its back face: Planeswalker"
    );
}

/// CR 712.8a, 712.8d, 701.27a: a transforming card has only its front
/// face's characteristics until it transforms, so a back face the engine
/// can't run is refused as the card would transform, not before.
/// Concealing Curtains runs as a 0/4 Wall; its "{2}{B}: Transform this
/// creature. Activate only as a sorcery." stops the game by name, the
/// game as it was before the step.
#[test]
fn a_back_face_the_engine_cant_run_is_refused_as_it_transforms() {
    const CURTAINS: &str = "Concealing Curtains // Revealing Eye";
    let (refused, dormant) = Game::reads(&card(CURTAINS));
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(
        dormant,
        vec![
            "its back face, refused as it transforms: the game can't run its triggered \
             ability: Effect::With after RevealHand"
        ]
    );
    let mut game = deal(
        &[("Swamp", 30), (CURTAINS, 30)],
        &[("Island", 60)],
        &[("Swamp", 3), (CURTAINS, 1)],
    );
    play(&mut game, "Swamp");
    cast(&mut game, CURTAINS, None);
    resolve(&mut game);
    let id = creature(&game, CURTAINS).expect("on the battlefield");
    let card_id = game.permanents()[&id].card;
    assert_eq!(game.characteristics()[&id].pt, Some(pt(0, 4)));
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Swamp");
    }
    let d = activate(&mut game, id);
    pay_all(&mut game, d);
    step(&mut game, Answer::Act(Action::Pass));
    let (name, refusal) = match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => (card, refusal),
        other => panic!("{other:?}"),
    };
    assert_eq!(name, "Concealing Curtains");
    assert_eq!(refusal.node, "its back face: Effect::With after RevealHand");
    assert_eq!(game.side_up(card_id), Side::Front);
}

/// CR 702.146a: disturb casts its card transformed from a graveyard,
/// which the engine doesn't yet, so it is carried and never offered;
/// Katilda, Dawnhart Martyr runs as its front face.
#[test]
fn disturb_is_carried_and_never_offered() {
    let (refused, dormant) =
        Game::reads(&card("Katilda, Dawnhart Martyr // Katilda's Rising Dawn"));
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(dormant[0], "disturb");
    assert!(
        dormant[1].starts_with("its back face, refused as it transforms: "),
        "{dormant:?}"
    );
}

/// CR 120.3c: damage dealt to a planeswalker removes that many loyalty
/// counters. CR 606.6, 107.3a: a −X announces X, at most the loyalty on
/// it. CR 704.5i: at 0 loyalty it is put into its owner's graveyard, and
/// its ability resolves without it (CR 113.7a): "each permanent with mana
/// value X or less that's one or more colors" exiles Goblin Guide but not
/// Memnite, which is colorless (CR 105.2c), nor a Mountain.
#[test]
fn damage_removes_loyalty_and_a_minus_x_at_its_last_counter_leaves_it_dead() {
    let mut game = deal(
        &[
            ("Mountain", 25),
            (WALKER, 5),
            ("Lightning Bolt", 10),
            ("Goblin Guide", 10),
            ("Memnite", 10),
        ],
        &[("Island", 60)],
        &[
            ("Mountain", 2),
            (WALKER, 1),
            ("Lightning Bolt", 1),
            ("Goblin Guide", 1),
            ("Memnite", 1),
        ],
    );
    play(&mut game, "Mountain");
    cast(&mut game, WALKER, None);
    resolve(&mut game);
    let walker = creature(&game, WALKER).expect("entered");
    let plus = loyalty_ability(&game, walker, "+1");
    step(&mut game, Answer::Act(plus));
    step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(
        &mut game,
        "Lightning Bolt",
        Some(vec![Target::Object(walker)]),
    );
    resolve(&mut game);
    assert_eq!(game.counters_on(walker, &Counter::loyalty()), 1);
    // CR 120.3e: no damage marked, as on a creature.
    assert_eq!(game.permanents()[&walker].damage, 0);
    cast(&mut game, "Goblin Guide", None);
    resolve(&mut game);
    cast(&mut game, "Memnite", None);
    resolve(&mut game);
    let guide = creature(&game, "Goblin Guide").expect("entered");
    let memnite = creature(&game, "Memnite").expect("entered");
    let minus = loyalty_ability(&game, walker, "−X");
    let d = step(&mut game, Answer::Act(minus));
    assert!(matches!(d, Decision::AnnounceX { .. }), "{d:?}");
    assert!(matches!(
        game.clone().step(Answer::X(2)),
        Err(Rejected::Illegal(_))
    ));
    step(&mut game, Answer::X(1));
    assert!(
        !game.permanents().contains_key(&walker),
        "dead at 0 loyalty before the ability resolves"
    );
    let card = game
        .player(ME)
        .graveyard()
        .iter()
        .copied()
        .find(|c| game.card(*c).is_some_and(|t| t.name == WALKER));
    assert!(card.is_some(), "in my graveyard");
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&guide), "red, mana value 1");
    assert!(game.permanents().contains_key(&memnite), "colorless");
    assert_eq!(
        game.permanents()
            .values()
            .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Mountain"))
            .count(),
        2
    );
}

/// CR 113.6d, 601.2f: Hagra Mauling's "This spell costs {1} less to cast
/// if an opponent controls no basic lands" changes its own cost on the
/// stack: {B} while they control none, my Swamp aside, and {1}{B} once
/// they have played an Island.
#[test]
fn a_spell_costs_less_while_an_opponent_controls_no_basic_lands() {
    let mut game = deal_both(
        &[("Swamp", 40), ("Test Mauling", 20)],
        &[("Island", 60)],
        &[("Swamp", 2), ("Test Mauling", 2)],
        &[("Island", 1)],
    );
    play(&mut game, "Swamp");
    let c = in_hand(&game, ME, "Test Mauling").unwrap();
    let d = step(&mut game.clone(), Answer::Act(Action::Cast(c)));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(owed.to_string(), "{B}");
    cast_card(&mut game, c, None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    pass_until(&mut game, ME, Step::PrecombatMain);
    let islands = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Island"))
        .count();
    assert_eq!(islands, 1, "they played one");
    play(&mut game, "Swamp");
    let c = in_hand(&game, ME, "Test Mauling").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(c)));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(owed.to_string(), "{1}{B}");
}

/// "An opponent" is any one of them still in the game (CR 102.2, 800.4a):
/// with a third player who has no basic land, Test Mauling costs {B}
/// though one opponent has an Island; with that third player gone,
/// drawn from an empty library, it costs {1}{B}.
#[test]
fn an_opponent_with_no_basic_land_is_any_one_still_in_the_game() {
    const THIRD: PlayerId = PlayerId(2);
    for (third, owed, gone) in [(60, "{B}", false), (7, "{1}{B}", true)] {
        let mut game = (0..500)
            .map(|seed| {
                Game::start(Setup {
                    format: Format::Constructed,
                    decks: vec![
                        deck(&[("Swamp", 30), ("Test Mauling", 30)]),
                        deck(&[("Island", 60)]),
                        deck(&[("Island", third)]),
                    ],
                    mulligans: false,
                    seed,
                })
                .unwrap()
            })
            .find(|g| {
                named(g, g.player(ME).hand(), "Swamp") >= 2
                    && named(g, g.player(ME).hand(), "Test Mauling") >= 1
            })
            .expect("a seed deals two Swamps and Test Mauling");
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Swamp");
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Island");
        pass_until(&mut game, ME, Step::PrecombatMain);
        play(&mut game, "Swamp");
        assert_eq!(game.player(THIRD).has_left(), gone);
        let c = in_hand(&game, ME, "Test Mauling").unwrap();
        let d = step(&mut game, Answer::Act(Action::Cast(c)));
        let Decision::Pay { owed: o, .. } = &d else {
            panic!("{d:?}")
        };
        assert_eq!(o.to_string(), owed, "third player gone: {gone}");
    }
}

/// CR 708.2, 702.37c: a spell cast face down has no text, so Test Morph
/// Mauler's own reduction doesn't make its {3} {2}.
#[test]
fn a_face_down_spell_has_no_cost_change_of_its_own() {
    let mut game = deal(
        &[("Swamp", 30), ("Test Morph Mauler", 30)],
        &[("Island", 60)],
        &[("Swamp", 1), ("Test Morph Mauler", 1)],
    );
    play(&mut game, "Swamp");
    let c = in_hand(&game, ME, "Test Morph Mauler").unwrap();
    let d = step(&mut game, Answer::Act(Action::CastFaceDown(c)));
    let Decision::Pay { owed, .. } = &d else {
        panic!("{d:?}")
    };
    assert_eq!(owed.to_string(), "{3}");
}

/// CR 113.6d, 601.2f: Volcanic Salvo's "This spell costs {X} less to
/// cast, where X is the total power of creatures you control": {4}{R}
/// with none, {2}{R} with my Goblin Guide, and still {2}{R} once they
/// have a Goblin Guide of their own.
#[test]
fn a_spell_costs_less_by_the_total_power_of_its_casters_creatures() {
    let mut game = deal_both(
        &[("Mountain", 30), ("Goblin Guide", 15), ("Test Salvo", 15)],
        &[("Mountain", 30), ("Goblin Guide", 30)],
        &[("Mountain", 2), ("Goblin Guide", 1), ("Test Salvo", 1)],
        &[("Mountain", 1), ("Goblin Guide", 1)],
    );
    let owed = |game: &Game| {
        let c = in_hand(game, ME, "Test Salvo").unwrap();
        match game.clone().step(Answer::Act(Action::Cast(c))) {
            Ok(Decision::Pay { owed, .. }) => owed.to_string(),
            other => panic!("{other:?}"),
        }
    };
    play(&mut game, "Mountain");
    assert_eq!(owed(&game), "{4}{R}");
    cast(&mut game, "Goblin Guide", None);
    resolve(&mut game);
    assert_eq!(owed(&game), "{2}{R}");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Goblin Guide", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    assert_eq!(creature_count(&game, "Goblin Guide"), 2);
    assert_eq!(owed(&game), "{2}{R}");
}

fn creature_count(game: &Game, name: &str) -> usize {
    game.permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == name))
        .count()
}

/// A creature with no power the layers give makes "the total power of
/// creatures you control" no number: Test Salvo is refused by name, not
/// cast as if that creature's power were 0.
#[test]
fn a_total_power_read_of_a_creature_with_no_power_is_refused() {
    let mut game = deal(
        &[("Mountain", 30), ("Test Statue", 15), ("Test Salvo", 15)],
        &[("Island", 60)],
        &[("Mountain", 1), ("Test Statue", 1), ("Test Salvo", 1)],
    );
    play(&mut game, "Mountain");
    cast(&mut game, "Test Statue", None);
    resolve(&mut game);
    assert_eq!(creature_count(&game, "Test Statue"), 1);
    let c = in_hand(&game, ME, "Test Salvo").unwrap();
    match game.step(Answer::Act(Action::Cast(c))) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Test Salvo");
            assert_eq!(refusal.node, "power");
        }
        other => panic!("{other:?}"),
    }
}

/// Raven Eagle's "exile up to one target card from a graveyard. If a
/// creature card is exiled this way, create a Clue token": three of them,
/// their graveyard filled with what they discard to hand size. The card
/// exiled is what "this way" reads (CR 608.2c), so their Grizzly Bears
/// makes a Clue and their Island, or no target (CR 115.6), doesn't.
#[test]
fn raven_eagle_investigates_only_for_a_creature_card_it_exiled() {
    let clues = |game: &Game| {
        game.permanents()
            .values()
            .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Clue Token"))
            .count()
    };
    let enter_aiming = |them: &str, pick: &dyn Fn(&Game, &[Target]) -> Target| {
        let mut game = deal(
            &[("Swamp", 30), ("Raven Eagle", 30)],
            &[(them, 60)],
            &[("Swamp", 3), ("Raven Eagle", 1)],
        );
        play(&mut game, "Swamp");
        for _ in 0..2 {
            my_next_main(&mut game);
            play(&mut game, "Swamp");
        }
        assert!(!game.player(THEM).graveyard().is_empty(), "discarded");
        cast(&mut game, "Raven Eagle", None);
        let Decision::Targets { slots, .. } = resolve(&mut game) else {
            panic!("{:?}", game.decision())
        };
        assert!(slots[0].contains(&Target::Nothing));
        let t = pick(&game, &slots[0]);
        step(&mut game, Answer::Targets(vec![t]));
        resolve(&mut game);
        game
    };
    let a_card = |_: &Game, slots: &[Target]| {
        *slots
            .iter()
            .find(|t| matches!(t, Target::Card(_)))
            .expect("a card in their graveyard")
    };
    let game = enter_aiming("Grizzly Bears", &a_card);
    assert_eq!(named(&game, game.exile(), "Grizzly Bears"), 1);
    assert_eq!(clues(&game), 1);
    let game = enter_aiming("Island", &a_card);
    assert_eq!(named(&game, game.exile(), "Island"), 1);
    assert_eq!(clues(&game), 0);
    let game = enter_aiming("Grizzly Bears", &|_, _| Target::Nothing);
    assert!(game.exile().is_empty());
    assert_eq!(clues(&game), 0);
}

/// Raven Eagle's "Whenever you draw your second card each turn, each
/// opponent loses 1 life and you gain 1 life": the draw step's card is my
/// first, and Night's Whisper's two are my second and third, so it
/// triggers once (CR 121.2).
#[test]
fn raven_eagle_triggers_on_my_second_card_of_a_turn_only() {
    let mut game = deal(
        &[("Swamp", 30), ("Raven Eagle", 15), ("Night's Whisper", 15)],
        &[("Island", 60)],
        &[("Swamp", 3), ("Raven Eagle", 1), ("Night's Whisper", 1)],
    );
    play(&mut game, "Swamp");
    for _ in 0..2 {
        my_next_main(&mut game);
        play(&mut game, "Swamp");
    }
    cast(&mut game, "Raven Eagle", None);
    // Its enters trigger, aimed at nothing.
    if let Decision::Targets { .. } = resolve(&mut game) {
        step(&mut game, Answer::Targets(vec![Target::Nothing]));
        resolve(&mut game);
    }
    assert!(game.stack().is_empty());
    my_next_main(&mut game);
    assert_eq!(
        game.player(ME).life(),
        20,
        "a draw step's card is the first"
    );
    cast(&mut game, "Night's Whisper", None);
    resolve(&mut game);
    assert_eq!(game.stack().len(), 1, "one trigger, for the second card");
    resolve(&mut game);
    assert!(game.stack().is_empty());
    assert_eq!(game.player(ME).life(), 18 + 1);
    assert_eq!(game.player(THEM).life(), 19);
}

/// Their two Llanowar Elves and Grizzly Bears, and in my hand a Mountain,
/// an Island, Test Volley and Test Tethers.
fn volley_over_three() -> (Game, [chancellor_of_the_spires::model::ObjectId; 3]) {
    let mut game = deal_both(
        &[
            ("Mountain", 15),
            ("Island", 15),
            ("Test Volley", 15),
            ("Test Tethers", 15),
        ],
        &[
            ("Forest", 40),
            ("Grizzly Bears", 10),
            ("Llanowar Elves", 10),
        ],
        &[
            ("Mountain", 1),
            ("Island", 1),
            ("Test Volley", 1),
            ("Test Tethers", 1),
        ],
        &[("Forest", 3), ("Grizzly Bears", 1), ("Llanowar Elves", 2)],
    );
    play(&mut game, "Mountain");
    for theirs in ["Llanowar Elves", "Grizzly Bears", "Llanowar Elves"] {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Forest");
        cast_as(&mut game, THEM, theirs, None);
        resolve(&mut game);
        pass_until(&mut game, THEM, Step::End);
    }
    my_next_main(&mut game);
    play(&mut game, "Island");
    let mut theirs: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.owner(p.card) == THEM && game.card(p.card).is_some_and(|t| t.name != "Forest")
        })
        .map(|(o, _)| *o)
        .collect();
    theirs.sort_by_key(|o| game.card(game.permanents()[o].card).unwrap().name.clone());
    let [bears, elf1, elf2] = theirs[..] else {
        panic!("{theirs:?}")
    };
    (game, [bears, elf1, elf2])
}

/// CR 115.3, 120.2b: Volcanic Salvo's "deals 6 damage to each of up to
/// two target creatures and/or planeswalkers", for 2 at {R}: two slots of
/// one word "target", each up to one and neither a player, which can't
/// hold one creature twice; Grizzly Bears and one Llanowar Elves die at
/// once and the other Elves lives.
#[test]
fn test_volley_deals_its_damage_to_each_of_up_to_two_targets() {
    let (mut game, [bears, elf1, elf2]) = volley_over_three();
    let volley = in_hand(&game, ME, "Test Volley").unwrap();
    let Decision::Targets { slots, .. } = step(&mut game, Answer::Act(Action::Cast(volley))) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(slots.len(), 2);
    let forest = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Forest"))
        .map(|(o, _)| *o)
        .expect("their Forest");
    for s in &slots {
        assert!(s.contains(&Target::Nothing), "up to two");
        assert!(!s.contains(&Target::Object(forest)), "not a creature");
        assert!(s.contains(&Target::Object(elf1)));
        assert!(!s.iter().any(|t| matches!(t, Target::Player(_))));
    }
    let t = Target::Object;
    assert!(game
        .step(Answer::Targets(vec![t(bears), t(bears)]))
        .is_err());
    let mut d = step(&mut game, Answer::Targets(vec![t(bears), t(elf1)]));
    while let Decision::Pay { actions, .. } = d {
        d = step(&mut game, Answer::Pay(actions[0]));
    }
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&bears), "dead");
    assert!(!game.permanents().contains_key(&elf1), "dead");
    assert!(game.permanents().contains_key(&elf2), "not a target");
}

/// CR 115.6: up to two, one of them chosen: only that one is dealt
/// damage.
#[test]
fn test_volley_with_one_target_deals_only_it_damage() {
    let (mut game, [bears, elf1, elf2]) = volley_over_three();
    cast(
        &mut game,
        "Test Volley",
        Some(vec![Target::Nothing, Target::Object(elf2)]),
    );
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&elf2), "dead");
    assert!(game.permanents().contains_key(&bears));
    assert!(game.permanents().contains_key(&elf1));
}

/// CR 601.2c, 603.3d: an exact "two target creatures" is refused, since
/// whether two distinct ones can be chosen is no one slot's to say.
#[test]
fn exactly_two_target_permanents_is_refused() {
    let tap_two = CardText {
        oracle: Oracle::OneFace("Tap two target creatures.".into()),
        ..card("Test Tethers")
    };
    let (refused, _) = Game::reads(&tap_two);
    assert_eq!(
        refused.expect("refused").node,
        "exactly some target permanents"
    );
    let (refused, _) = Game::reads(&card("Test Tethers"));
    assert!(refused.is_none(), "{refused:?}");
}

/// CR 115.3, 701.26a: Choking Tethers' "Tap up to four target creatures",
/// at {U}: four slots, three of them their creatures, all tapped.
#[test]
fn test_tethers_taps_each_of_its_targets() {
    let (mut game, [bears, elf1, elf2]) = volley_over_three();
    let t = Target::Object;
    cast(
        &mut game,
        "Test Tethers",
        Some(vec![t(elf1), Target::Nothing, t(bears), t(elf2)]),
    );
    resolve(&mut game);
    for o in [bears, elf1, elf2] {
        assert!(game.permanents()[&o].tapped, "tapped");
    }
}

/// CR 406.3, 400.7, 611.2a: Feldon, Ronom Excavator's "Whenever Feldon is
/// dealt damage, exile that many cards from the top of your library.
/// Choose one of them. Until the end of your next turn, you may play that
/// card.": Shocked, it dies, and its trigger still exiles my top two
/// face up, I choose the second, and only that one may be played.
#[test]
fn feldon_exiles_as_many_as_it_was_dealt_and_one_chosen_may_be_played() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Feldon, Ronom Excavator", 15),
            ("Shock", 15),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 3),
            ("Feldon, Ronom Excavator", 1),
            ("Shock", 1),
        ],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    cast(&mut game, "Feldon, Ronom Excavator", None);
    resolve(&mut game);
    let feldon = creature(&game, "Feldon, Ronom Excavator").expect("cast");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let two: Vec<CardId> = game.player(ME).library().iter().take(2).copied().collect();
    cast(&mut game, "Shock", Some(vec![Target::Object(feldon)]));
    resolve(&mut game);
    assert!(!game.permanents().contains_key(&feldon), "a 2/2 Shocked");
    let d = resolve(&mut game);
    let Decision::ChooseAmong { cards, n, .. } = d else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((cards.clone(), n), (two.clone(), 1));
    for c in &two {
        assert!(game.exile().contains(c), "exiled");
        assert!(!game.exiled_face_down(*c), "face up");
    }
    step(&mut game, Answer::Choose(vec![two[1]]));
    let playable: Vec<CardId> = game.may_play(ME).collect();
    assert_eq!(playable, vec![two[1]]);
}

/// Cards exiled from the top of a library, or one chosen from among them,
/// are in exile: an instruction moving them as found cards, which are read
/// from a library, is refused by name rather than moving nothing.
#[test]
fn cards_exiled_from_the_top_moved_as_found_cards_are_refused() {
    let text = |t: &str| CardText {
        oracle: Oracle::OneFace(t.into()),
        type_line: "Sorcery".into(),
        pt: None,
        ..card("Test Volley")
    };
    let (refused, _) = Game::reads(&text(
        "Exile the top two cards of your library. Choose one of them. Put that card into your hand.",
    ));
    assert_eq!(
        refused.expect("refused").node,
        "cards in exile moved as found cards"
    );
}

/// Living Wish cast on my second turn, its "may" taken: what it brings
/// from outside the game is asked of me.
fn living_wish_asking(companion: Option<&str>) -> (Game, CardId) {
    living_wish_in(Format::Constructed, companion)
}

fn living_wish_in(format: Format, companion: Option<&str>) -> (Game, CardId) {
    let mut wishing = deck(&[("Forest", 40), ("Living Wish", 20)]);
    wishing.companion = companion.map(card);
    let mut them = deck(&[("Mountain", 60)]);
    if format == Format::Commander {
        wishing.commander = vec![card("Omnath, Locus of Mana")];
        them.commander = vec![card("Krenko, Mob Boss")];
    }
    let mut game = (0..500)
        .find_map(|seed| {
            let game = Game::start(Setup {
                format,
                decks: vec![wishing.clone(), them.clone()],
                mulligans: false,
                seed,
            })
            .unwrap();
            let hand = game.player(ME).hand();
            (named(&game, hand, "Forest") >= 2 && named(&game, hand, "Living Wish") >= 1)
                .then_some(game)
        })
        .expect("a seed deals two Forests and Living Wish");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Forest");
    let wish = in_hand(&game, ME, "Living Wish").expect("dealt");
    cast_card(&mut game, wish, None);
    let d = resolve(&mut game);
    assert!(matches!(d, Decision::May { .. }), "{d:?}");
    let d = step(&mut game, Answer::May(true));
    assert!(
        matches!(d, Decision::FromOutside { player: ME, card, .. } if card == wish),
        "{d:?}"
    );
    (game, wish)
}

/// CR 400.11b, 108.3: Living Wish's "You may reveal a creature or land
/// card you own from outside the game and put it into your hand." brings
/// Grizzly Bears into my hand, a card I own, and Living Wish is exiled.
/// An instant isn't one it can bring.
#[test]
fn living_wish_brings_a_creature_card_from_outside_the_game_into_my_hand() {
    let (mut game, wish) = living_wish_asking(None);
    let before = game.player(ME).hand().len();
    let bolt = game.step(Answer::FromOutside(Some(Box::new(card("Lightning Bolt")))));
    assert!(matches!(bolt, Err(Rejected::Illegal(_))), "{bolt:?}");
    step(
        &mut game,
        Answer::FromOutside(Some(Box::new(card("Grizzly Bears")))),
    );
    let hand = game.player(ME).hand();
    assert_eq!(hand.len(), before + 1);
    let bears = in_hand(&game, ME, "Grizzly Bears").expect("brought into my hand");
    assert_eq!(game.owner(bears), ME);
    assert!(game.exile().contains(&wish), "Exile Living Wish.");
    assert!(!game.player(ME).graveyard().contains(&wish));
}

/// CR 400.11b: a land card is one too, and owning none brings nothing.
#[test]
fn living_wish_brings_a_land_or_nothing() {
    let (mut game, _) = living_wish_asking(None);
    let forests = named(&game, game.player(ME).hand(), "Forest");
    step(
        &mut game,
        Answer::FromOutside(Some(Box::new(card("Forest")))),
    );
    assert_eq!(named(&game, game.player(ME).hand(), "Forest"), forests + 1);
    let (mut game, wish) = living_wish_asking(None);
    let before = game.player(ME).hand().clone();
    step(&mut game, Answer::FromOutside(None));
    assert_eq!(game.player(ME).hand(), &before);
    assert!(game.exile().contains(&wish));
}

/// CR 702.139c: my companion is outside the game until it is put into my
/// hand, so Living Wish's wish for Lurrus of the Dream-Den brings that
/// card, and no second Lurrus; it is no longer my companion.
#[test]
fn a_wish_for_my_companion_brings_the_companion() {
    let (mut game, _) = living_wish_asking(Some("Lurrus of the Dream-Den"));
    let lurrus = game.player(ME).companion().expect("revealed");
    step(
        &mut game,
        Answer::FromOutside(Some(Box::new(card("Lurrus of the Dream-Den")))),
    );
    assert!(game.player(ME).hand().contains(&lurrus));
    assert_eq!(
        named(&game, game.player(ME).hand(), "Lurrus of the Dream-Den"),
        1
    );
    assert!(game.player(ME).companion().is_none());
}

/// A card from outside the game put anywhere but its bringer's hand, or
/// not revealed as it comes, is refused by name.
#[test]
fn a_card_from_outside_the_game_other_than_revealed_into_a_hand_is_refused() {
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        ..card("Living Wish")
    };
    for text in [
        "You may reveal a creature card you own from outside the game and put it onto the battlefield.",
        "You may reveal a creature card you own from outside the game and put it on top of your library.",
    ] {
        let (refused, _) = Game::reads(&with(text));
        assert_eq!(
            refused.expect(text).node,
            "a card from outside the game other than revealed into your hand",
            "{text}"
        );
    }
}

/// CR 903.11a: in a Commander game the card can't share a name with one
/// the player's starting deck had or they own, which a deck of hidden
/// cards doesn't say, so the card is refused by name; none is still none.
#[test]
fn a_card_from_outside_a_commander_game_is_refused() {
    let (mut game, _) = living_wish_in(Format::Commander, None);
    let bears = game.step(Answer::FromOutside(Some(Box::new(card("Grizzly Bears")))));
    let Err(Rejected::Refused { refusal, .. }) = bears else {
        panic!("{bears:?}")
    };
    assert_eq!(refusal.node, "a card from outside a Commander game");
    step(&mut game, Answer::FromOutside(None));
}

/// CR 108.5: a nontraditional card stays outside the game, so Glittering
/// Wish's "multicolored card" naming a plane is refused, not brought.
#[test]
fn a_nontraditional_card_from_outside_the_game_is_refused() {
    let (mut game, _) = living_wish_asking(None);
    let plane = CardText {
        name: "Test Plane".into(),
        type_line: "Plane — Dominaria".into(),
        ..card("Grizzly Bears")
    };
    let brought = game.step(Answer::FromOutside(Some(Box::new(plane))));
    let Err(Rejected::Refused { refusal, .. }) = brought else {
        panic!("{brought:?}")
    };
    assert_eq!(refusal.node, "a nontraditional card from outside the game");
}

/// My Xantid Swarm on the battlefield and their Mountain, my next turn's
/// attack declared with the Swarm, its trigger on the stack.
fn xantid_swarm_attacking() -> (Game, CardId) {
    let mut game = deal_both(
        &[("Forest", 40), ("Xantid Swarm", 20)],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[("Forest", 1), ("Xantid Swarm", 1)],
        &[("Mountain", 2), ("Lightning Bolt", 2)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Xantid Swarm", None);
    resolve(&mut game);
    for _ in 0..2 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Mountain");
        pass_until(&mut game, ME, Step::PrecombatMain);
    }
    let bolt = in_hand(&game, THEM, "Lightning Bolt").expect("dealt");
    let swarm = creature(&game, "Xantid Swarm").unwrap();
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(swarm, THEM)]));
    (game, bolt)
}

fn offered_bolt(game: &Game, bolt: CardId) -> bool {
    match game.decision() {
        Decision::Priority {
            player: THEM,
            actions,
        } => actions.contains(&Action::Cast(bolt)),
        d => panic!("their priority, not {d:?}"),
    }
}

/// CR 101.2, 514.2: Xantid Swarm's "Whenever this creature attacks,
/// defending player can't cast spells this turn.": they may Bolt in
/// answer to the trigger, not once it has resolved, and may again in
/// their own turn.
#[test]
fn xantid_swarm_stops_the_defending_player_casting_spells_this_turn() {
    let (mut game, bolt) = xantid_swarm_attacking();
    step(&mut game, Answer::Act(Action::Pass));
    assert!(offered_bolt(&game, bolt), "the trigger hasn't resolved");
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    assert!(!offered_bolt(&game, bolt), "can't cast spells this turn");
    pass_until(&mut game, THEM, Step::Upkeep);
    let Decision::Priority { player, actions } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(player, THEM);
    assert!(actions.contains(&Action::Cast(bolt)), "ended at cleanup");
}

/// The Swarm Bolted in answer to its trigger still names the player it
/// was attacking: they can't cast their second Bolt.
#[test]
fn xantid_swarm_gone_before_its_trigger_resolves_still_restricts() {
    let (mut game, bolt) = xantid_swarm_attacking();
    step(&mut game, Answer::Act(Action::Pass));
    let swarm = creature(&game, "Xantid Swarm").unwrap();
    let d = step(&mut game, Answer::Act(Action::Cast(bolt)));
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    let mut d = step(&mut game, Answer::Targets(vec![Target::Object(swarm)]));
    while let Decision::Pay { actions, .. } = d {
        let pay = *actions
            .iter()
            .find(|a| matches!(a, Payment::Spend(_)))
            .or_else(|| actions.iter().find(|a| matches!(a, Payment::Mana(_))))
            .expect("a Mountain");
        d = step(&mut game, Answer::Pay(pay));
    }
    resolve(&mut game);
    assert!(creature(&game, "Xantid Swarm").is_none(), "Bolted");
    resolve(&mut game);
    assert!(game.stack().is_empty());
    let second = game
        .player(THEM)
        .hand()
        .iter()
        .copied()
        .find(|c| *c != bolt && game.card(*c).is_some_and(|t| t.name == "Lightning Bolt"));
    let second = second.expect("dealt two");
    step(&mut game, Answer::Act(Action::Pass));
    assert!(!offered_bolt(&game, second), "the player it was attacking");
}

/// A blocker attacks no one, so the "defending player" its trigger names
/// is one the engine doesn't read: refused by name, never skipped.
#[test]
fn a_defending_player_of_a_creature_not_attacking_is_refused() {
    let mut game = deal_both(
        &[("Forest", 40), ("Test Blocking Swarm", 20)],
        &[("Mountain", 30), ("Jackal Pup", 30)],
        &[("Forest", 1), ("Test Blocking Swarm", 1)],
        &[("Mountain", 1), ("Jackal Pup", 1)],
    );
    play(&mut game, "Forest");
    cast(&mut game, "Test Blocking Swarm", None);
    resolve(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Jackal Pup", None);
    resolve(&mut game);
    pass_until(&mut game, ME, Step::PrecombatMain);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    let bears = creature(&game, "Jackal Pup").unwrap();
    let swarm = creature(&game, "Test Blocking Swarm").unwrap();
    let mut d = game.decision();
    for _ in 0..50 {
        if matches!(d, Decision::Attackers { .. }) {
            break;
        }
        d = step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Attack(vec![(bears, ME)]));
    let mut d = game.decision();
    for _ in 0..50 {
        if matches!(d, Decision::Blockers { .. }) {
            break;
        }
        d = step(&mut game, Answer::Act(Action::Pass));
    }
    step(&mut game, Answer::Block(vec![(swarm, bears)]));
    let mut refused = None;
    for _ in 0..4 {
        match game.step(Answer::Act(Action::Pass)) {
            Ok(_) => {}
            Err(r) => {
                refused = Some(r);
                break;
            }
        }
    }
    let Some(Rejected::Refused { refusal, .. }) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(refusal.node, "a defending player of a source not attacking");
}

/// CR 101.2: Test Hush's "You can't cast spells this turn." resolved above
/// my Electrodominance, its "You may cast a spell with mana value X or
/// less from your hand without paying its mana cost." can't cast Isamaru:
/// refused by name rather than cast.
#[test]
fn a_spell_cast_as_an_instruction_resolves_by_a_player_who_cant_is_refused() {
    let mut game = deal(
        &[
            ("Mountain", 30),
            ("Electrodominance", 10),
            (ISAMARU, 10),
            ("Test Hush", 10),
        ],
        &[("Forest", 60)],
        &[
            ("Mountain", 4),
            ("Electrodominance", 1),
            (ISAMARU, 1),
            ("Test Hush", 1),
        ],
    );
    for _ in 0..3 {
        play(&mut game, "Mountain");
        my_next_main(&mut game);
    }
    play(&mut game, "Mountain");
    let electro = in_hand(&game, ME, "Electrodominance").unwrap();
    step(&mut game, Answer::Act(Action::Cast(electro)));
    step(&mut game, Answer::X(1));
    let d = step(&mut game, Answer::Targets(vec![Target::Player(THEM)]));
    pay_all(&mut game, d);
    cast(&mut game, "Test Hush", None);
    resolve(&mut game);
    let d = resolve(&mut game);
    let Decision::CastFromHand { legal, .. } = d else {
        panic!("{d:?}")
    };
    let isamaru = in_hand(&game, ME, ISAMARU).unwrap();
    assert!(legal.contains(&isamaru));
    let cast = game.step(Answer::Pick(Some(isamaru)));
    let Err(Rejected::Refused { refusal, .. }) = cast else {
        panic!("{cast:?}")
    };
    assert_eq!(
        refusal.node,
        "a spell cast by a player who can't cast spells"
    );
}

/// Only "can't cast spells" is every spell: a restriction to some of them
/// is refused, never read as all.
#[test]
fn a_cast_restriction_to_some_spells_is_refused() {
    let with = |text: &str| CardText {
        oracle: Oracle::OneFace(text.into()),
        ..card("Test Hush")
    };
    let (refused, _) = Game::reads(&with("You can't cast spells this turn."));
    assert!(refused.is_none(), "{refused:?}");
    for text in [
        "You can't cast creature spells this turn.",
        "Target player can't cast noncreature spells this turn.",
    ] {
        let (refused, _) = Game::reads(&with(text));
        assert!(refused.is_some(), "{text}");
    }
}

/// CR 116.2f: a card is suspended only by a player who could begin to cast
/// it, so after my Test Hush's "You can't cast spells this turn." Rift
/// Bolt is neither cast nor suspended.
#[test]
fn a_player_who_cant_cast_spells_cant_suspend() {
    let mut game = deal(
        &[("Mountain", 30), ("Rift Bolt", 15), ("Test Hush", 15)],
        &[("Swamp", 60)],
        &[("Mountain", 2), ("Rift Bolt", 1), ("Test Hush", 1)],
    );
    play(&mut game, "Mountain");
    my_next_main(&mut game);
    play(&mut game, "Mountain");
    let bolt = in_hand(&game, ME, "Rift Bolt").unwrap();
    let offered = |game: &Game| match game.decision() {
        Decision::Priority {
            player: ME,
            actions,
        } => actions.contains(&Action::Suspend(bolt)) || actions.contains(&Action::Cast(bolt)),
        d => panic!("{d:?}"),
    };
    assert!(offered(&game));
    cast(&mut game, "Test Hush", None);
    resolve(&mut game);
    assert!(!offered(&game));
}

/// Test Gag's "Target player can't cast spells this turn." at them: their
/// Bolt is offered in answer to it, not once it has resolved.
#[test]
fn a_target_player_cant_cast_spells_this_turn() {
    let mut game = deal_both(
        &[("Mountain", 40), ("Test Gag", 20)],
        &[("Mountain", 30), ("Lightning Bolt", 30)],
        &[("Mountain", 1), ("Test Gag", 1)],
        &[("Mountain", 1), ("Lightning Bolt", 1)],
    );
    play(&mut game, "Mountain");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    let bolt = in_hand(&game, THEM, "Lightning Bolt").unwrap();
    cast(&mut game, "Test Gag", Some(vec![Target::Player(THEM)]));
    step(&mut game, Answer::Act(Action::Pass));
    assert!(offered_bolt(&game, bolt));
    step(&mut game, Answer::Act(Action::Pass));
    step(&mut game, Answer::Act(Action::Pass));
    assert!(!offered_bolt(&game, bolt));
}

/// Render Silent's "Counter target spell. Its controller can't cast spells
/// this turn.": the controller of a countered spell isn't one the
/// restriction reads yet, so it is refused rather than skipped.
#[test]
fn a_cast_restriction_of_a_spells_controller_is_refused() {
    let (refused, _) = Game::reads(&card("Render Silent"));
    assert_eq!(
        refused.expect("refused").node,
        "a cast restriction of Player::ControllerOf"
    );
}

/// The mana each of my mana actions from the permanent named `name` adds.
fn adds_from(game: &Game, name: &str) -> Vec<String> {
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    let from: Vec<_> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == name))
        .map(|(id, _)| *id)
        .collect();
    assert!(!from.is_empty(), "no {name}");
    let mut adds: Vec<String> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Mana(m) if from.contains(&m.source) => Some(m.adds.to_string()),
            _ => None,
        })
        .collect();
    adds.sort();
    adds.dedup();
    adds
}

/// CR 106.7, 106.1b, 605.2: Reflecting Pool adds a type of mana a land I
/// control could produce, tapped or not, colorless too, and not one an
/// opponent's land could; with none, it is still activated and adds
/// nothing.
#[test]
fn reflecting_pool_adds_what_my_lands_could_produce() {
    let mut game = deal_both(
        &[("Reflecting Pool", 20), ("Island", 20), ("Wastes", 20)],
        &[("Mountain", 60)],
        &[("Reflecting Pool", 1), ("Island", 1), ("Wastes", 1)],
        &[("Mountain", 1)],
    );
    play(&mut game, "Reflecting Pool");
    assert_eq!(adds_from(&game, "Reflecting Pool"), vec![""]);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    assert_eq!(adds_from(&game, "Reflecting Pool"), vec![""]);
    play(&mut game, "Island");
    assert_eq!(adds_from(&game, "Reflecting Pool"), vec!["{U}"]);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    let island = actions
        .iter()
        .find(|a| {
            matches!(a, Action::Mana(m) if m.adds.to_string() == "{U}"
            && game.permanents()[&m.source].card != game.permanents().iter()
                .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Reflecting Pool"))
                .unwrap().1.card)
        })
        .cloned()
        .expect("the Island's {U}");
    step(&mut game, Answer::Act(island));
    assert_eq!(
        adds_from(&game, "Reflecting Pool"),
        vec!["{U}"],
        "the Island tapped"
    );
    my_next_main(&mut game);
    play(&mut game, "Wastes");
    assert_eq!(adds_from(&game, "Reflecting Pool"), vec!["{C}", "{U}"]);
}

/// CR 106.7: two Reflecting Pools alone could produce no type of mana,
/// each asking only the other; with an Island, each could produce {U}.
#[test]
fn two_reflecting_pools_alone_produce_nothing() {
    let mut game = deal(
        &[("Reflecting Pool", 40), ("Island", 20)],
        &[("Mountain", 60)],
        &[("Reflecting Pool", 2), ("Island", 1)],
    );
    play(&mut game, "Reflecting Pool");
    my_next_main(&mut game);
    play(&mut game, "Reflecting Pool");
    assert_eq!(adds_from(&game, "Reflecting Pool"), vec![""]);
    my_next_main(&mut game);
    play(&mut game, "Island");
    assert_eq!(adds_from(&game, "Reflecting Pool"), vec!["{U}"]);
}

/// CR 106.7, 106.1a: Exotic Orchard's "a land an opponent controls"
/// sees their Mountain and not my Island, and its "any color" never
/// takes the {C} their Wastes could produce.
#[test]
fn exotic_orchard_adds_a_color_an_opponents_land_could_produce() {
    let mut game = deal_both(
        &[("Exotic Orchard", 30), ("Island", 30)],
        &[("Mountain", 30), ("Wastes", 30)],
        &[("Exotic Orchard", 1), ("Island", 1)],
        &[("Mountain", 1), ("Wastes", 1)],
    );
    play(&mut game, "Island");
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Wastes");
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Exotic Orchard");
    assert_eq!(adds_from(&game, "Exotic Orchard"), vec![""]);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    pass_until(&mut game, ME, Step::PrecombatMain);
    assert_eq!(adds_from(&game, "Exotic Orchard"), vec!["{R}"]);
}

/// CR 106.7: what Crumbling Vestige could produce includes its enters
/// trigger's "add one mana of any color", which the engine reads as no
/// mana ability, so Reflecting Pool's answer is refused by name.
#[test]
fn reflecting_pool_refuses_a_land_adding_mana_by_a_trigger() {
    let mut game = deal(
        &[("Reflecting Pool", 30), ("Crumbling Vestige", 30)],
        &[("Mountain", 60)],
        &[("Reflecting Pool", 1), ("Crumbling Vestige", 1)],
    );
    play(&mut game, "Crumbling Vestige");
    step(&mut game, Answer::Act(Action::Pass));
    let Decision::ChooseMana { options, .. } = step(&mut game, Answer::Act(Action::Pass)) else {
        panic!("Crumbling Vestige's mana")
    };
    step(&mut game, Answer::Mana(options[0]));
    my_next_main(&mut game);
    play(&mut game, "Reflecting Pool");
    let pool = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Reflecting Pool")
        })
        .map(|(id, _)| *id)
        .unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    let tap = actions
        .iter()
        .find(|a| matches!(a, Action::Mana(m) if m.source == pool))
        .cloned()
        .expect("Reflecting Pool's tap");
    let e = game.step(Answer::Act(tap)).expect_err("refused");
    assert!(
        e.to_string().contains("Crumbling Vestige")
            && e.to_string().contains("doesn't read as a mana ability"),
        "{e}"
    );
}

/// CR 613.1f, 613.7: Sky Tether's "Enchanted creature has defender and
/// loses flying." takes away the flying Flight granted before it, and
/// not the flying of a creature it doesn't enchant.
#[test]
fn sky_tether_takes_flying_from_the_creature_it_enchants() {
    use chancellor_of_the_spires::model::Keyword;
    let mut game = deal(
        &[
            ("Plains", 10),
            ("Island", 10),
            ("Savannah Lions", 10),
            ("Flight", 10),
            ("Sky Tether", 10),
            ("Suntail Hawk", 10),
        ],
        &[("Mountain", 60)],
        &[
            ("Plains", 2),
            ("Island", 1),
            ("Savannah Lions", 1),
            ("Flight", 1),
            ("Sky Tether", 1),
            ("Suntail Hawk", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Flight", Some(vec![Target::Object(lions)]));
    resolve(&mut game);
    assert!(game.characteristics()[&lions].has(Keyword::Flying));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Suntail Hawk", None);
    resolve(&mut game);
    let hawk = creature(&game, "Suntail Hawk").unwrap();
    cast(&mut game, "Sky Tether", Some(vec![Target::Object(lions)]));
    resolve(&mut game);
    let chars = game.characteristics();
    assert!(!chars[&lions].has(Keyword::Flying), "Sky Tether is later");
    assert!(chars[&lions].has(Keyword::Defender));
    assert!(
        chars[&hawk].has(Keyword::Flying),
        "the Hawk isn't enchanted"
    );
    assert!(!chars[&hawk].has(Keyword::Defender));
}

/// CR 613.7: Flight's "Enchanted creature has flying." attached after Sky
/// Tether is the later effect, so the creature has flying again, and
/// still has defender.
#[test]
fn flight_after_sky_tether_gives_flying_back() {
    use chancellor_of_the_spires::model::Keyword;
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Island", 20),
            ("Savannah Lions", 7),
            ("Flight", 7),
            ("Sky Tether", 6),
        ],
        &[("Mountain", 60)],
        &[
            ("Plains", 2),
            ("Island", 1),
            ("Savannah Lions", 1),
            ("Flight", 1),
            ("Sky Tether", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Sky Tether", Some(vec![Target::Object(lions)]));
    resolve(&mut game);
    assert!(!game.characteristics()[&lions].has(Keyword::Flying));
    my_next_main(&mut game);
    play(&mut game, "Island");
    cast(&mut game, "Flight", Some(vec![Target::Object(lions)]));
    resolve(&mut game);
    let chars = game.characteristics();
    assert!(chars[&lions].has(Keyword::Flying), "Flight is later");
    assert!(chars[&lions].has(Keyword::Defender));
}

/// CR 702.11e: a static's "loses hexproof" would take each "hexproof
/// from" too, which the layers carry unread, so it is refused, while
/// "loses flying" runs.
#[test]
fn a_static_losing_hexproof_is_refused() {
    let refused = Game::runs(&card("Test Unveiling")).unwrap_err();
    assert!(refused.to_string().contains("losing hexproof"), "{refused}");
    Game::runs(&card("Sky Tether")).expect("losing flying runs");
}

/// CR 509.1b: Cloud Pirates's "This creature can block only creatures
/// with flying." blocks Suntail Hawk and not Savannah Lions.
#[test]
fn cloud_pirates_blocks_only_a_flier() {
    let mut game = deal_both(
        &[("Plains", 30), ("Savannah Lions", 15), ("Suntail Hawk", 15)],
        &[("Island", 40), ("Cloud Pirates", 20)],
        &[("Plains", 2), ("Savannah Lions", 1), ("Suntail Hawk", 1)],
        &[("Island", 1), ("Cloud Pirates", 1)],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Cloud Pirates", None);
    resolve(&mut game);
    let pirates = creature(&game, "Cloud Pirates").unwrap();
    pass_until(&mut game, ME, Step::PrecombatMain);
    play(&mut game, "Plains");
    cast(&mut game, "Suntail Hawk", None);
    resolve(&mut game);
    let hawk = creature(&game, "Suntail Hawk").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(lions, THEM), (hawk, THEM)]));
    let blockers = loop {
        match game.decision() {
            Decision::Blockers { can, .. } => break can,
            _ => step(&mut game, Answer::Act(Action::Pass)),
        };
    };
    assert_eq!(blockers, vec![pirates]);
    assert!(
        game.step(Answer::Block(vec![(pirates, lions)])).is_err(),
        "the Lions don't fly"
    );
    step(&mut game, Answer::Block(vec![(pirates, hawk)]));
    through_combat(&mut game);
    assert_eq!(game.player(THEM).life(), 18, "the Lions unblocked");
}

/// CR 603.4: Dreamcaller Siren's "When this creature enters, if you
/// control another Pirate, tap up to two target nonland permanents."
/// doesn't trigger beside no Pirate but itself, and a second Siren does,
/// beside the first and Cloud Pirates.
#[test]
fn dreamcaller_siren_taps_only_beside_another_pirate() {
    let mut game = deal_both(
        &[("Plains", 30), ("Savannah Lions", 30)],
        &[
            ("Island", 40),
            ("Dreamcaller Siren", 10),
            ("Cloud Pirates", 10),
        ],
        &[("Plains", 1), ("Savannah Lions", 1)],
        &[
            ("Island", 4),
            ("Dreamcaller Siren", 2),
            ("Cloud Pirates", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Savannah Lions", None);
    resolve(&mut game);
    let lions = creature(&game, "Savannah Lions").unwrap();
    for _ in 0..3 {
        pass_until(&mut game, THEM, Step::PrecombatMain);
        play_as(&mut game, THEM, "Island");
        pass_until(&mut game, ME, Step::PrecombatMain);
    }
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Dreamcaller Siren", None);
    let d = resolve(&mut game);
    assert!(
        matches!(d, Decision::Priority { .. }),
        "no other Pirate: {d:?}"
    );
    pass_until(&mut game, ME, Step::PrecombatMain);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Island");
    cast_as(&mut game, THEM, "Cloud Pirates", None);
    resolve(&mut game);
    cast_as(&mut game, THEM, "Dreamcaller Siren", None);
    let d = resolve(&mut game);
    let Decision::Targets { player, .. } = &d else {
        panic!("beside other Pirates: {d:?}")
    };
    assert_eq!(*player, THEM);
    step(
        &mut game,
        Answer::Targets(vec![Target::Object(lions), Target::Nothing]),
    );
    resolve(&mut game);
    assert!(game.permanents()[&lions].tapped);
}

/// An instruction's "if you control another Pirate" is read with no source
/// to be other than, so it is refused, where Dreamcaller Siren's trigger
/// reads it from the Siren.
#[test]
fn an_instructions_condition_on_another_is_refused() {
    let refused = Game::runs(&card("Test Plunder")).unwrap_err();
    assert!(
        refused.to_string().contains("condition on another"),
        "{refused}"
    );
    Game::runs(&card("Dreamcaller Siren")).expect("its trigger's another runs");
}

/// CR 605.1a, 405.1: Chromatic Sphere's "{1}, {T}, Sacrifice this
/// artifact: Add one mana of any color. Draw a card." moves a card from
/// a library, so it isn't a mana ability: it goes on the stack, and as it
/// resolves adds the color chosen and draws.
#[test]
fn chromatic_sphere_is_no_mana_ability_and_resolves_from_the_stack() {
    let mut game = deal(
        &[("Island", 30), ("Chromatic Sphere", 30)],
        &[("Mountain", 60)],
        &[("Island", 2), ("Chromatic Sphere", 1)],
    );
    play(&mut game, "Island");
    cast(&mut game, "Chromatic Sphere", None);
    resolve(&mut game);
    my_next_main(&mut game);
    play(&mut game, "Island");
    let sphere = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Chromatic Sphere")
        })
        .map(|(id, _)| *id)
        .unwrap();
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!()
    };
    assert!(
        !actions
            .iter()
            .any(|a| matches!(a, Action::Mana(m) if m.source == sphere)),
        "not a mana ability"
    );
    let hand = game.player(ME).hand().len();
    let d = activate(&mut game, sphere);
    pay_all(&mut game, d);
    assert_eq!(game.stack().len(), 1, "on the stack");
    assert!(game.player(ME).pool().is_empty());
    assert!(
        !game.permanents().contains_key(&sphere),
        "sacrificed as a cost (CR 602.2b, 601.2h), before it resolves"
    );
    step(&mut game, Answer::Act(Action::Pass));
    let Decision::ChooseMana { options, .. } = step(&mut game, Answer::Act(Action::Pass)) else {
        panic!("{:?}", game.decision())
    };
    assert_eq!(options.len(), 5);
    step(&mut game, Answer::Mana(options[3]));
    assert_eq!(game.player(ME).pool().to_string(), "{R}");
    assert_eq!(game.player(ME).hand().len(), hand + 1, "it drew");
    assert!(!game.permanents().contains_key(&sphere), "sacrificed");
}

/// CR 604.3, 613.4a, 402.3: Psychosis Crawler's "Psychosis Crawler's
/// power and toughness are each equal to the number of cards in your
/// hand." counts the hand however many of its cards are hidden, the
/// number being public, and again as it changes: one more after the draw.
#[test]
fn psychosis_crawler_is_as_big_as_its_controllers_hand() {
    let mut game = deal(
        &[("Island", 40), ("Psychosis Crawler", 20)],
        &[("Island", 60)],
        &[("Island", 5), ("Psychosis Crawler", 1)],
    );
    play(&mut game, "Island");
    for _ in 0..4 {
        my_next_main(&mut game);
        play(&mut game, "Island");
    }
    cast(&mut game, "Psychosis Crawler", None);
    resolve(&mut game);
    let crawler = creature(&game, "Psychosis Crawler").unwrap();
    let n = game.player(ME).hand().len() as i32;
    assert!(n > 0);
    assert_eq!(pt_of(&game, crawler), pt(n, n));
    my_next_main(&mut game);
    assert_eq!(game.player(ME).hand().len() as i32, n + 1, "it drew");
    assert_eq!(pt_of(&game, crawler), pt(n + 1, n + 1));
}

/// CR 613.4c, 402.3: Empyrial Armor's "Enchanted creature gets +1/+1 for
/// each card in your hand." counts its controller's hand in layer 7c: the
/// Grizzly Bears it enchants is 2/2 and that many more.
#[test]
fn empyrial_armor_counts_its_controllers_hand() {
    let mut game = deal(
        &[
            ("Plains", 20),
            ("Forest", 10),
            ("Grizzly Bears", 15),
            ("Empyrial Armor", 15),
        ],
        &[("Island", 60)],
        &[
            ("Plains", 2),
            ("Forest", 1),
            ("Grizzly Bears", 1),
            ("Empyrial Armor", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(
        &mut game,
        "Empyrial Armor",
        Some(vec![Target::Object(bears)]),
    );
    resolve(&mut game);
    let n = game.player(ME).hand().len() as i32;
    assert!(n > 0);
    assert_eq!(pt_of(&game, bears), pt(2 + n, 2 + n));
}

/// A count of only some of a hand's cards ("creature cards") would read
/// what the hidden ones are, so it isn't the hand's size, and is refused.
#[test]
fn a_count_of_some_cards_in_hand_is_refused() {
    assert!(Game::runs(&card("Test Picky Crawler")).is_err());
}

/// CR 702.16a, 702.16f, 205.3m: "Protection from Vampires": a Vampire
/// can't block it, and a creature of another type, Grizzly Bears, can.
#[test]
fn protection_from_a_creature_type_stops_only_its_blocks() {
    let mut game = deal_both(
        &[("Plains", 40), ("Test Vampire Ward", 20)],
        &[
            ("Mountain", 20),
            ("Forest", 20),
            ("Test Vampire", 10),
            ("Grizzly Bears", 10),
        ],
        &[("Plains", 1), ("Test Vampire Ward", 1)],
        &[
            ("Mountain", 1),
            ("Forest", 1),
            ("Test Vampire", 1),
            ("Grizzly Bears", 1),
        ],
    );
    play(&mut game, "Plains");
    cast(&mut game, "Test Vampire Ward", None);
    resolve(&mut game);
    let ward = creature(&game, "Test Vampire Ward").unwrap();
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Mountain");
    cast_as(&mut game, THEM, "Test Vampire", None);
    resolve(&mut game);
    let vampire = creature(&game, "Test Vampire").unwrap();
    my_next_main(&mut game);
    pass_until(&mut game, THEM, Step::PrecombatMain);
    play_as(&mut game, THEM, "Forest");
    cast_as(&mut game, THEM, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    my_next_main(&mut game);
    to_attackers(&mut game);
    step(&mut game, Answer::Attack(vec![(ward, THEM)]));
    loop {
        if let Decision::Blockers { .. } = game.decision() {
            break;
        }
        step(&mut game, Answer::Act(Action::Pass));
    }
    assert!(game.step(Answer::Block(vec![(vampire, ward)])).is_err());
    assert!(game.step(Answer::Block(vec![(bears, ward)])).is_ok());
}

/// CR 613.4c, 613.1f, 702.16a: Katilda's Rising Dawn's "Enchanted
/// creature has flying, lifelink, and protection from Vampires, and it
/// gets +X/+X, where X is the number of permanents you control that are
/// Spirits and/or enchantments." counts the Aura, an enchantment, and a
/// Spirit, and not the Grizzly Bears it enchants, a Bear, or the lands: a
/// 4/4 with flying and protection from Vampires.
#[test]
fn an_auras_bonus_where_x_counts_permanents_that_are_one_kind_or_another() {
    let mut game = deal(
        &[
            ("Forest", 20),
            ("Plains", 20),
            ("Grizzly Bears", 10),
            ("Test Dawn", 10),
            ("Test Spirit", 10),
        ],
        &[("Island", 60)],
        &[
            ("Forest", 1),
            ("Plains", 2),
            ("Grizzly Bears", 1),
            ("Test Dawn", 1),
            ("Test Spirit", 1),
        ],
    );
    play(&mut game, "Forest");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Grizzly Bears", None);
    resolve(&mut game);
    let bears = creature(&game, "Grizzly Bears").unwrap();
    assert_eq!(pt_of(&game, bears), pt(2, 2));
    my_next_main(&mut game);
    cast(&mut game, "Test Dawn", Some(vec![Target::Object(bears)]));
    resolve(&mut game);
    assert_eq!(pt_of(&game, bears), pt(3, 3));
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Test Spirit", None);
    resolve(&mut game);
    assert_eq!(pt_of(&game, bears), pt(4, 4));
    assert!(game.characteristics()[&bears]
        .abilities
        .iter()
        .any(|a| matches!(
            a,
            chancellor_of_the_spires::model::Ability::Keyword(
                chancellor_of_the_spires::model::Keyword::Protection(
                    chancellor_of_the_spires::model::Quality::CreatureType(_)
                )
            )
        )));
    assert!(game.characteristics()[&bears].has(chancellor_of_the_spires::model::Keyword::Flying));
}

/// CR 702.122a, 301.7a, 208.3: Smuggler's Copter's "Crew 1" is carried
/// and never offered, so the Vehicle stays an artifact and no creature,
/// with no power or toughness, where crewing it would make it one.
#[test]
fn a_vehicles_crew_is_carried_and_never_offered() {
    let mut game = deal(
        &[("Plains", 30), ("Smuggler's Copter", 30)],
        &[("Island", 60)],
        &[("Plains", 2), ("Smuggler's Copter", 1)],
    );
    play(&mut game, "Plains");
    my_next_main(&mut game);
    play(&mut game, "Plains");
    cast(&mut game, "Smuggler's Copter", None);
    resolve(&mut game);
    let (copter, _) = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Smuggler's Copter")
        })
        .map(|(id, p)| (*id, p.card))
        .unwrap();
    let chars = &game.characteristics()[&copter];
    assert!(chars.is(CardType::Artifact));
    assert!(!chars.is(CardType::Creature));
    assert!(chars.pt.is_none(), "CR 208.3: a noncreature has none");
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::Activate(x) if x.source == copter)));
}
