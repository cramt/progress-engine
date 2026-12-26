# [sacrificed-this-turn]

**Text:** "where X is the number of permanents you've sacrificed this turn" (Obsessive Pursuit, Pyre-Sledge Arsonist), "for each card type among permanents you've sacrificed this turn" (Korvold, Gleeful Glutton)

**Tree:** `Post::DoneThisTurn { who: You, verbs: [Sacrificed] }` on the counted objects, beside "cycled or discarded" (`PastVerb::Sacrificed`).

**Status:** settled (b139): what was sacrificed is no longer a permanent; it is a new object in a graveyard or elsewhere (CR 400.7), so the post names a past action of the player, as "you've cycled or discarded this turn" does, and never a present state; the filter's "permanents" is what each was when sacrificed. The guard: "you've" then the verb then "this turn"; "permanents you've sacrificed this way" is no `DoneThisTurn` (near miss in `round_b139::sacrificed_this_turn_is_done_this_turn`, which fails when the post drops "this turn"). Unread: Dargo, the Shipwrecker ("each other artifact or creature you've sacrificed this turn", breaks earlier at its second "{2} less"); The Balrog, Durin's Bane ("each permanent sacrificed this turn", any player's, no "you've"). +3 abilities.
