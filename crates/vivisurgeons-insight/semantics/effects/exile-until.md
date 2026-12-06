# [exile-until]

**Text:** "exile target creature an opponent controls until an opponent becomes the monarch" (Palace Jailer)

**Tree:** `Effect::ExileUntil { what, until: Event::BecomesMonarch(AnOpponent) }`; `ExileUntilLeaves` keeps "until ~ leaves the battlefield"

**Status:** settled: a one-shot exile "until" an event, and the event returns it (CR 610.3); becoming the monarch is the event the designation's "Whenever you become the monarch" triggers read (CR 725.1)
