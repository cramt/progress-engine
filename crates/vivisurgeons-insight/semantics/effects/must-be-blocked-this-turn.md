# [must-be-blocked-this-turn]

**Text:** "Target creature must be blocked this turn if able." (Irresistible Prey, Satyr Piper, Goldenhide Ox), "This creature must be blocked this turn if able." (Loathsome Catoblepas), "It must be blocked this turn if able." after a pump or a becomes (Enlarge, Elemental Uprising, Disturbed Slumber, Vengeant Earth)

**Tree:** `Effect::Restrict { what, rule: MustBeBlocked, dur: ThisTurn }`, the tree "gets +3/+3 until end of turn and must be blocked this turn if able" (Compelled Duel) already gave its second half

**Status:** settled (b96): the duration sits inside the rule's words, and the requirement is one the defending player must obey as many of as possible without breaking a restriction when declaring blockers this turn (CR 509.1c). A sentence of its own reads as the joined clause does. Near miss: "must be blocked by two creatures this turn if able" is a number of blockers, another rule, and stays unread. Unread siblings: King Harald's Revenge breaks before it ("gets +1/+1 for each … and gains trample"), Glorfindel's mode breaks at "choose one and ~ gets". Neyith of the Dire Hunt's "that creature must be blocked this combat if able" (`Duration::ThisCombat`) is the one other duration in the corpus and is left unread.
