# [spell-copy-except]

**Text:** "Whenever you cast your second spell each turn, copy it, except the copy isn't legendary." (Storm of Saruman), "you may copy it, except the copy is an artifact in addition to its other types" (Tawnos, the Toymaker)

**Tree:** `Copy { what, may_choose_new_targets, except: [IsNot([Supertype("legendary")])] }`, the `Exception`s `CreateCopy` and `EntersAsCopy` hold; every other `Copy` has `except: []`

**Status:** settled (b118): a copy of a spell copies the spell's characteristics (CR 707.10), and an exception a copy effect makes is part of the copy's copiable values (CR 707.9b), as for a copy token. The exception list is read right after the copied object, before "and may choose new targets". Refused: an exception followed by "if" ("except it isn't legendary if the spell is legendary", Double Major), where the condition is the exception's alone and the copy is made either way; reading it as a trailing If over the copy would skip the copy of a nonlegendary spell
