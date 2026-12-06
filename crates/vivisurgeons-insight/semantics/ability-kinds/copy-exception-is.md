# [copy-exception-is]

**Text:** "create a token that's a copy of that card, except it's a 4/4 black Zombie", "except it's 1/1", "except it's legendary", "except the token is black", "enter as a copy of any creature, except it's an artifact and it has …"

**Tree:** `Exception::Is { pt, adjs }`: the values the copy has in place of the copied ones; "in addition to its other types" stays `AlsoIs`

**Status:** settled: CR 707.9b, an exception modifies the characteristic as part of copying, and the result is the copy's copiable value. The God-Pharaoh's Gift ruling: the token is a 4/4 black Zombie and no longer has its other colors and creature types; Machine God's Effigy's reminder, "It's not a creature." The exception's subject may be "it", "the token", "the copy", "they", "those creatures" (`syn::copy_is`). The Scarab God, Hour of Eternity, Croaking Counterpart, Quicksilver Gargantuan, Adagia, Penumbra Umbra, Augmenter Pugilist (18 corpus abilities). "and it loses all other card types" after an exception that sets a card type is part of it, not a `Loses` (CR 205.1a: a set card type replaces the others), so the token never enters as a creature (Espers to Magicite, Myrkul)
