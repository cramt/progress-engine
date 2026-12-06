# [mana-spent-trigger]

**Text:** "When you spend this mana to cast a Dragon creature spell, scry 2.", "When that mana is spent to cast an instant or sorcery spell, copy that spell", "When you spend this mana to cast a spell or activate an ability"

**Tree:** `DelayedWhen { event: ManaSpent(uses), then }`, the uses as "Spend this mana only …" reads them; none for a bare "When that mana is spent"

**Status:** settled: CR 106.6, a delayed triggered ability that triggers when the mana is spent, unlike an "If" that is an effect on the spell ([on-spend]). It was `ManaSpentToCast(Objects)`, which could not say an ability (Sunken Palace)
