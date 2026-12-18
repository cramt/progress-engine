# [all-counters-removed-by-damage]

**Text:** "As long as you control a creature, if damage dealt to a planeswalker you control of the chosen type would result in all loyalty counters on it being removed, instead all but one of those counters are removed." (Deification)

**Tree:** `Static::Replacement { event: Event::DamageRemovesAllCounters { to, kind }, instead: [RemoveCounters { n: Minus(ThatMany, N(1)), kind, from: <it> }] }`, under the `AsLongAs`; "it" is the planeswalker the event says, bound in the static's `Let`

**Status:** settled (b109): "Damage dealt to a planeswalker results in that many loyalty counters being removed from it" (CR 306.8, 120.3c). The replacement changes only that removal: the damage is still dealt (the card's ruling: "Deification's last ability doesn't prevent damage. All damage is still dealt to the affected planeswalkers, and any additional effects of that damage will still happen"), and of the counters it would remove, which are all the ones on it, all but one go. So the event is the counter removal damage causes when it would be every counter of the kind, and the effect removes "those counters" less one. One arm reads the whole sentence; no other card says it (near miss in `damage_that_would_remove_every_loyalty_counter_leaves_one`: "instead half of those counters are removed" is not read as this).
