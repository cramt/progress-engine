# [indefinite-own-name]

**Text:** "Target creature can't block this turn and becomes a Coward in addition to its other types" (Coward // Killer), "create a Gingerbrute token" (Ginger, Queen of Sweets)

**Tree:** a card's name, or its short name, right after the article "a" or "an" is not this card: the lexer leaves it as the word it is (`lex::mark_self`), here the creature type Coward and the token's name

**Status:** settled (b73, the b70 overseer finding): CR 201.5c lets a card's text use its name for that one object, and an indefinite article never names one object; "a Coward" is any Coward. It lexed as "becomes a ~", and Ginger's short name ate into "a Gingerbrute". 0 trees moved (both lines still break later: Coward at the shared subject of "can't block … and becomes", Ginger at its reminder text)
