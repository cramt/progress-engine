# [play-with-hand-revealed]

**Text:** "Players play with their hands revealed" (Revelation, Wandering Eye, Zur's Weirding), "Your opponents play with their hands revealed" (Seer's Vision, Telepathy), "Play with your hand revealed" (Enduring Renewal)

**Tree:** `Static::PlayWithHandRevealed(Player)`: `Each`, `EachOpponent` or `You`, each such player's own hand; rendered back in the card's words

**Status:** settled (b100): a static that keeps each named player's hand revealed while it applies, beside `PlayWithTopRevealed` for "the top card of their library". "Their hands" after a plural subject is each player's own hand, as [players-skip] reads "their untap steps". The hand stays a hidden zone (CR 400.2: "Library and hand are hidden zones, even if all the cards in one such zone happen to be revealed"). Near miss: "play with their hands hidden" is not read. Unread siblings from a grep of the unparsed lines for "hand revealed": Sen Triplets ("that player … plays with their hand revealed" this turn, an effect with a duration) and Stromgald Spy ("you may have defending player play with their hand revealed for as long as …"), which need the effect form with a player and a duration
