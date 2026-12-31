# [both-colors]

**Text:** "Whenever you cast a spell that's both red and white, …" (Battlegate Mimic, Nightsky Mimic, Riverfall Mimic, Shorecrasher Mimic, Woodlurker Mimic)

**Tree:** `Post::ThatIs(Filter { alts: [[Color(a), Color(b)]] })`: one alternative holding both colours, so the spell must be each of them; "that's white, blue, black, or red" (Quirion Dryad) is one alternative per colour. A spell of three colours that include both still matches. Only two colour words joined by "and" are read: "both red or white" and "both red and blue and green" are refused

**Status:** settled (b154): CR 105.2, an object can be one or more of the five colors, and "both red and white" asks that it be red and that it be white
