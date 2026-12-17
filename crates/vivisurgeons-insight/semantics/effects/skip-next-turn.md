# [skip-next-turn]

**Text:** "You skip your next turn" (Chronatog, Meditate, Wormfang Manta), "you skip your next two turns" (Eater of Days), "target player skips their next untap step" (Yosei, the Morning Star), "skips their next combat phase" (Stonehorn Dignitary), "you skip your next draw step" (Ivory Gargoyle), "that player skips that turn instead" (Stranglehold)

**Tree:** `Skip { who, what: Skipped::Next { n, of: Occurrence } }`, `Occurrence` one of `Turn`, `UntapStep`, `UpkeepStep`, `DrawStep`, `CombatPhase`; "that turn" is `what: ThatTurn`. b107 made the old one-field form for "that turn" this struct (4 trees, identical after the rename)

**Status:** settled (b107): skipping a turn, step or phase is a replacement effect, and "next" is the next occurrence that isn't skipped already, so two skips skip two (CR 614.10, 614.10a). The possessive is the skipper's: "you skip your", or "their" after another player; "you skip target opponent's next turn" is no such skip and isn't read. Beside the static `SkipStep` ("Skip your draw step"), which skips every one. Unread siblings: Moment of Silence's "skips their next combat phase this turn", "skip your upkeep step if …"
