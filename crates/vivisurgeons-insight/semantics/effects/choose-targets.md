# [choose-targets]

**Text:** "Choose target creature you control and target creature you don't control. … Then those creatures fight each other.", "Choose target artifact a player controls and target artifact card in that player's graveyard"

**Tree:** `Choose(Targets([a, b]))`, two targets chosen at once; a later "the creature you control" is `Bound` with that description, and "those creatures"/"the chosen creatures" fight as `Bounds`

**Status:** settled: CR 115.1, each is a target of the spell; the description tells the two apart. "Each of those creatures deals damage equal to its toughness to the other" (Grim Contest) has no node and is left unparsed
