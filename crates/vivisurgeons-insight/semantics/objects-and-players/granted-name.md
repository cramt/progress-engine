# [granted-name]

**Text:** Enchanted creature has "… Put that card onto the battlefield and attach ~ to it", Equipped creature has "{T}, Sacrifice ~: ~ deals 2 damage to any target"

**Tree:** `Quant::Granter` for the card's name inside a quoted ability; "this creature" in the same quote stays `SelfRef`, the object that has the ability

**Status:** settled: CR 201.5a, a granted ability that names its grantor's source by name means only that object. Shifting Shadow's Aura is attached, Blazing Torch is sacrificed, not the creature. Read from the position: a name inside quotes is the grantor's (19 corpus abilities; "named ~" in a quote is the printed name, [named-self])
