# [double-each-kind]

**Text:** "Double the number of each kind of counter on target creature" (Ferrafor, Young Yew, Vorel of the Hull Clade, Deepglow Skate)

**Tree:** `DoubleCounters { kind: None, on }`; a named kind ("+1/+1 counters") is `kind: Some(k)`

**Status:** settled (b107): CR 701.10e, "To double the number of a kind of counters on a player or permanent, give that player or permanent as many of those counters as that player or permanent already has", done for every kind there. `kind: None` meant a bare "counters" before, which no card says (0 trees in b107's baseline, 0 failing lines), so the renderer now says "each kind of counter" for it. Open: Arna Kennerüd ("on it. Then for each nontoken permanent attached to it") breaks after the doubling
