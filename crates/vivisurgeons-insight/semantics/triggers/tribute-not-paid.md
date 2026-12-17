# [tribute-not-paid]

**Text:** "When this creature enters, if tribute wasn't paid, …" (Fanatic of Xenagos, Flame-Wreathed Phoenix, Nessian Demolok, Nessian Wilds Ravager, Oracle of Bones, Ornitharch, Pharagax Giant, Shrike Harpy, Siren of the Fanged Coast, Snake of the Golden Grove, Thunder Brute)

**Tree:** `Triggered { trigger: InterveningIf(When(Enters { SelfRef }), TributeNotPaid), … }`, a condition of its own.

**Status:** settled (b106). CR 702.104b defines the condition by name: "Objects with tribute have triggered abilities that check "if tribute wasn't paid." This condition is true if the opponent chosen as a result of the tribute ability didn't have the creature enter the battlefield with +1/+1 counters as specified by the creature's tribute ability." Not a `Not(…)` of some paid condition: no card says "if tribute was paid", and the rule names only this one. An intervening "if" as any trigger's (CR 603.4). Near miss in unit test `tribute_not_paid_is_its_own_condition`: "if tribute was paid" is not read. No unparsed "tribute wasn't paid" line is left in the b106 sweep.
