# [have-it-act]

**Text:** "Whenever another Villain you control enters, you may have it connive." (Baron Strucker, HYDRA Overlord)

**Tree:** `May { who: You, then: [Action { by: Some(<object>), name, n }] }`: the object's keyword action, as "~ connives" reads, under the `may`. The renderer says "have <object> <verb>" in the plain form under a `may`, as it does for "you may have this land deal 3 damage" and "you may have it fight".

**Status:** settled (b147). CR 701.50a: "Certain spells and abilities instruct a permanent to connive"; the "you may have" says who chooses whether it happens, as for every other object's verb the rule reads after "may" (the "have" arm in `effects.rs`). Only an `Action` with an object as its subject; an objectless one is the player's own. 1 corpus ability. Near miss in `round_b147::you_may_have_it_take_a_keyword_action`: "it connives" without "you may have" keeps its plain subject form.
