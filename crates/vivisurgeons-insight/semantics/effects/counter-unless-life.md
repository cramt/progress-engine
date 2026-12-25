# [counter-unless-life]

**Text:** "Whenever you or a permanent you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless that player pays 4 life." (Parnesse, the Subtle Brush)

**Tree:** `Counter { what, unless: Some((who, [Cost::PayLife(n)])) }`: the life is the cost, as "Ward—Pay 4 life" is the cost of a ward

**Status:** settled (b133): the printed form of a ward of life. CR 702.21a: "Ward [cost] means “Whenever this permanent becomes the target of a spell or ability an opponent controls, counter that spell or ability unless that player pays [cost].”"; a player with less life than that can't pay it (CR 118.3, "a player with only 1 life can’t pay a cost of 2 life"). Read in Counter's "unless <player> pays" arm, before its mana costs, which have no "life" word after the amount; the renderer says "pays 4 life" for a lone `PayLife`, not the activated cost's "pay 4 life". Near miss in `counter_unless_that_player_pays_life`: "pays 4 mana" is refused (fails with the "life" check dropped). 1 ability gained, the sibling [you-or-permanent-targeted] named as Unread. Unread: Mundungu ("Counter target spell unless its controller pays {1} and 1 life", mana and life in one cost); every other "counter … unless … pays N life" is a ward's reminder text.
