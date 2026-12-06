# [instead-that-damage]

**Text:** "This artifact deals damage equal to …. If the revealed land card was a Mountain, this artifact deals double that damage instead."

**Tree:** `Instead { [ThatDamage { n: Twice(ThatDamage) }] }`

**Status:** settled: the damage of the effect "instead" replaces, which is never dealt, so it is not `Amount::Damage` ("dealt this way"); the replaced effect is the event `ThatDamage` names (Goblin Charbelcher)
