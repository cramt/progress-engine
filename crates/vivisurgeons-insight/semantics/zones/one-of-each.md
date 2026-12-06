# [one-of-each]

**Text:** "If you would create a Clue, Food, or Treasure token, instead create one of each" (Academy Manufactor)

**Tree:** one `Create { n: ThatMany }` of each predefined token the replaced event names (CR 111.10), built by `ast::one_of_each`; rendered "instead create that many Clue tokens, that many Food tokens, and that many Treasure tokens", taking "create one of each" through one named rewrite (`syn::one_of_each`)

**Status:** settled: the Scryfall ruling's own words; the created tokens are the predefined ones, never the replaced token (a Food copy of Carrot Cake makes a plain Food). The one effect that once stood for "one of each" is gone; `Choice::OneOfEach` is a different thing, a pick of one object per filter
