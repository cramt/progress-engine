# [player-cant-attack]

**Text:** "Whenever an opponent casts a spell during their turn, they can't attack you or planeswalkers you control this turn" (Unstable Glyphbridge)

**Tree:** `PlayerRestrict { who: That, rule: PlayerRule::CantAttack(recipients) }`; "during their turn" is `Condition::TheirTurn` on the trigger's `While`, the turn of the player the event names

**Status:** settled: the active player declares attackers (CR 508.1a), so a player who can't attack X declares none at X; "they" after a player's cast is that player, not the spell
