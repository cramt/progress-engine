# [has-exactly]

**Text:** "At the beginning of your upkeep, if you have exactly 1 life, you win the game." (Near-Death Experience), "if you have exactly thirteen cards in your hand" (Triskaidekaphile), "Activate only if you have exactly seven cards in hand." (Library of Alexandria, Magus of the Library), "if you have exactly 13 life" (Jerren, Corrupted Bishop, Disciple of Perdition), "If target player has exactly 10 life" (Hidetsugu's Second Rite)

**Tree:** `Condition::PlayerHasExactly { who, n, what: Holding }`, the equality beside `PlayerHas` (at least), `PlayerHasAtMost` and `PlayerHasFewerThan`

**Status:** settled (b113): exactly that many, neither more nor fewer. A fourth variant of one comparison is the pattern those three set; folding them into one `PlayerHas { op, n }` is a representation follow-up, not done here. Only a number is read after "exactly" (near miss in unit test `player_has_exactly`: "exactly as much life as an opponent" is refused). Unread: The Biblioplex ("exactly zero or exactly seven cards in hand")
