# [milled-this-turn]

**Text:** "{T}: Put target land card in a graveyard that was milled this turn onto the battlefield tapped under your control." (Tato Farmer); "… cast a spell from among cards in your graveyard that were milled this turn" (Raul, Trouble Shooter); "Put target creature card in a graveyard that was milled this turn onto the battlefield under your control." (The Master, Transcendent)

**Tree:** `Post::MilledThisTurn` on the card, beside its zone (`In(AGraveyard)`, `In(Graveyard(You))`); never `PutThereThisTurn { from: Some(Library) }`.

**Status:** settled (b157). CR 701.17a: to mill is to put cards from the top of one's library into one's graveyard, and CR 701.17c lets an effect find a milled card in the public zone it moved to. Tato Farmer's and The Master's rulings: a card put into a graveyard from a library "without using the word "mill"" (Rowan's Grim Search) isn't a legal target, so the post is not [put-there-this-turn]'s origin from a library. Said "in" a graveyard, as a `from: Some(_)` origin is. All 3 corpus lines at b157.
