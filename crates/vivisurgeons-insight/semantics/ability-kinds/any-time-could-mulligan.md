# [any-time-could-mulligan]

**Text:** "Any time you could mulligan and this card is in your hand, you may exile all the cards from your hand, then draw that many cards." (Serum Powder)

**Tree:** `OpeningHandAction::AnyTimeCouldMulligan([Exile(all cards in your hand), Draw { n: ThatMany }])`

**Status:** settled (CR 103.5b, the Scryfall rulings): an action, not a static or an activated ability, taken at a time its owner would declare whether they take a mulligan, in any round of them, other players' declarations perhaps already made. It is besides the mulligan, not one: taking it doesn't stop further mulligans, and a mulligan doesn't stop it if the new hand holds the card. The cards exiled stay exiled for the game and are not shuffled back by a later mulligan (the ruling). "That many" is the cards exiled. The card's own "{T}: Add {C}." is an ability of the permanent and works only there. It sits beside the opening-hand actions because, like them, it is taken before the game's first turn from a hand. Unique to one card (`otag:unique-cr-reference`), so coverage leaves it out
