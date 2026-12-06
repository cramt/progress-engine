# [cycling-ability]

**Text:** "exile target card with a cycling ability", "spells that have a cycling ability", "if you cycled two or more cards this turn"

**Tree:** `Post::WithAbilityOf(AbilityKind::Cycling)`, `DidThisTurn(Cycles { You, two or more cards })`

**Status:** settled: a cycling ability is cycling or any typecycling (CR 702.29f), so it is a kind of ability, apart from `WithKeyword("cycling")`, which a landcycling card lacks. The condition counts like "cast two or more spells this turn" ([cast-another-spell]). "with a", "that has a" and the plural are `syn::with_ability`
