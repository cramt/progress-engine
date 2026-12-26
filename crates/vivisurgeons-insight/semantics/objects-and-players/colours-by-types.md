# [colours-by-types]

**Text:** "Whenever an opponent casts a white or blue instant or sorcery spell, …" (Mindsparker), "~ deals 5 damage to target black or green creature or planeswalker." (Essence Burn), "Each red or green instant or sorcery spell you cast has conspire." (Wort, the Raidmother)

**Tree:** one alternative per colour and type, colour by colour: `alts: [[Color(White), Type("instant")], [Color(White), Type("sorcery")], [Color(Blue), Type("instant")], [Color(Blue), Type("sorcery")]]`. Rendered back as the colours, then the types ("white or blue instant or sorcery").

**Status:** settled (b137): "white or blue" says the spell's colour and "instant or sorcery" its type, so an object qualifies when it has one of the colours and one of the types; a filter's `alts` are an or of ands, so that is the four pairs, the same as "white or black creature" is `[[White, creature], [Black, creature]]` with one type. Only colours before the first "or" (each alternative a colour alone but the last, which is colours and one card type) and one bare card type after the second: "a white or blue instant or Wizard spell" doesn't cross the colours with "Wizard" (near miss in `round_b137::colours_then_types_are_each_colour_with_each_type`, which does when any group is taken after the second "or"). +3 abilities.
