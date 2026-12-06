# [odd-or-even]

**Text:** "Choose odd or even. Destroy each creature with mana value of the chosen quality"

**Tree:** `Choice::OddOrEven`, `Post::OfChosenParity(stat)`

**Status:** settled: a parity, zero being even (the cards' own reminder), and the value's parity tested against it; "the chosen quality" or "that quality" is `syn::chosen_quality`
