# [different-names-among]

**Text:** "Activate only if there are nine or more lands with different names among the basic, Sphere, and Locus lands you control" (Monument to Perfection)

**Tree:** `AmountIs { DifferentNamesAmong(objects), Ge, N }`: how many distinct names the objects have between them, "the …" being every such object (`Quant::Plural`)

**Status:** settled (b82): N or more lands with different names among them is N or more distinct names among them, as [different-values-among] counts values; the noun before "with different names" must be the card type every alternative of the set ends in, so the tree drops it and the renderer says it from the set. Not "a card named …"'s name, and not a search's "up to five land cards with different names" (`Post::DifferentNames`, a constraint on the set chosen). 1 ability
