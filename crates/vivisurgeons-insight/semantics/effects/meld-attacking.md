# [meld-attacking]

**Text:** "If Mishra, Claimed by Gix and a creature named Phyrexian Dragon Engine are attacking, and you both own and control them, exile them, then meld them into Mishra, Lost to Phyrexia. It enters tapped and attacking."

**Tree:** `And([Is { SelfRef, State(Attacking) }, OwnAndControl([SelfRef, <the named creature, State(Attacking) in its filter>])])`, the named creature bound once as the other meld conditions bind it ([listed-objects]); "It enters tapped and attacking" is `Meld { tapped_and_attacking: true }`

**Status:** settled (b79): both must be attacking and both yours as the ability resolves; melding puts the pair onto the battlefield (CR 701.42a), so the melded permanent enters attacking, what it attacks its controller's choice (CR 508.4), as a token "created tapped and attacking" does ([enters-tapped-and-attacking]). A card name stops before "are attacking" (a name may hold "are": You Are Already Dead). Read only with "you both own and control them" (near miss: "you control them"), and a recipient after "attacking" is refused
