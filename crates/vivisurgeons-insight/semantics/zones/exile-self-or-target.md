# [exile-self-or-target]

**Text:** "0: Exile ~ or up to one target creature. Return that card to the battlefield under its owner's control at the beginning of your next upkeep" (Kaya, Ghost Assassin)

**Tree:** `Or([Exile(SelfRef), Exile(up to one target creature)])`, the target in the ability's `Let`; "that card" is whichever was exiled ([or-either-object])

**Status:** settled (b73): Kaya's ruling, "You choose whether or not to target a creature as you activate the first ability. If you chose a target creature, you choose whether to exile Kaya or that creature as the ability resolves", so the target is fixed at activation (CR 601.2c) and the choice between the two is made on resolution, as an `Or`'s is. Only this card or a target: the verb is said once, and the renderer says it once. This card said in one option of an `Or` is that option's object for [or-either-object], so "that card" is `Bounds([ThisCard, the target])`. Not yet a trigger's `Or`: Scrap Trawler's "Whenever this creature dies or another artifact you control is put into a graveyard …, return … target artifact card … with lesser mana value" should compare with whichever went to the graveyard (it compares with the other artifact alone), but lint `plural-bound-property` reads "lesser mana value" of the pair as a set's, as it does Expel the Unworthy's
