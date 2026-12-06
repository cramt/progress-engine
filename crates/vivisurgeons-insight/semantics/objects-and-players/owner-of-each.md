# [owner-of-each]

**Text:** "If guilty gets more votes, the owner of each card exiled with this Saga puts that card on the bottom of their library" (Trial of a Time Lord), "The controller of each of those artifacts gains life equal to its mana value" (Seeds of Innocence)

**Tree:** `ForEach { each, then }` whose first clause's subject is `OwnerOf`/`ControllerOf` of the loop's object, the tree "for each card exiled with this Saga, its owner puts that card …" has (Aetherspouts, Curse of the Swine); the round trip takes "the owner of each X <verb>" through this named rewrite (`syn::owner_of_each`)

**Status:** settled: each object's own owner or controller acts, one object at a time; the tree said `OwnerOf(<the whole set>)` and `ControllerOf(<the whole set>)`, one owner or controller for all of them, which no set of cards with several owners has ([each-itself]), and Seeds of Innocence's "each of those artifacts" lost its "each" altogether. "its mana value" is then the loop's object, each artifact's own. 2 corpus trees (b46); lint `plural-bound-property` 4 -> 1
