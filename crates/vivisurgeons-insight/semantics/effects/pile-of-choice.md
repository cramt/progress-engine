# [pile-of-choice]

**Text:** "Separate all creature cards in your graveyard into two piles. Exile the pile of an opponent's choice and return the other to the battlefield" (Death or Glory)

**Tree:** as Steam Augury's "An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard": `Performed { by, Choose(one FromAmong(the piles)) }` binding the chosen pile, the move of that pile, and "the other" `Rest { of }` that choice; said back through the named rewrite [pile-of-choice]

**Status:** settled (b79): "the pile of X's choice" is X choosing one pile, so the other is what that choice left; with the choice left in the pile's `ChosenBy` post "the other" had no binder and stayed `Unresolved(Rest)`, so which cards returned was unsaid. Only where a move of "the other" follows the separation; a lone "pile of their choice" (Do or Die's "in the pile of that player's choice") stays a `ChosenBy` post (near-miss test)
