# [for-each-card-drawn]

**Text:** "This spell costs {1} less to cast for each card you've drawn this turn." (Inspired Fire, Deem Inferior), "−1: ~ deals 2 damage to target tapped creature for each card you've drawn this turn." (Niko Aris), "{T}: Add {C} for each card you've drawn this turn." (Kydele, Chosen of Kruphix; Immortus)

**Tree:** `Amount::CardsDrawnThisTurn(You)`, the amount [cards-drawn-this-turn]'s "the number of cards you've drawn this turn" already is: a cost change's `per`, the verb's own amount as [for-each-is-the-amount] makes it (Niko Aris's damage is `Twice(CardsDrawnThisTurn(You))`), or a `Repeat` of the added mana.

**Status:** settled (b116). "For each card you've drawn this turn" counts the cards, as "the number of" does; a damage of 2 per card is one event of twice that (the [for-each-is-the-amount] ruling). A pump is left unread: "Until end of turn, target creature gains trample and gets +1/+0 for each card you've drawn this turn" (Fists of Flame) split its grant from the loop as [grant-outside-loop] does, and under "Until end of turn" the grant kept a second, unbound `Target` while the loop's pump took the `Let`'s; near miss "Target creature gets +1/+0 until end of turn for each card you've drawn this turn." in `round_b116::cards_drawn_this_turn`.
