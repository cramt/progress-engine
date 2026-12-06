# [x-turned-face-up]

**Text:** "When this creature is turned face up, all creatures get -X/-X until end of turn" (Bane of the Living, Morph {X}{B}{B}), "When this creature is turned face up, create X 1/1 red Goblin creature tokens" (Warbreak Trumpeter, Morph {X}{X}{R})

**Tree:** `Where { x: Amount::XTurnedFaceUp, then }` around the trigger's effects; rendered with or without ", where X is the value of X paid to turn this card face up" (named rewrite `syn::x_turned_face_up`)

**Status:** settled: CR 107.3d, a morph cost's X is chosen as the special action is taken, and Bane of the Living's ruling (2004-10-04) gives the ability the same value; a bare `Amount::X` let the controller choose it again (CR 107.3a). Only in a "when this creature is turned face up" trigger, for an X no "where X is" defines (2 corpus trees)
