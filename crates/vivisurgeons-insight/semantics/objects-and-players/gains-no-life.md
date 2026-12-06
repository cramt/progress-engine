# [gains-no-life]

**Text:** "If a player would gain life, that player gains no life instead"

**Tree:** `Replacement { event: GainsLife(APlayer), instead: [GainLife { who: That, n: N(0) }] }`

**Status:** settled: the replacement gains 0 life, and a player who gains 0 life has no life gain event (CR 119.10), so nothing that waits on life gained sees one; the renderer says `N(0)` life as "no life" (Sulfuric Vortex; 1 corpus ability)
