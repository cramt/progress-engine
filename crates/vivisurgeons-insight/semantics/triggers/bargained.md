# [bargained]

**Text:** "If this spell was bargained, …" (Archon's Glory), "When this creature enters, if it was bargained, …" (Troublemaker Ouphe, Agatha's Champion, High Fae Negotiator, Realm-Scorcher Hellkite, Tenacious Tomeseeker, Diminisher Witch), "This spell costs {2} less to cast if it's bargained." (Hamlet Glutton, Johann's Stopgap, Ice Out)

**Tree:** `Condition::WasBargained`; the renderer says it through `syn::bargained` ("this spell / this <descriptor> / it / ~ was bargained", or "it's bargained")

**Status:** settled (b109): "If a spell's controller declares the intention to pay that spell's bargain cost, that spell has been "bargained."" (CR 702.166b). The permanent's "it was bargained" is the spell it resolved from, as "it was kicked" is ([kicked-spell]); one condition, no object. A cost static's "if it's bargained" is the same fact: the intention is declared (CR 601.2b) before the total cost is worked out (CR 601.2f). Near miss in `it_was_bargained_is_the_cards_own_spell`: "if that spell was bargained" after a cast trigger names another spell and is not read as this one.
