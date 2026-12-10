# [each-of-targets]

**Text:** "put a +1/+1 counter on each of up to two target creatures" (Ajani, Adversary of Tyrants), "… on each of up to two other target creatures" (Alharu, Solemn Ritualist, Felidar Savior, Cleopatra), "deals damage equal to its power to each of two other target creatures" (Betrayal at the Vault)

**Tree:** the targets' own quant (`Target` or `OtherTarget`, whose `than` [other-target] settles: Betrayal's two are other than its first target, Alharu's other than Alharu), as without "each of". Named rewrite `syn::each_of`: a count of targets other than one may be said with or without "each of"

**Status:** settled (b96, written down for the first time; the `Target` arm is older): an effect on a set of targets acts on each target chosen (CR 115.1), so "each of" adds nothing the plural doesn't say. Only for target quants: "each of" before a description that isn't a target is another arm. Unread siblings: "each of up to N targets" with any target (Drakuseth's "each of up to two other targets", Chandra, Hope's Beacon, Crackle with Power, Shower of Coals, Fall of the Titans, Jaya's Immolating Inferno, Jeska): `Quant::AnyTarget` has no up-to, so "up to two targets" can't be said yet.
