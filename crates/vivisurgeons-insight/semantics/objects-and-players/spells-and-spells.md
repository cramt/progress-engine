# [spells-and-spells]

**Text:** "Kithkin spells and Soldier spells you cast cost {1} less to cast." (Ballyrush Banneret), "Blue spells and red spells you cast …" (Nightscape Familiar), "You may cast Angel spells and Human spells from the top of your library." (Sigarda, Font of Blessings)

**Tree:** one `Objects { quant: Plural, filter: Filter { alts: [[Subtype("kithkin")], [Subtype("soldier")]], kind: Some(Spell), posts: <shared> } }`, as "instant and sorcery spells" is.

**Status:** settled (b95). Each group of spells said with its own noun is one set, a spell of either group, and a spell of both is in it once. Rulings: Ballyrush Banneret, "Spells you cast that have both types cost {1} less to cast, not {2} less"; Nightscape Familiar, "A spell you cast that's blue and red costs {1} less, not {2} less"; Herald of War, an Angel Human costs {1} less for each counter. So it is the alts of one filter, never two statics (Sigarda and Mystic Forge read as two `PlayFrom`s before b95) nor an `or` chain of two spell filters (Mai and Zuko, Renari, Liberator, Gandalf the White, Whirlwing Stormbrood did). Named rewrite `syn::spells_and_spells`: "X spells and Y spells" is "X and Y spells". The arm takes two groups joined by "spells and", and what follows must be spells with no groups of their own; "Kithkin spells and Soldier cards" is refused.
