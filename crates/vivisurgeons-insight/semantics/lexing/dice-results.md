# [dice-results]

**Text:** "roll X six-sided dice. For each odd result, create a 1/1 … token. For each even result, put a +1/+1 counter on this Vehicle." (Clown Car, Attempted Murder)

**Tree:** `Effect::RollDice { n, sides }`, then `Repeat { times: Amount::RolledResults(Parity), then }` per sentence, or the verb's own amount where its one clause has one: `Create { n: RolledResults(Odd) }`, `PutCounters { n: Twice(RolledResults(Even)) }` for "two counters" ([for-each-is-the-amount])

**Status:** settled: an effect names the kind and number of dice (CR 706.1); each die's result is counted once by its parity (CR 706.2); "roll a d20" stays `RollDie(20)`. Amended b81: the tokens for every odd result are created at once, as any count's are (Clown Car, Attempted Murder)
