# [attacking-is-the-attacker]

**Text:** "Whenever enchanted creature attacks and isn't blocked, its controller may have it deal damage equal to its power plus 2 to another target creature. If that player does, the attacking creature assigns no combat damage this turn." (Farrel's Mantle)

**Tree:** a reference described as attacking ("the attacking creature") binds the creature the trigger's attack event names (`Attacks`, `AttacksUnblocked`, or the attacker of `AttacksAnyOf`), over any other candidate that fits the description

**Status:** settled (b105): the trigger's event says which creature attacked; "the attacking creature" in its effect is that creature, as "it" is, and not another target creature that may or may not be attacking. Nearest-that-fits had picked the damaged target (whose filter says only "creature"). Only when the trigger names an attacker: with a block trigger ("Whenever enchanted creature blocks"), the blocker isn't attacking and the reference keeps the other candidate (the near miss in unit test `assigns_no_combat_damage_and_the_attacking_creature_is_the_attacker`). Moved no parsed tree at b105 (snapshot diff against the previous commit: only new trees).
