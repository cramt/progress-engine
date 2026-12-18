# [evidence-collected]

**Text:** "When this creature enters, tap target creature. If evidence was collected, put a stun counter on it." (Crimestopper Sprite), "if evidence was collected" (Vitu-Ghazi Inspector, Behind the Mask, Extract a Confession, Analyze the Pollen, Bite Down on Crime's cost), "If evidence was collected, exile a card from an opponent's graveyard. Then search its owner's graveyard, hand, and library …" (Deadly Cover-Up)

**Tree:** `Condition::EvidenceCollected`, beside `WasKicked` and `WasBargained`. A search of a zone named through a reference back ("its owner's graveyard") refers back, so after a branch that brought in the object it joins that branch (`refers_back`; Deadly Cover-Up's search and shuffle happen only if a card was exiled)

**Status:** settled (b113): CR 701.59c, "A spell that has an ability that allows a player to collect evidence as an additional cost to cast it may have another ability that refers to whether evidence was collected. These abilities are linked." Near miss in unit test `evidence_collected` ("if no evidence was collected" is refused). The `refers_back` arm moved 0 corpus trees
