# [legendary-token-name]

**Text:** "create Avacyn, a legendary 8/8 white Angel creature token with flying …" (Battle at the Helvault), "create Primo, the Indivisible, a legendary 0/0 …" (Zimone), "create Voja, Friend to Elves, a legendary 3/3 …"

**Tree:** `CreateNamed { n: N(1), token, name }`, "legendary" first in the token's types; rendered "create a legendary 8/8 white Angel creature token named Avacyn with …", taking the name said first through one named rewrite (`syn::legendary_token_name`)

**Status:** settled: CR 111.4, the effect sets the token's name; a name said before ", a legendary … token" is that name. Only a single legendary token (a token named before a non-legendary one is not this shape). 21 corpus trees
