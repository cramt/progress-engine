# [linked-exiled-all]

**Text:** "When ~ enters, exile up to one target nonland permanent and up to one target nonland permanent card from a graveyard." with "When ~ dies, put him on the bottom of his owner's library. If you do, return the exiled cards to their owners' hands." (The Spot, Living Portal)

**Tree:** the linked "exiled cards" are `Bounds([LinkedBound { line: 0, binder: 0 }, LinkedBound { line: 0, binder: 1 }])`, every object the linked line exiled

**Status:** settled (b119): CR 607.2a, the linked ability "refers only to cards in the exile zone that were put there as a result of an instruction to exile them in the first ability", which is all of them, not the last one exiled. backref.rs, in the `Linked` arm: where no object of its own line fits and more than one object of one other line does, for a reference marked exiled, the reference binds them all. Before, The Spot returned only the graveyard card. Not where one of them holds the rest: Detention Sphere's "all other permanents with the same name as that permanent" (`WithAllOthers`) is already every card it exiled, and stays the one reference. Near miss in unit test `the_exiled_cards_of_a_linked_line_are_every_card_it_exiled`: a linked line that exiles one object keeps one `LinkedBound`

---

**Text (b125):** the same return

**Tree:** `Move { what: Objects { quant: All, filter: { kind: Some(Card), posts: [ExiledWith(SelfRef)] } } }`

**Status:** settled (b125): the `Bounds` is still what binding makes of it, but since its linked line is a trigger, [exiled-with-it]'s b125 return rule then makes the return every card exiled with The Spot (a copied ETB exiles more). The unit test checks both stages.
