# [has-keyword]

**Text:** "If it doesn't have suspend, it gains suspend" (Suspend, Delay, Jhoira of the Ghitu), "If that creature has toxic" (Compleat Devotion, Hexgold Slash), "as long as it has defender" (Manor Gargoyle), "When this creature has flying" (Floodgate)

**Tree:** `Condition::Is { what, filter: posts: [WithKeyword(k)] }`, "doesn't have" `WithoutKeyword(k)`

**Status:** settled (b59): whether the object has that keyword ability as the condition is checked, the same test "a creature with flying" makes of an object (CR 702.1: a keyword is an ability the object lists by name). Only a keyword: "has a +1/+1 counter on it" and "has the chosen name" are other tests and read elsewhere. Rendered "it has toxic" / "it doesn't have suspend"; 25 corpus abilities
