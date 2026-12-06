# [combat-damage-to]

**Text:** "Whenever this creature deals combat damage to a creature", "… to you", "… to defending player"

**Tree:** `DealsCombatDamageTo { what, to }` with any recipient

**Status:** settled: only a player, an opponent or "a player or planeswalker" were read; the recipient is read as damage's own (Stinkweed Imp, Phage, Teysa, the Kashi-Tribe cycle). "A player or battle" is one article for both, as "target player or planeswalker" is: `Or([Player(APlayer), Objects(One battle)])` (Thorin, Zurgo and Ojutai, Invasion of Kamigawa's back face; 11 corpus abilities, and Vraska, Swarm's Eminence's "deals damage to a player or planeswalker"). A recipient that is never a creature (a player, a planeswalker, a battle) says only which damage triggers it, as an attack's does ([attack-recipient]): the source is the trigger's one object, so "that creature", "it" and "its controller" are `Bound` or `SelfRef` ([referent-trigger]: Vraska, No Mercy, Dread, Edric, Gix, Teysa, Hixus, Contested War Zone, Grenzo's Ruffians; 20 corpus trees). Where the recipient is a planeswalker or battle, only a source said by its card type, which a "that planeswalker" is told apart from: Vraska's token, "Whenever this token deals damage to a planeswalker, destroy that planeswalker", stays a reference back
