# [base-size-said-after]

**Text:** "{T}: Put target creature card in a graveyard that was milled this turn onto the battlefield under your control. It's a green Mutant with base power and toughness 3/3." (The Master, Transcendent)

**Tree:** `IsNow { types: [Color(Green), Subtype("mutant")], pt: Some(3/3), … }`, the tree of "It's a 3/3 green Mutant"; rendered "a 3/3 green Mutant", taking the printed order through one named rewrite (`syn::base_size_said_after`).

**Status:** settled (b157). Both spellings set the one base power and toughness (CR 613.4b) of the permanent as it enters (CR 611.2e, [as-it-enters]); where the size is said changes nothing. Only for one object with no keywords: "They're 5/5 …" and "a 1/1 Spirit with flying" keep their one spelling. The Master is the only corpus line at b157 that says the size after the types of an `IsNow`. Near miss in `round_b156`: a "has base power and toughness" said of another object after the move stays a `Becomes`.
