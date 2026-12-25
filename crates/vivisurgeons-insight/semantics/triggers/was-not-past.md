# [was-not-past]

**Text:** "When this creature dies, if it wasn't a Demon, return it …" (Infernal Vessel); "When this creature dies, if it wasn't blocking, draw a card." (Guildsworn Prowler); "If it wasn't attacking, its controller draws a card." (Prophesied End); "if this creature wasn't kicked" (Skizzik, Sphinx of Lost Truths); "If the discarded card wasn't a land card" (Grab the Prize)

**Tree:** `Past(Not(Is { what, filter }))`, the negation of what "if it was a creature" already reads as `Past(Is { .. })`, as the post arm reads "it wasn't put onto the battlefield with this ability" `Past(Not(Is { posts }))`

**Status:** settled (b130): the test is of the object as it was when the event happened (for a creature that died, as it last existed on the battlefield, CR 603.10a), negated. Read in conditions.rs's negated-filter arm ("isn't", "aren't", now "wasn't", "weren't"); the renderer already said `Past(Not(Is))` "weren't", which the round trip takes for "wasn't" by number. Only a filter: "if it wasn't sacrificed" is refused there. 6 corpus abilities gained at b130, 1 tree moved (Grab the Prize's additional cost now binds the discarded card its second line names). Unread: "if it wasn't sacrificed" (an event, not a quality); Kaya, Intangible Slayer and Fang, Roku's Companion now break later, in their copy and "he's" sentences.
