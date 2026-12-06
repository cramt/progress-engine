# [each-player-creates]

**Text:** "Each player creates a 0/0 green and blue Fractal creature token and puts a number of +1/+1 counters on it equal to the total power of creatures they controlled that were exiled this way"

**Tree:** `ForEach { each player, [Create { who: That }, Performed { by: That, PutCounters { on: Created } }] }`, said back as the card says it (`ast::each_player_creates_said`)

**Status:** settled: each player puts the counters on the token that player created; as two loops, `Bound` to the `Made` tokens was every player's token and each player's total went on all of them (Oversimplify). Only a create by "each player"/"each opponent" followed by that subject's clause about the created token; other continued subjects stay [continued-subject]. The same pass holds "each opponent exiles a card from their hand and may play that card" (Lightstall Inquisitor, b43): `ForEach { opponents, [Performed { by: That, Exile }, May { who: That, Cast }] }`, each opponent playing the card that opponent exiled; the card is bound inside the pass. "May" continues the subject before it as a third-person verb does ([continued-subject]), so the play is not yours, and "Each land played this way" is `Marked(Played)`, the land an earlier "may play" played
