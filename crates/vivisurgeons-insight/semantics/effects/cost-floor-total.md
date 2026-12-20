# [cost-floor-total]

**Text:** "As long as this artifact is untapped, each spell that would cost less than three mana to cast costs three mana to cast." (Trinisphere)

**Tree:** `AsLongAs { cond: <this artifact is untapped>, then: [CostFloor { what: each spell, n: 3 }] }`

**Status:** settled (CR 601.2f, the Scryfall rulings): not a cost increase. The total cost is determined first, the mana cost or alternative cost, then increases, then reductions; then the floor applies to what that left, since an effect that directly affects the total cost applies once the total is determined. A mana component of fewer than `n` mana becomes `n`, the mana added generic (the reminder text: any color or colorless), and the spell's mana value is unchanged. Becoming tapped or leaving while a cost is paid changes nothing, the total being locked in by then (CR 601.2f, the ruling). Unique to one card (`otag:unique-cr-reference`), so coverage leaves it out
