# [bolster-chooses]

**Text:** "Whenever you attack, bolster 2. The chosen creature gains trample until end of turn. When that creature deals combat damage to a player this turn, convert ~." (Optimus Prime, Hero)

**Tree:** `With { bind: [Made], then: [Action { name: "bolster", .. }, …] }`; "the chosen creature" and "that creature" are `Bound(0)`, the creature bolster chose

**Status:** settled (b107): "Bolster N" means "Choose a creature you control with the least toughness or tied for least toughness among creatures you control. Put N +1/+1 counters on that creature" (CR 701.39a), so bolster introduces the creature it chooses, as manifest introduces its card, and "the chosen creature" (`Marked(Chosen)`) names it. A binder is made only where something refers back, so the 23 other bolster trees don't move. The delayed trigger's "that creature" is the same creature, chosen as this ability resolved. Near miss: proliferate chooses no creature, and "the chosen creature" after it stays `Unresolved`
