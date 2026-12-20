# [championed]

**Text:** "Champion a Faerie" (Mistbind Clique, and every champion card), "When a Faerie is championed with this creature, tap all lands target player controls." (Mistbind Clique)

**Tree:** `Keyword { name: "champion", param: Objects(a Faerie) }`; `When(Championed { what: a Faerie, by: SelfRef })`

**Status:** settled (CR 702.72a–c): champion is a keyword whose parameter is what it may exile; it stands for two linked triggered abilities, "When this permanent enters, sacrifice it unless you exile another [object] you control" and "When this permanent leaves the battlefield, return the exiled card to the battlefield under its owner's control" (CR 702.72a, 702.72b), so the keyword holds them and no tree spells them out. "Another" and "you control" are the keyword's, never the parameter's. `Championed { what, by }` is the event of CR 702.72c: `what` exiled as the direct result of `by`'s champion ability, so it triggers as that enters trigger resolves with the exile, never on a card exiled any other way. The trigger's object is the championed card, in exile by then. Mistbind Clique is tagged `otag:unique-cr-reference` for CR 702.72c, the only card that says "championed"
