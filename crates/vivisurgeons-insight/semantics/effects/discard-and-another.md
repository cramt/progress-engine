# [discard-and-another]

**Text:** "You may discard an Island card and another card rather than pay this spell's mana cost." (Foil)

**Tree:** `AlternativeCost([Discard(One Island card), Discard(One card OtherThan(Bound /* the Island card */))])`

**Status:** settled (b90, amended b91). Two discards, one verb: the second card is any card but the first. "Another" here is other than the object named before, not other than this card, so it is `One` with `Adj::OtherThan(that object)` as `Quant::Another`'s doc and [other-than-named-before] say, and the renderer says "another" from that adjective; it never restores a word the tree dropped (b90's version did, a second encoding the b90 siblings review found). Only a card after a card: "another creature" is no discard. 1 corpus ability (Foil).
