//! A deck's cards against its commanders' colour identity (CR 903.5c),
//! under the rules a Rulebreaker changes. The cards are written here, not
//! read from `decks/index.jsonl`, which holds no Rulebreaker.

use chancellor_of_the_spires::deck::{CardText, Oracle};
use chancellor_of_the_spires::deckbuilding::{judge, rulebreaker, Rulebreaker, Standing};
use chancellor_of_the_spires::model::Color;

fn colors(letters: &str) -> Vec<Color> {
    letters
        .chars()
        .map(|c| match c {
            'W' => Color::White,
            'U' => Color::Blue,
            'B' => Color::Black,
            'R' => Color::Red,
            'G' => Color::Green,
            other => panic!("{other}"),
        })
        .collect()
}

fn card(name: &str, type_line: &str, mana_value: u32, identity: &str, text: &str) -> CardText {
    CardText {
        name: name.into(),
        type_line: type_line.into(),
        mana_cost: String::new(),
        oracle: Oracle::OneFace(text.into()),
        mana_value,
        colors: colors(identity),
        pt: None,
        defense: None,
        loyalty: None,
        identity: colors(identity),
    }
}

fn unluckiest() -> CardText {
    card(
        "The Unluckiest Planeswalker",
        "Legendary Planeswalker",
        3,
        "R",
        "Rulebreaker — A deck with this commander can have Aura cards of any color identity and any basic land cards.\n+1: Add one mana of any color.",
    )
}

fn tolabow() -> CardText {
    card(
        "Tolabow, Loch Rascal",
        "Legendary Creature — Otter",
        2,
        "U",
        "Rulebreaker — If Tolabow, Loch Rascal is your commander, the color identity of instant and sorcery cards in your deck can include one color of your choice not in your commander's color identity, and your deck can have any basic land cards.",
    )
}

fn control_magic() -> CardText {
    card(
        "Control Magic",
        "Enchantment — Aura",
        4,
        "U",
        "Enchant creature\nYou control enchanted creature.",
    )
}
fn trace_of_abundance() -> CardText {
    card(
        "Trace of Abundance",
        "Enchantment — Aura",
        1,
        "GRW",
        "Enchant land",
    )
}
fn plains() -> CardText {
    card("Plains", "Basic Land — Plains", 0, "W", "({T}: Add {W}.)")
}
fn snow_island() -> CardText {
    card(
        "Snow-Covered Island",
        "Basic Snow Land — Island",
        0,
        "U",
        "({T}: Add {U}.)",
    )
}
fn wastes() -> CardText {
    card("Wastes", "Basic Land", 0, "", "{T}: Add {C}.")
}
fn tropical_island() -> CardText {
    card(
        "Tropical Island",
        "Land — Forest Island",
        0,
        "GU",
        "({T}: Add {G} or {U}.)",
    )
}
fn counterspell() -> CardText {
    card("Counterspell", "Instant", 2, "U", "Counter target spell.")
}
fn bolt() -> CardText {
    card(
        "Lightning Bolt",
        "Instant",
        1,
        "R",
        "Lightning Bolt deals 3 damage to any target.",
    )
}
fn shock() -> CardText {
    card(
        "Shock",
        "Instant",
        1,
        "R",
        "Shock deals 2 damage to any target.",
    )
}
fn swords() -> CardText {
    card(
        "Swords to Plowshares",
        "Instant",
        1,
        "W",
        "Exile target creature.",
    )
}
fn lightning_helix() -> CardText {
    card(
        "Lightning Helix",
        "Instant",
        2,
        "RW",
        "Lightning Helix deals 3 damage to any target and you gain 3 life.",
    )
}

fn by(name: &str) -> Standing {
    Standing::AnyIdentity { by: name.into() }
}

#[test]
fn the_unluckiest_planeswalker_lets_in_auras_and_basics_of_any_identity_and_nothing_else() {
    let cards = [
        control_magic(),
        trace_of_abundance(),
        plains(),
        snow_island(),
        wastes(),
        tropical_island(),
        counterspell(),
        bolt(),
    ];
    let j = judge(&[unluckiest()], &cards);
    let walker = "The Unluckiest Planeswalker";
    assert_eq!(
        j.standings,
        [
            by(walker),
            by(walker),
            by(walker),
            by(walker),
            Standing::InIdentity,
            // A nonbasic land is no basic land card, whatever it taps for.
            Standing::Outside,
            Standing::Outside,
            Standing::InIdentity,
        ]
    );
    // The identity is the commander's still (CR 903.4); the colours the
    // deck needs mana of are the ones it let in.
    assert_eq!(j.identity, colors("R").into_iter().collect());
    assert_eq!(j.colors, colors("WURG").into_iter().collect());
    assert_eq!(j.max_size, Some(100));
}

