# [once-each-turn-permission]

**Text:** "Once each turn, you may cast an instant or sorcery spell from the top of your library", "Once during each of your turns, you may cast a creature spell from your graveyard"

**Tree:** `Static::Once { yours, then }` around the permission; with "If you cast a spell this way, …" after it, the `Once` is the permission of `PermissionRules`

**Status:** settled: the permission may be used once a turn, in your own turns only when `yours` ([while-permissions], [cast-paying] for the permissions inside). Edgar, Master Machinist's "that artifact enters tapped" is a rule of the spells cast through it, as Noctis's is (10 corpus abilities)
