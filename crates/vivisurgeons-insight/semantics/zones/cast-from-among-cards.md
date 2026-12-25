# [cast-from-among-cards]

**Text:** "Whenever Locke attacks, each player mills a card. If a land card was milled this way, create a Treasure token. Until end of turn, you may cast a spell from among those cards." (Locke, Treasure Hunter)

**Tree:** the pool (`FromAmong` of a pool reference) a spell or a card (`kind: Spell` or `Card`) is chosen from never binds the tokens an effect made while another pool is there: Locke's `With { bind: [Made] }` wraps the `Mill`, not the `If` that creates the Treasure

**Status:** settled (b130): a spell is cast from a card, and "Tokens aren't considered cards" (CR 108.2b), so a pool of tokens has no spell or card to choose. Before b130 the nearest fit won and Locke could cast only from the Treasure it made (1 corpus tree). A pool nothing describes as a card or spell keeps the nearest fit: "create two Treasure tokens. You may sacrifice an artifact from among them" sacrifices a Treasure. The pool reference itself keeps no noun (`Post::pool()` is one node for "them" and "those cards"), so the rule reads the noun of the object chosen from among it. Unread: a bare "it" or "that card" cast after a token was made (the sweep at b130 found none in the corpus).