#[test]
fn tolabow_lets_instants_and_sorceries_share_one_more_colour_and_no_second() {
    let j = judge(&[tolabow()], &[bolt(), shock(), counterspell(), plains()]);
    let t = "Tolabow, Loch Rascal";
    assert_eq!(
        j.standings,
        [
            Standing::ChosenColor {
                by: t.into(),
                color: Color::Red
            },
            Standing::ChosenColor {
                by: t.into(),
                color: Color::Red
            },
            Standing::InIdentity,
            by(t),
        ]
    );

    // Red lets in two, white one: the deck chooses red, and Swords is out.
    let j = judge(&[tolabow()], &[bolt(), shock(), swords()]);
    assert_eq!(j.standings[2], Standing::Outside);
    // Two colours at once is never one more.
    let j = judge(&[tolabow()], &[lightning_helix()]);
    assert_eq!(j.standings[0], Standing::Outside);
}

#[test]
fn grizzlegom_lets_in_any_land_and_whtz_lifts_the_maximum_and_nothing_else() {
    let grizzlegom = card(
        "Grizzlegom, Hurloon Hero",
        "Legendary Creature — Minotaur Warrior",
        4,
        "GR",
        "Rulebreaker — A deck with this commander can have any land cards.",
    );
    let j = judge(&[grizzlegom], &[tropical_island(), counterspell()]);
    assert_eq!(
        j.standings,
        [by("Grizzlegom, Hurloon Hero"), Standing::Outside]
    );

    let whtz = card(
        "Whtz, the Bibliophile",
        "Legendary Creature — Homunculus",
        3,
        "WU",
        "Rulebreaker — A deck with this commander has no maximum deck size.",
    );
    let j = judge(&[whtz], &[bolt()]);
    assert_eq!(j.max_size, None);
    assert_eq!(j.standings, [Standing::Outside]);
}

#[test]
fn maular_lets_in_only_creatures_of_mana_value_seven_or_greater() {
    let maular = card(
        "Maular, the Next Evolution",
        "Legendary Creature — Dinosaur Mutant",
        6,
        "G",
        "Rulebreaker — A deck with this commander can have creature cards with mana value 7 or greater of any color identity and any basic land cards.",
    );
    let big = card("Archon of Cruelty", "Creature — Archon", 8, "B", "Flying");
    let small = card("Gray Merchant of Asphodel", "Creature — Zombie", 5, "B", "");
    let j = judge(&[maular], &[big, small]);
    assert_eq!(
        j.standings,
        [by("Maular, the Next Evolution"), Standing::Outside]
    );
}

#[test]
fn partners_pool_their_identities_and_their_rulebreakers() {
    let kraum = card(
        "Kraum, Ludevic's Opus",
        "Legendary Creature — Zombie Horror",
        5,
        "UR",
        "Flying, haste",
    );
    let j = judge(&[unluckiest(), kraum], &[counterspell(), plains()]);
    assert_eq!(
        j.standings,
        [Standing::InIdentity, by("The Unluckiest Planeswalker")]
    );
}

/// Silence is never evidence: a Rulebreaker no card data can decide must
/// leave the cards it might let in unjudged, never outside and never in.
#[test]
fn an_unread_rulebreaker_judges_nothing_outside_the_identity() {
    let alesha = card(
        "Alesha, Who Makes History",
        "Legendary Creature — Human Warrior",
        3,
        "BRW",
        "Rulebreaker — A deck with Alesha as commander can have trans characters of any color identity and any basic land cards.",
    );
    assert!(matches!(rulebreaker(&alesha), Some(Rulebreaker::Unread(_))));
    let j = judge(&[alesha], &[counterspell(), bolt()]);
    assert!(matches!(j.standings[0], Standing::Unjudged { .. }));
    assert_eq!(j.standings[1], Standing::InIdentity);
    assert_eq!(j.unread.len(), 1);
}

#[test]
fn a_commander_without_rulebreaker_is_plain_commander() {
    let kraum = card(
        "Kraum, Ludevic's Opus",
        "Legendary Creature — Zombie Horror",
        5,
        "UR",
        "Flying, haste",
    );
    assert_eq!(rulebreaker(&kraum), None);
    let j = judge(&[kraum], &[control_magic(), plains()]);
    assert_eq!(j.standings, [Standing::InIdentity, Standing::Outside]);
    assert_eq!(j.colors, j.identity);
}
