# [turns-other-than-yours]

**Text:** "During turns other than yours, this creature gets +0/+2" (Mesa Lynx), "During turns other than yours, spells you cast cost {1} less to cast" (Geyser Drake, Naiad of Hidden Coves), "… this Vehicle is an artifact creature" (Midnight Mangler, an `AlsoIs`: [artifact-creature-keeps]), "… this spell costs {3} more to cast" (Hurkyl's Final Meditation)

**Tree:** `Static::AsLongAs { order: Leading, cond: NotYourTurn }`, the condition "if it's not your turn" already reads as, rendered back "during turns other than yours,". Not `OpponentsTurn`: the text names every turn that isn't yours, and a teammate's turn in a team game is one of them.

**Status:** settled (b111): the mirror of [during-your-turn]: the static applies while it isn't its controller's turn and at no other time. Unread: Warden of the Wall ("this artifact is a 2/3 Gargoyle artifact creature with flying" breaks at the P/T), Angry Mob ("~'s power and toughness are each 2"), Eddymurk Crab ("enters tapped if it's not your turn").
