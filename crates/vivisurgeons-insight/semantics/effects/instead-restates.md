# [instead-restates]

**Text:** "Put one of them into your hand and the rest on the bottom of your library in any order. If there is an instant card and a sorcery card in your graveyard, instead put two of them into your hand and the rest on the bottom of your library in any order" (Flow State), "Search your library for a basic land card, put it onto the battlefield, then shuffle. If this spell was kicked, instead search your library for two basic land cards, put them onto the battlefield, then shuffle" (Grow from the Ashes)

**Tree:** an `Instead` that says every instruction of the `With` it stands in again, the same verbs in the same order, stands after that `With` and replaces it whole; what follows it ("Then shuffle.", Increasing Ambition) follows it out. What the `Instead` chooses or finds is bound inside it ([branch-binds]: it exists only when the replacement happens), its condition counting as outside it as an `If`'s does (Blade of the Bloodchief)

**Status:** settled (b73, the b72 review's Flow State finding): the replacement restates the whole sentence, so the whole sentence is what never happens (CR 614.6); inside the first choice's `With` it replaced only the last instruction, so with the condition met the one card was already in hand when the two were chosen. Where no binder wraps them, the restated instructions go in one `Run` the `Instead` stands after (Careful Consideration, Ceta Sanctuary, Tallyman of Nurgle; settled b75 from the b73 overseer review: before, a main-phase Careful Consideration drew eight), at parse and only where no object in them or the `Instead` refers back, since those are the `With` case. Kirtar's Wrath's threshold line is its own ability: it says the one destroy again and adds the tokens, the ordinary replacement of the one instruction. 12 trees moved (6 lifted: Flow State, Grow from the Ashes, Primal Growth, Entish Restoration, Sadistic Sacrament, Increasing Ambition; 6 only bind the replacement's find inside the `Instead`: Demonic Counsel, Devour Intellect, Far Wanderings, Gruesome Discovery, Infernal Tutor, Traverse the Ulvenwald)

---

**Text:** "draw a card, then discard a card. If you have a full party, instead draw three cards." (The Destined Thief)

**Tree:** `[Run([Draw, Discard]), Instead { cond, then: [Draw] }]`

**Status:** settled (b106): the replacement says the loot's draw again and drops its discard, and the card's ruling is "If you have a full party, you won't discard at all when The Destined Thief's last ability resolves", so the `Instead` replaces both. Read only for a one-draw `Instead` right after a draw and a discard by the same player (`restated_run`'s `loot`); the corpus has no loot said as two sentences before an "instead", where the draw alone could be the replaced one. Near miss in unit test `full_party_is_four_and_the_thief_does_not_discard`: an `Instead` that draws after a draw and a mill is not read.

---

**Text:** "Create three tapped 2/2 black Zombie creature tokens and you gain 3 life. If this spell's madness cost was paid, instead create X of those tokens and you gain X life." (From Under the Floorboards)

**Tree:** `[Run([Create { n: N(3), .. }, GainLife { n: N(3) }]), Instead { cond: KeywordCostPaid("madness"), then: [Create { n: X, .. }, GainLife { n: X }] }]`

**Status:** settled (b118): as Careful Consideration, the replacement says both instructions again, so it replaces both; else it made 3 + X Zombies (lint instead-restates-partial caught it). `restated_run` counts a `CreateThose` as restating the `Create` before it and does not count its "those" as a reference back, since the card-level pass turns it into a `Create` of that token ([those-tokens-described])

---

**Text:** "When this creature enters, discard a card, then draw a card. If this creature's spectacle cost was paid, instead discard your hand, then draw three cards." (Rix Maadi Reveler)

**Tree:** `[Run([Discard { who: You, .. }, Draw { who: You, n: N(1) }]), Instead { cond: KeywordCostPaid("spectacle"), then: [DiscardHand(You), Draw { who: You, n: N(3) }] }]`

**Status:** settled (b119, the b118 review's finding): discarding a hand says the discard again with another amount, so the replacement says both instructions again and replaces both; before, with spectacle paid you discarded a card and then your hand, two discard events where the card makes one. `lint::restates::verb` is the one notion of "the same instruction" for `restated_run` and lint instead-restates-partial: `Discard` and `DiscardHand` are one verb, as `Create` and `CreateThose` are, and every other variant is its own. 1 tree moved. Near miss in unit test `spectacle_discards_the_hand_instead_of_the_rummage`: the same two verbs in the other order restate neither.
