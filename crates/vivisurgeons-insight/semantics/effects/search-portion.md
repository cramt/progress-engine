# [search-portion]

**Text:** "If an opponent would search a library, that player searches the top four cards of that library instead." (Aven Mindcensor)

**Tree:** `Static::Replacement { event: Searches { who: AnOpponent, zone: ALibrary }, instead: [SearchesTopCards(N(4))] }`

**Status:** settled (CR 701.23f and its example, the Scryfall rulings): a replacement that swaps searching a zone for searching a portion of it. `SearchesTopCards(n)` holds no player and no zone: the searcher is the event's player and the zone the library it would search, which may be another player's, so "that library" is the event's library and not "that player's library". It is built only as the `instead` of an `Event::Searches` replacement, so no tree can name another searcher or another zone. The search is otherwise as its own instruction says (the same description, the same count, the top `n` fixed for the whole of one search instruction, per the ruling), it still counts as searching that library for any ability that checks or triggers on it, and the shuffle after it is of the whole library. Unique to one card (`otag:unique-cr-reference`), so coverage leaves it out; Chancellor refuses it
