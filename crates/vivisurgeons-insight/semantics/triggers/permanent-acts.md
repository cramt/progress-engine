# [permanent-acts]

**Text:** "Whenever a creature you control explores" (Wildgrowth Walker), "Whenever a creature you control connives" (Ultron, Unlimited), "Whenever this creature mutates" (Gemrazer), "When it connives this way" (Psychic Pickpocket)

**Tree:** `Event::PermanentActs { what, action }`, `action` one of `Explores`, `Connives`, `Mutates`

**Status:** settled: the subject is a permanent, not a player: CR 701.44a and 701.50a instruct a permanent to explore or connive, and 701.44b says that permanent "explores" once the process is done; a creature "mutates" when a mutating spell merges with it (CR 702.140d). So not `Performs`, whose subject is a player, and a closed list rather than a verb string; "that creature" after it is the permanent that acted (`trigger_object`) (b45: 35 corpus trees)
