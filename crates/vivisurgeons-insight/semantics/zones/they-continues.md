# [they-continues]

**Text:** "Until end of turn, that creature's controller may play that card and they may spend mana as though it were mana of any color to cast that spell" (Curse of Hospitality), "its controller looks at the top card of that opponent's library and exiles it face down. They may play that card" (Gonti, Night Minister)

**Tree:** in clauses joined by "and", a clause whose subject is a bare "they", or a sentence that begins with "They", after a clause whose subject is an object's controller or owner has that same player, `ControllerOf`/`OwnerOf` again, not `That`, where it is the subject of a "may" (a "they" continuing the controller of a target is already `That`, [continued-subject], and is left so). Named rewrite: the renderer says the player again or "they" (`syn::they_continues`)

**Status:** settled: "they" takes the nearest player said before it, the clause's own subject, as [may-subject] has a "may" inherit its subject. `That` was the player the trigger named (the damaged, enchanted player), so the spell's mana could be spent as any color only by a player who isn't casting it. Gonti's play permission went to the damaged opponent. 2 corpus trees (b28)
