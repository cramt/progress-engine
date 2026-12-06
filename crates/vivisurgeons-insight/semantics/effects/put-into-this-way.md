# [put-into-this-way]

**Text:** "For each permanent put into a graveyard this way, its controller creates a 3/3 green Elephant creature token" (Terastodon), "return a creature card put into a graveyard this way" (Zero Point Ballad), "for each card put into a graveyard this way" (Pinnacle Starcage), "for each creature card put into their graveyard this way" (Coerced Confession), "artifacts they controlled that were put into a graveyard this way" (Builder's Bane)

**Tree:** `Post::PutIntoThisWay(zone)`, a graveyard zone only (`AGraveyard` or `Graveyard(player)`)

**Status:** settled (b53): the objects this ability's verb put into that graveyard, which is not `Marked(Destroyed)`: a destroyed permanent moves to its owner's graveyard (CR 701.8a), but a replacement effect (CR 614.1a) can send it elsewhere, and a destroyed indestructible permanent goes nowhere, so the card asks what reached the graveyard. Said like the condition Come Back Wrong already reads, `ThisWay(PutInto { to: AGraveyard, .. })`. "put into your hand this way" is not this row. "Each player discards a card or sacrifices a permanent"-shaped lines whose group subject chooses between two verbs stay unread: an `Or` of the group's verbs would be one choice, and the bare verb after "or" was yours alone (Eumidian Wastewaker)
