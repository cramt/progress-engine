# [gendered-pronoun]

**Text:** "he deals damage", "put a +1/+1 counter on him", "he's a 3/4"

**Tree:** `SelfRef`

**Status:** settled: CR 201.5c names a card by its name; Oracle text gives "he" or "she" only to a character card naming itself (every one of the 114 corpus lines does)

---

**Text:** "When ~ dies, put him on the bottom of his owner's library." (The Spot, Living Portal), "~ deals damage equal to her power to that creature" (Storm, Queen of Wakanda), "if he's equipped" (Whiplash, Vengeful Engineer), "~ deals damage to himself" (Sarkhan the Mad)

**Tree:** the pronoun is `SelfRef` (`Granter` inside quotes, as "~" there is): "her power" is `PowerOf(SelfRef)`, "on the bottom of his owner's library" is the move to `OwnersLibraryBottom` (The Spot), "himself" is `Itself`

**Status:** settled (b119): as the entry above, a gendered pronoun is the card naming itself, so it means what "~" means. Many rules spell "it" and "its" alone, so a line that breaks as printed is read again (`read_face`) with `lex::gendered`'s tokens: "him", "he", "she" and an object "her" become `~`, "his" and a possessive "her" (one before a word not in its `AFTER_OBJECT` list) `~'s`, "he's"/"she's" "it's", "himself"/"herself" "itself". Only on a line that names the card (a `~` or the word "this"): Liliana's Defeat's "her controller" is the destroyed planeswalker's, and the line names no card, so it is left alone (near miss in unit test `a_line_that_breaks_reads_its_gendered_pronouns_as_the_card`). A line that reads as printed never takes the second reading, so no tree that parsed moves. Named rewrite: the round trip (`Line::round_trip`) accepts the line through the same tokens. 12 abilities gained. Three places say "it" or "its" of the object the sentence is about instead (b119, 2nd commit, +12): an object "him" or "her" right after "counter on" or "counters on" with no "put" in the six tokens before it, since the rules for counters on a subject say "on it" of the subject ("has a shield counter on him", Captain America, Super-Soldier; "enters with a +1/+1 counter on her", Gallia, Tragic Host); "he", "she", "his", a possessive "her" after an "except" in the same sentence, a copy's exceptions being said of "it" ("except he has hexproof", Oko, the Ringleader; "except her name is ~ and she has this ability", Irma, Part-Time Mutant); and "his" or "her" before "owner" or "controller" ("into her owner's library third from the top", God-Eternal Bontu). Near miss in the same unit test: Irma's "Then put a +1/+1 counter on her" stays the card, not the copied target "it" would bind
