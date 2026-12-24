# [one-of-them]

**Text:** "look at the top two cards of your library. Put one into your hand and the other into your graveyard" (Faerie Snoop), "reveal those cards, put one onto the battlefield tapped and the other into your hand" (Cultivate)

**Tree:** `Quant::N(n)` with `FromAmong(Bound)`, as "one of them" reads; rendered "one of them" and taking the bare "one" through one named rewrite (`syn::one_of_them`)

**Status:** settled: a bare number before "onto", "into" or "on" names the cards just found or looked at, the shorthand for "one of them" (16 corpus trees). A choice's bare number that ends its sentence is the same (settled b56): "Search your library for three cards and reveal them. Target opponent chooses one" (Intuition) chooses one of them; "Target opponent sacrifices one." never sacrifices one of them

**b127:** "look at the top four cards of your library, exile one face down, then put the rest on the bottom of your library in any order" (Clone Shell): a bare number before "face down" is one of the cards looked at, as before "onto"/"into"/"on". Only when a comma comes just before the verb, so in the look's own sentence. Vivien, Champion of the Wilds' "Look at the top three cards of your library. Exile one face down and put the rest on the bottom … For as long as it remains exiled, you may cast it if it's a creature spell" is refused: its "it" binds to the rest through the resolver's `as_rest` (built for "the other", a single object; "the rest" is plural), which would let you cast the cards put on the bottom. Open: teach `as_rest` that "it" is never "the rest", then drop the comma check. +1 ability (Clone Shell). Near miss in `exile_one_face_down_after_a_look_is_one_of_them`: Vivien's sentence gets no `ExileFaceDown` (fails when the comma is not checked).
