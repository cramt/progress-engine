# [controller-not-card]

**Text:** "Destroy target land. Its controller may search their library for a basic land card, put it onto the battlefield tapped, then shuffle" (Cleansing Wildfire, Path to Exile), "its controller reveals cards … until they reveal a creature card, puts that card onto the battlefield, then shuffles the rest" (Divergent Transformations)

**Tree:** "its controller" (an object inside `ControllerOf`) is never a card in a library, hand, graveyard or exile while another candidate is left; a bare "its controller" does not make its object the nearest for a later "that card"

**Status:** settled: CR 108.4, a card has no controller unless it is a permanent or a spell. The shuffle, a continued "puts", and an `Otherwise` branch named the found card's controller (24 trees: the Path to Exile and Assassin's Trophy family, Destroy the Evidence, Dire-Strain Rampage, Hour of Glory, Magmatic Hellkite …). "The spell's controller may choose new targets for it" (Sudden Substitution) still says the spell again
