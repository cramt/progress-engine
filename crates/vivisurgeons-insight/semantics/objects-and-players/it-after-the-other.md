# [it-after-the-other]

**Text:** "Return that card to your hand. Return the other to the battlefield under your control. It gains haste. Exile it at the beginning of the next end step." (Wake to Slaughter)

**Tree:** each "it" is `Rest { of }`, the same rest the move before it said, not the choice the rest is of

**Status:** settled (b90). A bare "it" whose nearest mention is "the other" of a choice names that other object: the opponent's pick is in your hand, and the creature returned to the battlefield is what gains haste and is exiled at the end step (Wake to Slaughter's text; before, both "it"s were `Bound(0)`, the hand card, so the creature stayed and the hand card was exiled). Backref flags such an "it" (`Resolved::as_rest`) when the reference has no words of its own, its pick is the choice and the last object said before it was a rest of that choice, or an "it" already read so; "that card" keeps the pick its noun fits. The renderer says a rest repeated right after itself as "it", and starts over at another branch (`Otherwise`, `IfYouDont`, `Or`, `Modal`), where "Otherwise, put the rest on the bottom" (Nine-Fingers Keene) says it again. 1 corpus tree (grepped "the other/rest … . It").
