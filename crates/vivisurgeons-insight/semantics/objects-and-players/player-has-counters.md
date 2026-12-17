# [player-has-counters]

**Text:** "Corrupted — As long as an opponent has three or more poison counters, this creature has double strike" (Apostle of Invasion), "if its controller has three or more poison counters" (Anoint with Affliction, Bring the Ending)

**Tree:** `PlayerHas { who, at_least: 3, what: Holding::Counters(kind) }`, beside life, cards in hand and in graveyard; the same `Holding` in `PlayerHasAtMost`, `PlayerHasFewerThan` and the player filters `HasAtLeast` / `HasMoreThan`

**Status:** settled (b107): a counter can be on a player (CR 122.1), and "an opponent has" is true when any one opponent does, as `PlayerHas { who: AnOpponent }` already reads for cards in a graveyard. "Corrupted" stays a `Labelled`: the ability prints its whole condition, so the label adds nothing to it (CR 207.2c's list of ability words doesn't name it). A kind is required: "three or more counters" says none and doesn't parse. Open, unread: "each opponent who has three or more poison counters loses 3 life" (Ixhel, Phyrexian Atlas, Geth's Summons) needs a player subject with a filter, which `Player` can't hold; Goliath Hatchery breaks later at "its total toxic value"
