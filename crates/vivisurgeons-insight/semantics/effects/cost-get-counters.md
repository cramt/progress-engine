# [cost-get-counters]

**Text:** "Ward—Get five poison counters." (The Serpent Society)

**Tree:** `Cost::GetCounters { n, kind }`: the player paying the cost gets that many counters of the kind, as the effect "they get that many poison counters" is `Effect::GetCounters { who, n, kind }`, with no `who` because a cost is always its payer's.

**Status:** settled (b147). CR 702.21a: "Ward [cost] means 'Whenever this permanent becomes the target of a spell or ability an opponent controls, counter that spell or ability unless that player pays [cost].'", so the targeting player gets the counters to keep the spell. 1 corpus ability. Near miss in `round_b147::getting_counters_is_a_cost`: "Target player gets two poison counters." stays the effect.
