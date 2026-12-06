# [during-your-turn]

**Text:** "As long as it's your turn, this creature has first strike" (Faithful Pikemaster, Maarika), "During your turn, …"

**Tree:** `Static::AsLongAs { cond: ItsYourTurn }`, rendered "during your turn"

**Status:** settled (b31): named rewrite. Both phrasings make a static ability apply while it is its controller's turn and nothing else; the round trip accepts "as long as it's your turn" for "during your turn" through `syn::during_your_turn`
