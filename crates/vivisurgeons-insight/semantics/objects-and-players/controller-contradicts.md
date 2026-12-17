# [controller-contradicts]

**Text:** "Choose target creature you control and target creature you don't control. … the creature you control gets +2/+1 …" (Joust, Blizzard Brawl, Tail Swipe, Longstalk Brawl, Malamet Battle Glyph, Duel for Dominance; Outmuscle's adamant line)

**Tree:** "the creature you control" is bound to the target `Controller(You)`, never to the target `NotControlledBy(You)`, though that one was said nearer

**Status:** settled (b107): a reference's words that name a controller can't mean an object whose words rule that controller out, as two different `Controller` players already couldn't (`compat` in backref.rs). This carries out the supervisor's 2026-10-18 follow-up for Blizzard Brawl (and the b18 list Joust, Tail Swipe, Longstalk Brawl, Duel for Dominance, Malamet Battle Glyph) as a binder reference. "The creature an opponent controls" against "target creature you don't control" is no contradiction and still binds it (near-miss test). Goblin Welder's two artifacts aren't told apart by controller and stay open
