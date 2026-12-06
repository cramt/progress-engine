# [simultaneously]

**Text:** "Simultaneously untap all tapped creatures and tap all untapped creatures", "If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield"

**Tree:** `Simultaneously([..])` around the joined clauses, the subject said once before "simultaneously"; "both targets are still legal as this ability resolves" is `Condition::TargetsStillLegal`

**Status:** settled: the clauses happen at once, not in order (Breaking Wave, Goblin Welder). TargetsStillLegal asks CR 608.2b's check of each target, where the rule alone resolves the ability if any one target is legal
