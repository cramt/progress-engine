# [otherwise-not-if]

**Text:** "Destroy target artifact, enchantment, or land. If a land was destroyed this way, its controller may search … Otherwise, its controller may search their library for a basic land card" (Dire-Strain Rampage), "If it's a land card, create a 2/2 white Ox creature token. Otherwise, you may cast it until the end of your next turn" (Bruse Tarl, Roving Rancher)

**Tree:** a reference inside an `Otherwise` is never an object the `If` just before it introduced, in its condition or its effects, while another candidate is left ([backref], [binders])

**Status:** settled: the `Otherwise` happens exactly where the `If` didn't (CR 608.2c, the instructions are followed as written), so a land "destroyed this way" was not destroyed and a token the branch would create was not created. Dire-Strain Rampage's Otherwise named the condition's land, which that branch lacks, where the target is meant (now `Let`-bound); Bruse Tarl cast the Ox token instead of the exiled card. 2 corpus trees (b28)
