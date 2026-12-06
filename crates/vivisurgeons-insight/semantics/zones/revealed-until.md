# [revealed-until]

**Text:** "target player reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard" (Balustrade Spy, Mirko Vosk, Destroy the Evidence, Consuming Aberration, Undercity Informer)

**Tree:** `Quant::All` with `Post::Marked(Revealed)`, as "all cards revealed this way" reads; rendered so, taking "those cards" through one named rewrite (`syn::revealed_until`)

**Status:** settled: every card revealed, the found card and those before it (Mirko Vosk's ruling: with fewer than four lands, all of that library is revealed and put into the graveyard). Only a bare "those cards" in the same sentence as the reveal (5 corpus trees); Kindred Summons' "Put those cards onto the battlefield, then shuffle the rest" is the found cards and stays `Bound`
