# [energy-equal-to]

**Text:** "you get an amount of {E} (energy counters) equal to the number of artifact creatures you control" (Robobrain War Mind, Scurry of Gremlins, The Motherlode), "… equal to its mana value" (Electrosiphon), "… equal to the amount of mana spent to cast that spell" (Aetherflux Conduit), "… equal to the greatest power among creatures you control" (Peema Aether-Seer)

**Tree:** `Effect::GetEnergy(n)`, the node "you get {E}{E}" is too (`N(2)`), with the measured amount; rendered "you get an amount of {E} equal to <n>" for a measure or a count, as symbols or a number before one for `N`, and as the amount before a symbol otherwise.

**Status:** settled (b111): CR 107.14, "The energy symbol is {E}. It represents one energy counter": getting {E} N times and getting "an amount of {E} equal to N" both give the player N energy counters, so one node holds both. Unread: Rampaging Aetherhood (breaks after, at "Then you may pay one or more {E}").
