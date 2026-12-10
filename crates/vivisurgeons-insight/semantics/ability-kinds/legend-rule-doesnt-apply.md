# [legend-rule-doesnt-apply]

**Text:** "The "legend rule" doesn't apply to permanents you control." (Sakashima of a Thousand Faces, Mirror Box), "… to Slivers you control" (Sliver Gravemother), "… to creature tokens you control" (The Master, Multiplied), "The "legend rule" doesn't apply." (Mirror Gallery)

**Tree:** `Static::LegendRuleDoesntApply(Some(objects))`; `None` when no objects are named

**Status:** settled (b96): the state-based action CR 704.5j calls the "legend rule" is not performed for the named permanents, so two legendary permanents with the same name stay; with no objects named it applies to no permanent. Static only: Hall of Echoes' "… to permanents you control this turn" is a one-shot effect with a duration and is not read here, and Brothers Yamazaki's "If there are exactly two permanents named ~ …, the "legend rule" doesn't apply to them" needs its condition first; both stay unread.
