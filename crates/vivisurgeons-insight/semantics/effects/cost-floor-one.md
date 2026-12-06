# [cost-floor-one]

**Text:** "Activated abilities of creatures you control cost {2} less to activate. This effect can't reduce the mana in that cost to less than one mana." (Training Grounds, Biomancer's Familiar, Heartstone, Forensic Gadgeteer)

**Tree:** `Static::AbilityCostChange { shift: CostShift::LessToAtLeastOne }`; `shift` is `More`, `Less` or that, never a floor on an increase

**Status:** settled: the second sentence limits the reduction the first makes ("this effect"), so it is part of that static, not a static of its own; without it a reduction stops only at {0} (CR 601.2f). The old `less: bool` became `shift` (10 trees, representation only, proof target/b39/proof5.py) (b39)
