# [digit-groups]

**Text:** "10,000 Needles — Whenever this creature attacks, it gets +9999/+0 until end of turn." (Jumbo Cactuar), "When there are 1,000 or more time counters on ~, sacrifice it and each opponent loses 1,000 life." (The Millennium Calendar)

**Tree:** `Tok::Num(10000)`, `N(1000)`: a comma between groups of three digits is one number; a flavour word may open with a number when a word follows ("10000 needles", the label lower-cased and unpunctuated as every label is)

**Status:** settled (b129): the comma is the printed thousands separator, and the number is the value it writes. Lexed only for an unsigned number, each group exactly three digits followed by no letter or digit, so "1, 2, or 3" (a space) and "1,0000" stay a list. Near misses in `lex::tests::a_comma_between_digit_groups_is_one_number` (the "1,0000" one fails with the after-group check dropped). A label opens with a number only when the next word is not "or": "1 or 2 —" and "9 or less |" are die rows (near miss in `round_b129::a_flavour_word_may_open_with_a_number`, which fails with the "or" check dropped). The renderer writes the value without the comma; the round trip compares lexed tokens, so no rewrite is needed. 2 abilities. Unread: none; these are the corpus's only two digit groups.
