# [no-cards-in-hand]

**Text:** "if that player has no cards in hand" (Ghirapur Orrery, Asylum Visitor, Hollowborn Barghest, Quest for the Nihil Stone), "if an opponent has no cards in hand" (Rekindled Flame, Avatar of Will, Guul Draz Specter), "unless a player has no cards in hand" (Lupine Prototype), "When a player has no cards in hand" (Veiled Crocodile)

**Tree:** `Condition::PlayerHasAtMost { who, at_most: 0, what: CardsInHand }`, the node "an opponent has 10 or less life" already reads, at zero; hellbent's "you have no cards in hand" stays `CardsInHandAtMost(0)`.

**Status:** settled (b106): "no cards" is at most zero cards. The player is read by `player_simple`, so "that player" after "each player's upkeep" is that upkeep's player (`That`), as elsewhere. Rendered "<player> has no cards in hand". Two encodings of the same test remain (`CardsInHandAtMost(0)` for you, `PlayerHasAtMost` for another player), a fold for a later batch. Near miss in unit test `another_player_with_no_cards_in_hand`: "if that player has no cards in their graveyard" is not read by this arm. Unread in .unparsed: Howltooth Hollow ("if each player has", breaks at the permission before it), Nezumi Shortfang ("Then if that player …", breaks at "Then if").
