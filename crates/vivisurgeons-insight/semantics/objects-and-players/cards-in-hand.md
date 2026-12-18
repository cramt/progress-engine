# [cards-in-hand]

**Text:** "shuffle the cards from your hand into your library, then draw that many cards" (Whirlpool Rider), "that player puts the cards in their hand on the bottom of their library" (Teferi's Puzzle Box), "Target opponent puts the cards from their hand on top of their library" (Head Games)

**Tree:** `Objects { All, card, posts: [In(Hand(w))] }`; named rewrite `syn::cards_in_hand`: "the cards in/from X's hand" -> "all cards from X's hand"

**Status:** settled: with no cards said before them, "the cards" in a hand is every card there, a set by where it is, as "all" says; it was a reference back with nothing to point at (lint unresolved-reference 53 -> 44). Only a bare "cards" whose only post is the hand (b41: 9 corpus trees; Head Games reads it once "the player" does, [that-player]). After a cast trigger the same holds: the spell just cast is on the stack, never in a hand, so "the cards in your hand" can't point back at it (Mindmoil, Arjun, the Shifting Flame, b109; backref.rs `compat`). An event that puts a card into your hand still introduces it: "the card in your hand" after "a card is put into your hand" names that card.
