# [you-scry]

**Text:** "Then you scry 2" (Overwhelmed Apprentice), "each opponent loses X life and you scry X" (The Scarab God), "you scry 2" (Psychic Impetus)

**Tree:** `Effect::Scry(n)`, the node of the imperative "scry 2"; a named rewrite, `syn::you_scry`

**Status:** settled (b34): CR 701.22a defines scry on "your library", so the imperative "scry N" is the controller's, and "you scry N" names the same player; "Target player scries X" names another and stays `Performed { by, Scry }`. 7 corpus abilities
