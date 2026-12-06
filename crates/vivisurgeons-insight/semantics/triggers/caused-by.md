# [caused-by]

**Text:** "When a spell or ability an opponent controls causes you to discard this card, …", "Whenever a spell or ability an opponent controls causes you to discard a card, …"

**Tree:** `Event::CausedBy { by, event: Discards { who, what } }`: the discard, only when `by` makes it happen

**Status:** settled: the discard is the event and what caused it says which discards trigger it, as a recipient does for an attack ([attack-recipient]); the trigger's one object is still the discarded card (Guerrilla Tactics' "it deals" and Quagnoth's "return it" are this card). "That player" (Psychic Purge) is the opponent the trigger names, who controls the spell or ability. Only a discard is read. Pure Intentions' "Whenever a spell or ability an opponent controls causes you to discard cards this turn, return those cards" binds the cards in its delayed trigger's event ([delayed-binds-event]). The replacement "If … causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard" (Wilt-Leaf Liege, Loxodon Smiter) replaces where the card goes, not the discard: open. 11 corpus abilities
