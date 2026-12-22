# [when-and-at]

**Text:** "When this artifact enters and at the beginning of your upkeep", "At the beginning of your upkeep and whenever you cast a white spell, put a charge counter on this artifact." (Shrine of Loyal Legions), "At the beginning of your upkeep and whenever enchanted land becomes tapped" (Orcish Mine)

**Tree:** `Trigger::WhenAndAt(event, step)`, whichever is said first

**Status:** settled: one ability with two trigger conditions (CR 603.1b), an event and a step, as "When X and whenever Y" has two events. The order they are printed in is no part of the ability (b116: the step-first Shrines read as the same node, and the renderer offers either order). Only an event after "and whenever"/"and when": "At the beginning of your upkeep and your draw step" stays unread (near miss in `round_b116::step_and_whenever`).
