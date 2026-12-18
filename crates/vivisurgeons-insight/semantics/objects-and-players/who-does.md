# [who-does]

**Text:** "Each opponent may create a Treasure token. For each opponent who does, you create a Treasure token." (Tempting Contract; Tempt with Bunnies, Glory, Immortality, Reflections, Vengeance; Noble Heritage's "For each opponent who does")

**Tree:** `Post::WhoDoes` on the players a `ForEach` (or a `CountOf`) ranges over, the mirror of `Post::WhoDoesnt` ("For each opponent who doesn't", Braids, Arisen Nightmare): those of them who did what the `May` before offered.

**Status:** settled (b110): each opponent chooses in turn order whether to take the offer, then the spell checks who did; the post names that set, as `WhoDoesnt` names its complement. Read only where "who does"/"who do" ends its clause (a comma or period follows); near miss in `each_opponent_who_does_took_the_offer`: "each opponent who does not control a creature" is not this. Open (b110, committed knowingly, references not this node): Tempt with Reflections' opponents' copies bind `Bound(1)` inside the second `With`, which is the first token rather than the target creature (the nearest-fit resolver fault in decisions.md, 2026-10-18); Noble Heritage's "protection from that player" stays `Unresolved(Antecedent)` inside its granted ability, which the lint doesn't see.
