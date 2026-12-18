# [until-end-of-combat]

**Text:** "Whenever this creature attacks and isn't blocked, it gets +2/+0 until end of combat." (Murk Dwellers), "{2}: This artifact becomes a 3/6 Golem artifact creature until end of combat. Activate only during combat." (Jade Statue; Battering Ram, Glyph of Destruction)

**Tree:** `Duration::UntilEndOfCombat`, beside `UntilEndOfTurn`.

**Status:** settled (b110): the effect ends with the combat phase, "as soon as the end of combat step ends" (CR 511.3), long before "until end of turn" effects end in the cleanup step (CR 514.2), so it is its own duration. It is kept apart from `ThisCombat`, which bounds a trigger or requirement to the current or coming combat ("blocks this combat if able", "deals combat damage to a player this combat"); whether "until end of combat" said outside combat lasts through the next combat phase is not settled by these cards (every one is created during combat or at its beginning), so the two aren't folded. Near miss in `an_effect_lasts_until_end_of_combat`: "at end of combat" stays the delayed step `EndOfCombat`. Unread: "Until end of combat, you don't lose this mana as steps end" (Avatar Roku, Fire Lord Ozai), "Until end of combat on your next turn, you may play that card".
