# [toughness-equal-to]

**Text:** "~'s toughness is equal to the number of Forests you control." (People of the Woods, Treefolk Seedlings), "~'s toughness is equal to your devotion to white." (Daxos, Blessed by the Sun), "Domain — ~'s toughness is equal to the number of basic land types among lands you control." (Aven Trailblazer)

**Tree:** `Static::SetToughness { what, equal_to }`, the node "and its toughness is equal to that number plus 1" already fills, beside `SetPower` for "~'s power is equal to …" (Adeline).

**Status:** settled (b116). A characteristic-defining ability for the toughness alone (CR 604.3: it "conveys information about an object's characteristics that would normally be found elsewhere on that object (such as in its … power/toughness box)"); the printed power stands. An effect with a duration is not one: "~'s toughness is equal to the number of Forests you control until end of turn." stays unread (near miss in `round_b116::toughness_equal_to`).
