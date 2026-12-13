# [additional-trigger]

**Text:** "If a creature attacking causes a triggered ability of a permanent you control to trigger, …"

**Tree:** `AdditionalTrigger { cause: Attacks(…) }`

**Status:** settled: as "a permanent entering", the event that triggers it

---

**Text:** "If a creature dying causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time." (Teysa Karlov, Drivnod, The Masamune's granted ability), "If a player drawing a card causes …" (Krang, the All-Powerful), "If you gaining life causes …" (Dr. Beverly Crusher)

**Tree:** `AdditionalTrigger { cause: Some(Dies(<a creature>)) }`, `Some(Draws(APlayer))`, `Some(GainsLife(You))`: the gerund is the event, as "attacking" is `Attacks`

**Status:** settled (b102): dying is being put into a graveyard from the battlefield (CR 700.4), the event a "dies" trigger watches; "drawing a card" and "gaining life" are the player events a draw or life-gain trigger watches, one per card drawn as `Draws` is elsewhere. Only those exact words: "dying in combat" and "drawing two cards" are refused (unit test `additional_trigger_dying_drawing_gaining`). 5 lines. Siblings (grep of the b102 snapshot's unparsed lines for "causes a triggered ability"): unread are Gandalf the White ("a legendary permanent or an artifact entering or leaving the battlefield": the two-article subject breaks before the cause, and "entering or leaving" is no cause the parse reads yet), Felix Five-Boots ("dealing combat damage to a player"), Wayta ("being dealt damage"), Panoptic Projektor ("turning a face-down permanent face up"), and the trigger forms "Whenever … causes a triggered ability of that creature to trigger" (Firebender Ascension, Aboleth Spawn) and Strict Proctor ("Whenever a permanent entering causes a triggered ability to trigger").
