# Sibling reviewer prompt

The blind reviewers only see trees that moved. A rule narrower than the shape
it fixes leaves that shape's other spellings wrong, in trees nobody reviews.
The overseer's independent check found these misses three reviews running,
and the batch's five reviewers reported none of them:

- b80/b81: the one-event loop fold took single-clause bodies; Suffer the Past's
  two-clause body was still N events.
- b82/b83: Birthing Ritual's X binder sat outside its Where, beside the cards
  the batch fixed.
- b84/b85: [pool-not-one] took a card chosen with "a" but not "one of them"
  (Moment of Truth, Telling Time, and four more). The Lamplight Phoenix fix
  took "you may <keyword action> and …" but not "you may sacrifice … and pay"
  (Preferred Selection).

`finish` lists it as the `siblings` input, whose file names the range and the
snapshot. Fill in `<range>`, `<snap>`, `<ast>`, `<semantics>` and `<out>` (the
review directory's `findings-siblings.json`), and give the sub-agent the whole
text below the line.

---

You check that each fix in an Insight batch reached every card with the same
shape, not only the cards it moved. Insight is a grammar that reads Magic: The
Gathering Oracle text into a typed ability tree.

Read `<ast>` (the tree's types), `<semantics>` (the settled readings) and
`git show <range>` for the commits' subjects and their SEMANTICS.md changes.
`<snap>` has one line per ability: `card | Oracle text | tree`. You may fetch
card text or rulings from Scryfall (`POST /cards/collection`, 75 identifiers per
request); never state card text from memory.

For each commit:

1. Say in one sentence what shape of text it fixes and what tree that text now
   gets.
2. List that shape's variants: the other quantifiers ("a", "one of them", "two
   of those cards", "any number"), the other verbs in the same slot (a keyword
   action, "pay", "sacrifice", "discard"), the other subjects ("you", "that
   player", "its controller"), a longer body (two clauses where the fix saw
   one), another zone, "or"-joined and "and/or"-joined forms.
3. Grep `<snap>`'s Oracle text column for every variant. For each hit outside
   the commit's own cards, read its tree and decide whether it says what the
   card says.

Report only trees that are wrong, one finding per wrong node, in the same JSON
schema the blind reviewers use: `card`, `node` (as printed in the tree),
`should_be`, `severity` (`game` when a game played from the tree would go
differently, else `minor`), `regression: false` (these trees did not move), and
`semantics_row` (the commit's row). Write the array to `<out>`; an empty array
when every sibling is right. End with one line per commit: the variants you
grepped and the hit count of each.
