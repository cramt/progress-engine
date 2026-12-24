# [exiled-with-it]

**Text:** "cards exiled with it", "if a card is exiled with it"

**Tree:** `ExiledWith(SelfRef)`

**Status:** settled: CR 607.2a, "exiled with [this object]"; all 19 corpus lines are the card itself

**Text (b124):** "When ~ dies, put the cards exiled with it into their owner's hand." (Toluz, Clever Conductor)

**Tree:** `Objects { quant: All, filter: { kind: Some(Card), posts: [ExiledWith(SelfRef)] } }`, not a pointer at the linked line

**Status:** settled (b124): CR 607.2a, the linked ability refers to the cards in exile "that were put there as a result of an instruction to exile them in the first ability", every firing's. Toluz's discard trigger fires again and again, so a `LinkedBound` at its event binder (as b123's [exile-it-from] commit had it) was the cards of one firing and lost the rest. A plural "the cards" with `ExiledWith(SelfRef)` is read `All` in `parse/objects.rs`'s definite arm; named rewrite `syn::cards_exiled_with` lets "the cards exiled with it" render as "all cards exiled with this card". Not after "of": Spellweaver Helix's "one of the cards exiled with this artifact" is the "of" arm's. Near miss in `round_b124::the_cards_exiled_with_it_are_every_card_its_link_exiled`: a singular "the card exiled with it" stays the linked reference (fails when the plural check is dropped). Every other `LinkedBound` in snapshot/ was read: their linked lines are spells' own paragraphs, additional costs, ETBs or die rows of one activation, so one binder is right there; Toluz was the only one at a repeatable trigger.
