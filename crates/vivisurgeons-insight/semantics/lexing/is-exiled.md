# [is-exiled]

**Text:** "When a legendary creature you control attacks and isn't blocked, if this card is exiled, put it onto the battlefield attacking" (Senu, Keen-Eyed Protector)

**Tree:** `Condition::In { what, zone: Exile }`, the node "if it remains exiled" already reads; the renderer says "remains exiled" and the round trip takes "is exiled" through `syn::remains`

**Status:** settled: both say the card is in exile when the condition is checked; and "is exiled with an egg counter on it" is two conditions ([exiled-with-counter])
