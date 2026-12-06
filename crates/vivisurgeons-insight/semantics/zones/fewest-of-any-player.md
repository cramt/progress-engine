# [fewest-of-any-player]

**Text:** "Each player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest" (Balance, Restore Balance, Magus of the Balance; Balancing Act's permanents)

**Tree:** `Amount::FewestOfAnyPlayer(objects)`: the least, over the players, of how many of `objects` there are, each player in turn being `That` in its filter (`Controller(That)`, or `In(Hand(That))` for cards in hand); each player's pick is `NFromEach` of it, chosen and the rest sacrificed as [n-from-each]'s Planetary Annihilation

**Status:** settled (b76): one number for every player, counted before anyone sacrifices, so a player with the fewest keeps all of theirs; Balance's ruling: the players choose in turn order, then "All of the unchosen lands are then sacrificed simultaneously". Read only with "controlled by the player who controls the fewest" right after the noun
