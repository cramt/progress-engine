# [devoured]

**Text:** "When this creature enters, draw a card for each creature it devoured." (Skullmulcher), "target player discards a card for each creature it devoured" (Tar Fiend), "you gain 2 life for each creature it devoured" (Marrow Chomper), "equal to twice the number of Goblins it devoured" (Voracious Dragon)

**Tree:** `Post::Devoured(SelfRef)` on the objects counted: the permanents this card sacrificed to its devour ability as it entered

**Status:** settled (b117): CR 702.82b, ""It devoured" means "sacrificed as a result of its devour ability as it entered the battlefield."" On a card's own text "it" is the card, as in [convoked], so the post holds `SelfRef`. Only the words "it devoured": Thromok the Insatiable's "the number of creatures devoured this way" is not this post (unit test). Siblings swept (grep of baseline.snap.unparsed for "devour"): Hellkite Hatchling's "has flying and trample if it devoured a creature" (a condition, no post) and Thromok's "Devour X, where X is …" unread
