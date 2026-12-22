# [your-opponents-zones]

**Text:** "~'s power and toughness are each equal to the number of cards in your opponents' graveyards." (Consuming Aberration), "This creature gets -1/-1 for each card in your opponents' hands." (Enemy of Enlightenment)

**Tree:** `Graveyard(EachOpponent)`, `Hand(EachOpponent)`: every opponent's zone of that kind, as "Exile all opponents' graveyards" (Kaya's Guile) already read, and a count over them counts every opponent's cards together.

**Status:** settled (b116). "Your opponents" is each of them (CR 102.3: a player's opponents are all players not on their team), and the plural "graveyards" says one zone per opponent. Only the plural possessive: "your opponent's graveyard" keeps "your" for its own and is unread there (near miss in `round_b116::your_opponents_zones`). Unread siblings that break elsewhere: Vren, the Relentless ("creatures that were exiled under your opponents' control this turn", which breaks earlier in its token's quoted ability), Ashiok, Nightmare Weaver ("from all opponents' hands and graveyards", one possessive for two kinds of zone).
