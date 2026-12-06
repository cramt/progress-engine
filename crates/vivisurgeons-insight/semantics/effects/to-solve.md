# [to-solve]

**Text:** "To solve — You control three or more artifacts." (Case of the Filched Falcon), "To solve — You've gained 5 or more life this turn." (Case of the Uneaten Feast)

**Tree:** `Ability::ToSolve(condition)`, the condition as an "if" reads it; rendered "to solve — [condition]."

**Status:** settled: CR 719.3a, "To solve — [Condition]" means "At the beginning of your end step, if [condition] and this Case is not solved, this Case becomes solved": a triggered ability whose trigger and effect the keyword fixes, so the tree holds the one part that varies, as `KeywordOn { Solved }` holds the ability "Solved —" gates. The three that parsed before read the condition as a static `Control` statement, an ability that says nothing; they are corrections
