# [redirect-next]

**Text:** "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead." (the en-Kor cycle: Nomads, Shaman, Spirit, Warrior, Lancers, Outrider), "The next 3 damage that would be dealt to target creature you control this turn is dealt to another target creature instead" (Razia, Boros Archangel), Carom, Captain's Maneuver, Daughter of Autumn, Vassal's Duty, Ward of Piety, Zealous Inquisitor, Zhalfirin Crusader

**Tree:** `Effect::RedirectNext { n, from, dur, to }`: a shield over `n` damage dealt to `from` during `dur`, each of it dealt to `to` instead

**Status:** settled (b112): a redirection effect (CR 614.9: it replaces damage dealt to one permanent or player with the same damage dealt to another) that counts its damage down as a prevention shield does (CR 615.7, "Prevent the next 3 damage that would be dealt to any target this turn" works like a shield, each 1 damage reducing it by 1). An effect made at resolution, not the static `Static::Replacement { instead: [RedirectDamage] }` of [damage-redirected], which has no amount and no end. "instead" is required (near miss in unit test `the_next_damage_is_dealt_to_another_instead`). Unread: Personal Incarnation ("is dealt to its owner instead", then "Only this creature's owner may activate this ability"), Martyrdom (inside a granted ability)
