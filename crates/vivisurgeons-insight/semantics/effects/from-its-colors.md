# [from-its-colors]

**Text:** "Each other creature you control has hexproof from each of its colors." (Tam, Mindful First-Year); "Each creature has protection from each of its colors." (Earnest Fellowship)

**Tree:** the keyword with `KeywordParam::Color(Palette::ColorsOf(Itself))`: from each color of the palette, `Itself` being each object that has the keyword, as [per-its-colors] reads "for each of its colors"

**Status:** settled (b131): each creature's quality is its own colors (CR 702.11d for "hexproof from [quality]", 702.16a for "protection from [quality]", a quality "usually a color"), checked as the static applies, so a creature that changes colors changes what it has hexproof or protection from; a colorless creature has it from nothing. `KeywordParam::Color(Palette)` already held "the chosen color" and "that color", one palette of colors; its doc now says so. No second encoding: `Colors(Vec<Color>)` is a fixed list, `ColorsNotIn` the complement of a palette. Only "each of its colors"; "each color among permanents you control" (2 unparsed lines) is another palette, left unread. 2 corpus abilities gained (Tam, post-rotation-standard; Earnest Fellowship).
