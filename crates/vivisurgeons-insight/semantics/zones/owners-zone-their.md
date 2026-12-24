# [owners-zone-their]

**Text:** "put all cards exiled with this enchantment into their owner's graveyard" (Duplicity; also Gustha's Scepter, Knowledge Vault), "return the exiled cards to their owner's graveyard" (Gravegouger)

**Tree:** `Zone::OwnersGraveyard`, the zone "its owner's graveyard" and "their owners' graveyards" already are

**Status:** settled: each card goes to its own owner's graveyard, the one CR 404.1 always names ("put on top of its owner's graveyard"), however the plural is spelled, as "their owner's hand" is `Zone::OwnersHand`. The arm is the literal phrase, so it has no guard to widen; the renderer says "its owner's graveyard" and the round trip takes the number through `Num::Any`. Gravegouger's enters line moved with it: its leaves line now parses and binds "the exiled cards" to the enters line's targets (`LinkedBound`, CR 607.2a), so those targets are now a `Let`. Test `round_b122::their_owners_graveyard`
