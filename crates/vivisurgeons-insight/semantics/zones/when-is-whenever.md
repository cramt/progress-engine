# [when-is-whenever]

**Text:** "When this enchantment enters, exile another target nonland permanent" (Oblivion Ring), every printed "When …, …"

**Tree:** `Trigger::When(event)`, the same node as "Whenever …"; rendered "whenever", taking the printed "when" through one named rewrite (`syn::when_is_whenever`)

**Status:** settled (supervisor, 2026-10-17): CR 603.1 writes triggers "[When/Whenever/At] [trigger condition or event], [effect]", CR 603.2 triggers each whenever its event matches, and CR 113.3c names the three words alike; no rule separates a printed "when" from "whenever". The once-only reading of CR 603.7b belongs to delayed triggers, which are `DelayedWhen`/`DelayedWhenever`. A field recording the printed word would be source text in the tree. Moves 0 trees
