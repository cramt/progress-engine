# [for-each-life-point]

**Text:** "add {R} for each 1 life your opponents have lost this turn" (Neheb, the Eternal; {C}: Megatron, Destructive Force), "cost {1} less to cast for each 1 life your opponents have lost this turn" (Rakdos, Lord of Riots, Bloodsoaked Insight), "for each 1 life you gained this turn" (Licia, Sanguine Tribune)

**Tree:** the count is `LifeLostThisTurn(who)` / `LifeGainedThisTurn(who)`, the amount "the life … this turn" reads to: `Repeat { times, then }` for an effect (through `per_count`, as [prevented-each-point] reads "for each 1 damage prevented this way"), `CostChangePer { per }` for a cost; rendered "for each 1 life <who> <lost/gained> this turn", the count first or last

**Status:** settled (b113): "for each 1 life" counts points of life, so it is the life lost or gained itself, as the total "the life your opponents have lost this turn" is (`Player::EachOpponent` sums them, as "the total life lost by your opponents this turn" reads). Only "this turn" is read (near miss in unit test `for_each_life_point_this_turn`: without it the line is refused). Unread: the life a trigger's own event gained or lost, "for each 1 life you lost" (Lich's Mastery, Transcendence, Cradle of Vitality, Lich's Tomb, Rain of Gore-style "that player loses 2 life for each 1 life they gained"), "for each 1 life lost this way", "for each 1 life they paid this way"
