# [moved-this-turn]

**Text:** "where X is the number of cards put into their graveyard from anywhere this turn" (Fraying Sanity), "the number of artifacts that were put into graveyards from the battlefield this turn" (Structural Assault, Anzrag's Rampage), "the number of cards that were put into target player's graveyard from their library this turn" (Cruel Calculations)

**Tree:** `Amount::MovedThisTurn(PutInto { what, to, from })`; "that were" is said or left out (`syn::that_were`), and "graveyards" is `AGraveyard`, each object's own

**Status:** settled: the count is of the moves this turn, made as the ability resolves; the rulings say so: Fraying Sanity counts cards "even if those cards have left that graveyard" and "even if Fraying Sanity wasn't on the battlefield", Structural Assault counts artifacts put there "for any reason". Only "this turn" is read. Not read yet: Welcome the Dead's "from your hand or library" (a zone list), Ravenous Trap's "had three or more cards put into their graveyard" (a condition with its own player), The Mycotyrant's "number of times you descended" (breaks at its quoted token). 4 corpus abilities (b61)
