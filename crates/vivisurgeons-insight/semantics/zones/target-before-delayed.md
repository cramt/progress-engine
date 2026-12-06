# [target-before-delayed]

**Text:** "Destroy target blocking creature at end of combat" (Silent Assassin), "Up to two other target planeswalkers you control phase out at the beginning of the next end step" (Vronos), "Target player draws a card at the beginning of the next turn's upkeep" (Sapphire Charm)

**Tree:** `Choose(Objects(target))` (or `Choose(TargetPlayer)`) before the `Delayed`, whose clause acts on it as `Bound` (`Player::That`), as Goblin Sappers' "Destroy it at end of combat" does; rendered "choose target blocking creature. At the beginning of the end of combat step, destroy it", taking the Oracle sentence through one named rewrite (`syn::target_before_delayed`)

**Status:** settled: a target said in the ability's own text is chosen as the ability is put on the stack (CR 601.2c, 602.2b), so it can't be activated with no legal target and the delayed trigger acts on what was chosen. A trigger said with a leading "At the beginning of …," that names "target" (Swooping Pteranodon) is not this shape and is unchanged. 3 corpus trees
