# [choose-player-and-target]

**Text:** "When Cloak and Dagger enter, choose target opponent and up to one target creature they control. They reveal their hand. You may exile a nonland card from their hand or the chosen creature until Cloak and Dagger leave the battlefield" (Cloak and Dagger, Entwined)

**Tree:** `[Choose(TargetOpponent), Choose(Objects(<the target object>))]`, the object's "they" `That` (the opponent), the object bound in the ability's `Let`; "exile A or B until X leave(s) the battlefield" is `Or([ExileUntilLeaves { A, X }, ExileUntilLeaves { B, X }])` as [exile-self-or-target] reads Kaya's, which one chosen as it resolves

**Status:** settled: CR 601.2c (via 603.3d) chooses every target of the ability together as it is put on the stack, so the player and the creature are one choice said with one verb, and "the chosen creature" is that target. The renderer folds the pair back to "choose target opponent and …", and an `Or` whose options all move objects says "from" their zone (b85, 1 corpus line). Only "target opponent" followed by a target object: "choose target opponent and a creature they control" chooses no target creature; "choose target player and another target player" (Cruel Entertainment) and Portal Manipulator's "target player and any number of target attacking creatures" are not read yet
