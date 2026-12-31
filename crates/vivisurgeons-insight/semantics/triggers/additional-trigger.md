# [additional-trigger]

**Text:** "If a creature attacking causes a triggered ability of a permanent you control to trigger, …"

**Tree:** `AdditionalTrigger { cause: Attacks(…) }`

**Status:** settled: as "a permanent entering", the event that triggers it

---

**Text:** "If a creature dying causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time." (Teysa Karlov, Drivnod, The Masamune's granted ability), "If a player drawing a card causes …" (Krang, the All-Powerful), "If you gaining life causes …" (Dr. Beverly Crusher)

**Tree:** `AdditionalTrigger { cause: Some(Dies(<a creature>)) }`, `Some(Draws(APlayer))`, `Some(GainsLife(You))`: the gerund is the event, as "attacking" is `Attacks`

**Status:** settled (b102): dying is being put into a graveyard from the battlefield (CR 700.4), the event a "dies" trigger watches; "drawing a card" and "gaining life" are the player events a draw or life-gain trigger watches, one per card drawn as `Draws` is elsewhere. Only those exact words: "dying in combat" and "drawing two cards" are refused (unit test `additional_trigger_dying_drawing_gaining`). 5 lines. Siblings (grep of the b102 snapshot's unparsed lines for "causes a triggered ability"): unread are Gandalf the White ("a legendary permanent or an artifact entering or leaving the battlefield": the two-article subject breaks before the cause, and "entering or leaving" is no cause the parse reads yet), Panoptic Projektor ("turning a face-down permanent face up", b153: still unread), and the trigger forms "Whenever … causes a triggered ability of that creature to trigger" (Firebender Ascension, Aboleth Spawn) and Strict Proctor ("Whenever a permanent entering causes a triggered ability to trigger").

---

**Text:** "If a creature you control dealing combat damage to a player causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time." (Felix Five-Boots), "If a creature you control being dealt damage causes …" (Wayta, Trainer Prodigy)

**Tree:** `AdditionalTrigger { cause: Some(DealsCombatDamageToPlayer(<a creature you control>)) }`, `Some(IsDealtDamage(<a creature you control>))`, the events "deals combat damage to a player" and "is dealt damage" triggers watch; the trigger form "Whenever … causes a triggered ability … to trigger" ([causes-trigger]) takes the same two gerunds

**Status:** settled (b153): the gerund is the event, as "dying" is `Dies`; combat damage is dealt in the combat damage step (CR 510.2), and an object that deals damage is its source (CR 120.1), so the creature is the source and a player the recipient. Only those exact words: "dealing damage" alone and "dealing combat damage to a player or planeswalker" are refused (unit test `additional_trigger_damage_causes`). 2 lines
