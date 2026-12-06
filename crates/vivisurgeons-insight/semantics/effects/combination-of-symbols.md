# [combination-of-symbols]

**Text:** "Add three mana in any combination of {R} and/or {G}" (Orcish Lumberjack), "Add X mana in any combination of {U} and/or {B}" (Dreadship Reef), "{U}, {B}, and/or {R}" (Relic of Sauron)

**Tree:** `ManaAdd::Of { n, pick: AnyCombination, within: Some(Listed(colors)) }`, the colors in printed order; rendered with their symbols, "and/or" before the last

**Status:** settled: the same pick as "in any combination of colors", narrowed to the colors the symbols name (CR 106.1a), as `within` narrows "of any color" to a commander's identity. Each mana is one of them, any split; colorless is not offered
