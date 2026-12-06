# [attack-recipient]

**Text:** "Whenever a creature attacks enchanted player, put a +1/+1 counter on it", "Whenever this creature attacks a battle, it gets +1/+1", "Whenever a creature attacks you or a planeswalker you control, that creature's controller loses 1 life"

**Tree:** the attacker is the trigger's one object: `Bound`, or `SelfRef` for the card, by [referent-trigger]

**Status:** settled: what is attacked only says which attacks trigger it, as the player of `AttacksUnblocked` already did; the recipient was read as a second object, so the reference stayed `Bound`, whose nearest noun was the enchanted player or the battle (Curse of Predation, Curse of the Forsaken, Thrashing Frontliner, Raking Canopy, Crown of Doom, Gahiji, Mazzy; 26 corpus trees). The resolver knows which object of an attack event is attacked and drops it from a reference's candidates while the attacker fits too, so a bare "it" can't be the recipient: Crown of Doom's "it" had become the planeswalker again, and a delayed trigger, which binds every described object of its event ([delayed-binds-event]), had the same "it" bound to the planeswalker it binds last (Jace, Reality Sculptor; Tamiyo, Inquisitive Student; Tamiyo Meets the Story Circle)
