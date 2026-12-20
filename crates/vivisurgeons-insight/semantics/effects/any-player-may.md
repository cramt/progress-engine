# [any-player-may]

**Text:** "At the beginning of each combat, any opponent may sacrifice a creature of their choice. If a player does, tap this creature …" (Desecration Demon), "Any player may have ~ deal 5 damage to them. If no one does, target player draws three cards." (Browbeat), Vexing Devil, Rhystic Circle

**Tree:** "any player / any opponent / any other player may" is `May { who: Each / EachOpponent / EachOtherPlayer }`; "If a player does" is `IfYouDo`, "If no one does" / "If no player does" is `IfYouDont` after it. Named rewrites: `syn::any_player_may` ("any opponent may" -> "each opponent may") and `syn::group_did` ("if a player does", "if no one does")

**Status:** settled (b55): Desecration Demon's ruling, "Each opponent in turn order may choose to sacrifice a creature, even if an opponent already chose to … a maximum of one +1/+1 counter", so the option goes to each of them and the branch runs once if any took it. Refused: "If a player does, creatures that player controls …" (Orzhov Advokist), where "that player" is each player who did and one branch can't say it

---

**Text:** "At the beginning of each upkeep, any player may sacrifice two lands of their choice or have this enchantment deal 5 damage to that player. If a player does either, destroy this enchantment." (Worms of the Earth)

**Tree:** `May { who: Each, then: [Or([Sacrifice …, Damage … to That])] }`, then `IfYouDo([Destroy SelfRef])`

**Status:** settled (the reading above, and the card's Two-Headed Giant ruling that it triggers once per upkeep, not once per player): each player in turn may take the option, one of the two instructions, "that player" the one taking it; "If a player does either" is the same branch as "If a player does", "either" naming the two choices the option had
