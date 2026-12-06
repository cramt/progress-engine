# [craft-materials]

**Text:** "Craft with artifact {3}{W}{W}", "Craft with one or more creatures {5}", "Craft with four or more nonlands with activated abilities {8}{U}"

**Tree:** `Keyword { name: "craft", param: CostFor { what, cost } }`: `what` is the materials, `cost` the mana; a bare singular noun ("artifact", "Island") is `Quant::One`, a counted one keeps its count; "nonlands" holds the type singular, `Non("land")`

**Status:** settled: CR 702.167a, "[materials] is a description of one or more objects"; the keyword stands for the activated ability, which this tree does not spell out
