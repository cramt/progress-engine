# [exiled-with-it]

**Text:** "cards exiled with it", "if a card is exiled with it"

**Tree:** `ExiledWith(SelfRef)`

**Status:** settled: CR 607.2a, "exiled with [this object]"; all 19 corpus lines are the card itself

**Text (b124):** "When ~ dies, put the cards exiled with it into their owner's hand." (Toluz, Clever Conductor)

**Tree:** `Objects { quant: All, filter: { kind: Some(Card), posts: [ExiledWith(SelfRef)] } }`, not a pointer at the linked line

**Status:** settled (b124): CR 607.2a, the linked ability refers to the cards in exile "that were put there as a result of an instruction to exile them in the first ability", every firing's. Toluz's discard trigger fires again and again, so a `LinkedBound` at its event binder (as b123's [exile-it-from] commit had it) was the cards of one firing and lost the rest. A plural "the cards" with `ExiledWith(SelfRef)` is read `All` in `parse/objects.rs`'s definite arm; named rewrite `syn::cards_exiled_with` lets "the cards exiled with it" render as "all cards exiled with this card". Not after "of": Spellweaver Helix's "one of the cards exiled with this artifact" is the "of" arm's. Near miss in `round_b124::the_cards_exiled_with_it_are_every_card_its_link_exiled`: a singular "the card exiled with it" linked to "As this creature enters" stays the linked reference (fails when the plural check is dropped); linked to a trigger, it is every card since b125 (below). Every other `LinkedBound` in snapshot/ was read: their linked lines are spells' own paragraphs, additional costs, ETBs or die rows of one activation. An ETB is a repeatable trigger too (b125 below), so a return of what one exiled is no longer a LinkedBound.

---

**Text (b125):** "When this enchantment leaves the battlefield, return the exiled card to the battlefield under its owner's control." (Oblivion Ring), "{T}: Return the exiled card to its owner's hand." (Ugin's Labyrinth), and every return of "the exiled card(s)" a trigger or activated ability exiled

**Tree:** `Move { what: Objects { quant: All, filter: { kind: Some(Card), posts: [ExiledWith(SelfRef)] } }, under: OwnerOf(Itself) | You | None, .. }`, not a `LinkedBound` at the exiling line's binder

**Status:** settled (b125): CR 607.2a, the linked ability refers to every card the first ability exiled, and a trigger or an activated ability can resolve more than once (a copied trigger, Panharmonicon, Yarok). Ugin's Labyrinth's ruling: "In the rare case where more than one card is exiled with Ugin's Labyrinth's imprint ability (likely because the triggered ability was copied or the ability triggered a second time), its last ability will return all such cards to their owners' hands." "under its owner's control" is then each card's own owner, `OwnerOf(Itself)`. A card-level pass after binding, `lib.rs::exiled_by_a_repeatable_link`, rewrites a `Move` of `LinkedBound` + `Marked(Exiled)` cards from a trigger or activated line whose link is another trigger or activated line; the round trip says the line as printed (`Line::said`). Detention Sphere's link already held every permanent it exiled. A die row or a spell's later paragraph is one resolution and keeps its reference; so does "as this creature enters", once per object. Near miss in `round_b124::a_return_of_what_a_trigger_exiled_is_every_card_exiled_with_it` (fails when the linked line's kind is not checked). Unread, same fault, not a return: the exiled card's other uses at a trigger's link stay one firing's: Skyclave Apparition and Severance Priest ("the exiled card's owner creates an X/X … where X is the mana value of the exiled card", needs one token per card), Spell Queller and Smirking Spelljacker (cast it), Chrome Mox and Pit of Offerings (its colors), Ixalan's Binding and Ashiok's Erasure (its name), Cemetery Protector/Gatekeeper (shares a card type), Bishop of Binding (its power), Phantom Steed (a copy of it), Territory Forge, Unidentified Hovership. The Spot, Living Portal's return of its two targets ([linked-exiled-all]'s `Bounds`) is the same return, so 28 trees.
