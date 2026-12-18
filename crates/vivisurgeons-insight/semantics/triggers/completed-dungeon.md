# [completed-dungeon]

**Text:** "Other creatures you control get +1/+1 as long as you've completed a dungeon." (Nadaar, Selfless Paladin), "If you've completed a dungeon, untap all creatures you control instead." (White Plume Adventurer), "Create three of those tokens instead if you've completed a dungeon." (Safana, Calimport Cutthroat), "Activate only if you've completed a dungeon." (Sarevok's Tome)

**Tree:** `Condition::CompletedDungeon(Player)`

**Status:** settled (b109): "A player completes a dungeon as that dungeon card is removed from the game" (CR 309.7); "you've completed a dungeon" asks whether that has happened to you at any point this game, so it stays true once it is. Only "a dungeon": a named one ("if you haven't completed Tomb of Annihilation", Acererak) is a different test and is not read by this arm (near miss in `you_have_completed_a_dungeon`). Unread siblings: Acererak the Archlich (the named dungeon), and four lines that now break later: "redistribute any number of players' life totals", "becomes a Bird with base power and toughness 1/1 and flying until end of turn", "you gain life equal to the damage dealt", "exile their hand and draw a number of cards".
