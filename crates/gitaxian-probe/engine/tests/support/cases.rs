//! The six fixture frames (`.fixtures/cards.nix`), shared by the native accuracy
//! test and the web check: the card each shows, the printing it was scanned
//! from, and every edition Scryfall prints that printing's art in (its
//! `illustration_id`, looked up 2027-01-01 with `unique:prints include:extras`).
//!
//! The engine never reads the collector number (FINDINGS.md §2), so among
//! printings that share an art it lands wherever the catalogue orders them:
//! Llanowar Elves on Dominaria up to 1.83.beta and on Game Night: Free-for-All
//! from 1.90.beta, Black Lotus on 30th Anniversary Edition from 2.25. The art
//! is what it can get right, so that is what the checks hold it to.

pub struct Case {
    /// `.fixtures/<slug>-frame.jpg`
    pub slug: &'static str,
    pub name: &'static str,
    /// The edition the frame was scanned from.
    pub edition: &'static str,
    /// Every edition with that printing's art, `edition` among them.
    pub same_art: &'static [&'static str],
}

impl Case {
    pub fn right_art(&self, edition: &str) -> bool {
        self.same_art.contains(&edition)
    }
}

const ALPHA_LOTUS: &[&str] = &[
    "30th Anniversary Edition",
    "Collectors' Edition",
    "Intl. Collectors' Edition",
    "Limited Edition Alpha",
    "Limited Edition Beta",
    "Oversized 90's Promos",
    "Unlimited Edition",
];

const ALPHA_COUNTERSPELL: &[&str] = &[
    "30th Anniversary Edition",
    "Collectors' Edition",
    "Dominaria Remastered",
    "Foreign Black Border",
    "Fourth Edition",
    "Fourth Edition Foreign Black Border",
    "Friday Night Magic 2005",
    "Intl. Collectors' Edition",
    "Limited Edition Alpha",
    "Limited Edition Beta",
    "Magic Online Promos",
    "Masters Edition IV",
    "Pro Tour Collector Set",
    "Revised Edition",
    "Secret Lair Drop",
    "Summer Magic / Edgar",
    "Unlimited Edition",
];

const M19_LLANOWAR: &[&str] = &[
    "Core Set 2019",
    "Dominaria",
    "Dominaria United Promos",
    "Game Night",
    "Game Night: Free-for-All",
    "MagicFest 2026",
    "The List",
];

const M21_SHOCK: &[&str] = &[
    "Core Set 2021",
    "Duel Decks: Speed vs. Cunning",
    "Duels of the Planeswalkers",
    "Foundations Jumpstart",
    "Magic 2012",
    "Magic 2014",
    "Salvat 2011",
    "Tenth Edition",
    "Through the Omenpaths Bonus Sheet",
];

const ALPHA_SWORDS: &[&str] = &[
    "30th Anniversary Edition",
    "Anthologies",
    "Battle Royale Box Set",
    "Collectors' Edition",
    "Foreign Black Border",
    "Fourth Edition",
    "Fourth Edition Foreign Black Border",
    "Friday Night Magic 2001",
    "Intl. Collectors' Edition",
    "Limited Edition Alpha",
    "Limited Edition Beta",
    "Magic Online Promos",
    "Masters Edition IV",
    "Pro Tour Collector Set",
    "Revised Edition",
    "Summer Magic / Edgar",
    "Unlimited Edition",
];

pub const CASES: &[Case] = &[
    Case {
        slug: "lotus",
        name: "Black Lotus",
        edition: "Limited Edition Alpha",
        same_art: ALPHA_LOTUS,
    },
    Case {
        slug: "counterspell",
        name: "Counterspell",
        edition: "Limited Edition Alpha",
        same_art: ALPHA_COUNTERSPELL,
    },
    Case {
        slug: "llanowar",
        name: "Llanowar Elves",
        edition: "Core Set 2019",
        same_art: M19_LLANOWAR,
    },
    Case {
        slug: "shock",
        name: "Shock",
        edition: "Core Set 2021",
        same_art: M21_SHOCK,
    },
    Case {
        slug: "swords",
        name: "Swords to Plowshares",
        edition: "Limited Edition Alpha",
        same_art: ALPHA_SWORDS,
    },
    Case {
        slug: "thoughtseize",
        name: "Thoughtseize",
        edition: "Theros",
        same_art: &["Theros"],
    },
];
