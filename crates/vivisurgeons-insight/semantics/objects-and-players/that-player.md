# [that-player]

**Text:** "that player", "they", "the player", "that opponent"

**Tree:** `Player::That`

**Status:** settled: one back-reference; "that opponent" names the player by what it is, as "that creature" does an object ("That opponent may put an artifact, creature, enchantment, or land card from their hand onto the battlefield", Metamorphose; "the top card of that opponent's library", Gonti, Night Minister; "that opponent discards a card", Zhang Liao: any player slot reads it, and the renderer says it through `syn::their`). "The player" is the same, but not "the player who …", "with …", "of …", "to …" or "that …", which describe one: Rootwater Thief's and Quiet Speculation's "then the player shuffles" shuffle the searched library's owner, where they read as an `Action` of an `Unresolved` object (b41: 3 corpus trees, and 9 abilities that now parse: Ashling, the Extinguisher, Doomsday Specter, Head Games, Polymorph …). A damage recipient reads it too: "deals X damage to the player" (Monsoon, Angel's Trumpet, Darigaaz, Overabundance) is `Recipient::Player(That)`, never an `Unresolved` object of kind player (b142: 3 trees moved; the same guard, plus "the player or …")
