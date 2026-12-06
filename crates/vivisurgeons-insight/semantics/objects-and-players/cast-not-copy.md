# [cast-not-copy]

**Text:** "copy it, then exile the spell you cast with four time counters on it" (Taigam, Master Opportunist)

**Tree:** "the spell you cast" never binds the copy a Copy made: the reference is the cast spell

**Status:** settled (b59): a copy of a spell isn't cast (CR 707.10), and Taigam's rulings say its ability "exiles the original spell". A reference with `Post::Cast(_)` refuses a `Copy`'s made object in backref.rs `compat`
