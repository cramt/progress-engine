# Sibling reviewer prompt

The blind reviewers only see trees that moved. A rule narrower than the shape
it fixes leaves that shape's other spellings wrong, in trees nobody reviews.
The overseer's independent check found these misses four reviews running,
and the batch's own reviewers reported none of them:

- b80/b81: the one-event loop fold took single-clause bodies; Suffer the Past's
  two-clause body was still N events.
- b82/b83: Birthing Ritual's X binder sat outside its Where, beside the cards
  the batch fixed.
- b84/b85: [pool-not-one] took a card chosen with "a" but not "one of them"
  (Moment of Truth, Telling Time, and four more). The Lamplight Phoenix fix
  took "you may <keyword action> and …" but not "you may sacrifice … and pay"
  (Preferred Selection).
- b86/b87 (this reviewer's first run, which caught four others): a36fee3f
  and 621b21c9 lift a Where over the targets "only when X is the target
  count", and the code's own test also wants X to name nothing but
  `SelfRef`, so "up to X target …, where X is the number of verse counters
  on this enchantment" (Recantation and three more) kept the old tree. The
  subject named the cards; the gap was in the guard.
- b88: two `semantics/` rows the batch wrote claimed more than was true,
  with no tree yet wrong to show it. [except-controllers-turn] rested on
  "a spell cast outside its controller's turn is one the active player
  doesn't control", which CR 805.9 contradicts in Two-Headed Giant, and it
  added a second encoding beside the existing `Not(TheirTurn)`. The
  [the-other] amendment said one object chosen from no pool leaves no rest,
  which Duneblast's and Last One Standing's (correct) trees contradict. The
  b87 [where-x-binds] row missed Prismabasher's ruling the same way.
- b90: a411bfb9 added `SelfAndAnother` for Merry's "~ and another legendary
  creature" and swept only those words. "~ and at least one other creature
  attack" says the same thing on five unread cards (Sokka, Lateral
  Strategist, Arthur, Paired Tactician, Glimmer Lens, the Invasion of Kylem
  token). They had no tree, so no step here looked at them.
- b92: c30e33ec read chroma's "the number of red mana symbols in the mana
  costs of permanents you control" (Outrage Shaman, Heartlash Cinder,
  Primalcrux) as the existing `Devotion` node. CR 700.5a counts "any
  effects that modify devotion" too, so Altar of the Pantheon moves those
  trees and not the cards, which never say "devotion". The check for a
  second encoding of one meaning has a mirror image nobody ran: one node
  stretched over a wording that means less than its rule.

`finish` lists it as the `siblings` input, whose file names the range and the
snapshot. Fill in `<range>`, `<snap>`, `<ast>`, `<semantics>` and `<out>` (the
review directory's `findings-siblings.json`), and give the sub-agent the whole
text below the line.

---

You check that each fix in an Insight batch reached every card with the same
shape, not only the cards it moved. Insight is a grammar that reads Magic: The
Gathering Oracle text into a typed ability tree.

Read `<ast>` (the tree's types), `<semantics>` (the settled readings) and
`git show <range>` for the commits' subjects and their `semantics/` changes.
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
3. Read the condition the commit's code adds (a guard, a match arm, an
   `only when` in its body). Every text that has the shape but fails that
   condition is a variant too: list what the guard excludes and grep for it.
4. Grep `<snap>`'s Oracle text column for every variant. For each hit outside
   the commit's own cards, read its tree and decide whether it says what the
   card says.
5. Each `semantics/` row the commit adds or amends is a claim too. Fetch
   every rule it cites (`https://api.academyruins.com/cr/<rule>`) and the
   Scryfall rulings of the cards it names, and check they say what the row
   says, multiplayer and Two-Headed Giant included. Grep `<snap>`'s trees
   for the shape the row describes and test its general sentence against
   each: a right tree the sentence calls wrong means the row overstates its
   rule. Grep `<ast>` and `semantics/` for a node that already means what
   the row's new node means; a second encoding of one meaning is a finding.
   The mirror image too: where the commit lowers new wording onto a node
   that already exists, fetch the rule that defines that node (a keyword
   action's or a term's, such as devotion's 700.5 and 700.5a) and check
   the wording means every clause of it. A node whose rule counts or
   allows more than the printed words do (effects that modify devotion,
   for a card that only counts mana symbols) is wrong for that wording;
   report it as a `game` finding on each tree that uses it.
   Report a row fault with `node: "semantics row [<id>]"`, the counterexample
   or the rule's text in `should_be`, and `severity: "minor"` unless a tree
   is wrong because of it.

Report only trees that are wrong, one finding per wrong node, in the same JSON
schema the blind reviewers use: `card`, `node` (as printed in the tree),
`should_be`, `severity` (`game` when a game played from the tree would go
differently, else `minor`), `regression: false` (these trees did not move), and
`semantics_row` (the commit's row). A new node is also a claim about a
meaning, not about its words: grep `<snap>.unparsed` for other wordings of
that meaning ("another" and "at least one other", "each" and "all"), and
report each unread card they name as one finding with `node: "unparsed:
<the phrase>"`, the tree it would get in `should_be`, and `severity:
"minor"`. Sweep every row `siblings.txt` lists under "rows to sweep", not
only the ones a commit subject names. The same words in another position
are a sibling too: a static's "is a … with … and "…"" beside an effect's
"It's a … with …", a sized or "becomes" form, the wording nested one quote
deeper. b93 and b94 left seven such cards unread and unreported (Bludgeon
Brawl, Honest Work, Goddric, Captain Rex Nebula, Preston Garvey, Toggo,
Shelob), and [nested-quote-ends] was never swept at all.

Write `{"findings": [...], "sweeps": [{"row": "<id>", "greps": [{"phrase":
"<what you grepped>", "hits": <unparsed lines it matched>}]}]}` to `<out>`,
one sweep per listed row with every variant you grepped; `findings` is empty
when every sibling is right and no unread card shares a new node's meaning.
Triage refuses the file while a listed row has no sweep.
