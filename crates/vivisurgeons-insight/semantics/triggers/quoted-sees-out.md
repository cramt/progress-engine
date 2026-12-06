# [quoted-sees-out]

**Text:** `It gains "When this token deals combat damage to a player, sacrifice it and return the exiled card to the battlefield tapped."` (Timothar, Baron of Bats), `it has "When this token leaves the battlefield, return the exiled card to its owner's graveyard."` (Hofri Ghostforge)

**Tree:** a reference inside a quoted ability that nothing in the quote fits, and whose words say what was done to it ("the exiled card"), is the object the ability around the quote did that to, said before the quote: a `Bound` over the outer binder, which is in scope there ([binders]); a reference something in the quote fits reads only the quote, as before

**Status:** settled: the token's ability returns the card the trigger that made the token exiled; nothing else was exiled, and the quote alone names no exiled card. Both cards' Oracle text pairs the exile and the token in one resolution. The binder stays the outer ability's (`Let` trigger), so no name crosses the quote. 2 corpus trees (b47); lint unresolved-reference 43 -> 41
