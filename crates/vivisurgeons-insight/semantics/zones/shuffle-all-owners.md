# [shuffle-all-owners]

**Text:** "Shuffle this artifact and your graveyard into their owner's library" (Elixir of Immortality), "Shuffle this creature and target creature with a stun counter on it into their owners' libraries" (Floodpits Drowner), "Shuffle ~ and up to three target cards from a single graveyard into their owners' libraries" (Serene Remembrance)

**Tree:** `ShuffleAllInto { who, what, zones }`: `who` is the player who shuffles, and there is no destination field

**Status:** settled (b123, the b122 siblings review's Elixir finding): each card goes into its own owner's library because no card can go to another player's library (CR 400.3: "If an object would go to any library, graveyard, or hand other than its owner's, it goes to its owner's corresponding zone"). So a stolen Elixir goes to its owner's library under `who: You` as well, and `who` never names a library. A destination field would only repeat CR 400.3. The renderer's `syn::owners_library` spellings are these same words. `ShuffleInto { who, what }` ("shuffle ~ into its owner's library") reads the same way.
