# [play-if-shares]

**Text:** "Once each turn, you may cast a spell from the top of your library if it shares a card type with a card exiled with this creature" (Cemetery Illuminator)

**Tree:** `PlayFrom { what: spell + SharesType { card_type: "card", with: Some(card exiled with ~) } }`

**Status:** settled (b30): the trailing "if it …" says which spells the permission covers, tested as the spell is cast, so it is a post of the spell like "a creature spell with power 2 or less", not a condition on the static. Rendered after the zone, as Oracle says it
