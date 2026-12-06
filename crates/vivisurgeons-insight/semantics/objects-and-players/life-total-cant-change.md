# [life-total-cant-change]

**Text:** "Your life total can't change. (You can't gain or lose life. You can't pay any amount of life except 0.)" (Platinum Emperion)

**Tree:** `PlayerRestrict { who, rules: [CantGainLife, CantLoseLife] }`; named rewrite [life-total-cant-change] (`syn::life_total_cant_change`): the renderer says "you can't gain life or lose life", and the Oracle phrase is taken through the rewrite

**Status:** settled: the reminder text spells it out, and CR 119.7 and 119.8 are the two rules it means; 119.8 also makes a life payment other than 0 unpayable, which is the reminder's second sentence. `CantLoseLife` is new, also Courageous Resolve's "you can't lose life this turn" (b43, 2 trees)
