# [cant-sacrifice]

**Text:** "You can't sacrifice Treasure tokens" (Quark, Humble Proprietor), "You can't sacrifice those creatures this turn" (Call for Aid)

**Tree:** `PlayerRule::CantSacrifice(<objects>)` in a `PlayerRestrict` of the player said, a `Static` or, with a duration, an `Effect`.

**Status:** settled (b140): a rule of the player, not of the objects. Quark's rulings: it "stops you from sacrificing Treasure tokens for any reason", for a cost or an effect, and an effect that tells you to sacrifice one leaves it on the battlefield; another player who controls a Treasure still can, so it is not the objects' `Restriction::CantBeSacrificed` ("This artifact can't be sacrificed", Hithlain Rope). The guard: "can't sacrifice" then an object; "Players can't sacrifice." is no rule (near miss in `round_nine_b::you_cant_sacrifice_is_a_rule_of_the_player`, which fails when the object is optional). The condition "If you can't sacrifice a creature" (Xathrid Demon) is another path and still unread. +2 abilities.
