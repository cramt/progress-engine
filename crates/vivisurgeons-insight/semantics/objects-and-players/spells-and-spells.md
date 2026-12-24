# [spells-and-spells]

**Text:** "Kithkin spells and Soldier spells you cast cost {1} less to cast." (Ballyrush Banneret), "Blue spells and red spells you cast …" (Nightscape Familiar), "You may cast Angel spells and Human spells from the top of your library." (Sigarda, Font of Blessings)

**Tree:** one `Objects { quant: Plural, filter: Filter { alts: [[Subtype("kithkin")], [Subtype("soldier")]], kind: Some(Spell), posts: <shared> } }`, as "instant and sorcery spells" is.

**Status:** settled (b95). Each group of spells said with its own noun is one set, a spell of either group, and a spell of both is in it once. Rulings: Ballyrush Banneret, "Spells you cast that have both types cost {1} less to cast, not {2} less"; Nightscape Familiar, "A spell you cast that's blue and red costs {1} less, not {2} less"; Herald of War, an Angel Human costs {1} less for each counter. So it is the alts of one filter, never two statics (Sigarda and Mystic Forge read as two `PlayFrom`s before b95) nor an `or` chain of two spell filters (Mai and Zuko, Renari, Liberator, Gandalf the White, Whirlwing Stormbrood did). Named rewrite `syn::spells_and_spells`: "X spells and Y spells" is "X and Y spells". The arm takes two groups joined by "spells and", and what follows must be spells with no groups of their own; "Kithkin spells and Soldier cards" is refused.

---

**Text:** "Artifact cards and red creature cards in your hand have warp {2}{R}" (Tannuk, Steadfast Second)

**Tree:** `Objects { quant: Plural, filter: Filter { alts: [[Type("artifact")], [Color(Red), Type("creature")]], kind: Some(Card), posts: [In(Hand(You))] } }`, the spells' shape with cards

**Status:** settled (b122): one set of cards of either group, a card of both counted once, as the spells are; the posts said once after the second group are both groups' (CR 611.3a: the static's text indicates the set). The renderer's `syn::spells_and_spells` now takes either noun. Only the same noun twice: "artifact cards and red creature spells" is refused (`round_b122::cards_and_cards`, failing when the noun check is dropped)

---

**Text:** "Choose any number of artifact tokens and/or creature tokens you control with different names" (Battle for Bretagard), "up to two basic land cards and/or Town cards with different names" (Reach the Horizon)

**Tree:** `Filter { alts: [[Type("artifact")], [Type("creature")]], kind: Some(Token), posts: [Controller(You), DifferentNames], or: None }`, the spells' shape with tokens and with "and/or"

**Status:** settled (b123, b122 siblings review): a plural "Xs and/or Ys" of one noun is the same one set as "Xs and Ys" ([kinds-and-or]), and the posts said once after the second group are the set's, so "with different names" restricts every chosen object together. `syn::spells_and_spells` takes "and/or" between the groups as a third spelling, and now takes tokens. Two nouns stay an `or` chain ([kinds-and-or])
