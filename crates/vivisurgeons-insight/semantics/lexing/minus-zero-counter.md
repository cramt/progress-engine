# [minus-zero-counter]

**Text:** "Put a -0/-1 counter on this creature: Add {G}." (Wall of Roots), "put a -0/-1 counter on that creature" (Essence Flare, Takklemaggot), "put a -0/-2 counter on it" (Spirit Shackle)

**Tree:** `CounterKind::Pt` keeps the lexer's numbers (a signed zero is `N(0)`), and its kind's name, the `kind` the snapshot prints, gives a signed zero the other part's sign: `"-0/-1"`, never `"+0/-1"`. The renderer says the token the lexer read, so the round trip is unchanged

**Status:** settled (b103, open since b95, two of b102's minors): a counter's kind is its name (CR 122.1: "Counters with the same name or description are interchangeable", so the name is what a counter is), and the name printed is "-0/-1". Oracle gives a zero the other part's sign in every printed modifier: in the baseline snapshot's text, parsed and unparsed, "+0/+N" 214 times and "-0/-N" 21 times, "+N/+0" 1480 and "-N/-0" 177 (`grep -oE` over the text column), and no "+0/-N" or "+N/-0". So the sign is recoverable from the other part and needs no node of its own. 7 trees moved: Essence Flare, Kjeldoran Home Guard, Krovikan Plague, Shield Sphere, Spirit Shackle, Takklemaggot, Wall of Roots. Unit test `a_minus_zero_counter_keeps_its_sign` (near misses "+0/+1" and "+1/+0").
