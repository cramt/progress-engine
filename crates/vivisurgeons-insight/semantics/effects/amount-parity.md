# [amount-parity]

**Text:** "~ can't attack or block unless it has an even number of counters on it. (Zero is even.)", "Then if it has an odd number of counters on it, draw two cards." (Sab-Sunen, Luxa Embodied)

**Tree:** `Condition::AmountParity { n: CountOf(Objects { Plural, Counter(None), [On(<it>)] }), parity: Even | Odd }`, counters of every kind together

**Status:** settled (b123): the count of all counters on the object, whatever their kinds, has that parity, and zero is even (the reminder text; Desecrate Reality's and Void Winnower's "(Zero is even.)" for mana value, `Post::Parity`). A condition, not a `Post::Parity`, because what has the parity is an amount, not an object's stat. Its "Then if" sentence is an `If` over the draw alone. Only "counters" with no kind: "an even number of +1/+1 counters" is refused (near miss in `round_b123::an_even_or_odd_number_of_counters`, failing when the arm takes an optional counter kind). Chancellor lowers no `AmountParity`. Corpus: Sab-Sunen alone
