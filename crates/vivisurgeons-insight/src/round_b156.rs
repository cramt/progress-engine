//! Batch 156's readings, each with the near miss its guard refuses.

use super::*;

fn trees(type_line: &str, text: &str) -> (String, Vec<Line>) {
    let face = Face {
        name: "Some Card",
        type_line,
        text,
    };
    let ls = read_face(&face, "Some Card");
    let t = format!(
        "{:?}",
        ls.iter()
            .map(|l| l.parsed.as_ref().ok())
            .collect::<Vec<_>>()
    );
    (t, ls)
}

fn round_trips(ls: &[Line]) {
    for l in ls {
        assert!(matches!(l.round_trip(), Some(Ok(()))), "{}", l.text);
    }
}

#[test]
fn loss_said_after_what_it_is_applies_as_it_enters() {
    // [as-it-enters]: Harold and Bob's "~ loses all other abilities" is the
    // returned card's, lacked as it enters, inside the one `IsNow`.
    let (a, ls) = trees(
        "Legendary Creature — Treefolk",
        "When Some Card dies, if it was a creature, return it to the battlefield. It's an Aura enchantment with enchant Forest you control and \"Enchanted Forest has '{T}: Add three mana of any one color. You get two rad counters.'\" Some Card loses all other abilities.",
    );
    assert!(
        a.contains("loses: [All { other: true, of: Abilities }] }"),
        "{a}"
    );
    assert!(!a.contains("Loses {"), "{a}");
    round_trips(&ls);
    // Near miss: a loss of another object after what the returned one is
    // stays its own `Loses`, after it enters.
    let (b, ls) = trees(
        "Legendary Creature — Skeleton Wizard",
        "{T}: Return target creature card from your graveyard to the battlefield. It's a Skeleton in addition to its other types. Target creature an opponent controls loses all abilities.",
    );
    assert!(b.contains("IsNow {"), "{b}");
    assert!(b.contains("loses: [] }"), "{b}");
    assert!(b.contains("Loses { what: Objects { quant: Target"), "{b}");
    round_trips(&ls);
}

#[test]
fn base_size_of_the_returned_card_applies_as_it_enters() {
    // [as-it-enters]: Admiral Brass's "It has base power and toughness 4/4"
    // after the return is the size it enters with.
    let (a, ls) = trees(
        "Legendary Creature — Human Pirate",
        "At the beginning of combat on your turn, you may return target Pirate creature card from your graveyard to the battlefield with a finality counter on it. It has base power and toughness 4/4. It gains haste until end of turn.",
    );
    assert!(
        a.contains("IsNow { what: Objects { quant: Bound(0), filter: Filter { alts: [], kind: None, posts: [], or: None } }, types: [], keeps: OtherTypes, pt: Some(Pt { power: N(4), toughness: N(4), signed: false })"),
        "{a}"
    );
    assert!(!a.contains("Becomes {"), "{a}");
    round_trips(&ls);
    // Near miss: the size of another object after the return is set after
    // it enters, a `Becomes`.
    let (b, ls) = trees(
        "Legendary Creature — Human Pirate",
        "At the beginning of combat on your turn, return target Pirate creature card from your graveyard to the battlefield with a finality counter on it. Target creature you control has base power and toughness 4/4.",
    );
    assert!(b.contains("Becomes {"), "{b}");
    assert!(!b.contains("IsNow {"), "{b}");
    round_trips(&ls);
}

#[test]
fn a_tokens_name_in_its_own_quote_is_the_token() {
    // [token-name-in-its-text]: Ka-Zar's Zabu puts its counter on itself,
    // not on the card that created it (`Granter`).
    let (a, ls) = trees(
        "Legendary Creature — Human Warrior",
        "When Some Card enters, create Zabu, a legendary 2/2 green Cat creature token with \"Landfall — Whenever a land you control enters, put a +1/+1 counter on Zabu.\"",
    );
    assert!(a.contains("name: \"Zabu\""), "{a}");
    assert!(
        a.contains("PutCounters { n: N(1), kind: \"+1/+1\", on: Objects { quant: SelfRef"),
        "{a}"
    );
    assert!(!a.contains("Granter"), "{a}");
    round_trips(&ls);
    // Near miss: the token's name in a quote of a later sentence, granted
    // to a target, is not that target, and stays unread (it reads as the
    // target if the sentence stop is dropped).
    let (b, _) = trees(
        "Legendary Creature — Human Warrior",
        "When Some Card enters, create Zabu, a legendary 2/2 green Cat creature token. Target creature you control gains \"Whenever Zabu attacks, you gain 1 life.\" until end of turn.",
    );
    assert_eq!(b, "[None]");
    // Near miss: a quote that already says this card's name keeps the
    // token's name unread, so one quote never says two objects as one.
    let (c, _) = trees(
        "Legendary Creature — Human Warrior",
        "When Some Card enters, create Zabu, a legendary 2/2 green Cat creature token with \"When Zabu dies, return target card named Some Card from your graveyard to your hand.\"",
    );
    assert_eq!(c, "[None]");
}
