# [has-base-power]

**Text:** "{T}: Target creature with flying has base power 0 until end of turn." (Island of Wak-Wak), "Formidable — {2}{R}: This creature has base power 8 until end of turn." (Crater Elemental), "{T}: Target attacking creature has base power 0 until end of turn." (Singing Tree), "Magecraft — … target creature you control has base power 2 until end of turn." (Symmetry Sage)

**Tree:** `Effect::BaseBecomes { what, power: Some(N(n)), toughness: None, dur }`, the tree "its base power becomes N" already is: the base power alone set, toughness left alone. Named rewrite [has-base-power]: the round trip accepts "X has base power N" for "X's base power becomes N". A number only: "has base power 1 or base toughness 1" (Vhati il-Dal) is a choice and refused. Unread: Turtle-Duck's "Until end of turn, this creature has base power 4 and gains trample" (the keyword half needs a second effect sharing the subject), and the static "Enchanted creature has base power 0 and has "…"" (Withercrown), since `Static::BasePt` holds both stats

**Status:** settled (b154): CR 613.4b, effects that set power and/or toughness to a specific number apply in layer 7b; "has base power 0" and "base power becomes 0" set the same value
