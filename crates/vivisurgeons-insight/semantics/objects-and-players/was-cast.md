# [was-cast]

**Text:** "When this creature enters, if it was cast, …" (Doomsday Excruciator), "Whenever a creature enters, if it was cast, exile it, then return all other permanent cards exiled with this artifact to the battlefield under their owners' control." (Mirror of Life Trapping), "~ has haste and ward {10} as long as it was cast." (The Tarrasque)

**Tree:** `Condition::WasCast(what)`, the positive of "wasn't cast"'s `Not(WasCast(what))`; Mirror's "all other permanent cards exiled with this artifact" is `OtherThan(Bound(0))`, the creature it just exiled

**Status:** settled (b119): the object was cast (CR 601.2), by whoever; the condition names no caster, so it is not `YouCastIt`. The arm reads "was cast" only where the clause ends there (a comma, a period or the line's end), since "was cast from" (`CastFrom`) and "was cast using" (`CastUsing`) say more; near miss in unit test `if_it_was_cast_is_a_condition_of_the_object`, "if it was cast using web-slinging" stays `CastUsing`. The `OtherMarkedCards` pass in parse/mod.rs that makes "each other card exiled with this" other than the card named before took `Card` alone; it takes `PermanentCard` too ("other permanent cards"). 0 trees moved. Unread: Doomsday Excruciator breaks later, at "all but the bottom six cards"; Wedding Ring at its copy token
