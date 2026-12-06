# [look-at]

**Text:** "exile the top card of your library face down and look at it", "You may look at that card for as long as it remains exiled", "Look at target face-down creature", "Each player exiles the top card of their library face down"

**Tree:** `LookAt { who, what, dur }`; `Performed { ExileFaceDown }`

**Status:** settled: a look at objects already named, once, or any time while its duration lasts (the permission said with "may", as "You may play that card for as long as …" is `May { Cast { dur } }`). "The creature cards in target opponent's hand" is not a reference back and is not read. "Look at that many cards from the top of your library" is `LookAtTop`, the same cards as "the top that many cards" (`syn::top_cards`), and "reveal that many cards from the top" `RevealTop` (Gishath, Glint Raker moved)
