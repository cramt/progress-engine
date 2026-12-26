# [during-combat-static]

**Text:** "During combat, players can't cast spells or activate abilities that aren't mana abilities" (Yuriko, Blade of the Mighty), "During combat, players can't cast instant spells …" (Hand to Hand), "Players can't cast spells during combat" (Basandra, Battle Seraph), "Your opponents can't cast spells during combat" (Marisi, Breaker of the Coil; Megatron, Tyrant)

**Tree:** `Static::AsLongAs { order: Leading | Trailing, cond: DuringCombat, then }`, the condition "Cast this spell only during combat" already reads as, rendered back "during combat, …" or "… during combat" by its order.

**Status:** settled (b145): the static applies while it is the combat phase, from the beginning of combat step through the end of combat step (CR 506.1), and at no other time; Basandra's ruling: "players can't cast any spells during the combat phase, including permanent spells with flash". The mirror of [during-your-turn] for the phase. Unread: Djinn of Infinite Deceits' "You can't activate this ability during combat" (an activation limit, not a static), Cathedral Membrane's "When this creature dies during combat" (a trigger condition).
