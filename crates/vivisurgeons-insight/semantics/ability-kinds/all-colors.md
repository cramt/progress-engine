# [all-colors]

**Text:** "create a 2/2 Citizen creature token that's all colors"

**Tree:** `Token { colors: [White, Blue, Black, Red, Green] }`, said back as "that's all colors" after what the token has (named rewrite `syn::all_colors`)

**Status:** settled: "all colors" is each of the five colors (CR 105.1); the tree holds them

---

**Text:** "{1}: This creature becomes all colors until end of turn" (Scrapbasket), "Target creature you control becomes all colors until end of turn" (Tam, Mindful First-Year)

**Tree:** `Becomes { types: [Color(White), Color(Blue), Color(Black), Color(Red), Color(Green)], keeps: OtherTypes, .. }`, read in `becomes_types`; the renderer says "all colors" back for exactly those five types

**Status:** settled (b122): the same five colors as a token's, and by CR 105.3 they replace the object's previous colors ("the new color replaces all previous colors the object had"), which `OtherTypes` (colors set, types kept) already says for "becomes white". The arm is the literal phrase; test `round_b122::becomes_all_colors`. Unread: Miles Morales's "He gains hexproof and becomes colorless" (a pronoun subject joined to a gain)
