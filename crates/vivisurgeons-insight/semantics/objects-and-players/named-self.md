# [named-self]

**Text:** "you've cast another spell named ~ this game", a token with "return target card named Rekindling Phoenix"

**Tree:** `Post::Named(PrintedName("Approach of the Second Sun"))`: the face's printed name, a string, in a quote too

**Status:** settled: "named ~" says a name, not an object, so it is neither `SelfRef` nor `Granter`; another object with that name matches it (CR 201.2a). The round trip says it as "named ~". "Differently named lands" compares objects' names and is `Amount::DifferentlyNamed`. "target nonland permanent not named ~" (Detention Sphere, Clever Conjurer, Staff of Eden) is `Post::Not(Named(..))` (b60): every object without that name, so another copy of this card is refused too; "not named" before another card's name stays unread
