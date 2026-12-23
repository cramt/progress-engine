# [not-begun-extra-turn]

**Text:** "If you control a Whale and haven't begun an extra turn this game, take an extra turn after this one." (H.M.S. Bounty, Unlikely Timeship)

**Tree:** `If { cond: And([Controls(..), Not(DidThisGame(BeginsExtraTurn(You)))]), then: [ExtraTurn { .. }] }`; the same `Not(DidThisGame(BeginsExtraTurn(You)))` for "you haven't begun an extra turn this game" said alone

**Status:** settled: the condition is the event `BeginsExtraTurn`, the one Stranglehold's "would begin an extra turn" replaces, never having happened earlier this game. Bounty's ruling: "If you would begin an extra turn but an effect replaces it (usually by skipping it, such as the effect of Stranglehold's last ability), you didn't begin that extra turn", so an extra turn given or skipped is not one begun (CR 500.7 adds the turn; beginning it is another event). The second "you" is dropped in "you control a Whale and haven't begun": named rewrite `syn::subject_said_once`, read only after an "and" whose first condition starts with the word "you" and only for this phrase; "and hasn't begun" or another player's turn is not read
