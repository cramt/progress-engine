# [counter-choice]

**Text:** "Put a +1/+1 counter or a loyalty counter on it" (Elspeth Conquers Death), "Put a +0/+1 counter or a +1/+0 counter on target creature" (Dwarven Armorer), "This creature enters with your choice of a trample counter or a menace counter on it" (Ferocious Tigorilla), "escapes with your choice of a +1/+1 counter or a flying counter on it" (Tizerus Charger)

**Tree:** one counter whose kind is `CounterKind::OneOf(kinds)`, on the one object, in the node the counter would have without the choice (`PutCounters`, `EntersWithCounters`, `EscapesWithCounters`)

**Status:** settled (b29): CR 608.2d, the player applying the effect makes the choice as it resolves; for a permanent entering with counters, "your choice of" names its controller, who applies the replacement. Not an `Or` of two `PutCounters`: that would say the target twice, and the target is chosen once. Three or more kinds say the noun once ("a +1/+1, first strike, or trample counter", Me, the Immortal); "a reach counter, a vigilance counter, or a trample counter" (2 lines) is not read, since the renderer would say it the short way. On entering and escaping the renderer says "your choice of", as Oracle always does there; after "put", Oracle prints it or not (Assaultron Dominator, Reluctant Role Model), taken through the named rewrite `syn::your_choice_of`. 15 corpus abilities, all new
