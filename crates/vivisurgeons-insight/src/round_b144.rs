//! Batch 144's readings, each with the near miss its guard refuses.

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
fn remove_all_of_them_removes_the_kind_the_condition_counted() {
    // Lightning Coils, Replicating Ring, Sarulf ([remove-those-counters]).
    let (a, ls) = trees(
        "Artifact",
        "At the beginning of your upkeep, if this artifact has five or more charge counters on it, remove all of them from it and create that many 3/1 red Elemental creature tokens with haste.",
    );
    assert!(
        a.contains("RemoveAllCountersOf { kind: \"charge\", from: Objects { quant: SelfRef"),
        "{a}"
    );
    round_trips(&ls);
    let (b, ls) = trees(
        "Artifact",
        "At the beginning of your upkeep, put a night counter on this artifact. Then if it has eight or more night counters on it, remove all of them and draw a card.",
    );
    assert!(b.contains("RemoveAllCountersOf { kind: \"night\""), "{b}");
    round_trips(&ls);
    // Near miss: "remove all of them" after another clause of the branch is
    // not the condition's counters; the guard refuses it.
    let (_, ls) = trees(
        "Artifact",
        "At the beginning of your upkeep, put a night counter on this artifact. Then if it has eight or more night counters on it, draw a card and remove all of them.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn no_opponent_has_more_is_not_even_one_opponent_having_more() {
    // Guild Artisan, Sword Coast Sailor ([no-opponent-has-more]).
    let (a, ls) = trees(
        "Legendary Enchantment — Background",
        "Commander creatures you own have \"Whenever this creature attacks a player, if no opponent has more life than that player, this creature can't be blocked this turn.\"",
    );
    assert!(
        a.contains("Not(HasMore { who: AnOpponent, what: Life, than: That })"),
        "{a}"
    );
    round_trips(&ls);
    // Near miss: "no opponent has more" of something no `Holding` names
    // is refused, so the line stays unread.
    let (_, ls) = trees(
        "Legendary Enchantment — Background",
        "Commander creatures you own have \"Whenever this creature attacks a player, if no opponent has more creatures than that player, this creature can't be blocked this turn.\"",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}

#[test]
fn discarded_a_card_this_turn_is_the_discard_event_this_turn() {
    // Mysterio's Mirage, Recalibrate, Tinybones, Fanatic of the Harrowing
    // ([discarded-this-turn]).
    let (a, ls) = trees(
        "Creature — Illusion",
        "At the beginning of your end step, if you discarded a card this turn, draw a card.",
    );
    assert!(a.contains("DidThisTurn(Discards { who: You"), "{a}");
    round_trips(&ls);
    let (b, ls) = trees(
        "Sorcery",
        "Return target creature to its owner's hand. If you've discarded a card this turn, draw a card.",
    );
    assert!(b.contains("DidThisTurn(Discards { who: You"), "{b}");
    round_trips(&ls);
    let (c, ls) = trees(
        "Creature — Human",
        "At the beginning of each end step, if an opponent discarded a card this turn, you draw a card.",
    );
    assert!(c.contains("DidThisTurn(Discards { who: AnOpponent"), "{c}");
    round_trips(&ls);
    let (d, ls) = trees(
        "Creature — Human",
        "When this creature enters, each player discards a card. If you discarded a card this way, draw a card.",
    );
    assert!(d.contains("ThisWay(Discards { who: You"), "{d}");
    round_trips(&ls);
    // Near miss: "discarded" with no "this turn" or "this way" after its
    // object names no time, so the guard refuses it.
    let (_, ls) = trees(
        "Creature — Illusion",
        "At the beginning of your end step, if you discarded a card, draw a card.",
    );
    assert!(ls[0].parsed.is_err(), "{:?}", ls[0].parsed.as_ref().ok());
}
