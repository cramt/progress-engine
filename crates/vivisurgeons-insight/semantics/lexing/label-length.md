# [label-length]

**Text:** "I've Come Up with a New Recipe! — {1}{G}{U}, {T}: Exile target card from a graveyard. …" (Ignis Scientia)

**Tree:** `Labelled { label: "i've come up with a new recipe!", ability }`: a flavour word of up to seven words before its dash

**Status:** settled (b130): a flavour word has no rules meaning (CR 207.2d) and the dash ends it, so its length only keeps `flavour_label` from reading a sentence's words as one; the longest printed flavour word that failed was seven words, so the limit is seven, not six, and a seventh word only where the dash, "!" or "?" follows it: with a plain limit of seven every unparsed line's reported break moved one word (224 snapshot files), because a failed label attempt is the furthest some lines reach. 1 corpus ability gained at b130, 0 trees moved, which is the measure that seven reads no sentence as a label. The Tiered mode label (`Tiered / • Fire —`) keeps its own limit of six. An eight-word label is refused.
