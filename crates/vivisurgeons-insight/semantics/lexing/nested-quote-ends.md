# [nested-quote-ends]

**Text:** "It's an Aura enchantment with enchant Forest you control and "Enchanted Forest has '{T}: Add {G}{G}' and '{1}, {T}, Sacrifice this land: Create a tapped 4/4 green Troll Warrior creature token with trample.'"" (Old-Growth Troll)

**Tree:** the inner quoted ability with no period of its own ends at its closing quote, as a top-level one does (`with "{T}: Add {C}" and …`): two `HasAbility` grants on the enchanted Forest inside the IsNow's quoted static.

**Status:** settled (b94). The lexer makes one `Tok::Quote` of both quote marks, so the count of quotes before a token says whether it is inside a quote at the top level only; inside an outer quote an inner closing quote has an even count before it. A quote ends a quoted ability's last sentence when the count before it is odd, or when what follows it is what only follows a closing quote: the end of the text, a period, a comma, another quote, or "and" (an ability never starts with one of those). The rendering of nested quotes is not this row's: Harold and Bob's and Old-Growth Troll's renderings garble them ("\"enchanted forest has\" {T}: …"), an open renderer case.
