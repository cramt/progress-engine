# [hand-or-graveyard]

**Text:** "You may put an Equipment card from your hand or graveyard onto the battlefield" (Nahiri, the Lithomancer, Danitha, Swift Warkite), "you may cast an artifact spell from your hand or graveyard" (Anrakyr the Traveller)

**Tree:** `Post::In(Zone::AnyOf([Hand(You), Graveyard(You)]))` (`CastFrom` for a cast), the same either-zone node "from graveyards or from exile" already is

**Status:** settled (b107): one card from either zone, the player picking which as they pick the card; "your" is said once for both. The renderer says the possessive once or before each zone (`syn::possessive_once`), so Laelia's "your library and/or your graveyard" still round-trips. Only "your": Memory Leak, Never Happened, Psychic Intrusion and Covetous Urge's "choose a nonland card from that player's graveyard or hand" stay unread, because after "choose" the renderer says "in", not "from" (Dreams of Steel and Oil's single zone already fails the round trip that way); that renderer case is the next step for them

---

**Text (b128):** "Search your library for a creature card, reveal it, put it into your hand or graveyard, then shuffle." (Dina's Guidance)

**Tree:** `Or([Move { what, to: Hand(You) }, Move { what, to: Graveyard(You) }])`, as a destination; not `Zone::AnyOf`, which is where an object is, not where it goes

**Status:** settled (b128): one place or the other, picked by the player who puts it, as the one destination choice already in the tree, [nth-from-top-or-bottom]'s `Or` of two `Move`s; no Move in the snapshot has an `AnyOf` destination, so this adds no second encoding. Read in `put_rest` only after "into <player's> hand", the owner of both zones said once; the renderer says the verb, the object and "your" once. Near miss in `round_b128::a_card_put_into_your_hand_or_graveyard_goes_to_one_of_them`: "on the bottom of your library or graveyard" is refused (fails when the first zone is not checked). No other unparsed line puts into a hand or graveyard by choice; Lich's Mastery's and Nissa of Shadowed Boughs' "from your hand or graveyard" are the origin, the entry above, and break elsewhere.
