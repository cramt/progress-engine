# [opponents-you-attacked]

**Text:** "where X is the number of opponents you attacked this turn" (Battlefront: Kurn, Son of Mogh, Worf, Korok, Martok, Galvanizing Tenor, The Beacon of Kahless), "equal to the number of opponents you attacked this turn" (Militant Angel), "costs {1} less to cast for each opponent you attacked this turn" (Own the Day, Fast Forward)

**Tree:** `Post::WereAttackedBy(You)` on an opponent object, counted by `CountOf` or a cost change's `per`. Read only right after "opponent(s)"/"player(s)": a creature is never what you attack with that phrase.

**Status:** settled (b111): CR 508.1b, the active player announces "which player, planeswalker, or battle each of the chosen creatures is attacking". The Battlefront rulings fix what counts: "Battlefront abilities won't count an opponent if you attacked only planeswalkers that player controlled and/or battles that player protected and not the player themself", and an opponent attacked this turn who left the game later in the turn is still counted. So the post holds of the player themself attacked, at any combat this turn, and leaving the game doesn't remove them. Unread: "the number of players you attacked this combat" (one card: needs this-combat on the post).
