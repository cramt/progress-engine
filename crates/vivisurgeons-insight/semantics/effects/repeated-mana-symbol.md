# [repeated-mana-symbol]

**Text:** "Companion — No card in your starting deck has more than one of the same mana symbol in its mana cost" (Jegantha, the Wellspring)

**Tree:** `AmountIs { n: CountOf(cards in StartingDeck(You) with Post::RepeatedManaSymbol), op: Eq, value: 0 }`

**Status:** settled (b74): "no X has P" is the count of X with P at zero, as "there are no Zombies on the battlefield" reads; `RepeatedManaSymbol` is a mana symbol said twice or more in the mana cost (CR 107.4). Read only with that exact predicate; "no card … has more than one mana symbol" stays unread (near-miss test)
