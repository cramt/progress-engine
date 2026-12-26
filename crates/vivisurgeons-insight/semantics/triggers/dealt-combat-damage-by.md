# [dealt-combat-damage-by]

**Text:** "Activate only if an opponent was dealt combat damage by a legendary creature this turn." (Blitzball), "if a player was dealt combat damage by a Zombie this turn" (Lost Monarch of Ifnir)

**Tree:** `DidThisTurn(DealsCombatDamageTo { what: <source>, to: Player(<who>) })`, and `DidThisTurn(DealsCombatDamageToPlayer(<source>))` for "a player": the events "Whenever a legendary creature deals combat damage to an opponent" and "… to a player" read, asked of this turn.

**Status:** settled (b141): the passive says the same event as the active trigger, the source's combat damage to that player; [dealt-damage-player]'s `PlayerDealtDamage` stays for the sourceless "was dealt combat damage this turn". Only combat damage: "was dealt damage by a legendary creature this turn" stays unread (near miss in `round_b141::dealt_combat_damage_by_is_the_combat_damage_event_this_turn`, which fails when any damage kind is taken; a noncombat source event would be `DealsDamageTo`). Unread beside it: Admiral Beckett Brass's "a player who was dealt combat damage by three or more Pirates this turn" (a player post, and a count of sources). +2 abilities.
