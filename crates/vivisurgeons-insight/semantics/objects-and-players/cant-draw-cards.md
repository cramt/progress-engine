# [cant-draw-cards]

**Text:** "Players can't draw cards." (Omen Machine, Maralen of the Mornsong), "Players can't draw cards or gain life." (Mornsong Aria)

**Tree:** `PlayerRestrict { who, rules: [CantDrawCards] }`, a `PlayerRule` beside `CantGainLife` and `CantDrawMoreThanEachTurn`, joined by "or" with the others in one rules list

**Status:** settled (b121): a draw is putting the top card of the library into the hand, as the draw step's turn-based action or as part of a cost or effect (CR 121.1), and the rule forbids every one of them. Only "draw cards": "Players can't draw extra cards" says less (a draw beyond the first) and is refused (near miss in `round_b121::players_cant_draw_cards`).
