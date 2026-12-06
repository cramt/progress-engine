# [except-controllers-turn]

**Text:** "Each spell costs {3} more to cast except during its controller's turn" (Defense Grid)

**Tree:** the cost change's spells carry `NotControlledBy(Active)`: each spell whose controller is not the active player. The renderer says it back as "except during its controller's turn" after the cost

**Status:** settled (b88): CR 102.1, "The active player is the player whose turn it is", so a spell cast outside its controller's turn is exactly one the active player doesn't control. The exception is about each spell, not the game's turn, so it is a filter on the spells and not a static `If` over the whole change. Read only after "to cast" with no "for each", over spells; "except during your turn" is a different player and stays unread (1 corpus tree)
