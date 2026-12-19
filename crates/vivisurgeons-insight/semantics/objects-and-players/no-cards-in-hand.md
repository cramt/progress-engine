# [no-cards-in-hand]

**Text:** "if that player has no cards in hand" (Ghirapur Orrery, Asylum Visitor, Hollowborn Barghest, Quest for the Nihil Stone), "if an opponent has no cards in hand" (Rekindled Flame, Avatar of Will, Guul Draz Specter), "unless a player has no cards in hand" (Lupine Prototype), "When a player has no cards in hand" (Veiled Crocodile)

**Tree:** `Condition::PlayerHas { who, op: Op::Le, n: 0, what: CardsInHand }`, the node "an opponent has 10 or less life" reads, at zero; hellbent's "you have no cards in hand" is the same node with `who: You`.

**Status:** settled (b106): "no cards" is at most zero cards. The player is "you" or one `player_simple` reads, so "that player" after "each player's upkeep" is that upkeep's player (`That`), as elsewhere. Rendered "<player> has no cards in hand". The two encodings this left, one for you and one for another player, are folded into one `PlayerHas` with an `Op`, as are the separate nodes for at least, at most, exactly and fewer than. Near miss in unit test `another_player_with_no_cards_in_hand`: "if that player has no cards in their graveyard" is not read by this arm. Unread in .unparsed: Howltooth Hollow ("if each player has", breaks at the permission before it), Nezumi Shortfang ("Then if that player …", breaks at "Then if").
