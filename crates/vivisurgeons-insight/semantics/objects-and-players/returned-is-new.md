# [returned-is-new]

**Text:** "When enchanted creature dies, return that card to the battlefield …. Return this card to the battlefield attached to that creature", "If you do, put it onto the battlefield under your control. It's a Warlock …"

**Tree:** after a `Move` of the trigger's object to the battlefield, a reference to it is `Bound`, the permanent the move put there

**Status:** settled: CR 400.7, a card put onto the battlefield is a new object with no relation to the one that triggered the ability, so it is not `Bound`, even said with the event object's words (Gift of Immortality, Lorcan, Nim Deathmantle)
