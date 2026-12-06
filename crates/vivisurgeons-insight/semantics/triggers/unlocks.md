# [unlocks]

**Text:** "When you unlock this door, …" (28 Room doors), "Eerie — Whenever an enchantment you control enters and whenever you fully unlock a Room, …"

**Tree:** `Event::Unlocks { who, what: Unlocked::ThisDoor }` for the half the ability is printed on; `Unlocked::Fully(objects)` for a full unlock. The Eerie line is the two-event trigger [when-and-whenever] already reads

**Status:** settled: CR 709.5h, a "when you unlock" trigger fires when that half gets its unlocked designation, as the Room enters or after; CR 709.5i, "fully unlocks" is getting the second designation, or both at once
