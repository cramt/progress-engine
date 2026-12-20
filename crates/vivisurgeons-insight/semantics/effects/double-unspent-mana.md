# [double-unspent-mana]

**Text:** "{3}, {T}: Double the amount of each type of unspent mana you have." (Doubling Cube)

**Tree:** `Activated { effect: [AddMana(EachTypeUnspent)] }`: mana added, so the ability is a mana ability (CR 605.1a, and the Scryfall ruling)

**Status:** settled (CR 106.6 and its example, the Scryfall rulings): doubling adds as much of each type of mana, each color and colorless, as the controller's pool holds once the ability's cost is paid, restricted mana counted with the rest. Spending restrictions, riders on what the mana is spent on ("that spell can't be countered") and triggers when it is spent are not the mana's type, so the mana added has none of them: a pool of {R}{G} spent only on creature spells becomes {R}{R}{G}{G}, {R}{G} of which can be spent on anything. It is a `ManaAdd`, not an effect of its own, because it adds mana and nothing else: whatever asks whether an ability could add mana sees it. Unique to one card (`otag:unique-cr-reference`), so coverage leaves it out
