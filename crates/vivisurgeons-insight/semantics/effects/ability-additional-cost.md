# [ability-additional-cost]

**Text:** "Mana abilities of this land cost an additional 1 life to activate", "Activated abilities of nontoken Rebels cost an additional "Sacrifice a land" to activate"

**Tree:** `Static::AbilityAdditionalCost { kind, of, cost }`

**Status:** settled: an additional cost, paid with the activation cost (CR 118.8), is not a cost increase (CR 601.2f counts them apart), and an increase is mana only, so `AbilityCostChange` keeps `by: Mana`. The cost is a `Vec<Cost>`, as a spell's `AdditionalCostFor` is; a quoted cost is rendered in its quotes. Thran Portal, Brutal Suppression (b43)
