# [tap-and-act]

**Text:** "Tap and goad the chosen creatures" (Fell Beast's Shriek), "Untap and goad that creature" (Besmirch)

**Tree:** `Tap(x)` or `Untap(x)`, then `ActionOn { name, what: x }` with the same object; rendered as one clause, "tap and goad x"

**Status:** settled: both verbs act on the object said once after the second (CR 701.26a taps a permanent, CR 701.15a goads a creature). The tree said an objectless `Action { name: "tap" }`, which tapped nothing; "tap" and "untap" are never objectless keyword actions now. Only a keyword action with no rule of its own follows the "and" (`ACTIONS_ON_OBJECTS`); "Tap and exile target creature" stays unread. 2 corpus trees (b65), the only objectless `Action`s whose verb takes an object (the b18 supervisor decision)

---

**Text:** "untap ~, goad it, and it can't be sacrificed this turn" (Slicer, Hired Muscle)

**Tree:** `Untap(SelfRef)`, `ActionOn { name: "goad", what: SelfRef }`, as "untap and goad ~"

**Status:** settled (b107): the two verbs act on one object whether it is said once ("untap and goad ~") or said again as "it" ("untap ~, goad it"); the round trip takes both through `syn::verbs_share_object`
