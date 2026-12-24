# [mana-amount-or]

**Text:** "{T}: Add X {G} or X {W}, where X is the number of other creatures you control." (Brigid, Clachan's Heart)

**Tree:** `AddMana(Or([AmountOf { mana: {G}, n: X }, AmountOf { mana: {W}, n: X }]))` inside the ability's `Where`, the same `Or` "Add {G} or {W}" is

**Status:** settled (b123): the player adds all X of one symbol or all X of the other, choosing as the ability resolves. It is never a mix, which "X mana in any combination of {G} and/or {W}" (`Of { pick: AnyCombination }`) would be. Only when both alternatives say the same amount: "Add X {G} or two {W}" is refused (near miss in `round_b123::the_same_amount_of_one_mana_or_another`, failing when the equal-amount check is dropped). Corpus: Brigid alone
