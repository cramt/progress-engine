# [this-combat-duration]

**Text:** "Whenever ~ attacks alone, it can't be blocked this combat." (Ma Chao, Western Warrior, Yuan Shao's Infantry), "That creature can't block this combat." (Forgestoker Dragon, Flummoxed Cyclops), "they can't attack you this combat" (Champions of Minas Tirith), "it can't be blocked by creatures with greater power this combat" (Tadeas, Juniper Ascendant), "the next time target creature would deal combat damage to one or more players this combat" (Ria Ivor, Bane of Bladehold)

**Tree:** the effect's `dur: Duration::ThisCombat`

**Status:** settled (b120): an effect that lasts "this combat" ends with the combat phase (CR 506.1), as `Duration::ThisCombat` already says for a delayed trigger; the general `duration` reader now takes the words too, after "this turn". 7 abilities gained, 0 trees moved. A requirement's own span stays in its rule: "attacks this combat if able" is `AttacksThisCombat` with `dur: Permanent` ([this-combat-if-able]), read before any trailing duration (near miss in unit test `this_combat_is_a_duration`)
