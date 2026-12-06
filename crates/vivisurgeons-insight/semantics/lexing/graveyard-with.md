# [graveyard-with]

**Text:** "draw a card for each graveyard with seven or more cards in it" (The Master of Lake-town, Master's Councillors)

**Tree:** the players whose graveyard holds that many: `Objects { kind: Player, posts: [Post::HasAtLeast { n: 7, what: CardsInGraveyard }] }`, rendered "player with seven or more cards in their graveyard" and taking the Oracle phrase through one named rewrite (`syn::graveyard_with`)

**Status:** settled: every player has one graveyard (CR 404.1), so a graveyard is counted by its owner
