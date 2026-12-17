# [hand-or-graveyard]

**Text:** "You may put an Equipment card from your hand or graveyard onto the battlefield" (Nahiri, the Lithomancer, Danitha, Swift Warkite), "you may cast an artifact spell from your hand or graveyard" (Anrakyr the Traveller)

**Tree:** `Post::In(Zone::AnyOf([Hand(You), Graveyard(You)]))` (`CastFrom` for a cast), the same either-zone node "from graveyards or from exile" already is

**Status:** settled (b107): one card from either zone, the player picking which as they pick the card; "your" is said once for both. The renderer says the possessive once or before each zone (`syn::possessive_once`), so Laelia's "your library and/or your graveyard" still round-trips. Only "your": Memory Leak, Never Happened, Psychic Intrusion and Covetous Urge's "choose a nonland card from that player's graveyard or hand" stay unread, because after "choose" the renderer says "in", not "from" (Dreams of Steel and Oil's single zone already fails the round trip that way); that renderer case is the next step for them
