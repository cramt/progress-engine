# [except-controllers-turn]

**Text:** "Each spell costs {3} more to cast except during its controller's turn" (Defense Grid)

**Tree:** the cost change's spells carry `NotDuringControllersTurn`: each spell whose controller isn't taking the current turn. The renderer says it back as "except during its controller's turn" after the cost

**Status:** settled (b88, amended b89): the exception is about each spell, not the game's turn, so it is a filter on the spells and not a static `If` over the whole change. b88 wrote it `NotControlledBy(Active)` (CR 102.1, "The active player is the player whose turn it is"), but in Two-Headed Giant both teammates take the turn and CR 805.9 makes "the active player" one specific player of the two, so the other teammate's spells would still cost {3} more on their own turn; Defense Grid's ruling says "In Two-Headed Giant, spells don't cost extra on your own turn". So the post asks whether the spell's controller is taking the turn, not who the active player is. Read only after "to cast" with no "for each", over spells; "except during your turn" is a different player and stays unread (1 corpus tree)
