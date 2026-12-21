# [nth-from-top-or-bottom]

**Text:** "The owner of target nonland permanent puts it into their library second from the top or on the bottom." (Temporal Cleansing, Deem Inferior, Lost Days, Trickster's Stratagem, Happy Hogan), "target nonland permanent's owner puts it into their library second from the top or on the bottom" (Wan Shi Tong, All-Knowing)

**Tree:** `Performed { by: OwnerOf(target), effect: Or([Move { to: OwnersLibraryNthFromTop(2) }, Move { to: OwnersLibraryBottom }]) }`: one move or the other, by the choice of the player who performs it, the `Effect::Or` that "create a Food token or a Treasure token" is.

**Status:** settled (b115). The owner picks, and Lost Days' ruling says so: "The permanent's owner chooses whether to put it second from the top or on the bottom of their library." Both places are said from the owner's library (`OwnersLibraryNthFromTop`, `OwnersLibraryBottom`), the library "their" names, since the owner is who puts it there; Desynchronize's "on their choice of the top or bottom" stays the one zone `TopOrBottomOfLibrary`, which has no place but the two ends. Read only when the subject is the object's owner: "Target player puts target creature they control into their library second from the top or on the bottom" is refused (near miss in `round_b115::nth_from_top_or_bottom`).
