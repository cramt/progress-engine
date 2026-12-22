# [until-your-next-upkeep]

**Text:** "{T}: Until your next upkeep, target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value." (Xenic Poltergeist), "At the beginning of your upkeep, target non-Wall creature an opponent controls gains forestwalk until your next upkeep." (Erhnam Djinn), "Target creature you cast this turn has base power and toughness 0/1 until your next upkeep." (Cycle of Life)

**Tree:** `Duration::UntilYourNextUpkeep`, a duration beside `UntilYourNextEndStep` and `UntilYourNextTurn`.

**Status:** settled (b116): the effect lasts until the next upkeep step of a turn of yours begins, as [until-your-next-end-step] reads "until" a step. It is not "until your next turn": the beginning phase is untap, upkeep, and draw in that order (CR 501.1), so a creature made by Xenic Poltergeist is still one while your permanents untap. "Your" is the ability's controller's. Only "upkeep": "until your next draw step" stays unread (near miss in `round_b116::until_your_next_upkeep`). Unread siblings that break elsewhere: Spatial Binding and Ertai's Familiar ("can't phase out"), Gabriel Angelfire ("choose flying, first strike, trample, or rampage 3").
