# [prototype]

**Text:** "Prototype {1}{U}{U} — 2/1 (You may cast this spell with different mana cost, color, and size. It keeps its abilities and types.)" (Arcane Proxy)

**Tree:** `Keyword { name: "prototype", param: Some(Prototype { cost: <mana>, pt: <unsigned Pt> }) }`: the mana cost and the power and toughness the card has when cast prototyped. Its color is not in the tree: it follows from the mana cost (CR 719.3b: "If that mana cost includes one or more colored mana symbols, the spell and the permanent it becomes are also that color or colors")

**Status:** settled (b103): CR 702.160a, "Prototype is a static ability that appears on prototype cards that have a secondary set of power, toughness, and mana cost characteristics". Only after the word "prototype", and only an unsigned size (near miss in unit test `prototype_partner_and_for_mirrodin`: "Kicker {1}{U} — 2/1" is refused). 19 abilities on 19 cards. Also in this commit, "For Mirrodin!" (CR 702.163a), a keyword with its "!" as "Start your engines!" has, 13 abilities.
