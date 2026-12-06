# [static-is-a]

**Text:** "Enchanted land is a 3/3 black Ooze creature. It's still a land.", "This Case is a 4/4 Gorgon creature with deathtouch and lifelink in addition to its other types"

**Tree:** `Static::IsA { what, pt, types, has, keeps }`, the fields of `Effect::Becomes` without a duration

**Status:** settled: the static makes it what "becomes" would, for as long as it applies; the size is its base power and toughness (CR 613.4b), "still a land" and "in addition to" keep its other types (CR 205.1b). Only with a size and a creature type; "is a Swamp" stays `AlsoIs`/`Is`
