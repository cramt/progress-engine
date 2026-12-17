# [unless-any-player]

**Text:** "At the beginning of your upkeep, sacrifice this enchantment unless any player pays {3}" (Icy Prison), "Add one mana of that color unless any player pays {1}" (Rhystic Cave)

**Tree:** `Unless { effect, who: APlayer, cost }`, rendered "unless any player pays"

**Status:** settled (b107): CR 118.12a reads "[Do something] unless [a player does something else]" as "[A player may do something else]. If [that player doesn't], [do something]"; with "any player", each player in turn order gets the option, and one payment stops the effect (Rhystic Cave's ruling). `APlayer` is that payer; no card says "unless a player pays", so the renderer says "any player" in this place. Near miss: "unless any opponent pays" is not read. Unread siblings: "Unless any player pays {2}, search your library …" (a leading unless), Cleansing ("For each land, destroy that land unless any player pays 1 life"), Aether Rift, and "Then if any player pays" (a payment as a condition)
