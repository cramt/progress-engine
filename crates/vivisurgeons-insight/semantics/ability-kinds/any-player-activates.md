# [any-player-activates]

**Text:** "{1}: This creature gets +1/+1 until end of turn. Any player may activate this ability." (Flailing Manticore), "… Any player may activate this ability but only as a sorcery." (Scandalmonger, Endbringer's Revel)

**Tree:** `Limit::AnyPlayerMayActivate`, then the activation limits "but only" says, in the same list as "Activate only …" puts them

**Status:** settled: CR 602.2, only an object's controller can activate its activated ability "unless the object specifically says otherwise", and CR 602.2a, the player who activates it controls the ability, so "you" in its effect is that player (Xantcha's "you draw a card"). "But only during their turn", "during their upkeep" and "during their draw step" are the activator's own, so the controller's: `OnlyDuringYourTurn`, `OnlyDuringYourUpkeep`, `OnlyIf(InStep(DrawStep(Yours)))`, rendered back with "their" (Well of Knowledge's ruling: "Each player may use this ability as many times as they choose during their turn's draw step"); "during any upkeep step" is `OnlyIf(InStep(Upkeep(Each)))` (Armageddon Clock, Infinite Hourglass; b61, 4 corpus abilities). "During their turn before the end step" (Mana Cache) is not read yet: no turn point names the end step
