# [loses-unspent-mana]

**Text:** "they tap all lands with mana abilities they control and lose all unspent mana" (Power Sink), "that player loses all unspent mana" (Mana Short), "Each player loses all unspent mana" (Worldpurge)

**Tree:** `Effect::LosesUnspentMana(player)`: that player's mana pool empties now, as it does at the end of each step and phase

**Status:** settled (b71): CR 106.4, "Each player's mana pool empties at the end of each step and phase, and the player is said to lose this mana". A player-level effect like `LoseGame`, said after the subject it continues. 3 cards (Power Sink is mtgo-logs). Drain Power's "and you add the mana lost this way" and Pygmy Hippo's "activate a mana ability of each land they control" still break before it
