# [was-attached]

**Text:** "draw a card for each Aura you controlled that was attached to it" (Hateful Eidolon), "Gain control of all Auras and Equipment that were attached to it" (Fumble), "return any number of Aura cards that were attached to it from your graveyard" (Cass)

**Tree:** `Post::WasAttachedToIt`, and "you controlled" before "that" `Post::ControlledThen(You)`; "you controlled that died this turn" (Tobias) is `DiedUnderControlThisTurn(You)`

**Status:** settled: the objects were attached to (and controlled by you) until the event or effect before ended it, so the present-tense `AttachedToIt` and `Controller` would find none; a leaves-the-battlefield trigger looks back in time (CR 603.10a)

---

**Text:** "Whenever this creature blocks or becomes blocked by an equipped creature, destroy all Equipment attached to that creature at end of combat" (Corrosive Ooze), "Whenever an equipped creature you control other than ~ attacks or dies, you may attach all Equipment attached to that creature to ~" (Rhuk, Hexgold Nabber)

**Tree:** `Post::WasAttachedTo(<the reference>)`: attached to that object, or, once it has left the battlefield, attached to it immediately before it left; said "attached to that creature" as the present-tense `AttachedTo` is

**Status:** settled (b112, the b111 review's Rhuk and Corrosive Ooze findings, both game): Corrosive Ooze's ruling, "If the creature Corrosive Ooze blocks or is blocking leaves the battlefield, the Equipment that was attached to that creature immediately before it left the battlefield will be destroyed as Corrosive Ooze's delayed triggered ability resolves at the end of combat"; once the creature is gone nothing is attached to it, so the present tense finds none, and Rhuk's dies half would move nothing. `LookBackAttached` in parse/mod.rs takes "attached to <reference>" in a trigger on an object dying or leaving, and in a delayed trigger's effect. Not a described object ("attached to a creature", "attached to ~"), and not a trigger no object leaves by (near misses in unit test `attached_to_an_object_that_may_have_left_looks_back`). Sweep of the b112 baseline: every `AttachedTo(` tree in a dies/leaves trigger or a `Delayed` is 6; Faunsbane Troll (a cost), Fiery Annihilation (the replacement is no trigger), Scarab of the Unseen and Valduk (the delayed part says no attachment) stay. Follow-up: `WasAttachedToIt` ("that was attached to it", Hateful Eidolon) is the same meaning with "it" left implicit; fold it into `WasAttachedTo` with the reference bound
