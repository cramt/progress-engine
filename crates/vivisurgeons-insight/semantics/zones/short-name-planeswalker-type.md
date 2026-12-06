# [short-name-planeswalker-type]

**Text:** "You get an emblem with "As long as you control a Gideon planeswalker, …"" (Gideon of the Trials), "as long as you control a Lukka planeswalker" (Lukka, Coppercoat Outcast)

**Tree:** the planeswalker type, `Subtype("gideon")` beside `Type("planeswalker")`, as on any card that names one (Arisen Gorgon's "a Liliana planeswalker"): the lexer leaves a legendary card's short name unmarked before "planeswalker"

**Status:** settled (b70): CR 205.3j lists the planeswalker types, and CR 201.5c lets a legendary card's own text use its short name for itself, which "a Gideon planeswalker" is not: it is any planeswalker of that type. The marked text read "a ~ planeswalker" and broke. 2 corpus abilities, both new
