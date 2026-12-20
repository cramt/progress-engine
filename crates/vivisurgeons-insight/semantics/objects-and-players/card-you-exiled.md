# [card-you-exiled]

**Text:** "Exile target creature card from a graveyard. Put X +1/+1 counters on target creature, where X is the power of the card you exiled." (Flesh)

**Tree:** "the card you exiled" is "the card exiled this way" (`Marked(Exiled)`), bound to the card the instruction before exiled; `syn::card_you_exiled` accepts either

**Status:** settled (CR 608.2h, the Scryfall rulings): it is read only where an earlier instruction of the same ability exiled a card, so it is that card and never one exiled some other time. Its power is the card's as it last existed in the graveyard (the ruling, CR 608.2h). If the creature card is an illegal target as the spell resolves, it isn't exiled, and no counters are put (the ruling). Flesh // Blood is tagged `otag:unique-cr-reference`, so coverage leaves it out
