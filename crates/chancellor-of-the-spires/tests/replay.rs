//! Hand-written logs, in the shape of PDBot's exports, replayed through
//! the engine (`replay`). The players are alice and bob; no real log is
//! ever committed.

use std::path::Path;
use std::sync::OnceLock;

use chancellor_of_the_spires::deck::{self, CardText, Oracle, Side, TwoFaced};
use chancellor_of_the_spires::game::{Action, Answer, CardId, Decision, StackObject};
use chancellor_of_the_spires::log;
use chancellor_of_the_spires::model::{pt, CardType, Color, Counter, PlayerId};
use chancellor_of_the_spires::replay::{
    replay, replay_searching, Divergence, End, Replay, SetupStop, Stop, UnseenLand,
};
use chip_scryfall::index::IndexFile;

const ALICE: PlayerId = PlayerId(0);
const BOB: PlayerId = PlayerId(1);

fn bears() -> CardText {
    CardText {
        name: "Grizzly Bears".into(),
        type_line: "Creature — Bear".into(),
        mana_cost: "{1}{G}".into(),
        oracle: Oracle::OneFace(String::new()),
        mana_value: 2,
        colors: vec![Color::Green],
        pt: Some(pt(2, 2)),
        defense: None,
        loyalty: None,
        identity: vec![Color::Green],
    }
}

/// A planeswalker no printed card is, for {W} so a log casts it on its
/// first turn, with loyalty 1: fewer than its +2 puts on it.
fn walker() -> CardText {
    CardText {
        name: "Test Walker".into(),
        type_line: "Legendary Planeswalker — Test".into(),
        mana_cost: "{W}".into(),
        oracle: Oracle::OneFace(
            "+2: Test Walker deals 1 damage to any target.\n\
             −X: Exile each permanent with mana value X or less that's one or more colors.\n\
             0: You gain 2 life."
                .into(),
        ),
        mana_value: 1,
        colors: vec![Color::White],
        pt: None,
        defense: None,
        loyalty: Some(1),
        identity: vec![Color::White],
    }
}

/// Test Walker with Ugin, the Ineffable's +1 in place of its +2: a
/// loyalty ability the engine refuses to run ("With one of some cards").
fn refused_walker() -> CardText {
    CardText {
        name: "Test Refused Walker".into(),
        oracle: Oracle::OneFace(
            "+1: Exile the top card of your library face down and look at it. Create a 2/2 \
             colorless Spirit creature token. When that token leaves the battlefield, put the \
             exiled card into your hand.\n\
             0: You gain 2 life."
                .into(),
        ),
        ..walker()
    }
}

/// A face of a two-faced card, as Scryfall has it.
fn face(name: &str, type_line: &str, cost: &str, text: &str, colors: &[Color]) -> CardText {
    CardText {
        name: name.into(),
        type_line: type_line.into(),
        mana_cost: cost.into(),
        oracle: Oracle::OneFace(text.into()),
        mana_value: cost.matches('{').count() as u32,
        colors: colors.to_vec(),
        pt: None,
        defense: None,
        loyalty: None,
        identity: colors.to_vec(),
    }
}

/// A modal double-faced card, whose faces the committed index, built
/// before faces kept their text, joins.
fn pelakka() -> CardText {
    CardText::two_faced(
        "Pelakka Predation // Pelakka Caverns".into(),
        TwoFaced::Modal,
        CardText {
            mana_value: 3,
            ..face(
                "Pelakka Predation",
                "Sorcery",
                "{2}{B}",
                "Target opponent reveals their hand. You choose a card from it with mana value 3 or greater. That player discards that card.",
                &[Color::Black],
            )
        },
        face(
            "Pelakka Caverns",
            "Land",
            "",
            "This land enters tapped.\n{T}: Add {B}.",
            &[],
        ),
    )
    .unwrap()
}

/// Concealing Curtains, as Scryfall has it: its back face a hand revealed
/// and a card of it discarded.
fn curtains() -> CardText {
    CardText::two_faced(
        "Concealing Curtains // Revealing Eye".into(),
        TwoFaced::Transforming,
        CardText {
            pt: Some(pt(0, 4)),
            ..face(
                "Concealing Curtains",
                "Creature — Wall",
                "{B}",
                "Defender\n{2}{B}: Transform this creature. Activate only as a sorcery.",
                &[Color::Black],
            )
        },
        CardText {
            pt: Some(pt(3, 4)),
            mana_value: 1,
            ..face(
                "Revealing Eye",
                "Creature — Eye Horror",
                "",
                "Menace\nWhen this creature transforms into Revealing Eye, target opponent reveals their hand. You may choose a nonland card from it. If you do, that player discards that card, then draws a card.",
                &[Color::Black],
            )
        },
    )
    .unwrap()
}

/// A transforming double-faced card, likewise; its back face's mana
/// value is its front's (CR 712.6d).
fn delver() -> CardText {
    CardText::two_faced(
        "Delver of Secrets // Insectile Aberration".into(),
        TwoFaced::Transforming,
        CardText {
            pt: Some(pt(1, 1)),
            ..face(
                "Delver of Secrets",
                "Creature — Human Wizard",
                "{U}",
                "At the beginning of your upkeep, look at the top card of your library. You may reveal that card. If an instant or sorcery card is revealed this way, transform this creature.",
                &[Color::Blue],
            )
        },
        CardText {
            pt: Some(pt(3, 2)),
            mana_value: 1,
            ..face(
                "Insectile Aberration",
                "Creature — Human Insect",
                "",
                "Flying",
                &[Color::Blue],
            )
        },
    )
    .unwrap()
}

/// Ashling, Rekindled, as Scryfall has it: a back face the engine can't
/// run, its mana spent only on spells of mana value 4 or greater.
fn ashling() -> CardText {
    CardText::two_faced(
        "Ashling, Rekindled // Ashling, Rimebound".into(),
        TwoFaced::Transforming,
        CardText {
            pt: Some(pt(1, 3)),
            ..face(
                "Ashling, Rekindled",
                "Legendary Creature — Elemental Sorcerer",
                "{1}{R}",
                "Whenever this creature enters or transforms into Ashling, Rekindled, you may discard a card. If you do, draw a card.\nAt the beginning of your first main phase, you may pay {U}. If you do, transform Ashling.",
                &[Color::Red],
            )
        },
        CardText {
            pt: Some(pt(1, 3)),
            mana_value: 2,
            ..face(
                "Ashling, Rimebound",
                "Legendary Creature — Elemental Wizard",
                "",
                "Whenever this creature transforms into Ashling, Rimebound and at the beginning of your first main phase, add two mana of any one color. Spend this mana only to cast spells with mana value 4 or greater.\nAt the beginning of your first main phase, you may pay {R}. If you do, transform Ashling.",
                &[Color::Blue],
            )
        },
    )
    .unwrap()
}

/// Thing in the Ice, as Scryfall has it.
fn thing_in_the_ice() -> CardText {
    CardText::two_faced(
        "Thing in the Ice // Awoken Horror".into(),
        TwoFaced::Transforming,
        CardText {
            pt: Some(pt(0, 4)),
            ..face(
                "Thing in the Ice",
                "Creature — Horror",
                "{1}{U}",
                "Defender\nThis creature enters with four ice counters on it.\nWhenever you cast an instant or sorcery spell, remove an ice counter from this creature. Then if it has no ice counters on it, transform it.",
                &[Color::Blue],
            )
        },
        CardText {
            pt: Some(pt(7, 8)),
            mana_value: 2,
            ..face(
                "Awoken Horror",
                "Creature — Kraken Horror",
                "",
                "When this creature transforms into Awoken Horror, return all non-Horror creatures to their owners' hands.",
                &[Color::Blue],
            )
        },
    )
    .unwrap()
}

/// A transforming card with disturb (CR 702.146a), as Scryfall has it.
fn katilda() -> CardText {
    CardText::two_faced(
        "Katilda, Dawnhart Martyr // Katilda's Rising Dawn".into(),
        TwoFaced::Transforming,
        CardText {
            pt: Some(pt(0, 0)),
            ..face(
                "Katilda, Dawnhart Martyr",
                "Legendary Creature — Spirit Warlock",
                "{1}{W}{W}",
                "Flying, lifelink, protection from Vampires\nKatilda's power and toughness are each equal to the number of permanents you control that are Spirits and/or enchantments.\nDisturb {3}{W}{W} (You may cast this card from your graveyard transformed for its disturb cost.)",
                &[Color::White],
            )
        },
        CardText {
            mana_value: 3,
            ..face(
                "Katilda's Rising Dawn",
                "Legendary Enchantment — Aura",
                "",
                "Enchant creature\nEnchanted creature has flying, lifelink, and protection from Vampires, and it gets +X/+X, where X is the number of permanents you control that are Spirits and/or enchantments.\nIf Katilda's Rising Dawn would be put into a graveyard from anywhere, exile it instead.",
                &[Color::White],
            )
        },
    )
    .unwrap()
}

/// An adventurer card, likewise.
fn scalding_viper() -> CardText {
    CardText::two_faced(
        "Scalding Viper // Steam Clean".into(),
        TwoFaced::Adventure,
        CardText {
            pt: Some(pt(2, 1)),
            ..face(
                "Scalding Viper",
                "Creature — Elemental Snake",
                "{1}{R}",
                "Whenever an opponent casts a spell with mana value 3 or less, this creature deals 1 damage to that player.",
                &[Color::Red],
            )
        },
        face(
            "Steam Clean",
            "Sorcery — Adventure",
            "{1}{U}",
            "Return target nonland permanent to its owner's hand.",
            &[Color::Blue],
        ),
    )
    .unwrap()
}

/// A split card, from Scryfall's own record of it through `deck::text`,
/// as the replay reads the bulk file.
fn fire_ice() -> CardText {
    let card: chip_scryfall::index::Card = facet_json::from_str(
        r#"{"name":"Fire // Ice","layout":"split","colors":["R","U"],
        "type_line":"Instant // Instant","mana_cost":"{1}{R} // {1}{U}","cmc":4.0,"faces":[
          {"name":"Fire","type_line":"Instant","mana_cost":"{1}{R}",
           "oracle":"Fire deals 2 damage divided as you choose among one or two targets."},
          {"name":"Ice","type_line":"Instant","mana_cost":"{1}{U}",
           "oracle":"Tap target permanent.\nDraw a card."}]}"#,
    )
    .expect("an index card");
    deck::text(&card)
}

/// A preparation card, likewise.
fn glasswright() -> CardText {
    CardText::two_faced(
        "Goblin Glasswright // Craft with Pride".into(),
        TwoFaced::Prepare,
        CardText {
            pt: Some(pt(2, 2)),
            ..face(
                "Goblin Glasswright",
                "Creature — Goblin Sorcerer",
                "{1}{R}",
                "This creature enters prepared. (While it's prepared, you may cast a copy of its spell. Doing so unprepares it.)",
                &[Color::Red],
            )
        },
        face(
            "Craft with Pride",
            "Sorcery",
            "{R}",
            "Create a Treasure token. (It's an artifact with \"{T}, Sacrifice this token: Add one mana of any color.\")",
            &[Color::Red],
        ),
    )
    .unwrap()
}

/// A preparation card whose prepare spell has the name of a card of its
/// own, Test Trick, as Scheming Silvertongue's Sign in Blood has.
fn trick_goblin() -> CardText {
    CardText::two_faced(
        "Test Trick Goblin // Test Trick".into(),
        TwoFaced::Prepare,
        CardText {
            pt: Some(pt(2, 2)),
            ..face(
                "Test Trick Goblin",
                "Creature — Goblin",
                "{1}{R}",
                "This creature enters prepared. (While it's prepared, you may cast a copy of its spell. Doing so unprepares it.)",
                &[Color::Red],
            )
        },
        face("Test Trick", "Instant", "{1}", "You gain 1 life.", &[]),
    )
    .unwrap()
}

/// The real cards the logs here name beyond these, from the card index.
const INDEXED: &[&str] = &[
    "Annex",
    "Arcane Amphisbaena",
    "Fatehold Charm",
    "Portent of Calamity",
    "Nissa, Who Shakes the World",
    "Omen of the Sea",
    "Kaya's Guile",
    "Consider",
    "Damn",
    "Gladecover Scout",
    "Skrelv, Defector Mite",
    "Lattice-Blade Mantis",
    "Eternal Dragon",
    "Sacred Cat",
    "Doom Blade",
    "Snuff Out",
    "Stone Rain",
    "Dust Bowl",
    "Karplusan Forest",
    "Lamplight Phoenix",
    "Deep Analysis",
    "Altar of Dementia",
    "Cremate",
    "Circle of Protection: Red",
    "Jackal Pup",
    "Cerulean Wisps",
    "Fireborn Knight",
    "Maze of Ith",
    "Commandeer",
    "Red Elemental Blast",
    "Tranquilize",
    "Gust Walker",
    "Burst of Energy",
    "Cunning Nightbonder",
    "Ambush Viper",
    "Pithing Needle",
    "Blood Moon",
    "Arch of Orazca",
    "Unmoored Ego",
    "Spiteful Visions",
    "Deduce",
    "Mental Note",
    "Counterspell",
    "Squee, Goblin Nabob",
    "Darigaaz's Caldera",
    "Phantasmal Image",
    "Forbid",
    "Fanning the Flames",
    "Fanatic of Rhonas",
    "Swamp",
    "Shark Typhoon",
    "Decree of Justice",
    "Chain of Vapor",
    "Wayward Guide-Beast",
    "Gitaxian Probe",
    "Savannah Lions",
    "Giant Growth",
    "Holy Day",
    "Secluded Courtyard",
    "Uncharted Haven",
    "Skirk Prospector",
    "Benevolent Bodyguard",
    "Izzet Charm",
    "Archdruid's Charm",
    "Lurrus of the Dream-Den",
    "Spectral Sailor",
    "Force Spike",
    "Polluted Delta",
    "Mountain",
    "Kolaghan's Command",
    "Outcaster Trailblazer",
    "Swamp",
    "Wooded Foothills",
    "Raging Goblin",
    "Stomping Ground",
    "Fortified Village",
    "Bomat Courier",
    "Plains",
    "Duress",
    "Fact or Fiction",
    "Accumulated Knowledge",
    "Impulse",
    "Champion of the Parish",
    "Elite Vanguard",
    "Goblin Lackey",
    "Aether Vial",
    "Leyline of Sanctity",
    "Lightning Bolt",
    "Living Wish",
    "Rith's Grove",
    "City of Brass",
    "Gemstone Mine",
    "Windswept Heath",
    "Cruelclaw's Heist",
    "Gravecrawler",
    "Marang River Prowler",
    "Swords to Plowshares",
    "Aang's Iceberg",
    "Memnite",
    "Mishra's Factory",
    "Cascade Bluffs",
    "Daring Apprentice",
    "Warmth",
    "Eidolon of the Great Revel",
    "Enlightened Tutor",
    "Aura of Silence",
    "Lonely Sandbar",
    "Mox Diamond",
    "Portent",
    "Cabal Therapy",
    "Typhoid Rats",
    "Dark Ritual",
    "Wall of Roots",
    "Llanowar Elves",
    "City of Brass",
    "Forbidden Orchard",
    "Burst Lightning",
    "Vicious Offering",
    "Gush",
    "Coral Eel",
    "Exalted Angel",
    "Solitary Confinement",
    "Cloudpost",
    "Vesuva",
    "Bronze Sable",
    "Grim Lavamancer",
    "Fireblast",
    "Survival of the Fittest",
    "Rishadan Port",
    "Terrarion",
    "Implement of Improvement",
    "Psychatog",
    "Rift Bolt",
    "Search for Tomorrow",
    "Phyrexian Dreadnought",
    "Stifle",
    "Triskelion",
    "Quicksilver, Brash Blur",
    "Goblin Matron",
    "Goblin Piledriver",
    "Argothian Enchantress",
    "Enchantress's Presence",
    "Wild Growth",
    "Elephant Grass",
    "Eternal Dragon",
    "Wasteland",
    "Tempting Wurm",
    "Show and Tell",
    "Elvish Visionary",
    "Liliana of the Veil",
    "Escape to the Wilds",
    "Diabolic Edict",
    "Ulamog's Crusher",
    "Nulldrifter",
    "Basking Rootwalla",
    "Arrogant Wurm",
    "Careful Study",
    "Commune with Dinosaurs",
    "Quirion Dryad",
    "Accumulated Knowledge",
    "Plague Belcher",
    "Dread Wanderer",
    "Wonder",
    "Quirion Ranger",
    "Chromatic Sphere",
    "Smuggler's Copter",
    "Wirewood Symbiote",
    "Gaea's Cradle",
    "Masticore",
    "Centaur Courser",
    "Wall of Blossoms",
    "Yavimaya, Cradle of Growth",
    "Squee, Goblin Nabob",
    "Kozilek, Butcher of Truth",
    "Mana Leak",
    "Outcaster Trailblazer",
    "Genesis",
    "Bloodrock Cyclops",
    "Anticausal Vestige",
    "Red Tiger Mechan",
    "Gaea's Blessing",
    "Vampiric Tutor",
    "Worldly Tutor",
    "Sword of Light and Shadow",
    "Ramosian Sergeant",
    "Mind Stone",
    "Vendilion Clique",
    "Brain Maggot",
    "Reverent Mantra",
    "Mogg Fanatic",
    "Force of Virtue",
    "Pyrokinesis",
    "Skeletal Scrying",
    "Flash of Insight",
    "Opt",
    "Coffin Purge",
    "Battle Screech",
    "Fateful Absence",
    "Underworld Breach",
    "Brain Freeze",
    "Misdirection",
    "Leyline of Hope",
    "Chaplain's Blessing",
    "Golgari Grave-Troll",
    "Memnite",
    "Senu, Keen-Eyed Protector",
    "Isamaru, Hound of Konda",
    "Thalia's Lieutenant",
    "Thalia, Guardian of Thraben",
    "Electrodominance",
    "Crashing Footfalls",
    "Chrome Host Seedshark",
    "Geist of Saint Traft",
    "Kinscaer Sentry",
    "Student of Warfare",
    "Tune the Narrative",
    "Galvanic Discharge",
    "Aria of Flame",
    "Invert Polarity",
    "Ill-Timed Explosion",
    "Hill Giant",
    "Stock Up",
    "Springbloom Druid",
    "Scuzzback Scrounger",
    "Warren Torchmaster",
    "Ty Lee, Artful Acrobat",
    "Excavating Anurid",
    "Sunset Saboteur",
    "Bloodrage Brawler",
    "Stoke the Flames",
    "Gamekeeper",
    "Spinner of Souls",
    "Gempalm Incinerator",
    "Ajani Resolute",
    "Teyo, Lightshield Expert",
    "Adorned Crocodile",
    "Qarsi Revenant",
    "Steel Wrecking Ball",
];

fn index() -> &'static IndexFile {
    static INDEX: OnceLock<IndexFile> = OnceLock::new();
    INDEX.get_or_init(|| {
        IndexFile::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../decks/index.jsonl"))
            .expect("decks/index.jsonl")
    })
}

fn cards(name: &str) -> Option<CardText> {
    match name {
        "Forest" | "Island" | "Plains" => Some(CardText::basic(name)),
        "Grizzly Bears" => Some(bears()),
        "Test Walker" => Some(walker()),
        "Test Refused Walker" => Some(refused_walker()),
        "Test Sanctum" => Some(face(
            "Test Sanctum",
            "Land",
            "",
            "{T}: Add {C}.\nWhenever you cast a colorless artifact spell, you may sacrifice this land. If you do, draw a card.",
            &[],
        )),
        "Test Painful Sanctum" => Some(face(
            "Test Painful Sanctum",
            "Land",
            "",
            "{T}, Pay 1 life: Add {C}.\nWhenever you cast a colorless artifact spell, you may sacrifice this land. If you do, draw a card.",
            &[],
        )),
        "Test Gizmo" => Some(CardText {
            mana_value: 0,
            ..face("Test Gizmo", "Artifact", "{0}", "", &[])
        }),
        "Test Trick" => Some(face("Test Trick", "Instant", "{1}", "You gain 1 life.", &[])),
        // Midnight Tilling's text, for nothing.
        "Test Tilling" => Some(face(
            "Test Tilling",
            "Sorcery",
            "{0}",
            "Mill four cards, then you may return a permanent card from among them to your hand.",
            &[Color::Green],
        )),
        // Bind to Life's text for four cards, for nothing.
        "Test Bind" => Some(face(
            "Test Bind",
            "Sorcery",
            "{0}",
            "Mill four cards. Then put a creature card from among them onto the battlefield.",
            &[Color::Green],
        )),
        // Golgari Grave-Troll's count, which the engine refuses from a
        // graveyard.
        "Test Grave Troll" => Some(CardText {
            pt: Some(pt(0, 0)),
            ..face(
                "Test Grave Troll",
                "Creature — Troll",
                "{4}{G}",
                "This creature enters with a +1/+1 counter on it for each creature card in your graveyard.",
                &[Color::Green],
            )
        }),
        // The same with a "may".
        "Test Mole" => Some(face(
            "Test Mole",
            "Sorcery",
            "{0}",
            "Mill four cards. You may put a creature card from among them onto the battlefield.",
            &[Color::Green],
        )),
        // Relentless Assault for no mana.
        "Test Fury" => Some(face(
            "Test Fury",
            "Sorcery",
            "{0}",
            "Untap all creatures that attacked this turn. After this main phase, there is an additional combat phase followed by an additional main phase.",
            &[Color::Red],
        )),
        "Test Survey" => Some(face("Test Survey", "Sorcery", "{U}", "Surveil 2.", &[Color::Blue])),
        "Test Overkill" => Some(face(
            "Test Overkill",
            "Sorcery",
            "{5}{B}",
            "Destroy target creature.\nOverload {2}{W}{W}",
            &[Color::Black],
        )),
        "Test Overblast" => Some(face(
            "Test Overblast",
            "Sorcery",
            "{W}",
            "Test Overblast deals 2 damage to any target.\nOverload {2}{W}{W}",
            &[Color::White],
        )),
        "Test Ritual" => Some(face(
            "Test Ritual",
            "Sorcery",
            "{2}{W}",
            "You gain 1 life.",
            &[Color::White],
        )),
        "Test Toxic Mite" => Some(CardText {
            pt: Some(pt(1, 1)),
            ..face(
                "Test Toxic Mite",
                "Creature — Phyrexian Mite",
                "{W}",
                "Toxic 2",
                &[Color::White],
            )
        }),
        "Test Rite" => Some(face(
            "Test Rite",
            "Sorcery",
            "{1}{W}",
            "You gain 1 life.",
            &[Color::White],
        )),
        "Test Dread Imp" => Some(CardText {
            pt: Some(pt(1, 1)),
            ..face(
                "Test Dread Imp",
                "Creature — Imp",
                "{B}",
                "Whenever a Swamp you control enters, choose one —\n\
                 • You draw a card and you lose 1 life.\n\
                 • This creature deals 2 damage to any target and you gain 2 life.",
                &[Color::Black],
            )
        }),
        // Terrarion's trigger beside a mana ability that sacrifices
        // nothing.
        "Test Gilded Bauble" => Some(face(
            "Test Gilded Bauble",
            "Artifact",
            "{1}",
            "{T}: Add {C}.\n\
             When this artifact is put into a graveyard from the battlefield, draw a card.",
            &[],
        )),
        // Terrarion's mana ability beside a trigger on something else.
        "Test Petal Charm" => Some(face(
            "Test Petal Charm",
            "Artifact",
            "{1}",
            "{T}, Sacrifice this artifact: Add {C}.\n\
             Whenever you cast an instant spell, draw a card.",
            &[],
        )),
        // Terrarion's mana ability beside a trigger on another artifact.
        "Test Grim Bauble" => Some(face(
            "Test Grim Bauble",
            "Artifact",
            "{1}",
            "{T}, Sacrifice this artifact: Add {C}.\n\
             Whenever another artifact you control is put into a graveyard from the battlefield, draw a card.",
            &[],
        )),
        // Terrarion, and a second trigger on something else.
        "Test Twin Terrarion" => Some(face(
            "Test Twin Terrarion",
            "Artifact",
            "{1}",
            "{T}, Sacrifice this artifact: Add {C}.\n\
             When this artifact is put into a graveyard from the battlefield, draw a card.\n\
             Whenever you cast an instant spell, draw a card.",
            &[],
        )),
        "Test Choosy Imp" => Some(CardText {
            pt: Some(pt(1, 1)),
            ..face(
                "Test Choosy Imp",
                "Creature — Imp",
                "{B}",
                "{T}: Choose one —\n\
                 • You gain 2 life.\n\
                 • You lose 1 life.",
                &[Color::Black],
            )
        }),
        "Pelakka Predation" | "Pelakka Caverns" => Some(pelakka()),
        "Scalding Viper" | "Steam Clean" => Some(scalding_viper()),
        "Delver of Secrets" | "Insectile Aberration" => Some(delver()),
        "Concealing Curtains" | "Revealing Eye" => Some(curtains()),
        "Ashling, Rekindled" | "Ashling, Rimebound" => Some(ashling()),
        "Thing in the Ice" | "Awoken Horror" => Some(thing_in_the_ice()),
        "Katilda, Dawnhart Martyr" | "Katilda's Rising Dawn" => Some(katilda()),
        "Goblin Glasswright" | "Craft with Pride" => Some(glasswright()),
        "Test Trick Goblin" => Some(trick_goblin()),
        // A max speed line granting the land an activated ability.
        "Test Raceway" => Some(face(
            "Test Raceway",
            "Land",
            "",
            "Start your engines!\n{T}: Add {C}.\nMax speed — {T}: You gain 1 life.",
            &[],
        )),
        "Fire" | "Ice" | "Fire // Ice" => Some(fire_ice()),
        n if INDEXED.contains(&n) => Some(deck::card(n, index()).unwrap()),
        _ => None,
    }
}

/// A one-game match: the export's header, then `lines`, each given a
/// timestamp.
fn run(lines: &str) -> (log::Game, Replay) {
    run_with(lines, &mut cards, &[])
}

/// As `run`, with these cards and the lands a search may find that the log
/// never names.
fn run_with(
    lines: &str,
    cards: &mut dyn FnMut(&str) -> Option<CardText>,
    unseen: &[UnseenLand],
) -> (log::Game, Replay) {
    let body: String = lines
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            if l.starts_with("Winner:") {
                format!("{l}\n")
            } else {
                format!("[12:00:00] {l}\n")
            }
        })
        .collect();
    let text = format!("Freeform\ntest\nTourney\nalice,bob\n== Game 1 (1) ==\n[Time] 0\n{body}");
    let m = log::parse(&text).unwrap();
    let g = m.games[0].clone();
    assert_eq!(g.unrecognised().count(), 0, "{:?}", g.entries);
    let r = replay(&m, &g, cards, unseen);
    (g, r)
}

/// Two turns each of land drops and a vanilla creature, with bob's
/// mulligan to six and the draw-step lines newer logs print, to alice's
/// concession: every line followed, and the engine ends where the log does.
#[test]
fn land_drops_and_a_vanilla_creature_replay_to_the_end() {
    let (_, r) = run("
        alice chooses to play first.
        bob mulligans to six cards.
        alice begins the game with seven cards in hand.
        bob puts a card on the bottom of their library and begins the game with six cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.turn(), 4);
    assert_eq!(game.active(), BOB);
    // CR 103.4: constructed starts at 20.
    assert_eq!(game.player(ALICE).life(), 20);
    // Seven, less the land and the Bears, and one drawn on turn 3.
    assert_eq!(game.player(ALICE).hand().len(), 7 - 1 - 1 + 1 - 1);
    // Six after the mulligan, a draw and a land each turn.
    assert_eq!(game.player(BOB).hand().len(), 6);
    assert_eq!(game.player(BOB).library().len(), 60 - 6 - 2);
    let bears: Vec<_> = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears"))
        .collect();
    assert_eq!(bears.len(), 1);
    // Both Forests paid for it.
    let forests_tapped = game
        .permanents()
        .values()
        .filter(|p| p.tapped && game.card(p.card).is_some_and(|c| c.name == "Forest"))
        .count();
    assert_eq!(forests_tapped, 2);
    // Every card still in a hand or library is one the log never showed.
    assert!(game
        .player(BOB)
        .hand()
        .iter()
        .all(|c| game.card(*c).is_none()));
}

/// CR 305.2: a second land in a turn. Magic Online wouldn't log one, so
/// a log that has it (here, written by hand) must stop the replay there.
#[test]
fn a_second_land_in_a_turn_stops_the_replay() {
    let (g, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        alice plays [Forest].
        Turn 1: bob
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "alice plays [Forest].");
    assert_eq!(*entry, 3);
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::NeverOffered {
            what: "play Forest".into()
        })
    );
}

/// CR 601.2g–h: Grizzly Bears off one Forest can't be paid for.
#[test]
fn a_spell_the_player_cant_afford_stops_the_replay() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        alice casts [Grizzly Bears].
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::Unpayable {
            card: "Grizzly Bears".into()
        }))
    );
}

/// The turn a line is in has to be the engine's: bob can't play a land
/// in alice's turn.
#[test]
fn a_land_in_the_opponents_turn_stops_the_replay() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        bob plays [Island].
    ");
    assert!(
        matches!(
            r.end.stop(),
            Some(Stop::Diverged(Divergence::NeverOffered { .. }))
        ),
        "{:?}",
        r.end
    );
}

/// A card the engine has no lowering for is refused by name, and a line
/// the replay doesn't follow yet is named by its kind.
#[test]
fn refusals_and_unfollowed_lines_are_named() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        alice casts [Chain Lightning] targeting bob.
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::UnknownCard("Chain Lightning".into()))
    );
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        bob is being attacked by [Grizzly Bears]
    ");
    // No creature to attack with.
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("diverged: NeverOffered".to_string())
    );
}

/// The London mulligan (CR 103.5) puts one card on the bottom per
/// mulligan; a log that keeps six without bottoming one isn't London.
#[test]
fn a_mulligan_without_bottoming_is_not_london() {
    let (_, r) = run("
        alice chooses to play first.
        alice mulligans to six cards.
        alice begins the game with six cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
    ");
    assert_eq!(r.end.stop(), Some(&Stop::Setup(SetupStop::NotLondon)));
    assert!(r.game.is_none());
}

/// A card named from a hidden one in the same main phase it is cast in
/// is offered there: the engine is asked again once it is named.
#[test]
fn a_card_named_in_the_main_phase_is_cast_in_it() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Grizzly Bears].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(
        game.step_now(),
        chancellor_of_the_spires::game::Step::PrecombatMain
    );
}

fn on_battlefield(game: &chancellor_of_the_spires::game::Game, name: &str) -> usize {
    game.permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|c| c.name == name))
        .count()
}

/// CR 602.2, 701.23, 701.24: a fetchland activated, its search answered by
/// the replay since the log never says what was found. Alice's spells this
/// game need {R} and {G} alike and she plays a Mountain and a Forest, so
/// the first basic tried is a Mountain, with which Grizzly Bears on Island
/// can't be paid for; the replay goes back to the search, finds a Forest
/// instead, and the rest follows.
#[test]
fn a_fetchland_finds_what_later_spells_need() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Wooded Foothills].
        alice activates an ability of [Wooded Foothills] ( Search your library for a Mountain or Forest card, put it onto the battlefield, then shuffle.).
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Island].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Mountain].
        alice casts [Raging Goblin].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("chose again: found Forest")),
        "{:#?}",
        r.trace
    );
    let game = r.game.unwrap();
    // CR 119.4: the fetch's life.
    assert_eq!(game.player(ALICE).life(), 19);
    assert_eq!(on_battlefield(&game, "Wooded Foothills"), 0);
    assert_eq!(on_battlefield(&game, "Forest"), 2);
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 1);
    assert_eq!(on_battlefield(&game, "Raging Goblin"), 1);
}

/// CR 701.23a: of the basics a search may find, a colour the player's
/// spells need that no land the log shows them playing makes is tried
/// first: Alice's Mountain makes red and nothing she plays makes green,
/// so her Wooded Foothills finds the Forest with no going back.
#[test]
fn a_fetchland_finds_first_a_colour_no_land_played_makes() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Wooded Foothills].
        alice activates an ability of [Wooded Foothills] ( Search your library for a Mountain or Forest card, put it onto the battlefield, then shuffle.).
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Mountain].
        alice casts [Raging Goblin].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Mountain].
        alice casts [Grizzly Bears].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace.iter().any(|t| t.did.starts_with("found Forest")),
        "{:#?}",
        r.trace
    );
    assert!(
        !r.trace.iter().any(|t| t.did.starts_with("chose again")),
        "{:#?}",
        r.trace
    );
}

/// CR 704.3, 704.5j, 603.3: a second copy of a legendary enchantment
/// entering triggers, and the legend rule's choice comes first, as the
/// replay goes on to the trigger the log shows: the second copy's.
#[test]
fn a_legendary_permanents_trigger_waits_on_the_legend_rule() {
    let oath = || {
        face(
            "Oath of Testing",
            "Legendary Enchantment",
            "{G}",
            "When this enchantment enters, you gain 1 life.",
            &[Color::Green],
        )
    };
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        alice casts [Oath of Testing].
        alice puts a triggered ability from [Oath of Testing] onto the stack (When this enchantment enters, you gain 1 life.).
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Oath of Testing].
        alice puts a triggered ability from [Oath of Testing] onto the stack (When this enchantment enters, you gain 1 life.).
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Oath of Testing" => Some(oath()),
            n => cards(n),
        },
        &[],
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("kept the first of 2 legendary")),
        "{:#?}",
        r.trace
    );
    let game = r.game.unwrap();
    assert_eq!(on_battlefield(&game, "Oath of Testing"), 1);
}

/// CR 704.5j: which copy was kept the log never says, and a later line
/// tells: the old Test Rock was tapped for Grizzly Bears, so keeping it
/// leaves nothing to pay for Trinket, and the replay goes back and keeps
/// the new one.
#[test]
fn the_legend_rule_keeps_the_copy_later_lines_need() {
    let rock = || {
        face(
            "Test Rock",
            "Legendary Artifact",
            "{0}",
            "{T}: Add {C}.\nWhen this artifact enters, you gain 1 life.",
            &[],
        )
    };
    let trinket = || face("Trinket", "Artifact", "{1}", "", &[]);
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        alice casts [Test Rock].
        alice puts a triggered ability from [Test Rock] onto the stack (When this artifact enters, you gain 1 life.).
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice casts [Grizzly Bears].
        alice casts [Test Rock].
        alice puts a triggered ability from [Test Rock] onto the stack (When this artifact enters, you gain 1 life.).
        alice casts [Trinket].
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Test Rock" => Some(rock()),
            "Trinket" => Some(trinket()),
            n => cards(n),
        },
        &[],
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("chose again: kept another")),
        "{:#?}",
        r.trace
    );
}

/// CR 701.23a: a permanent later lines show acting that no line casts or
/// plays came from somewhere the log doesn't show, so a search that may
/// find it tries it first. Alice's spells need only green, which would put
/// a Forest first, but a Forest-typed land with Forbidden Orchard's trigger
/// triggers the next turn and was never played: her Wooded Foothills finds
/// it with no going back.
#[test]
fn a_search_finds_first_a_permanent_later_lines_show_acting_but_none_plays() {
    let grove = || {
        face(
            "Orchard Grove",
            "Land — Forest",
            "",
            "Whenever you tap this land for mana, target opponent creates a 1/1 colorless Spirit creature token.",
            &[],
        )
    };
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Wooded Foothills].
        alice activates an ability of [Wooded Foothills] ( Search your library for a Mountain or Forest card, put it onto the battlefield, then shuffle.).
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice puts a triggered ability from [Orchard Grove] onto the stack (Whenever you tap this land for mana, target opponent creates a 1/1 colorless Spirit creature token.) targeting bob.
        bob's [Orchard Grove] creates a Spirit Token under bob's control.
        alice casts [Llanowar Elves].
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Orchard Grove" => Some(grove()),
            n => cards(n),
        },
        &[],
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("found Orchard Grove")),
        "{:#?}",
        r.trace
    );
    assert!(
        !r.trace.iter().any(|t| t.did.starts_with("chose again")),
        "{:#?}",
        r.trace
    );
    assert_eq!(on_battlefield(&r.game.unwrap(), "Orchard Grove"), 1);
}

/// The other way round: a search that puts its card into a hand can't
/// explain a permanent later lines show acting that no line plays, which
/// would have had to be played to act, so it tries the rest in their order.
#[test]
fn a_search_into_a_hand_doesnt_first_find_a_permanent_none_plays() {
    let tutor = || {
        face(
            "Hand Tutor",
            "Sorcery",
            "{G}",
            "Search your library for a card, put that card into your hand, then shuffle.",
            &[Color::Green],
        )
    };
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        alice casts [Hand Tutor].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice activates an ability of [Mishra's Factory] ( This land becomes a 2/2 Assembly-Worker artifact creature until end of turn. It's still a land.)
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Hand Tutor" => Some(tutor()),
            n => cards(n),
        },
        &[],
    );
    let first = r
        .trace
        .iter()
        .find(|t| t.did.starts_with("found "))
        .expect("a find");
    assert!(
        !first.did.starts_with("found Mishra's Factory"),
        "{:#?}",
        r.trace
    );
}

/// CR 701.23b: when the log says the search failed, it found nothing, and
/// Grizzly Bears off one Island can't be paid for.
#[test]
fn a_search_the_log_says_failed_finds_nothing() {
    let (g, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Wooded Foothills].
        alice activates an ability of [Wooded Foothills] ( Search your library for a Mountain or Forest card, put it onto the battlefield, then shuffle.).
        alice fails to find a Mountain or Forest card.
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Island].
        alice casts [Grizzly Bears].
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "alice casts [Grizzly Bears].");
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::Unpayable {
            card: "Grizzly Bears".into()
        })
    );
}

/// CR 614.12a, 119.4: the log never says whether a shock land's 2 life was
/// paid. The replay doesn't pay, so Stomping Ground enters tapped, unless
/// a spell that turn can't be paid for otherwise: here Raging Goblin, cast
/// off it the turn it is played, so the replay goes back and pays.
#[test]
fn a_shock_land_is_paid_for_only_when_what_follows_needs_it() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Stomping Ground].
        alice casts [Raging Goblin].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did == "chose again: paid 2 life for Stomping Ground to enter untapped"));
    assert_eq!(r.game.unwrap().player(ALICE).life(), 18);

    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Stomping Ground].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice casts [Raging Goblin].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did == "Stomping Ground enters tapped, no life paid"));
    assert_eq!(r.game.unwrap().player(ALICE).life(), 20);
}

/// CR 614.12a, 701.20a: the log never says whether Fortified Village
/// revealed a card. The replay reveals none, so it enters tapped, unless a
/// spell that turn can't be paid for otherwise: here Elite Vanguard, cast
/// off it the turn it is played. The hand is hidden, so a card in it is
/// named as one it may reveal, by a land its player plays in the match:
/// the Plains played the next turn.
#[test]
fn fortified_village_reveals_a_card_only_when_what_follows_needs_it() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Fortified Village].
        alice casts [Elite Vanguard].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Plains].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(r.trace.iter().any(|t| t.did
        == "revealed Plains, a card the hand hid, for Fortified Village to enter untapped"));

    // The Plains named for the first is in the hand still, so the second
    // reveals it, and two Elite Vanguards are cast off two Villages.
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Fortified Village].
        alice casts [Elite Vanguard].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Fortified Village].
        alice casts [Elite Vanguard].
        alice casts [Elite Vanguard].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Plains].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did == "chose again: revealed Plains for Fortified Village to enter untapped"));

    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Fortified Village].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice casts [Elite Vanguard].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did == "Fortified Village enters tapped, no card revealed"));

    // Only alice's own lands name her hidden card: bob's Plains doesn't,
    // and the card she revealed may be one no line names, so the replay
    // stops at the Village by name rather than diverge.
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Fortified Village].
        alice casts [Elite Vanguard].
        Turn 1: bob
        bob plays [Plains].
        bob has conceded from the game.
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event == "a card revealed from a hand that no line names"
                    && card == "Fortified Village"
        ),
        "{:?}",
        r.end
    );
}

/// CR 602.2b, 701.9a, 607.2a: Bomat Courier's "Discard your hand" prints
/// a line for each card, before the line activating it, which name the
/// hand alice held hidden; its card exiled face down, which no line
/// names, comes back to her hand. Lines naming fewer cards than the hand
/// holds are a hand the log shows otherwise.
#[test]
fn bomat_courier_discards_the_hand_the_lines_before_it_name() {
    let lines = |discards: usize| {
        let mut l = String::from(
            "
            alice chooses to play first.
            Turn 1: alice
            alice plays [Mountain].
            alice casts [Bomat Courier].
            Turn 1: bob
            bob plays [Island].
            Turn 2: alice
            alice plays [Mountain].
            bob is being attacked by [Bomat Courier]
            alice puts triggered ability from [Bomat Courier] onto the stack (Whenever this creature attacks, exile the top card of your library face down.).
            ",
        );
        for _ in 0..discards {
            l.push_str("alice discards [Lightning Bolt].\n");
        }
        l.push_str(
            "alice activates an ability of [Bomat Courier] (Put all cards exiled with this creature into their owners' hands.)
            Turn 2: bob
            bob plays [Island].
            bob has conceded from the game.",
        );
        l
    };
    let (_, r) = run(&lines(5));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(ALICE).hand().len(), 1);
    let graveyard = game.player(ALICE).graveyard();
    assert_eq!(
        graveyard
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Lightning Bolt"))
            .count(),
        5
    );

    let (_, r) = run(&lines(4));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Discards { log: 4, engine: 5 }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// A run of discard lines before an activation is its cost only if the
/// cost discards the whole hand: before Survival of the Fittest's
/// "Discard a creature card", a discard no instruction made is a line
/// the replay can't follow, not a second card its cost took.
#[test]
fn a_run_of_discards_is_no_one_card_cost() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Swamp].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Survival of the Fittest].
        Turn 2: bob
        bob plays [Swamp].
        Turn 3: alice
        alice discards [Forest].
        alice discards [Llanowar Elves].
        alice activates an ability of [Survival of the Fittest] ( Search your library for a creature card, reveal that card, put it into your hand, then shuffle.).
        alice reveals [Wall of Roots].
        bob has conceded from the game.
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event == "Discards" && card == "Forest"
        ),
        "{:?}",
        r.end
    );
}

/// CR 700.2a, 608.2c: Kolaghan's Command's two modes, quoted on the cast
/// line or said on a "Chosen mode:" line each after it, choose that pair:
/// bob discards and his Elite Vanguard takes 2 and dies.
fn kolaghans_command(cast: &str) -> Replay {
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Elite Vanguard].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        {cast}
        bob discards [Plains].
        alice has conceded from the game.
    "
    );
    run(&lines).1
}

#[test]
fn a_modal_spell_s_two_modes_are_read_from_its_line_or_the_lines_after() {
    for cast in [
        "alice casts [Kolaghan's Command] choosing \"Target player discards a card.\" and \"Kolaghan's Command deals 2 damage to any target.\" targeting bob and [Elite Vanguard] (Kolaghan's Command deals 2 damage to any target.).",
        "alice casts [Kolaghan's Command] targeting bob, and [Elite Vanguard].
        Chosen mode: Target player discards a card.
        Chosen mode: Kolaghan's Command deals 2 damage to any target.",
    ] {
        let r = kolaghans_command(cast);
        assert_eq!(r.end, End::Finished, "{:?}", r.trace);
        let game = r.game.unwrap();
        let graveyard: Vec<String> = game
            .player(BOB)
            .graveyard()
            .iter()
            .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
            .collect();
        assert_eq!(graveyard, ["Plains", "Elite Vanguard"], "{cast}");
    }
}

/// A mode cut short to "..." begins every mode's text: it says none of
/// them, and the replay stops at the mode unsaid, never taking the first.
#[test]
fn a_mode_cut_short_that_begins_several_is_no_mode() {
    let r = kolaghans_command(
        "alice casts [Kolaghan's Command] choosing \"Target player discards a card.\" and \"...\" targeting bob and [Elite Vanguard].",
    );
    assert!(
        format!("{:?}", r.end).contains("Unlogged { what: \"the mode of Kolaghan's Command\" }"),
        "{:?}",
        r.end
    );
}

/// A mode said twice is no choice of two modes (CR 700.2d): the replay
/// stops at it.
#[test]
fn a_mode_said_twice_is_not_chosen() {
    let r = kolaghans_command(
        "alice casts [Kolaghan's Command] targeting bob, and bob.
        Chosen mode: Target player discards a card.
        Chosen mode: Target player discards a card.",
    );
    assert!(
        format!("{:?}", r.end).contains("a mode of Kolaghan's Command chosen twice"),
        "{:?}",
        r.end
    );
}

/// Gitaxian Probe's "Look at target player's hand": bob's hand, looked at
/// by alice (CR 701.20e), shown in the log as bob revealing all of it with
/// the Probe, which names its hidden cards; the cards bob plays after are
/// those, and a hand a card shorter than the engine's diverges.
#[test]
fn a_hand_looked_at_names_its_cards() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Gitaxian Probe] targeting bob.
        bob reveals 7 cards with [Gitaxian Probe]: [Plains], [Plains], [Savannah Lions], [Elite Vanguard], [Plains], [Plains], [Plains].
        alice draws a card with [Gitaxian Probe].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Savannah Lions].
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let named: Vec<String> = game
        .player(BOB)
        .hand()
        .iter()
        .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
        .collect();
    // The seven looked at, less the Plains and Lions played; the card
    // drawn after is no line's.
    assert_eq!(named.len(), 5, "{named:?}");
    assert!(named.contains(&"Elite Vanguard".to_string()), "{named:?}");
    // A log that never prints the look leaves the hand hidden: it was
    // shown to alice alone, and nothing reads it (CR 701.20e).
    let unprinted = lines.replacen(
        "\n        bob reveals 7 cards with [Gitaxian Probe]: [Plains], [Plains], [Savannah Lions], [Elite Vanguard], [Plains], [Plains], [Plains].",
        "",
        1,
    );
    assert_ne!(unprinted, lines);
    let (_, r) = run(&unprinted);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert!(
        !game
            .player(BOB)
            .hand()
            .iter()
            .any(|c| game.card(*c).is_some_and(|t| t.name == "Elite Vanguard")),
        "nothing named it"
    );
    // A second Probe, paid with 2 life, looks at the hand the first named:
    // nothing is hidden, so nothing is asked, and the line lists the hand.
    let probe = "alice casts [Gitaxian Probe] targeting bob.
        bob reveals 7 cards with [Gitaxian Probe]: [Plains], [Plains], [Savannah Lions], [Elite Vanguard], [Plains], [Plains], [Plains].
        alice draws a card with [Gitaxian Probe].";
    let twice = lines.replacen(probe, &format!("{probe}\n{probe}"), 1);
    assert_ne!(twice, lines);
    let (_, r) = run(&twice);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("nothing in it hidden")),
        "{:?}",
        r.trace
    );
    // The look that just resolved listing a card the hand hasn't, or fewer
    // than it holds, disagrees with the engine.
    let other = lines.replacen(
        probe,
        &format!(
            "{probe}\n{}",
            probe.replace("[Elite Vanguard]", "[Savannah Lions]")
        ),
        1,
    );
    let (_, r) = run(&other);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::NotInHand {
            card: "Savannah Lions".into()
        })),
        "{:?}",
        r.end
    );
    let fewer = lines.replacen(
        probe,
        &format!(
            "{probe}\n{}",
            probe
                .replace("7 cards", "6 cards")
                .replace("[Elite Vanguard], ", "")
        ),
        1,
    );
    let (_, r) = run(&fewer);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::HandSize { log: 6, engine: 7 })),
        "{:?}",
        r.end
    );
    // A two-faced card is listed by its front face's name.
    let delver = twice.replace("[Elite Vanguard]", "[Delver of Secrets]");
    let (_, r) = run(&delver);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("nothing in it hidden")),
        "{:?}",
        r.trace
    );
    let short = lines.replace("[Plains], [Plains], [Plains].\n", "[Plains], [Plains].\n");
    let short = short.replace(
        "7 cards with [Gitaxian Probe]",
        "6 cards with [Gitaxian Probe]",
    );
    assert_ne!(short, lines);
    let (_, r) = run(&short);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::HandSize { log: 6, engine: 7 })),
        "{:?}",
        r.end
    );
}

/// Revealing Eye's hand revealed, as Magic Online prints it before the
/// discard: "reveals their hand to [Revealing Eye]'s ability, containing
/// …" is the whole hand, the card discarded in it (CR 701.20a), so it
/// names bob's seven hidden cards, and the "discards" line after it is
/// the card chosen (CR 701.9a), then the draw "if you do" (CR 608.2c).
#[test]
fn a_hand_revealed_before_its_discard_is_the_whole_hand() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Concealing Curtains].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        alice activates an ability of [Concealing Curtains] (Transform this creature.)
        [Concealing Curtains] transforms into [Revealing Eye].
        alice puts a triggered ability from [Revealing Eye] onto the stack (When this creature transforms into Revealing Eye, target opponent reveals their hand. You may choose...) targeting bob.
        bob reveals their hand to [Revealing Eye]'s ability, containing [Plains], [Plains], [Grizzly Bears], [Plains], [Plains], [Plains], and [Plains].
        bob discards [Grizzly Bears].
        bob draws a card with [Revealing Eye].
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let names = |cards: &imbl::Vector<chancellor_of_the_spires::game::CardId>| -> Vec<String> {
        cards
            .iter()
            .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
            .collect()
    };
    assert_eq!(names(game.player(BOB).graveyard()), ["Grizzly Bears"]);
    assert_eq!(game.player(BOB).hand().len(), 7);
    assert_eq!(
        names(game.player(BOB).hand())
            .iter()
            .filter(|n| *n == "Plains")
            .count(),
        6
    );

    // Nothing chosen, and then a discard that pays for a cycling: the
    // cost's, not a card chosen from the hand, so Revealing Eye discards
    // nothing, and the replay stops at the cycling, which Grizzly Bears
    // has no ability to do.
    let cycled = lines.replace(
        "        bob discards [Grizzly Bears].\n        bob draws a card with [Revealing Eye].\n",
        "        bob discards [Grizzly Bears].\n        bob cycles [Grizzly Bears].\n",
    );
    assert_ne!(cycled, lines);
    let (_, r) = run(&cycled);
    assert_eq!(r.end.entry(), Some(23), "{:?}", r.end);
    let game = r.game.unwrap();
    assert!(game.player(BOB).graveyard().is_empty());

    // Read as the hand after the discard, it is a card short of bob's.
    let short = lines.replace(
        "[Plains], [Plains], [Grizzly Bears], [Plains], [Plains], [Plains], and [Plains].",
        "[Plains], [Plains], [Plains], [Plains], [Plains], and [Plains].",
    );
    let (_, r) = run(&short);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::NotInHand {
            card: "Grizzly Bears".into()
        })),
        "{:?}",
        r.end
    );
}

/// A hand of one card revealed to Duress, which Magic Online prints
/// without its count, "reveals [Duress] with [Duress].", is the whole
/// hand (CR 701.20a): it names the hidden card, and the card chosen is
/// discarded. A line revealing it with another card is no reveal of this
/// hand, which then stops by name.
#[test]
fn a_hand_of_one_revealed_to_duress_is_its_line() {
    let lines = "
        alice chooses to play first.
        bob mulligans to six cards.
        bob mulligans to five cards.
        bob mulligans to four cards.
        bob mulligans to three cards.
        bob mulligans to two cards.
        alice begins the game with seven cards in hand.
        bob puts five cards on the bottom of their library and begins the game with two cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Elite Vanguard].
        Turn 2: alice
        alice draws a card.
        alice casts [Duress] targeting bob.
        bob reveals [Duress] with [Duress].
        bob discards [Duress].
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let names = |cards: &imbl::Vector<chancellor_of_the_spires::game::CardId>| -> Vec<String> {
        cards
            .iter()
            .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
            .collect()
    };
    assert_eq!(names(game.player(BOB).graveyard()), ["Duress"]);
    assert!(game.player(BOB).hand().is_empty());

    let other = lines.replace(
        "bob reveals [Duress] with [Duress].",
        "bob reveals [Duress] with [Gitaxian Probe].",
    );
    let (_, r) = run(&other);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Unfollowed {
            event: "Reveals with Gitaxian Probe".into(),
            card: Some("Duress".into()),
        }),
        "{:?}",
        r.end
    );
}

/// Duress and Champion of the Parish, as newer logs print them: the
/// target chosen as Duress is cast (CR 601.2c); bob's whole hand revealed
/// (CR 701.20a), which names its hidden cards and must be as many as the
/// engine's; the card alice chose discarded; and Champion's trigger on the
/// stack when the log shows it (CR 603.3), growing it as it resolves.
#[test]
fn a_revealed_hand_and_a_trigger_replay() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Duress] targeting bob.
        bob reveals 7 cards with [Duress]: [Plains], [Plains], [Champion of the Parish], [Elite Vanguard], [Duress], [Plains], [Plains].
        bob discards [Duress].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Champion of the Parish].
        Turn 2: alice
        alice draws a card.
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Elite Vanguard].
        bob puts triggered ability from [Champion of the Parish] onto the stack (Whenever another Human you control enters, put a +1/+1 counter on this creature.).
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let names = |cards: &imbl::Vector<chancellor_of_the_spires::game::CardId>| -> Vec<String> {
        cards
            .iter()
            .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
            .collect()
    };
    assert_eq!(names(game.player(BOB).graveyard()), ["Duress"]);
    assert_eq!(names(game.player(ALICE).graveyard()), ["Duress"]);
    let champion = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Champion of the Parish")
        })
        .map(|(id, _)| *id)
        .unwrap();
    // On the stack still: alice conceded with it there.
    assert_eq!(game.stack().len(), 1);
    assert_eq!(game.characteristics()[&champion].pt, Some(pt(1, 1)));

    // Without the trigger's line, the engine's trigger is one the log
    // never shows.
    let unlogged = lines.replace(
        "bob puts triggered ability from [Champion of the Parish] onto the stack (Whenever another Human you control enters, put a +1/+1 counter on this creature.).",
        "Turn 3: alice",
    );
    let (_, r) = run(&unlogged);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::UnloggedTrigger {
            card: "Champion of the Parish".into()
        }))
    );
    // A hand revealed with a card fewer than the engine's diverges.
    let short = lines.replace("[Duress], [Plains], [Plains].", "[Duress], [Plains].");
    let (_, r) = run(&short);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::HandSize { log: 6, engine: 7 }))
    );
}

/// Vendilion Clique as the log prints it: its trigger targeting bob, the
/// card alice chose from his hand looked at (CR 701.20e) printed only as
/// "reveals [X] and puts it on the bottom of their library", which names
/// that hidden card of his hand, then his draw.
#[test]
fn a_card_chosen_from_a_hand_looked_at_replays() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Vendilion Clique].
        alice puts a triggered ability from [Vendilion Clique] onto the stack (When Vendilion Clique enters, look at target player's hand. You may choose a nonland card from it. I...) targeting bob.
        bob reveals [Elite Vanguard] and puts it on the bottom of their library.
        bob draws a card with [Vendilion Clique].
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let bottom = *game.player(BOB).library().back().unwrap();
    assert_eq!(game.card(bottom).unwrap().name, "Elite Vanguard");
    // One bottomed, one drawn.
    assert_eq!(game.player(BOB).hand().len(), 7);
    assert_eq!(game.player(BOB).library().len(), 60 - 7 - 2 + 1 - 1);

    // With no line for a card chosen, none was, and bob draws nothing.
    let none = lines.replace(
        "bob reveals [Elite Vanguard] and puts it on the bottom of their library.\n        bob draws a card with [Vendilion Clique].\n",
        "Turn 3: bob\n        bob draws a card.\n",
    );
    assert_ne!(none, lines);
    let (_, r) = run(&none);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    // The trigger resolved, choosing none, before bob's turn: his only
    // draw is his draw step's.
    assert!(game.stack().is_empty());
    assert_eq!(game.player(BOB).hand().len(), 8);
    assert_eq!(game.player(BOB).library().len(), 60 - 7 - 3);
    let bottom = *game.player(BOB).library().back().unwrap();
    assert!(game.card(bottom).is_none());

    // A land is no nonland card: the log choosing one is no game the
    // engine plays.
    let land = lines.replace("reveals [Elite Vanguard]", "reveals [Plains]");
    let (_, r) = run(&land);
    assert!(r.end.stop().is_some(), "{:?}", r.trace);
}

/// Brain Maggot's "Exile that card until this creature leaves the
/// battlefield" from bob's revealed hand, which the log lists whole before
/// the exile and never names the card taken: with the Maggot there it
/// stops by name; Bolted in response, nothing moves (CR 610.3b) and the
/// game goes on; a list a card short of his hand diverges.
#[test]
fn a_card_exiled_until_its_source_leaves_from_a_revealed_hand_replays() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Brain Maggot].
        alice puts a triggered ability from [Brain Maggot] onto the stack (When this creature enters, target opponent reveals their hand and you choose a nonland card from it....) targeting bob.
        bob reveals their hand to [Brain Maggot]'s ability, containing [Mountain], [Mountain], [Mountain], [Mountain], [Elite Vanguard], [Lightning Bolt], and [Mountain].
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert!(
        matches!(
            r.end.stop(),
            Some(Stop::Unfollowed { event, .. }) if event.contains("listed whole")
        ),
        "{:?}",
        r.end
    );

    // Bolted in response: the hand is listed, and nothing is exiled.
    let bolted = lines
        .replace(
            "targeting bob.\n",
            "targeting bob.\n        bob casts [Lightning Bolt] targeting [Brain Maggot].\n",
        )
        .replace(" [Lightning Bolt], and [Mountain].", " and [Mountain].");
    assert_ne!(bolted, lines);
    let (_, r) = run(&bolted);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert!(game.exile().is_empty());
    assert_eq!(game.player(BOB).hand().len(), 7);

    // A card short: the engine's hand is bigger than the log's.
    let short = lines.replace(
        " [Lightning Bolt], and [Mountain].",
        " and [Lightning Bolt].",
    );
    assert_ne!(short, lines);
    let (_, r) = run(&short);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::HandSize { log: 6, engine: 7 }))
    );
}

/// An attack and a block as the log prints them (CR 508.1, 509.1): Raging
/// Goblin attacks with haste the turn it is cast, unblocked; the next
/// turn Grizzly Bears block it and it dies (CR 510.1c, 704.5g). The
/// damage itself is never printed, so the engine's life total is the
/// check.
#[test]
fn an_attack_and_a_block_replay() {
    let lines = "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Raging Goblin].
        bob is being attacked by [Raging Goblin]
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        Turn 2: bob
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        bob is being attacked by [Raging Goblin]
        [Grizzly Bears] blocks [Raging Goblin].
        Turn 3: bob
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 19);
    let graveyard: Vec<String> = game
        .player(ALICE)
        .graveyard()
        .iter()
        .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
        .collect();
    assert_eq!(graveyard, ["Raging Goblin"]);
    // A block the engine calls illegal: a creature that isn't there.
    let (_, r) = run(&lines.replace("[Grizzly Bears] blocks", "[Mountain] blocks"));
    assert!(matches!(
        r.end.stop(),
        Some(Stop::Diverged(Divergence::NeverOffered { .. }))
    ));
}

/// A second attack in a turn, after Relentless Assault's "After this main
/// phase, there is an additional combat phase" (CR 500.8): the attack
/// line after the postcombat main phase's spell is that combat's, once
/// the spell resolves, and without the spell it is one no step is left
/// for.
#[test]
fn an_attack_in_an_additional_combat_replays() {
    let lines = "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Raging Goblin].
        bob is being attacked by [Raging Goblin]
        alice casts [Test Fury].
        bob is being attacked by [Raging Goblin]
        Turn 1: bob
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.unwrap().player(BOB).life(), 18);
    let (_, r) = run(&lines.replace("alice casts [Test Fury].\n", ""));
    assert!(
        matches!(
            r.end.stop(),
            Some(Stop::Diverged(Divergence::NeverOffered { .. }))
        ),
        "{:?}",
        r.end
    );
}

/// CR 509.1a: each blocker blocks one attacker, so both Raging Goblins
/// may block one of alice's two Grizzly Bears, and the log prints that as
/// it prints one on each. Only the Bears that died leaves Grim Lavamancer
/// a second card to exile, so the replay goes back to the blocks for it.
#[test]
fn two_blockers_may_block_one_of_two_attackers_of_a_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Raging Goblin].
        bob casts [Raging Goblin].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Grim Lavamancer].
        alice casts [Grizzly Bears].
        Turn 3: bob
        bob draws a card.
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Lightning Bolt] targeting bob.
        bob is being attacked by [Grizzly Bears] and [Grizzly Bears]
        [Raging Goblin] blocks [Grizzly Bears].
        [Raging Goblin] blocks [Grizzly Bears].
        bob exiles [Grizzly Bears] and [Lightning Bolt] with with [Grim Lavamancer]'s ability.
        alice activates an ability of [Grim Lavamancer] targeting bob ( Grim Lavamancer deals 2 damage to any target.).
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "chose again: read the blocks of creatures of one name another way"),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 1);
    assert_eq!(on_battlefield(&game, "Raging Goblin"), 0);
    assert_eq!(game.player(BOB).life(), 20 - 3 - 2 - 2);
}

/// A block taken back before blockers are declared (Magic Online prints
/// the click and its undoing) is no block: the Bears that "blocks" and
/// then "stops blocking" never does, and the Goblin's damage is bob's.
#[test]
fn a_block_taken_back_is_no_block() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Raging Goblin].
        bob is being attacked by [Raging Goblin]
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        Turn 2: bob
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        bob is being attacked by [Raging Goblin]
        [Grizzly Bears] blocks [Raging Goblin].
        [Grizzly Bears] stops blocking.
        Turn 3: bob
        alice has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 18);
    assert_eq!(on_battlefield(&game, "Raging Goblin"), 1);
}

/// Elephant Grass's tax on attacking its controller, never printed paid
/// (CR 508.1h): Raging Goblin attacks for free before it is cast and for
/// {2} after, both Mountains tapped to pay; with one Mountain the attack
/// is never offered. Its cumulative upkeep, also never printed paid, is
/// paid from the age counter line, and the Grass stays (CR 702.24a).
#[test]
fn elephant_grass_taxes_an_attack_and_its_upkeep_is_paid() {
    let lines = "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Raging Goblin].
        bob is being attacked by [Raging Goblin]
        Turn 1: bob
        bob plays [Forest].
        bob casts [Elephant Grass].
        Turn 2: alice
        alice plays [Mountain].
        bob is being attacked by [Raging Goblin]
        Turn 2: bob
        bob puts triggered ability from [Elephant Grass] onto the stack (Cumulative upkeep {1} (At the beginning of your upkeep, if this permanent is on the battlefield,...).
        bob puts an age counter on [Elephant Grass].
        bob plays [Forest].
        Turn 3: alice
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(r.trace.iter().any(|t| t.did.contains("paid {2} to attack")));
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 18);
    let grass = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Elephant Grass")
        })
        .map(|(id, _)| *id)
        .expect("kept");
    assert_eq!(
        game.counters_on(
            grass,
            &chancellor_of_the_spires::model::Counter::named("age")
        ),
        1
    );
    let (_, r) = run(&lines.replace(
        "Turn 2: alice\n        alice plays [Mountain].",
        "Turn 2: alice",
    ));
    assert!(
        matches!(
            r.end.stop(),
            Some(Stop::Diverged(Divergence::NeverOffered { .. }))
        ),
        "{:?}",
        r.end
    );
}

/// Bloodrock Cyclops's "This creature attacks each combat if able." (CR
/// 508.1d): the log's attack with it is followed, and a turn whose log
/// shows no attack while it could has the log leave it home, a
/// divergence naming it rather than an illegal declaration.
#[test]
fn a_creature_that_attacks_each_combat_left_home_diverges() {
    let lines = "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Mountain].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Mountain].
        alice casts [Bloodrock Cyclops].
        Turn 3: bob
        bob plays [Forest].
        Turn 4: alice
        bob is being attacked by [Bloodrock Cyclops]
        Turn 4: bob
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.unwrap().player(BOB).life(), 17);
    let (_, r) = run(&lines.replace("        bob is being attacked by [Bloodrock Cyclops]\n", ""));
    assert!(
        matches!(
            r.end.stop(),
            Some(Stop::Diverged(Divergence::StaysHome { card })) if card == "Bloodrock Cyclops"
        ),
        "{:?}",
        r.end
    );
}

/// Eternal Dragon's plainscycling (CR 702.29e), its Plains named by the
/// line revealing it, cycled in response to Rishadan Port's ability on the
/// Swamp that pays for it: resolving the ability first leaves only the
/// Wasteland to pay with, which the next line activates.
#[test]
fn typecycling_in_response_keeps_a_land_untapped() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        Turn 1: bob
        bob plays [Rishadan Port].
        Turn 2: alice
        alice plays [Plains].
        Turn 2: bob
        bob plays [Mountain].
        Turn 3: alice
        alice plays [Wasteland].
        Turn 3: bob
        bob plays [Mountain].
        Turn 4: alice
        bob activates an ability of [Rishadan Port] targeting [Swamp] ( Tap target land.).
        alice discards [Eternal Dragon].
        alice cycles [Eternal Dragon].
        alice reveals [Plains].
        alice plays [Plains].
        alice activates an ability of [Wasteland] targeting [Rishadan Port] ( Destroy target nonbasic land.).
        Turn 4: bob
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let graveyard: Vec<String> = game
        .player(BOB)
        .graveyard()
        .iter()
        .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
        .collect();
    assert_eq!(graveyard, ["Rishadan Port"]);
}

/// Goblin Lackey's "may" (CR 603.5, 608.2d): no line says the first was
/// followed, or which card it put onto the battlefield, so the replay
/// follows it and names the card from the next line that shows one of
/// alice's on the battlefield that no line cast, Raging Goblin attacking;
/// the second is declined by its own line.
#[test]
fn goblin_lackey_s_may_is_read_from_the_lines_after_it() {
    let lackey = "alice puts triggered ability from [Goblin Lackey] onto the stack (Whenever this creature deals damage to a player, you may put a Goblin permanent card from your hand onto the battlefield.).";
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Goblin Lackey].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        bob is being attacked by [Goblin Lackey]
        {lackey}
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        bob is being attacked by [Goblin Lackey] and [Raging Goblin]
        {lackey}
        alice chooses not to use [Goblin Lackey]'s ability.
        bob has conceded from the game.
    "
    );
    let (_, r) = run(&lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let on: Vec<String> = game
        .permanents()
        .values()
        .filter_map(|p| game.card(p.card).map(|t| t.name.clone()))
        .collect();
    assert_eq!(on.iter().filter(|n| *n == "Raging Goblin").count(), 1);
    assert_eq!(game.player(BOB).life(), 17);
}

/// Tempting Wurm's opponent's cards from their hand (CR 107.1c): no line
/// says which bob put onto the battlefield, so the replay names them from
/// the lines after it, the Grizzly Bears attacking in bob's next turn that
/// no line casts.
fn tempting_wurm(bob_attacks_with: &str, turns_later: bool) -> String {
    let later = if turns_later {
        "Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        Turn 3: bob"
    } else {
        "Turn 2: bob"
    };
    let wurm = "alice puts triggered ability from [Tempting Wurm] onto the stack (When Tempting Wurm enters the battlefield, each opponent may put any number of artifact, creature,...).";
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Tempting Wurm].
        {wurm}
        {later}
        bob draws a card.
        alice is being attacked by [{bob_attacks_with}]
        alice has conceded from the game.
    "
    )
}

#[test]
fn tempting_wurm_s_cards_are_read_from_the_lines_after_it() {
    let (_, r) = run(&tempting_wurm("Grizzly Bears", false));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let bears = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Grizzly Bears"))
        .count();
    assert_eq!(bears, 1);
}

/// A card bob attacks with in his next turn that the engine refuses is
/// refused where the Wurm's trigger puts it, never taken for none put:
/// that way would leave the attack unexplained and report it a divergence.
#[test]
fn tempting_wurm_s_refused_card_stops_at_the_trigger() {
    let (_, r) = run(&tempting_wurm("Geist of Saint Traft", false));
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Refused { card, .. } if card == "Geist of Saint Traft"),
        "{stop:?}"
    );
}

/// A card only a line after bob's next turn shows may have come some
/// other way, so none put is still tried, last: the replay follows the
/// trigger line and the turns after it, and stops only at the attack.
#[test]
fn tempting_wurm_tries_none_for_a_card_shown_turns_later() {
    let (g, r) = run(&tempting_wurm("Ulamog's Crusher", true));
    let End::Stopped { entry, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    let attack = g
        .entries
        .iter()
        .position(|e| format!("{:?}", e.event).contains("Attacked"))
        .expect("the attack line");
    assert_eq!(*entry, attack, "{:?}", r.end);
}

/// No line ever names a card bob put with the Wurm, so none is put first.
/// Then a line no way can follow (Grizzly Bears cast from two Swamps) may
/// be a card he put that no line names (a mana source, a cost reduction):
/// the replay stops there by name, not as the engine's divergence.
#[test]
fn tempting_wurm_with_no_card_named_stops_by_name_where_a_line_cant_be_followed() {
    let wurm = "alice puts triggered ability from [Tempting Wurm] onto the stack (When Tempting Wurm enters the battlefield, each opponent may put any number of artifact, creature,...).";
    let (g, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Tempting Wurm].
        {wurm}
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        bob casts [Grizzly Bears].
        alice has conceded from the game.
    "
    ));
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.end)
    };
    let cast = g
        .entries
        .iter()
        .position(|e| format!("{:?}", e.event).contains("Grizzly Bears"))
        .expect("the cast line");
    assert_eq!(*entry, cast, "{:?}", r.end);
    assert!(
        matches!(stop, Stop::Unfollowed { event, card: Some(c) }
            if event.contains("that no line names") && c == "Tempting Wurm"),
        "{stop:?}"
    );
}

/// The same line in bob's turn after his next is past what the Wurm's
/// choice is read to explain: the engine's divergence still.
#[test]
fn tempting_wurm_with_no_card_named_explains_no_line_after_its_choosers_next_turn() {
    let wurm = "alice puts triggered ability from [Tempting Wurm] onto the stack (When Tempting Wurm enters the battlefield, each opponent may put any number of artifact, creature,...).";
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Tempting Wurm].
        {wurm}
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        Turn 3: bob
        bob draws a card.
        bob casts [Grizzly Bears].
        alice has conceded from the game.
    "
    ));
    assert!(
        matches!(r.end.stop(), Some(Stop::Diverged(_))),
        "{:?}",
        r.end
    );
}

/// A line no hidden card of bob's explains (alice playing a land in bob's
/// turn, within the window his would be read in) is the engine's
/// divergence still, after a Wurm that no line names a card for.
#[test]
fn tempting_wurm_with_no_card_named_leaves_another_players_divergence_one() {
    let wurm = "alice puts triggered ability from [Tempting Wurm] onto the stack (When Tempting Wurm enters the battlefield, each opponent may put any number of artifact, creature,...).";
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Tempting Wurm].
        {wurm}
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        alice plays [Forest].
        bob has conceded from the game.
    "
    ));
    assert!(
        matches!(r.end.stop(), Some(Stop::Diverged(_))),
        "{:?}",
        r.end
    );
}

/// Show and Tell's two choosers (CR 101.4): alice chooses first, then
/// bob, and what both chose enters at once, so alice's choice is read
/// from the trigger lines only once bob has chosen too. Each `put` names
/// whose Elvish Visionary goes in; its trigger and draw are the lines.
fn show_and_tell(put: &[&str]) -> String {
    let lines: String = put
        .iter()
        .map(|who| {
            format!(
                "{who} puts triggered ability from [Elvish Visionary] onto the stack (When Elvish Visionary enters, draw a card.).
                "
            )
        })
        // Put on the stack in APNAP order, bob's resolves first (CR 603.3b).
        .chain(
            put.iter()
                .rev()
                .map(|who| format!("{who} draws a card with [Elvish Visionary]'s ability.\n")),
        )
        .collect();
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Show and Tell].
        {lines}
        alice has conceded from the game.
    "
    )
}

fn visionaries(r: &Replay) -> Vec<String> {
    let game = r.game.as_ref().unwrap();
    let chars = game.characteristics();
    let mut whose: Vec<String> = game
        .permanents()
        .iter()
        .filter(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Elvish Visionary")
        })
        .map(|(id, _)| {
            if chars[id].controller == ALICE {
                "alice".to_string()
            } else {
                "bob".to_string()
            }
        })
        .collect();
    whose.sort();
    whose
}

#[test]
fn show_and_tell_s_first_chooser_is_read_from_the_triggers_after_both_chose() {
    for put in [&["alice"][..], &["bob"], &["alice", "bob"]] {
        let (_, r) = run(&show_and_tell(put));
        assert_eq!(r.end, End::Finished, "{put:?}: {:?}", r.trace);
        assert_eq!(visionaries(&r), put, "{put:?}");
    }
}

/// None put stays a way when a name shown in bob's next turn is one the
/// Wurm can't have put (a planeswalker; Aether Vial, reanimation or a
/// later Show and Tell would be the same): the replay follows the trigger
/// and stops where the line shows it, not at the Wurm.
#[test]
fn tempting_wurm_tries_none_when_the_name_shown_soon_could_have_come_another_way() {
    let wurm = "alice puts triggered ability from [Tempting Wurm] onto the stack (When Tempting Wurm enters the battlefield, each opponent may put any number of artifact, creature,...).";
    let (g, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Tempting Wurm].
        {wurm}
        Turn 2: bob
        bob draws a card.
        bob activates an ability of [Liliana of the Veil] ( Each player discards a card.).
        alice has conceded from the game.
    "
    ));
    let End::Stopped { entry, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    let liliana = g
        .entries
        .iter()
        .position(|e| format!("{:?}", e.event).contains("Liliana"))
        .expect("the Liliana line");
    assert_eq!(*entry, liliana, "{:?}", r.end);
}

/// A spell of bob's aimed, by the end of his next turn, at a card of a
/// name no public zone holds and no line names before is aimed at one the
/// Wurm let him put: Lightning Bolt at his own Grizzly Bears. One he casts
/// first is what is aimed at, and a Bolt a turn later is too late to say.
fn tempting_wurm_then_bolt(bob: &str, later: &str) -> Replay {
    wurm_after("", bob, later)
}

/// As `tempting_wurm_then_bolt`, alice doing `alice3` the turn before the
/// Wurm.
fn wurm_after(alice3: &str, bob: &str, later: &str) -> Replay {
    let wurm = "alice puts triggered ability from [Tempting Wurm] onto the stack (When Tempting Wurm enters the battlefield, each opponent may put any number of artifact, creature,...).";
    run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        {alice3}
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 4: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Tempting Wurm].
        {wurm}
        Turn 4: bob
        bob draws a card.
        bob plays [Mountain].
        {bob}
        Turn 5: alice
        alice draws a card.
        Turn 5: bob
        bob draws a card.
        {later}
        alice has conceded from the game.
    "
    ))
    .1
}

#[test]
fn a_card_put_from_among_others_is_one_a_later_spell_aims_at() {
    let bolt = "bob casts [Lightning Bolt] targeting [Grizzly Bears].";
    let cast = "bob casts [Grizzly Bears].";
    for (bob, later, put) in [
        (bolt.to_string(), "", "Grizzly Bears"),
        (format!("{cast}\n{bolt}"), "", "none"),
    ] {
        let r = tempting_wurm_then_bolt(&bob, later);
        assert_eq!(r.end, End::Finished, "{bob}: {:#?}", r.trace);
        let said = format!("put {put} onto the battlefield from their hand");
        assert!(
            r.trace.iter().any(|t| t.did == said),
            "{bob}: {:#?}",
            r.trace
        );
    }
    // A name a line shows acting is tried before the one only a target
    // shows: the Raging Goblin alone, then, the Bolt finding no Bears,
    // both.
    let r = tempting_wurm_then_bolt(
        &format!("{bolt}\nalice is being attacked by [Raging Goblin]"),
        "",
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    // Gone back to: the first way, the Goblin alone, left no Bears.
    assert!(
        r.trace.iter().any(|t| t.did
            == "chose again: put Raging Goblin and Grizzly Bears onto the battlefield from their hand"),
        "{:#?}",
        r.trace
    );
    // A face-down permanent may be a Grizzly Bears, so the target names
    // nothing: none is put, and the Bolt's line is where it stops.
    let r = wurm_after("alice casts a card face down.", bolt, "");
    assert!(matches!(r.end, End::Stopped { .. }), "{:#?}", r.trace);
    assert!(
        r.trace.iter().all(|t| !t.did.contains("put Grizzly Bears")),
        "{:#?}",
        r.trace
    );
    // Past his next turn: no name, so the Bolt's line is where it stops.
    let r = tempting_wurm_then_bolt("", bolt);
    assert!(matches!(r.end, End::Stopped { .. }), "{:#?}", r.trace);
    assert!(
        !r.trace
            .iter()
            .any(|t| t.did == "put Grizzly Bears onto the battlefield from their hand"),
        "{:#?}",
        r.trace
    );
}

/// Arch of Orazca's ascend (CR 702.131b, 702.131c): alice gets the city's
/// blessing once she controls ten permanents, and only then may activate
/// its "{5}, {T}: Draw a card. Activate only if you have the city's
/// blessing.", here on the turn she plays her tenth land.
/// Under Blood Moon the Arch is a Mountain with no ascend (CR 305.7), so
/// ten permanents give no blessing.
fn arch_of_orazca(turns: u32) -> Replay {
    arch_with(turns, false)
}

fn arch_with(turns: u32, moon: bool) -> Replay {
    let mut lines = String::from("alice chooses to play first.\n");
    for t in 1..=turns {
        let land = if t == 1 { "Arch of Orazca" } else { "Island" };
        lines += &format!("Turn {t}: alice\nalice plays [{land}].\n");
        if t < turns {
            let bob = if moon { "Mountain" } else { "Island" };
            lines += &format!("Turn {t}: bob\nbob plays [{bob}].\n");
            if moon && t == 3 {
                lines += "bob casts [Blood Moon].\n";
            }
        }
    }
    lines += "
        alice activates an ability of [Arch of Orazca] (Draw a card.)
        alice draws a card with [Arch of Orazca].
        bob has conceded from the game.
    ";
    run(&lines).1
}

#[test]
fn arch_of_orazca_draws_only_with_the_citys_blessing() {
    let r = arch_of_orazca(10);
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(r.game.unwrap().citys_blessing(ALICE));
    let r = arch_of_orazca(9);
    assert!(
        matches!(
            r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { .. }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
    assert!(!r.game.unwrap().citys_blessing(ALICE));
    let r = arch_with(10, true);
    assert!(matches!(r.end, End::Stopped { .. }), "{:#?}", r.trace);
    assert!(!r.game.unwrap().citys_blessing(ALICE));
}

/// Escape to the Wilds (CR 611.2a, 305.2): alice plays a second land the
/// turn she casts it, from exile or from her hand, which the log never
/// says. Bob's Duress then shows her hand: `kept` lands of it.
fn escape_to_the_wilds(kept: usize) -> String {
    let hand = vec!["[Mountain]"; kept].join(", ");
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Forest].
        Turn 4: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 5: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Escape to the Wilds].
        alice plays [Forest].
        Turn 5: bob
        bob draws a card.
        bob casts [Duress] targeting alice.
        alice reveals {kept} cards with [Duress]: {hand}.
        alice has conceded from the game.
    "
    )
}

/// The second land comes from exile first: five cards are left in her
/// hand, as Duress shows.
#[test]
fn escape_to_the_wilds_s_exiled_land_is_played_first() {
    let (_, r) = run(&escape_to_the_wilds(5));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.unwrap().exile().len(), 4);
}

/// Duress shows four cards, one fewer than the exiled land leaves: the
/// replay goes back and takes the land from her hand.
#[test]
fn escape_to_the_wilds_s_land_from_hand_is_the_way_back() {
    let (_, r) = run(&escape_to_the_wilds(4));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "took Forest from their hand"),
        "{:?}",
        r.trace
    );
    assert_eq!(r.game.unwrap().exile().len(), 5);
}

/// Aether Vial's upkeep trigger (CR 503.1a): its "may" followed, the
/// counter line checked against the Vial's counters, then declined by its
/// own line the next upkeep.
#[test]
fn aether_vial_s_upkeep_trigger_counts_up_or_is_declined() {
    let vial = "alice puts triggered ability from [Aether Vial] onto the stack (At the beginning of your upkeep, you may put a charge counter on Aether Vial.).";
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Aether Vial].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        {vial}
        alice puts a charge counter on [Aether Vial].
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        {vial}
        alice chooses not to use [Aether Vial]'s ability.
        alice draws a card.
        bob has conceded from the game.
    "
    );
    let (_, r) = run(&lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let (id, _) = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Aether Vial"))
        .unwrap();
    let charge = chancellor_of_the_spires::model::Counter::Named("charge".into());
    assert_eq!(game.counters_on(*id, &charge), 1);
}

/// Two Aether Vials trigger at alice's upkeep, and the log shows the
/// first go on the stack: bob conceding then leaves the second unshown,
/// put on after it, while a game going on would have shown it: the
/// second is a trigger the log doesn't have, the stop a lone one gets.
fn two_vials(then: &str) -> String {
    let vial = "alice puts triggered ability from [Aether Vial] onto the stack (At the beginning of your upkeep, you may put a charge counter on Aether Vial.).";
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Aether Vial].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        {vial}
        alice chooses not to use [Aether Vial]'s ability.
        alice draws a card.
        alice plays [Mountain].
        alice casts [Aether Vial].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        {vial}
        {then}
    "
    )
}

#[test]
fn triggers_a_concession_leaves_unshown_go_on_the_stack_after_those_shown() {
    let (_, r) = run(&two_vials("bob has conceded from the game."));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let (_, r) = run(&two_vials(
        "alice draws a card.\n        bob has conceded from the game.",
    ));
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Diverged(Divergence::UnloggedTrigger { card }) if card == "Aether Vial"),
        "{stop:?}"
    );
}

/// CR 103.6a: the Leyline the log puts onto the battlefield before the
/// first turn is named in the opening hand as it is kept, and begins the
/// game there.
#[test]
fn a_leyline_begins_the_game_on_the_battlefield() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        bob puts [Leyline of Sanctity] onto the battlefield.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert!(game.permanents().values().any(|p| game
        .card(p.card)
        .is_some_and(|t| t.name == "Leyline of Sanctity")));
    assert_eq!(game.player(BOB).hand().len(), 6);
}

/// A spell that targets what a spell on the stack targets is cast in
/// response to it, before it resolves: Swords to Plowshares saves its
/// target from Lightning Bolt, which then leaves the stack with its only
/// target illegal (CR 608.2b), as the log's line says.
#[test]
fn a_response_to_a_spell_targets_the_same_permanent() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Elite Vanguard].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        Turn 3: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting [Elite Vanguard].
        bob casts [Swords to Plowshares] targeting [Elite Vanguard].
        alice's [Lightning Bolt] is removed from the stack because it has no legal targets.
        bob has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 22);
    assert_eq!(game.exile().len(), 1);
}

/// CR 602.2: of Mishra's Factory's abilities, the one the log's line
/// prints the text of, though the parser reads that text as its target's
/// note; and its "{1}: becomes a 2/2" paid from another land, so the
/// Factory is untapped to block.
#[test]
fn an_activation_line_names_which_of_a_cards_abilities_by_its_text() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Raging Goblin].
        Turn 1: bob
        bob plays [Mishra's Factory].
        Turn 2: alice
        alice plays [Mountain].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        bob activates an ability of [Mishra's Factory] ( Mishra's Factory becomes a 2/2 Assembly-Worker artifact creature until end of turn. It's still a ...).
        bob is being attacked by [Raging Goblin]
        [Mishra's Factory] blocks [Raging Goblin].
        bob activates an ability of [Mishra's Factory] targeting [Mishra's Factory] ( Target Assembly-Worker creature gets +1/+1 until end of turn.).
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// CR 605.3a: the payment solver plans a filter land's "{U/R}, {T}: Add
/// {U}{U}" after the Mountain whose {R} it spends, so two Mountains and
/// Cascade Bluffs cast a {1}{U}{U} spell.
#[test]
fn a_payment_filters_mana_through_a_filter_land() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Cascade Bluffs].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Mountain].
        alice casts [Daring Apprentice].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// CR 601.2i, 603.2: a spell cast while another is on the stack may have
/// been cast in response, and the log never says: Warmth's "Whenever an
/// opponent casts a red spell" would have triggered on the Bolt had Warmth
/// resolved first, and no line shows it did, so the Bolt answered Warmth.
/// Eidolon's trigger, which a line does show, is followed as cast after.
#[test]
fn a_spell_is_cast_in_response_when_the_triggers_after_say_so() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob plays [Mountain].
        Turn 2: alice
        alice plays [Plains].
        alice casts [Warmth].
        bob casts [Lightning Bolt] targeting alice.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.stack().len(), 2, "the Bolt above Warmth");
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Mountain].
        Turn 2: alice
        alice plays [Mountain].
        alice casts [Eidolon of the Great Revel].
        bob casts [Lightning Bolt] targeting alice.
        bob puts triggered ability from [Eidolon of the Great Revel] onto the stack (Whenever a player casts a spell with mana value 3 or less, Eidolon of the Great Revel deals 2 damage to that player.).
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// CR 701.23a: Enlightened Tutor's "Search your library for an artifact
/// or enchantment card, reveal it": the line that reveals it names what
/// the search found, put on top.
#[test]
fn a_search_that_reveals_finds_the_card_the_line_names() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Enlightened Tutor].
        alice reveals [Aura of Silence].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let top = game.player(ALICE).library()[0];
    assert_eq!(
        game.card(top).map(|t| t.name.as_str()),
        Some("Aura of Silence")
    );
}

/// CR 608.2d, 701.23a: Goblin Matron's "you may search your library for
/// a Goblin card, reveal that card": the line revealing it shows the
/// "may" taken and names the card found, put into the hand.
#[test]
fn a_reveal_line_takes_the_may_of_a_search_that_reveals() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Mountain].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Mountain].
        alice casts [Goblin Matron].
        alice puts triggered ability from [Goblin Matron] onto the stack (When Goblin Matron enters, you may search your library for a Goblin card, reveal that card, put it...).
        alice reveals [Goblin Piledriver].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game
        .player(ALICE)
        .hand()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Goblin Piledriver")));
}

/// CR 405.5, 608.2: a "draws a card with [X]'s ability" line is the
/// topmost of X's triggers resolving, and only it: of two Argothian
/// Enchantress triggers with Enchantress's Presence's between them, the
/// first line draws one card, not all three.
#[test]
fn a_draw_line_resolves_one_trigger_of_its_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Argothian Enchantress].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Enchantress's Presence].
        alice puts triggered ability from [Argothian Enchantress] onto the stack (Whenever you cast an enchantment spell, draw a card.).
        alice draws a card with [Argothian Enchantress]'s ability.
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        alice casts [Argothian Enchantress].
        Turn 4: bob
        bob plays [Island].
        Turn 5: alice
        alice plays [Forest].
        alice casts [Wild Growth] targeting [Forest].
        alice puts triggered ability from [Argothian Enchantress] onto the stack (Whenever you cast an enchantment spell, draw a card.).
        alice puts triggered ability from [Enchantress's Presence] onto the stack (Whenever you cast an enchantment spell, draw a card.).
        alice puts triggered ability from [Argothian Enchantress] onto the stack (Whenever you cast an enchantment spell, draw a card.).
        alice draws a card with [Argothian Enchantress]'s ability.
        alice draws a card with [Enchantress's Presence]'s ability.
        alice draws a card with [Argothian Enchantress]'s ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// CR 102.1, 603.2b, 603.3b: a draw line resolves one of the objects of its
/// name that were on the stack, even when that draw puts another of its
/// name there: Spiteful Visions's "that player draws an additional card"
/// above its own damage trigger draws, and the damage trigger the draw
/// adds waits for its own line.
#[test]
fn a_draw_line_resolves_one_of_its_name_that_was_waiting() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Swamp].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Swamp].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Swamp].
        alice casts [Spiteful Visions].
        Turn 4: bob
        alice puts triggered ability from [Spiteful Visions] onto the stack (Whenever a player draws a card, this enchantment deals 1 damage to that player.).
        alice puts triggered ability from [Spiteful Visions] onto the stack (At the beginning of each player's draw step, that player draws an additional card.).
        bob draws a card with [Spiteful Visions]'s ability.
        alice puts triggered ability from [Spiteful Visions] onto the stack (Whenever a player draws a card, this enchantment deals 1 damage to that player.).
        bob plays [Island].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.unwrap().player(BOB).life(), 18);
}

/// CR 701.23a, 608.2: a draw line under a spell that searches resolves
/// the spell first, its search a choice no line shows: Vampiric Tutor
/// cast above Argothian Enchantress's trigger finds a hidden card before
/// the trigger draws.
#[test]
fn a_draw_line_resolves_a_search_above_it() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Swamp].
        alice casts [Argothian Enchantress].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Wild Growth] targeting [Forest].
        alice puts triggered ability from [Argothian Enchantress] onto the stack (Whenever you cast an enchantment spell, draw a card.).
        alice casts [Vampiric Tutor].
        alice draws a card with [Argothian Enchantress]'s ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// CR 115.6, 603.2: "returns no cards to their owner's hand with [Sword
/// of Light and Shadow]'s ability" is its trigger resolving with its "up
/// to one target" empty: the life gained, nothing returned.
#[test]
fn a_return_of_no_cards_resolves_the_trigger_returning_nothing() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Sword of Light and Shadow].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        alice activates an ability of [Sword of Light and Shadow] (Equip {2}) targeting [Grizzly Bears].
        bob is being attacked by [Grizzly Bears]
        alice puts a triggered ability from [Sword of Light and Shadow] onto the stack (Whenever equipped creature deals combat damage to a player, you gain 3 life and you may return up to...).
        alice chooses to use [Sword of Light and Shadow]'s ability.
        alice returns no cards to their owner's hand with [Sword of Light and Shadow]'s ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.as_ref().expect("replayed");
    assert_eq!(game.player(ALICE).life(), 23);
}

/// A "returns no cards ... with [Sword of Light and Shadow]'s ability"
/// line with nothing of the Sword's on the stack and no "chooses to use"
/// line just before it is no return the engine made, though the Sword
/// itself was the last to resolve, as a spell: the replay stops on it by
/// name.
#[test]
fn a_return_of_no_cards_with_nothing_resolved_stops() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice casts [Sword of Light and Shadow].
        alice plays [Forest].
        alice returns no cards to their owner's hand with [Sword of Light and Shadow]'s ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { card: Some(card), .. }, .. }
                if card == "Sword of Light and Shadow"
        ),
        "{:?}",
        r.end
    );
}

/// Nor is one right after a spell of that name resolved with no "chooses
/// to use" line between: Lightning Bolt's resolving returns nothing, and
/// no line says it does.
#[test]
fn a_return_of_no_cards_after_a_spell_resolved_stops() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice casts [Lightning Bolt] targeting bob.
        alice plays [Mountain].
        alice returns no cards to their owner's hand with [Lightning Bolt].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { entry: 11, stop: Stop::Unfollowed { card: Some(card), .. } }
                if card == "Lightning Bolt"
        ),
        "{:?}",
        r.end
    );
}

/// CR 701.23a, 701.20a: a search that reveals what it finds prints the
/// reveal before the draw under it, so Worldly Tutor above Argothian
/// Enchantress's trigger with no reveal line is no game the engine plays:
/// the draw line stops, not answered by a card guessed for the search.
#[test]
fn a_draw_line_doesnt_answer_a_revealing_search_above_it() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Argothian Enchantress].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Wild Growth] targeting [Forest].
        alice puts triggered ability from [Argothian Enchantress] onto the stack (Whenever you cast an enchantment spell, draw a card.).
        alice casts [Worldly Tutor].
        alice draws a card with [Argothian Enchantress]'s ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                entry: 18,
                stop: Stop::Diverged(Divergence::Draw)
            }
        ),
        "{:?} {:?}",
        r.end,
        r.trace.last()
    );
}

/// CR 702.29a: "discards [Lonely Sandbar]" then "cycles [Lonely Sandbar]"
/// is its cycling: the discard its cost with {U}, and a card drawn as it
/// resolves.
#[test]
fn a_discard_then_a_cycle_line_cycles_the_card() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice discards [Lonely Sandbar].
        alice cycles [Lonely Sandbar].
        Turn 1: bob
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        game.player(ALICE).hand().len(),
        6,
        "seven, less the Island, less the Sandbar, and a draw"
    );
    assert_eq!(game.player(ALICE).graveyard().len(), 1);
}

/// CR 614.1a: Mox Diamond enters only if a land card is discarded
/// instead, which the log's next discard line says; with none, it goes
/// to its owner's graveyard.
#[test]
fn mox_diamond_enters_for_the_land_the_next_line_discards() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice casts [Mox Diamond].
        alice discards [Forest].
        alice casts [Mox Diamond].
        Turn 1: bob
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let moxen = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Mox Diamond"))
        .count();
    assert_eq!(moxen, 1, "the second has no land to discard");
    assert_eq!(
        game.player(ALICE).graveyard().len(),
        2,
        "the Forest and a Mox"
    );
}

/// CR 701.24a, 603.7a: "shuffles their library" after Portent is its "You
/// may have that player shuffle" taken, matched to the engine's shuffle;
/// its delayed draw goes on the stack at the next turn's upkeep.
#[test]
fn a_shuffle_line_is_an_instructions_shuffle() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Portent] targeting alice.
        alice shuffles their library.
        Turn 1: bob
        alice puts triggered ability from [Portent] onto the stack (Draw a card at the beginning of the next turn's upkeep.).
        alice draws a card with [Portent]'s ability.
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice shuffles their library.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(r.end, End::Stopped { entry: 6, .. }),
        "no instruction shuffled: {:?}",
        r.end
    );
}

/// A fetchland's find the log never names, where no basic or land the
/// match shows will do (here, no basic is in the card data): a real land
/// of those the game's format allows, as a hypothesis, the one making the
/// colours alice's spells need first, and only one the search's filter
/// matches. The replay says it relied on it.
#[test]
fn a_fetchland_may_find_a_land_the_log_never_names() {
    let land = |name: &str, makes: [bool; 5]| UnseenLand {
        name: name.into(),
        makes,
    };
    let unseen = [
        // Plains Island: not a Mountain or Forest card, though it makes
        // nothing alice needs either.
        land("Tundra", [true, true, false, false, false]),
        land("Volcanic Island", [false, true, false, true, false]),
        land("Taiga", [false, false, false, true, true]),
    ];
    let mut no_basics = |name: &str| match name {
        "Forest" | "Mountain" => None,
        "Tundra" | "Volcanic Island" | "Taiga" => Some(deck::card(name, index()).unwrap()),
        n => cards(n),
    };
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Wooded Foothills].
        alice activates an ability of [Wooded Foothills] ( Search your library for a Mountain or Forest card, put it onto the battlefield, then shuffle.).
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Island].
        alice casts [Grizzly Bears].
        bob has conceded from the game.
    ",
        &mut no_basics,
        &unseen,
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert_eq!(r.unseen, ["Taiga"]);
    let game = r.game.unwrap();
    assert_eq!(on_battlefield(&game, "Taiga"), 1);
    assert_eq!(on_battlefield(&game, "Tundra"), 0);
}

/// Cabal Therapy names the card the log's "names" line does (CR 201.4),
/// the hand revealed names bob's hidden cards (CR 701.20a), and each card
/// of that name is discarded, a line apiece. Cast again from the graveyard
/// for its flashback cost, the creature sacrificed is one the log never
/// names, and the spell is exiled (CR 702.34a).
#[test]
fn cabal_therapy_names_and_flashes_back() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        alice casts [Cabal Therapy] targeting bob.
        alice names Grizzly Bears for [Cabal Therapy].
        bob reveals their hand to [Cabal Therapy], containing [Grizzly Bears], [Island], [Island], [Island], [Island], [Island], and [Grizzly Bears].
        bob discards [Grizzly Bears].
        bob discards [Grizzly Bears].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Swamp].
        alice casts [Typhoid Rats].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice casts [Cabal Therapy] with FlashbackSacrifice a creature from the graveyard targeting bob.
        alice names Grizzly Bears for [Cabal Therapy].
        bob reveals their hand to [Cabal Therapy], containing [Island], [Island], [Grizzly Bears], [Island], and [Island].
        bob discards [Grizzly Bears].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(on_battlefield(&game, "Typhoid Rats"), 0);
    assert_eq!(game.exile().len(), 1);
    assert_eq!(game.player(BOB).graveyard().len(), 3);
    assert_eq!(game.player(BOB).hand().len(), 4);
}

/// CR 201.4b, 709.4a: Cabal Therapy names one half of a split card, as
/// the log prints it, and each Fire // Ice, called by either name, is
/// discarded.
#[test]
fn cabal_therapy_names_a_half_of_a_split_card() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        alice casts [Cabal Therapy] targeting bob.
        alice names Ice for [Cabal Therapy].
        bob reveals their hand to [Cabal Therapy], containing [Fire // Ice], [Island], [Island], [Island], [Island], [Island], and [Fire // Ice].
        bob discards [Fire // Ice].
        bob discards [Fire // Ice].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    let discarded: Vec<_> = game
        .player(BOB)
        .graveyard()
        .iter()
        .map(|c| game.card(*c).unwrap().name.clone())
        .collect();
    assert_eq!(discarded, ["Fire // Ice", "Fire // Ice"]);
}

/// CR 201.4b: a name chosen is one half's; a split card's two names
/// together are none, and the game stops by name there.
#[test]
fn naming_both_halves_of_a_split_card_is_refused() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        alice casts [Cabal Therapy] targeting bob.
        alice names Fire // Ice for [Cabal Therapy].
        bob has conceded from the game.
    ");
    let End::Stopped {
        stop: Stop::Refused { node, .. },
        ..
    } = &r.end
    else {
        panic!("{:?}", r.end)
    };
    assert_eq!(node, "a card name of a split card's halves together");
}

/// Unmoored Ego's search prints no line but the draws for the cards found
/// in the hand (CR 701.23b): so many of bob's hidden cards are named and
/// exiled, and drawn for; with no draw line, none of the hand is.
fn unmoored_ego(after: &str) -> Replay {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Island].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Swamp].
        alice casts [Unmoored Ego] targeting bob.
        alice names Grizzly Bears for [Unmoored Ego].
        {after}
        bob has conceded from the game.
    "
    ))
    .1
}

#[test]
fn unmoored_ego_exiles_as_many_of_the_hand_as_the_log_draws_for() {
    for (after, exiled) in [("bob draws two cards with [Unmoored Ego].", 2), ("", 0)] {
        let r = unmoored_ego(after);
        assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
        let game = r.game.unwrap();
        let bears = game
            .exile()
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Grizzly Bears"))
            .count();
        assert_eq!(bears, exiled, "{after}");
        // Seven, less two lands played, plus two draws.
        assert_eq!(game.player(BOB).hand().len(), 7, "{after}");
    }
}

/// Pithing Needle's name is the log's "names … for" line (CR 614.12a,
/// 201.4): Mishra's Factory named, bob's activation of it is one the game
/// never offers, so the replay stops there; Island named, it follows.
fn needled(name: &str) -> Replay {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Pithing Needle].
        alice names {name} for [Pithing Needle].
        Turn 1: bob
        bob plays [Mishra's Factory].
        Turn 2: alice
        alice plays [Mountain].
        Turn 2: bob
        bob plays [Island].
        bob activates an ability of [Mishra's Factory] ( Mishra's Factory becomes a 2/2 Assembly-Worker artifact creature until end of turn. It's still a ...).
        alice has conceded from the game.
    "
    ))
    .1
}

#[test]
fn pithing_needle_takes_the_logs_name_and_bans_its_activations() {
    let activated = |r: &Replay| {
        r.trace
            .iter()
            .any(|t| t.did.starts_with("activated Mishra's Factory"))
    };
    let r = needled("Island");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(activated(&r), "{:#?}", r.trace);
    let r = needled("Mishra's Factory");
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Diverged(Divergence::NeverOffered { what }), .. }
            if what == "activate Mishra's Factory"),
        "{:?}",
        r.end
    );
    assert!(!activated(&r), "{:#?}", r.trace);
    let game = r.game.unwrap();
    let needle = game
        .permanents()
        .values()
        .find(|p| {
            game.card(p.card)
                .is_some_and(|c| c.name == "Pithing Needle")
        })
        .expect("entered");
    assert_eq!(needle.named.as_deref(), Some("Mishra's Factory"));
}

/// Of two Unmoored Egos one turn, the first's search doesn't read the
/// second's draw line: it found none of the hand, the second two.
#[test]
fn unmoored_ego_doesnt_read_the_next_ones_draws() {
    let mut lines = String::from("alice chooses to play first.\n");
    for t in 1..=6 {
        let land = if t % 2 == 1 { "Swamp" } else { "Island" };
        lines += &format!("Turn {t}: alice\nalice plays [{land}].\n");
        if t < 6 {
            lines += &format!("Turn {t}: bob\nbob plays [Island].\n");
        }
    }
    lines += "
        alice casts [Unmoored Ego] targeting bob.
        alice names Grizzly Bears for [Unmoored Ego].
        alice casts [Unmoored Ego] targeting bob.
        alice names Grizzly Bears for [Unmoored Ego].
        bob draws two cards with [Unmoored Ego].
        bob has conceded from the game.
    ";
    let r = run(&lines).1;
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let said: Vec<&str> = r
        .trace
        .iter()
        .map(|t| t.did.as_str())
        .filter(|d| d.starts_with("found "))
        .collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("found 0 "), "{said:?}");
    assert!(said[1].starts_with("found 2 "), "{said:?}");
}

/// The log's "from the graveyard" is flashback's or, for Gravecrawler, its
/// own "You may cast this card from your graveyard as long as you control
/// a Zombie" (CR 601.3, 113.6f): Bolted there, it is cast from there for
/// {B} once another Gravecrawler is on the battlefield, and not before.
fn gravecrawler_bolted(then: &str) -> (log::Game, Replay) {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        alice casts [Gravecrawler].
        Turn 1: bob
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting [Gravecrawler].
        Turn 2: alice
        alice plays [Swamp].
        {then}
        bob has conceded from the game.
    "
    ))
}

#[test]
fn gravecrawler_is_cast_from_the_graveyard_beside_a_zombie() {
    let (_, r) = gravecrawler_bolted(
        "alice casts [Gravecrawler].
        alice casts [Gravecrawler] from the graveyard.",
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    // The one from the graveyard is on the stack as bob concedes.
    assert_eq!(on_battlefield(&game, "Gravecrawler"), 1);
    assert_eq!(game.stack().len(), 1);
    assert!(game.player(ALICE).graveyard().is_empty());
}

#[test]
fn gravecrawler_isnt_cast_from_the_graveyard_with_no_zombie() {
    let (_, r) = gravecrawler_bolted("alice casts [Gravecrawler] from the graveyard.");
    // The engine never offers it: the log disagrees with the rules.
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { what }),
                ..
            } if what.contains("Gravecrawler")
        ),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
}

/// A graveyard permission the engine can't run is refused by its own
/// node, not filed as a cast by some cost it lacks: Marang River
/// Prowler's "a black or green permanent".
#[test]
fn a_graveyard_permission_the_engine_cant_run_is_refused() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        alice casts [Marang River Prowler] from the graveyard.
        bob has conceded from the game.
    ");
    let End::Stopped {
        stop: Stop::Refused { card, .. },
        ..
    } = &r.end
    else {
        panic!("{:?}", r.end)
    };
    assert_eq!(card, "Marang River Prowler");
}

/// A card with flashback and its own permission to be cast from its
/// graveyard: "from the graveyard" doesn't say which, and flashback exiles
/// it (CR 702.34a), so the replay stops by name rather than pick one.
#[test]
fn flashback_or_a_permission_is_a_choice_the_log_doesnt_show() {
    let crawler = || {
        let mut c = face(
            "Test Crawler",
            "Creature — Zombie",
            "{B}",
            "Flashback {B}\nYou may cast this card from your graveyard as long as you control a Zombie.",
            &[Color::Black],
        );
        c.pt = Some(pt(1, 1));
        c
    };
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        alice casts [Test Crawler] from the graveyard.
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Test Crawler" => Some(crawler()),
            n => cards(n),
        },
        &[],
    );
    let End::Stopped {
        stop: Stop::Unfollowed { event, card },
        ..
    } = &r.end
    else {
        panic!("{:?}", r.end)
    };
    assert_eq!(card.as_deref(), Some("Test Crawler"));
    assert!(event.contains("flashback or its own permission"), "{event}");
}

/// CR 106.3, 500.5: Dark Ritual's mana stays in the pool through the main
/// phase, so Duress cast after it resolves is paid from it.
#[test]
fn dark_ritual_s_mana_pays_for_the_next_spell() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        alice casts [Dark Ritual].
        alice casts [Duress] targeting bob.
        bob reveals their hand to [Duress], containing [Island], [Island], [Island], [Island], [Island], [Island], and [Island].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
}

/// Mana of the wrong kind in the pool is no reason to stop looking: Dark
/// Ritual's {B}{B}{B} doesn't pay Raging Goblin's {R}, a Mountain does.
#[test]
fn a_pool_of_the_wrong_colour_still_taps_a_land() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Swamp].
        alice casts [Dark Ritual].
        alice casts [Raging Goblin].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
}

/// A "puts a -0/-1 counter on [Wall of Roots]" line is its mana ability's
/// cost, printed as it is activated (CR 602.2b): the replay activates it
/// then, and the mana floats until Llanowar Elves is cast with it.
#[test]
fn wall_of_roots_counter_line_is_its_mana_ability() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Wall of Roots].
        alice puts a -0/-1 counter on [Wall of Roots].
        alice casts [Llanowar Elves].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    // Cast off the Wall's {G}, and on the stack when bob concedes.
    assert_eq!(game.stack().len(), 1);
    assert_eq!(on_battlefield(&game, "Wall of Roots"), 1);
}

/// The two Walls of Roots alice controls each activate once a turn, and
/// the log prints three counter lines in a row before the spell they pay
/// for, as real logs do. Why, the replay can't tell, so it stops at the
/// third by name rather than calling it a divergence or following it.
fn three_wall_lines(between: &str) -> (log::Game, Replay) {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Wall of Roots].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Wall of Roots].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice puts a -0/-1 counter on [Wall of Roots].
        alice puts a -0/-1 counter on [Wall of Roots].
        {between}
        alice puts a -0/-1 counter on [Wall of Roots].
        alice casts [Grizzly Bears].
        bob has conceded from the game.
    "
    ))
}

/// The stop `three_wall_lines` makes, at its third counter line.
fn stops_at_the_third_wall_line(g: &log::Game, r: &Replay) {
    let third = g
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e.event, log::Event::PutsCounters { .. }))
        .nth(2)
        .map(|(k, _)| k)
        .unwrap();
    assert_eq!(
        r.end,
        End::Stopped {
            entry: third,
            stop: Stop::Unfollowed {
                event: "a mana ability's counter line once more than its permanents activate"
                    .into(),
                card: Some("Wall of Roots".into()),
            },
        },
        "{:#?}",
        r.trace
    );
}

#[test]
fn a_third_wall_of_roots_line_for_two_walls_stops_by_name() {
    let (g, r) = three_wall_lines("");
    stops_at_the_third_wall_line(&g, &r);
}

#[test]
fn chat_between_wall_of_roots_lines_still_stops_by_name() {
    let (g, r) = three_wall_lines("[CHAT] bob: gl");
    stops_at_the_third_wall_line(&g, &r);
}

/// With a spell cast between, the third line is no repeat of the two
/// before it: one more activation than the Walls have is a divergence.
#[test]
fn a_third_wall_of_roots_line_after_its_mana_is_spent_diverges() {
    let (_, r) = three_wall_lines("alice casts [Llanowar Elves].");
    assert!(
        matches!(
            r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { .. }),
                ..
            }
        ),
        "{:#?}",
        r.end
    );
}

/// A counter line repeated after a trigger's resolves is no repeated
/// mana ability line: only lines the replay followed as a mana
/// ability's cost are, and Quirion Dryad's one counter can't be two.
#[test]
fn a_repeated_trigger_counter_line_is_not_a_repeated_mana_line() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Quirion Dryad].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Swamp].
        alice casts [Dark Ritual].
        alice puts triggered ability from [Quirion Dryad] onto the stack (Whenever you cast a spell that's white, blue, black, or red, put a +1/+1 counter on Quirion Dryad.).
        alice puts a +1/+1 counter on [Quirion Dryad].
        alice puts a +1/+1 counter on [Quirion Dryad].
        bob has conceded from the game.
    ");
    assert!(
        matches!(
            r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { .. }),
                ..
            }
        ),
        "{:#?}",
        r.end
    );
}

/// City of Brass's "Whenever this land becomes tapped" line with nothing
/// on the stack: it was tapped for mana, which the log never shows, and
/// the {R} it made floats until Raging Goblin is cast (CR 701.26a, 106.4).
#[test]
fn a_city_of_brass_trigger_line_is_it_tapped_for_mana() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [City of Brass].
        alice puts triggered ability from [City of Brass] onto the stack (Whenever City of Brass becomes tapped, it deals 1 damage to you.).
        alice casts [Raging Goblin].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(ALICE).life(), 19);
}

/// Forbidden Orchard's "Whenever you tap this land for mana" line with
/// nothing on the stack: it was tapped for mana, which the log never
/// shows, and the opponent it targets creates the Spirit (CR 106.12a,
/// 111.2).
#[test]
fn a_forbidden_orchard_trigger_line_is_it_tapped_for_mana() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forbidden Orchard].
        alice puts a triggered ability from [Forbidden Orchard] onto the stack (Whenever you tap this land for mana, target opponent creates a 1/1 colorless Spirit creature token.) targeting bob.
        bob's [Forbidden Orchard] creates a Spirit Token under bob's control.
        alice casts [Raging Goblin].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    let chars = game.characteristics();
    let spirit = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Spirit Token"))
        .map(|(id, _)| *id)
        .expect("a Spirit token");
    assert_eq!(chars[&spirit].controller, BOB);
}

/// Accumulated Knowledge's {1} paid by City of Brass would trigger it
/// beside Quirion Dryad, and the log shows Dryad's trigger alone: City's
/// is one it never shows, so the replay goes back and pays with Mox
/// Diamond, as it does for a lone City of Brass trigger the log doesn't
/// show.
#[test]
fn a_trigger_ordered_beside_one_the_log_shows_but_never_shown_is_paid_otherwise() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [City of Brass].
        alice casts [Quirion Dryad].
        alice casts [Mox Diamond].
        alice discards [Forest].
        alice casts [Accumulated Knowledge].
        alice puts triggered ability from [Quirion Dryad] onto the stack (Whenever you cast a spell that's white, blue, black, or red, put a +1/+1 counter on Quirion Dryad.).
        alice puts a +1/+1 counter on [Quirion Dryad].
        alice draws a card with [Accumulated Knowledge].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(ALICE).life(), 20, "City of Brass never tapped");
}

/// CR 704.5f, 608.2h: Plague Belcher's two -1/-1 counters leave Dread
/// Wanderer dead before anyone has priority; it had them as it last
/// existed, so the counters line is followed there, and Belcher's trigger
/// on its dying is the next line's.
#[test]
fn counters_that_kill_the_creature_are_on_it_as_it_last_existed() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Dread Wanderer].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Plague Belcher].
        alice puts a triggered ability from [Plague Belcher] onto the stack (When this creature enters, put two -1/-1 counters on target creature you control.) targeting [Dread Wanderer].
        alice puts two -1/-1 counters on [Dread Wanderer].
        alice puts a triggered ability from [Plague Belcher] onto the stack (Whenever another Zombie you control dies, each opponent loses 1 life.).
        Turn 3: bob
        bob draws a card.
        alice has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 19);
}

/// CR 601.2b, 702.33d: "casts [Burst Lightning] with kicker" pays its
/// kicker, all five Mountains, and the plain line after doesn't: 4
/// damage, then 2.
#[test]
fn a_cast_with_kicker_pays_it_and_one_without_does_not() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        Turn 5: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Burst Lightning] with kicker targeting bob.
        Turn 5: bob
        bob draws a card.
        bob plays [Forest].
        Turn 6: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Burst Lightning] targeting bob.
        Turn 6: bob
        bob draws a card.
        bob plays [Forest].
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 20 - 4 - 2);
}

/// CR 104.2a, 704.5a: the log stops printing as the game ends, so the
/// seventh Lightning Bolt is never shown resolving; the winner line
/// resolves it, and bob at 0 life loses.
#[test]
fn a_winner_line_resolves_what_ended_the_game() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Lightning Bolt] targeting bob.
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Lightning Bolt] targeting bob.
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Lightning Bolt] targeting bob.
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting bob.
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        Turn 5: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting bob.
        Turn 5: bob
        bob draws a card.
        bob plays [Forest].
        Turn 6: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting bob.
        Turn 6: bob
        bob draws a card.
        bob plays [Forest].
        Turn 7: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting bob.
        alice wins the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.expect("set up").player(BOB).life(), 20 - 7 * 3);
}

/// CR 118.9, 601.2g–h: a Gush whose return line comes before its cast
/// line, which says nothing of the cost: cast for the alternative cost,
/// the two Islands tapped for mana first, which pays for the Coral Eel
/// cast after it.
#[test]
fn gush_returns_the_islands_its_line_names_after_tapping_them_for_mana() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice returns [Island] and [Island] to its owner's hand with with [Gush]'s ability.
        alice casts [Gush].
        alice draws two cards with [Gush].
        alice casts [Coral Eel].
        alice discards [Island].
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Island"), 0);
    assert_eq!(on_battlefield(&game, "Coral Eel"), 1);
    // Both back in hand, one discarded to hand size.
    let islands = |cards: &imbl::Vector<chancellor_of_the_spires::game::CardId>| {
        cards
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Island"))
            .count()
    };
    assert_eq!(islands(game.player(ALICE).hand()), 1);
    assert_eq!(islands(game.player(ALICE).graveyard()), 1);
}

/// CR 702.37c, 708.9, 702.37e: the log hides the card cast face down and
/// names it later. The first is named by the line revealing it as Lightning
/// Bolt kills it; the second, never revealed, by the Exalted Angel that
/// attacks once a line has turned it face up, whose damage trigger the log
/// shows.
#[test]
fn a_card_cast_face_down_is_the_one_a_later_line_names() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts a card face down.
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting face-down creature #1.
        alice reveals face-down creature #1 as Exalted Angel.
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        alice casts a card face down.
        Turn 4: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 5: alice
        alice draws a card.
        alice plays [Plains].
        alice turns face-down creature #2 face up.
        bob is being attacked by [Exalted Angel]
        alice puts triggered ability from [Exalted Angel] onto the stack (Whenever Exalted Angel deals damage, you gain that much life.).
        Turn 5: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Exalted Angel"), 1);
    let angels = game
        .player(ALICE)
        .graveyard()
        .iter()
        .filter(|c| game.card(**c).is_some_and(|t| t.name == "Exalted Angel"))
        .count();
    assert_eq!(angels, 1);
    assert_eq!(game.player(BOB).life(), 16);
    assert_eq!(game.player(ALICE).life(), 24);
}

/// CR 708.2a, 603.10a: a creature cast face down dies to Lightning Bolt
/// and no line ever names its card. As it last existed it had no text, so
/// no ability of it triggers, and the card the engine never saw goes to
/// the graveyard hidden.
#[test]
fn a_face_down_creature_whose_card_no_line_names_dies() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts a card face down.
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting face-down creature #1.
        Turn 4: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        game.player(ALICE)
            .graveyard()
            .iter()
            .filter(|c| game.card(**c).is_none())
            .count(),
        1
    );
}

/// CR 118.12a, 614.10: Solitary Confinement's upkeep trigger is paid with
/// the card the next line discards, and its controller's draw step is
/// skipped as the log says; with no discard line it is sacrificed, and
/// the draw step that follows draws.
#[test]
fn solitary_confinement_is_kept_by_the_discard_line_and_skips_the_draw() {
    let trigger = "puts triggered ability from [Solitary Confinement] onto the stack \
        (At the beginning of your upkeep, sacrifice Solitary Confinement unless you discard a card.).";
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Plains].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Plains].
        alice casts [Solitary Confinement].
        Turn 3: bob
        bob plays [Forest].
        Turn 4: alice
        alice {trigger}
        alice discards [Forest].
        alice skips their draw step.
        Turn 4: bob
        bob plays [Forest].
        Turn 5: alice
        alice {trigger}
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did.contains("as a permanent says (CR 614.10)")));
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Solitary Confinement"), 0);
    let graveyard: Vec<String> = game
        .player(ALICE)
        .graveyard()
        .iter()
        .map(|c| game.card(*c).unwrap().name.clone())
        .collect();
    assert_eq!(graveyard, ["Forest", "Solitary Confinement"]);
}

/// CR 712.9, 716.3, 716.3d: a log names the face of a two-faced card it
/// shows. Pelakka Caverns is played by its land face; Steam Clean is cast
/// as an Adventure, bounces the Bears and goes to exile, and the Scalding
/// Viper a later line casts is that card, cast from exile.
#[test]
fn a_log_names_the_face_played_or_cast_and_an_adventure_is_cast_from_exile() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Pelakka Caverns].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Steam Clean] targeting [Grizzly Bears].
        alice returns [Grizzly Bears] to its owner's hand with [Steam Clean].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Scalding Viper].
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        on_battlefield(&game, "Pelakka Predation // Pelakka Caverns"),
        1
    );
    assert_eq!(on_battlefield(&game, "Scalding Viper // Steam Clean"), 1);
    assert!(game.exile().is_empty());
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 1);
}

/// CR 709.3, 709.3b, 709.4: a log names the half of a split card cast.
/// Fire is cast with its damage divided between the Bears and bob, and
/// Ice, a second copy, taps the Bears and draws; each goes to the
/// graveyard as Fire // Ice.
#[test]
fn a_log_names_the_half_of_a_split_card_cast() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice casts [Fire] targeting [Grizzly Bears] for 1, and bob for 1.
        Turn 3: bob
        bob draws a card.
        Turn 4: alice
        alice draws a card.
        alice casts [Ice] targeting [Grizzly Bears].
        alice draws a card with [Ice].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 19);
    let bears = game
        .permanents()
        .values()
        .find(|p| game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears"))
        .expect("the Bears survive 1 damage");
    assert!(bears.tapped);
    let graveyard: Vec<_> = game
        .player(ALICE)
        .graveyard()
        .iter()
        .map(|c| game.card(*c).unwrap().name.clone())
        .collect();
    assert_eq!(graveyard, ["Fire // Ice", "Fire // Ice"]);
}

/// CR 723.3a, 723.3c: "[Goblin Glasswright] prepares Craft with Pride"
/// is the engine's copy made in exile as Glasswright enters, and the
/// Craft with Pride a later line casts is that copy.
#[test]
fn a_prepared_creature_s_spell_is_cast_from_its_copy() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Goblin Glasswright].
        [Goblin Glasswright] prepares Craft with Pride
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Craft with Pride].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did.contains("a copy of Craft with Pride made in exile")));
    let game = r.game.expect("set up");
    assert_eq!(
        on_battlefield(&game, "Goblin Glasswright // Craft with Pride"),
        1
    );
    assert!(game.prepared(ALICE).is_empty());
    assert!(game.exile().is_empty());
}

/// Two prepared Glasswrights: which one a cast of Craft with Pride
/// unprepared is a choice the log never shows, so the line is named, not
/// followed by a guess.
#[test]
fn a_spell_two_permanents_prepared_is_not_cast_by_a_guess() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Goblin Glasswright].
        [Goblin Glasswright] prepares Craft with Pride
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Goblin Glasswright].
        [Goblin Glasswright] prepares Craft with Pride
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Craft with Pride].
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Unfollowed {
            event: "Casts one of several prepared copies of a spell".into(),
            card: Some("Craft with Pride".into()),
        }),
        "{:?}",
        r.trace
    );
}

/// CR 723.3a, 723.2b: a "prepares" line right after Phantasmal Image
/// enters says what it copied, a preparation card, which the engine
/// refuses to copy: the replay stops there by name, not having tried the
/// Bears first.
#[test]
fn a_clone_the_next_line_prepares_copies_the_preparation_card() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Goblin Glasswright].
        [Goblin Glasswright] prepares Craft with Pride
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Phantasmal Image].
        [Goblin Glasswright] prepares Craft with Pride
    ");
    let Some(Stop::Refused { node, .. }) = r.end.stop() else {
        panic!("{:?} {:?}", r.end, r.trace)
    };
    assert_eq!(node, "a copy that may have a prepare spell");
    assert!(
        !r.trace.iter().any(|t| t.did.contains("chose again")),
        "{:?}",
        r.trace
    );
}

/// Copies the engine made that no line shows: both Glasswrights
/// resolved, the one line the log prints finds two copies, a divergence
/// rather than a line met by either.
#[test]
fn a_copy_no_prepare_line_shows_diverges() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Goblin Glasswright].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Goblin Glasswright].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        [Goblin Glasswright] prepares Craft with Pride
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::Unlogged {
            what: "a copy of Craft with Pride".into()
        })),
        "{:?}",
        r.trace
    );
}

/// A permanent with no prepare spell the log says prepared one: the
/// engine made no copy, which is a divergence, not a line passed over.
#[test]
fn a_prepare_line_the_engine_made_no_copy_for_diverges() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        [Grizzly Bears] prepares Craft with Pride
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::NeverOffered {
            what: "prepare Craft with Pride".into()
        })),
        "{:?}",
        r.trace
    );
}

/// CR 701.20a, 701.27a, 701.27g: Delver of Secrets's upkeep trigger,
/// declined where no line reveals the card, and taken where "reveals
/// [Lightning Bolt]." names the top card; the "transforms into" line is
/// the engine's transform, and the attack after it is by Insectile
/// Aberration, the same permanent.
#[test]
fn delver_of_secrets_reveals_the_card_its_line_names_and_transforms() {
    let trigger = "puts triggered ability from [Delver of Secrets] onto the stack \
        (At the beginning of your upkeep, look at the top card of your library. You may reveal that card. I...).";
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Delver of Secrets].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice {trigger}
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice {trigger}
        alice reveals [Lightning Bolt].
        [Delver of Secrets] transforms into [Insectile Aberration].
        alice draws a card.
        bob is being attacked by [Insectile Aberration]
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 17);
    let (_, delver) = game
        .permanents()
        .iter()
        .find(|(_, p)| game.face_name(p.card) == Some("Insectile Aberration"))
        .expect("transformed");
    assert_eq!(
        game.side_up(delver.card),
        chancellor_of_the_spires::deck::Side::Back
    );
}

/// CR 707.5: the log never says what Vesuva copied. A copy of alice's
/// Forest, tried first since no line names either land again, pays for
/// the first Bronze Sable but leaves three mana for the next two; the
/// replay goes back and has it enter as a copy of Cloudpost, each of the
/// two Cloudposts then adding {C}{C}.
#[test]
fn vesuva_copies_what_a_later_spell_needs_it_to_have_copied() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Cloudpost].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Vesuva].
        alice casts [Bronze Sable].
        Turn 3: bob
        bob draws a card.
        bob plays [Island].
        Turn 4: alice
        alice draws a card.
        alice casts [Bronze Sable].
        alice casts [Bronze Sable].
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "chose again: Vesuva entered as a copy of Cloudpost (CR 707.5)"),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Cloudpost"), 2);
    assert_eq!(on_battlefield(&game, "Bronze Sable"), 3);
}

/// CR 118.9, 601.2g–h, 602.2b: Fireblast cast by sacrificing alice's two
/// Mountains, tapped for mana first since the log never shows them
/// tapped, and Grim Lavamancer activated by exiling those Mountains from
/// her graveyard, its {R} that mana. Magic Online names bob as the one
/// exiling; the activation's line says it is alice's.
#[test]
fn grim_lavamancer_exiles_the_cards_its_line_names_and_spends_what_fireblast_floated() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Grim Lavamancer].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Fireblast] targeting bob.
        bob exiles [Mountain] and [Mountain] with with [Grim Lavamancer]'s ability.
        alice activates an ability of [Grim Lavamancer] targeting bob ( Grim Lavamancer deals 2 damage to any target.).
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 20 - 4 - 2);
    assert!(game
        .player(ALICE)
        .graveyard()
        .iter()
        .all(|c| game.card(*c).is_some_and(|t| t.name != "Mountain")));
    assert_eq!(on_battlefield(&game, "Mountain"), 0);
}

/// CR 608.2b: two Mogg Fanatic abilities at alice's Grizzly Bears, then
/// Reverent Mantra, and the log says one ability left the stack for its
/// target. Resolving the first ability first leaves only the second to
/// fizzle, so Mantra was cast in response to the second, not after it
/// resolved, and the Bears live.
#[test]
fn an_ability_removed_for_its_targets_puts_a_spell_cast_before_it_resolved() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Mogg Fanatic].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Mogg Fanatic].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        Turn 4: bob
        bob draws a card.
        bob activates an ability of [Mogg Fanatic] targeting [Grizzly Bears] ( Mogg Fanatic deals 1 damage to any target.).
        bob activates an ability of [Mogg Fanatic] targeting [Grizzly Bears] ( Mogg Fanatic deals 1 damage to any target.).
        alice casts [Reverent Mantra].
        bob's Mogg Fanatic is removed from the stack because it has no legal targets.
        Turn 5: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 1);
    assert_eq!(game.fizzled().len(), 1);
}

/// CR 118.9: "exiles [Force of Virtue] with with [Force of Virtue]'s
/// ability." then a cast line that says nothing of how, in bob's turn: the
/// alternative cost, paid with the card the line before names.
#[test]
fn a_card_exiled_with_a_spell_before_its_bare_cast_pays_its_alternative_cost() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        alice exiles [Force of Virtue] with with [Force of Virtue]'s ability.
        alice casts [Force of Virtue].
        Turn 2: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Force of Virtue"), 1);
    assert_eq!(
        game.exile()
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Force of Virtue"))
            .count(),
        1
    );
}

/// CR 603.4, 508.4: Senu, Keen-Eyed Protector's "When a legendary
/// creature you control attacks and isn't blocked, if this card is exiled,
/// put it onto the battlefield attacking." from exile, where Force of
/// Virtue's cost put it: the trigger line, then "puts [Senu] onto the
/// battlefield attacking", which is that trigger resolving. Senu deals its
/// 3 beside Isamaru's, both 2s under Force of Virtue's "Creatures you
/// control get +1/+1."
#[test]
fn a_card_its_own_trigger_puts_onto_the_battlefield_attacking_enters_as_it_resolves() {
    let (_, r) = run(&senu_attacks_from_exile(
        "alice puts [Senu, Keen-Eyed Protector] onto the battlefield attacking bob",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Senu, Keen-Eyed Protector"), 1);
    assert_eq!(game.player(BOB).life(), 14);
}

/// A card put onto the battlefield attacking that no trigger of its own
/// put there stops by name: Grizzly Bears where Senu's trigger resolved.
#[test]
fn a_card_put_onto_the_battlefield_attacking_by_no_trigger_of_its_is_unfollowed() {
    let (_, r) = run(&senu_attacks_from_exile(
        "alice puts [Grizzly Bears] onto the battlefield attacking bob",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, card: Some(card) },
                ..
            } if event == "PutsOntoBattlefield" && card == "Grizzly Bears"
        ),
        "{:?}",
        r.end
    );
}

/// A card put onto the battlefield attacking as a trigger of its name
/// resolves, where the engine's trigger put nothing there, is a
/// divergence: Thalia's Lieutenant's "Whenever another Human you control
/// enters, put a +1/+1 counter on this creature." for Thalia, then a line
/// putting the Lieutenant, which stays home with its counter, onto the
/// battlefield attacking.
#[test]
fn a_card_its_own_trigger_leaves_home_diverges_where_the_log_puts_it_attacking() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Thalia's Lieutenant].
        alice puts a triggered ability from [Thalia's Lieutenant] onto the stack (When this creature enters, put a +1/+1 counter on each other Human you control.).
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Thalia, Guardian of Thraben].
        alice puts a triggered ability from [Thalia's Lieutenant] onto the stack (Whenever another Human you control enters, put a +1/+1 counter on this creature.).
        alice puts [Thalia's Lieutenant] onto the battlefield attacking bob
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NotEnteredAttacking { card }),
                ..
            } if card == "Thalia's Lieutenant"
        ),
        "{:?}",
        r.end
    );
}

/// Isamaru, then Senu exiled for Force of Virtue in bob's turn, then
/// Isamaru attacking unblocked, Senu's trigger and `put`.
fn senu_attacks_from_exile(put: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Isamaru, Hound of Konda].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        bob exiles [Senu, Keen-Eyed Protector] with with [Force of Virtue].
        alice casts [Force of Virtue] by exiling a white card from your hand.
        Turn 2: alice
        alice draws a card.
        bob is being attacked by [Isamaru, Hound of Konda]
        alice puts a triggered ability from [Senu, Keen-Eyed Protector] onto the stack (When a legendary creature you control attacks and isn't blocked, if this card is exiled, put it onto...).
        {put}
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// CR 118.9: Reverent Mantra's "You may exile a white card from your hand
/// rather than pay this spell's mana cost." with its mana cost payable:
/// the line before the bare cast, naming bob and with chat between, says
/// the alternative was paid, so alice's Plains stay untapped.
#[test]
fn a_card_exiled_by_the_opponent_named_before_a_bare_cast_pays_over_a_payable_mana_cost() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        bob exiles [Reverent Mantra] with with [Reverent Mantra]'s ability.
        [CHAT] bob: hm
        alice casts [Reverent Mantra].
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        game.exile()
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Reverent Mantra"))
            .count(),
        1
    );
    assert!(game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Plains"))
        .all(|p| !p.tapped));
}

/// A card exiled with a spell the line after casts with nothing said of
/// how, though the engine runs no alternative cost of it from a hand: the
/// exile pays for nothing, so the cast stops by name rather than being
/// read as one for its mana cost.
#[test]
fn a_card_exiled_before_a_bare_cast_with_no_alternative_cost_stops_by_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice exiles [Forest] with with [Grizzly Bears]'s ability.
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event.contains("by no alternative cost") && card == "Grizzly Bears"
        ),
        "{:?}",
        r.end
    );
}

/// Cards exiled with Commandeer before its bare cast, Commandeer being a
/// card the engine refuses: the stop is its own refusal, which names what
/// the engine can't run, not the exile paying for nothing.
#[test]
fn a_card_exiled_before_a_bare_cast_of_a_refused_card_stops_at_its_refusal() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Lightning Bolt] targeting bob.
        bob exiles [Counterspell] and [Misdirection] with with [Commandeer]'s ability.
        bob casts [Commandeer] targeting [Lightning Bolt].
        Turn 1: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Refused { card, .. }, .. } if card == "Commandeer"),
        "{:?}",
        r.end
    );
}

/// CR 601.2d, 120.3: "casts [Pyrokinesis] targeting [Grizzly Bears] for 3,
/// and [Llanowar Elves] for 1.", cast by exiling a red card (CR 118.9):
/// the division the line gives, both creatures die.
#[test]
fn pyrokinesis_divides_its_damage_as_the_line_says() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        bob exiles [Pyrokinesis] with with [Pyrokinesis]'s ability.
        bob casts [Pyrokinesis] targeting [Grizzly Bears] for 3, and [Llanowar Elves] for 1.
        Turn 3: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
    assert_eq!(on_battlefield(&game, "Llanowar Elves"), 0);
}

/// "casts [Pyrokinesis] targeting [Grizzly Bears] and [Llanowar Elves]."
/// with no share given: a division the log doesn't say stops by name.
#[test]
fn pyrokinesis_with_no_division_in_the_line_stops_by_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        bob exiles [Pyrokinesis] with with [Pyrokinesis]'s ability.
        bob casts [Pyrokinesis] targeting [Grizzly Bears] and [Llanowar Elves].
        Turn 3: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event == "a division of damage the log doesn't give" && card == "Pyrokinesis"
        ),
        "{:?}",
        r.end
    );
}

/// CR 602.2b, 701.9a: "discards [Llanowar Elves]." then Survival of the
/// Fittest's activation: the discard is its cost, the card the line names.
#[test]
fn survival_of_the_fittest_discards_the_card_the_line_before_names() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Survival of the Fittest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice discards [Llanowar Elves].
        alice activates an ability of [Survival of the Fittest] ( Search your library for a creature card, reveal that card, put it into your hand, then shuffle.).
        alice reveals [Wall of Roots].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let named = |cards: &imbl::Vector<chancellor_of_the_spires::game::CardId>, n: &str| {
        cards
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == n))
            .count()
    };
    assert_eq!(named(game.player(ALICE).graveyard(), "Llanowar Elves"), 1);
    assert_eq!(named(game.player(ALICE).hand(), "Wall of Roots"), 1);
}

/// CR 117.7, 602.2: Rishadan Port's ability targets alice's Mountain in
/// her upkeep, and she answers it: Wooded Foothills finds a Mountain,
/// Lightning Bolt is cast with it, and Grim Lavamancer, exiling Wooded
/// Foothills and Bolt once Bolt has resolved, is paid by the first
/// Mountain before the Port taps it. A land the log never names
/// (Stomping Ground, which can enter untapped) is tried only once the
/// replay has tried answering the Port.
#[test]
fn grim_lavamancer_answers_rishadan_port_before_a_land_the_log_never_names() {
    let unseen = [UnseenLand {
        name: "Stomping Ground".into(),
        makes: [false, false, false, true, true],
    }];
    let (_, r) = run_with(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Grim Lavamancer].
        Turn 1: bob
        bob draws a card.
        bob plays [Rishadan Port].
        Turn 2: alice
        alice draws a card.
        alice plays [Wooded Foothills].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        bob activates an ability of [Rishadan Port] targeting [Mountain] ( Tap target land.).
        alice activates an ability of [Wooded Foothills] ( Search your library for a Mountain or Forest card, put it onto the battlefield, then shuffle.).
        alice casts [Lightning Bolt] targeting bob.
        alice exiles [Wooded Foothills] and [Lightning Bolt] with with [Grim Lavamancer]'s ability.
        alice activates an ability of [Grim Lavamancer] targeting bob ( Grim Lavamancer deals 2 damage to any target.).
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    ",
        &mut cards,
        &unseen,
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(r.unseen.is_empty(), "{:?}", r.unseen);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 20 - 3 - 2);
    assert_eq!(on_battlefield(&game, "Mountain"), 2);
}

/// Psychatog has two abilities the log prints alike, "Psychatog gets
/// +1/+1 until end of turn."; the one activated is the one whose cost the
/// line before shows paid, an exile from the graveyard or a discard.
#[test]
fn psychatog_s_ability_is_the_one_whose_cost_the_line_before_paid() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Psychatog].
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting alice.
        bob casts [Lightning Bolt] targeting alice.
        Turn 4: alice
        alice draws a card.
        alice discards [Grizzly Bears].
        alice activates an ability of [Psychatog] ( Psychatog gets +1/+1 until end of turn.).
        alice discards [Island].
        alice activates an ability of [Psychatog] ( Psychatog gets +1/+1 until end of turn.).
        alice exiles [Island] and [Grizzly Bears] with with [Psychatog]'s ability.
        alice activates an ability of [Psychatog] ( Psychatog gets +1/+1 until end of turn.).
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    // The Bears and the Island discarded, then exiled.
    assert!(game.player(ALICE).graveyard().is_empty());
}

/// CR 702.62a, 116.2f: Rift Bolt suspended for {R}, its time counter put
/// on it, then at alice's next upkeep its trigger removes the counter and
/// the last one's trigger casts it, its target the line's; Search for
/// Tomorrow's two counters come off over two upkeeps, the second casting
/// it, its "without paying its mana cost with suspend" said or not.
#[test]
fn suspended_cards_lose_a_time_counter_each_upkeep_and_are_cast_as_the_last_goes() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice exiles [Rift Bolt] with 1 time counter.
        alice puts a time counter on [Rift Bolt].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice puts triggered ability from [Rift Bolt] onto the stack (Suspend 1{R} (At the beginning of your upkeep, remove a time counter.)).
        alice removes a time counter from [Rift Bolt].
        alice puts triggered ability from [Rift Bolt] onto the stack (Suspend 1{R} (When the last time counter is removed from the suspended card, you may cast it w...).
        alice casts [Rift Bolt] targeting bob.
        alice draws a card.
        alice plays [Forest].
        alice exiles [Search for Tomorrow] with 2 time counters.
        alice puts two time counters on [Search for Tomorrow].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice puts triggered ability from [Search for Tomorrow] onto the stack (Suspend 2{G} (At the beginning of your upkeep, remove a time counter.)).
        alice removes a time counter from [Search for Tomorrow].
        alice draws a card.
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice puts triggered ability from [Search for Tomorrow] onto the stack (Suspend 2{G} (At the beginning of your upkeep, remove a time counter.)).
        alice removes a time counter from [Search for Tomorrow].
        alice puts triggered ability from [Search for Tomorrow] onto the stack (Suspend 2{G} (When the last time counter is removed from the suspended card, you may cast it w...).
        alice casts [Search for Tomorrow] without paying its mana cost with suspend.
        alice draws a card.
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 17);
    assert!(game.suspended().is_empty());
    // Mountain, Forest and the basic Search for Tomorrow found.
    assert_eq!(game.permanents().len(), 3 + 3);
}

/// CR 701.6a, 113.1c: "casts [Stifle] targeting Triggered ability from
/// Phyrexian Dreadnought." aims at the trigger on the stack, which is
/// countered, so the Dreadnought stays without anything sacrificed.
#[test]
fn stifle_counters_the_trigger_its_line_names() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Phyrexian Dreadnought].
        alice puts triggered ability from [Phyrexian Dreadnought] onto the stack (When Phyrexian Dreadnought enters the battlefield, sacrifice it unless you sacrifice any number of...).
        alice casts [Stifle] targeting Triggered ability from Phyrexian Dreadnought.
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Phyrexian Dreadnought"), 1);
}

/// CR 602.2b: "removes a +1/+1 counter from [Triskelion]." is the cost of
/// the activation the next line shows, taken off as it is paid.
#[test]
fn triskelion_removes_the_counter_its_activation_line_pays() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 4: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 5: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 5: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 6: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Triskelion].
        alice removes a +1/+1 counter from [Triskelion].
        alice activates an ability of [Triskelion] targeting bob ( Triskelion deals 1 damage to any target.).
        Turn 6: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 19);
}

/// CR 702.193a, 122.1b: Quicksilver cast and powered up for {4} the turn
/// it entered, after it is declared as an attacker, and "puts a +1/+1 and
/// a double strike counter on [Quicksilver, Brash Blur]." is its ability
/// resolving: double strike, 2/2, deals 4.
#[test]
fn quicksilver_powers_up_in_combat_and_strikes_twice() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 4: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 5: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Quicksilver, Brash Blur].
        bob is being attacked by [Quicksilver, Brash Blur]
        alice activates an ability of [Quicksilver, Brash Blur] (Put a +1/+1 counter and a double strike counter on Quicksilver.)
        alice puts a +1/+1 and a double strike counter on [Quicksilver, Brash Blur].
        Turn 5: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 16);
}

/// Three turns of alice's Plains, then `put` in her third main phase.
fn lurrus_put(put: &str) -> Replay {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        {put}
        bob has conceded from the game.
    "
    ));
    r
}

const LURRUS_PUT: &str = "alice casts ability from [Lurrus of the Dream-Den] ( Put Lurrus of the Dream-Den into your hand.).";

/// CR 702.139a, 116.2g: the log never prints a companion's reveal, but
/// "casts ability from [Lurrus of the Dream-Den] ( Put Lurrus of the
/// Dream-Den into your hand.)." names it: revealed before the game and
/// put into alice's hand for {3} in her main phase, without the stack.
#[test]
fn a_companion_named_by_its_put_is_revealed_and_put_into_hand() {
    let r = lurrus_put(LURRUS_PUT);
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    let alice = game.active();
    assert!(game.player(alice).companion().is_none());
    assert!(game.player(alice).hand().iter().any(|c| game
        .card(*c)
        .is_some_and(|t| t.name == "Lurrus of the Dream-Den")));
}

/// CR 116.2g: "only if they haven't done so yet this game"; a second put
/// is never offered.
#[test]
fn a_companion_is_put_into_hand_once_a_game() {
    let r = lurrus_put(&format!("{LURRUS_PUT}\n{LURRUS_PUT}"));
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Diverged(Divergence::NeverOffered { .. })),
        "{stop:?}"
    );
}

/// A put line of a card with no companion ability isn't a companion's:
/// the card is in no zone the engine activates from.
#[test]
fn a_put_into_hand_of_a_card_without_companion_is_unfollowed() {
    let r = lurrus_put(
        "alice casts ability from [Raging Goblin] ( Put Raging Goblin into your hand.).",
    );
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(matches!(stop, Stop::Unfollowed { .. }), "{stop:?}");
}

/// alice's Spectral Sailor Bolted, her companion Lurrus put into her hand
/// and cast if `cast`, then `then` in her fourth turn.
fn lurrus_lines(cast: bool, then: &str) -> String {
    let lurrus = if cast {
        "alice casts [Lurrus of the Dream-Den]."
    } else {
        ""
    };
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Spectral Sailor].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting [Spectral Sailor].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        {LURRUS_PUT}
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        {lurrus}
        {then}
        bob has conceded from the game.
    "
    )
}

/// alice's Spectral Sailor Bolted, her companion Lurrus put into her hand
/// and cast if `cast`, then `then` in her fourth turn, replayed.
fn lurrus_recasts(cast: bool, then: &str) -> Replay {
    run(&lurrus_lines(cast, then)).1
}

/// CR 601.3: "casts [Spectral Sailor] from the graveyard." of a card with
/// no permission of its own and no flashback is Lurrus of the Dream-Den's
/// "Once during each of your turns, you may cast a permanent spell with
/// mana value 2 or less from your graveyard."
#[test]
fn a_card_cast_from_the_graveyard_by_lurrus_replays() {
    let r = lurrus_recasts(true, "alice casts [Spectral Sailor] from the graveyard.");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Lurrus of the Dream-Den"), 1);
    let sailor = |c: &CardId| game.card(*c).is_some_and(|t| t.name == "Spectral Sailor");
    assert!(!game.player(game.active()).graveyard().iter().any(sailor));
    assert!(game
        .stack()
        .iter()
        .any(|o| matches!(o, StackObject::Spell { card, .. } if sailor(card))));
}

/// Lurrus resolved turns before: its permission is the battlefield's.
#[test]
fn a_card_cast_from_the_graveyard_by_lurrus_on_a_later_turn_replays() {
    let r = lurrus_recasts(
        true,
        "Turn 4: bob
        bob draws a card.
        Turn 5: alice
        alice draws a card.
        alice casts [Spectral Sailor] from the graveyard.",
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
}

/// A card Lurrus's permission doesn't allow, an instant, cast "from the
/// graveyard" with Lurrus out is no permission's: cast other than by
/// flashback or its own, as before.
#[test]
fn a_card_lurrus_doesnt_allow_from_the_graveyard_is_unfollowed() {
    let r = lurrus_recasts(
        true,
        "alice casts [Lightning Bolt] from the graveyard targeting bob.",
    );
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, .. } if event == "Casts other than from hand for its mana cost"),
        "{stop:?}"
    );
}

/// Two permanents' permissions to cast it from the graveyard are a choice
/// the log never shows, which decides what the other allows later: an
/// invented second permission beside Lurrus is refused by name.
#[test]
fn a_card_two_permissions_allow_is_unfollowed() {
    let twin = face(
        "Dream-Den Twin",
        "Creature — Nightmare Cat",
        "{W}",
        "Once during each of your turns, you may cast a permanent spell with mana value 2 or less from your graveyard.",
        &[Color::White],
    );
    let mut with_twin = |name: &str| match name {
        "Dream-Den Twin" => Some(CardText {
            pt: Some(pt(1, 1)),
            ..twin.clone()
        }),
        n => cards(n),
    };
    let lines = lurrus_lines(
        true,
        "Turn 4: bob
        bob draws a card.
        Turn 5: alice
        alice draws a card.
        alice casts [Dream-Den Twin].
        alice casts [Spectral Sailor] from the graveyard.",
    );
    let (_, r) = run_with(&lines, &mut with_twin, &[]);
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, .. } if event.contains("several permissions")),
        "{stop:?}"
    );
}

/// Without Lurrus on the battlefield, the same line is no permission's:
/// cast from the graveyard other than by flashback or its own, as before.
#[test]
fn a_card_cast_from_the_graveyard_without_lurrus_is_unfollowed() {
    let r = lurrus_recasts(false, "alice casts [Spectral Sailor] from the graveyard.");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, .. } if event == "Casts other than from hand for its mana cost"),
        "{stop:?}"
    );
}

/// CR 702.170a, 116.2k: "[Outcaster Trailblazer] becomes plotted." names
/// nobody, so it is the turn's player's, plot being a special action only
/// in its owner's main phase; a later turn's "casts [Outcaster
/// Trailblazer] without paying its mana cost." casts it from exile (CR
/// 702.170d).
#[test]
fn a_plotted_card_is_the_turns_players_and_cast_free_later() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        [Outcaster Trailblazer] becomes plotted.
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice casts [Outcaster Trailblazer] without paying its mana cost.
        alice puts a triggered ability from [Outcaster Trailblazer] onto the stack (When this creature enters, add one mana of any color.).
        alice plays [Forest].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.plotted().next().is_none());
    assert_eq!(game.permanents().len(), 4 + 3 + 1);
}

/// Two Outcaster Trailblazers: the second's "When this creature enters,
/// add one mana of any color." and the first's "Whenever another creature
/// you control with power 4 or greater enters, draw a card." trigger
/// together, both of a source of that name. Each trigger line is the
/// ability its text reads as, in the order the log puts them on the stack.
fn two_trailblazers(first: &str, second: &str) -> Replay {
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Outcaster Trailblazer].
        alice puts a triggered ability from [Outcaster Trailblazer] onto the stack (When this creature enters, add one mana of any color.).
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Outcaster Trailblazer].
        alice puts a triggered ability from [Outcaster Trailblazer] onto the stack ({first}).
        alice puts a triggered ability from [Outcaster Trailblazer] onto the stack ({second}).
        bob has conceded from the game.
    "
    );
    run(&lines).1
}

const TRAILBLAZER_MANA: &str = "When this creature enters, add one mana of any color.";
const TRAILBLAZER_DRAW: &str =
    "Whenever another creature you control with power 4 or greater enters, draw a card.";

#[test]
fn a_trigger_line_is_the_ability_of_its_source_its_text_reads_as() {
    for (first, second) in [
        (TRAILBLAZER_DRAW, TRAILBLAZER_MANA),
        (TRAILBLAZER_MANA, TRAILBLAZER_DRAW),
    ] {
        let r = two_trailblazers(first, second);
        assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
        let game = r.game.expect("set up");
        assert_eq!(game.permanents().len(), 4 + 3 + 2);
    }
}

/// Two lines drawing a card for "Outcaster Trailblazer" where only one
/// Trailblazer's ability draws: the other is the entering one's mana, a
/// different ability of a source of the same name, which no line shows go
/// on the stack.
#[test]
fn a_trigger_line_isnt_another_ability_of_a_source_of_its_name() {
    let r = two_trailblazers(TRAILBLAZER_DRAW, TRAILBLAZER_DRAW);
    assert!(
        matches!(
            r.end.stop(),
            Some(Stop::Diverged(Divergence::UnloggedTrigger { card }))
                if card == "Outcaster Trailblazer"
        ),
        "{:?}",
        r.end
    );
}

/// Fact or Fiction's five revealed cards and its piles, which no log
/// prints: the five stay hidden, and the replay tries each size of the
/// pile alice takes, two first. The cards it leaves in her graveyard no one
/// has named, and the replay presumes them to have no ability that works
/// there; taking all five, or none, leaves a hand Duress reveals (CR
/// 701.20a) the wrong size. Accumulated Knowledge then counts the cards of
/// its name in all graveyards, which it can't with hidden ones there, and
/// the engine refuses it rather than count them as none.
#[test]
fn accumulated_knowledge_refuses_to_count_a_graveyard_holding_fact_or_fictions_hidden_pile() {
    let (g, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Fact or Fiction].
        Turn 4: bob
        bob draws a card.
        bob casts [Duress] targeting alice.
        alice reveals 6 cards with [Duress]: [Island], [Island], [Accumulated Knowledge], [Impulse], [Island], [Island].
        alice discards [Impulse].
        Turn 5: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Accumulated Knowledge].
        alice draws a card with [Accumulated Knowledge].
        alice has conceded from the game.
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert!(
        matches!(stop, Stop::Refused { node, .. } if node == "Amount::CardsInGraveyards"),
        "{stop:?} at {}",
        g.entries[*entry].text
    );
    assert_eq!(
        g.entries[*entry].text,
        "alice draws a card with [Accumulated Knowledge]."
    );
    assert!(r.presumed > 0);
}

/// Stock Up's "Put two of them into your hand" of five cards no log
/// prints: which two the replay would take first and couldn't take back,
/// so it stops there by name rather than at a later line those two
/// don't explain.
#[test]
fn a_choice_of_two_of_the_cards_looked_at_stops_the_replay_by_name() {
    let (g, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Stock Up].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, card: None } if event == "a choice of 2 of the cards looked at"),
        "{stop:?} at {}",
        g.entries[*entry].text
    );
}

/// Springbloom Druid's "you may sacrifice a land. If you do, search your
/// library for up to two basic land cards": the log prints neither the
/// sacrifice nor the search, so the "may" is paid first, declining the
/// way back. Paying explains the next turn's five lands for Nissa:
/// three, one sacrificed, two found and the land drop.
#[test]
fn a_may_s_sacrifice_no_line_prints_is_paid_for_what_follows() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Springbloom Druid].
        alice puts a triggered ability from [Springbloom Druid] onto the stack (When this creature enters, you may sacrifice a land. If you do, search your library for up to two basic land cards, put them...).
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Nissa, Who Shakes the World].
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
    ");
    // Nissa's own mana trigger is refused as she is cast: past the
    // Druid, at the line it needed paid.
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Refused { card, .. }, .. } if card == "Nissa, Who Shakes the World"),
        "{:?}",
        r.end
    );
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "sacrificed Forest for Springbloom Druid's \"may\""),
        "{:#?}",
        r.trace
    );
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("paid Springbloom Druid's")),
        "{:#?}",
        r.trace
    );
}

/// Excavating Anurid's "you may sacrifice a land. If you do, draw a
/// card.": the draw's line shows the "may" taken, and the land sacrificed,
/// which no line prints, is chosen by the lines after it.
#[test]
fn a_draw_shows_a_may_s_sacrifice_paid() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Forest].
        Turn 4: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 5: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Excavating Anurid].
        alice puts a triggered ability from [Excavating Anurid] onto the stack (When this creature enters, you may sacrifice a land. If you do, draw a card.).
        alice draws a card with [Excavating Anurid].
        Turn 5: bob
        bob draws a card.
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "sacrificed Forest for Excavating Anurid's draw"),
        "{:#?}",
        r.trace
    );
}

/// Fact or Fiction cast at the end of bob's turn, its piles unprinted. A
/// pile of fewer than five leaves hidden cards in alice's graveyard, and
/// Accumulated Knowledge counting them is refused; taking all five gets
/// past it, to a cleanup discarding 3 where the log discards 1. The
/// refusal may be the game's, so it stops the replay, but every way past
/// it diverged, and that divergence is reported beside it (`End::Masked`),
/// never hidden behind it.
#[test]
fn a_divergence_every_way_past_a_refusal_met_is_reported_beside_it() {
    let (g, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        Turn 4: bob
        bob draws a card.
        bob plays [Swamp].
        alice casts [Fact or Fiction].
        Turn 5: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Accumulated Knowledge].
        alice draws a card with [Accumulated Knowledge].
        alice discards [Island].
        Turn 5: bob
        bob draws a card.
        bob has conceded from the game.
    ");
    let End::Masked {
        entry,
        stop,
        diverged,
    } = &r.end
    else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Refused { node, .. } if node == "Amount::CardsInGraveyards"),
        "{stop:?}"
    );
    assert_eq!(
        g.entries[*entry].text,
        "alice draws a card with [Accumulated Knowledge]."
    );
    assert_eq!(g.entries[diverged.entry].text, "alice discards [Island].");
    assert_eq!(
        diverged.divergence,
        Divergence::Discards { log: 1, engine: 3 }
    );
}

/// CR 701.21a: Diabolic Edict's "Target player sacrifices a creature of
/// their choice" is answered by the log's "sacrifices" line, and one
/// naming a permanent the player can't sacrifice to it stops there.
#[test]
fn an_edict_sacrifices_what_the_log_says() {
    let log = |sacrificed: &str| {
        format!(
            "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        bob casts [Diabolic Edict] targeting alice.
        alice sacrifices [{sacrificed}].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
        )
    };
    let (_, r) = run(&log("Grizzly Bears"));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
    assert_eq!(on_battlefield(&game, "Forest"), 2);
    // A land isn't a creature.
    let (g, r) = run(&log("Forest"));
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "alice sacrifices [Forest].");
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::Sacrificed {
            card: "Forest".into()
        })
    );
}

/// CR 701.21a, 302.6: of three Llanowar Elves the log can't say which
/// one Diabolic Edict took, and the one a later spell needs for mana, the
/// only one not cast this turn, is kept.
#[test]
fn sacrifices_of_one_name_go_back_to_another() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        alice casts [Llanowar Elves].
        bob casts [Diabolic Edict] targeting alice.
        alice sacrifices [Llanowar Elves].
        alice casts [Grizzly Bears].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Llanowar Elves"), 2);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did.contains("sacrificed others of the same names")));
    assert_eq!(
        game.stack().len(),
        1,
        "the Bears, paid for with the older Elves"
    );
}

/// CR 701.21a: the other seat sacrificing: alice's Diabolic Edict has bob
/// sacrifice the Grizzly Bears the log names.
#[test]
fn an_edict_has_the_opponent_of_its_caster_sacrifice_too() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice casts [Diabolic Edict] targeting bob.
        bob sacrifices [Grizzly Bears].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
    assert_eq!(on_battlefield(&game, "Forest"), 2);
}

/// CR 101.4: Kaya's Guile's "Each opponent sacrifices a creature of
/// their choice", which the log never prints, is the creature no later
/// line names: bob's Grizzly Bears, his Llanowar Elves attacking after.
#[test]
fn an_each_opponent_sacrifice_the_log_never_prints_is_chosen_by_later_lines() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Llanowar Elves].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Kaya's Guile].
        Chosen mode: Each opponent sacrifices a creature of their choice.
        Chosen mode: You gain 4 life.
        Turn 3: bob
        bob draws a card.
        alice is being attacked by [Llanowar Elves]
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
    assert_eq!(on_battlefield(&game, "Llanowar Elves"), 1);
    assert_eq!(game.player(PlayerId(0)).life(), 24);
}

/// A sacrifice line later in the turn is another instruction's: Kaya's
/// Guile's unprinted sacrifice takes bob's Grizzly Bears, and the
/// Diabolic Edict alice casts after it his Llanowar Elves, its line.
#[test]
fn an_unprinted_each_opponent_sacrifice_leaves_a_later_edicts_line_to_it() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Llanowar Elves].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        Turn 4: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 4: bob
        bob draws a card.
        Turn 5: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Kaya's Guile].
        Chosen mode: Each opponent sacrifices a creature of their choice.
        Chosen mode: You gain 4 life.
        alice casts [Diabolic Edict] targeting bob.
        bob sacrifices [Llanowar Elves].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
    assert_eq!(on_battlefield(&game, "Llanowar Elves"), 0);
}

/// The same sacrifice printed, "bob sacrifices [Llanowar Elves].", is
/// that line's.
#[test]
fn an_each_opponent_sacrifice_the_log_prints_is_its_line() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Llanowar Elves].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Kaya's Guile].
        Chosen mode: Each opponent sacrifices a creature of their choice.
        Chosen mode: You gain 4 life.
        bob sacrifices [Llanowar Elves].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 1);
    assert_eq!(on_battlefield(&game, "Llanowar Elves"), 0);
}

/// An instruction's sacrifice the log never shows is a stop, never
/// answered as a cost's would be, by the replay's own ranking.
#[test]
fn an_edict_the_log_shows_no_sacrifice_for_stops() {
    let (g, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        bob casts [Diabolic Edict] targeting alice.
        Turn 3: alice
        alice draws a card.
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "Turn 3: alice");
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::Unlogged {
            what: "a sacrifice".into()
        })
    );
}

/// CR 514.1: a discard to hand size the line after an attack, no line
/// blocking it or dealing its damage: the blocks and damage are read as
/// anywhere, none declared by alice's Memnite and bob's Memnite's 1
/// dealt, and the cleanup's discard follows.
#[test]
fn a_cleanup_discard_just_after_an_attack_is_followed() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Memnite].
        Turn 1: bob
        bob draws a card.
        bob casts [Memnite].
        Turn 2: alice
        alice draws a card.
        Turn 2: bob
        bob draws a card.
        alice is being attacked by [Memnite]
        bob discards [Island].
        Turn 3: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).life(), 19);
    assert_eq!(game.player(BOB).hand().len(), 7);
}

/// CR 702.185a: "casts [Red Tiger Mechan] by paying {1R} with warp." is
/// cast for its warp cost; at the beginning of that turn's end step warp's
/// delayed trigger exiles it, "exiles [Red Tiger Mechan] with its own
/// ability.", and alice's plain "casts [Red Tiger Mechan]." two turns
/// later, off four Mountains, is the warped card cast from exile for its
/// mana cost, which no end step exiles again.
#[test]
fn a_spell_cast_with_warp_is_exiled_at_the_end_step_and_cast_from_exile() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Red Tiger Mechan] by paying {1R} with warp.
        alice puts a triggered ability from [Red Tiger Mechan] onto the stack (Warp).
        alice exiles [Red Tiger Mechan] with its own ability.
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Red Tiger Mechan].
        Turn 4: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 5: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Red Tiger Mechan"), 1);
    assert!(game.exile().is_empty());
    // Seven, a draw on each of turns 2 to 5, less four Mountains and the
    // Mechan.
    assert_eq!(game.player(ALICE).hand().len(), 7 + 4 - 4 - 1);
}

/// A line that says nothing of how is never warp's, which the log names
/// (CR 702.185a): alice's plain "casts [Red Tiger Mechan]." off two
/// Mountains is its mana cost she can't pay.
#[test]
fn a_warp_cast_is_only_one_the_log_names() {
    let (g, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Red Tiger Mechan].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "alice casts [Red Tiger Mechan].");
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::Unpayable {
            card: "Red Tiger Mechan".into()
        })
    );
}

/// A cast line saying nothing of how, after a line exiling with the card,
/// is never taken for warp, which the log names when it is paid (CR
/// 702.185a): Red Tiger Mechan, with no other alternative cost, stops by
/// name rather than be cast for {1}{R}.
#[test]
fn a_cast_after_an_exile_line_is_never_warp() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice exiles [Mountain] with [Red Tiger Mechan].
        alice casts [Red Tiger Mechan].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, card: Some(c) }
            if c == "Red Tiger Mechan" && event.contains("by no alternative cost from a hand")),
        "{stop:?}"
    );
}

/// CR 702.185a: a warp cost the engine can't pay is carried and never
/// offered, so a line casting a card for it is refused by name, the card's
/// own warp.
#[test]
fn a_warp_the_engine_carries_is_refused_by_name() {
    let warper = || CardText {
        pt: Some(pt(2, 2)),
        ..face(
            "Test Warper",
            "Creature — Drix",
            "{2}{R}",
            "Warp—Discard a card.",
            &[Color::Red],
        )
    };
    assert!(!chancellor_of_the_spires::game::Game::warps(&warper()));
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Test Warper] by paying Discard a card with warp.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ",
        &mut |n| match n {
            "Test Warper" => Some(warper()),
            n => cards(n),
        },
        &[],
    );
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert!(
        matches!(stop, Stop::Refused { card, node, .. }
            if card == "Test Warper" && node == "keyword warp"),
        "{stop:?}"
    );
}

/// CR 702.74a, 113.6k: "casts [Nulldrifter] by paying {2U} with evoke." is
/// cast for its evoke cost; its cast trigger draws two, and its evoke
/// trigger sacrifices it as it enters.
#[test]
fn a_spell_cast_with_evoke_is_sacrificed_as_it_enters() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Nulldrifter] by paying {2U} with evoke.
        alice puts a triggered ability from [Nulldrifter] onto the stack (When you cast this spell, draw two cards.).
        alice draws two cards with [Nulldrifter].
        alice puts a triggered ability from [Nulldrifter] onto the stack (Evoke {2U}).
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Nulldrifter"), 0);
    assert_eq!(
        game.player(ALICE)
            .graveyard()
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Nulldrifter"))
            .count(),
        1
    );
    // Seven, a draw on each of turns 2 and 3, two drawn, less three
    // Islands and Nulldrifter.
    assert_eq!(game.player(ALICE).hand().len(), 7 + 2 + 2 - 3 - 1);
}

/// The other seat evoking, and a cast line that says nothing of how: bob's
/// evoked Nulldrifter is sacrificed, and alice's plain "casts
/// [Nulldrifter]." off three Islands is its mana cost she can't pay, never
/// taken for an evoke the log would have named (CR 702.74a).
#[test]
fn an_evoke_cast_is_only_one_the_log_names() {
    let lines = |alice_casts: bool| {
        let alice = if alice_casts {
            "alice casts [Nulldrifter]."
        } else {
            ""
        };
        format!(
            "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        {alice}
        Turn 3: bob
        bob draws a card.
        bob plays [Island].
        bob casts [Nulldrifter] by paying {{2U}} with evoke.
        bob puts a triggered ability from [Nulldrifter] onto the stack (When you cast this spell, draw two cards.).
        bob draws two cards with [Nulldrifter].
        bob puts a triggered ability from [Nulldrifter] onto the stack (Evoke {{2U}}).
        bob discards [Island].
        Turn 4: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
        )
    };
    let (_, r) = run(&lines(false));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Nulldrifter"), 0);
    assert_eq!(
        game.player(BOB).graveyard().len(),
        2,
        "Nulldrifter and the Island"
    );
    let (g, r) = run(&lines(true));
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "alice casts [Nulldrifter].");
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::Unpayable {
            card: "Nulldrifter".into()
        })
    );
}

/// CR 708.2: a card cast face down that no line ever names stays hidden,
/// and the face-down spell has no abilities, so nothing reads its text
/// for a trigger on its own casting.
#[test]
fn a_card_cast_face_down_and_never_named_stays_hidden() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts a card face down.
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let down: Vec<_> = game.permanents().values().filter(|p| p.face_down).collect();
    assert_eq!(down.len(), 1);
    assert!(game.card(down[0].card).is_none(), "never named");
}

fn named_in(
    game: &chancellor_of_the_spires::game::Game,
    cards: &imbl::Vector<chancellor_of_the_spires::game::CardId>,
    name: &str,
) -> usize {
    cards
        .iter()
        .filter(|c| game.card(**c).is_some_and(|t| t.name == name))
        .count()
}

/// The lines of a game where alice's Careful Study discards Basking
/// Rootwalla and an Island, madness exiles the Rootwalla, and `then`
/// follows its trigger.
fn careful_study(then: &str) -> String {
    format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Careful Study].
        alice draws two cards with [Careful Study].
        alice discards [Basking Rootwalla].
        alice discards [Island].
        alice puts triggered ability from [Basking Rootwalla] onto the stack (Madness {{0}}).
        {then}
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    )
}

/// CR 702.35a, 608.2g: a discarded Basking Rootwalla is exiled instead,
/// and its trigger resolving, the cast line after it casts the Rootwalla
/// for its madness cost from exile.
#[test]
fn a_card_discarded_with_madness_is_cast_from_exile_by_its_trigger() {
    let (_, r) = run(&careful_study("alice casts [Basking Rootwalla]."));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Basking Rootwalla"), 1);
    let alice = game.player(ALICE);
    assert_eq!(named_in(&game, alice.graveyard(), "Basking Rootwalla"), 0);
    assert_eq!(named_in(&game, alice.graveyard(), "Island"), 1);
    assert_eq!(named_in(&game, alice.graveyard(), "Careful Study"), 1);
    assert!(game.exile().is_empty(), "{:?}", game.exile());
}

/// CR 702.35a: with no line casting it, the Rootwalla madness exiled goes
/// to its owner's graveyard as the trigger resolves.
#[test]
fn a_card_madness_exiled_and_not_cast_goes_to_the_graveyard() {
    let (_, r) = run(&careful_study(""));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Basking Rootwalla"), 0);
    let alice = game.player(ALICE);
    assert_eq!(named_in(&game, alice.graveyard(), "Basking Rootwalla"), 1);
    assert!(game.exile().is_empty(), "{:?}", game.exile());
}

/// CR 702.35a, 608.2g, 603.3b: two madness cards discarded at once, their
/// triggers put on the stack in the log's order: the Rootwalla's, on top,
/// casts it for {0}; it resolves, and Arrogant Wurm's trigger casts the
/// Wurm for {2G}, its mana paid as that trigger resolves.
#[test]
fn two_madness_triggers_cast_each_card_as_each_resolves() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Careful Study].
        alice draws two cards with [Careful Study].
        alice discards [Arrogant Wurm].
        alice discards [Basking Rootwalla].
        alice puts triggered ability from [Arrogant Wurm] onto the stack (Madness {2G}).
        alice puts triggered ability from [Basking Rootwalla] onto the stack (Madness {0}).
        alice casts [Basking Rootwalla].
        alice casts [Arrogant Wurm].
        Turn 4: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Basking Rootwalla"), 1);
    assert_eq!(on_battlefield(&game, "Arrogant Wurm"), 1);
    assert!(game.exile().is_empty(), "{:?}", game.exile());
}

/// Alice's Commune with Dinosaurs, then `then`, and a Forest played next
/// turn.
fn commune(then: &str) -> String {
    format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Commune with Dinosaurs].
        {then}
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    )
}

/// CR 608.2d, 701.20a: the log's "reveals [Forest] with [Commune with
/// Dinosaurs]." names the card chosen from among the five looked at, a
/// hidden card, which goes to the hand; with no such line none is chosen,
/// and all five go to the bottom.
#[test]
fn a_card_revealed_from_among_those_looked_at_is_the_one_chosen() {
    let (_, r) = run(&commune(
        "alice reveals [Forest] with [Commune with Dinosaurs].",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "chose Forest from among the cards Commune with Dinosaurs looked at"),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    let library = game.player(ALICE).library();
    let hidden_bottom = library
        .iter()
        .skip(library.len() - 4)
        .filter(|c| game.card(**c).is_none())
        .count();
    assert_eq!(
        hidden_bottom, 4,
        "the other four, still hidden, on the bottom"
    );

    let (_, r) = run(&commune(""));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace.iter().any(|t| t.did
            == "chose none of the cards Commune with Dinosaurs looked at, which no line reveals"),
        "{:?}",
        r.trace
    );
}

/// Two Communes in one turn, the first revealing nothing: the reveal line
/// after the second cast is the second's, so the first chooses none.
#[test]
fn a_reveal_line_belongs_to_the_last_cast_of_its_card_before_it() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Commune with Dinosaurs].
        alice casts [Commune with Dinosaurs].
        alice reveals [Forest] with [Commune with Dinosaurs].
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let did: Vec<(usize, &str)> = r
        .trace
        .iter()
        .filter(|t| t.did.contains("Commune with Dinosaurs looked at"))
        .map(|t| (t.entry, t.did.as_str()))
        .collect();
    assert_eq!(
        did.iter().map(|(_, d)| *d).collect::<Vec<_>>(),
        vec![
            "chose none of the cards Commune with Dinosaurs looked at, which no line reveals",
            "chose Forest from among the cards Commune with Dinosaurs looked at",
        ],
        "{:?}",
        r.trace
    );
}

/// A reveal line naming a card the filter doesn't match is the log's
/// choice and not one the engine offers: a divergence, by name.
#[test]
fn a_revealed_card_the_filter_doesnt_match_diverges() {
    let (g, r) = run(&commune(
        "alice reveals [Grizzly Bears] with [Commune with Dinosaurs].",
    ));
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(
        g.entries[*entry].text,
        "alice reveals [Grizzly Bears] with [Commune with Dinosaurs]."
    );
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::NeverOffered {
            what: "Grizzly Bears from among the cards Commune with Dinosaurs looked at".into()
        })
    );
}

/// CR 113.6b, 109.5: Wonder discarded to Careful Study gives alice's
/// creatures flying from her graveyard while she controls an Island, and
/// bob's none.
#[test]
fn wonder_in_a_graveyard_gives_its_owners_creatures_flying() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Careful Study].
        alice draws two cards with [Careful Study].
        alice discards [Wonder].
        alice discards [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let flying = |name: &str| {
        let chars = game.characteristics();
        let (id, _) = game
            .permanents()
            .iter()
            .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == name))
            .expect(name);
        chars[id]
            .abilities
            .contains(&chancellor_of_the_spires::model::Ability::Keyword(
                chancellor_of_the_spires::model::Keyword::Flying,
            ))
    };
    assert_eq!(named_in(&game, game.player(ALICE).graveyard(), "Wonder"), 1);
    assert!(flying("Llanowar Elves"));
    assert!(!flying("Grizzly Bears"));
}

/// CR 602.2b, 601.2h: the log prints Quirion Ranger's cost, "returns
/// [Forest] to its owner's hand", on the line before its activation; the
/// Forest that line names goes back as the ability is activated, and is
/// played again from the hand to pay for Llanowar Elves.
#[test]
fn quirion_ranger_returns_the_forest_its_line_names_as_it_is_activated() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Quirion Ranger].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice returns [Forest] to its owner's hand with with [Quirion Ranger]'s ability.
        alice activates an ability of [Quirion Ranger] targeting [Quirion Ranger] (Return a Forest you control to its owner's hand: Untap target creature.).
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Forest"), 1);
    assert_eq!(
        on_battlefield(&game, "Llanowar Elves"),
        1,
        "paid by the Forest played again"
    );
}

/// Wirewood Symbiote's line, before its activation, names the Elf it
/// returns: Quirion Ranger, not the Llanowar Elves that entered first
/// (CR 602.2b, 601.2h).
fn symbiote_returns(named: &str) -> Replay {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Wirewood Symbiote].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice casts [Quirion Ranger].
        alice returns [{named}] to its owner's hand with with [Wirewood Symbiote]'s ability.
        alice activates an ability of [Wirewood Symbiote] targeting [Llanowar Elves] (Untap target creature).
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    ))
    .1
}

#[test]
fn wirewood_symbiote_returns_the_elf_its_line_names() {
    let r = symbiote_returns("Quirion Ranger");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Quirion Ranger"), 0);
    assert_eq!(on_battlefield(&game, "Llanowar Elves"), 1);
    assert_eq!(
        named_in(&game, game.player(ALICE).hand(), "Quirion Ranger"),
        1
    );
}

/// A line returning a permanent the cost can't, a Bear for an Elf, is a
/// divergence, not some Elf returned in its place.
#[test]
fn a_return_the_cost_cant_make_diverges() {
    let r = symbiote_returns("Grizzly Bears");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { what }),
                ..
            } if what.contains("Grizzly Bears")
        ),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
}

/// Of two Llanowar Elves, the line names neither apart: the tapped one
/// goes back, so the replay pays for the second Elves with the first, the
/// second summoning sick (CR 302.6), and Grizzly Bears is paid for with
/// the Forests.
#[test]
fn a_return_goes_back_to_another_permanent_of_the_name() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Wirewood Symbiote].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice casts [Llanowar Elves].
        alice returns [Llanowar Elves] to its owner's hand with with [Wirewood Symbiote]'s ability.
        alice activates an ability of [Wirewood Symbiote] targeting [Wirewood Symbiote] (Untap target creature).
        alice casts [Grizzly Bears].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Llanowar Elves"), 1);
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 1);
}

/// Turn 3's Wirewood Symbiote returns Quirion Ranger, one of Gaea's
/// Cradle's three creatures; `turn3` is what alice does after.
fn cradle_and(returned: &str, ability: &str, turn3: &str) -> Replay {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Gaea's Cradle].
        alice casts [Wirewood Symbiote].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice casts [Quirion Ranger].
        alice returns [{returned}] to its owner's hand with with [{ability}]'s ability.
        alice activates an ability of [{ability}] targeting [Wirewood Symbiote] (Untap target creature).
        {turn3}
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    ))
    .1
}

fn cradle_tapped(game: &chancellor_of_the_spires::game::Game) -> bool {
    game.permanents()
        .values()
        .any(|p| p.tapped && game.card(p.card).is_some_and(|t| t.name == "Gaea's Cradle"))
}

/// CR 605.3a, 608.2h, 106.4: Gaea's Cradle counts Quirion Ranger only
/// while it is on the battlefield, so it is tapped for three before
/// Wirewood Symbiote's cost returns the Ranger, the mana floating; with
/// the Forest or the Elves, whichever didn't pay for the Ranger, that is
/// Masticore's {4}. Tapped after, it makes two, and Masticore is
/// unpayable.
#[test]
fn gaeas_cradle_is_tapped_before_a_return_cost_uncounts_a_creature() {
    let r = cradle_and(
        "Quirion Ranger",
        "Wirewood Symbiote",
        "alice casts [Masticore].",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Masticore"), 1);
}

/// Of the Ranger's own ability, which returns a Forest: the Cradle doesn't
/// count lands, so nothing taps it, and it is still untapped on bob's
/// turn.
#[test]
fn a_return_cost_cradle_doesnt_count_leaves_it_untapped() {
    let r = cradle_and("Forest", "Quirion Ranger", "");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(!cradle_tapped(&game), "{:?}", r.trace);
}

/// Quirion Ranger's {G}, with Gaea's Cradle (counting only Llanowar
/// Elves) played before the Forest: the Forest or the Elves pays, and the
/// Cradle is left to tap later, when it may count more (CR 608.2h). Here
/// it counts the Ranger too, for Centaur Courser's {2}{G} with the one
/// left, and the replay never has to go back.
#[test]
fn gaeas_cradle_pays_last() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Gaea's Cradle].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice casts [Quirion Ranger].
        alice casts [Centaur Courser].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        !r.trace.iter().any(|t| t.did.contains("again")),
        "{:#?}",
        r.trace
    );
}

/// The way back from tapping Gaea's Cradle first: the mana it floats in
/// the first main phase is lost as combat begins (CR 106.4), and only the
/// Cradle left untapped pays for Wall of Blossoms after the Elves attack.
#[test]
fn gaeas_cradle_is_left_untapped_when_its_mana_would_be_lost() {
    let r = cradle_and(
        "Quirion Ranger",
        "Wirewood Symbiote",
        "bob is being attacked by [Llanowar Elves]
        alice casts [Wall of Blossoms].
        alice puts triggered ability from [Wall of Blossoms] onto the stack (When Wall of Blossoms enters, draw a card.).
        alice draws a card with [Wall of Blossoms]'s ability.",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Wall of Blossoms"), 1);
}

/// Under Yavimaya, Cradle of Growth, Gaea's Cradle is a Forest too, with
/// a Forest's "{T}: Add {G}" (CR 305.6). Tapped first, it is tapped
/// for its count, three, not the Forest's one: with the two of the Forest,
/// the Elves and Yavimaya left, that is Masticore's {4} and the Ranger's
/// {G} cast again. One, or left untapped for two, isn't.
#[test]
fn gaeas_cradle_under_yavimaya_is_tapped_for_its_count() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Gaea's Cradle].
        alice casts [Wirewood Symbiote].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Yavimaya, Cradle of Growth].
        alice casts [Quirion Ranger].
        alice returns [Quirion Ranger] to its owner's hand with with [Wirewood Symbiote]'s ability.
        alice activates an ability of [Wirewood Symbiote] targeting [Wirewood Symbiote] (Untap target creature).
        alice casts [Masticore].
        alice casts [Quirion Ranger].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Masticore"), 1);
    assert_eq!(on_battlefield(&game, "Quirion Ranger"), 1);
}

/// CR 113.6m, 608.2d: Squee, discarded to Survival of the Fittest,
/// returns at alice's upkeep by its own trigger, the line saying it did.
/// Its "may" is answered as the trigger resolves, the stack by then
/// empty.
#[test]
fn squee_returns_from_the_graveyard_by_its_upkeep_trigger() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Survival of the Fittest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice discards [Squee, Goblin Nabob].
        alice activates an ability of [Survival of the Fittest] ( Search your library for a creature card, reveal that card, put it into your hand, then shuffle.).
        alice reveals [Wall of Roots].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice puts triggered ability from [Squee, Goblin Nabob] onto the stack (At the beginning of your upkeep, you may return Squee, Goblin Nabob from your graveyard to your hand.).
        [Squee, Goblin Nabob] is returned to alice's hand from the graveyard.
        alice draws a card.
        alice plays [Forest].
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        named_in(&game, game.player(ALICE).hand(), "Squee, Goblin Nabob"),
        1
    );
    assert_eq!(
        named_in(&game, game.player(ALICE).graveyard(), "Squee, Goblin Nabob"),
        0
    );
}

/// A line returning Squee from the graveyard with no trigger of it before
/// it is unfollowed by name: nothing in the game returned it.
#[test]
fn squee_returned_with_no_trigger_is_unfollowed() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Survival of the Fittest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice discards [Squee, Goblin Nabob].
        alice activates an ability of [Survival of the Fittest] ( Search your library for a creature card, reveal that card, put it into your hand, then shuffle.).
        alice reveals [Wall of Roots].
        [Squee, Goblin Nabob] is returned to alice's hand from the graveyard.
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Unfollowed { card: Some(c), .. }, .. }
            if c == "Squee, Goblin Nabob"),
        "{:?}",
        r.end
    );
}

/// Inspiration from Beyond's return without its mill, for nothing.
fn gravedigging() -> CardText {
    face(
        "Gravedigging Rite",
        "Sorcery",
        "{0}",
        "Return a creature card from your graveyard to your hand.",
        &[],
    )
}

/// Two creature cards discarded to Survival of the Fittest, then
/// Gravedigging Rite, and the line naming the card it returned.
fn gravedigging_returns(returned: &str) -> Replay {
    run_with(
        &format!(
            "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Survival of the Fittest].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        alice discards [Raging Goblin].
        alice activates an ability of [Survival of the Fittest] ( Search your library for a creature card, reveal that card, put it into your hand, then shuffle.).
        alice reveals [Wall of Roots].
        alice discards [Grizzly Bears].
        alice activates an ability of [Survival of the Fittest] ( Search your library for a creature card, reveal that card, put it into your hand, then shuffle.).
        alice reveals [Wall of Roots].
        alice casts [Gravedigging Rite].
        [{returned}] is returned to alice's hand from the graveyard.
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
        ),
        &mut |n| match n {
            "Gravedigging Rite" => Some(gravedigging()),
            n => cards(n),
        },
        &[],
    )
    .1
}

/// CR 608.2d: Gravedigging Rite's untargeted "return a creature card
/// from your graveyard to your hand" is a choice among Raging Goblin and
/// Grizzly Bears made as it resolves, which the line after names: the
/// Bears, the second discarded, not the first card offered.
#[test]
fn a_card_chosen_from_a_graveyard_is_the_one_the_log_returns() {
    let r = gravedigging_returns("Grizzly Bears");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        named_in(&game, game.player(ALICE).hand(), "Grizzly Bears"),
        1
    );
    assert_eq!(
        named_in(&game, game.player(ALICE).graveyard(), "Raging Goblin"),
        1
    );
    let r = gravedigging_returns("Raging Goblin");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        named_in(&game, game.player(ALICE).hand(), "Raging Goblin"),
        1
    );
    assert_eq!(
        named_in(&game, game.player(ALICE).graveyard(), "Grizzly Bears"),
        1
    );
}

/// A line returning Llanowar Elves, which isn't among the cards the
/// choice offers, is unfollowed by name, the choice left unanswered.
#[test]
fn a_card_returned_that_the_choice_doesnt_offer_is_unfollowed() {
    let r = gravedigging_returns("Llanowar Elves");
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Unfollowed { card: Some(c), .. }, .. }
            if c == "Llanowar Elves"),
        "{:?}",
        r.end
    );
}

/// An Elf that taps for one color of mana for each enchantment, as no
/// printed Elf does: Sanctum Weaver's text.
fn elvish_weaver() -> CardText {
    CardText {
        pt: Some(chancellor_of_the_spires::model::pt(1, 1)),
        ..face(
            "Elvish Weaver",
            "Enchantment Creature — Elf",
            "{1}{G}",
            "{T}: Add X mana of any one color, where X is the number of enchantments you control.",
            &[Color::Green],
        )
    }
}

/// Wirewood Symbiote returns a permanent that the Weaver counts, itself.
/// So the Weaver would be tapped first, with its mana floating, but in
/// which color no line says: refused by name, not tapped for its first
/// color.
#[test]
fn a_counting_source_of_several_colors_tapped_before_a_return_is_refused() {
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Elvish Weaver].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Wirewood Symbiote].
        Turn 3: bob
        bob draws a card.
        bob plays [Island].
        Turn 4: alice
        alice draws a card.
        alice returns [Elvish Weaver] to its owner's hand with with [Wirewood Symbiote]'s ability.
        alice activates an ability of [Wirewood Symbiote] targeting [Wirewood Symbiote] (Untap target creature).
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ",
        &mut |n| match n {
            "Elvish Weaver" => Some(elvish_weaver()),
            n => cards(n),
        },
        &[],
    );
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Refused { card, node, .. }
            if card == "Elvish Weaver" && node.contains("of one of several colors")),
        "{stop:?}"
    );
}

/// A fetchland activated in response to a spell finds the land that
/// pays for the counterspell cast after it, with the spell still on the
/// stack.
#[test]
fn a_counterspell_is_paid_by_the_land_a_fetch_found_in_response() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Polluted Delta].
        Turn 1: bob
        bob plays [Mountain].
        bob casts [Raging Goblin].
        alice activates an ability of [Polluted Delta] ( Search your library for an Island or Swamp card, put it onto the battlefield, then shuffle.).
        alice casts [Force Spike] targeting [Raging Goblin].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "1 of the stack above what it answers resolved first (CR 608.1)"),
        "{:?}",
        r.trace
    );
}

/// With an Island already untapped, the Force Spike is cast above the
/// fetchland's ability, as first tried: nothing says it resolved first.
#[test]
fn a_counterspell_another_land_pays_for_is_cast_above_the_fetch() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob plays [Mountain].
        Turn 2: alice
        alice plays [Polluted Delta].
        Turn 2: bob
        bob casts [Raging Goblin].
        alice activates an ability of [Polluted Delta] ( Search your library for an Island or Swamp card, put it onto the battlefield, then shuffle.).
        alice casts [Force Spike] targeting [Raging Goblin].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        !r.trace.iter().any(|t| t.did.contains("resolved first")),
        "{:?}",
        r.trace
    );
}

/// A Siege of no text, which no printed card is, with a back face as a
/// Siege has, so the log names its front face.
fn siege(name: &str) -> Option<CardText> {
    match name {
        "Test Siege" | "Test Siege Back" => CardText::two_faced(
            "Test Siege // Test Siege Back".into(),
            TwoFaced::Transforming,
            CardText {
                defense: Some(4),
                loyalty: None,
                ..face("Test Siege", "Battle — Siege", "{G}", "", &[Color::Green])
            },
            CardText {
                pt: Some(pt(4, 3)),
                mana_value: 1,
                ..face(
                    "Test Siege Back",
                    "Creature — Dinosaur",
                    "",
                    "Trample",
                    &[Color::Green],
                )
            },
        ),
        n => cards(n),
    }
}

/// A Siege cast, then the line naming its protector, printed before the
/// spell resolves: the replay resolves it, and the opponent the engine
/// chose protects it (CR 310.12a). A second one cast while the first is
/// there is the one its line is of. Its own controller never protects
/// it, which the replay reports as the engine's divergence.
#[test]
fn a_sieges_protector_line_is_followed_once_it_enters() {
    let lines = |protector: &str| {
        format!(
            "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Test Siege].
        bob is protecting alice's [Test Siege].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice casts [Test Siege].
        {protector} is protecting alice's [Test Siege].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
        )
    };
    let (_, r) = run_with(&lines("bob"), &mut siege, &[]);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let protectors: Vec<_> = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|c| c.is_called("Test Siege")))
        .map(|p| p.protector)
        .collect();
    assert_eq!(protectors, vec![Some(BOB), Some(BOB)]);
    let (_, r) = run_with(&lines("alice"), &mut siege, &[]);
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Diverged(Divergence::Protector { card }), .. }
                if card == "Test Siege"
        ),
        "{:?}",
        r.end
    );
}

fn tarkir(name: &str) -> Option<CardText> {
    match name {
        "Mountain" => Some(CardText::basic(name)),
        "Invasion of Tarkir" | "Defiant Thundermaw" => CardText::two_faced(
            "Invasion of Tarkir // Defiant Thundermaw".into(),
            TwoFaced::Transforming,
            CardText {
                defense: Some(5),
                loyalty: None,
                mana_value: 2,
                ..face(
                    "Invasion of Tarkir",
                    "Battle — Siege",
                    "{1}{R}",
                    "When this Siege enters, reveal any number of Dragon cards from your hand. When you do, this Siege deals X plus 2 damage to any other target, where X is the number of cards revealed this way. (X can be 0.)",
                    &[Color::Red],
                )
            },
            CardText {
                pt: Some(pt(4, 4)),
                mana_value: 2,
                ..face(
                    "Defiant Thundermaw",
                    "Creature — Dragon",
                    "",
                    "Flying, trample\nWhenever a Dragon you control attacks, it deals 2 damage to any target.",
                    &[Color::Red],
                )
            },
        ),
        n => cards(n),
    }
}

/// CR 701.20a, 603.12: Invasion of Tarkir's enters trigger and then its
/// reflexive one, its target on its own line, as Magic Online prints them.
/// It prints no line for the Dragon cards revealed from the hand, so how
/// many were, its X, is nothing the log tells: the replay stops there by
/// name, not taking none.
#[test]
fn invasion_of_tarkirs_reveal_from_a_hidden_hand_is_a_stop() {
    let (_, r) = run_with(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice casts [Invasion of Tarkir].
        bob is protecting alice's [Invasion of Tarkir].
        alice puts a triggered ability from [Invasion of Tarkir] onto the stack (When this Siege enters, reveal any number of Dragon cards from your hand. When you do, this Siege de...).
        alice puts a triggered ability from [Invasion of Tarkir] onto the stack (When you do, this Siege deals X plus 2 damage to any other target, where X is the number of cards re...) targeting [Grizzly Bears].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ",
        &mut tarkir,
        &[],
    );
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event == "a reveal from a hand, which no line shows"
                    && card == "Invasion of Tarkir"
        ),
        "{:?}",
        r.end
    );
}

/// A draw printed for a spell under another that resolved first: the
/// shock land Archdruid's Charm put onto the battlefield asks its pay-life
/// choice, which no line shows, before Izzet Charm resolves and draws.
#[test]
fn a_draw_under_a_spell_that_asks_a_lineless_choice_is_followed() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        alice casts [Izzet Charm] choosing \"Draw 2 cards, then discard 2 cards.\".
        bob casts [Archdruid's Charm] choosing \"Search your library for a creature or land card and reveal it. Put it onto the battlefield tapped if it's a land card. Otherwise, put it into your hand. Then shuffle.\".
        bob reveals [Stomping Ground].
        alice draws two cards with [Izzet Charm].
        alice discards [Island].
        alice discards [Island].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Stomping Ground"), 1);
}

/// No line prints the colour Benevolent Bodyguard's controller chose (CR
/// 105.4): red, the colour of the Lightning Bolt it answers, is tried
/// first, and the Bolt leaves the stack with its target illegal (CR
/// 608.2b).
#[test]
fn a_color_chosen_against_a_spell_on_the_stack_is_followed() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Savannah Lions].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Benevolent Bodyguard].
        Turn 3: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting [Savannah Lions].
        bob activates an ability of [Benevolent Bodyguard] targeting [Savannah Lions] ( Target creature you control gains protection from the color of your choice until end of turn.).
        alice's [Lightning Bolt] is removed from the stack because it has no legal targets.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Savannah Lions"), 1);
    assert!(
        r.trace.iter().any(|t| t.did == "chose Red (CR 105.4)"),
        "{:?}",
        r.trace
    );
}

/// The lines up to the Bodyguard's ability, alice's Lightning Bolt at the
/// Lions under `then`, and the line after it.
fn bodyguard_against(then: &str, after: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Savannah Lions].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Benevolent Bodyguard].
        Turn 3: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting [Savannah Lions].
        {then}
        {after}
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// Dark Ritual, above the Bolt, is the first colour tried, and black
/// lets the Bolt resolve; the line that says the Bolt left with its
/// target illegal sends the replay back to red.
#[test]
fn a_color_the_lines_after_contradict_is_chosen_again() {
    let (_, r) = run(&bodyguard_against(
        "alice casts [Dark Ritual].
        bob activates an ability of [Benevolent Bodyguard] targeting [Savannah Lions] ( Target creature you control gains protection from the color of your choice until end of turn.).",
        "alice's [Lightning Bolt] is removed from the stack because it has no legal targets.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Savannah Lions"), 1);
    assert!(
        r.trace.iter().any(|t| t.did.contains("chose Red instead")),
        "{:?}",
        r.trace
    );
}

/// CR 608.2b: a line that says a spell left with its targets illegal
/// isn't followed by the spell resolving.
#[test]
fn a_spell_that_resolved_did_not_leave_for_its_targets() {
    let (g, r) = run(&bodyguard_against(
        "",
        "alice's [Lightning Bolt] is removed from the stack because it has no legal targets.",
    ));
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(matches!(stop, Stop::Unfollowed { .. }), "{stop:?}");
    assert!(
        format!("{:?}", g.entries[*entry].event).contains("RemovedForNoTargets"),
        "{:?}",
        g.entries[*entry]
    );
}

/// Two Lightning Bolts on the stack, and the top one's target protected:
/// the line that says a Bolt left with its target illegal is the top
/// one's, though the one under it resolves after.
#[test]
fn a_spell_that_left_for_its_targets_is_found_among_two_of_its_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Savannah Lions].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Benevolent Bodyguard].
        Turn 3: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting bob.
        alice casts [Lightning Bolt] targeting [Savannah Lions].
        bob activates an ability of [Benevolent Bodyguard] targeting [Savannah Lions] ( Target creature you control gains protection from the color of your choice until end of turn.).
        alice's [Lightning Bolt] is removed from the stack because it has no legal targets.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Savannah Lions"), 1);
}

/// The few logs that print the colour chosen are read: green, though
/// nothing on the stack is green.
#[test]
fn a_color_the_log_prints_is_the_one_chosen() {
    let (_, r) = run(&bodyguard_against(
        "bob activates an ability of [Benevolent Bodyguard] targeting [Savannah Lions] ( Target creature you control gains protection from the color of your choice until end of turn.).",
        "bob chooses green.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "chose Green, as the log says (CR 105.4)"),
        "{:?}",
        r.trace
    );
}

/// No line prints a mana ability: the Goblin Lackey the Bolt targets was
/// sacrificed to Skirk Prospector in response, which is how the Bolt left
/// with its target illegal.
#[test]
fn a_target_sacrificed_for_mana_unlogged_is_how_a_spell_left_for_its_targets() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Skirk Prospector].
        Turn 2: alice
        alice draws a card.
        Turn 2: bob
        bob draws a card.
        bob casts [Goblin Lackey].
        Turn 3: alice
        alice draws a card.
        alice casts [Lightning Bolt] targeting [Goblin Lackey].
        alice's [Lightning Bolt] is removed from the stack because it has no legal targets.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Goblin Lackey"), 0);
    assert_eq!(on_battlefield(&game, "Skirk Prospector"), 1);
}

/// Cruelclaw's Heist on alice's second turn, bob's hand revealed with
/// `hand` and the lines after it `after`. `gift` is how it is cast: with
/// the gift promised to bob, the lines "chose bob" and bob's draw.
fn cruelclaws_heist(gift: bool, hand: &str, after: &str) -> String {
    let cast = if gift {
        "alice chose bob for [Cruelclaw's Heist].
        alice casts [Cruelclaw's Heist] with Gift with a gift promised to bob targeting bob.
        bob draws a card with [Cruelclaw's Heist]."
    } else {
        "alice casts [Cruelclaw's Heist] targeting bob."
    };
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        {cast}
        bob reveals their hand to [Cruelclaw's Heist], containing {hand}.
        {after}
    "
    )
}

/// CR 702.174a, 702.174e, 701.13a, 118.14: the gift promised, bob draws
/// before his hand is revealed. The log lists the hand after the exile,
/// one card short, and never names the card exiled: alice casting the
/// Grizzly Bears from exile names it, paid with her Swamps, mana of any
/// type.
#[test]
fn cruelclaws_heist_s_exiled_card_is_cast_by_its_caster_with_mana_of_any_type() {
    let (_, r) = run(&cruelclaws_heist(
        true,
        "[Lightning Bolt], [Forest], [Forest], [Forest], [Forest], [Forest], [Forest]",
        "Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Grizzly Bears].
        bob has conceded from the game.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    // Cast, and on the stack as bob concedes: his card, alice's spell.
    let (card, controller) = game
        .stack()
        .iter()
        .find_map(|o| match o {
            StackObject::Spell {
                card, controller, ..
            } if game.card(*card).is_some_and(|t| t.name == "Grizzly Bears") => {
                Some((*card, *controller))
            }
            _ => None,
        })
        .expect("the Bears on the stack");
    assert_eq!((controller, game.owner(card)), (ALICE, BOB));
}

/// Without the gift, bob draws nothing: his hand of seven less the card
/// exiled is listed, and the card no line names stays hidden in exile,
/// with no permission to cast it.
#[test]
fn cruelclaws_heist_without_its_gift_exiles_the_card_its_list_leaves_out() {
    let (_, r) = run(&cruelclaws_heist(
        false,
        "[Grizzly Bears], [Forest], [Forest], [Forest], [Forest], [Forest]",
        "Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        alice has conceded from the game.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.exile().len(), 1);
    assert!(game.card(game.exile()[0]).is_none(), "never named");
    assert_eq!(game.may_play(ALICE).count(), 0);
}

/// A hand with no nonland card is listed whole: nothing is exiled. Listed
/// whole with a nonland card in it, the log says no card was exiled where
/// one had to be, and the replay stops.
#[test]
fn cruelclaws_heist_s_hand_listed_whole_exiles_nothing() {
    let (_, r) = run(&cruelclaws_heist(
        false,
        "[Forest], [Forest], [Forest], [Forest], [Forest], [Forest], [Forest]",
        "alice has conceded from the game.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(r.game.unwrap().exile().is_empty());
    let (_, r) = run(&cruelclaws_heist(
        false,
        "[Grizzly Bears], [Forest], [Forest], [Forest], [Forest], [Forest], [Forest]",
        "Turn 2: bob
        bob draws a card.
        alice has conceded from the game.",
    ));
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::LeftOut { card: None })),
        "{:?}",
        r.end
    );
}

/// Bob's hand of Forests known from Duress, the list after the Heist leaves
/// out a Forest, which a nonland card's exile can't take: the replay stops
/// naming it rather than exiling it.
#[test]
fn cruelclaws_heist_s_list_leaving_out_a_land_diverges() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Duress] targeting bob.
        bob reveals their hand to [Duress], containing [Forest], [Forest], [Forest], [Forest], [Forest], [Forest], and [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Cruelclaw's Heist] targeting bob.
        bob reveals their hand to [Cruelclaw's Heist], containing [Grizzly Bears], [Forest], [Forest], [Forest], [Forest], [Forest].
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::LeftOut {
            card: Some("Forest".into())
        })),
        "{:?}",
        r.end
    );
}

/// A gift promised for a spell with no gift is one the engine never
/// offers.
#[test]
fn a_gift_promised_for_a_spell_without_one_is_never_offered() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Duress] with a gift promised to bob targeting bob.
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::NeverOffered {
            what: "promise the gift of Duress".into()
        })),
        "{:?}",
        r.end
    );
}

/// A gift's "chose bob" line is followed only as the cast line after it
/// promises the gift to bob.
#[test]
fn a_gift_chosen_with_no_cast_promising_it_is_unfollowed() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice chose bob for [Cruelclaw's Heist].
        alice casts [Cruelclaw's Heist] targeting bob.
    ");
    assert!(
        matches!(r.end.stop(), Some(Stop::Unfollowed { event, .. }) if event == "Chooses"),
        "{:?}",
        r.end
    );
}

/// CR 608.2d: Wayward Guide-Beast's "return a land you control to its
/// owner's hand" returns the land the line after its trigger names, of
/// two its controller could choose; one they don't control is never
/// offered.
#[test]
fn a_land_an_instruction_returns_is_the_one_its_line_names() {
    let lines = "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Wayward Guide-Beast].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Forest].
        bob is being attacked by [Wayward Guide-Beast]
        alice puts triggered ability from [Wayward Guide-Beast] onto the stack (Whenever this creature deals combat damage to a player, return a land you control to its owner's han...).
        alice returns [Forest] to its owner's hand with [Wayward Guide-Beast]'s ability.
        Turn 2: bob
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 18);
    let hand: Vec<String> = game
        .player(ALICE)
        .hand()
        .iter()
        .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
        .collect();
    assert_eq!(hand, ["Forest"], "the Forest named, not the Mountain");
    let (_, r) = run(&lines.replace("alice returns [Forest]", "alice returns [Mountain]"));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let hand: Vec<String> = game
        .player(ALICE)
        .hand()
        .iter()
        .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
        .collect();
    assert_eq!(hand, ["Mountain"]);
    // A land of bob's isn't one of alice's to return: with alice's
    // Forest never played, the Forest named is only bob's.
    let (_, r) = run(&lines.replace("        alice plays [Forest].\n", ""));
    assert!(
        matches!(
            r.end.stop(),
            Some(Stop::Diverged(Divergence::NeverOffered { .. }))
        ),
        "{:?}",
        r.end
    );
}

/// Two Wayward Guide-Beasts' triggers on one combat's damage: each return
/// is the land its own line names, the second never read from the first's
/// line.
#[test]
fn two_returns_of_one_source_are_each_their_own_line_s() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Wayward Guide-Beast].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Mountain].
        alice casts [Wayward Guide-Beast].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Forest].
        bob is being attacked by [Wayward Guide-Beast] and [Wayward Guide-Beast]
        alice puts triggered ability from [Wayward Guide-Beast] onto the stack (Whenever this creature deals combat damage to a player, return a land you control to its owner's han...).
        alice puts triggered ability from [Wayward Guide-Beast] onto the stack (Whenever this creature deals combat damage to a player, return a land you control to its owner's han...).
        alice returns [Forest] to its owner's hand with [Wayward Guide-Beast]'s ability.
        alice returns [Mountain] to its owner's hand with [Wayward Guide-Beast]'s ability.
        Turn 3: bob
        alice has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let mut hand: Vec<String> = game
        .player(ALICE)
        .hand()
        .iter()
        .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
        .collect();
    hand.sort();
    assert_eq!(hand, ["Forest", "Mountain"]);
}

/// Shark Typhoon's sharks, by power and toughness.
fn sharks(game: &chancellor_of_the_spires::game::Game) -> Vec<(i32, i32)> {
    game.permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Shark Token"))
        .filter_map(|(o, _)| game.characteristics()[o].pt.map(|v| (v.power, v.toughness)))
        .collect()
}

/// The lines of alice's four land drops, then `rest` on her fourth turn.
fn four_lands_then(fourth: &str, rest: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [{fourth}].
        alice discards [Shark Typhoon].
        alice cycles [Shark Typhoon].
        alice puts a triggered ability from [Shark Typhoon] onto the stack (When you cycle this card, create an X/X blue Shark creature token with flying.).
        alice's [Shark Typhoon] creates a Shark Token.
        alice draws a card with [Shark Typhoon].
        {rest}
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    )
}

/// CR 107.3a, 107.3e: the log never prints the X Shark Typhoon's
/// "Cycling {X}{1}{U}" announces, so the replay announces the most its
/// cycler can pay, with four Islands X = 2, and its "X/X" Shark is 2/2.
#[test]
fn a_shark_typhoon_cycled_with_no_x_printed_is_cycled_for_all_the_mana() {
    let (_, r) = run(&four_lands_then("Island", ""));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(sharks(&game), vec![(2, 2)]);
    assert!(
        r.trace.iter().any(|t| t.did.contains("announced X = 2")),
        "{:?}",
        r.trace
    );
}

/// The X a later line can't follow is gone back past: with three Islands
/// and a Forest, Grizzly Bears cast after the cycling leaves room for an
/// X of 0 only, after X = 2 and X = 1 leave too little, and the 0/0
/// Shark dies (CR 704.5f).
#[test]
fn a_cycling_x_a_later_cast_cant_afford_is_gone_back_past() {
    let (_, r) = run(&four_lands_then("Forest", "alice casts [Grizzly Bears]."));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(sharks(&game), Vec::<(i32, i32)>::new());
    assert!(game
        .permanents()
        .values()
        .any(|p| game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears")));
    assert!(
        r.trace.iter().any(|t| t.did.contains("announced X = 0")),
        "{:?}",
        r.trace
    );
}

/// alice's five Plains and a cycled Decree of Justice, its trigger's
/// tokens `creates` (none printed if empty).
fn decree_with_plains(creates: &str) -> String {
    decree_for("alice", "bob", creates)
}

/// As `decree_with_plains`, the Plains and the Decree `me`'s, who plays
/// first, against `them`'s Forests.
fn decree_for(me: &str, them: &str, creates: &str) -> String {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        Turn 5: alice
        alice draws a card.
        alice plays [Plains].
        alice discards [Decree of Justice].
        alice cycles [Decree of Justice].
        alice puts a triggered ability from [Decree of Justice] onto the stack (When you cycle this card, you may pay {X}. If you do, create X 1/1 white Soldier creature tokens.).
        \u{2}
        alice draws a card with [Decree of Justice]'s ability.
        Turn 5: bob
        bob draws a card.
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ";
    // The names swapped before `creates`, which names its players as given.
    let lines = lines.replace("alice", "\u{1}").replace("bob", them);
    lines.replace('\u{1}', me).replace('\u{2}', creates)
}

fn soldiers(game: &chancellor_of_the_spires::game::Game) -> usize {
    game.permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Soldier Token"))
        .count()
}

/// CR 107.3f, 118.12: the log never prints the X paid for Decree of
/// Justice's "you may pay {X}", only the Soldiers made, so the X is the
/// one that makes as many: two, of the two Plains the cycling left.
#[test]
fn a_decree_of_justice_pays_the_x_its_soldiers_count() {
    let (_, r) = run(&decree_with_plains(
        "alice's [Decree of Justice] creates two Soldier Tokens.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(soldiers(&game), 2);
    assert!(
        r.trace.iter().any(|t| t.did.contains("paid X = 2")),
        "{:?}",
        r.trace
    );
}

/// No Soldier printed, the "may" was declined, and nothing is paid.
#[test]
fn a_decree_of_justice_with_no_soldiers_printed_is_declined() {
    let (_, r) = run(&decree_with_plains(""));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(soldiers(&game), 0);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("declined Decree of Justice")),
        "{:?}",
        r.trace
    );
}

/// More Soldiers than the mana left pays for: a divergence named for the
/// X, not an X guessed.
#[test]
fn a_decree_of_justice_making_more_soldiers_than_its_mana_pays_for_diverges() {
    let (_, r) = run(&decree_with_plains(
        "alice's [Decree of Justice] creates three Soldier Tokens.",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Unlogged { what }),
                ..
            } if what.contains("Decree of Justice")
        ),
        "{:?}",
        r.end
    );
}

/// With no draw line to resolve it at, Decree of Justice's trigger
/// resolves as the turn passes, and with no Soldier printed this turn its
/// "may pay {X}" was declined.
#[test]
fn a_decree_of_justice_resolved_by_the_turn_passing_with_no_soldiers_is_declined() {
    let lines = decree_with_plains("")
        .replace("alice draws a card with [Decree of Justice]'s ability.", "");
    let (_, r) = run(&lines);
    let game = r.game.as_ref().expect("set up");
    assert_eq!(soldiers(game), 0);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("for which no line creates tokens")),
        "{:?} {:?}",
        r.end,
        r.trace
    );
}

/// The player who cycles is the one who chooses and pays: bob's Decree of
/// Justice, bob playing first, pays bob's X.
#[test]
fn a_decree_of_justice_cycled_by_the_second_seat_pays_its_own_x() {
    let lines = decree_for(
        "bob",
        "alice",
        "bob's [Decree of Justice] creates a Soldier Token.",
    );
    let (_, r) = run(&lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(soldiers(&game), 1);
    assert!(
        r.trace.iter().any(|t| t.did.contains("paid X = 1")),
        "{:?}",
        r.trace
    );
}

/// Another player's Soldiers are not the X this player paid: alice's
/// Decree of Justice can't take bob's line, so hers is declined and the
/// line isn't followed.
#[test]
fn a_decree_of_justice_never_reads_another_players_soldiers() {
    let (_, r) = run(&decree_with_plains(
        "bob's [Decree of Justice] creates two Soldier Tokens.",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, .. },
                ..
            } if event == "Creates"
        ),
        "{:?}",
        r.end
    );
    assert_eq!(soldiers(r.game.as_ref().expect("set up")), 0);
}

/// alice's Islands and Chain of Vapor on bob's Grizzly Bears, `after`
/// the lines that follow the bounce.
fn chain_of_vapor_on_bears(after: &str) -> String {
    "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice casts [Chain of Vapor] targeting [Grizzly Bears].
        alice returns [Grizzly Bears] to its owner's hand with [Chain of Vapor].
        \u{1}
        Turn 3: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    .replace('\u{1}', after)
}

fn forests(game: &chancellor_of_the_spires::game::Game) -> usize {
    game.permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Forest"))
        .count()
}

/// The log prints neither Chain of Vapor's land sacrificed nor its "may"
/// declined: with no copy line, bob, whose Bears it bounced, kept his
/// lands.
#[test]
fn a_chain_of_vapor_with_no_copy_line_is_declined() {
    let (_, r) = run(&chain_of_vapor_on_bears(""));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(forests(&game), 2);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("declined Chain of Vapor's sacrifice")),
        "{:?}",
        r.trace
    );
}

/// "bob changes targets of [Chain of Vapor] to [Llanowar Elves].": the copy's
/// line shows bob paid a land for it, and the copy, which the engine
/// doesn't make, stops the game by name.
#[test]
fn a_chain_of_vapor_copied_sacrifices_a_land_and_refuses_the_copy() {
    let (_, r) = run(&chain_of_vapor_on_bears(
        "bob changes targets of [Chain of Vapor] to [Llanowar Elves].",
    ));
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Refused { card, node, .. }, .. }
            if card == "Chain of Vapor" && node == "CopySelf"),
        "{:?} {:?}",
        r.end,
        r.trace
    );
    let game = r.game.expect("set up");
    assert_eq!(forests(&game), 1);
    assert!(
        r.trace.iter().any(|t| t
            .did
            .contains("sacrificed Forest for Chain of Vapor's copy")),
        "{:?}",
        r.trace
    );
}

/// Only the player asked copies: alice's copy line, whose Bears weren't
/// bounced, isn't bob's sacrifice, and bob declines.
#[test]
fn a_chain_of_vapor_copy_line_of_the_other_player_is_not_the_one_asked() {
    let (_, r) = run(&chain_of_vapor_on_bears(
        "alice changes targets of [Chain of Vapor] to [Forest].",
    ));
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("declined Chain of Vapor's sacrifice")),
        "{:?} {:?}",
        r.end,
        r.trace
    );
    let game = r.game.expect("set up");
    assert_eq!(forests(&game), 2);
}

/// A copy that kept its target, the Bears already gone, is removed from
/// the stack (CR 707.10c, 608.2b): that line shows the land paid for it.
#[test]
fn a_chain_of_vapor_copy_removed_for_no_targets_shows_the_land_paid() {
    let (_, r) = run(&chain_of_vapor_on_bears(
        "bob's [Chain of Vapor] is removed from the stack because it has no legal targets.",
    ));
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Refused { node, .. }, .. } if node == "CopySelf"),
        "{:?} {:?}",
        r.end,
        r.trace
    );
    assert_eq!(forests(&r.game.expect("set up")), 1);
}

/// A copy line after a second Chain of Vapor cast is that one's, not the
/// first's: the first is declined.
#[test]
fn a_chain_of_vapor_copy_line_after_another_cast_is_not_the_first_ones() {
    let (_, r) = run(&chain_of_vapor_on_bears(
        "alice casts [Chain of Vapor] targeting [Forest].
        bob changes targets of [Chain of Vapor] to [Llanowar Elves].",
    ));
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("declined Chain of Vapor's sacrifice")),
        "{:?} {:?}",
        r.end,
        r.trace
    );
}

/// CR 106.6: Secluded Courtyard's colored mana, Human chosen, may pay for
/// Elite Vanguard and not for Savannah Lions. With a Plains beside it, the
/// first payment found for the Vanguard taps the Plains and leaves the
/// Lions nothing to pay with but the Courtyard's {C}; the replay goes back
/// and pays for the Vanguard with the Courtyard, the Plains left for the
/// Lions.
#[test]
fn a_courtyard_s_mana_pays_only_for_the_chosen_type() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Secluded Courtyard].
        alice chooses Human for [Secluded Courtyard].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Plains].
        alice casts [Elite Vanguard].
        alice casts [Savannah Lions].
        Turn 2: bob
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Elite Vanguard"), 1);
    assert_eq!(on_battlefield(&game, "Savannah Lions"), 1);
}

/// CR 608.2b: "alice's Triggered ability from Aang's Iceberg is removed
/// from the stack because it has no legal targets" names the ability by
/// its source: the Iceberg's trigger, its Memnite exiled by Swords to
/// Plowshares in response, leaves the stack without resolving.
#[test]
fn a_triggered_ability_removed_for_no_targets_is_named_by_its_source() {
    // Some logs write "Triggered Ability from".
    for ability in ["Triggered ability", "Triggered Ability"] {
        let (_, r) = run(&format!("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Plains].
        alice casts [Memnite].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Plains].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Plains].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Plains].
        alice casts [Aang's Iceberg].
        alice puts a triggered ability from [Aang's Iceberg] onto the stack (When this enchantment enters, exile up to one other target nonland permanent until this enchantment ...) targeting [Memnite].
        alice casts [Swords to Plowshares] targeting [Memnite].
        alice's {ability} from Aang's Iceberg is removed from the stack because it has no legal targets.
        Turn 4: bob
        bob plays [Island].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "));
        assert_eq!(r.end, End::Finished, "{ability}: {:?}", r.trace);
        let game = r.game.expect("set up");
        assert_eq!(on_battlefield(&game, "Memnite"), 0);
        assert_eq!(on_battlefield(&game, "Aang's Iceberg"), 1);
    }
}

/// CR 603.3, 405.2, 405.5: Kozilek, Butcher of Truth countered, its "When Kozilek
/// is put into a graveyard from anywhere" trigger goes on the stack above
/// its "When you cast this spell, draw four cards", and resolves first,
/// drawing nothing: the draw line is the cast trigger's, the one of its
/// name under it.
#[test]
fn a_draw_line_passes_over_a_trigger_of_its_name_that_draws_nothing() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        Turn 4: bob
        bob plays [Island].
        Turn 5: alice
        alice plays [Forest].
        Turn 5: bob
        bob plays [Island].
        Turn 6: alice
        alice plays [Forest].
        Turn 6: bob
        bob plays [Island].
        Turn 7: alice
        alice plays [Forest].
        Turn 7: bob
        bob plays [Island].
        Turn 8: alice
        alice plays [Forest].
        Turn 8: bob
        bob plays [Island].
        Turn 9: alice
        alice plays [Forest].
        Turn 9: bob
        bob plays [Island].
        Turn 10: alice
        alice plays [Forest].
        Turn 10: bob
        bob plays [Island].
        Turn 11: alice
        alice plays [Forest].
        alice casts [Kozilek, Butcher of Truth].
        alice puts triggered ability from [Kozilek, Butcher of Truth] onto the stack (When you cast this spell, draw four cards.).
        bob casts [Mana Leak] targeting [Kozilek, Butcher of Truth].
        bob counters [Kozilek, Butcher of Truth] with [Mana Leak].
        alice puts triggered ability from [Kozilek, Butcher of Truth] onto the stack (When Kozilek is put into a graveyard from anywhere, its owner shuffles their graveyard into their library.).
        alice draws four cards with [Kozilek, Butcher of Truth].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.player(ALICE).graveyard().is_empty());
}

/// The same with the cast trigger's draw already printed: a second draw
/// line has only the shuffle trigger of its name to be, which draws
/// nothing, and the replay stops at it as a draw it can't follow.
#[test]
fn a_draw_line_with_only_a_trigger_that_draws_nothing_diverges() {
    let (g, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        Turn 4: bob
        bob plays [Island].
        Turn 5: alice
        alice plays [Forest].
        Turn 5: bob
        bob plays [Island].
        Turn 6: alice
        alice plays [Forest].
        Turn 6: bob
        bob plays [Island].
        Turn 7: alice
        alice plays [Forest].
        Turn 7: bob
        bob plays [Island].
        Turn 8: alice
        alice plays [Forest].
        Turn 8: bob
        bob plays [Island].
        Turn 9: alice
        alice plays [Forest].
        Turn 9: bob
        bob plays [Island].
        Turn 10: alice
        alice plays [Forest].
        Turn 10: bob
        bob plays [Island].
        Turn 11: alice
        alice plays [Forest].
        alice casts [Kozilek, Butcher of Truth].
        alice puts triggered ability from [Kozilek, Butcher of Truth] onto the stack (When you cast this spell, draw four cards.).
        alice draws four cards with [Kozilek, Butcher of Truth].
        bob casts [Mana Leak] targeting [Kozilek, Butcher of Truth].
        bob counters [Kozilek, Butcher of Truth] with [Mana Leak].
        alice puts triggered ability from [Kozilek, Butcher of Truth] onto the stack (When Kozilek is put into a graveyard from anywhere, its owner shuffles their graveyard into their library.).
        alice draws four cards with [Kozilek, Butcher of Truth].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(
        g.entries[*entry].text,
        "alice draws four cards with [Kozilek, Butcher of Truth]."
    );
    assert!(*entry > 40, "the second draw line, {entry}");
    assert!(matches!(stop, Stop::Diverged(Divergence::Draw)), "{stop:?}");
}

/// CR 118.12: Genesis's "you may pay {2}{G}. If you do, return target
/// creature card from your graveyard to your hand", discarded to hand
/// size: unpaid while its controller has too few lands, then paid, which
/// the log shows only by the return, reached by going back from declining
/// to paying.
#[test]
fn a_paid_genesis_returns_its_target() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice discards [Genesis].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice puts triggered ability from [Genesis] onto the stack targeting [Genesis] (At the beginning of your upkeep, if this creature is in your graveyard, you may pay {2G}. If you do, ret...).
        alice plays [Forest].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice puts triggered ability from [Genesis] onto the stack targeting [Genesis] (At the beginning of your upkeep, if this creature is in your graveyard, you may pay {2G}. If you do, ret...).
        alice plays [Forest].
        Turn 4: bob
        bob plays [Island].
        Turn 5: alice
        alice puts triggered ability from [Genesis] onto the stack targeting [Genesis] (At the beginning of your upkeep, if this creature is in your graveyard, you may pay {2G}. If you do, ret...).
        alice plays [Forest].
        Turn 5: bob
        bob plays [Island].
        Turn 6: alice
        alice puts triggered ability from [Genesis] onto the stack targeting [Genesis] (At the beginning of your upkeep, if this creature is in your graveyard, you may pay {2G}. If you do, ret...).
        alice returns [Genesis] to its owner's hand with [Genesis]'s ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.player(ALICE).graveyard().is_empty());
    assert_eq!(
        game.permanents().values().filter(|p| !p.tapped).count(),
        5,
        "three Forests tapped for {{2}}{{G}}, bob's five Islands not"
    );
}

/// Genesis's return, priced in life as Seymour Flux's draw is.
fn blood_genesis() -> CardText {
    CardText {
        pt: Some(pt(4, 4)),
        ..face(
            "Test Blood Genesis",
            "Creature — Avatar",
            "{4}{G}",
            "At the beginning of your upkeep, if this creature is in your graveyard, you may pay 2 life. If you do, return target creature card from your graveyard to your hand.",
            &[Color::Green],
        )
    }
}

/// CR 118.12, 119.4: Test Blood Genesis's "you may pay 2 life. If you do,
/// return target creature card from your graveyard to your hand", discarded to hand
/// size: declined in the upkeep no line follows up, then paid where the
/// log shows the return, reached by going back from declining to paying.
#[test]
fn a_may_pay_life_is_declined_until_a_line_shows_it_paid() {
    let (_, r) = run_with(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice discards [Test Blood Genesis].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice puts triggered ability from [Test Blood Genesis] onto the stack targeting [Test Blood Genesis] (At the beginning of your upkeep, if this creature is in your graveyard, you may pay 2 life. If you do, ret...).
        alice plays [Forest].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice puts triggered ability from [Test Blood Genesis] onto the stack targeting [Test Blood Genesis] (At the beginning of your upkeep, if this creature is in your graveyard, you may pay 2 life. If you do, ret...).
        alice returns [Test Blood Genesis] to its owner's hand with [Test Blood Genesis]'s ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ",
        &mut |n| match n {
            "Test Blood Genesis" => Some(blood_genesis()),
            n => cards(n),
        },
        &[],
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let did = |s: &str| r.trace.iter().filter(|t| t.did.contains(s)).count();
    assert_eq!(
        did("didn't pay 2 life for Test Blood Genesis"),
        1,
        "{:#?}",
        r.trace
    );
    assert_eq!(
        did("paid 2 life for Test Blood Genesis"),
        1,
        "{:#?}",
        r.trace
    );
    let game = r.game.expect("set up");
    assert!(game.player(ALICE).graveyard().is_empty());
    assert_eq!(game.player(ALICE).life(), 18);
}

/// Ashling, Rekindled's transform priced in life, onto Ashling, Rimebound,
/// the back face the engine refuses.
fn bloodied_ashling() -> CardText {
    let rimebound = ashling().face(Side::Back).expect("two faces");
    CardText::two_faced(
        "Test Bloodied Ashling // Ashling, Rimebound".into(),
        TwoFaced::Transforming,
        CardText {
            pt: Some(pt(1, 3)),
            ..face(
                "Test Bloodied Ashling",
                "Legendary Creature — Elemental Sorcerer",
                "{1}{R}",
                "At the beginning of your first main phase, you may pay 1 life. If you do, transform this creature.",
                &[Color::Red],
            )
        },
        rimebound,
    )
    .unwrap()
}

/// CR 505.1a, 118.12: Test Bloodied Ashling's "you may pay 1 life. If you
/// do, transform this creature." with no line saying it transformed is
/// declined: paying would turn up a back face the engine refuses, which is
/// no way to go back to, never the payment called illegal.
#[test]
fn a_may_pay_life_whose_payment_the_engine_refuses_is_declined() {
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Test Bloodied Ashling].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice puts a triggered ability from [Test Bloodied Ashling] onto the stack (At the beginning of your first main phase, you may pay 1 life. If you do, transform this creature.).
        alice plays [Mountain].
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Test Bloodied Ashling" | "Test Bloodied Ashling // Ashling, Rimebound" => {
                Some(bloodied_ashling())
            }
            n => cards(n),
        },
        &[],
    );
    assert_eq!(r.end.stop().map(Stop::kind), None, "{:?}", r.end);
    assert!(
        r.trace.iter().any(|t| t
            .did
            .contains("didn't pay 1 life for Test Bloodied Ashling")),
        "{:#?}",
        r.trace
    );
}

/// CR 405.2, 405.5: a second Outcaster Trailblazer entering, the first's
/// draw trigger goes on the stack under the second's "add one mana of any
/// color", which resolves first, asking a colour the log never prints.
/// The draw line is the trigger under it, followed once that colour is
/// chosen.
#[test]
fn a_draw_line_passes_over_a_trigger_of_its_name_that_asks_a_choice() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Outcaster Trailblazer].
        alice puts triggered ability from [Outcaster Trailblazer] onto the stack (When this creature enters, add one mana of any color.).
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        alice casts [Outcaster Trailblazer].
        alice puts triggered ability from [Outcaster Trailblazer] onto the stack (Whenever another creature you control with power 4 or greater enters, draw a card.).
        alice puts triggered ability from [Outcaster Trailblazer] onto the stack (When this creature enters, add one mana of any color.).
        alice draws a card with [Outcaster Trailblazer].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.stack().is_empty(), "{:?}", game.stack());
}

/// CR 118.12a: Darigaaz's Caldera's "When this land enters, sacrifice it
/// unless you return a non-Lair land you control to its owner's hand." is
/// paid with the land the log's next "is returned to" line names, and
/// with none, the Caldera is sacrificed.
#[test]
fn darigaazs_caldera_returns_the_land_the_log_names_or_is_sacrificed() {
    let trigger = "puts triggered ability from [Darigaaz's Caldera] onto the stack \
        (When Darigaaz's Caldera enters, sacrifice it unless you return a non-Lair land you control to its ...).";
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Darigaaz's Caldera].
        alice {trigger}
        [Swamp] is returned to alice's hand from the battlefield.
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Swamp].
        Turn 3: bob
        bob plays [Forest].
        Turn 4: alice
        alice plays [Darigaaz's Caldera].
        alice {trigger}
        Turn 4: bob
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Darigaaz's Caldera"), 1);
    assert_eq!(on_battlefield(&game, "Swamp"), 1);
    let graveyard: Vec<String> = game
        .player(ALICE)
        .graveyard()
        .iter()
        .map(|c| game.card(*c).unwrap().name.clone())
        .collect();
    assert_eq!(graveyard, ["Darigaaz's Caldera"]);
}

/// Going back is for the furthest way's stop too: Bob's Wooded Foothills
/// finds a Mountain first, and Grizzly Bears off it and an Island can't be
/// paid for. Going back, the latest choice is Alice's Squee "may", which
/// no line shows declined; declined, the line returning Squee can't be
/// followed. That stop is no reason to choose the search again, but the
/// Bears still are, so the replay goes back to it, finds a Forest, and
/// the rest follows.
#[test]
fn a_later_choice_failing_earlier_still_goes_back_to_the_search() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Wooded Foothills].
        bob activates an ability of [Wooded Foothills] ( Search your library for a Mountain or Forest card, put it onto the battlefield, then shuffle.).
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Survival of the Fittest].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice discards [Squee, Goblin Nabob].
        alice activates an ability of [Survival of the Fittest] ( Search your library for a creature card, reveal that card, put it into your hand, then shuffle.).
        alice reveals [Wall of Roots].
        Turn 3: bob
        bob draws a card.
        bob plays [Island].
        Turn 4: alice
        alice puts triggered ability from [Squee, Goblin Nabob] onto the stack (At the beginning of your upkeep, you may return Squee, Goblin Nabob from your graveyard to your hand.).
        [Squee, Goblin Nabob] is returned to alice's hand from the graveyard.
        alice draws a card.
        alice plays [Forest].
        Turn 4: bob
        bob draws a card.
        bob casts [Grizzly Bears].
        Turn 5: alice
        alice draws a card.
        alice plays [Forest].
        Turn 5: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Raging Goblin].
        Turn 6: alice
        alice draws a card.
        alice plays [Forest].
        Turn 6: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Raging Goblin].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("chose again: found Forest")),
        "{:#?}",
        r.trace
    );
}

/// CR 702.27a, 601.2h: "discards [Island]." and "discards [Plains]." before
/// "casts [Forbid] with buyback" are its buyback's cost, paid as it is
/// cast, and Forbid comes back to alice's hand as it resolves: the next
/// turn she casts it again, now without buyback, and it stays in her
/// graveyard.
#[test]
fn a_cast_with_buyback_pays_the_discards_before_it_and_returns_to_hand() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        alice discards [Island].
        alice discards [Plains].
        alice casts [Forbid] with buyback targeting [Grizzly Bears].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        alice casts [Forbid] targeting [Grizzly Bears].
        Turn 5: alice
        alice draws a card.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let names = |p: PlayerId| -> Vec<String> {
        game.player(p)
            .graveyard()
            .iter()
            .map(|c| game.card(*c).expect("named").name.clone())
            .collect()
    };
    assert_eq!(names(ALICE), ["Island", "Plains", "Forbid"]);
    assert_eq!(names(BOB), ["Grizzly Bears", "Grizzly Bears"]);
}

/// CR 601.2b, 107.3a, 702.27a: "casts [Fanning the Flames] with buyback
/// targeting bob.(X is 1.)" announces its buyback, then its X, and pays
/// {3} more for it: six Mountains. Back in alice's hand, it is cast again
/// with seven, X 5 and no buyback, and stays in the graveyard.
#[test]
fn a_cast_with_buyback_and_x_announces_both() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        Turn 5: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 5: bob
        bob draws a card.
        bob plays [Forest].
        Turn 6: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Fanning the Flames] with buyback targeting bob.(X is 1.)
        Turn 6: bob
        bob draws a card.
        bob plays [Forest].
        Turn 7: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Fanning the Flames] targeting bob.(X is 5.)
        Turn 7: bob
        bob draws a card.
        bob plays [Forest].
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 20 - 1 - 5);
    let fanning = game
        .player(ALICE)
        .graveyard()
        .iter()
        .filter(|c| {
            game.card(**c)
                .is_some_and(|t| t.name == "Fanning the Flames")
        })
        .count();
    assert_eq!(fanning, 1);
}

/// An ability the engine carries and never offers, an embalm for an {X}
/// (CR 702.128a), is refused by name as the log activates it, not searched
/// for over earlier choices; one it runs, Fanatic of Rhonas's mana
/// ability, isn't refused.
#[test]
fn an_ability_never_offered_is_refused_by_name() {
    let hound = CardText {
        name: "Embalmed Hound".into(),
        type_line: "Creature — Dog".into(),
        mana_cost: "{W}".into(),
        oracle: Oracle::OneFace("Embalm {X}{W}".into()),
        mana_value: 1,
        colors: vec![Color::White],
        pt: Some(pt(1, 1)),
        defense: None,
        loyalty: None,
        identity: vec![Color::White],
    };
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Plains].
        alice activates an ability of [Embalmed Hound] (Embalm {XW})
    ",
        &mut |n| {
            if n == "Embalmed Hound" {
                Some(hound.clone())
            } else {
                cards(n)
            }
        },
        &[],
    );
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("refused: keyword embalm".to_string())
    );
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        alice activates an ability of [Fanatic of Rhonas] ( Add {G}{G}{G}{G}.)
    ");
    // No Fanatic on the battlefield to tap: the line is one the replay
    // follows no further, by its kind.
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("unfollowed: Activates of a card not on the battlefield".to_string())
    );
}

/// Alice's Deduce on her second turn, its investigate lines `investigates`.
fn deduce_with(investigates: &str) -> String {
    deduce_then(investigates, "")
}

/// As `deduce_with`, with `later` after bob's second turn.
fn deduce_then(investigates: &str, later: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Deduce].
        alice draws a card with [Deduce].
        {investigates}
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        {later}
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    )
}

/// CR 701.16a: "alice investigates." is the Clue the next line creates,
/// and Deduce's "Draw a card. Investigate." is followed to the end with
/// one Clue Token on the battlefield.
#[test]
fn deduce_s_investigate_is_followed_as_the_clue_it_creates() {
    let (_, r) = run(&deduce_with(
        "alice investigates.\n        alice's [Deduce] creates a Clue Token.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let clues = game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|t| t.name == "Clue Token"))
        .count();
    assert_eq!(clues, 1);
}

/// An investigate with no Clue line after it is a line the replay can't
/// match to the engine's Clue: it stops there, by name.
#[test]
fn an_investigate_with_no_clue_line_is_unfollowed() {
    let (_, r) = run(&deduce_with("alice investigates."));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, card: None },
                ..
            } if event == "Investigates"
        ),
        "{:?}",
        r.end
    );
}

/// CR 111.3, 111.10f: a token's ability is activated by the name the log
/// gives it, its text the engine's: the Clue Deduce made is sacrificed on
/// alice's third turn and draws her a card.
#[test]
fn a_clue_token_s_ability_is_activated_by_its_log_name() {
    let (_, r) = run(&deduce_then(
        "alice investigates.\n        alice's [Deduce] creates a Clue Token.",
        "Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice activates an ability of [Clue Token] ( Draw a card.).
        alice draws a card with [Clue Token]'s ability.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(!game
        .permanents()
        .values()
        .any(|p| game.card(p.card).is_some_and(|t| t.name == "Clue Token")));
}

/// A token's ability activated where the engine has no token of that name
/// stops by name, never read as some card's: a Food beside Deduce's Clue.
#[test]
fn a_token_s_ability_with_no_such_token_is_unfollowed() {
    let (_, r) = run(&deduce_then(
        "alice investigates.\n        alice's [Deduce] creates a Clue Token.",
        "Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice activates an ability of [Food Token] ( You gain 3 life.).",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, card: Some(card) },
                ..
            } if event == "Activates of a card not on the battlefield" && card == "Food Token"
        ),
        "{:?}",
        r.end
    );
}

/// Alice's Mental Note on her second turn, its mill line `mills`.
fn mental_note(mills: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Mental Note].
        {mills}
        alice draws a card with [Mental Note].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    )
}

/// CR 701.17a: Mental Note's "Mill two cards." puts the top two of
/// alice's library into her graveyard, the line naming them, and the
/// game goes on to the end with both there beside the Mental Note cast.
#[test]
fn mental_note_s_mill_names_the_cards_milled() {
    let (_, r) = run(&mental_note("alice mills [Island] and [Counterspell]."));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let alice = game.players()[0].graveyard().clone();
    let named = |n: &str| {
        alice
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == n))
            .count()
    };
    assert_eq!(
        (named("Island"), named("Counterspell"), named("Mental Note")),
        (1, 1, 1)
    ); // Named as they were milled, neither was ever presumed to have no
       // ability in the graveyard.
    assert_eq!(r.presumed, 0);
}

/// A mill line naming fewer cards than the engine milled diverges: the
/// engine's second card is one no line shows.
#[test]
fn a_mill_line_naming_fewer_cards_than_milled_diverges() {
    let (_, r) = run(&mental_note("alice mills [Island]."));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Milled { card: None }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// A mill line naming more cards than the engine milled diverges.
#[test]
fn a_mill_line_naming_more_cards_than_milled_diverges() {
    let (_, r) = run(&mental_note(
        "alice mills [Island], [Counterspell], and [Island].",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Milled { card: None }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// Squee's "you may return this card from your graveyard to your hand"
/// works in a graveyard, where it was hidden for the rest of the step that
/// milled it: naming it so is refused by name, not taken as having had no
/// ability there.
#[test]
fn a_milled_card_that_works_in_a_graveyard_is_refused() {
    let (_, r) = run(&mental_note(
        "alice mills [Squee, Goblin Nabob] and [Island].",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Refused { card, node, .. },
                ..
            } if card == "Squee, Goblin Nabob"
                && node == "a card presumed to have no ability in a graveyard"
        ),
        "{:?}",
        r.end
    );
}

/// Mental Note mills its caster's library: a line saying the other player
/// milled those cards diverges.
#[test]
fn a_mill_line_naming_another_player_diverges() {
    let (_, r) = run(&mental_note("bob mills [Island] and [Counterspell]."));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Milled { .. }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// CR 601.2c: Gaea's Blessing's "Target player shuffles up to three target
/// cards from their graveyard into their library." aimed at bob and two
/// cards named Wall of Blossoms, with one in alice's graveyard too: both of
/// bob's are taken, his own and not the same one twice.
#[test]
fn gaeas_blessing_aims_at_two_cards_of_one_name_in_the_graveyard_of_the_player_targeted() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Mental Note].
        alice mills [Wall of Blossoms] and [Island].
        alice draws a card with [Mental Note].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Mental Note].
        bob mills [Wall of Blossoms] and [Wall of Blossoms].
        bob draws a card with [Mental Note].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Gaea's Blessing] targeting bob, [Wall of Blossoms], and [Wall of Blossoms].
        bob draws a card with [Gaea's Blessing].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let walls = |p: usize| {
        game.players()[p]
            .graveyard()
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Wall of Blossoms"))
            .count()
    };
    assert_eq!((walls(0), walls(1)), (1, 0));
}

/// CR 701.23a: Ramosian Sergeant's "Search your library for a Rebel
/// permanent card with mana value 2 or less" found a card, and no line
/// after names one that could be it: the replay has no name for the
/// hidden card, and stops at the Sergeant by name rather than diverge.
#[test]
fn a_search_finding_a_card_no_line_names_stops_by_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Ramosian Sergeant].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Plains].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Plains].
        Turn 3: bob
        bob plays [Forest].
        Turn 4: alice
        alice plays [Plains].
        alice activates an ability of [Ramosian Sergeant] ( Search your library for a Rebel permanent card with mana value 2 or less, put it onto the battlef...).
        Turn 4: bob
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event == "a card found by a search that no line names"
                    && card == "Ramosian Sergeant"
        ),
        "{:?}",
        r.end
    );
}

/// The same search, and a later line shows alice activating Mind Stone,
/// which no line casts: a permanent from somewhere the log doesn't show,
/// which the search may have found. The engine says it can't, so the stop
/// is the engine disagreeing with the log, not a card no line names.
#[test]
fn a_search_refusing_a_permanent_later_lines_show_unexplained_diverges() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Ramosian Sergeant].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Plains].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Plains].
        Turn 3: bob
        bob plays [Forest].
        Turn 4: alice
        alice plays [Plains].
        alice activates an ability of [Ramosian Sergeant] ( Search your library for a Rebel permanent card with mana value 2 or less, put it onto the battlef...).
        Turn 4: bob
        bob plays [Forest].
        Turn 5: alice
        alice activates an ability of [Mind Stone] ( Draw a card.).
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Unfound),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// CR 601.2h, 107.3a: "exiles [Dark Ritual] and [Dark Ritual] with with
/// [Skeletal Scrying]'s ability." before "casts [Skeletal Scrying]. (X is
/// 2)." is its additional cost, "As an additional cost to cast this spell,
/// exile X cards from your graveyard.", paid beside its mana cost: both
/// Rituals are exiled and the cast follows.
#[test]
fn a_card_exiled_with_a_spell_before_its_cast_pays_its_additional_cost() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Dark Ritual].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Dark Ritual].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        alice exiles [Dark Ritual] and [Dark Ritual] with with [Skeletal Scrying]'s ability.
        alice casts [Skeletal Scrying]. (X is 2).
        alice draws two cards with [Skeletal Scrying].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        game.exile()
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == "Dark Ritual"))
            .count(),
        2
    );
}

/// CR 107.3a, 702.34a: "exiles [Opt] and [Opt]
/// with with [Flash of Insight]'s ability." before "casts [Flash of
/// Insight] from the graveyard. (X is 2)." is its flashback cost, "{1}{U},
/// Exile X blue cards from your graveyard.": the X is announced, both
/// Opts are exiled and the cast follows, Flash of Insight exiled as it
/// resolves.
#[test]
fn cards_exiled_with_a_spell_before_its_flashback_pay_its_x() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Opt].
        alice scrys 1 (1 top, 0 bottom).
        alice draws a card with [Opt].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Opt].
        alice scrys 1 (1 top, 0 bottom).
        alice draws a card with [Opt].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Flash of Insight]. (X is 1).
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        alice exiles [Opt] and [Opt] with with [Flash of Insight]'s ability.
        alice casts [Flash of Insight] from the graveyard. (X is 2).
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let exiled = |name: &str| {
        game.exile()
            .iter()
            .filter(|c| game.card(**c).is_some_and(|t| t.name == name))
            .count()
    };
    assert_eq!(exiled("Opt"), 2);
    assert_eq!(exiled("Flash of Insight"), 1);
}

/// Coffin Purge's flashback, "Flashback {B}", exiles nothing as its
/// cost: an "exiles [Opt] with with [Coffin Purge]'s ability." line before
/// its cast "from the graveyard" is no cost of it, so it stops as itself,
/// never passed as one.
#[test]
fn an_exile_line_before_a_flashback_that_exiles_nothing_is_no_cost() {
    let (g, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice exiles [Opt] with with [Coffin Purge]'s ability.
        alice casts [Coffin Purge] from the graveyard.
        Turn 1: bob
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    let End::Stopped { entry, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert_eq!(
        g.entries[*entry].text, "alice exiles [Opt] with with [Coffin Purge]'s ability.",
        "{:?}",
        r.end
    );
}

/// CR 702.34a, 701.26a: Battle Screech's "Flashback—Tap three untapped
/// white creatures you control." never says which it tapped; the Elite
/// Vanguard a later line of the turn attacks with is left untapped, the
/// Savannah Lions and the two Birds tapped, at the first try.
#[test]
fn a_cost_taps_first_what_no_later_line_of_the_turn_names() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Savannah Lions].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Elite Vanguard].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Battle Screech].
        alice's [Battle Screech] creates two Bird Tokens.
        alice casts [Battle Screech] from the graveyard.
        alice's [Battle Screech] creates two Bird Tokens.
        bob is being attacked by [Elite Vanguard]
        Turn 4: bob
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let tapped: Vec<&str> = r
        .trace
        .iter()
        .filter(|t| t.did.starts_with("tapped ") || t.did.contains(" instead"))
        .map(|t| t.did.as_str())
        .collect();
    assert_eq!(
        tapped,
        ["tapped Savannah Lions and Bird Token and Bird Token to pay (CR 701.26a)"],
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 18);
}

/// A game where alice's Fateful Absence destroys bob's Grizzly Bears, and
/// the log says under whose control the Clue is.
fn fateful_absence(under: &str, investigates: bool) -> Replay {
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice casts [Fateful Absence] targeting [Grizzly Bears].
        bob investigates.
        bob's [Fateful Absence] creates a Clue Token under {under}'s control.
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    );
    let lines = if investigates {
        lines
    } else {
        lines.replace("bob investigates.\n", "")
    };
    run(&lines).1
}

/// CR 701.16a, 111.2: Fateful Absence's "Its controller investigates."
/// follows "bob investigates." and the line after it, which names the
/// spell as bob's and the Clue as under bob's control: the engine's Clue
/// is bob's.
#[test]
fn an_investigate_by_a_targets_controller_follows_its_clue_line() {
    let r = fateful_absence("bob", true);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// A token the log creates "under alice's control" that the engine made
/// under bob's diverges, rather than pass as created; with the
/// investigate line before it, that line doesn't follow either.
#[test]
fn a_token_under_another_players_control_diverges() {
    let r = fateful_absence("alice", true);
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("unfollowed: Investigates".to_string()),
        "{:?}",
        r.end
    );
    let r = fateful_absence("alice", false);
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("diverged: TokenController".to_string()),
        "{:?}",
        r.end
    );
}

/// The newest Clue is the one a creation line names: alice's own Clue
/// from bob's Fateful Absence doesn't stand in for the one alice's second
/// Fateful Absence made for bob, which a line says is under alice's
/// control.
#[test]
fn an_earlier_token_doesnt_stand_in_for_one_under_another_players_control() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Savannah Lions].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice casts [Fateful Absence] targeting [Grizzly Bears].
        bob investigates.
        bob's [Fateful Absence] creates a Clue Token under bob's control.
        Turn 3: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Grizzly Bears].
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        Turn 4: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Fateful Absence] targeting [Savannah Lions].
        alice investigates.
        alice's [Fateful Absence] creates a Clue Token under alice's control.
        Turn 5: alice
        alice draws a card.
        alice casts [Fateful Absence] targeting [Grizzly Bears].
        alice's [Fateful Absence] creates a Clue Token under alice's control.
        Turn 5: bob
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(stop.kind(), "diverged: TokenController", "{:?}", r.end);
    assert!(*entry > 30, "the last creation line: {entry}");
}

/// "casts [Skeletal Scrying]. (X is 1)." with no line naming the card its
/// cost exiled: which card left the graveyard is one later lines may read,
/// so the replay stops by name rather than take the first.
#[test]
fn a_spells_graveyard_card_the_log_never_names_stops_by_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Dark Ritual].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Skeletal Scrying]. (X is 1).
        alice draws a card with [Skeletal Scrying].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event == "a cost's cards the log never names"
                    && card == "Skeletal Scrying"
        ),
        "{:?}",
        r.end
    );
}

/// "casts [Skeletal Scrying]. (X is 0)." with no exile line: its cost
/// exiles no card, which needs no naming (CR 107.3a).
#[test]
fn a_spells_cost_of_no_cards_needs_no_line() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Skeletal Scrying]. (X is 0).
        Turn 1: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// CR 601.2d: "casts [Pyrokinesis] targeting [Grizzly Bears] for 4.": one
/// target takes it all, no division asked.
#[test]
fn pyrokinesis_at_one_target_deals_it_all() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        bob exiles [Pyrokinesis] with with [Pyrokinesis]'s ability.
        bob casts [Pyrokinesis] targeting [Grizzly Bears] for 4.
        Turn 3: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(on_battlefield(&r.game.expect("set up"), "Grizzly Bears"), 0);
}

/// Alice's Leyline of Hope, begun on the battlefield, then `lines` from
/// her first turn on.
fn with_leyline_of_hope(lines: &str) -> (log::Game, Replay) {
    run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        alice puts [Leyline of Hope] onto the battlefield.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        {lines}
        "
    ))
}

/// CR 614.1a, 616.1: the line that says alice applied Leyline of Hope's
/// "If you would gain life, you gain that much life plus 1 instead." comes
/// as Chaplain's Blessing resolves, which nothing else logs: it is
/// followed once the engine has applied it, 5 life and 1 more.
#[test]
fn a_replacement_the_log_shows_applied_is_the_engines() {
    let (_, r) = with_leyline_of_hope(
        "
        alice casts [Chaplain's Blessing].
        alice applies replacement effect from [Leyline of Hope].
        Turn 1: bob
        bob draws a card.
        alice has conceded from the game.
        ",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(ALICE).life(), 26);
    assert_eq!(game.replaced().len(), 1);
}

/// The engine reads Leyline of Hope's replacement, so the log showing it
/// applied where the engine never applied it is a divergence: with no
/// life gained; by bob, who isn't the player gaining (CR 616.1); and a
/// second time for one gain (CR 614.5).
#[test]
fn a_replacement_the_engine_never_applied_diverges() {
    for lines in [
        "alice applies replacement effect from [Leyline of Hope].
         Turn 1: bob",
        "alice casts [Chaplain's Blessing].
         bob applies replacement effect from [Leyline of Hope].
         Turn 1: bob",
        "alice casts [Chaplain's Blessing].
         alice applies replacement effect from [Leyline of Hope].
         alice applies replacement effect from [Leyline of Hope].
         Turn 1: bob",
    ] {
        let (g, r) = with_leyline_of_hope(lines);
        let End::Stopped { entry, stop } = &r.end else {
            panic!("{lines}: {:?}", r.trace)
        };
        assert!(
            g.entries[*entry]
                .text
                .contains("applies replacement effect"),
            "{lines}: {:?}",
            g.entries[*entry]
        );
        assert_eq!(
            *stop,
            Stop::Diverged(Divergence::Unreplaced {
                card: "Leyline of Hope".into()
            }),
            "{lines}"
        );
    }
}

/// A replacement effect of a card whose text the engine has no
/// replacement in is a line it doesn't follow, named: a Plains, and
/// Leyline of Sanctity, whose "You have hexproof." the engine reads of
/// its controller but which replaces nothing.
#[test]
fn a_replacement_the_engine_doesnt_read_is_unfollowed() {
    let (g, r) = with_leyline_of_hope(
        "
        alice applies replacement effect from [Plains].
        Turn 1: bob
        ",
    );
    let End::Stopped { entry, .. } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(
        g.entries[*entry].text,
        "alice applies replacement effect from [Plains]."
    );
    assert_eq!(r.game.as_ref().unwrap().turn(), 1, "stopped before passing");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Unfollowed {
            event: "AppliesReplacement".into(),
            card: Some("Plains".into())
        }),
        "{:?}",
        r.trace
    );
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        bob puts [Leyline of Sanctity] onto the battlefield.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        bob applies replacement effect from [Leyline of Sanctity].
        Turn 1: bob
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Unfollowed {
            event: "AppliesReplacement".into(),
            card: Some("Leyline of Sanctity".into())
        }),
        "{:?}",
        r.trace
    );
}

/// Two Leylines of Hope each apply to Chaplain's Blessing's gain (CR
/// 614.1a), and a log that shows replacements showing only one has an
/// application it never shows: the next turn's line stops there.
#[test]
fn a_replacement_the_log_never_shows_diverges() {
    let (g, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        alice puts [Leyline of Hope] onto the battlefield.
        alice puts [Leyline of Hope] onto the battlefield.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Chaplain's Blessing].
        alice applies replacement effect from [Leyline of Hope].
        Turn 1: bob
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "Turn 1: bob");
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::UnloggedReplacement {
            card: "Leyline of Hope".into()
        })
    );
}

/// A creature with lifelink, made up.
fn lifelinker() -> CardText {
    CardText {
        pt: Some(pt(2, 2)),
        ..face(
            "Lifelink Bear",
            "Creature — Bear",
            "{W}",
            "Lifelink",
            &[Color::White],
        )
    }
}

/// CR 702.15b, 510.2, 614.1a: the line after an attack that says Leyline
/// of Hope applied is its combat damage's life gain, which no line logs:
/// the replay passes bob's declaration of no blockers to combat damage
/// for it, 2 and 1 more.
#[test]
fn a_replacement_of_combat_damage_passes_to_it() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        alice puts [Leyline of Hope] onto the battlefield.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Lifelink Bear].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        bob casts [Memnite].
        Turn 2: alice
        alice draws a card.
        bob is being attacked by [Lifelink Bear]
        alice applies replacement effect from [Leyline of Hope].
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
    ";
    let (_, r) = run_with(
        lines,
        &mut |n| match n {
            "Lifelink Bear" => Some(lifelinker()),
            n => cards(n),
        },
        &[],
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(ALICE).life(), 23);
    assert_eq!(game.player(BOB).life(), 18);
}

/// A replacement of a card the engine refuses stops at that refusal, by
/// name: Golgari Grave-Troll, discarded to hand size, whose dredge is
/// applied as its owner would draw.
#[test]
fn a_replacement_of_a_refused_card_stops_at_its_refusal() {
    let (g, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob discards [Golgari Grave-Troll].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob applies replacement effect from [Golgari Grave-Troll].
    ");
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(
        g.entries[*entry].text,
        "bob applies replacement effect from [Golgari Grave-Troll]."
    );
    assert!(
        matches!(stop, Stop::Refused { card, node, .. }
            if card == "Golgari Grave-Troll" && node == "keyword dredge"),
        "{stop:?}"
    );
}

/// CR 608.1, 601.2f: a spell cast while others are on the stack may have
/// been cast once only the top of it resolved. Bob's Cunning Nightbonder,
/// cast in response to alice's Grizzly Bears, resolves to make the Ambush
/// Viper cast next cost {G}, and the Bears stays on the stack for the
/// Counterspell cast at it after: five lands pay for all three only so.
#[test]
fn a_spell_is_cast_once_only_the_top_of_the_stack_resolved() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        Turn 4: bob
        bob plays [Island].
        Turn 5: alice
        alice plays [Forest].
        Turn 5: bob
        bob plays [Forest].
        Turn 6: alice
        alice casts [Grizzly Bears].
        bob casts [Cunning Nightbonder].
        bob casts [Ambush Viper].
        bob casts [Counterspell] targeting [Grizzly Bears].
        bob counters [Grizzly Bears] with [Counterspell].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Cunning Nightbonder"), 1);
    // The Viper, under the Counterspell, never shown resolving.
    assert!(game.stack().iter().any(|o| matches!(
        o,
        chancellor_of_the_spires::game::StackObject::Spell { card, .. }
            if game.card(*card).is_some_and(|c| c.name == "Ambush Viper")
    )));
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
}

/// Tranquilize's three stun counters on bob's Grizzly Bears, and `then`
/// in bob's next turn, after its first line.
fn stunned_bears(then: &str) -> (log::Game, Replay) {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Island].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice casts [Tranquilize] targeting [Grizzly Bears].
        Turn 3: bob
        {then}
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ))
}

/// CR 122.1d: in bob's untap step a stun counter comes off his tapped
/// Grizzly Bears instead of it untapping, the line the log prints for it.
#[test]
fn a_stun_counter_removed_in_the_untap_step_is_followed() {
    let (_, r) = stunned_bears(
        "bob applies replacement effect from [Grizzly Bears].
        bob removes a stun counter from [Grizzly Bears].
        bob draws a card.",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let (id, bears) = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears"))
        .unwrap();
    assert!(bears.tapped);
    assert_eq!(game.counters_on(*id, &Counter::Stun), 2);
}

/// CR 122.1d: one stun counter comes off in an untap step, so a log
/// removing a second in the same turn is one the engine can't follow.
#[test]
fn a_stun_counter_the_engine_didnt_remove_is_unfollowed() {
    let (g, r) = stunned_bears(
        "bob removes a stun counter from [Grizzly Bears].
        bob removes a stun counter from [Grizzly Bears].
        bob draws a card.",
    );
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(
        g.entries[*entry].text,
        "bob removes a stun counter from [Grizzly Bears]."
    );
    assert!(
        matches!(stop, Stop::Unfollowed { card: Some(card), .. } if card == "Grizzly Bears"),
        "{stop:?}"
    );
    assert_eq!(
        g.entries[..*entry]
            .iter()
            .filter(|e| e.text.contains("stun"))
            .count(),
        1,
        "the second one"
    );
}

/// CR 122.1d: Burst of Energy's "Untap target permanent." on the stunned
/// Bears takes a second counter off once it resolves, which the log shows
/// before alice's pass that resolves it.
#[test]
fn a_stun_counter_an_untap_spell_removes_is_followed_once_it_resolves() {
    let (_, r) = stunned_bears(
        "bob applies replacement effect from [Grizzly Bears].
        bob removes a stun counter from [Grizzly Bears].
        bob draws a card.
        bob casts [Burst of Energy] targeting [Grizzly Bears].
        bob applies replacement effect from [Grizzly Bears].
        bob removes a stun counter from [Grizzly Bears].",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let (id, bears) = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears"))
        .unwrap();
    assert!(bears.tapped);
    assert_eq!(game.counters_on(*id, &Counter::Stun), 1);
}

/// CR 122.1d: the engine takes a stun counter off the Bears in bob's
/// untap step, and a log that never shows it diverges at the next turn.
#[test]
fn a_stun_counter_the_log_never_shows_removed_diverges() {
    let (g, r) = stunned_bears(
        "bob draws a card.
        Turn 4: alice
        alice draws a card.",
    );
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(g.entries[*entry].text, "Turn 4: alice");
    assert_eq!(
        *stop,
        Stop::Diverged(Divergence::UnloggedReplacement {
            card: "Grizzly Bears".into()
        })
    );
}

/// Alice's Gust Walker, cast on her second turn, attacking on her third,
/// `then` the lines after the attack, and her fourth turn's draw.
fn gust_walker_attacks(then: &str) -> (log::Game, Replay) {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Plains].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Gust Walker].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        bob is being attacked by [Gust Walker]
        {then}
        Turn 3: bob
        bob draws a card.
        bob plays [Island].
        Turn 4: alice
        alice draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    ))
}

/// CR 701.43d, 607.2h: Gust Walker's "When you do, it gets +1/+1 and
/// gains flying until end of turn" put on the stack after the attack is
/// its exert, so it stays tapped through alice's next untap step (CR
/// 701.43a).
#[test]
fn a_when_you_do_after_an_attack_is_an_exert() {
    let (_, r) = gust_walker_attacks(
        "alice puts triggered ability from [Gust Walker] onto the stack (When you do, it gets +1/+1 and gains flying until end of turn.).",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("exerted Gust Walker")),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    let (_, walker) = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|c| c.name == "Gust Walker"))
        .unwrap();
    assert!(walker.tapped, "exerted");
}

/// CR 508.1g: with no "when you do" shown, Gust Walker wasn't exerted,
/// and untaps in alice's next untap step.
#[test]
fn an_attack_with_no_when_you_do_exerts_nothing() {
    let (_, r) = gust_walker_attacks("");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace.iter().any(|t| t.did == "exerted none"),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    let (_, walker) = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|c| c.name == "Gust Walker"))
        .unwrap();
    assert!(!walker.tapped);
}

/// alice's second turn: four Dark Rituals off her Swamp and Underworld
/// Breach off her Mountain and the Rituals' mana, then `then`.
fn breach_lines(then: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Dark Ritual].
        alice casts [Dark Ritual].
        alice casts [Dark Ritual].
        alice casts [Dark Ritual].
        alice casts [Underworld Breach].
        {then}
        bob has conceded from the game.
    "
    )
}

/// CR 702.138a, 601.2h: "casts [Dark Ritual] from the graveyard for its
/// escape cost." is the escape Underworld Breach grants, the line before
/// naming the three other cards its cost exiled.
#[test]
fn a_card_cast_for_the_escape_underworld_breach_grants_replays() {
    let (_, r) = run(&breach_lines(
        "alice exiles [Dark Ritual], [Dark Ritual], and [Dark Ritual] with with [Dark Ritual].
        alice casts [Dark Ritual] from the graveyard for its escape cost.",
    ));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    let p = game.active();
    let ritual = |c: &CardId| game.card(*c).is_some_and(|t| t.name == "Dark Ritual");
    assert_eq!(game.exile().iter().filter(|c| ritual(c)).count(), 3);
    assert!(game
        .stack()
        .iter()
        .any(|o| matches!(o, StackObject::Spell { card, .. } if ritual(card))));
    assert!(!game.player(p).graveyard().iter().any(ritual));
}

/// With no Underworld Breach, a card cast "for its escape cost" is no
/// grant's: never offered, so the replay stops, not casting it otherwise.
#[test]
fn a_card_cast_for_escape_with_no_grant_stops() {
    let (_, r) = run(&breach_lines("").replace(
        "alice casts [Underworld Breach].",
        "alice exiles [Dark Ritual], [Dark Ritual], and [Dark Ritual] with with [Dark Ritual].
        alice casts [Dark Ritual] from the graveyard for its escape cost.",
    ));
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Diverged(Divergence::NeverOffered { .. })),
        "{stop:?}"
    );
}

/// Two Underworld Breaches each grant the escape a line uses: which one
/// is a choice the log never shows, so the replay stops by name.
#[test]
fn a_card_cast_for_escape_by_one_of_two_grants_stops() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Dark Ritual].
        alice casts [Dark Ritual].
        alice casts [Dark Ritual].
        alice casts [Dark Ritual].
        alice casts [Underworld Breach].
        alice casts [Underworld Breach].
        alice exiles [Dark Ritual], [Dark Ritual], and [Dark Ritual] with with [Dark Ritual].
        alice casts [Dark Ritual] from the graveyard for its escape cost.
        bob has conceded from the game.
    ");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, .. }
            if event == "Casts from the graveyard by one of several grants of escape"),
        "{stop:?}"
    );
}

/// alice's second turn: a Swamp and an Island, `ritual` Dark Rituals off
/// the Swamp, then Brain Freeze targeting bob and its storm trigger, and
/// bob concedes.
fn brain_freeze_lines(rituals: usize) -> String {
    let cast = "alice casts [Dark Ritual].\n".repeat(rituals);
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        {cast}
        alice casts [Brain Freeze] targeting bob.
        alice puts a triggered ability from [Brain Freeze] onto the stack (Storm).
        bob has conceded from the game.
    "
    )
}

/// CR 702.40a: "puts a triggered ability from [Brain Freeze] onto the
/// stack (Storm)." is its storm trigger, put on the stack as it is cast,
/// and the game runs to the end.
#[test]
fn a_storm_trigger_line_replays() {
    let (_, r) = run(&brain_freeze_lines(0));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.stack().iter().any(|o| matches!(o,
        StackObject::Trigger { source, .. }
            if game.card(*source).is_some_and(|t| t.name == "Brain Freeze"))));
}

/// CR 702.40a, 707.10: a storm trigger that would copy the spell, Dark
/// Ritual cast before it, stops the replay by name as it resolves.
#[test]
fn a_storm_trigger_that_copies_stops_as_it_resolves() {
    let lines = brain_freeze_lines(1).replace(
        "bob has conceded from the game.",
        "bob mills [Island], [Island], and [Island].\n        bob has conceded from the game.",
    );
    let (_, r) = run(&lines);
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Refused { card, node, .. } if card == "Brain Freeze" && node == "Storm"),
        "{stop:?}"
    );
}

const CIRCLE: &str = "activates an ability of [Circle of Protection: Red] ( The next time a red source of your choice would deal damage to you this turn, prevent that damage...).";

/// alice's Circle of Protection: Red and Grizzly Bears against bob's Jackal
/// Pup and Mogg Fanatic, then bob's third turn: `lines`, and alice
/// concedes.
fn circle(lines: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Jackal Pup].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Circle of Protection: Red].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Mogg Fanatic].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 3: bob
        bob draws a card.
        {lines}
        Turn 4: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
        "
    )
}

/// CR 609.7a, 615.6: alice chooses the attacking Jackal Pup as the
/// Circle's ability resolves, and its 2 damage to her is prevented, as the
/// log's line says. The shield was the Pup's alone and is used up: Mogg
/// Fanatic's 1 damage after it is dealt.
#[test]
fn circle_of_protection_red_prevents_the_next_damage_from_the_source_chosen() {
    let (_, r) = run(&circle(&format!(
        "alice is being attacked by [Jackal Pup]
        alice {CIRCLE}
        alice chooses [Jackal Pup] as a damage source.
        2 damage caused by [Jackal Pup] to alice is prevented.
        bob activates an ability of [Mogg Fanatic] targeting alice ( Mogg Fanatic deals 1 damage to any target.)."
    )));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).life(), 19);
    assert_eq!(game.prevented().len(), 1);
}

/// CR 609.7a: the Circle's choice is of a red source; alice's green
/// Grizzly Bears isn't one, so the line naming it diverges.
#[test]
fn circle_of_protection_red_cant_choose_a_source_of_another_colour() {
    let (_, r) = run(&circle(&format!(
        "alice is being attacked by [Jackal Pup]
        alice {CIRCLE}
        alice chooses [Grizzly Bears] as a damage source."
    )));
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Diverged(Divergence::DamageSource { card }), .. }
                if card == "Grizzly Bears"
        ),
        "{:?}",
        r.end
    );
}

/// CR 609.7a: a spell on the stack is a source the Circle may choose,
/// which the engine refuses by name. The Circle's ability was activated in
/// response, as only the Bolt still on the stack explains the choice.
#[test]
fn circle_of_protection_red_choosing_a_spell_is_refused() {
    let (_, r) = run(&circle(&format!(
        "bob plays [Mountain].
        bob casts [Lightning Bolt] targeting alice.
        alice {CIRCLE}
        alice chooses [Lightning Bolt] as a damage source."
    )));
    let End::Stopped {
        stop: Stop::Refused { node, .. },
        ..
    } = &r.end
    else {
        panic!("{:?}", r.end)
    };
    assert_eq!(node, "a damage source off the battlefield");
}

/// CR 609.7b, 615.9: the shield rechecks its source as the damage would
/// be dealt. The Jackal Pup alice chose, turned blue by Cerulean Wisps
/// before combat damage, is no red source then, and its damage is dealt.
#[test]
fn circle_of_protection_red_lets_through_a_source_no_longer_red() {
    let (_, r) = run(&circle(&format!(
        "alice is being attacked by [Jackal Pup]
        alice {CIRCLE}
        alice chooses [Jackal Pup] as a damage source.
        alice casts [Cerulean Wisps] targeting [Jackal Pup]."
    ))
    .replace(
        "alice plays [Forest].\n        alice casts [Grizzly Bears].",
        "alice plays [Island].",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).life(), 18);
    assert!(game.prevented().is_empty());
}

/// CR 609.7a, 615.6, 702.4b: the shield on bob's double-striking Fireborn
/// Knight prevents its first-strike damage and is used up by it, so its
/// regular damage is dealt.
#[test]
fn circle_of_protection_red_s_shield_is_used_up_by_the_damage_it_prevents() {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Circle of Protection: Red].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 4: alice
        alice draws a card.
        Turn 4: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Fireborn Knight].
        Turn 5: alice
        alice draws a card.
        Turn 5: bob
        bob draws a card.
        alice is being attacked by [Fireborn Knight]
        alice {CIRCLE}
        alice chooses [Fireborn Knight] as a damage source.
        2 damage caused by [Fireborn Knight] to alice is prevented.
        Turn 6: alice
        alice draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
        "
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).life(), 18);
    assert_eq!(game.prevented().len(), 1);
}

/// CR 615.6: a line of damage prevented that the engine never prevented
/// diverges: alice's Circle shields her from the Jackal Pup, not from Mogg
/// Fanatic, whose damage is dealt.
#[test]
fn damage_the_log_shows_prevented_that_the_engine_dealt_diverges() {
    let (_, r) = run(&circle(&format!(
        "alice is being attacked by [Jackal Pup]
        alice {CIRCLE}
        alice chooses [Jackal Pup] as a damage source.
        2 damage caused by [Jackal Pup] to alice is prevented.
        bob activates an ability of [Mogg Fanatic] targeting alice ( Mogg Fanatic deals 1 damage to any target.).
        1 damage caused by [Mogg Fanatic] to alice is prevented."
    )));
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Diverged(Divergence::Unprevented { card }), .. }
                if card == "Mogg Fanatic"
        ),
        "{:?}",
        r.end
    );
}

/// CR 615.6: Maze of Ith's "Prevent all combat damage that would be dealt
/// to and dealt by it this turn" stops the attacking Jackal Pup's damage to
/// alice, which the log's line shows prevented.
#[test]
fn combat_damage_a_shield_prevents_is_the_damage_the_log_shows_prevented() {
    let (_, r) = run(&circle(
        "alice is being attacked by [Jackal Pup]
        alice activates an ability of [Maze of Ith] targeting [Jackal Pup] ( Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt by it this turn.).
        2 damage caused by [Jackal Pup] to alice is prevented.",
    )
    .replace("alice plays [Forest].\n        alice casts [Grizzly Bears].", "alice plays [Maze of Ith]."));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).life(), 20);
    assert_eq!(game.prevented().len(), 1);
}

/// CR 609.7a: the shield is only the chosen source's damage to alice: Mogg
/// Fanatic, chosen, deals its damage to bob all the same.
#[test]
fn circle_of_protection_red_shields_only_its_controller() {
    let (_, r) = run(&circle(&format!(
        "alice {CIRCLE}
        alice chooses [Mogg Fanatic] as a damage source.
        bob activates an ability of [Mogg Fanatic] targeting bob ( Mogg Fanatic deals 1 damage to any target.)."
    )));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 19);
    assert!(game.prevented().is_empty());
}

/// CR 609.7a: with no red source anywhere there is nothing to choose,
/// and the log prints no choice.
#[test]
fn circle_of_protection_red_with_no_red_source_chooses_nothing() {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Circle of Protection: Red].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice {CIRCLE}
        Turn 3: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
        "
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
}

/// CR 616.1e: Solitary Confinement prevents all damage to alice, and her
/// Circle's shield would prevent the Jackal Pup's too. Which applies, and
/// so whether the shield is used up, is hers to choose, which the engine
/// refuses by name.
#[test]
fn a_next_damage_shield_beside_another_prevention_is_refused() {
    let trigger = "puts triggered ability from [Solitary Confinement] onto the stack \
        (At the beginning of your upkeep, sacrifice Solitary Confinement unless you discard a card.).";
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob plays [Mountain].
        bob casts [Jackal Pup].
        Turn 2: alice
        alice plays [Plains].
        alice casts [Circle of Protection: Red].
        Turn 2: bob
        bob plays [Mountain].
        Turn 3: alice
        alice plays [Plains].
        Turn 3: bob
        bob plays [Mountain].
        Turn 4: alice
        alice plays [Plains].
        alice casts [Solitary Confinement].
        Turn 4: bob
        alice is being attacked by [Jackal Pup]
        alice {CIRCLE}
        alice chooses [Jackal Pup] as a damage source.
        2 damage caused by [Jackal Pup] to alice is prevented.
        Turn 5: alice
        alice {trigger}
        alice discards [Plains].
        alice skips their draw step.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    let End::Stopped {
        stop: Stop::Refused { node, .. },
        ..
    } = &r.end
    else {
        panic!("{:?}", r.end)
    };
    assert_eq!(node, "a next-damage shield beside another prevention");
}

/// alice's Grizzly Bears against bob's Mogg Fanatic and Jackal Pup, then
/// alice's Swords to Plowshares at the Pup, which bob's Misdirection,
/// cast by exiling a Counterspell, changes the target of; then `lines`.
fn misdirected(lines: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Mogg Fanatic].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Jackal Pup].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Swords to Plowshares] targeting [Jackal Pup].
        bob exiles [Counterspell] with with [Misdirection]'s ability.
        bob casts [Misdirection] targeting [Swords to Plowshares].
        {lines}
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
        "
    )
}

/// CR 115.7a: no line says what Misdirection changed the Swords' target
/// to. Of the creatures it can be, alice's Grizzly Bears comes first, but
/// the Bears attacking later shows it wasn't, so the replay goes back to
/// Mogg Fanatic, bob's own other creature.
#[test]
fn misdirection_s_new_target_is_the_one_later_lines_explain() {
    let (_, r) = run(&misdirected(
        "Turn 3: bob
        bob draws a card.
        Turn 4: alice
        alice draws a card.
        bob is being attacked by [Grizzly Bears]",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 1);
    assert_eq!(on_battlefield(&game, "Mogg Fanatic"), 0);
    assert_eq!(on_battlefield(&game, "Jackal Pup"), 1);
    assert!(
        r.trace.iter().any(|t| t.did.contains("instead")),
        "{:?}",
        r.trace
    );
}

/// CR 115.7a: with no other target legal for the Swords, its target is
/// unchanged: alice has no creature, bob's Mogg Fanatic is gone, and the
/// Jackal Pup is exiled.
#[test]
fn misdirection_with_no_other_legal_target_leaves_it_unchanged() {
    let lines = misdirected("Turn 3: bob\n        bob draws a card.")
        .replace("        alice casts [Grizzly Bears].\n", "")
        .replace(
            "        bob casts [Mogg Fanatic].\n",
            "        bob casts [Mogg Fanatic].\n        bob activates an ability of [Mogg Fanatic] targeting alice ( Mogg Fanatic deals 1 damage to any target.).\n",
        );
    let (_, r) = run(&lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Jackal Pup"), 0);
    assert!(game
        .exile()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Jackal Pup")));
}

/// CR 608.2n, 115.7a: Misdirection is on the stack while it resolves, so
/// Red Elemental Blast's "Counter target blue spell" can be changed to it,
/// the only other blue spell; it then leaves the stack, the Blast is
/// removed for its target, as the log says, and the Counterspell counters
/// the Bears.
#[test]
fn misdirection_can_make_a_spell_target_misdirection_itself() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Grizzly Bears].
        bob casts [Counterspell] targeting [Grizzly Bears].
        alice casts [Red Elemental Blast] targeting [Counterspell].
        Chosen mode: Counter target blue spell.
        bob exiles [Misdirection] with with [Misdirection]'s ability.
        bob casts [Misdirection] targeting [Red Elemental Blast].
        alice's [Red Elemental Blast] is removed from the stack because it has no legal targets.
        Turn 3: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
    assert!(game
        .player(ALICE)
        .graveyard()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Grizzly Bears")));
}

/// Misdirection's "target spell with a single target": a creature spell
/// targets nothing, so it isn't one.
#[test]
fn misdirection_cant_target_a_spell_with_no_target() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        bob exiles [Counterspell] with with [Misdirection]'s ability.
        bob casts [Misdirection] targeting [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Diverged(Divergence::NeverOffered { what }), .. }
                if what == "cast Misdirection"
        ),
        "{:?}",
        r.end
    );
}

const PHOENIX_DIES: &str = "puts a triggered ability from [Lamplight Phoenix] onto the stack (When this creature dies, you may exile it and collect evidence 4. If you do, return this card to the...).";

/// alice's Lightning Bolts at bob, `bolts` of them before her fourth turn's
/// Lamplight Phoenix, and bob's Bolt cast at it. The log ends there, the
/// Bolt on the stack, for a test to go on by hand.
fn phoenix_bolted(fourth_turn_bolts: usize) -> chancellor_of_the_spires::game::Game {
    phoenix_bolted_then(fourth_turn_bolts, "Mountain", "")
}

/// As `phoenix_bolted`, bob's fourth land `land`, and `then` after his
/// Bolt.
fn phoenix_bolted_then(
    fourth_turn_bolts: usize,
    land: &str,
    then: &str,
) -> chancellor_of_the_spires::game::Game {
    let more = "alice casts [Lightning Bolt] targeting bob.\n".repeat(fourth_turn_bolts);
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        alice casts [Lightning Bolt] targeting bob.
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Lightning Bolt] targeting bob.
        alice casts [Lightning Bolt] targeting bob.
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        {more}
        alice casts [Lamplight Phoenix].
        Turn 4: bob
        bob draws a card.
        bob plays [{land}].
        bob casts [Lightning Bolt] targeting [Lamplight Phoenix].
        {then}
        "
    ));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    r.game.expect("set up")
}

/// Pass until the top of the stack has resolved and something waits on a
/// choice other than priority, or the stack is empty.
fn pass_to_a_choice(game: &mut chancellor_of_the_spires::game::Game) -> Decision {
    for _ in 0..20 {
        match game.decision() {
            Decision::Priority { .. } if !game.stack().is_empty() => {
                game.step(Answer::Act(Action::Pass)).unwrap();
            }
            d => return d,
        }
    }
    panic!("the stack never settled")
}

fn names(game: &chancellor_of_the_spires::game::Game, cards: &[CardId]) -> Vec<String> {
    cards
        .iter()
        .map(|c| game.card(*c).unwrap().name.clone())
        .collect()
}

/// CR 701.59a, 400.7e, 110.2a: Lamplight Phoenix dies with four Lightning
/// Bolts in alice's graveyard. She may exile it and collect evidence 4;
/// the Bolts' mana values must reach 4, each card once, and the Phoenix,
/// exiled first, isn't among them. Four Bolts do, and the Phoenix returns
/// tapped under her control, the Bolts exiled.
#[test]
fn lamplight_phoenix_collects_evidence_and_returns_tapped() {
    let mut game = phoenix_bolted(1);
    let d = pass_to_a_choice(&mut game);
    assert!(matches!(d, Decision::May { player: ALICE, .. }), "{d:?}");
    let phoenix = game
        .player(ALICE)
        .graveyard()
        .iter()
        .copied()
        .find(|c| game.card(*c).unwrap().name == "Lamplight Phoenix")
        .expect("in the graveyard");
    game.step(Answer::May(true)).unwrap();
    let Decision::CollectEvidence {
        player,
        n,
        known,
        hidden,
        ..
    } = game.decision()
    else {
        panic!("{:?}", game.decision())
    };
    assert_eq!((player, n, hidden), (ALICE, 4, 0));
    let bolts: Vec<CardId> = known.iter().map(|(c, _)| *c).collect();
    assert_eq!(names(&game, &bolts), ["Lightning Bolt"; 4]);
    assert!(known.iter().all(|(_, mv)| *mv == 1));
    assert!(game.exile().contains(&phoenix));
    for wrong in [
        bolts[..3].to_vec(),
        vec![bolts[0], bolts[0], bolts[1], bolts[2]],
        vec![phoenix, bolts[0]],
    ] {
        assert!(
            game.step(Answer::Choose(wrong.clone())).is_err(),
            "{wrong:?}"
        );
    }
    game.step(Answer::Choose(bolts.clone())).unwrap();
    assert!(game.player(ALICE).graveyard().is_empty());
    assert!(bolts.iter().all(|b| game.exile().contains(b)));
    let (id, perm) = game
        .permanents()
        .iter()
        .find(|(_, p)| p.card == phoenix)
        .expect("returned");
    assert!(perm.tapped);
    assert_eq!(game.characteristics()[id].controller, ALICE);
}

/// CR 701.59b, and Lamplight Phoenix's ruling that it can't pay for its
/// own return: with three Bolts in alice's graveyard, the Phoenix's own 3
/// would make 6, but it is exiled first, so she can't collect evidence 4
/// and isn't offered the "may". It stays in the graveyard.
#[test]
fn lamplight_phoenix_cant_pay_for_itself() {
    let mut game = phoenix_bolted(0);
    let d = pass_to_a_choice(&mut game);
    assert!(
        matches!(d, Decision::Priority { .. }) && game.stack().is_empty(),
        "{d:?}"
    );
    assert_eq!(on_battlefield(&game, "Lamplight Phoenix"), 0);
    assert_eq!(
        names(
            &game,
            &game
                .player(ALICE)
                .graveyard()
                .iter()
                .copied()
                .collect::<Vec<_>>()
        )
        .iter()
        .filter(|n| *n == "Lamplight Phoenix")
        .count(),
        1
    );
    assert!(game.exile().is_empty());
}

/// CR 701.59a: the log never names the cards collecting evidence exiled.
/// Deep Analysis alone reaches 4 and is tried first; alice's flashback of
/// it after diverges, and the replay goes back to the other way, a
/// Lightning Bolt and the Lamplight Phoenix she discarded, which leaves it
/// to be cast.
#[test]
fn evidence_the_log_never_names_is_a_way_back() {
    let (_, r) = run(&format!(
        "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Mountain].
        Turn 1: alice
        alice draws a card.
        alice discards [Deep Analysis].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice discards [Lamplight Phoenix].
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice discards [Lightning Bolt].
        Turn 4: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 5: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 5: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 6: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 6: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Lamplight Phoenix].
        Turn 7: bob
        bob draws a card.
        bob casts [Lightning Bolt] targeting [Lamplight Phoenix].
        alice {PHOENIX_DIES}
        Turn 7: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Deep Analysis] with Flashback{{1U}}, Pay 3 life from the graveyard targeting alice.
        alice draws a card with [Deep Analysis].
        alice draws a card with [Deep Analysis].
        bob has conceded from the game.
        "
    ));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(on_battlefield(&game, "Lamplight Phoenix"), 1);
    let mut exiled = names(&game, &game.exile().iter().copied().collect::<Vec<_>>());
    exiled.sort();
    assert_eq!(
        exiled,
        ["Deep Analysis", "Lamplight Phoenix", "Lightning Bolt"]
    );
    // Bob plays first, so alice is the second seat.
    assert_eq!(game.player(BOB).life(), 17, "{:#?}", r.trace);
}

const ALTAR: &str = "activates an ability of [Altar of Dementia] (Target player mills cards equal to the sacrificed creature's power.) targeting bob.";

/// alice's Altar of Dementia and Grizzly Bears, then `lines` on her third
/// turn, and bob concedes.
fn altar(lines: &str) -> Replay {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Altar of Dementia].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        {lines}
        bob has conceded from the game.
        "
    ));
    r
}

/// CR 602.2b, 601.2h, 608.2h: Altar of Dementia's cost sacrifices
/// Grizzly Bears, and bob mills as many cards as its power as it last
/// existed, 2.
#[test]
fn altar_of_dementia_mills_the_sacrificed_creatures_power() {
    let r = altar(&format!("alice {ALTAR}\nbob mills [Island] and [Island]."));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
    assert_eq!(game.player(BOB).graveyard().len(), 2);
}

/// A mill of other than the sacrificed creature's power is no reading of
/// the log: three cards milled for a 2-power Bears diverges.
#[test]
fn altar_of_dementia_mills_no_more_than_that_power() {
    let r = altar(&format!(
        "alice {ALTAR}\nbob mills [Island], [Island], and [Island]."
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(_),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// CR 400.7e, 609.3: bob's Cremate exiles the Lamplight Phoenix from
/// alice's graveyard in response to its trigger. "You may exile it" can't
/// be done, so she isn't offered it, though her four Bolts could pay; it
/// stays in exile, the Bolts in her graveyard.
#[test]
fn lamplight_phoenix_gone_from_the_graveyard_isnt_offered() {
    let mut game = phoenix_bolted_then(1, "Swamp", "");
    // The Bolt resolves and the Phoenix's trigger goes on the stack.
    for _ in 0..10 {
        if matches!(game.stack().back(), Some(StackObject::Trigger { .. })) {
            break;
        }
        game.step(Answer::Act(Action::Pass)).unwrap();
    }
    let phoenix = *game.player(ALICE).graveyard().last().expect("died");
    assert_eq!(game.card(phoenix).unwrap().name, "Lamplight Phoenix");
    while !matches!(game.decision(), Decision::Priority { player: BOB, .. }) {
        game.step(Answer::Act(Action::Pass)).unwrap();
    }
    let hidden = game
        .player(BOB)
        .hand()
        .iter()
        .copied()
        .find(|c| game.card(*c).is_none())
        .expect("a hidden card");
    game.reveal(hidden, cards("Cremate").unwrap()).unwrap();
    let mut d = game.step(Answer::Act(Action::Cast(hidden))).unwrap();
    assert!(matches!(d, Decision::Targets { .. }), "{d:?}");
    d = game
        .step(Answer::Targets(vec![
            chancellor_of_the_spires::game::Target::Card(phoenix),
        ]))
        .unwrap();
    while let Decision::Pay { actions, .. } = d {
        let pay = *actions
            .iter()
            .find(|a| matches!(a, chancellor_of_the_spires::game::Payment::Spend(_)))
            .or_else(|| {
                actions
                    .iter()
                    .find(|a| matches!(a, chancellor_of_the_spires::game::Payment::Mana(_)))
            })
            .expect("a way to pay");
        d = game.step(Answer::Pay(pay)).unwrap();
    }
    let d = pass_to_a_choice(&mut game);
    assert!(
        matches!(d, Decision::Priority { .. }) && game.stack().is_empty(),
        "{d:?}"
    );
    assert_eq!(on_battlefield(&game, "Lamplight Phoenix"), 0);
    assert!(game.exile().contains(&phoenix));
    assert_eq!(game.player(ALICE).graveyard().len(), 4);
}

/// CR 701.21a, 602.2b: Dust Bowl's "{3}, {T}, Sacrifice a land: Destroy
/// target nonbasic land.", whose sacrifice the log never names. Each land
/// alice has then is named later as a permanent, Stone Rain's Island and
/// Plains and Wasteland's Dust Bowl, and the Mishra's Factory last, when
/// she has played another: the one a later line names last is sacrificed
/// first, the Factory, and the replay needs no way back. In the order the
/// lands entered, the Plains would go first, and Stone Rain on it would
/// stop the line.
#[test]
fn a_cost_sacrifices_first_the_land_a_later_line_names_last() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Karplusan Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mishra's Factory].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 4: alice
        alice draws a card.
        alice plays [Dust Bowl].
        alice activates an ability of [Dust Bowl] targeting [Karplusan Forest] ( Destroy target nonbasic land.).
        Turn 4: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Stone Rain] targeting [Island].
        Turn 5: alice
        alice draws a card.
        alice plays [Island].
        Turn 5: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Stone Rain] targeting [Plains].
        Turn 6: alice
        alice draws a card.
        Turn 6: bob
        bob draws a card.
        bob plays [Wasteland].
        bob activates an ability of [Wasteland] targeting [Dust Bowl] ( Destroy target nonbasic land.).
        Turn 7: alice
        alice draws a card.
        alice plays [Mishra's Factory].
        alice activates an ability of [Mishra's Factory] ( Mishra's Factory becomes a 2/2 Assembly-Worker artifact creature until end of turn. It's still a ...).
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("sacrificed Mishra's Factory to pay")),
        "{:?}",
        r.trace
    );
    assert!(
        !r.trace.iter().any(|t| t.did.contains("instead")),
        "{:?}",
        r.trace
    );
}

/// CR 701.21a, 305.1: Dust Bowl's sacrifice again, where alice's Plains is
/// named later only by playing another Plains, a card from her hand, and
/// her Dust Bowl and Mishra's Factory as the permanents they are, the
/// Factory activated and the Dust Bowl a Wasteland's target. The Plains is
/// sacrificed first, with no way back needed: counting the play, it would
/// be named soonest and go last.
#[test]
fn a_cost_sacrifices_first_a_land_only_a_play_names_later() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mishra's Factory].
        Turn 1: bob
        bob draws a card.
        bob plays [Karplusan Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 4: alice
        alice draws a card.
        alice plays [Dust Bowl].
        alice activates an ability of [Dust Bowl] targeting [Karplusan Forest] ( Destroy target nonbasic land.).
        Turn 4: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 5: alice
        alice draws a card.
        alice plays [Plains].
        Turn 5: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 6: alice
        alice draws a card.
        alice activates an ability of [Mishra's Factory] ( Mishra's Factory becomes a 2/2 Assembly-Worker artifact creature until end of turn. It's still a ...).
        Turn 6: bob
        bob draws a card.
        bob plays [Wasteland].
        bob activates an ability of [Wasteland] targeting [Dust Bowl] ( Destroy target nonbasic land.).
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("sacrificed Plains to pay")),
        "{:?}",
        r.trace
    );
    assert!(
        !r.trace.iter().any(|t| t.did.contains("instead")),
        "{:?}",
        r.trace
    );
}

/// CR 118.9: "alice casts [Snuff Out] by paying 4 life targeting [Raging
/// Goblin]." is its alternative cost, "If you control a Swamp, you may pay
/// 4 life rather than pay this spell's mana cost.": 4 life and no mana,
/// with her one Swamp untapped, the spell on the stack as bob concedes.
#[test]
fn snuff_out_cast_by_paying_4_life_is_its_alternative_cost() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Raging Goblin].
        Turn 2: alice
        alice draws a card.
        alice casts [Snuff Out] by paying 4 life targeting [Raging Goblin].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).life(), 16);
    assert_eq!(game.stack().len(), 1);
    assert!(game
        .permanents()
        .values()
        .filter(|p| game.card(p.card).is_some_and(|c| c.name == "Swamp"))
        .all(|p| !p.tapped));
}

/// CR 118.9: a Snuff Out line that says nothing of how it was paid. With
/// one Swamp, no mana pays {3}{B}, so it was the 4 life. With four lands,
/// either could have been, and the 4 life no later line need show: the
/// replay stops there by name rather than guess the mana.
#[test]
fn an_unsaid_snuff_out_is_its_life_only_when_mana_cant_pay() {
    let game = |lands: usize| {
        let mut lines = String::from(
            "alice chooses to play first.
            Turn 1: alice
            alice skips their draw step.
            alice plays [Swamp].
            Turn 1: bob
            bob draws a card.
            bob plays [Mountain].
            bob casts [Raging Goblin].
            ",
        );
        for t in 2..=lands {
            lines.push_str(&format!(
                "Turn {t}: alice
                alice draws a card.
                alice plays [Swamp].
                Turn {t}: bob
                bob draws a card.
                bob plays [Mountain].
                "
            ));
        }
        let t = lands + 1;
        lines.push_str(&format!(
            "Turn {t}: alice
            alice draws a card.
            alice casts [Snuff Out] targeting [Raging Goblin].
            bob has conceded from the game.
            alice wins the game.
            Winner: alice
            "
        ));
        run(&lines).1
    };
    let r = game(1);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.expect("set up").player(ALICE).life(), 16);
    let r = game(4);
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Unfollowed { event, card: Some(c) }, .. }
            if event.contains("paying life rather than its mana cost") && c == "Snuff Out"),
        "{:?}",
        r.end
    );
}

/// Electrodominance at X = 0, then `cast`, the line its "You may cast a
/// spell with mana value X or less from your hand without paying its
/// mana cost." prints, then `after`.
fn electrodominance_then(cast: &str, after: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Electrodominance] targeting bob.(X is 0.)
        {cast}
        {after}
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// CR 608.2g: "casts [Crashing Footfalls] without paying its mana cost
/// with Electrodominance." is the card of the hand Electrodominance casts
/// as it resolves, a hidden one named as it: Crashing Footfalls, of mana
/// value 0, resolves after, and its "Create two 4/4 green Rhino creature
/// tokens with trample." makes the Rhinos the next line shows.
#[test]
fn a_card_cast_with_a_resolving_spell_is_cast_from_the_hand_as_it_resolves() {
    let (_, r) = run(&electrodominance_then(
        "alice casts [Crashing Footfalls] without paying its mana cost with Electrodominance.",
        "alice's [Crashing Footfalls] creates two Rhino Tokens.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Rhino Token"), 2);
    let graveyard = game.player(ALICE).graveyard();
    for name in ["Electrodominance", "Crashing Footfalls"] {
        assert!(
            graveyard
                .iter()
                .any(|c| game.card(*c).is_some_and(|t| t.name == name)),
            "{name}"
        );
    }
}

/// A card named for that cast whose mana value is above the X is one
/// the instruction never offers: Grizzly Bears, of 2, at X = 0.
#[test]
fn a_card_cast_with_a_resolving_spell_above_its_mana_value_diverges() {
    let (_, r) = run(&electrodominance_then(
        "alice casts [Grizzly Bears] without paying its mana cost with Electrodominance.",
        "",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { what }),
                ..
            } if what == "casting Grizzly Bears with Electrodominance"
        ),
        "{:?}",
        r.end
    );
}

/// With no line casting a card with it, Electrodominance casts none, and
/// its card is in the graveyard.
#[test]
fn a_resolving_spell_that_may_cast_a_card_casts_none_no_line_shows() {
    let (_, r) = run(&electrodominance_then("", ""));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.stack().is_empty());
    assert!(game
        .player(ALICE)
        .graveyard()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Electrodominance")));
}

/// Bob's Grizzly Bears attacking, alice's Electrodominance in response
/// casting Crashing Footfalls, its two Rhinos, then `blocks`.
fn rhinos_block(blocks: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        alice is being attacked by [Grizzly Bears]
        alice casts [Electrodominance] targeting bob.(X is 0.)
        alice casts [Crashing Footfalls] without paying its mana cost with Electrodominance.
        alice's [Crashing Footfalls] creates two Rhino Tokens.
        {blocks}
        Turn 4: alice
        alice draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// CR 509.1a: three lines blocking with a Rhino Token where the log made
/// two, both the engine's, is the log printing a block twice, stopped by
/// name rather than read as the engine missing a Rhino.
#[test]
fn more_block_lines_with_a_token_than_the_log_created_stop_by_name() {
    let (_, r) = run(&rhinos_block(
        "[Rhino Token] blocks [Grizzly Bears].
        [Rhino Token] blocks [Grizzly Bears].
        [Rhino Token] blocks [Grizzly Bears].",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, card: Some(card) },
                ..
            } if event == "Blocks: more lines blocking with a token than the log created"
                && card == "Rhino Token"
        ),
        "{:?}",
        r.end
    );
}

/// Two lines, one for each Rhino: both block, and the Bears die.
#[test]
fn a_block_line_for_each_token_the_log_created_is_followed() {
    let (_, r) = run(&rhinos_block(
        "[Rhino Token] blocks [Grizzly Bears].
        [Rhino Token] blocks [Grizzly Bears].",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Rhino Token"), 2);
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 0);
}

/// CR 712.8b, 716.3a: a line naming an Adventure cast with a resolving
/// instruction, which the engine offers only the front of, stops by name:
/// Steam Clean, Scalding Viper's.
#[test]
fn a_back_face_cast_with_a_resolving_spell_stops_by_name() {
    let (_, r) = run(&electrodominance_then(
        "alice casts [Steam Clean] without paying its mana cost with Electrodominance targeting [Swamp].",
        "",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, card: Some(card) },
                ..
            } if event == "Casts a back face with a resolving instruction" && card == "Steam Clean"
        ),
        "{:?}",
        r.end
    );
}

/// Burst Lightning's kicker, which the line would say, isn't read for a
/// cast with a resolving instruction: Electrodominance at X = 1 casting
/// it stops by name.
#[test]
fn a_spell_with_an_optional_cost_cast_with_a_resolving_spell_stops_by_name() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Electrodominance] targeting bob.(X is 1.)
        alice casts [Burst Lightning] without paying its mana cost with Electrodominance targeting bob.
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, card: Some(card) },
                ..
            } if event == "Casts with a resolving instruction a spell with a mode or an optional cost"
                && card == "Burst Lightning"
        ),
        "{:?}",
        r.end
    );
}

/// CR 709.3a: a split card cast with a resolving instruction is the half
/// cast: Fire, of mana value 2, at X = 2, where Fire // Ice as a whole is
/// 4. Its "Fire deals 2 damage divided as you choose among one or two
/// targets." deals bob 2 after Electrodominance's 2.
#[test]
fn a_split_card_cast_with_a_resolving_spell_is_judged_as_the_half_cast() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 3: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Electrodominance] targeting bob.(X is 2.)
        alice casts [Fire] without paying its mana cost with Electrodominance targeting bob.
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.expect("set up").player(BOB).life(), 16);
}

/// Sacred Cat cast, then Doom Bladed into alice's graveyard, and the lines
/// of her next turn, `then`.
fn embalmed(then: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Sacred Cat].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        bob casts [Doom Blade] targeting [Sacred Cat].
        Turn 3: alice
        alice draws a card.
        {then}
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// CR 702.128a: "exiles [Sacred Cat] with [Sacred Cat]", then "activates
/// an ability of [Sacred Cat] (Embalm {W})", is the embalm from alice's
/// graveyard, and "creates a Sacred Cat" its token as it resolves.
#[test]
fn an_embalm_line_exiles_the_card_from_the_graveyard_for_its_token() {
    let (_, r) = run(&embalmed(
        "alice exiles [Sacred Cat] with [Sacred Cat].
        alice activates an ability of [Sacred Cat] (Embalm {W})
        alice's [Sacred Cat] creates a Sacred Cat.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Sacred Cat"), 1);
    assert!(game.player(ALICE).graveyard().is_empty());
    assert_eq!(game.exile().len(), 1);
}

/// An embalm line of a card no graveyard holds was never offered: Sacred
/// Cat's, played as the line after the Cat's cast, still on the battlefield.
#[test]
fn an_embalm_line_of_a_card_in_no_graveyard_diverges() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Sacred Cat].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice exiles [Sacred Cat] with [Sacred Cat].
        alice activates an ability of [Sacred Cat] (Embalm {W})
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { what })
                    | Stop::GaveUp(Divergence::NeverOffered { what }),
                ..
            } if what == "Sacred Cat's ability from a graveyard"
        ),
        "{:?}",
        r.end
    );
}

/// Test Walker cast on alice's first turn, then `then`, the lines of its
/// loyalty ability.
fn walked(then: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Test Walker].
        {then}
        Turn 1: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// CR 306.5b, 606.4: "puts two loyalty counters on [Test Walker]" before
/// the line activating its +2 is that ability's cost, put on the one it
/// entered with as it is activated, not counters already there.
#[test]
fn a_loyalty_counter_line_is_the_cost_of_the_ability_the_next_line_activates() {
    let (_, r) = run(&walked(
        "alice puts two loyalty counters on [Test Walker].
        alice activates an ability of [Test Walker] targeting bob (Test Walker deals 1 damage to any target.).",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(BOB).life(), 19);
    let walker = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Test Walker"))
        .map(|(id, _)| *id)
        .expect("on the battlefield");
    assert_eq!(game.counters_on(walker, &Counter::loyalty()), 3);
}

/// CR 606.4: the line putting a loyalty counter on Test Refused Walker,
/// cast the turn before, pays its +1, which the engine refuses to run:
/// the activation is refused by name, never read as counters something
/// else put that no line shows resolve.
#[test]
fn a_loyalty_cost_of_an_ability_the_engine_refuses_stops_at_its_refusal() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Test Refused Walker].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice puts a loyalty counter on [Test Refused Walker].
        alice activates an ability of [Test Refused Walker] (Exile the top card of your library face down and look at it. Create a 2/2 colorless Spirit creature token. When that token leaves the battlefield, put the exiled card into your hand.).
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Refused { card, .. } if card == "Test Refused Walker"),
        "{stop:?}"
    );
}

/// CR 701.71a: Arcane Amphisbaena's "When this creature enters, empower
/// Jace 2." The log's "creates a Jace Token." resolves the trigger, its
/// two loyalty counters too, and its next line shows those two: no more
/// than the trigger put, whatever the token has now.
#[test]
fn empower_jaces_counters_shown_after_its_token_are_the_ones_it_put() {
    let (_, r) = run(&empowered(
        "alice puts two loyalty counters on [Jace Token].",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let jace = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Jace Token"))
        .map(|(id, _)| *id)
        .expect("the token");
    assert_eq!(game.counters_on(jace, &Counter::loyalty()), 2);
}

/// CR 701.71a: Fatehold Charm's "Draw a card. Empower Jace 2." The log's
/// draw line resolves the spell, token and counters too, and the lines
/// after it report the rest of what it did: the two counters are the
/// ones it put, two lines on.
#[test]
fn a_spells_empower_jace_counters_are_read_lines_after_it_resolved() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Fatehold Charm] choosing \"Draw a card. Empower Jace 2.\".
        alice draws a card with [Fatehold Charm].
        alice's [Fatehold Charm] creates a Jace Token.
        alice puts two loyalty counters on [Jace Token].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let jace = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Jace Token"))
        .map(|(id, _)| *id)
        .expect("the token");
    assert_eq!(game.counters_on(jace, &Counter::loyalty()), 2);
}

/// Empower Jace 2's counters are two, shown once: a line showing three,
/// a second line showing two more with nothing left to put them, or a
/// line showing them after another action began, isn't what the engine
/// did.
#[test]
fn empower_jaces_counters_shown_as_more_than_it_put_diverge() {
    for then in [
        "alice puts three loyalty counters on [Jace Token].",
        "alice puts two loyalty counters on [Jace Token].
        alice puts two loyalty counters on [Jace Token].",
        "alice casts [Memnite].
        alice puts two loyalty counters on [Jace Token].",
    ] {
        let (_, r) = run(&empowered(then));
        assert!(
            matches!(
                &r.end,
                End::Stopped {
                    stop: Stop::Diverged(Divergence::NeverOffered { .. })
                        | Stop::GaveUp(Divergence::NeverOffered { .. }),
                    ..
                }
            ),
            "{then}: {:?}",
            r.end
        );
    }
}

/// Arcane Amphisbaena cast on alice's second turn, its empower Jace
/// creating the token, then `then`.
fn empowered(then: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Arcane Amphisbaena].
        alice puts triggered ability from [Arcane Amphisbaena] onto the stack (When this creature enters, empower Jace 2.).
        alice's [Arcane Amphisbaena] creates a Jace Token.
        {then}
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// CR 606.4: the two counters Test Walker's +2 costs are its cost, not
/// counters an ability put, so a second line showing two more after the
/// activation isn't explained by them and diverges.
#[test]
fn a_loyalty_costs_counters_are_not_an_effects_to_show() {
    let (_, r) = run(&walked(
        "alice puts two loyalty counters on [Test Walker].
        alice activates an ability of [Test Walker] targeting bob (Test Walker deals 1 damage to any target.).
        alice puts two loyalty counters on [Test Walker].",
    ));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { .. })
                    | Stop::GaveUp(Divergence::NeverOffered { .. }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// CR 107.3a: a −X's cost the log prints, if at all, as "removes a
/// loyalty counter" before its "(X is 1.)": its one counter, after which
/// it is put into its owner's graveyard (CR 704.5i) before its ability
/// resolves.
#[test]
fn a_minus_x_loyalty_ability_is_activated_for_the_x_its_line_prints() {
    const MINUS_X: &str = "alice activates an ability of [Test Walker] (Exile each permanent with mana value X or less that's one or more colors.)(X is 1.)";
    for then in [
        MINUS_X.to_string(),
        format!("alice removes a loyalty counter from [Test Walker].\n{MINUS_X}"),
    ] {
        let (_, r) = run(&walked(&then));
        assert_eq!(r.end, End::Finished, "{then}: {:?}", r.trace);
        let game = r.game.expect("set up");
        assert_eq!(on_battlefield(&game, "Test Walker"), 0);
        assert_eq!(game.player(ALICE).graveyard().len(), 1, "dead at 0 loyalty");
    }
}

/// A +2 activated after a line putting one loyalty counter on it, or
/// after no counters line at all, or a −X for 1 after two removed, isn't
/// the ability the log shows paid for: the engine never offered that
/// activation.
#[test]
fn a_loyalty_ability_whose_cost_isnt_the_one_shown_diverges() {
    for then in [
        "alice puts a loyalty counter on [Test Walker].
        alice activates an ability of [Test Walker] targeting bob (Test Walker deals 1 damage to any target.).",
        "alice activates an ability of [Test Walker] targeting bob (Test Walker deals 1 damage to any target.).",
        "alice removes two loyalty counters from [Test Walker].
        alice activates an ability of [Test Walker] (Exile each permanent with mana value X or less that's one or more colors.)(X is 1.)",
    ] {
        let (_, r) = run(&walked(then));
        assert!(
            matches!(
                &r.end,
                End::Stopped {
                    stop: Stop::Diverged(Divergence::NeverOffered { what })
                        | Stop::GaveUp(Divergence::NeverOffered { what }),
                    ..
                } if what == "activate Test Walker for the loyalty cost the log shows paid"
            ),
            "{then}: {:?}",
            r.end
        );
    }
}

/// A 0 loyalty ability's cost puts no counters, and the log prints no
/// line for it: Jace, the Mind Sculptor's "0: Draw three cards …" is its
/// activation alone.
#[test]
fn a_zero_loyalty_ability_has_no_counters_line() {
    let (_, r) = run(&walked(
        "alice activates an ability of [Test Walker] (You gain 2 life.).",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.expect("set up").player(ALICE).life(), 22);
}

/// Test Sanctum's trigger for Test Gizmo, then `then`.
fn sanctum(then: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Test Sanctum].
        alice casts [Test Gizmo].
        alice puts a triggered ability from [Test Sanctum] onto the stack (Whenever you cast a colorless artifact spell, you may sacrifice this land. If you do, draw a card.).
        {then}
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    )
}

/// CR 605.3a, 106.4: a land its own trigger may sacrifice is tapped for
/// mana first, at priority, the {C} floating for Test Trick cast after
/// it was sacrificed.
#[test]
fn a_land_its_trigger_sacrifices_is_tapped_for_mana_first() {
    let (_, r) = run(&sanctum(
        "alice draws a card with [Test Sanctum].
        alice casts [Test Trick].",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Test Sanctum"), 0);
}

/// A land whose mana costs more than its {T}, 1 life, isn't tapped for
/// it first: the life is paid nowhere the log shows, so Test Trick after
/// it is sacrificed can't be paid for.
#[test]
fn a_land_its_trigger_sacrifices_whose_mana_costs_life_isnt_tapped_first() {
    let (_, r) = run(&sanctum(
        "alice draws a card with [Test Sanctum].
        alice casts [Test Trick].",
    )
    .replace("Test Sanctum", "Test Painful Sanctum"));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Unpayable { card })
                    | Stop::GaveUp(Divergence::Unpayable { card }),
                ..
            } if card == "Test Trick"
        ),
        "{:?}",
        r.end
    );
}

/// Its "may" declined, the land stays, and untapped: Test Trick is cast
/// with it in bob's turn.
#[test]
fn a_land_whose_trigger_doesnt_sacrifice_it_is_left_untapped() {
    let (_, r) = run(&sanctum(
        "Turn 1: bob
        bob draws a card.
        alice casts [Test Trick].",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Test Sanctum"), 1);
}

/// alice's Living Wish, cast on her second turn, its card the bare
/// "chooses" line after it, and that card cast on her third.
fn living_wish(chosen: &str, cast: &str) -> Replay {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Living Wish].
        {chosen}
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        {cast}
        bob has conceded from the game.
    "
    ))
    .1
}

/// CR 400.11b: "alice chooses Grizzly Bears." names the card Living Wish
/// brings from outside the game into her hand, which she casts; the wish
/// is exiled.
#[test]
fn a_wish_brings_the_card_its_chooses_line_names() {
    let r = living_wish(
        "alice chooses Grizzly Bears.",
        "alice casts [Grizzly Bears].",
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.stack().iter().any(|o| matches!(o,
        StackObject::Spell { card, .. } if game.card(*card).is_some_and(|t| t.name == "Grizzly Bears"))));
    assert!(game
        .exile()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Living Wish")));
}

/// A card the wish can't bring, Lightning Bolt for "a creature or land
/// card", isn't taken from the line: the line is never followed.
#[test]
fn a_wish_doesnt_bring_a_card_its_filter_refuses() {
    let r = living_wish("alice chooses Lightning Bolt.", "");
    assert!(matches!(r.end, End::Stopped { .. }), "{:#?}", r.trace);
}

/// With no "chooses" line, nothing is brought: the "may" is declined.
#[test]
fn a_wish_no_line_names_a_card_for_brings_none() {
    let r = living_wish("", "");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    let alice = game.active();
    assert!(!game
        .player(alice)
        .hand()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Grizzly Bears")));
}

/// Satyr Wayfinder's and Grisly Salvage's choices print as the same bare
/// "chooses" line, so one after another line isn't the wish's: Living
/// Wish cast on alice's third turn brings nothing, Test Trick is cast,
/// and the "chooses" line after it is never followed.
#[test]
fn a_wish_doesnt_take_a_chooses_line_after_another_line() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Living Wish].
        alice casts [Test Trick].
        alice chooses Grizzly Bears.
        bob has conceded from the game.
    ");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:#?}", r.trace)
    };
    assert!(matches!(stop, Stop::Unfollowed { .. }), "{stop:?}");
    let game = r.game.expect("set up");
    let alice = game.active();
    assert!(!game
        .player(alice)
        .hand()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Grizzly Bears")));
}

/// A colour chosen next, not a card, is no card the wish brings: its
/// "may" is declined, and the colour line is left unfollowed, never
/// read as a card the replay has no data for.
#[test]
fn a_wish_followed_by_a_colour_choice_brings_none() {
    let r = living_wish("alice chooses white.", "");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:#?}", r.trace)
    };
    assert!(matches!(stop, Stop::Unfollowed { .. }), "{stop:?}");
}

/// CR 605.3a, 106.4: the Forest Rith's Grove's "sacrifice it unless you
/// return a non-Lair land you control to its owner's hand" returns was
/// tapped for mana first, at priority, its {G} floating for the Test
/// Ritual ({2}{W}) the next line casts with the Plains and the Grove.
#[test]
fn a_land_returned_for_an_unless_is_tapped_for_mana_first() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Plains].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Rith's Grove].
        alice puts triggered ability from [Rith's Grove] onto the stack (When Rith's Grove enters, sacrifice it unless you return a non-Lair land you control to its owner's hand.).
        [Forest] is returned to alice's hand from the battlefield.
        alice casts [Test Ritual].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace.iter().any(|t| t
            .did
            .starts_with("tapped Forest for {G} before it is returned")),
        "{:#?}",
        r.trace
    );
}

/// City of Brass tapped first would have triggered, which no line shows:
/// left untapped instead, it is returned, and the game follows.
#[test]
fn a_land_returned_for_an_unless_whose_tap_no_line_shows_is_left_untapped() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [City of Brass].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Rith's Grove].
        alice puts triggered ability from [Rith's Grove] onto the stack (When Rith's Grove enters, sacrifice it unless you return a non-Lair land you control to its owner's hand.).
        [City of Brass] is returned to alice's hand from the battlefield.
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).life(), 20, "never tapped");
}

/// CR 117.1a, 106.4: Windswept Heath's ability activated in alice's
/// upkeep and Gemstone Mine tapped after it, for the Test Rite ({1}{W})
/// the next line casts: her own ability resolves and the turn goes on to
/// her main phase before the Mine is tapped, or its mana would be gone
/// before she could cast a sorcery.
#[test]
fn mana_made_after_an_own_ability_for_a_sorcery_is_made_in_the_main_phase() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Gemstone Mine].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Windswept Heath].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice activates an ability of [Windswept Heath] ( Search your library for a Forest or Plains card, put it onto the battlefield, then shuffle.).
        alice removes a mining counter from [Gemstone Mine].
        alice casts [Test Rite].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
}

/// Heath's ability, then bob's Test Trick in alice's upkeep: with another
/// player's spell on the stack the Mine's mana may have been made in
/// answer to it, so it is made there, and gone by the main phase.
#[test]
fn mana_made_with_anothers_spell_on_the_stack_is_made_there() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Gemstone Mine].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Windswept Heath].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice activates an ability of [Windswept Heath] ( Search your library for a Forest or Plains card, put it onto the battlefield, then shuffle.).
        bob casts [Test Trick].
        alice removes a mining counter from [Gemstone Mine].
        alice casts [Test Rite].
        bob has conceded from the game.
    ");
    assert!(matches!(r.end, End::Stopped { .. }), "{:#?}", r.trace);
}

/// The same with bob's Test Trick after the Mine's line, before the cast:
/// the mana may have been made before it, where it is.
#[test]
fn mana_made_before_a_line_that_acts_is_made_there() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Gemstone Mine].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Windswept Heath].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice activates an ability of [Windswept Heath] ( Search your library for a Forest or Plains card, put it onto the battlefield, then shuffle.).
        alice removes a mining counter from [Gemstone Mine].
        bob casts [Test Trick].
        alice casts [Test Rite].
        bob has conceded from the game.
    ");
    assert!(matches!(r.end, End::Stopped { .. }), "{:#?}", r.trace);
}

/// Turn 3's Quirion Ranger untaps the Llanowar Elves its line targets,
/// the Forest it returns played again, then `turn3`; `turn2` is what
/// alice casts after her second Forest.
fn ranger_untaps(turn2: &str, turn3: &str) -> Replay {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Llanowar Elves].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        {turn2}
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice casts [Quirion Ranger].
        alice returns [Forest] to its owner's hand with with [Quirion Ranger]'s ability.
        alice activates an ability of [Quirion Ranger] targeting [Llanowar Elves] (Return a Forest you control to its owner's hand: Untap target creature.).
        alice plays [Forest].
        {turn3}
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    "
    ))
    .1
}

/// CR 605.3a, 106.4: Quirion Ranger's "Untap target creature." of an
/// untapped Llanowar Elves would do nothing, so the Elves were tapped for
/// mana first, which the log never shows, the {G} floating. With it, two
/// Forests and the Elves again pay for two Grizzly Bears, one more mana
/// than leaving the Elves untapped makes.
#[test]
fn a_permanent_an_untap_targets_is_tapped_for_mana_first() {
    let r = ranger_untaps(
        "",
        "alice casts [Grizzly Bears].\n        alice casts [Grizzly Bears].",
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Grizzly Bears"), 2);
}

/// Of two Llanowar Elves, the line can't say which it untaps, so neither
/// is tapped first: the third Grizzly Bears has one mana too few.
#[test]
fn an_untap_of_one_of_two_alike_taps_neither_first() {
    let r = ranger_untaps(
        "alice casts [Llanowar Elves].",
        "alice casts [Grizzly Bears].\n        alice casts [Grizzly Bears].\n        alice casts [Grizzly Bears].",
    );
    assert!(
        r.trace
            .iter()
            .any(|t| format!("{t:?}").contains("activated Quirion Ranger's ability")),
        "reached the Ranger: {:?} {:#?}",
        r.end,
        r.trace
    );
    assert!(
        r.trace
            .iter()
            .all(|t| !format!("{t:?}").contains("before the ability untaps it")),
        "{:#?}",
        r.trace
    );
}

/// A Chromatic Sphere `caster` casts in their first turn, and alice's
/// draw with it in her second, which no line before activates; `later` is
/// a line after it.
fn sphere_draws(caster: &str, later: &str) -> Replay {
    let (alices, bobs) = match caster {
        "alice" => ("alice casts [Chromatic Sphere].", ""),
        _ => ("", "bob casts [Chromatic Sphere]."),
    };
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        {alices}
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        {bobs}
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice draws a card with [Chromatic Sphere]'s ability.
        alice casts [Grizzly Bears].
        {later}
        bob has conceded from the game.
    "
    ))
    .1
}

/// CR 605.1a, 405.1: Chromatic Sphere's "{1}, {T}, Sacrifice this
/// artifact: Add one mana of any color. Draw a card." is no mana ability,
/// but was on MTGO when older logs were played, so they draw with it and
/// no line activates it. When its mana was spent no line says, so the
/// replay stops there by name, not as a divergence.
#[test]
fn a_draw_by_a_former_mana_ability_no_line_activates_stops_by_name() {
    let r = sphere_draws("alice", "");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, card: Some(c) },
                ..
            } if event.contains("a mana ability when the log was played") && c == "Chromatic Sphere"
        ),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
}

/// The draw diverges with the Sphere bob's, which alice can't activate,
/// and in a log that shows the Sphere activated, played once it was no
/// mana ability.
#[test]
fn a_draw_by_a_sphere_its_drawer_cant_have_activated_diverges() {
    for r in [
        sphere_draws("bob", ""),
        sphere_draws(
            "alice",
            "alice activates an ability of [Chromatic Sphere] (Add one mana of any color. Draw a card.).",
        ),
    ] {
        assert!(
            matches!(
                &r.end,
                End::Stopped {
                    stop: Stop::Diverged(Divergence::Draw),
                    ..
                }
            ),
            "{:?} {:#?}",
            r.end,
            r.trace
        );
    }
}

/// CR 702.122a: Smuggler's Copter's "Crew 1", which the log prints with no
/// creature tapped for it: the Savannah Lions the turn's later lines never
/// name crews it, and the Copter, a creature then, attacks.
#[test]
fn a_line_crewing_a_vehicle_taps_a_creature_no_later_line_names() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Savannah Lions].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Smuggler's Copter].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice activates an ability of [Smuggler's Copter] (Crew 1)
        bob is being attacked by [Smuggler's Copter]
        bob has conceded from the game.
    ");
    assert!(
        r.trace
            .iter()
            .any(|t| format!("{t:?}").contains("tapped Savannah Lions to pay")),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
    assert!(
        r.trace
            .iter()
            .any(|t| format!("{t:?}").contains("attacked with Smuggler's Copter")),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
}

/// CR 702.122a: of two creatures that could crew Smuggler's Copter, the
/// Savannah Lions a later line attacks with is left untapped, and the
/// Grizzly Bears crews it.
#[test]
fn a_line_crewing_a_vehicle_leaves_untapped_a_creature_that_attacks() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [Savannah Lions].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Smuggler's Copter].
        Turn 3: bob
        bob draws a card.
        bob plays [Island].
        Turn 4: alice
        alice draws a card.
        alice activates an ability of [Smuggler's Copter] (Crew 1)
        bob is being attacked by [Smuggler's Copter] and [Savannah Lions]
        bob has conceded from the game.
    ");
    let trace = format!("{:?}", r.trace);
    assert!(
        trace.contains("tapped Grizzly Bears to pay"),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
    assert!(
        trace.contains("attacked with"),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
}

/// CR 702.146a, 712.8a: disturb casts its card transformed from a
/// graveyard, which the engine carries and never offers, so a line casting
/// Katilda's Rising Dawn with it stops by name, and a second Katilda cast
/// by her front face plays until then.
#[test]
fn a_card_cast_with_disturb_is_unfollowed() {
    let (_, r) = run(
        "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Forest].
        Turn 1: alice
        alice draws a card.
        alice discards [Katilda, Dawnhart Martyr].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Plains].
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Katilda, Dawnhart Martyr].
        Turn 5: bob
        bob draws a card.
        bob plays [Forest].
        Turn 5: alice
        alice draws a card.
        alice plays [Plains].
        Turn 6: bob
        bob draws a card.
        Turn 6: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Katilda's Rising Dawn] by paying {3WW} with disturb from the graveyard targeting [Grizzly Bears].
        ",
    );
    let End::Stopped { stop, entry } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, .. } if event == "Casts other than from hand for its mana cost"),
        "{stop:?}"
    );
    assert!(
        matches!(stop, Stop::Unfollowed { card: Some(c), .. } if c == "Katilda's Rising Dawn"),
        "{stop:?}"
    );
    assert!(*entry > 30, "{entry} {:#?}", r.trace);
    let game = r.game.unwrap();
    const KATILDA: &str = "Katilda, Dawnhart Martyr // Katilda's Rising Dawn";
    // Bob plays first, so alice is the second seat.
    let alice = PlayerId(1);
    let graveyard: Vec<CardId> = game.player(alice).graveyard().iter().copied().collect();
    assert_eq!(names(&game, &graveyard), [KATILDA]);
    assert_eq!(on_battlefield(&game, KATILDA), 1);
}

/// A game where alice discards Eternal Dragon and plays five Plains, then
/// activates its "{3}{W}{W}: Return this card from your graveyard to your
/// hand. Activate only during your upkeep." in her seventh turn, before
/// her draw, or after it when `in_main`.
fn eternal_dragon_lines(in_main: bool) -> String {
    let mut lines = String::from(
        "bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        Turn 1: alice
        alice draws a card.
        alice discards [Eternal Dragon].
        ",
    );
    for t in 2..=6 {
        lines += &format!(
            "Turn {t}: bob
            bob draws a card.
            bob plays [Island].
            Turn {t}: alice
            alice draws a card.
            alice plays [Plains].
            "
        );
    }
    lines += "Turn 7: bob
        bob draws a card.
        Turn 7: alice
        ";
    let draw = "alice draws a card.\n";
    let activate = "alice activates an ability of [Eternal Dragon] ( Return this card from your graveyard to your hand.).
        [Eternal Dragon] is returned to alice's hand from the graveyard.
        ";
    match in_main {
        true => [draw, activate].concat(),
        false => [activate, draw].concat(),
    }
    .chars()
    .for_each(|c| lines.push(c));
    lines + "bob has conceded from the game.\n"
}

/// CR 113.6m, 602.5, 503.1: a line activating Eternal Dragon's ability
/// from its owner's graveyard in her upkeep is followed: it goes on the
/// stack and returns the card to her hand.
#[test]
fn eternal_dragon_returns_from_the_graveyard_in_its_owners_upkeep() {
    let (_, r) = run(&eternal_dragon_lines(false));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    // Bob plays first, so alice is the second seat.
    let alice = PlayerId(1);
    assert!(game.player(alice).graveyard().is_empty());
    assert!(game
        .player(alice)
        .hand()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Eternal Dragon")));
    assert_eq!(on_battlefield(&game, "Plains"), 5);
}

/// CR 113.6m, 602.2b: alice discards Adorned Crocodile, and in her next
/// main phase activates its "Renew — {B}, Exile this card from your
/// graveyard: Put a +1/+1 counter on target creature." at her Memnite,
/// the line naming no exile: the card leaves her graveyard as the cost is
/// paid and the counter is put.
#[test]
fn a_renew_line_exiles_its_card_and_puts_its_counter() {
    let lines = "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        Turn 1: alice
        alice draws a card.
        alice discards [Adorned Crocodile].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Memnite].
        alice activates an ability of [Adorned Crocodile] (Put a +1/+1 counter on target creature.) targeting [Memnite].
        alice puts a +1/+1 counter on [Memnite].
        bob has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    let alice = PlayerId(1);
    assert!(game.player(alice).graveyard().is_empty());
    assert!(game
        .exile()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Adorned Crocodile")));
    let memnite = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Memnite"))
        .map(|(o, _)| *o)
        .unwrap();
    assert_eq!(game.counters_on(memnite, &Counter::PlusOne), 1);
}

/// CR 113.6m, 701.9a: "discards [Steel Wrecking Ball]." then "activates an
/// ability of [Steel Wrecking Ball] (Destroy target artifact.)": the
/// discard is the cost of its "{1}{R}, Discard this card: Destroy target
/// artifact.", activated from the hand at the line's target.
#[test]
fn a_discard_then_its_cards_ability_is_activated_from_the_hand() {
    let lines = "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        bob casts [Memnite].
        Turn 1: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice discards [Steel Wrecking Ball].
        alice activates an ability of [Steel Wrecking Ball] (Destroy target artifact.) targeting [Memnite].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    let (alice, bob) = (PlayerId(1), PlayerId(0));
    assert!(game.player(alice).graveyard().iter().any(|c| game
        .card(*c)
        .is_some_and(|t| t.name == "Steel Wrecking Ball")));
    assert!(game
        .player(bob)
        .graveyard()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Memnite")));
    assert!(r
        .trace
        .iter()
        .any(|t| t.did.contains("from the hand (CR 113.6m)")));
}

/// CR 113.6m, 602.5d: a discard printed in the draw step, the ability it
/// pays for activated only as a sorcery: the activation waits for the main
/// phase, where it is offered, as Magic Online prints both lines at once.
#[test]
fn a_hand_ability_activated_as_a_sorcery_waits_for_the_main_phase() {
    let ball = || {
        face(
            "Test Sorcery Ball",
            "Artifact",
            "{5}",
            "{R}, Discard this card: Destroy target artifact. Activate only as a sorcery.",
            &[],
        )
    };
    let (_, r) = run_with(
        "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        bob casts [Memnite].
        Turn 1: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice discards [Test Sorcery Ball].
        alice activates an ability of [Test Sorcery Ball] (Destroy target artifact.) targeting [Memnite].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Test Sorcery Ball" => Some(ball()),
            n => cards(n),
        },
        &[],
    );
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    assert!(game
        .player(PlayerId(0))
        .graveyard()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Memnite")));
}

/// A discard, then a line printing an effect both the card's ability from
/// a hand and another of its abilities have: the line doesn't say which,
/// so the replay stops by name rather than take one.
#[test]
fn a_hand_ability_reading_as_another_stops_by_name() {
    let twin = || {
        face(
            "Test Twin Ball",
            "Artifact",
            "{5}",
            "{1}, {T}: Destroy target artifact.\n{R}, Discard this card: Destroy target artifact.",
            &[],
        )
    };
    let (_, r) = run_with(
        "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        bob casts [Memnite].
        Turn 1: alice
        alice draws a card.
        alice plays [Mountain].
        alice discards [Test Twin Ball].
        alice activates an ability of [Test Twin Ball] (Destroy target artifact.) targeting [Memnite].
        bob has conceded from the game.
    ",
        &mut |n| match n {
            "Test Twin Ball" => Some(twin()),
            n => cards(n),
        },
        &[],
    );
    assert_eq!(
        r.end,
        End::Stopped {
            entry: 10,
            stop: Stop::Unfollowed {
                event: "Activates an ability that reads as one from a hand and another".into(),
                card: Some("Test Twin Ball".into()),
            }
        },
        "{:#?}",
        r.trace
    );
}

/// "activates an ability of [Steel Wrecking Ball] (Draw a card.)": a line
/// whose effect is no ability's that discards the card from a hand isn't
/// taken for one, whatever the discard before it.
#[test]
fn a_discard_then_another_effect_of_the_card_is_no_hand_ability() {
    let lines = "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        bob casts [Memnite].
        Turn 1: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice discards [Steel Wrecking Ball].
        alice activates an ability of [Steel Wrecking Ball] (Draw a card.)
        bob has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_ne!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        !r.trace
            .iter()
            .any(|t| t.did.contains("from the hand (CR 113.6m)")),
        "{:#?}",
        r.trace
    );
    // Read as a cost of whatever the next line activates, as before.
    assert!(
        r.trace.iter().any(|t| t.entry == 16
            && t.did == "discarded to pay for the ability the next line activates"),
        "{:#?}",
        r.trace
    );
}

/// CR 122.1, 122.1b: Qarsi Revenant's "Renew — {2}{B}, Exile this card from your
/// graveyard: Put a flying counter, a deathtouch counter, and a lifelink
/// counter on target creature.", the three kinds on one line as Magic
/// Online prints them.
#[test]
fn a_line_of_three_kinds_of_counter_a_target_is_given_is_followed() {
    let mut lines = String::from(
        "bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        Turn 1: alice
        alice draws a card.
        alice discards [Qarsi Revenant].
        ",
    );
    for t in 2..=4 {
        lines += &format!(
            "Turn {t}: bob
            bob draws a card.
            bob plays [Island].
            Turn {t}: alice
            alice draws a card.
            alice plays [Swamp].
            "
        );
    }
    lines += "alice casts [Memnite].
        alice activates an ability of [Qarsi Revenant] (Put a flying counter, a deathtouch counter, and a lifelink counter on target creature.) targeting [Memnite].
        alice puts a deathtouch, a flying, and a lifelink counter on [Memnite].
        bob has conceded from the game.
        ";
    let (_, r) = run(&lines);
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    let memnite = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Memnite"))
        .map(|(o, _)| *o)
        .unwrap();
    for kind in ["flying", "deathtouch", "lifelink"] {
        assert_eq!(
            game.counters_on(memnite, &Counter::named(kind)),
            1,
            "{kind}"
        );
    }
}

/// The same line after her draw, in her main phase, where the ability is
/// never offered: a divergence, never followed some other way.
#[test]
fn eternal_dragon_activated_after_the_upkeep_diverges() {
    let (_, r) = run(&eternal_dragon_lines(true));
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Diverged(Divergence::NeverOffered { what })
            if what == "Eternal Dragon's ability from a graveyard"),
        "{stop:?}"
    );
}

/// A card with an ability on the battlefield beside one that functions
/// only in its graveyard: a line printing the graveyard one's words, of
/// alice's Test Phoenix there while another is on the battlefield, stops
/// by name, never sacrificing the one on the battlefield in its place.
#[test]
fn a_graveyard_ability_of_a_card_with_another_is_unfollowed() {
    let phoenix = CardText {
        pt: Some(pt(2, 2)),
        ..face(
            "Test Phoenix",
            "Creature — Phoenix",
            "{W}",
            "Sacrifice this creature: You gain 2 life.\n{W}: Return this card from your graveyard to your hand. Activate only during your upkeep.",
            &[Color::White],
        )
    };
    let mut with_phoenix = |name: &str| match name {
        "Test Phoenix" => Some(phoenix.clone()),
        n => cards(n),
    };
    let lines = "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        Turn 1: alice
        alice draws a card.
        alice discards [Test Phoenix].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Test Phoenix].
        Turn 3: bob
        bob draws a card.
        bob plays [Island].
        Turn 3: alice
        alice activates an ability of [Test Phoenix] ( Return this card from your graveyard to your hand.).
        [Test Phoenix] is returned to alice's hand from the graveyard.
        alice draws a card.
        bob has conceded from the game.
        ";
    let (_, r) = run_with(lines, &mut with_phoenix, &[]);
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Unfollowed { event, .. }
            if event == "Activates an ability from a graveyard of a card with abilities elsewhere"),
        "{stop:?}"
    );
}

/// The other way: a line printing the words of the card's ability on the
/// battlefield, not offered until her main phase, is followed there,
/// though a word of it ("card") is the graveyard ability's too.
#[test]
fn a_battlefield_ability_beside_a_graveyard_one_is_followed() {
    let seer = CardText {
        pt: Some(pt(1, 1)),
        ..face(
            "Test Seer",
            "Creature — Human",
            "{W}",
            "{W}: Draw a card. Activate only as a sorcery.\n{W}: Return this card from your graveyard to your hand. Activate only during your upkeep.",
            &[Color::White],
        )
    };
    let mut with_seer = |name: &str| match name {
        "Test Seer" => Some(seer.clone()),
        n => cards(n),
    };
    let lines = "
        bob chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: bob
        bob skips their draw step.
        bob plays [Island].
        Turn 1: alice
        alice draws a card.
        alice plays [Plains].
        alice casts [Test Seer].
        Turn 2: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice activates an ability of [Test Seer] ( Draw a card.).
        alice draws a card with [Test Seer].
        bob has conceded from the game.
        ";
    let (_, r) = run_with(lines, &mut with_seer, &[]);
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
}

/// A line removing counters from a permanent whose own ability is on top
/// of the stack is that ability resolving: Thing in the Ice's ice counter
/// comes off as Lightning Bolt's trigger resolves, and a line saying two
/// came off where the engine took one is a divergence.
#[test]
fn a_counter_removed_by_its_own_trigger_is_followed() {
    for (line, follows) in [
        (
            "alice removes an ice counter from [Thing in the Ice].",
            true,
        ),
        (
            "alice removes two ice counters from [Thing in the Ice].",
            false,
        ),
    ] {
        let (_, r) = run(&format!("
            alice chooses to play first.
            Turn 1: alice
            alice plays [Island].
            Turn 1: bob
            bob plays [Island].
            Turn 2: alice
            alice plays [Island].
            alice casts [Thing in the Ice].
            Turn 2: bob
            bob plays [Island].
            Turn 3: alice
            alice plays [Mountain].
            alice casts [Lightning Bolt] targeting bob.
            alice puts triggered ability from [Thing in the Ice] onto the stack (Whenever you cast an instant or sorcery spell, remove an ice counter from this creature. Then if it has no ice counters on it, transform it.).
            {line}
            bob has conceded from the game.
        "));
        if follows {
            assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
            let game = r.game.unwrap();
            let thing = game
                .permanents()
                .iter()
                .find(|(_, p)| {
                    game.card(p.card)
                        .is_some_and(|t| t.name.starts_with("Thing"))
                })
                .map(|(id, _)| *id)
                .unwrap();
            assert_eq!(game.counters_on(thing, &Counter::named("ice")), 3);
        } else {
            assert!(
                matches!(
                    r.end,
                    End::Stopped {
                        stop: Stop::Diverged(Divergence::NeverOffered { .. }),
                        ..
                    }
                ),
                "{:#?}",
                r.end
            );
        }
    }
}

/// A trigger that asks "may" before its counter comes off resolves whole
/// before the counters are looked at, the "may" answered as `pass` answers
/// it with no line answering it: Lattice-Blade Mantis's "Whenever this
/// creature attacks, you may remove an oil counter from it. If you do,
/// untap it and it gets +1/+1 until end of turn."
#[test]
fn a_counter_removed_after_a_may_is_followed() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Forest].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Forest].
        alice casts [Lattice-Blade Mantis].
        Turn 4: bob
        bob plays [Island].
        Turn 5: alice
        bob is being attacked by [Lattice-Blade Mantis]
        alice puts triggered ability from [Lattice-Blade Mantis] onto the stack (Whenever this creature attacks, you may remove an oil counter from it. If you do, untap it and it gets +1/+1 until end of turn.).
        alice removes an oil counter from [Lattice-Blade Mantis].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    let game = r.game.unwrap();
    let (id, mantis) = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Lattice-Blade Mantis")
        })
        .unwrap();
    assert_eq!(game.counters_on(*id, &Counter::named("oil")), 1);
    assert!(!mantis.tapped);
}

/// A poison counter line after an attack is the toxic creature's combat
/// damage (CR 702.164c): Skrelv, Defector Mite's "Toxic 1" unblocked, the
/// turn going on through combat damage to it, and a second turn's line
/// one more than the first's. A line of two where the engine gave one, and
/// a line with no attack before it, are divergences.
#[test]
fn a_poison_counter_line_is_toxic_combat_damage() {
    let attack = "bob is being attacked by [Skrelv, Defector Mite]";
    let one = "alice puts a poison counter on bob.";
    for (turn2, turn3, poison) in [
        (vec![attack, one], vec![], Ok(1)),
        (vec![attack, one], vec![attack, one], Ok(2)),
        (
            vec![attack, "alice puts two poison counters on bob."],
            vec![],
            Err("2 poison counters"),
        ),
        (
            vec![one],
            vec![],
            Err("but from the attacking player's combat damage"),
        ),
    ] {
        poison_case(SKRELV, turn2, turn3, poison);
    }
    // Toxic 2's two where the turn's one line shows one.
    poison_case(
        "Test Toxic Mite",
        vec!["bob is being attacked by [Test Toxic Mite]", one],
        vec![],
        Err("no more than 1 poison counters"),
    );
}

const SKRELV: &str = "Skrelv, Defector Mite";

/// A game of `mite` cast on alice's first turn, these lines on her
/// second and third, and bob's poison, or the divergence it stops at.
fn poison_case(mite: &str, turn2: Vec<&str>, turn3: Vec<&str>, poison: Result<u32, &str>) {
    let lines = |l: &[&str]| l.join("\n");
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Plains].
        alice casts [{mite}].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        {}
        alice plays [Plains].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        {}
        bob has conceded from the game.
    ",
        lines(&turn2),
        lines(&turn3)
    ));
    match poison {
        Ok(n) => {
            assert_eq!(r.end, End::Finished, "{turn2:?} {turn3:?}: {:#?}", r.trace);
            let game = r.game.unwrap();
            assert_eq!(game.player(PlayerId(1)).poison(), n);
        }
        Err(said) => assert!(
            matches!(
                &r.end,
                End::Stopped {
                    stop: Stop::Diverged(Divergence::NeverOffered { what }),
                    ..
                } if what.contains(said)
            ),
            "{turn2:?} {turn3:?}: {:#?}",
            r.end
        ),
    }
}

/// Test Dread Imp, Dread Presence's trigger for {B}, cast on alice's first
/// turn, and `trigger` the lines of its trigger as her second Swamp enters.
fn dread_imp(trigger: &str) -> Replay {
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Test Dread Imp].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        {trigger}
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
    "
    );
    run(&lines).1
}

/// CR 603.3c: the mode of a modal trigger is the line's text, one of the
/// ability's bullets: its 2 damage aimed at bob, or its draw.
#[test]
fn a_modal_trigger_s_mode_is_read_from_its_line() {
    let r = dread_imp(
        "alice puts a triggered ability from [Test Dread Imp] onto the stack (This creature deals 2 damage to any target and you gain 2 life.) targeting bob.",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 18);
    assert_eq!(game.player(ALICE).life(), 22);

    let r = dread_imp(
        "alice puts a triggered ability from [Test Dread Imp] onto the stack (You draw a card and you lose 1 life.).
        alice draws a card with [Test Dread Imp].",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.unwrap().player(ALICE).life(), 19);
}

/// A line whose text is the whole ability, no one of its bullets, says no
/// mode: the replay stops at the mode unsaid rather than take the first,
/// or a later line's.
#[test]
fn a_modal_trigger_s_line_saying_no_mode_stops() {
    let r = dread_imp(
        "alice puts a triggered ability from [Test Dread Imp] onto the stack (Whenever a Swamp you control enters, choose one ...).
        alice puts a triggered ability from [Test Dread Imp] onto the stack (You draw a card and you lose 1 life.).",
    );
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Unfollowed {
            event: "the mode of a modal triggered ability no line says".into(),
            card: Some("Test Dread Imp".into()),
        }),
        "{:?}",
        r.trace
    );
}

/// CR 603.3c, 603.3b: two Test Dread Imps' triggers on one Swamp, each
/// with the mode of its own line, in the order the lines show: the draw,
/// then the 2 damage at bob, which resolves first.
#[test]
fn two_modal_triggers_of_one_name_take_a_mode_each_from_their_own_lines() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Test Dread Imp].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice puts a triggered ability from [Test Dread Imp] onto the stack (You draw a card and you lose 1 life.).
        alice draws a card with [Test Dread Imp].
        alice casts [Test Dread Imp].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        alice puts a triggered ability from [Test Dread Imp] onto the stack (You draw a card and you lose 1 life.).
        alice puts a triggered ability from [Test Dread Imp] onto the stack (This creature deals 2 damage to any target and you gain 2 life.) targeting bob.
        alice draws a card with [Test Dread Imp].
        Turn 3: bob
        bob draws a card.
        bob plays [Plains].
        alice has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(game.player(BOB).life(), 18);
    assert_eq!(game.player(ALICE).life(), 20 - 1 - 1 + 2);
}

/// CR 723.3c: a spell named as a card of its own, Test Trick, cast while
/// alice's Test Trick Goblin is prepared with it, is that copy, cast from
/// exile before a card in hand as the log can't say which: the Goblin is
/// unprepared, so the next "prepares" line can be (CR 723.3a).
#[test]
fn a_spell_named_as_a_card_of_its_own_is_cast_from_a_prepared_copy_first() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Test Trick Goblin].
        [Test Trick Goblin] prepares Test Trick
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Test Trick].
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.prepared(ALICE).is_empty());
    assert!(game.exile().is_empty());
    assert_eq!(game.player(ALICE).life(), 21);
}

/// The same Test Trick cast from alice's hand, her Test Trick Goblin left
/// prepared (CR 723.3c: she may cast the copy, or not): taken for the
/// copy, her hand would hold eight at her fifth turn's cleanup, and no
/// line discards, so the replay goes back and casts the card in hand.
#[test]
fn a_spell_named_as_a_prepared_copy_is_cast_from_hand_when_what_follows_says_so() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Test Trick Goblin].
        [Test Trick Goblin] prepares Test Trick
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice casts [Test Trick].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        Turn 4: bob
        bob draws a card.
        bob plays [Forest].
        Turn 5: alice
        alice draws a card.
        Turn 5: bob
        bob draws a card.
        bob plays [Forest].
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.prepared(ALICE).len(), 1);
    assert_eq!(game.player(ALICE).hand().len(), 7);
}

/// Test Choosy Imp, a modal "{T}: Choose one —" for {B}, cast on alice's
/// first turn, and `activation` the line activating it on her second.
fn choosy_imp(activation: &str) -> Replay {
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Test Choosy Imp].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        {activation}
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
    "
    );
    run(&lines).1
}

/// CR 602.2b, 601.2b: the mode of a modal activated ability is the one its
/// line quotes after "choosing", or, quoting none, its text: "You lose 1
/// life." takes alice to 19, "You gain 2 life." to 22.
#[test]
fn a_modal_activated_ability_s_mode_is_read_from_its_line() {
    let r = choosy_imp(
        "alice activates an ability of [Test Choosy Imp] (Choose one ) choosing \"You lose 1 life.\".",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.unwrap().player(ALICE).life(), 19);

    let r = choosy_imp("alice activates an ability of [Test Choosy Imp] (You gain 2 life.)");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.unwrap().player(ALICE).life(), 22);
}

/// A line saying none of the ability's bullets says no mode: the replay
/// stops by name rather than take the first.
#[test]
fn a_modal_activated_ability_s_line_saying_no_mode_stops() {
    let r = choosy_imp("alice activates an ability of [Test Choosy Imp] (Choose one ...)");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Unfollowed {
            event: "the mode of a modal activated ability no line says".into(),
            card: Some("Test Choosy Imp".into()),
        }),
        "{:?}",
        r.trace
    );
}

/// `name`, cast on alice's first turn, and on her second the line of its
/// "When this artifact is put into a graveyard from the battlefield"
/// trigger with no line putting it there.
fn graveyard_trigger_unexplained(name: &str) -> Replay {
    trigger_unexplained(
        name,
        "When this artifact is put into a graveyard from the battlefield, draw a card.",
    )
}

/// As `graveyard_trigger_unexplained`, of the trigger with text `said`.
fn trigger_unexplained(name: &str, said: &str) -> Replay {
    let lines = format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        alice casts [{name}].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        alice plays [Plains].
        alice puts a triggered ability from [{name}] onto the stack ({said}).
        alice draws a card with [{name}].
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
    "
    );
    run(&lines).1
}

/// CR 605.3b: Terrarion's "{2}, {T}, Sacrifice this artifact: Add two mana
/// in any combination of colors." is a mana ability no line shows, so its
/// graveyard trigger's line with Terrarion still on the battlefield stops
/// by name. Implement of Improvement's "{W}, Sacrifice this artifact: You
/// gain 2 life." is no mana ability and would print a line, so the same
/// line diverges; so does it of an artifact whose mana ability sacrifices
/// nothing, of one whose mana ability sacrifices it but whose trigger
/// isn't on going to a graveyard, or is on another's, of the trigger of
/// such a card the line reads as its other one, and of bob's Terrarion
/// for alice's line.
#[test]
fn a_graveyard_trigger_of_a_permanent_its_own_mana_ability_sacrifices_stops_by_name() {
    let r = graveyard_trigger_unexplained("Terrarion");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Unfollowed {
            event: "a trigger of a permanent its own mana ability may have sacrificed, no line \
                    activating it"
                .into(),
            card: Some("Terrarion".into()),
        }),
        "{:?}",
        r.trace
    );
    for r in [
        graveyard_trigger_unexplained("Implement of Improvement"),
        graveyard_trigger_unexplained("Test Gilded Bauble"),
        trigger_unexplained(
            "Test Petal Charm",
            "Whenever you cast an instant spell, draw a card.",
        ),
        trigger_unexplained(
            "Test Grim Bauble",
            "Whenever another artifact you control is put into a graveyard from the battlefield, draw a card.",
        ),
        trigger_unexplained(
            "Test Twin Terrarion",
            "Whenever you cast an instant spell, draw a card.",
        ),
        run("
            alice chooses to play first.
            alice begins the game with seven cards in hand.
            bob begins the game with seven cards in hand.
            Turn 1: alice
            alice skips their draw step.
            alice plays [Plains].
            Turn 1: bob
            bob draws a card.
            bob plays [Plains].
            bob casts [Terrarion].
            Turn 2: alice
            alice draws a card.
            alice plays [Plains].
            alice puts a triggered ability from [Terrarion] onto the stack (When this artifact is put into a graveyard from the battlefield, draw a card.).
            alice draws a card with [Terrarion].
            Turn 2: bob
            bob draws a card.
            alice has conceded from the game.
        ")
        .1,
    ] {
        assert!(
            matches!(
                r.end.stop(),
                Some(Stop::Diverged(Divergence::Untriggered { .. }))
            ),
            "{:?} {:?}",
            r.end,
            r.trace
        );
    }
}

/// Bob discards a card to pay for its own ability: channel's, which works
/// from a hand (CR 113.6m). With alice's Grizzly Bears on the stack, the
/// line is that activation, in response, not a search for a permanent
/// that gives up.
#[test]
fn a_card_discarded_for_its_own_ability_is_activated_from_a_hand() {
    let channeler = face(
        "Test Channeler",
        "Land",
        "",
        "{T}: Add {U}.\nChannel — {U}, Discard this card: Draw a card.",
        &[],
    );
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        bob discards [Test Channeler].
        bob activates an ability of [Test Channeler] (Draw a card.)
    ",
        &mut |n| {
            if n == "Test Channeler" {
                Some(channeler.clone())
            } else {
                cards(n)
            }
        },
        &[],
    );
    assert!(
        r.trace
            .iter()
            .any(|t| t.entry == 11 && t.did.contains("from the hand (CR 113.6m)")),
        "{:?} {:#?}",
        r.end,
        r.trace
    );
    // Another card discarded is no sign of where the ability is: the
    // replay looks for its permanent, as before.
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        bob discards [Island].
        bob activates an ability of [Test Channeler] (Draw a card.)
    ",
        &mut |n| {
            if n == "Test Channeler" {
                Some(channeler.clone())
            } else {
                cards(n)
            }
        },
        &[],
    );
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("diverged: NeverOffered".to_string())
    );
    // Nor is a card discarded for an ability costing "Discard a card": it
    // may be paying for a permanent of its name, which is looked for.
    let looter = face(
        "Test Looter",
        "Land",
        "",
        "{T}: Add {U}.\nDiscard a card: Draw a card.",
        &[],
    );
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        bob discards [Test Looter].
        bob activates an ability of [Test Looter] (Draw a card.)
    ",
        &mut |n| {
            if n == "Test Looter" {
                Some(looter.clone())
            } else {
                cards(n)
            }
        },
        &[],
    );
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("diverged: NeverOffered".to_string())
    );
}

/// CR 505.1a, 118.12: Ashling, Rekindled's "you may pay {U}. If you do,
/// transform Ashling." at alice's first main phase, with an Island to pay
/// it and no line saying it transformed, is declined. Paying would turn up
/// a back face the engine refuses, which is no way to go back to, never
/// the payment called illegal.
#[test]
fn a_may_pay_whose_payment_the_engine_refuses_is_declined() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Ashling, Rekindled].
        alice puts a triggered ability from [Ashling, Rekindled] onto the stack (Whenever this creature enters or transforms into Ashling, Rekindled, you may discard a card. If you ...).
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice puts a triggered ability from [Ashling, Rekindled] onto the stack (At the beginning of your first main phase, you may pay {U}. If you do, transform Ashling.).
        alice plays [Island].
        bob has conceded from the game.
    ");
    assert_eq!(r.end.stop().map(Stop::kind), None, "{:?}", r.end);
}

/// Valakut's shape: a creature counting Islands as one enters, so the
/// Polluted Delta that found a Swamp turns earlier should have found an
/// Island. Its text names a Swamp too, in an ability no line uses, so the
/// land types it names don't tell the Delta's two finds apart and the
/// Swamp, the colour alice's spells need, is still tried first.
fn isle_imp() -> CardText {
    CardText {
        pt: Some(pt(1, 1)),
        ..face(
            "Test Isle Imp",
            "Creature — Imp",
            "{B}",
            "Whenever an Island you control enters, if you control two or more other Islands, you gain 1 life.\n\
             {5}, Sacrifice a Swamp: You gain 1 life.",
            &[Color::Black],
        )
    }
}

/// `isle_imp` naming only the Islands it counts.
fn island_counting_imp() -> CardText {
    CardText {
        pt: Some(pt(1, 1)),
        ..face(
            "Test Isle Imp",
            "Creature — Imp",
            "{B}",
            "Whenever an Island you control enters, if you control two or more other Islands, you gain 1 life.",
            &[Color::Black],
        )
    }
}

/// The same, triggering on a land becoming tapped too (City of Brass's
/// event), which a payment tapping one explains.
fn tapping_isle_imp() -> CardText {
    CardText {
        pt: Some(pt(1, 1)),
        ..face(
            "Test Isle Imp",
            "Creature — Imp",
            "{B}",
            "Whenever an Island you control enters, if you control two or more other Islands, you gain 1 life.\n\
             Whenever a Plains you control becomes tapped, you lose 1 life.\n\
             {5}, Sacrifice a Swamp: You gain 1 life.",
            &[Color::Black],
        )
    }
}

/// The Delta's find first tried is a Swamp, the colour alice's spells
/// need; three Test Tricks after it are each paid one of several ways.
const ISLE_IMP_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Test Isle Imp].
        Turn 1: bob
        bob plays [Plains].
        Turn 2: alice
        alice plays [Polluted Delta].
        alice activates an ability of [Polluted Delta] ( Search your library for an Island or Swamp card, put it onto the battlefield, then shuffle.).
        alice casts [Test Trick].
        Turn 2: bob
        bob plays [Plains].
        Turn 3: alice
        alice plays [Island].
        alice casts [Test Trick].
        alice casts [Test Trick].
        Turn 3: bob
        bob plays [Plains].
        Turn 4: alice
        alice plays [Island].
        alice puts a triggered ability from [Test Isle Imp] onto the stack (Whenever an Island you control enters, if you control two or more other Islands, you gain 1 life.).
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

/// As `ISLE_IMP_LOG`, Karplusan Forest among the lands that pay the
/// Test Tricks, its coloured mana dealing alice 1 damage.
const PAINFUL_ISLE_IMP_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Test Isle Imp].
        Turn 1: bob
        bob plays [Plains].
        Turn 2: alice
        alice plays [Polluted Delta].
        alice activates an ability of [Polluted Delta] ( Search your library for an Island or Swamp card, put it onto the battlefield, then shuffle.).
        Turn 2: bob
        bob plays [Plains].
        Turn 3: alice
        alice plays [Karplusan Forest].
        alice casts [Test Trick].
        alice casts [Test Trick].
        Turn 3: bob
        bob plays [Plains].
        Turn 4: alice
        alice plays [Island].
        alice casts [Test Trick].
        alice casts [Test Trick].
        Turn 4: bob
        bob plays [Plains].
        Turn 5: alice
        alice plays [Island].
        alice puts a triggered ability from [Test Isle Imp] onto the stack (Whenever an Island you control enters, if you control two or more other Islands, you gain 1 life.).
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

fn isle_imp_replay(imp: fn() -> CardText, backtracks: usize) -> Replay {
    isle_imp_replay_of(ISLE_IMP_LOG, imp, backtracks)
}

fn isle_imp_replay_of(log_lines: &str, imp: fn() -> CardText, backtracks: usize) -> Replay {
    let body: String = log_lines
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            if l.starts_with("Winner:") {
                format!("{l}\n")
            } else {
                format!("[12:00:00] {l}\n")
            }
        })
        .collect();
    let text = format!("Freeform\ntest\nTourney\nalice,bob\n== Game 1 (1) ==\n[Time] 0\n{body}");
    let m = log::parse(&text).unwrap();
    let g = m.games[0].clone();
    replay_searching(
        &m,
        &g,
        &mut |n| match n {
            "Test Isle Imp" => Some(imp()),
            n => cards(n),
        },
        &[],
        backtracks,
    )
}

/// A permanent later lines show triggering that counts a basic land
/// type ("two or more other Islands") makes a find of that type the first
/// tried: the Delta finds the Island with no going back at all.
#[test]
fn a_land_type_a_later_trigger_counts_is_found_first() {
    let r = isle_imp_replay(island_counting_imp, 0);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "found Island, from the hidden library"),
        "{:?}",
        r.trace
    );
}

/// A land whose own trigger counts what enters: a find putting a Test
/// Beacon onto the battlefield is what makes the Mountain played after it
/// trigger twice. alice played a Beacon from her hand, so no line leaves
/// one unexplained; the Beacon the later lines show triggering is still
/// tried before the Mountain its text names, which would have triggered
/// the first Beacon unlogged as it entered.
fn beacon() -> CardText {
    face(
        "Test Beacon",
        "Land",
        "",
        "Whenever a Mountain you control enters, you gain 1 life.",
        &[],
    )
}

fn finder() -> CardText {
    face(
        "Test Finder",
        "Land",
        "",
        "{T}, Sacrifice this land: Search your library for a land card, put it onto the battlefield, then shuffle.",
        &[],
    )
}

const BEACON_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Test Beacon].
        Turn 1: bob
        bob plays [Plains].
        Turn 2: alice
        alice plays [Test Finder].
        alice activates an ability of [Test Finder] (Search your library for a land card, put it onto the battlefield, then shuffle.)
        Turn 2: bob
        bob plays [Plains].
        Turn 3: alice
        alice plays [Mountain].
        alice puts a triggered ability from [Test Beacon] onto the stack (Whenever a Mountain you control enters, you gain 1 life.).
        alice puts a triggered ability from [Test Beacon] onto the stack (Whenever a Mountain you control enters, you gain 1 life.).
        bob has conceded from the game.
    ";

fn beacon_replay(backtracks: usize) -> Replay {
    let body: String = BEACON_LOG
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| format!("[12:00:00] {l}\n"))
        .collect();
    let text = format!("Freeform\ntest\nTourney\nalice,bob\n== Game 1 (1) ==\n[Time] 0\n{body}");
    let m = log::parse(&text).unwrap();
    let g = m.games[0].clone();
    assert_eq!(g.unrecognised().count(), 0, "{:?}", g.entries);
    replay_searching(
        &m,
        &g,
        &mut |n| match n {
            "Test Beacon" => Some(beacon()),
            "Test Finder" => Some(finder()),
            n => cards(n),
        },
        &[],
        backtracks,
    )
}

/// Hour of Promise's two Valakuts, each triggering for the Cinder Glade
/// after: a search's find that enters is first a permanent later lines
/// show triggering, with no going back.
#[test]
fn a_find_that_enters_is_first_what_later_lines_show_triggering() {
    let r = beacon_replay(0);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "found Test Beacon, from the hidden library"),
        "{:?}",
        r.trace
    );
}

/// As `run_with`, going back at most `backtracks` times.
fn searching(
    lines: &str,
    cards: &mut dyn FnMut(&str) -> Option<CardText>,
    backtracks: usize,
) -> Replay {
    let body: String = lines
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| format!("[12:00:00] {l}\n"))
        .collect();
    let text = format!("Freeform\ntest\nTourney\nalice,bob\n== Game 1 (1) ==\n[Time] 0\n{body}");
    let m = log::parse(&text).unwrap();
    let g = m.games[0].clone();
    assert_eq!(g.unrecognised().count(), 0, "{:?}", g.entries);
    replay_searching(&m, &g, cards, &[], backtracks)
}

/// Goblin Engineer's shape: a search putting its find into a graveyard,
/// Squee's upkeep trigger the next turn from there, a Memnite cast
/// between. With `to` "graveyard" Squee, never cast and later triggering,
/// is tried first, before the Memnite cast earlier, with no going back;
/// with `to` "hand" the Memnite cast is still tried first. `searched` is
/// the search and where it puts what it finds.
fn entombed(searched: &str) -> Replay {
    let entomber = face(
        "Test Entomber",
        "Land",
        "",
        &format!("{{T}}, Sacrifice this land: Search your library for {searched}, then shuffle."),
        &[],
    );
    let said = format!("Search your library for {searched}, then shuffle.");
    searching(
        &format!(
            "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Test Entomber].
        alice activates an ability of [Test Entomber] ({said})
        alice casts [Memnite].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice puts triggered ability from [Squee, Goblin Nabob] onto the stack (At the beginning of your upkeep, you may return Squee, Goblin Nabob from your graveyard to your hand.).
        [Squee, Goblin Nabob] is returned to alice's hand from the graveyard.
        alice draws a card.
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        "
        ),
        &mut |n| match n {
            "Test Entomber" => Some(entomber.clone()),
            n => cards(n),
        },
        0,
    )
}

#[test]
fn a_find_into_a_graveyard_is_first_what_later_lines_show_acting() {
    let first_find = |r: &Replay| {
        r.trace
            .iter()
            .find(|t| t.did.starts_with("found "))
            .map(|t| t.did.clone())
    };
    let r = entombed("a creature card, put it into your graveyard");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(
        first_find(&r).as_deref(),
        Some("found Squee, Goblin Nabob, from the hidden library")
    );
    // A search for several cards orders each find the same way.
    let r = entombed("up to two creature cards, put them into your graveyard");
    assert_eq!(
        first_find(&r).as_deref(),
        Some("found Squee, Goblin Nabob, from the hidden library"),
        "{:?}",
        r.trace
    );
}

#[test]
fn a_find_into_a_hand_is_not_first_what_later_lines_show_acting() {
    let r = entombed("a creature card, put it into your hand");
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "found Memnite, from the hidden library"),
        "{:?}",
        r.trace
    );
    // Squee in the hand doesn't trigger from the graveyard, and with no
    // going back the replay can't try another find.
    assert_eq!(
        r.end.stop(),
        Some(&Stop::GaveUp(Divergence::Untriggered {
            card: "Squee, Goblin Nabob".into()
        })),
        "{:?}",
        r.trace
    );
}

/// A find into a hand isn't ordered by the land types a later trigger
/// counts: a line playing it names it, so the Swamp alice's spells need
/// is still the first tried, though the Test Isle Imp counts Islands.
#[test]
fn a_find_into_a_hand_keeps_the_colour_its_player_needs_first() {
    let tutor = face(
        "Test Tutor",
        "Sorcery",
        "{B}",
        "Search your library for a land card, put it into your hand, then shuffle.",
        &[Color::Black],
    );
    let r = searching(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        alice casts [Test Isle Imp].
        Turn 1: bob
        bob plays [Plains].
        Turn 2: alice
        alice plays [Island].
        alice casts [Test Tutor].
        Turn 2: bob
        bob plays [Plains].
        Turn 3: alice
        alice plays [Island].
        Turn 3: bob
        bob plays [Plains].
        Turn 4: alice
        alice plays [Island].
        alice puts a triggered ability from [Test Isle Imp] onto the stack (Whenever an Island you control enters, if you control two or more other Islands, you gain 1 life.).
        bob has conceded from the game.
        ",
        &mut |n| match n {
            "Test Isle Imp" => Some(island_counting_imp()),
            "Test Tutor" => Some(tutor.clone()),
            n => cards(n),
        },
        0,
    );
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "found Swamp, from the hidden library"),
        "{:?}",
        r.trace
    );
}

/// A trigger that never came, of a card no tapping triggers, is no
/// reason to pay the spells since the search otherwise: going back goes
/// straight to the Delta and finds the Island in two retries, where
/// trying the Test Tricks' other payments first takes 24.
#[test]
fn an_untriggered_count_goes_back_to_the_search_past_the_payments() {
    let r = isle_imp_replay(isle_imp, 8);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "chose again: found Island, from the hidden library"),
        "{:?}",
        r.trace
    );
}

/// Of a card a tapping triggers, a payment is a reason still: the
/// payments' other ways are tried first, and eight retries run out
/// before the Delta's (24 do).
#[test]
fn an_untriggered_card_that_triggers_on_tapping_goes_back_to_the_payments() {
    let r = isle_imp_replay(tapping_isle_imp, 8);
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::GaveUp(_),
                ..
            }
        ),
        "{:?}",
        r.end
    );
    assert!(
        !r.trace.iter().any(|t| t.did.contains("found Island")),
        "{:?}",
        r.trace
    );
}

/// Of ways of paying that differ in more than which lands tap, here in
/// Karplusan Forest's 1 damage, any is reason still: damage, life paid,
/// a counter or a sacrifice can trigger as a tapping does, so the
/// payments' other ways are tried before the Delta's, and eight retries
/// run out.
#[test]
fn an_untriggered_count_goes_back_to_a_payment_that_deals_damage() {
    let r = isle_imp_replay_of(PAINFUL_ISLE_IMP_LOG, isle_imp, 8);
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::GaveUp(_),
                ..
            }
        ),
        "{:?}",
        r.end
    );
    assert!(
        !r.trace.iter().any(|t| t.did.contains("found Island")),
        "{:?}",
        r.trace
    );
}

/// CR 701.53a, 111.10i: Chrome Host Seedshark's trigger on a Test Trick,
/// mana value 1, incubates 1: an Incubator token with one +1/+1 counter,
/// which its own "{2}: Transform this token." turns into a 0/0 Phyrexian
/// artifact creature, 1/1 with the counter, declared attacking the next
/// turn by the back face's name.
const INCUBATE_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob plays [Plains].
        Turn 2: alice
        alice plays [Island].
        Turn 2: bob
        bob plays [Plains].
        Turn 3: alice
        alice plays [Island].
        alice casts [Chrome Host Seedshark].
        Turn 3: bob
        bob plays [Plains].
        Turn 4: alice
        alice plays [Island].
        alice casts [Test Trick].
        alice puts triggered ability from [Chrome Host Seedshark] onto the stack (Whenever you cast a noncreature spell, incubate X, where X is that spell's mana value.).
        alice incubates COUNT.
        alice activates an ability of [Incubator Token] (Transform this token.)
        [Incubator Token] transforms into [Phyrexian Token].
        Turn 4: bob
        bob plays [Plains].
        Turn 5: alice
        bob is being attacked by [Phyrexian Token]
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

#[test]
fn an_incubator_enters_with_its_counters_and_transforms_into_a_phyrexian() {
    let (_, r) = run(&INCUBATE_LOG.replace("COUNT", "1"));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.as_ref().expect("played");
    let phyrexian = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|c| c.is_called("Phyrexian Token"))
        })
        .map(|(o, _)| *o)
        .expect("the Incubator is on the battlefield");
    let chars = &game.characteristics()[&phyrexian];
    assert!(chars.is(CardType::Artifact) && chars.is(CardType::Creature));
    assert!(chars.colors.is_empty());
    assert_eq!(game.counters_on(phyrexian, &Counter::PlusOne), 1);
    assert_eq!(chars.pt, Some(pt(1, 1)));
}

/// The log's count is the spell's mana value: 2 for a mana value 1 spell
/// is the engine's game disagreeing.
#[test]
fn an_incubate_of_another_count_diverges() {
    let (_, r) = run(&INCUBATE_LOG.replace("COUNT", "2"));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Incubated {
                    log: 2,
                    engine: Some(1)
                }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// A double-faced token is called by the face up: once the Incubator is a
/// Phyrexian, an attack by the front's name is none the engine offers.
#[test]
fn a_transformed_incubator_isnt_called_by_its_front() {
    let (_, r) = run(&INCUBATE_LOG.replace("COUNT", "1").replace(
        "attacked by [Phyrexian Token]",
        "attacked by [Incubator Token]",
    ));
    assert!(
        matches!(&r.end, End::Stopped {
            stop: Stop::Diverged(Divergence::NeverOffered { what }),
            ..
        } if what == "attack with Incubator Token"),
        "{:?}",
        r.end
    );
}

/// Nor is one activated by it: no Incubator is front up to activate.
#[test]
fn a_transformed_incubator_isnt_activated_by_its_front() {
    let (_, r) = run(&INCUBATE_LOG.replace("COUNT", "1").replace(
        "        Turn 4: bob\n",
        "        alice activates an ability of [Incubator Token] (Transform this token.)\n        Turn 4: bob\n",
    ));
    assert!(
        matches!(&r.end, End::Stopped {
            stop: Stop::Unfollowed { event, card: Some(card) },
            ..
        } if event == "Activates of a card not on the battlefield" && card == "Incubator Token"),
        "{:?}",
        r.end
    );
}

/// CR 508.4: Kinscaer Sentry's attack trigger puts Grizzly Bears, mana
/// value 2 and so no more than the 2 attacking creatures alice controls
/// once the Sentry attacks beside another, onto the battlefield tapped and
/// attacking bob, never declared an attacker; the Sentry already
/// attacking isn't the card put.
const SENTRY_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Plains].
        alice casts [Kinscaer Sentry].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Plains].
        alice casts [Savannah Lions].
        Turn 3: bob
        bob plays [Island].
        Turn 4: alice
        alice plays [Plains].
        bob is being attacked by [Kinscaer Sentry] and [Savannah Lions]
        alice puts a triggered ability from [Kinscaer Sentry] onto the stack (Whenever this creature attacks, you may put a creature card with mana value X or less from your hand...).
        alice puts [PUT] onto the battlefield attacking bob
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

#[test]
fn kinscaer_sentry_puts_a_card_from_hand_onto_the_battlefield_attacking() {
    let (_, r) = run(&SENTRY_LOG.replace("PUT", "Grizzly Bears"));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.as_ref().expect("played");
    let attacks = game.attacks();
    let bears = game
        .permanents()
        .iter()
        .find(|(_, p)| game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears"))
        .map(|(o, _)| *o)
        .expect("the Bears entered");
    assert!(attacks.contains(&(bears, BOB)), "{attacks:?}");
    assert!(game.permanents()[&bears].tapped);
}

/// Exalted Angel's mana value, 6, is more than the 2 attacking creatures
/// alice controls: the trigger can't put it, and the replay stops at the
/// line naming it (the way that declines the "may" can't follow it
/// either, a stop of its own).
#[test]
fn kinscaer_sentry_cant_put_a_card_above_the_attackers_it_counts() {
    let (_, r) = run(&SENTRY_LOG.replace("PUT", "Exalted Angel"));
    assert!(
        matches!(&r.end, End::Stopped { entry: 20, .. }),
        "{:?}",
        r.end
    );
    let game = r.game.as_ref().expect("played");
    assert!(!game
        .permanents()
        .values()
        .any(|p| game.card(p.card).is_some_and(|c| c.name == "Exalted Angel")));
}

/// A card the engine refuses that the line names as put is refused by
/// name there (Student of Warfare's level up), never the engine
/// disagreeing.
#[test]
fn kinscaer_sentry_putting_a_refused_card_stops_at_its_refusal() {
    let (_, r) = run(&SENTRY_LOG.replace("PUT", "Student of Warfare"));
    let End::Stopped { entry: 20, stop } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Refused { card, .. } if card == "Student of Warfare"),
        "{stop:?}"
    );
}

/// CR 107.14, 122.1: Tune the Narrative's "You get {E}{E}" puts two energy
/// counters on its caster as it resolves, which the line after its draw
/// shows.
const ENERGY_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Tune the Narrative].
        alice draws a card with [Tune the Narrative].
        alice puts COUNT energy counters on alice.
        Turn 1: bob
        bob plays [Plains].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

#[test]
fn you_get_energy_puts_energy_counters_on_you() {
    let (_, r) = run(&ENERGY_LOG.replace("COUNT", "two"));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.as_ref().expect("played");
    assert_eq!(game.player(PlayerId(0)).energy(), 2);
    assert_eq!(game.player(PlayerId(1)).energy(), 0);
}

/// Energy the log shows and the engine never gave is the engine's game
/// disagreeing.
#[test]
fn more_energy_than_the_spell_gives_diverges() {
    let (_, r) = run(&ENERGY_LOG.replace("COUNT", "three"));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { what }),
                ..
            } if what.contains("energy")
        ),
        "{:?}",
        r.end
    );
}

/// CR 107.14, 601.2c: Galvanic Discharge's "Choose target creature or
/// planeswalker" is its target, chosen as it is cast; it gives three
/// energy, then "you may pay any amount of {E}", the line after showing
/// how many came off, and deals that much damage to the Grizzly Bears.
const DISCHARGE_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Mountain].
        Turn 2: bob
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice casts [Galvanic Discharge] targeting [Grizzly Bears].
        alice puts three energy counters on alice.
        PAID
        Turn 3: bob
        bob plays [Forest].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

fn bears_on_battlefield(r: &Replay) -> bool {
    let game = r.game.as_ref().expect("played");
    game.permanents().values().any(|p| {
        game.card(p.card)
            .is_some_and(|c| c.is_called("Grizzly Bears"))
    })
}

#[test]
fn energy_paid_is_the_damage_dealt() {
    let (_, r) =
        run(&DISCHARGE_LOG.replace("PAID", "alice removes two energy counters from alice."));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.as_ref().unwrap().player(PlayerId(0)).energy(), 1);
    assert!(!bears_on_battlefield(&r), "{:?}", r.trace);
}

#[test]
fn energy_paid_short_of_toughness_leaves_the_creature() {
    let (_, r) = run(&DISCHARGE_LOG.replace("PAID", "alice removes an energy counter from alice."));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.as_ref().unwrap().player(PlayerId(0)).energy(), 2);
    assert!(bears_on_battlefield(&r), "{:?}", r.trace);
}

/// No line removing energy: none was paid, and no damage dealt.
#[test]
fn no_energy_removed_is_none_paid() {
    let (_, r) = run(&DISCHARGE_LOG.replace("PAID", ""));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(r.game.as_ref().unwrap().player(PlayerId(0)).energy(), 3);
    assert!(bears_on_battlefield(&r), "{:?}", r.trace);
}

/// More energy than the player has is no payment the engine offers.
#[test]
fn more_energy_than_they_have_diverges() {
    let (_, r) =
        run(&DISCHARGE_LOG.replace("PAID", "alice removes four energy counters from alice."));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { what }),
                ..
            } if what.contains("energy paid")
        ),
        "{:?}",
        r.end
    );
}

/// Energy removed when no instruction asks for a payment (a cost's, the
/// engine running no {E} cost yet) is no line the payment arm reads: it
/// stops the replay by name.
#[test]
fn energy_removed_with_no_payment_asked_stops() {
    let (_, r) = run(&ENERGY_LOG.replace(
        "COUNT energy counters on alice.",
        "two energy counters on alice.\n        alice removes an energy counter from alice.",
    ));
    let End::Stopped { entry, stop } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert_eq!(*entry, 7, "{:?}", r.trace);
    assert!(
        matches!(stop, Stop::Unfollowed { event, .. } if event != "energy counters removed from a player"),
        "{stop:?}"
    );
}

/// CR 119.3: Aria of Flame's "When this enchantment enters, each opponent
/// gains 10 life." gains its caster's opponent 10, and its caster none.
#[test]
fn each_opponent_gains_life_and_its_controller_none() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Mountain].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Mountain].
        alice casts [Aria of Flame].
        alice puts triggered ability from [Aria of Flame] onto the stack (When Aria of Flame enters, each opponent gains 10 life.).
        Turn 3: bob
        bob plays [Forest].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.as_ref().expect("played");
    assert_eq!(game.player(PlayerId(1)).life(), 30);
    assert_eq!(game.player(PlayerId(0)).life(), 20);
}

/// CR 705.2, 112.2, 608.3a: Invert Polarity's "Choose target spell, then
/// flip a coin. If you win the flip, gain control of that spell and you
/// may choose new targets for it. If you lose the flip, counter that
/// spell." at bob's Grizzly Bears: the log's call and side up, or who won,
/// say how the flip came out.
const POLARITY_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Island].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Mountain].
        Turn 3: bob
        bob plays [Forest].
        bob casts [Grizzly Bears].
        alice casts [Invert Polarity] targeting [Grizzly Bears].
        FLIP
        Turn 4: alice
        alice plays [Island].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

fn bears_controller(r: &Replay) -> Option<PlayerId> {
    let game = r.game.as_ref().expect("played");
    let chars = game.characteristics();
    game.permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|c| c.is_called("Grizzly Bears"))
        })
        .map(|(o, _)| chars[o].controller)
}

#[test]
fn a_lost_coin_flip_counters_the_spell() {
    let (_, r) = run(&POLARITY_LOG.replace(
        "FLIP",
        "alice chooses heads.\n        alice flipped a tails.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(bears_controller(&r), None, "{:?}", r.trace);
}

#[test]
fn a_won_coin_flip_takes_the_spell_and_its_permanent() {
    let (_, r) = run(&POLARITY_LOG.replace(
        "FLIP",
        "alice chooses 'heads'.\n        alice won the flip.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(bears_controller(&r), Some(PlayerId(0)), "{:?}", r.trace);
}

/// A call matching the side up is a win, in the older lines too.
#[test]
fn a_call_matching_the_side_up_wins() {
    let (_, r) = run(&POLARITY_LOG.replace(
        "FLIP",
        "alice chooses tails.\n        alice flipped a tails.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert_eq!(bears_controller(&r), Some(PlayerId(0)), "{:?}", r.trace);
}

/// No line says how the flip came out: the replay can't, and stops by
/// name.
#[test]
fn a_coin_flip_no_line_shows_stops_by_name() {
    let (_, r) = run(&POLARITY_LOG.replace("FLIP\n", ""));
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, .. },
                ..
            } if event.contains("coin flip")
        ),
        "{:?}",
        r.end
    );
}

/// A won flip taking a spell with a target: whether new targets were
/// chosen is nothing the engine asks, so it refuses by name.
#[test]
fn new_targets_for_a_spell_with_targets_are_refused() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob plays [Mountain].
        Turn 2: alice
        alice plays [Island].
        Turn 2: bob
        bob plays [Mountain].
        Turn 3: alice
        alice plays [Mountain].
        Turn 3: bob
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting alice.
        alice casts [Invert Polarity] targeting [Lightning Bolt].
        alice won the flip.
        Turn 4: alice
        alice plays [Island].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.trace)
    };
    assert!(
        matches!(stop, Stop::Refused { card, node, .. } if card == "Invert Polarity"
            && node == "new targets for a spell with targets"),
        "{stop:?}"
    );
}

/// The flip's lines come after another spell of the flipper's: they are
/// no answer to this flip, which no line shows, so the replay stops by
/// name rather than reading them.
#[test]
fn a_flip_after_another_spell_is_no_answer() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Island].
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice plays [Mountain].
        Turn 3: bob
        bob plays [Forest].
        Turn 4: alice
        alice plays [Mountain].
        Turn 4: bob
        bob plays [Forest].
        bob casts [Grizzly Bears].
        alice casts [Invert Polarity] targeting [Grizzly Bears].
        alice casts [Lightning Bolt] targeting bob.
        alice won the flip.
        Turn 5: alice
        alice plays [Island].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Unfollowed { event, .. },
                ..
            } if event.contains("coin flip, which no line shows")
        ),
        "{:?}",
        r.end
    );
}

/// CR 603.12, 608.2d: Ill-Timed Explosion's "Draw two cards. Then you may
/// discard two cards. When you do, Ill-Timed Explosion deals X damage to
/// each creature, where X is the greatest mana value among cards
/// discarded this way." declined: nothing is discarded and no trigger
/// made.
const EXPLOSION_LOG: &str = "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice plays [Mountain].
        Turn 2: bob
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice plays [Island].
        Turn 3: bob
        bob plays [Forest].
        Turn 4: alice
        alice plays [Mountain].
        alice casts [Ill-Timed Explosion].
        alice draws two cards with [Ill-Timed Explosion].
        CHOICE
        Turn 4: bob
        bob plays [Forest].
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ";

#[test]
fn a_declined_discard_makes_no_reflexive_trigger() {
    let (_, r) = run(&EXPLOSION_LOG.replace(
        "CHOICE",
        "alice chooses not to use [Ill-Timed Explosion]'s ability.",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(bears_on_battlefield(&r), "{:?}", r.trace);
}

/// Taken, the discards are its, and the reflexive trigger put on the
/// stack after the spell deals the greatest mana value discarded, Hill
/// Giant's 4, to each creature: the Grizzly Bears die.
#[test]
fn a_taken_discard_makes_the_reflexive_trigger_the_log_shows() {
    let (_, r) = run(&EXPLOSION_LOG.replace(
        "CHOICE",
        "alice chooses to use [Ill-Timed Explosion]'s ability.
        alice discards [Island].
        alice discards [Hill Giant].
        alice puts triggered ability from [Ill-Timed Explosion] onto the stack (When you discard this way, Ill-Timed Explosion deals X damage to each creature, where X is the gre...).",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(!bears_on_battlefield(&r), "{:?}", r.trace);
}

/// Damn's lines, alice casting it on her fourth turn by `cast` off two
/// Plains and two Swamps, its {B}{B} or its overload's {2}{W}{W}, with
/// Savannah Lions on her side and bob's Gladecover Scout ("Hexproof") on
/// his.
fn damn(cast: &str) -> Replay {
    damn_with("alice casts [Savannah Lions].", cast)
}

/// As `damn`, alice's first turn's cast `lions` (or none).
fn damn_with(lions: &str, cast: &str) -> Replay {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        {lions}
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Gladecover Scout].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 3: bob
        bob draws a card.
        bob plays [Forest].
        Turn 4: alice
        alice draws a card.
        alice plays [Plains].
        {cast}
        Turn 4: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    r
}

/// CR 702.96a, 702.96b: "casts [Damn] for its overload cost." pays
/// {2}{W}{W} and destroys each creature, the hexproof Gladecover Scout too,
/// which no target could have been; the other logs' "using an alternate
/// cost" says the same.
#[test]
fn an_overloaded_spell_changes_target_to_each() {
    for how in [
        "for its overload cost.",
        "for its overload cost using an alternate cost.",
    ] {
        let r = damn(&format!("alice casts [Damn] {how}"));
        assert_eq!(r.end, End::Finished, "{how}: {:?}", r.trace);
        let game = r.game.expect("set up");
        assert_eq!(on_battlefield(&game, "Savannah Lions"), 0, "{how}");
        assert_eq!(on_battlefield(&game, "Gladecover Scout"), 0, "{how}");
        // Four lands tapped: the overload cost, not {B}{B}.
        assert!(
            game.permanents().values().filter(|p| p.tapped).count() == 4,
            "{how}: {:?}",
            r.trace
        );
    }
}

/// Damn cast for its mana cost, {B}{B}, is "Destroy target creature": the one
/// target, Savannah Lions, and bob's creature left. A line that says
/// nothing of how is never taken for an overload, which the log names:
/// "casts [Test Overkill] targeting [Savannah Lions]." off four lands is
/// its {5}{B}, unpaid, though its overload's {2}{W}{W} could be.
#[test]
fn a_spell_with_overload_cast_for_its_mana_cost_has_its_target() {
    let r = damn("alice casts [Damn] targeting [Savannah Lions].");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Savannah Lions"), 0);
    assert_eq!(on_battlefield(&game, "Gladecover Scout"), 1);
    let r = damn("alice casts [Test Overkill] targeting [Savannah Lions].");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Diverged(Divergence::Unpayable { card }) if card == "Test Overkill"),
        "{stop:?}"
    );
}

/// An overload whose text change the engine can't make, "any target", is
/// carried and never offered, so a line casting the card for it stops by
/// name rather than as a cast the replay can't follow (CR 702.96a).
#[test]
fn an_overload_never_offered_is_refused_by_name() {
    let r = damn("alice casts [Test Overblast] for its overload cost.");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Refused { card, node, why }
            if card == "Test Overblast"
                && node == "keyword overload"
                && why.contains("still naming a target")),
        "{stop:?}"
    );
}

/// CR 702.96b: overloaded, a spell "won't require any targets", so Damn
/// is cast for its overload cost with only bob's hexproof Gladecover Scout
/// on the battlefield, which a cast for its mana cost couldn't target.
#[test]
fn an_overloaded_spell_is_cast_with_no_legal_target() {
    let r = damn_with("", "alice casts [Damn] for its overload cost.");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(on_battlefield(&game, "Gladecover Scout"), 0);
}

/// Alice casts Consider on her second turn, `surveiled` the lines after
/// its cast, then its draw.
fn consider(surveiled: &str) -> Replay {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Consider].
        {surveiled}
        alice draws a card with [Consider].
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    r
}

/// CR 701.25a: "Surveil 1." looks at the top card, and the log's next
/// line says where it went: "puts [Grizzly Bears] into their graveyard."
/// names the hidden card as it goes there; "puts 1 card on top of their
/// library." leaves it, and the draw after takes it.
#[test]
fn a_surveil_puts_what_the_log_says_into_the_graveyard() {
    let r = consider("alice puts [Grizzly Bears] into their graveyard.");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let graveyard: Vec<String> = game
        .player(ALICE)
        .graveyard()
        .iter()
        .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
        .collect();
    assert_eq!(graveyard, ["Grizzly Bears", "Consider"]);
    // Seven, one draw step, Consider's draw, less two Islands and Consider.
    assert_eq!(game.player(ALICE).hand().len(), 7 + 1 + 1 - 3);
    assert_eq!(game.player(ALICE).library().len(), 60 - 7 - 1 - 1 - 1);

    let r = consider("alice puts 1 card on top of their library.");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).graveyard().len(), 1, "Consider alone");
    assert_eq!(game.player(ALICE).library().len(), 60 - 7 - 1 - 1);
}

/// A surveil the log never shows the outcome of is a divergence, as is
/// one that puts more cards somewhere than the engine looked at.
#[test]
fn a_surveil_the_log_disagrees_with_diverges() {
    let r = consider("");
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Diverged(Divergence::Unlogged { what }) if what == "a surveil"),
        "{stop:?}"
    );
    let r = consider(
        "alice puts [Grizzly Bears] into their graveyard and 1 card on top of their library.",
    );
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(
            stop,
            Stop::Diverged(Divergence::Surveil { log: 2, engine: 1 })
        ),
        "{stop:?}"
    );
}

/// Alice's Test Survey, "Surveil 2.", on her second turn, `surveiled` the
/// lines after it.
fn survey(surveiled: &str) -> Replay {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice casts [Test Survey].
        {surveiled}
        Turn 2: bob
        bob draws a card.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    r
}

/// "puts 2 cards on top of their library." keeps both of a surveil 2's
/// cards (CR 701.25a); "puts [Grizzly Bears] and [Forest] into their
/// graveyard." puts both there.
#[test]
fn a_surveil_of_two_keeps_or_puts_both() {
    let r = survey("alice puts 2 cards on top of their library.");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).graveyard().len(), 1, "Test Survey alone");
    let r = survey("alice puts [Grizzly Bears] and [Forest] into their graveyard.");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).graveyard().len(), 3);
}

/// A surveil's line is printed as it resolves: one of that shape after
/// the next cast is another instruction's, so the surveil is unlogged.
#[test]
fn a_surveil_reads_no_line_past_the_next_cast() {
    let r = survey(
        "alice plays [Island].
        alice casts [Consider].
        alice puts [Grizzly Bears] into their graveyard.
        alice draws a card with [Consider].",
    );
    let End::Stopped { stop, .. } = &r.end else {
        panic!("{:?}", r.end)
    };
    assert!(
        matches!(stop, Stop::Diverged(Divergence::Unlogged { what }) if what == "a surveil"),
        "{stop:?}"
    );
}

/// Annex's control line, read before the replay has resolved it: the
/// enchanted land is followed as the caster's once the Aura has resolved
/// (CR 613.1b), the target gone back over when the one chosen isn't the
/// one whose control changed. A line giving it to the other player
/// diverges.
#[test]
fn a_control_line_printed_as_annex_is_cast_is_followed_as_it_resolves() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Plains].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Plains].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Annex] targeting [Plains].
        alice gains control of [Plains] from bob.
        bob has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let chars = game.characteristics();
    let plains: Vec<PlayerId> = game
        .permanents()
        .iter()
        .filter(|(_, p)| game.card(p.card).is_some_and(|t| t.name == "Plains"))
        .map(|(id, _)| chars[id].controller)
        .collect();
    // Her own, and the one Annex took: of the Plains to target, one the
    // log says changed control.
    assert_eq!(plains.iter().filter(|p| **p == ALICE).count(), 2);
    assert_eq!(plains.iter().filter(|p| **p == BOB).count(), 2);

    // Of a name the other player controls nothing of: no change the
    // replay can follow, not the engine disagreeing.
    let none = lines.replace(
        "alice gains control of [Plains] from bob.",
        "alice gains control of [Swamp] from bob.",
    );
    assert_ne!(none, lines);
    let (_, r) = run(&none);
    assert!(
        matches!(r.end.stop(), Some(Stop::Unfollowed { card: Some(c), .. }) if c == "Swamp"),
        "{:?}",
        r.end
    );

    let backwards = lines.replace(
        "alice gains control of [Plains] from bob.",
        "bob gains control of [Plains] from alice.",
    );
    assert_ne!(backwards, lines);
    let (_, r) = run(&backwards);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::Controller {
            card: "Plains".into()
        })),
        "{:?}",
        r.end
    );
}

/// Portent of Calamity's cards exiled one per card type are the line
/// after its reveal, unbracketed: "chooses Nissa, Who Shakes the World and
/// Island." is two of the revealed cards, a comma inside one's name. They
/// go to the hand, the rest to the graveyard (CR 205.2a, 608.2c). A line
/// naming a card not revealed stops by name.
#[test]
fn portent_of_calamity_exiles_the_cards_its_chooses_line_names() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        Turn 1: bob
        bob draws a card.
        bob plays [Plains].
        Turn 2: alice
        alice draws a card.
        alice plays [Island].
        Turn 2: bob
        bob draws a card.
        bob plays [Plains].
        Turn 3: alice
        alice draws a card.
        alice plays [Island].
        Turn 3: bob
        bob draws a card.
        bob plays [Plains].
        Turn 4: alice
        alice draws a card.
        alice plays [Island].
        alice casts [Portent of Calamity].(X is 3.)
        alice reveals 3 cards with [Portent of Calamity]: [Nissa, Who Shakes the World], [Island], and [Omen of the Sea].
        alice chooses Nissa, Who Shakes the World and Island.
        Turn 4: bob
        bob draws a card.
        bob plays [Plains].
        Turn 5: alice
        alice draws a card.
        alice plays [Island].
        alice has conceded from the game.
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let names = |cards: &imbl::Vector<chancellor_of_the_spires::game::CardId>| -> Vec<String> {
        let mut n: Vec<String> = cards
            .iter()
            .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
            .collect();
        n.sort();
        n
    };
    assert_eq!(
        names(game.player(ALICE).graveyard()),
        ["Omen of the Sea", "Portent of Calamity"]
    );
    assert!(names(game.player(ALICE).hand()).contains(&"Nissa, Who Shakes the World".to_string()));

    // Three, the list's last after ", and ".
    let three = lines.replace(
        "alice chooses Nissa, Who Shakes the World and Island.",
        "alice chooses Omen of the Sea, Nissa, Who Shakes the World, and Island.\n        alice has conceded from the game.",
    );
    assert_ne!(three, lines);
    let (_, r) = run(&three);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    assert_eq!(
        names(game.player(ALICE).graveyard()),
        ["Portent of Calamity"]
    );

    // No line: what none exiled prints is unseen, so it stops by name.
    let unsaid = lines.replace(
        "        alice chooses Nissa, Who Shakes the World and Island.\n",
        "",
    );
    assert_ne!(unsaid, lines);
    let (_, r) = run(&unsaid);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::Unlogged {
            what: "the cards exiled one per card type".into()
        })),
        "{:?}",
        r.end
    );

    // A line after another is no line of this choice.
    let later = lines.replace(
        "        alice chooses Nissa, Who Shakes the World and Island.\n        Turn 4: bob\n",
        "        Turn 4: bob\n        alice chooses Nissa, Who Shakes the World and Island.\n",
    );
    assert_ne!(later, lines);
    let (_, r) = run(&later);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::Unlogged {
            what: "the cards exiled one per card type".into()
        })),
        "{:?}",
        r.end
    );

    let wrong = lines.replace(
        "alice chooses Nissa, Who Shakes the World and Island.",
        "alice chooses Nissa, Who Shakes the World and Swamp.",
    );
    assert_ne!(wrong, lines);
    let (_, r) = run(&wrong);
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::NeverOffered {
            what: "exiling Nissa, Who Shakes the World and Swamp, of the cards revealed".into()
        })),
        "{:?}",
        r.end
    );
}

/// Giant Growth on one of alice's two Savannah Lions, no line saying
/// which, then an attack with one and bob's Holy Day: the 2 damage the log
/// says is prevented is the Lions Growth wasn't cast on, so the replay goes
/// back over Growth's target to the other Lions (CR 615.1), and a 5 shows
/// that the attacker was the one Growth was cast on.
#[test]
fn a_prevented_amount_goes_back_over_which_of_two_of_a_name_was_targeted() {
    let game = |prevented: u32| {
        format!(
            "
            alice chooses to play first.
            alice begins the game with seven cards in hand.
            bob begins the game with seven cards in hand.
            Turn 1: alice
            alice skips their draw step.
            alice plays [Plains].
            alice casts [Savannah Lions].
            Turn 1: bob
            bob draws a card.
            bob plays [Plains].
            Turn 2: alice
            alice draws a card.
            alice plays [Plains].
            alice casts [Savannah Lions].
            Turn 2: bob
            bob draws a card.
            bob plays [Plains].
            Turn 3: alice
            alice draws a card.
            alice plays [Forest].
            alice casts [Giant Growth] targeting [Savannah Lions].
            bob is being attacked by [Savannah Lions]
            bob casts [Holy Day].
            {prevented} damage caused by [Savannah Lions] to bob is prevented.
            bob has conceded from the game.
            "
        )
    };
    for prevented in [2, 5] {
        let (_, r) = run(&game(prevented));
        assert_eq!(r.end, End::Finished, "{prevented}: {:?}", r.trace);
        let game = r.game.expect("set up");
        assert_eq!(game.player(BOB).life(), 20);
        assert!(game.prevented().iter().any(|p| p.amount == prevented));
    }
}

/// Bob suspends Test Gargadon, whose ability works only while it is
/// suspended (Greater Gargadon's "Activate only if this card is
/// suspended."), and activates it with alice's Grizzly Bears on the
/// stack: a card's ability in exile, where the engine activates nothing,
/// the line followed no further by its kind, not a search for a permanent
/// of its name that gives up.
#[test]
fn a_suspended_cards_ability_is_activated_from_exile() {
    let gargadon = face(
        "Test Gargadon",
        "Creature — Beast",
        "{9}{U}",
        "Suspend 10—{U}\nSacrifice an artifact, creature, or land: Remove a time counter from this card. Activate only if this card is suspended.",
        &[],
    );
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        bob exiles [Test Gargadon] with 10 time counters.
        bob puts ten time counters on [Test Gargadon].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        bob activates an ability of [Test Gargadon] (Remove a time counter from this card.)
    ",
        &mut |n| {
            if n == "Test Gargadon" {
                Some(gargadon.clone())
            } else {
                cards(n)
            }
        },
        &[],
    );
    assert_eq!(
        r.end.stop().map(Stop::kind),
        Some("unfollowed: Activates of a card not on the battlefield".to_string()),
        "{:?}",
        r.trace
    );
    // An ability its text doesn't say works while suspended is looked for
    // on a permanent of its name, as before, whatever is in exile.
    let tapper = face(
        "Test Gargadon",
        "Creature — Beast",
        "{9}{U}",
        "Suspend 10—{U}\n{T}: Draw a card.",
        &[],
    );
    let (_, r) = run_with(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Forest].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        bob exiles [Test Gargadon] with 10 time counters.
        bob puts ten time counters on [Test Gargadon].
        Turn 2: alice
        alice draws a card.
        alice plays [Forest].
        alice casts [Grizzly Bears].
        bob activates an ability of [Test Gargadon] (Draw a card.)
    ",
        &mut |n| {
            if n == "Test Gargadon" {
                Some(tapper.clone())
            } else {
                cards(n)
            }
        },
        &[],
    );
    assert_ne!(
        r.end.stop().map(Stop::kind),
        Some("unfollowed: Activates of a card not on the battlefield".to_string()),
        "{:?}",
        r.trace
    );
}

const SCUZZBACK: &str = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Scuzzback Scrounger].
        Turn 2: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 3: alice
        alice draws a card.
        alice puts a triggered ability from [Scuzzback Scrounger] onto the stack (At the beginning of your first main phase, you may blight 1. If you do, create a Treasure token. (To blight 1,...).
";

/// Scuzzback Scrounger's "you may blight 1. If you do, create a Treasure
/// token.": the log's "blights [Scuzzback Scrounger] 1." names the
/// creature, which takes the counter, and the Treasure's line follows.
#[test]
fn a_blight_line_names_the_creature_blighted() {
    let (_, r) = run(&format!(
        "{SCUZZBACK}
        alice blights [Scuzzback Scrounger] 1.
        alice's [Scuzzback Scrounger] creates a Treasure Token.
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    "
    ));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "blighted Scuzzback Scrounger 1 (CR 701.68a)"),
        "{:#?}",
        r.trace
    );
}

/// The same "may" with no line blighting is declined: no Treasure is
/// made, and the game goes on to its end.
#[test]
fn a_may_blight_no_line_shows_is_declined() {
    let (_, r) = run(&format!(
        "{SCUZZBACK}
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    "
    ));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        !r.trace.iter().any(|t| t.did.starts_with("blighted")),
        "{:#?}",
        r.trace
    );
}

/// A line blighting by another count than the card's diverges.
#[test]
fn a_blight_of_another_count_diverges() {
    let (_, r) = run(&format!(
        "{SCUZZBACK}
        alice blights [Scuzzback Scrounger] 2.
        alice's [Scuzzback Scrounger] creates a Treasure Token.
        Turn 3: bob
        bob draws a card.
        bob has conceded from the game.
    "
    ));
    assert_ne!(r.end, End::Finished, "{:#?}", r.trace);
}

/// Warren Torchmaster's "you may blight 1. When you do, target creature
/// gains haste until end of turn": the blight's line, then the reflexive
/// trigger's with its target, which then attacks the turn it was cast
/// after.
#[test]
fn a_blight_s_reflexive_trigger_takes_its_logged_target() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Swamp].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Warren Torchmaster].
        alice puts a triggered ability from [Warren Torchmaster] onto the stack (At the beginning of combat on your turn, you may blight 1. When you do, target creature gains haste until e...).
        alice blights [Warren Torchmaster] 1.
        alice puts a triggered ability from [Warren Torchmaster] onto the stack (When you do, target creature gains haste until end of turn.) targeting [Warren Torchmaster].
        bob is being attacked by [Warren Torchmaster]
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert_eq!(
        r.game.as_ref().unwrap().player(BOB).life(),
        19,
        "a 1/1 with haste"
    );
    assert!(
        r.trace
            .iter()
            .any(|t| t.did == "blighted Warren Torchmaster 1 (CR 701.68a)"),
        "{:#?}",
        r.trace
    );
}

const TY_LEE: &str = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Mountain].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        Turn 2: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Grizzly Bears].
        Turn 3: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Ty Lee, Artful Acrobat].
        Turn 3: bob
        bob draws a card.
        Turn 4: alice
        alice draws a card.
        alice plays [Mountain].
        bob is being attacked by [Ty Lee, Artful Acrobat]
        alice puts a triggered ability from [Ty Lee, Artful Acrobat] onto the stack (Whenever Ty Lee attacks, you may pay {1}. When you do, target creature can't block this turn.).
        alice puts a triggered ability from [Ty Lee, Artful Acrobat] onto the stack (When you do, target creature can't block this turn.) targeting [Grizzly Bears].
";

/// Ty Lee's "you may pay {1}. When you do, target creature can't block
/// this turn": the log prints no payment, only the reflexive trigger's
/// line with its target, which declining can't explain, so the replay
/// goes back and pays. Bob's Grizzly Bears then can't block her.
#[test]
fn a_paid_may_s_reflexive_trigger_is_paid_for_by_its_line() {
    let (_, r) = run(&format!(
        "{TY_LEE}
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
    "
    ));
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.contains("paid {1} for Ty Lee")),
        "{:#?}",
        r.trace
    );
    assert_eq!(r.game.as_ref().unwrap().player(BOB).life(), 17, "unblocked");
}

/// CR 509.1b: a log that has bob's Grizzly Bears block Ty Lee once her
/// trigger said they can't diverges: neither paying, which forbids the
/// block, nor declining, which the trigger's line contradicts, follows
/// it.
#[test]
fn a_block_by_a_creature_that_cant_block_diverges() {
    let (_, r) = run(&format!(
        "{TY_LEE}
        [Grizzly Bears] blocks [Ty Lee, Artful Acrobat].
        Turn 4: bob
        bob draws a card.
        bob has conceded from the game.
    "
    ));
    assert!(
        matches!(
            r.end,
            End::Stopped {
                stop: Stop::Diverged(_),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// Trip Up's text, for {0}.
fn trip_up(n: &str) -> Option<CardText> {
    if n == "Test Trip Up" {
        Some(face(
            "Test Trip Up",
            "Instant",
            "{0}",
            "Target nonland permanent's owner puts it on their choice of the top or bottom of their library.",
            &[],
        ))
    } else {
        cards(n)
    }
}

fn tripped(end: &str) -> (log::Game, Replay) {
    run_with(
        &format!(
            "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Island].
        alice casts [Test Gizmo].
        Turn 1: bob
        bob draws a card.
        bob plays [Island].
        bob casts [Test Trip Up] targeting [Test Gizmo].
        {end}
        Turn 2: alice
        alice draws a card.
        alice has conceded from the game.
    "
        ),
        &mut trip_up,
        &[],
    )
}

/// CR 608.2d: the owner's choice of an end, which the log's "puts
/// [Test Gizmo] on the bottom of their library with [Test Trip Up]."
/// says: alice's, not bob's who cast it, and the bottom of her library.
#[test]
fn an_owners_choice_of_an_end_is_the_one_the_line_says() {
    for (line, top) in [
        (
            "alice puts [Test Gizmo] on the bottom of their library with [Test Trip Up].",
            false,
        ),
        (
            "alice puts [Test Gizmo] on top of their library with [Test Trip Up].",
            true,
        ),
    ] {
        let (_, r) = tripped(line);
        assert_eq!(r.end, End::Finished, "{line}: {:#?}", r.trace);
        let game = r.game.unwrap();
        assert!(game
            .permanents()
            .values()
            .all(|p| game.card(p.card).is_some_and(|t| t.name != "Test Gizmo")));
        let library = game.player(ALICE).library();
        let thopter = |c: &CardId| game.card(*c).is_some_and(|t| t.name == "Test Gizmo");
        if top {
            // Drawn in her turn 2's draw step.
            assert!(game.player(ALICE).hand().iter().any(thopter), "{line}");
        } else {
            assert!(library.back().is_some_and(thopter), "{line}");
        }
    }
}

/// With no line saying where it went, the owner's choice diverges.
#[test]
fn an_owners_choice_no_line_shows_diverges() {
    let (_, r) = tripped("");
    assert!(
        matches!(r.end.stop(), Some(Stop::Diverged(Divergence::Unlogged { what }))
            if what.contains("which end of a library")),
        "{:#?}",
        r.end
    );
}

/// CR 702.51a: alice's Stoke the Flames, {2}{R}{R} with "Convoke", cast
/// with two Mountains and two Memnites. The log never says which
/// creatures convoked it, so the cast is refused by name, not paid with
/// mana alone or called unpayable.
#[test]
fn a_spell_cast_with_convoke_is_refused_by_name() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Memnite].
        alice casts [Memnite].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        Turn 2: alice
        alice draws a card.
        alice plays [Mountain].
        alice casts [Stoke the Flames] targeting bob.
    ");
    let Some(Stop::Refused { card, node, .. }) = r.end.stop() else {
        panic!("{:?} {:?}", r.end, r.trace)
    };
    assert_eq!(
        (card.as_str(), node.as_str()),
        ("Stoke the Flames", "convoke in a replay")
    );
}

/// CR 702.21a, 118.12a: bob's Lightning Bolt at alice's Sunset Saboteur,
/// whose "Ward—Discard a card" the log never shows paid. The next discard
/// of bob's is his Bloodrage Brawler's, so taking it for the ward leaves
/// the Brawler's trigger unpaid, and the replay goes back to not paying:
/// the Bolt countered, the Saboteur alive to attack.
#[test]
fn a_ward_discard_found_later_in_the_turn_goes_back_to_not_paying() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Sunset Saboteur].
        Turn 2: bob
        bob draws a card.
        bob plays [Mountain].
        Turn 3: alice
        alice draws a card.
        alice plays [Swamp].
        Turn 3: bob
        bob draws a card.
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting [Sunset Saboteur].
        alice puts triggered ability from [Sunset Saboteur] onto the stack (WardDiscard a card. (Whenever this permanent becomes the target of a spell or ability an oppo...).
        bob casts [Bloodrage Brawler].
        bob puts triggered ability from [Bloodrage Brawler] onto the stack (When this creature enters, discard a card.).
        bob discards [Island].
        Turn 4: alice
        alice draws a card.
        bob is being attacked by [Sunset Saboteur]
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert_eq!(r.end, End::Finished, "{:#?}", r.trace);
    assert!(
        r.trace.iter().any(|t| t
            .did
            .contains("discarded nothing for Sunset Saboteur's ward")),
        "{:#?}",
        r.trace
    );
}

/// A line activating an ability of a card that grants itself one: the
/// granted one's text is no Oracle line of the card's, so the line can't
/// be told from it, and the replay stops by name rather than take the
/// land's other ability, whether the engine grants it yet or not (here at
/// speed 1, as the log's game may not be).
#[test]
fn an_ability_of_a_card_that_grants_itself_one_stops_the_replay() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Test Raceway].
        alice activates an ability of [Test Raceway] ( You gain 1 life.).
        bob has conceded from the game.
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped { stop: Stop::Unfollowed { event, card: Some(card) }, .. }
                if event == "Activates an ability beside one granted"
                    && card == "Test Raceway"
        ),
        "{:?}",
        r.end
    );
}

/// A Tilling's four cards milled, `milled`, and then the lines `chosen`:
/// what the replay of each choice begins from.
fn tilled(milled: &str, chosen: &str) -> Replay {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice casts [Test Tilling].
        alice mills {milled}.
        {chosen}
        alice plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    r
}

const PERMANENTS: &str = "[Forest], [Grizzly Bears], [Test Tilling], and [Island]";

/// Magic Online names the card chosen from among milled cards, "chooses
/// [X] with [Y]'s ability": that one is put into the hand, the others
/// left in the graveyard.
#[test]
fn a_card_chosen_from_among_milled_cards_is_the_one_the_log_names() {
    let r = tilled(
        PERMANENTS,
        "alice chooses Grizzly Bears with Test Tilling's ability.",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        named_in(&game, game.player(ALICE).hand(), "Grizzly Bears"),
        1
    );
    let graveyard = game.player(ALICE).graveyard();
    assert_eq!(named_in(&game, graveyard, "Grizzly Bears"), 0);
    assert_eq!(named_in(&game, graveyard, "Island"), 1);
}

/// An ability's "may" is a line of its own before the choice, "chooses to
/// use [Y]'s ability", read with it.
#[test]
fn a_milled_card_chosen_after_the_may_taken_is_the_one_the_log_names() {
    let r = tilled(
        PERMANENTS,
        "alice chooses to use [Test Tilling]'s ability.
        alice chooses Grizzly Bears with Test Tilling's ability.",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        named_in(&game, game.player(ALICE).hand(), "Grizzly Bears"),
        1
    );
}

/// "chooses  with [Y]'s ability", the choice empty, is none chosen: the
/// four stay.
#[test]
fn an_empty_choice_from_among_milled_cards_is_none_chosen() {
    let r = tilled(PERMANENTS, "alice chooses  with Test Tilling's ability.");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    // The four milled and the Tilling.
    assert_eq!(game.player(ALICE).graveyard().len(), 5);
}

/// With no line and none of them a permanent card, none was chosen.
#[test]
fn no_line_and_no_card_matching_from_among_milled_cards_is_none_chosen() {
    let r = tilled(
        "[Test Trick], [Test Trick], [Test Tilling], and [Test Trick]",
        "",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(game.player(ALICE).graveyard().len(), 5);
}

/// With no line where a card matched, which was chosen, if any, is
/// unlogged: the replay stops by name rather than take none.
#[test]
fn no_line_where_a_milled_card_matches_stops_unlogged() {
    let r = tilled(PERMANENTS, "");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::Unlogged { .. }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// A line naming a card that isn't among them is no choice the game
/// offered.
#[test]
fn a_card_named_not_among_the_milled_cards_diverges() {
    let r = tilled(
        PERMANENTS,
        "alice chooses Lightning Bolt with Test Tilling's ability.",
    );
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { .. }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// Two named where up to one is offered is no choice the game offered.
#[test]
fn more_milled_cards_named_than_offered_diverges() {
    let r = tilled(
        PERMANENTS,
        "alice chooses Grizzly Bears and Forest with Test Tilling's ability.",
    );
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { .. }),
                ..
            }
        ),
        "{:?}",
        r.end
    );
}

/// A Bind's four cards milled, `milled`, and then the lines `after`.
fn bound(milled: &str, after: &str) -> Replay {
    let (_, r) = run(&format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        alice casts [Test Bind].
        alice mills {milled}.
        {after}
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
    ));
    r
}

/// Magic Online names no card put onto the battlefield from among milled
/// cards: the one creature among them is put there, as "put a creature
/// card", no "may", says (CR 609.3).
#[test]
fn the_one_milled_creature_is_put_onto_the_battlefield() {
    let r = bound("[Forest], [Grizzly Bears], [Test Trick], and [Island]", "");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert_eq!(
        named_in(&game, game.player(ALICE).graveyard(), "Grizzly Bears"),
        0
    );
    assert!(game.permanents().values().any(|perm| game
        .card(perm.card)
        .is_some_and(|t| t.name == "Grizzly Bears")));
}

/// Of two creatures milled, the one a later line shows acting is tried
/// first: Raging Goblin attacking that turn.
#[test]
fn the_milled_creature_a_later_line_shows_is_tried_first() {
    let r = bound(
        "[Grizzly Bears], [Raging Goblin], [Forest], and [Island]",
        "bob is being attacked by [Raging Goblin]",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        !r.trace.iter().any(|t| t.did.starts_with("chose again")),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    let graveyard = game.player(ALICE).graveyard();
    assert_eq!(named_in(&game, graveyard, "Raging Goblin"), 0);
    assert_eq!(named_in(&game, graveyard, "Grizzly Bears"), 1);
}

/// The name a line shows first is only tried first: Llanowar Elves cast
/// from the hand after leaves Raging Goblin's attack unexplained, and the
/// replay goes back and puts the Goblin there instead.
#[test]
fn a_milled_creature_put_that_a_later_line_contradicts_is_gone_back_to() {
    let r = bound(
        "[Llanowar Elves], [Raging Goblin], [Forest], and [Island]",
        "alice casts [Llanowar Elves].
        bob is being attacked by [Raging Goblin]",
    );
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace.iter().any(|t| t.did
            == "chose again: put Raging Goblin onto the battlefield from among the cards in a graveyard"),
        "{:?}",
        r.trace
    );
    let game = r.game.expect("set up");
    let graveyard = game.player(ALICE).graveyard();
    assert_eq!(named_in(&game, graveyard, "Raging Goblin"), 0);
    assert_eq!(named_in(&game, graveyard, "Llanowar Elves"), 1);
}

/// A creature milled whose put the engine refuses, one counting the
/// graveyard it leaves, may be the one put: the replay stops there by
/// name, never only trying the others.
#[test]
fn a_milled_creature_whose_put_is_refused_stops_the_replay() {
    let r = bound(
        "[Grizzly Bears], [Test Grave Troll], [Forest], and [Island]",
        "",
    );
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Refused { card, .. }, .. }
            if card == "Test Grave Troll"),
        "{:?}",
        r.end
    );
}

/// A "may" put onto the battlefield from among milled cards: its line,
/// "chooses to use", and the card the log names after the mill are read,
/// not guessed past.
#[test]
fn a_milled_creature_the_log_names_is_the_one_put() {
    let (_, r) = run("
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice casts [Test Mole].
        alice mills [Raging Goblin], [Grizzly Bears], [Forest], and [Island].
        alice chooses to use [Test Mole]'s ability.
        alice chooses Grizzly Bears with Test Mole's ability.
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    let graveyard = game.player(ALICE).graveyard();
    assert_eq!(named_in(&game, graveyard, "Grizzly Bears"), 0);
    assert_eq!(named_in(&game, graveyard, "Raging Goblin"), 1);
}

/// CR 614.12a: "alice chooses blue for [Uncharted Haven]" is the color
/// the Haven chose as it entered, so a turn later it pays for Delver of
/// Secrets; "chooses red" leaves it no blue, and the cast can't be paid.
#[test]
fn the_color_a_land_chose_as_it_entered_is_the_logs() {
    let game = |color: &str| {
        format!(
            "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Uncharted Haven].
        alice chooses {color} for [Uncharted Haven].
        Turn 1: bob
        bob plays [Forest].
        Turn 2: alice
        alice casts [Delver of Secrets].
        Turn 2: bob
        bob plays [Forest].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    "
        )
    };
    let (_, r) = run(&game("blue"));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    assert!(
        r.trace
            .iter()
            .any(|t| t.did.starts_with("cast Delver of Secrets")),
        "{:?}",
        r.trace
    );
    let (_, r) = run(&game("red"));
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::Unpayable {
            card: "Delver of Secrets".into()
        })),
        "{:?}",
        r.trace
    );
}

/// A color chosen as a land entered that no line prints is no guess: the
/// replay stops there by name.
#[test]
fn a_color_chosen_as_it_entered_that_no_line_prints_stops_the_replay() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Uncharted Haven].
        Turn 1: bob
        bob plays [Forest].
    ");
    assert_eq!(
        r.end.stop(),
        Some(&Stop::Diverged(Divergence::Unlogged {
            what: "the color chosen for Uncharted Haven".into()
        })),
        "{:?}",
        r.trace
    );
}

/// CR 702.33a, 601.2h: "casts [Vicious Offering] with kicker" while alice
/// controls no creature to sacrifice: its "Kicker—Sacrifice a creature."
/// can't be paid in the engine's game, so the kick the line says was never
/// offered, a divergence, not an illegal answer. Bob's Llanowar Elves is
/// its target.
#[test]
fn a_kick_whose_sacrifice_cant_be_paid_diverges() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Swamp].
        Turn 1: bob
        bob draws a card.
        bob plays [Forest].
        bob casts [Llanowar Elves].
        Turn 2: alice
        alice draws a card.
        alice plays [Swamp].
        alice casts [Vicious Offering] with kicker targeting [Llanowar Elves].
        Turn 2: bob
        bob draws a card.
        bob has conceded from the game.
        alice wins the game.
        Winner: alice
    ");
    assert!(
        matches!(
            &r.end,
            End::Stopped {
                stop: Stop::Diverged(Divergence::NeverOffered { what }),
                ..
            } if what == "kick Vicious Offering, whose kicker cost can't be paid"
        ),
        "{:?}",
        r.end
    );
}

/// Gamekeeper dies to a Lightning Bolt and its trigger is taken.
fn gamekeeper(reveals: &str) -> String {
    format!(
        "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Mountain].
        Turn 2: alice
        alice plays [Forest].
        Turn 2: bob
        bob plays [Mountain].
        Turn 3: alice
        alice plays [Forest].
        Turn 3: bob
        bob plays [Mountain].
        Turn 4: alice
        alice plays [Forest].
        alice casts [Gamekeeper].
        bob casts [Lightning Bolt] targeting [Gamekeeper].
        alice puts a triggered ability from [Gamekeeper] onto the stack (When this creature dies, you may exile it. If you do, reveal cards from the top of your library unti...).
        alice chooses to use [Gamekeeper]'s ability.
        {reveals}
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
        "
    )
}

/// CR 701.20a: Gamekeeper's "reveal cards from the top of your library
/// until you reveal a creature card. Put that card onto the battlefield and
/// put all other cards revealed this way into your graveyard.", which
/// Magic Online prints a "reveals [X]." line a card: the hidden cards are
/// those the lines name, the Bears enters and the Forests go to the
/// graveyard, Gamekeeper itself exiled.
#[test]
fn gamekeeper_reveals_until_a_creature_a_line_a_card() {
    let (_, r) = run(&gamekeeper(
        "alice reveals [Forest].
        alice reveals [Forest].
        alice reveals [Grizzly Bears].",
    ));
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.as_ref().expect("replayed");
    let names = |cards: &imbl::Vector<CardId>| -> Vec<String> {
        cards
            .iter()
            .map(|c| game.card(*c).map_or("?".into(), |t| t.name.clone()))
            .collect()
    };
    assert_eq!(names(game.player(ALICE).graveyard()), ["Forest", "Forest"]);
    assert!(game
        .permanents()
        .values()
        .any(|p| game.owner(p.card) == ALICE
            && game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears")));
    assert!(game
        .exile()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Gamekeeper")));
}

/// A card revealed after the creature found is no reveal Gamekeeper made:
/// the replay stops there, and doesn't take the creature for one of the
/// rest.
#[test]
fn a_reveal_past_the_card_found_is_no_reveal_until_it() {
    let (_, r) = run(&gamekeeper(
        "alice reveals [Grizzly Bears].
        alice reveals [Forest].",
    ));
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Diverged(Divergence::Unlogged { what }), .. }
            if what.contains("past or short")),
        "{:?}",
        r.end
    );
    let game = r.game.as_ref().expect("replayed");
    assert!(!game
        .permanents()
        .values()
        .any(|p| game.card(p.card).is_some_and(|c| c.name == "Grizzly Bears")));
}

/// With no "reveals" line after the trigger, nothing says what the
/// library's cards were: the replay stops by name.
#[test]
fn a_reveal_until_found_the_log_never_prints_stops() {
    let (_, r) = run(&gamekeeper(
        "Turn 4: bob
        bob plays [Mountain].",
    ));
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Diverged(Divergence::Unlogged { what }), .. }
            if what.contains("reveals until one is found")),
        "{:?}",
        r.end
    );
}

/// The reveals ending at a Forest, with library left and no creature
/// among them, is a reveal stopped short of the card it was until: the log
/// disagrees with the engine on what was revealed.
#[test]
fn a_reveal_stopping_short_of_a_card_found_diverges() {
    let (_, r) = run(&gamekeeper(
        "alice reveals [Forest].
        Turn 4: bob
        bob plays [Mountain].",
    ));
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Diverged(Divergence::Unlogged { what }), .. }
            if what.contains("past or short")),
        "{:?}",
        r.end
    );
}

/// CR 701.20a: Spinner of Souls's "you may reveal cards from the top of
/// your library until you reveal a creature card. Put that card into your
/// hand and the rest on the bottom of your library in a random order.",
/// which Magic Online prints as one line of the Spinner's: "reveals 2 cards
/// with [Spinner of Souls]: …". The Bears goes to alice's hand.
#[test]
fn spinner_of_souls_reveals_a_line_of_its_own() {
    let lines = "
        alice chooses to play first.
        alice begins the game with seven cards in hand.
        bob begins the game with seven cards in hand.
        Turn 1: alice
        alice skips their draw step.
        alice plays [Forest].
        Turn 1: bob
        bob plays [Mountain].
        Turn 2: alice
        alice plays [Forest].
        alice casts [Grizzly Bears].
        Turn 2: bob
        bob plays [Mountain].
        Turn 3: alice
        alice plays [Forest].
        alice casts [Spinner of Souls].
        Turn 3: bob
        bob plays [Mountain].
        bob casts [Lightning Bolt] targeting [Grizzly Bears].
        alice puts a triggered ability from [Spinner of Souls] onto the stack (Whenever another nontoken creature you control dies, you may reveal cards from the top of y...).
        alice chooses to use [Spinner of Souls]'s ability.
        alice reveals 2 cards with [Spinner of Souls]: [Forest] and [Grizzly Bears].
        alice has conceded from the game.
        bob wins the game.
        Winner: bob
    ";
    let (_, r) = run(lines);
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.as_ref().expect("replayed");
    assert!(game
        .player(ALICE)
        .hand()
        .iter()
        .any(|c| game.card(*c).is_some_and(|t| t.name == "Grizzly Bears")));
    let bottom = *game.player(ALICE).library().last().expect("a library");
    assert_eq!(game.card(bottom).map(|t| t.name.as_str()), Some("Forest"));

    // Another card's reveal is no reveal of the Spinner's.
    let other = lines.replace(
        "alice reveals 2 cards with [Spinner of Souls]: [Forest] and [Grizzly Bears].",
        "alice reveals 2 cards with [Gamekeeper]: [Forest] and [Grizzly Bears].",
    );
    assert_ne!(other, lines);
    let (_, r) = run(&other);
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Diverged(Divergence::Unlogged { what }), .. }
            if what.contains("reveals until one is found")),
        "{:?}",
        r.end
    );
}

/// The reveals are printed as the trigger's "may" is taken: a "reveals"
/// line after another line is no reveal of Gamekeeper's, and the replay
/// stops there by name rather than take it.
#[test]
fn a_reveal_after_another_line_is_not_gamekeepers() {
    let (_, r) = run(&gamekeeper(
        "alice plays [Forest].
        alice reveals [Grizzly Bears].",
    ));
    assert!(
        matches!(&r.end, End::Stopped { stop: Stop::Diverged(Divergence::Unlogged { what }), .. }
            if what.contains("reveals until one is found")),
        "{:?}",
        r.end
    );
}

/// CR 702.29a, 510.2, 603.5: Goblin Lackey's "you may put a Goblin
/// permanent card from your hand onto the battlefield", which the log
/// never names. The first name a later line shows acting is Gempalm
/// Incinerator's, but that is its cycling trigger from the hand, and the
/// Goblin Piledriver attacking the next turn is the card put: the replay
/// goes back from the first candidate to the second before it declines.
#[test]
fn a_put_from_the_hand_goes_back_to_the_next_card_a_line_shows() {
    let (_, r) = run("
        alice chooses to play first.
        Turn 1: alice
        alice plays [Mountain].
        alice casts [Goblin Lackey].
        Turn 1: bob
        bob plays [Forest].
        bob casts [Llanowar Elves].
        Turn 2: alice
        alice plays [Mountain].
        bob is being attacked by [Goblin Lackey]
        alice puts triggered ability from [Goblin Lackey] onto the stack (Whenever Goblin Lackey deals damage to a player, you may put a Goblin permanent card from your han...).
        Turn 2: bob
        bob plays [Forest].
        Turn 3: alice
        alice discards [Gempalm Incinerator].
        alice cycles [Gempalm Incinerator].
        alice puts triggered ability from [Gempalm Incinerator] onto the stack targeting [Llanowar Elves] (When you cycle Gempalm Incinerator, you may have it deal X damage to target creature, where X is t...).
        bob is being attacked by [Goblin Lackey] and [Goblin Piledriver]
        alice puts triggered ability from [Goblin Piledriver] onto the stack (Whenever Goblin Piledriver attacks, it gets +2/+0 until end of turn for each other attacking Goblin.).
        alice has conceded from the game.
    ");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.unwrap();
    let mine = |n: &str| {
        game.permanents()
            .values()
            .filter(|p| game.card(p.card).is_some_and(|t| t.name == n))
            .count()
    };
    assert_eq!(mine("Goblin Piledriver"), 1);
    assert_eq!(mine("Gempalm Incinerator"), 0);
    assert!(r
        .trace
        .iter()
        .any(|t| t.did == "put Goblin Piledriver onto the battlefield from the hand"));
}

/// Ajani Resolute on its two loyalty, then Teyo, Lightshield Expert
/// entering and its trigger aimed at Ajani, and `counter_line`.
fn teyo_on_ajani(counter_line: &str) -> (log::Game, Replay) {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Plains].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Plains].
        alice casts [Ajani Resolute].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Plains].
        alice casts [Teyo, Lightshield Expert].
        alice puts triggered ability from [Teyo, Lightshield Expert] onto the stack targeting [Ajani Resolute] (When Teyo enters, target permanent you control gains hexproof until end of turn. Put a +1/+1 counter on it if it's a creature. Put a loyalty counter on it if it's a planeswalker.).
        {counter_line}
        bob has conceded from the game.
        "
    ))
}

/// CR 122.1e, 306.5b: Teyo's "Put a loyalty counter on it if it's a
/// planeswalker" is one more than Ajani's two, so the line is followed
/// once the trigger resolves, not found among the two it entered with.
/// Two more would be more than Teyo puts: a divergence.
#[test]
fn an_effects_loyalty_counter_line_is_one_more_than_the_planeswalker_has() {
    let (_, r) = teyo_on_ajani("alice puts a loyalty counter on [Ajani Resolute].");
    assert_eq!(r.end, End::Finished, "{:?}", r.trace);
    let game = r.game.expect("set up");
    assert!(game.stack().is_empty());
    let ajani = game
        .permanents()
        .iter()
        .find(|(_, p)| {
            game.card(p.card)
                .is_some_and(|t| t.name == "Ajani Resolute")
        })
        .map(|(id, _)| *id)
        .expect("on the battlefield");
    assert_eq!(game.counters_on(ajani, &Counter::loyalty()), 3);
    let (_, r) = teyo_on_ajani("alice puts two loyalty counters on [Ajani Resolute].");
    assert!(
        matches!(r.end.stop(), Some(Stop::Diverged(_))),
        "{:?}",
        r.end
    );
}

fn liliana_plus(discards: &str) -> (log::Game, Replay) {
    run(&format!(
        "
        alice chooses to play first.
        Turn 1: alice
        alice plays [Swamp].
        Turn 1: bob
        bob plays [Island].
        Turn 2: alice
        alice plays [Swamp].
        Turn 2: bob
        bob plays [Island].
        Turn 3: alice
        alice plays [Swamp].
        alice casts [Liliana of the Veil].
        alice puts a loyalty counter on [Liliana of the Veil].
        alice activates an ability of [Liliana of the Veil] ( Each player discards a card.).
        {discards}
        bob has conceded from the game.
        "
    ))
}

/// CR 101.4: Liliana of the Veil's "Each player discards a card." asks
/// alice, the active player, first, but the log prints the two discards
/// in either order: bob's line first is read as his, after alice's
/// choice read from the line below it. Without either player's line,
/// that discard is never shown: a divergence, not a line unfollowed.
#[test]
fn each_players_discard_is_read_from_its_line_in_either_order() {
    for discards in [
        "alice discards [Swamp].\n        bob discards [Island].",
        "bob discards [Island].\n        alice discards [Swamp].",
    ] {
        let (_, r) = liliana_plus(discards);
        assert_eq!(r.end, End::Finished, "{discards}: {:?}", r.trace);
        let game = r.game.expect("set up");
        let names = |p| -> Vec<String> {
            game.player(p)
                .graveyard()
                .iter()
                .filter_map(|c| game.card(*c).map(|t| t.name.clone()))
                .collect()
        };
        assert_eq!(names(ALICE), ["Swamp"], "{discards}");
        assert_eq!(names(BOB), ["Island"], "{discards}");
    }
    for (discards, diverges) in [
        // Bob's, asked after alice's, at the next line.
        (
            "alice discards [Swamp].",
            Divergence::UnloggedDiscard { count: 1 },
        ),
        // Alice's, asked first, at bob's line.
        (
            "bob discards [Island].",
            Divergence::NeverOffered {
                what: "a discard".into(),
            },
        ),
    ] {
        let (_, r) = liliana_plus(&format!(
            "{discards}\n        Turn 3: bob\n        bob plays [Island]."
        ));
        assert_eq!(
            r.end.stop(),
            Some(&Stop::Diverged(diverges)),
            "{discards}: {:?}",
            r.end
        );
    }
}
