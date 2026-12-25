# [differently-named-control]

**Text:** "Then discard a card unless you control five or more differently named lands." and "Activate only if you control seven or more differently named lands." (Seven of Nine, Unassimilated)

**Tree:** `YouControl(Objects { quant: AtLeast(N(5)), filter: { alts: [[Type("land")]], posts: [DifferentNames] } })`, as Field of the Dead's "if you control seven or more lands with different names" already reads; a named rewrite lets the round trip accept "differently named lands" for "lands with different names"

**Status:** settled (b130): five lands each named differently from the others are five names among the lands, so "you control five or more differently named lands" holds exactly when "you control five or more lands with different names" does; one encoding for both wordings, the one the condition had. Read in conditions.rs only after "you control <number> or more differently named" with a filter that has types and no posts. Not folded here, and a second encoding of one meaning: `Amount::DifferentlyNamed` ("the number of differently named lands you control") and `Amount::DifferentNamesAmong` ([different-names-among], "the number of different names among …") both count names; the row leaves the fold for a representation commit. 2 corpus abilities gained at b130.
