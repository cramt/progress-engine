# [replacement-source]

**Text:** "If a source you control would deal damage to a permanent or player, it deals double that damage to that permanent or player instead" (Fiery Emancipation, Furnace of Rath, Obosh), "If a red source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead" (Torbran)

**Tree:** in the `ThatDamage` of a damage `Replacement`, the bare "it" that deals it is `Bound` to the source the replaced event names first, and "that permanent or player" to the event's recipient; both are the static's `Let` binders (`backref::replaced_damage`)

**Status:** settled (b34, the supervisor's known-wrong list: Torbran, "it" is the source): a replacement effect modifies the event it replaces (CR 614.1a), so the damage dealt instead comes from the same source to the same recipient. "It" took the nearest candidate, the recipient, so every doubler had the permanent or player deal damage to itself, and Goldnight Castigator's had this creature deal it to itself. 31 corpus trees. A one-shot replacement an ability sets up for the turn is read the same: Quest for Pure Flame's "If any source you control would deal damage to a permanent or player this turn, it deals double that damage to that permanent or player instead" (chancellor b10)
