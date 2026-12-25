# [next-attack]

**Text:** "When you next attack this turn, untap each creature you control." (All-Out Assault)

**Tree:** `Effect::DelayedNext { event: YouAttack, dur: ThisTurn, then }`, the delayed trigger "When you next cast …" already is, on the event "Whenever you attack" is

**Status:** settled (b131): "next" is the once of a delayed trigger, the next time its event happens, and "this turn" the time it may wait (CR 603.7b; the same reading as "When you next cast an instant or sorcery spell this turn", `DelayedNext`); "you attack" is one or more creatures you control declared as attackers (CR 508.3d), as for `YouAttack`. Only a bare "attack" before the duration: "When you next attack with a creature this turn" is refused (near miss in `when_you_next_attack`). 1 corpus ability (All-Out Assault); no other "when you next attack" in the corpus.
