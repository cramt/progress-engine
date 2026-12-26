# [cant-attack-or-block]

**Text:** "Creatures with flying can't attack you or block creatures you control." (Storm, Windrider)

**Tree:** two `Static::Restrict` of the same objects, `CantAttackPlayer(<player>)` and `CantBlockAny(<filter>)`, the rules "can't attack you" and "can't block creatures you control" each already are; rendered with the object said once, "<objects> can't attack <player> or block <filter>", as "can't block or be blocked by" pairs `CantBlockAny` with `CantBeBlockedBy`.

**Status:** settled (b138): no new node. "or" between two restrictions of one subject is both: neither attacking that player nor blocking those creatures is allowed. Only a player after "attack" (near miss `round_b138::cant_attack_a_player_or_block`: "can't attack or block creatures you control" is not this arm's). +1 ability (Storm, Windrider, milestone).
