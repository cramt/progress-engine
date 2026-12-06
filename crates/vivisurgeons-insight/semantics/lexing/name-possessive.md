# [name-possessive]

**Text:** "search your library and/or graveyard for a card named Chandra, Flame's Catalyst" (Chandra's Firemaw), "a card named Nissa's Chosen" (Nissa Revane), "a token named Ajani's Pridemate"

**Tree:** `Post::NamedCard("chandra, flame's catalyst")`: the lexer splits "flame's" into a word and a possessive, and a card name takes the possessive back onto its word

**Status:** settled (b58): a possessive inside a name is part of it, so only where a word of the name follows ("named Krosan's." is not read). Always written "'s": the plural "s'" is the same token, and no name after "named" has one yet
