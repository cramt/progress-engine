# [at-random]

**Text:** "discards a card at random" (Black Cat), "Discard a card at random:" (Pyromancy), "reveals a card at random from their hand" (Merfolk Spy), "return a creature card at random from your graveyard" (Haunted Fengraf), "Look at a card at random in target player's hand" (Urza's Bauble), "Choose a creature at random" (Last One Standing)

**Tree:** `Post::AtRandom` on the objects, beside the zone and other posts as printed; rendered "at random". A choose whose next clause moves the chosen card says its zone "from" (Tariel), as a move does

**Status:** settled: "at random" says who picks among the objects described, chance rather than a player, which `ChosenBy` ("of their choice") already says on the object; so it is one post for every verb. Discard's own `random` flag and the cost's own at-random variant were the same fact said on two nodes for one verb, and are gone (b38, a representation change: every Discard tree lost `random: false`, the 74 at random carry the post)

---

**Text:** "choose an opponent at random" (The Ruinous Powers, Indoraptor), "choose a player at random" (Wildfire Devils, Strax)

**Tree:** `Choose(Opponent(AtRandom))`, `Choose(Player(AtRandom))`; a player the chooser picks is `Opponent(Chosen)` / `Player(Chosen)` (b107 gave the two choices the `PlayerPick` field: 34 trees renamed, identical after `Player` -> `Player(Chosen)`)

**Status:** settled (b107): as for objects, "at random" means no player picks; chance does. A player is no `Objects`, so the pick is the choice's own field, not a filter post. Unread siblings break later: Vial Smasher ("that player or a planeswalker that player controls"), Ursine Monstrosity, Scrambleverse ("for which they were chosen"), "choose an opponent at random that …"
