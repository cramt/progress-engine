# [second-target]

**Text:** "a second target" ("Move a +1/+1 counter from target creature onto a second target creature", Daghatar the Adamant)

**Tree:** `OtherTarget { n: N(1), up_to: false, than: EarlierTargets }`, the tree of "another target" after a first target; rendered "another target", and the round trip accepts "a second target" through this named rewrite (`syn::another_target_after_one`)

**Status:** settled (b101; replaces the old quant SecondTarget, whose row read CR 115.3 as letting "a second target" choose the first one again): CR 115.3 says only that one object "can be chosen once for each instance of the word 'target'"; "second" says the object is a different one, as "another" does. Daghatar the Adamant's ruling: "The two targets of the last ability must be different creatures. Either one may be Daghatar the Adamant." That quant let one creature fill both targets, so a counter could be removed and put back on it. Folded as a representation change: 6 corpus trees (Daghatar the Adamant, Leech Bonder, Nesting Grounds, Resourceful Defense, Shuri Wakandan Inventor, Tidus Yuna's Guardian; the other five have no ruling on it and read the same words the same way), proved by a sed of the old snapshot. "Either one may be" the source: `than: EarlierTargets` excludes only the first target
