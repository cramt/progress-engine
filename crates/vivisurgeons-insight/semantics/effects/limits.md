# [limits]

**Text:** "Activate only during your turn and only once each turn.", "Activate only if … and only once."

**Tree:** one `Limit` each: `OnlyDuringYourTurn`, `TimesPerTurn(1)`, `OnlyIf`, `Once`, `OnlyDuringYourUpkeep`

**Status:** settled: two restrictions on one ability, "activate only" said once (`syn::only_again`); "only once" is once for the object, apart from "once each turn"

"Activate no more than twice each turn", "… three times each turn" (Pit Imp, Sewer Rats; b95) is `TimesPerTurn(n)`, the limit "Activate only twice each turn" says: named rewrite `syn::activate_only_or_no_more_than`. `TimesPerTurn` holds the count (b95 folded the once-a-turn limit and Nadu's twice-a-turn trigger limit into it), and "twice"/"N times" must be followed by "each turn".
