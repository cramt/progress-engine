# [on-spend]

**Text:** "Add {R}{R}. If any of that mana is spent on a creature spell, it gains haste until end of turn."

**Tree:** `OnSpend { of, on, then }`, not `If { … }`

**Status:** settled: CR 106.6, an additional effect on the spell the mana is spent on, applied as it is spent; an "if" checked as the ability resolves would always be false, since none of the mana is spent yet. Arena of Glory, Generator Servant, Opal Palace. "When that mana is spent to cast …" (Pyromancer's Goggles, Primal Amulet, Path of Ancestry) is a delayed trigger, `DelayedWhen`, as before
