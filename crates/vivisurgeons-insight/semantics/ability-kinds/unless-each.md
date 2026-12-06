# [unless-each]

**Text:** "Then exile each permanent unless it's colorless or it's only the color its controller chose"

**Tree:** `Exile(Objects { Each, permanent, posts: [Not(Either([ThatIs(colorless), OnlyColorChosenBy(ControllerOf(Itself))]))] })`

**Status:** settled: an "unless it's …" after exiling or destroying each/all objects says which ones, each tested on its own (the rulings: a player's choice decides only for the permanents they control), so it is a post of the objects and not one `If` on the spell. "Only the color" is monocolored in that color (CR 105.2a). Read only for two or more "it's" kinds; a lone "unless it's colorless" is still a condition
