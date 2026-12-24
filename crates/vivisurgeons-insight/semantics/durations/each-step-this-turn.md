# [each-step-this-turn]

**Text:** "At the beginning of each combat this turn, untap all creatures that attacked this turn" (Full Throttle)

**Tree:** `During { dur: ThisTurn, then: [Delayed { step: Combat(EachTurns), then }] }`, the shape "Whenever you attack this turn, …" has with `DelayedWhenever`; read only for an "each" step (`Upkeep`, `Combat` or `EndStep` with `Whose::EachTurns`), rendered with the duration after the step

**Status:** settled: CR 603.7b, "A delayed triggered ability will trigger only once—the next time its trigger event occurs—unless it has a stated duration, such as "this turn."" "This turn" is that stated duration, so the delayed trigger triggers at the beginning of each combat left in the turn, and not after it ends. A step that names one step ("the end step this turn") is refused, since nothing then repeats (`round_b122::each_combat_this_turn`, failing when the step filter is dropped). Unread: World at War's "At the beginning of that combat" after an added phase; Glorfindel's "each combat this turn" in a blocking restriction
