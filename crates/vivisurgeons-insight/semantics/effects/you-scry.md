# [you-scry]

**Text:** "Then you scry 2" (Overwhelmed Apprentice), "each opponent loses X life and you scry X" (The Scarab God), "you scry 2" (Psychic Impetus)

**Tree:** `Effect::Scry(n)`, the node of the imperative "scry 2"; a named rewrite, `syn::you_scry`

**Status:** settled (b34): CR 701.22a defines scry on "your library", so the imperative "scry N" is the controller's, and "you scry N" names the same player; "Target player scries X" names another and stays `Performed { by, Scry }`. 7 corpus abilities

---

**Text (b128):** "you recruit" (The Queen of Dale), "you investigate" (Innocuous Researcher), "you incubate 2" (Assimilate Essence), "you earthbend 4" (Fatal Fissure), "you surveil 1" (Tell Me What You See)

**Tree:** the imperative's node: `Action { by: None, name, n }` for a keyword action with no node of its own, `Surveil(n)` for surveil; named rewrite `syn::you_act`: "you <action>" -> "<action>"

**Status:** settled (b128): the same reading as scry's, for every keyword action done by the ability's controller: an imperative instruction is the controller's (CR 608.2c), and "you" names that player; CR 701.70a defines recruit as "Draw a card, then discard a card …" with no player but the one who recruits. Only the verb's plain form after "you" ("you recruits" is refused: near miss in `round_b128::you_doing_a_keyword_action_is_the_action`, fails when the form is not checked), and scry and surveil keep their own nodes ("you surveil 1" is `Surveil`, not an `Action` named "surveil"; the renderer says surveil through `syn::you_act` too). Another player stays `Performed`/`ActionOn`. 5 abilities. Unread: Wernog, Rider's Chaplain's "You investigate X times" (the repeat arm takes no "you"); the "Whenever you forage/discover/collect evidence/manifest dread" lines are triggers and break elsewhere.
