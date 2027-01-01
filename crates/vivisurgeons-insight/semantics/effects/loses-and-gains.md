# [loses-and-gains]

**Text:** "When ~ dies, return her to the battlefield under her owner's control with a +1/+1 counter on her. She loses all abilities and gains haste." (Hellcat, Undying Vigilante)

**Tree:** `[Loses { All abilities }, Modify { pt: None, gains }]`, one subject, one duration, the loss first; after a return to the battlefield the `Loses` is the returned permanent's `IsNow { loses }` ([as-it-enters]) and the `Modify` stays after it.

**Status:** settled (b157). [becomes-loses-gains] without the "becomes": the abilities lost and the keywords gained apply in the order written (CR 613.7a), so what it gains it keeps. CR 611.2e: a permanent an effect puts onto the battlefield that "doesn't have" a characteristic lacks it as it enters, but one that "gains [an ability]" gains it after it is on the battlefield, so Hellcat enters with no abilities and then has haste. The only corpus line at b157. Near miss in `round_b157`: the gain is never folded into the `IsNow`.
