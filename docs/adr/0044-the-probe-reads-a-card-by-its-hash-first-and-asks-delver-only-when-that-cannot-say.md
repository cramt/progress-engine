---
status: accepted
---

# The probe reads a card by its hash first, and asks Delver only when that cannot say

Gitaxian Probe scanned with Delver X's engine alone: a neural network in wasm, run on every frame of a live feed at 1920 px, no state carried between frames, across a pool of 16 to 32 threads. It reads card names well, and it heats a phone until it is uncomfortable to hold. Moxfield's scanner, read and run on the probe's fixtures on 2027-01-01, does the same job with no model at all: it finds the card's outline, hashes the whole card, and looks the hash up among every printing's. It named all six fixtures with a wide margin, and once it has found a card, the next frame costs milliseconds.

## Two readers, the cheap one on every frame

- **The hash reader** (`gitaxian-probe-hash`) runs on every frame, in one thread. It finds the outline with a Hough transform on a 320 px copy of the frame. Then it hashes the card flattened out of the frame: the DCT of a 64x64 grey grid, the 16x16 low frequencies, each bit whether a coefficient is above the median. It looks that up by Hamming distance in the index. It keeps the outline, so the next frame of the same card is hashed there without being found again.
- **Delver** runs only on a frame where the hash found something card-shaped but could not name it: too far from every card, or too near two. It runs at most about once a second, and never while the hash still holds the same card. Counting a card at once when both readers name it was planned and dropped: they never read the same frame, so there is never a pair to agree.
- Delver's download waits for the first frame that needs it, so a session of cards the hash reads never fetches it.
- A frame where the hash is unsure and Delver did not read it counts as neither the card nor its absence, so a card flickering between read and unsure is not counted twice. A counted card must also be out of frame for 600 ms, not only two frames, before it counts again, since the hash reads about ten frames a second where Delver read one or two.
- The live scan backs off to a frame every 400 ms after 20 frames in a row with nothing card-shaped, so a phone left looking at the table cools down.

Replacing Delver outright was the other way. It stays because the fixtures are Scryfall's own scans and cannot say how either reader does on a sleeved, glared, foil card under a phone camera. Real photos will say whether it is worth keeping.

## A printing is named only when the frame says which

The hash is of the whole card, frame and set symbol included, so it tells printings apart where their images differ. Where printings share an image closely enough that the frame cannot separate them (a same-art reprint), the answer says so instead of guessing (`Pick`):

- one printing,
- one set with several collector numbers, or
- several sets.

The set of the last card counted narrows it, since a stack being scanned is usually one set. Curator counts an undecided card by name, with the candidate printings in its log row to pick from; a pick swaps the by-name copy for that printing and becomes the remembered set. Delver's pick among same-art printings was catalogue order, which is why the probe's accuracy gate had already moved from exact printing to card name and art.

## The index is ours, built from Scryfall

`probe-index` builds it from Scryfall's default-cards bulk file: every paper printing's `small` image, or each face's for a card with two, hashed through the same code the browser runs. Tokens, emblems and art-series cards are left out. The images are cached, so a rebuild downloads only new printings, and a change to the hash rehashes without downloading. Scryfall's image origin has no rate limit. `small` (146x204) hashes within 4 to 12 bits of `large` for the same card, against 96 or more for another card, so the 1 GB of `small` images is enough where `normal` would be 8 GB.

It is published as a blob in the public `ghcr.io/cramt/delver-x` archive, pinned by `crates/gitaxian-probe/hash/index.json`, and the Curator worker pipes it by digest like Delver's files, so the site never holds it. Nothing rebuilds it yet; a card printed after it was built is left to Delver.

Moxfield's own index is not used or proxied. It is their data, its CORS answers only moxfield.com, and it sends no CORP header, so a cross-origin-isolated page could not load it anyway.

## Measured

See `crates/gitaxian-probe/hash/README.md`, which holds the bench and its numbers.
