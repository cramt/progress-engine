# [sacrifice-yours]

**Text:** "Target creature you control deals damage equal to its power to any other target. Then sacrifice it." (Burn Together)

**Tree:** the `Sacrifice { who: You }`'s "it" is the binder of "target creature you control", not of "any other target"

**Status:** settled (b98): CR 701.21a, "A player can't sacrifice something that isn't a permanent, or something that's a permanent they don't control", and Burn Together's ruling, "If the last target of Burn Together is an illegal target as the spell resolves but the first target is still legal, Burn Together will still resolve and you'll still sacrifice the first target". When a reference you sacrifice has one candidate said to be yours (`Controller(You)`) and every other candidate is a target, which may be anyone's, the resolver keeps the yours (`backref.rs`, after [recipient-not-source]). Only against targets: objects you made are yours without saying so, and Redoubled Stormsinger's "sacrifice those tokens" stays the copies it created. Open: Special Move's Foot Toss reads the same words but keeps the other target, because Dash Attack's "target attacking or blocking creature you control", in another mode, is a second candidate said to be yours (the per-mode scope [other-target] and [any-other-target] also lack); Self-Destruct breaks before this.
