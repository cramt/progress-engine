# [copy-is-with]

**Text:** "except it's a 6/6 green Dinosaur creature with trample" (Dino DNA), "except it's a 3/3 black Wraith with menace" (Sauron, the Necromancer), "except it's a 1/1 black and green Insect" (Grist, the Plague Swarm)

**Tree:** `Exception::Is { pt, adjs }` and after it `Exception::Has { keywords }`; two colors joined by "and" are both in `adjs`

**Status:** settled (b74): CR 707.9b, each is a value the copy has in place of the copied one, so "with trample" is "and it has trample" ([copy-exception-has]). Named rewrite `syn::copy_is_with` (Oracle "with K" -> "and it has K"), only for keywords right after an `Is`; a "with" before no keyword ("with no mana cost", eternalize's reminder) stays unread. "and it loses all other card types" after the keywords is still the `Is`'s ([copy-exception-is]; Imposter Mech's "except it's a Vehicle artifact with crew 3 and it loses all other card types"). Sauron's line is an example of its exception alone: the attack trigger as a whole still breaks later, at "unless Sauron is your Ring-bearer" (no node says a Ring-bearer yet, b76)
