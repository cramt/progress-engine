# [each-card-of-those]

**Text:** "Look at the top five cards of your library. For each card, put that card into your graveyard unless you pay 2 life. Then put the rest into your hand." (Moonlight Bargain)

**Tree:** a leading "For each card," whose noun is "card" alone, with nothing after it but the comma, is a reference, `Unresolved(Antecedent)` with kind `Card`, resolved as [each-of-those] resolves "for each of those cards": the loop's `each` is the binder of the cards just named (`Bound(0)`, the look's `Made`). The round trip takes "for each card" through this named rewrite (`syn::each_card_of_those`) for "for each of those cards"

**Status:** settled: a card is an object in some zone (CR 109.1, "An object is an ability on the stack, a card, a copy of a card, a token, a spell, a permanent, or an emblem"), and "for each card" names none, so it can't range over the cards of every zone; the only cards the sentence can mean are the five looked at, and the rest that follows is computed against them. The tree said `Plural` card, every card in the game. A card with a zone or a post ("for each card in your hand", "for each card exiled this way") keeps its filter; "For each Spirit," (Cut the Tethers), "For each land," and "For each creature," are permanents on the battlefield and keep `Plural`. 1 corpus tree (b134, a queued b133 finding).
