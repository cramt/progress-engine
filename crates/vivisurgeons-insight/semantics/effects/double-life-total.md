# [double-life-total]

**Text:** "Double your life total." (Live Long and Prosper, Revival // Revenge), "Whenever this creature attacks, double your life total." (Enduring Angel), "Double target player's life total." (Beacon of Immortality), "double its controller's life total" (Celestial Mantle)

**Tree:** `LifeTotalBecomes { who: <player>, n: Twice(LifeTotal(<that player>)) }`, the same node as "your life total becomes 10"; a target player's own total is `LifeTotal(That)`, the target being chosen once. Named rewrite `syn::double_life_total`: "double <player's> life total" -> "<player's> life total becomes twice <player's> life total".

**Status:** settled (b137). CR 701.10d: "To double a player's life total, the player gains or loses an amount of life such that their new life total is twice its current value." That is what `LifeTotalBecomes` already means ("the player gains or loses the life needed to end with it", CR 119.5), so no new node. Only "life total": near miss in `round_b137::double_a_life_total_is_twice_it` ("Double your life." is refused, and parses when the arm takes "life" alone). +5 abilities.
