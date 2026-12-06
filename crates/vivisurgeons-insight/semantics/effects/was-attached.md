# [was-attached]

**Text:** "draw a card for each Aura you controlled that was attached to it" (Hateful Eidolon), "Gain control of all Auras and Equipment that were attached to it" (Fumble), "return any number of Aura cards that were attached to it from your graveyard" (Cass)

**Tree:** `Post::WasAttachedToIt`, and "you controlled" before "that" `Post::ControlledThen(You)`; "you controlled that died this turn" (Tobias) is `DiedUnderControlThisTurn(You)`

**Status:** settled: the objects were attached to (and controlled by you) until the event or effect before ended it, so the present-tense `AttachedToIt` and `Controller` would find none; a leaves-the-battlefield trigger looks back in time (CR 603.10a)
