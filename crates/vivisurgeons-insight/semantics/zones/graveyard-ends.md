# [graveyard-ends]

**Text:** "Exile the bottom card of target player's graveyard" (Phyrexian Furnace), "Put the top card of your graveyard on the bottom of your library" (Soldevi Digger), "Put the bottom card of your library into your graveyard" (Grenzo, Dungeon Warden)

**Tree:** `Post::In(Zone::TopOfGraveyard(p))`, `BottomOfGraveyard(p)`, and `BottomOfLibrary(p)` on "the bottom card of …", as "the top card of your library" is `TopOfLibrary`

**Status:** settled: CR 404.2, a graveyard is a single pile whose order players can't change, so its top and bottom card are particular cards as a library's are (CR 401.2); a bare "the bottom card" with no pile named stays unread, as [bare-top-card] reads only "the top card". b48, 8 abilities
