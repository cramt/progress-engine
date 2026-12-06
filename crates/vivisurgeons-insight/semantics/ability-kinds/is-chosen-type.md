# [is-chosen-type]

**Text:** "If this spell's additional cost was paid and the revealed card is the chosen type" (Celestial Reunion)

**Tree:** `Condition::Is { what, filter: posts [OfChosenType] }`, rendered "is the chosen type"

**Status:** settled (b77): an object "is" a creature type when it has that subtype (CR 205.3), the same test as a filter's "of the chosen type". Only "type" (near-miss test with "the chosen color")
