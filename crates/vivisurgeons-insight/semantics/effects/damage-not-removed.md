# [damage-not-removed]

**Text:** "Damage isn't removed from this creature during cleanup steps." (Ancient Adamantoise)

**Tree:** `Static::DamageNotRemoved(<objects>)`

**Status:** settled (b140): CR 514.2 removes all damage marked on permanents as the second action of the cleanup step; the static exempts its object from that action, so damage stays marked across turns. Other removals still apply: regeneration removes all damage marked on it (CR 701.19a), and the static does nothing while the permanent is phased out (CR 702.26b; Ancient Adamantoise's ruling: "Ancient Adamantoise's second ability won't apply and all marked damage will be removed from it during that cleanup step"; CR 514.2 removes damage from phased-out permanents too). The tree holds only the exemption; those come from the rules, not from it (b141). One static, not a replacement of an event, because the removal is a turn-based action and no event is replaced. The guard: "damage isn't removed from", the object, then "during cleanup steps"; "Damage isn't removed from this creature." stays unread (near miss in `round_nine_b::damage_isnt_removed_during_cleanup`, which fails when the step is optional). The only such line in the corpus. +1 ability.
