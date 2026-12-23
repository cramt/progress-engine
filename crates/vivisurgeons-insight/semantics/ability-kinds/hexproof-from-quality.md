# [hexproof-from-quality]

**Text:** "Lifelink, hexproof from instants" (Elenda, Saint of Dusk), "Flying, lifelink, hexproof from planeswalkers" (Eradicator Valkyrie), "Hexproof from artifacts, creatures, and enchantments" (Nevinyrral, Urborg Tyrant), "Flying, hexproof from activated and triggered abilities" (Volatile Stormdrake), "Hexproof from each color" (Breaker of Creation)

**Tree:** `Keyword { name: "hexproof", param: Some(KeywordParam::Objects(..)) }` for a quality that is no color, as protection's is; "each color" is `Colors` of all five; a color or "monocolored" stays `Colors`

**Status:** settled (b117): CR 702.11d, ""Hexproof from [quality]" on a permanent means "This permanent can't be the target of [quality] spells your opponents control or abilities your opponents control from [quality] sources."" The quality is read with protection's reading of its quality ([protection-from-player] for players aside). A list said with one "from" is one quality with alternatives, as protection's list is; "from A and from B" is two abilities (CR 702.11f). Unread: Tam, Mindful First-Year's "hexproof from each of its colors"
