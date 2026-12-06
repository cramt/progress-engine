# [instead-subject]

**Text:** "Burst Lightning deals 2 damage to any target. If this spell was kicked, it deals 4 damage instead", "Frost Bite … If you control three or more snow permanents, it deals 3 damage instead", "It deals 5 damage instead if you control a Spacecraft"

**Tree:** the source of the `Instead`'s `Damage` is what the source of the `Damage` it replaces settled on, here `SelfRef`

**Status:** settled: an "instead" says the effect before it again with a part changed, so its subject is that effect's subject, however many objects were named between. The nearest-that-fits pick took the target, so the target dealt damage to itself (Shivan Fire, Roil Eruption, Firebending Lesson, Cinder Strike, Stonesplitter Bolt), or each creature damaged was the source (Breath of Darigaaz, Canopy Surge, Cinderclasm). 12 corpus trees, none pinned. Dividing the damage is still dealing it: Fight with Fire's kicked "it deals 10 damage divided as you choose among any number of targets instead" replaces "~ deals 5 damage to target creature", so its source is the spell too (b45, `DamageDivided` a source like `Damage`)
