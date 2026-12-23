# [devour-quality]

**Text:** "Devour land 3" (Famished Worldsire), "Devour artifact 1" (Caprichrome), "Devour Food 3" (Feasting Hobbit)

**Tree:** `Keyword { name: "devour", param: Some(KeywordParam::QualityN { quality, n }) }`, the quality a `Filter` ("land", "artifact", Subtype "food"); plain "Devour 2" stays `KeywordParam::N`

**Status:** settled: CR 702.82c, "Devour [quality] is a variant of devour. "Devour [quality] N" means "As this object enters, you may sacrifice any number of [quality] permanents. This permanent enters with N +1/+1 counters on it for each permanent sacrificed this way."" The quality is what may be sacrificed, so it is the keyword's own field, not a separate keyword name. Unread: Thromok the Insatiable's "Devour X, where X is the number of creatures devoured this way", and "it devoured" counts (Skullmulcher, Tar Fiend, Marrow Chomper, Voracious Dragon, Hellkite Hatchling; CR 702.82b)
