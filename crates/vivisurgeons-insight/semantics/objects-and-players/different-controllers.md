# [different-controllers]

**Text:** "Choose two target creatures controlled by different players" (Run Away Together), "exchange control of two other target creatures controlled by different players" (Kitsune, Dragon's Daughter), "exile any number of target creatures controlled by different players" (Chaos Mutation, Lagrella, the Magpie), "up to two target artifacts and/or enchantments controlled by different players" (Protector of the Wastes)

**Tree:** `Post::DifferentControllers` on the target group's filter: a restriction across the chosen objects, no two of which have one controller, as `Post::DifferentNames` and `Post::DifferentValues` are across theirs

**Status:** settled: it limits which set of targets is legal as a whole, checked as the targets are chosen (CR 601.2c) and again on resolution, so it belongs on the group, not on any one object. The arm is the literal phrase "controlled by different players"; "controlled by different opponents" says something else (it excludes you) and is not read by it (`round_b122::targets_controlled_by_different_players`). Unread: Modify Memory's "If you control neither creature" breaks later; "controlled by" followed by a player ("target nonland permanent controlled by a player …") is a separate, unread phrase
