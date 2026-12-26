//! Batch 143's readings, each with the near miss its guard refuses.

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
fn your_own_create_instead_is_the_replaced_tokens_as_another() {
    // Fisher's Talent, Jinnie Fay ([tokens-created-as]).
    let (a, ls) = trees(
        "Enchantment",
        "If you would create a Fish token, create a 3/3 blue Shark creature token instead.",
    );
    assert!(
        a.contains("instead: [CreateThoseAs { by: Player(You), n: ThatMany, token: Token {"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Creature",
        "If you would create one or more tokens, you may instead create that many 2/2 green Cat creature tokens with haste or that many 3/1 green Dog creature tokens with vigilance.",
    );
    assert!(
        b.contains("May { who: You, then: [Or([CreateThoseAs { by: Player(You), n: ThatMany"),
        "{b}"
    );
    assert!(!b.contains("Create { who"), "{b}");
    round_trips(&ls);
    // Near miss: two Sharks for one Fish is not the Fish created as
    // something else; it stays a creation of new tokens.
    let (c, _) = trees(
        "Enchantment",
        "If you would create a Fish token, create two 3/3 blue Shark creature tokens instead.",
    );
    assert!(c.contains("instead: [Create { who: You, n: N(2)"), "{c}");
    assert!(!c.contains("CreateThoseAs"), "{c}");
    // Near miss: two creations (Bilbo) are not one token's new face.
    let (d, _) = trees(
        "Creature",
        "If you would create a Food token, instead create a Food token and a Treasure token.",
    );
    assert!(d.contains("instead: [Create { who: You, n: N(1)"), "{d}");
    assert!(!d.contains("CreateThoseAs"), "{d}");
}

#[test]
fn remove_those_counters_removes_the_kind_the_condition_counted() {
    // Prize Pig, Heirloom Mirror, Strixhaven Stadium ([remove-those-counters]).
    let (a, ls) = trees(
        "Creature — Boar",
        "Whenever you gain life, put that many ribbon counters on this creature. Then if there are three or more ribbon counters on this creature, remove those counters and untap it.",
    );
    assert!(
        a.contains("then: [RemoveAllCountersOf { kind: \"ribbon\", from: Objects { quant: SelfRef"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Artifact",
        "Whenever a creature you control deals combat damage to an opponent, put a point counter on this artifact. Then if it has ten or more point counters on it, remove them all and that player loses the game.",
    );
    assert!(b.contains("RemoveAllCountersOf { kind: \"point\""), "{b}");
    round_trips(&ls);
    // Near miss: "those counters" after another clause of the branch is not
    // the condition's; the guard refuses it, so the line stays unread
    // (widening the guard to any distance reads it).
    let (_, ls) = trees(
        "Creature — Boar",
        "Whenever you gain life, put that many ribbon counters on this creature. Then if there are three or more ribbon counters on this creature, draw a card and remove those counters.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn another_player_becomes_the_monarch() {
    // Garland, M'Baku, Starscream ([becomes-the-monarch]).
    let (a, ls) = trees(
        "Legendary Creature — Human Knight",
        "When this creature enters, target opponent becomes the monarch.",
    );
    assert!(
        a.contains("Designation { who: TargetOpponent, what: Monarch }"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Creature",
        "Whenever this creature deals combat damage to a player, if there is no monarch, that player becomes the monarch.",
    );
    assert!(
        b.contains("Designation { who: That, what: Monarch }"),
        "{b}"
    );
    round_trips(&ls);
    // You still read through your own arm.
    let (c, _) = trees(
        "Creature",
        "When this creature enters, you become the monarch.",
    );
    assert!(c.contains("Designation { who: You, what: Monarch }"), "{c}");
    // Near miss: only a player takes the designation; a creature subject
    // stays unread.
    let (_, ls) = trees(
        "Creature",
        "When this creature enters, target creature becomes the monarch.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn a_player_losing_the_game_is_a_trigger_event() {
    // Blood Tyrant, Curse of Vengeance, Zenos yae Galvus ([loses-the-game]).
    let (a, ls) = trees(
        "Creature — Vampire",
        "Whenever a player loses the game, put five +1/+1 counters on this creature.",
    );
    assert!(a.contains("trigger: When(LosesGame(APlayer))"), "{a}");
    round_trips(&ls);
    let (b, ls) = trees(
        "Enchantment — Aura Curse",
        "When enchanted player loses the game, you gain X life and draw X cards, where X is the number of spite counters on this Aura.",
    );
    assert!(b.contains("trigger: When(LosesGame(Enchanted))"), "{b}");
    round_trips(&ls);
    // Near miss: only a player loses the game; a creature subject stays
    // unread.
    let (_, ls) = trees(
        "Creature",
        "Whenever a creature loses the game, put five +1/+1 counters on this creature.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn other_than_the_card_and_the_chosen_creature_is_other_than_each() {
    // Zenos yae Galvus ([other-than-self-and]).
    let (a, ls) = trees(
        "Legendary Creature — Human Noble Warrior",
        "When this creature enters, choose a creature an opponent controls. Until end of turn, creatures other than this creature and the chosen creature get -2/-2.",
    );
    assert!(
        a.contains("posts: [OtherThanSelf, OtherThanObject(Objects { quant: Bound(0)"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: a new target after "and" is not an object referred back
    // to; the guard refuses it, so the line stays unread (widening the
    // guard to any object reads it).
    let (_, ls) = trees(
        "Creature",
        "When this creature enters, creatures other than this creature and target creature get -2/-2 until end of turn.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn any_player_may_cast_as_though_flash_is_each_player() {
    // Quick Sliver, Tidal Barracuda, Vernal Equinox ([any-player-may]).
    let (a, ls) = trees(
        "Creature — Sliver",
        "Any player may cast Sliver spells as though they had flash.",
    );
    assert!(a.contains("CastAsThoughFlash { who: Each, what:"), "{a}");
    round_trips(&ls);
    // Near miss: "any opponent may" is not read for this permission; the
    // guard takes "any player" alone, so the line stays unread.
    let (_, ls) = trees(
        "Creature",
        "Any opponent may cast spells as though they had flash.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn otherwise_after_during_your_turn_is_not_your_turn() {
    // Hunter's Blowgun ([static-otherwise]).
    let (a, ls) = trees(
        "Artifact — Equipment",
        "Equipped creature has deathtouch during your turn. Otherwise, it has reach.",
    );
    assert!(a.contains("cond: NotYourTurn"), "{a}");
    assert!(!a.contains("Not(ItsYourTurn)"), "{a}");
    round_trips(&ls);
    // Near miss: another condition's "Otherwise" is still its negation.
    let (b, ls) = trees(
        "Artifact — Equipment",
        "Equipped creature has deathtouch as long as you control a Forest. Otherwise, it has reach.",
    );
    assert!(b.contains("cond: Not("), "{b}");
    assert!(!b.contains("NotYourTurn"), "{b}");
    round_trips(&ls);
}
