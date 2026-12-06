# [cast-this-way]

**Text:** "If a spell cast this way would be put into your graveyard, exile it instead" (Kess, Jaya Ballard's emblem), "A spell cast this way costs {2} more to cast" (Elite Spellbinder), "the exiled cards that weren't cast this way" (Dazzling Sphinx, Muse Vortex), "All permanents … that weren't chosen this way" (Disciple of Caelus Nin)

**Tree:** `Post::Marked(Marked::Cast)`, and `Post::Not(Marked(m))` for "that wasn't/weren't m this way"

**Status:** settled: the objects the earlier "you may cast" of the same ability cast, as "exiled this way" is what it exiled; "the exiled cards" keeps its `Bound` + `Marked(Exiled)` (59 corpus trees)
