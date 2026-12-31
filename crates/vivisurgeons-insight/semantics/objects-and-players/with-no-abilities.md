# [with-no-abilities]

**Text:** "Creatures you control with no abilities get +1/+1." (Ruxa, Patient Professor), "can't be blocked by creatures with abilities" (Jasmine Boreal of the Seven), "search your library and/or graveyard for a creature card with no abilities" (Fang-Druid Summoner), "and up to one target creature card with no abilities from your graveyard" (Rise from the Wreck)

**Tree:** `Post::WithAbilities` for "with abilities", and `Post::Not(WithAbilities)` for "with no abilities", as "with no counters on it" is `Not(WithCounter(None))`.

**Status:** settled (b151): the words name no kind, so the post asks whether the object has any ability at all, of any kind, keywords included and granted ones too (CR 113.1a: an object's abilities are defined by its rules text or by the effect that created it, and can be granted by rules or effects; CR 702.1, a keyword names an ability). "with no activated abilities" names a kind and stays the kind arm's `WithAbilityOf`; the near miss in `round_b151::with_no_abilities_is_not_with_abilities` holds that. All 8 corpus lines with the phrase read (Ruxa 3, Jasmine 2, Muraganda Petroglyphs, Fang-Druid Summoner, Rise from the Wreck).
