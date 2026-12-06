# [choose-as-cost]

**Text:** "As an additional cost to cast this spell, you may choose a creature type and behold two creatures of that type" (Celestial Reunion), "As an additional cost to cast this spell, choose a creature type" (Caller of the Hunt)

**Tree:** `Cost::Choose(CreatureType)` in the cost list, "that type" after it `OfThatType` as after an effect's choice

**Status:** settled (b77): CR 601.2f, additional costs are part of the total cost determined as the spell is cast, so the type is chosen then, before "the chosen type" on the spell's other line is read. Only a creature type (near-miss test with a color): no other choice is printed as a cost
