# Semantics log

What a tree means where the text leaves room. Each grammar round adds the
calls it made here, and a later round follows them instead of guessing again.
A call that the Comprehensive Rules settle cites the rule. An open call says
so, and stays open until someone decides it.

Status: **settled** (follows the CR or a deliberate decision), **open**
(the grammar does something, and nobody has checked it is right).

Each row has an id, such as `[referent-trigger]`, and a row, the code and
a commit cite another by its id. Ids stay when rows are added or moved; a
new row takes a new one.

## Layout

One row per file, `<section>/<id>.md`, opening with `# [<id>]` and then
`**Text:**`, `**Tree:**` and `**Status:**`. Two calls under one id are two
entries in its file, split by `---`.

- One row: `cat semantics/*/<id>.md`.
- The whole log, in section order: `cat semantics/{triggers,ability-kinds,objects-and-players,zones,effects,durations,lexing}/*.md`.
- Search it: `grep -rl '<shape>' semantics/`.

It was one table until batch 87. Batches running at once each added a row
to the same few lines, so their rebases conflicted (b71 parked on it); a row
in its own file only conflicts with an edit to that row. A file name is its
id, so two rows can no longer take one id unseen, as three did in the table.

The sections are the table's old headings: `triggers/`, `ability-kinds/`,
`objects-and-players/`, `zones/`, `effects/`, `durations/` and `lexing/`.
They are rough; search by shape, not by section.
