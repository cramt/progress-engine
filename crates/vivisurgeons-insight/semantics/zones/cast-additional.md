# [cast-additional]

**Text:** "Each player who has cast a nonartifact spell this turn can't cast additional nonartifact spells" (Ethersworn Canonist)

**Tree:** `PlayerRestrict { who: Each, rules: [CantCastMoreThanEachTurn { n: 1, what }] }`, the tree of "Each player can't cast more than one nonartifact spell each turn" (Deafening Silence's shape). Only where both filters are the same. Named rewrite: the renderer says either (`syn::cast_additional`)

**Status:** settled (b70): the card's rulings, "each player can cast any number of artifact spells plus a maximum of one nonartifact spell", counting spells cast earlier in the turn, before it entered, as "more than one each turn" does. 1 corpus ability, new
