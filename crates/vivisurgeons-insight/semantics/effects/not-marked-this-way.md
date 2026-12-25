# [not-marked-this-way]

**Text:** "Put the exiled cards not cast this way on the bottom of your library in a random order" (Collected Conjuring), "Put all revealed cards not cast this way on the bottom of your library" (Treasure Keeper)

**Tree:** `Post::Not(Marked(Cast))`, what "the exiled cards that weren't cast this way" (Chaos Wand) reads. Named rewrite `syn::not_marked_this_way`: "that weren't X this way" -> "not X this way"

**Status:** settled (b73): the participle after the noun is the relative clause with "that weren't" left out, the same words in both orders; Oracle uses both for the same instruction

---

**Text (b128):** "Then put all cards revealed this way that weren't put onto the battlefield into your graveyard." (Genesis Wave, Saheeli's Directive), "… on the bottom of your library in a random order." (Genesis Storm, Knickknack Ouphe)

**Tree:** `Objects { quant: All, filter: { kind: Some(Card), posts: [Marked(Revealed), Not(Marked(PutOntoBattlefield))] } }`, what "that weren't put onto the battlefield this way" reads. Named rewrite `syn::put_this_way_left_out`: "that weren't put onto the battlefield this way" -> "that weren't put onto the battlefield"

**Status:** settled (b128): the "you may put … onto the battlefield" before is the only putting the instruction can mean, so "this way" is understood; Genesis Storm's ruling reads it so: "If you choose not to put the nonland permanent card you reveal onto the battlefield, you'll put it on the bottom of your library with the other cards." A card put onto the battlefield is a new object (CR 400.7) and was revealed all the same, so the `Not` is what keeps it out. Only where the sentence goes on to where the cards go ("into", "on", or the clause's end): near miss in `round_b128::the_cards_revealed_that_werent_put_onto_the_battlefield_are_the_rest`, "that weren't put onto the battlefield from your graveyard" is no mark (fails when what follows is not checked). Unread: Hunting Wilds' "untap all Forests put onto the battlefield this way" reads once `marked_this_way` takes "put onto the battlefield", but its "They become 3/3 green creatures" then renders singular ("it becomes a 3/3"), one more round-trip failure, so it is left out; Warp World ("then does the same for enchantment cards") and Bringer of the Last Gift ("that weren't put there this way") break elsewhere.
