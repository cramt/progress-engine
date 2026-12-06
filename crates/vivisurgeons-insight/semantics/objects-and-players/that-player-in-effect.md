# [that-player-in-effect]

**Text:** "deals damage to target player equal to the number of cards in that player's hand", "Each player loses 1 life for each creature they control", "defending player loses 1 life for each card in their graveyard"

**Tree:** `Player::That` in an effect's amount or in the set of its trailing `ForEach`, which the tree holds before the player the effect names

**Status:** settled: the player that same effect names, when no player was named before it; the tree holds the amount and a trailing "for each" first where the text says them after. That player is never you: "that player" and "they" are third person, so where the effect's player is you ("you gain 1 life for each artifact that player controls", "You create a … token for each … card in that player's graveyard") it is the player named before, by the trigger (Cavern-Hoard Dragon, Emissary of Hope), an earlier sentence (Search Warrant, Wreck Hunter, Coerced Confession, Patient Rebuilding), and with none it dangles. Where the effect's player is "each player" or "each opponent" it is each of them in turn ("Each player loses 1 life for each creature they control"). Guiltfeeder is this, not a misplaced referent, and `insight lint` reads it so: the lint never lets "you" answer "that player"
