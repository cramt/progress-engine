# [remove-all-counters-cost]

**Text:** "{1}, {T}, Remove all pain counters from this artifact: It deals damage to target creature equal to the number of pain counters removed this way." (Torture Chamber), "{2}, {T}, Remove all charge counters from this artifact: It deals that much damage to target creature." (Relic Amulet), Geometric Nexus, Jar of Eyeballs, Molten Hydra, Essence Bottle, Hankyu's quoted ability

**Tree:** `Cost::RemoveAllCountersOf { kind, from }`, the cost twin of `Effect::RemoveAllCountersOf`; "the number of <kind> counters removed this way" is `CountOf(counters of the kind, Marked(Removed))` and "that much" is `ThatMany`, as after "Remove any number of" (the Mana Batteries)

**Status:** settled (b109): a cost of "all" counters of a kind removes however many are there; the count is what "removed this way" and "that much" read. Whether it can be paid with none is left to the rules engine (no rule names it; CR 118.3 only bars paying a cost without the resources to pay it fully). No `Amount` says "all", so the cost has its own variant, as the effect already did. Only a named kind: "Remove all counters from ~" (any kinds) is not read by this arm (near miss in `removing_all_counters_of_a_kind_is_a_cost`).
