# [has-and-is]

**Text:** "Whenever a nontoken, non-Angel creature you control dies, return that card to the battlefield under its owner's control with a +1/+1 counter on it. It has flying and is an Angel in addition to its other types." (Valkyrie's Call)

**Tree:** `IsNow { what: <it>, types: [Subtype("angel")], keeps: OtherTypes, pt: None, gains: [flying], abilities: [] }`, the node "Each of them is a 1/1 Spirit with flying in addition to its other types" (Storm of Souls) already is: the keywords in `gains`

**Status:** settled (b130): "has flying and is an Angel" and "is an Angel with flying" say one thing, an Angel in addition to its other types (layer 4) with flying (layer 6), from the same effect (CR 613.1d, 613.1f). Read in effects.rs only as "it has <keywords> and is a/an <types> <what it keeps>"; with no "in addition to …" ("It has flying and is an Angel") it is refused, since that would replace its types. The renderer says an `IsNow` with keywords and neither a size nor quoted abilities in this order (the three trees with quoted abilities, Bronzehide Lion, Harold and Bob, Old-Growth Troll, keep theirs). 1 corpus ability gained at b130. "It's a Skeleton in addition to its other types and has no abilities" (Xu-Ifit, Osteoharmonist) reads since b155, its loss in the `IsNow`'s `loses` since b156 ([has-no-abilities], [as-it-enters]).
