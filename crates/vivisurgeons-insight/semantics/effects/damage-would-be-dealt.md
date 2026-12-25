# [damage-would-be-dealt]

**Text:** "If damage would be dealt to this creature" (Phantom Centaur, Lichenthrope, Dralnu), "If noncombat damage would be dealt to you" (Purity)

**Tree:** `Event::DealsDamageTo` / `DealsNoncombatDamageTo` with `what` "a source" (`Quant::One`, kind `Source`); named rewrite `syn::damage_would_be_dealt`

**Status:** settled (b54): an object that deals damage is its source (CR 120.1), so damage dealt to it is a source dealing damage to it, the event Swans of Bryn Argoll prints. "noncombat" is read; "combat damage would be dealt" (Gloom Surgeon) is not yet, since `DealsCombatDamageTo` takes one recipient

Amended b136: the same event after "The next time" (Mirrorwood Treefolk), [next-time-redirect].
