# [copy-also-is-again]

**Text:** "Create a token that's a copy of it, except it isn't legendary and is a Mutant in addition to its other types." (The Cloning of Shredder)

**Tree:** `CreateCopy { except: [IsNot([Supertype("legendary")]), AlsoIs([Subtype("mutant")])], .. }`, the tree of "… and it's a Mutant in addition to its other types"

**Status:** settled (b118): both exceptions are of the one copy (CR 707.9b); English says the copy once. The guard is a second or later exception, after "and" or a comma, that reads "is" or "are", "a"/"an", a type group and "in addition to its/their other types"; a bare "and is a Mutant" with no "in addition" is not read. Named rewrite `syn::copy_is_again`. Unread: "is an artifact in addition to its other types, and has myriad" (Auton Soldier) and "is a Reflection in addition to its other types, and has …" (The Apprentice's Folly) break at "has", a subject-less `Has`
