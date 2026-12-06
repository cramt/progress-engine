# [with-non-mana-ability]

**Text:** "Each land with an activated ability that isn't a mana ability" (Tsabo's Web), "target land with an activated ability that isn't a mana ability" (Ravager Wurm), "creature cards with activated abilities that aren't mana abilities" (Tazri, Stalwart Survivor)

**Tree:** `Post::WithNonManaAbilityOf(kind)`, apart from `WithAbilityOf(kind)`; "with an activated ability" is `WithAbilityOf(Activated)` as "with a cycling ability" is

**Status:** settled (b62): the relative clause says which ability, so it is the ability's test, not the land's: a land qualifies if one of its activated abilities isn't a mana ability (CR 605.1a), whatever else it has. A mana ability is an activated ability that has no target, could add mana and isn't a loyalty ability (Tsabo's Web's ruling). Any other kind after "that isn't a" ("that aren't loyalty abilities") stays the object's `Not(ThatIs(…))`
