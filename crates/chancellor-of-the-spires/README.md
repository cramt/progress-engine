# Chancellor of the Spires

A rules engine for Magic. It answers **what is each object on the
battlefield right now**, through the layer system (CR 613), with counters,
and it plays the first slices of a game, Commander or two-player
constructed: mulligans, turns, priority, land drops, mana abilities, and
casting and resolving spells, the commander among them, the first
instants' and sorceries' effects and the first triggered abilities, as a
state machine that stops at every decision ([ADR-0043](../../docs/adr/0043-chancellor-plays-a-game-as-a-state-machine-that-stops-at-every-decision.md)).

[docs/research/rules-engine.md](../../docs/research/rules-engine.md) is the
plan, and [ADR-0037](../../docs/adr/0037-chancellor-lowers-insights-trees-into-its-own-effects-and-applies-them-layer-by-layer.md)
the seam:

- The game is a typed Rust state machine. `model::State` is the battlefield
  it will hold: objects with their printed characteristics and timestamps,
  counters, attachments, static abilities, and the continuous effects
  resolved spells left with the set each affects fixed (CR 611.2c).
- A continuous effect is the engine's own `Op`, one per layer, and the
  variant is the layer. `lower::card` reads a card's Oracle text through
  Insight and lowers the tree into these, refusing by name any node it
  has no lowering for. Triggered and activated abilities are carried
  unread, so an effect can still remove them.
- `characteristics(&State)` applies them. Rust walks the layers in CR
  613.1's order and applies one effect at a time (CR 613.8c); before each,
  an ascent program picks which: dependency (CR 613.8a), loops (CR 613.8b)
  and timestamps (CR 613.7). An effect that started keeps its set through
  later layers, even when its ability is removed (CR 613.6).
- It builds for `wasm32-unknown-unknown`, so Meldweb Curator can carry it;
  natively ascent's `par` is on.

## The game

`game::Game::new(decks, seed)` sets up Commander (CR 903.6–903.7): each
commander in the command zone, the rest shuffled by the seed into the
library, 40 life, seven cards, everyone keeping. `Game::start(Setup)` also
sets up a constructed game (20 life, CR 103.4, and no commander) and asks
for mulligans: `Mulligan { player }`, answered `Mulligan(bool)`, in turn
order, then `Bottom { player, count, hand }` for each player who took one,
as the London mulligan has it (CR 103.5, 103.5c).

A card can be **hidden**: in a library or a hand, with no one having said
what it is, as a replayed log's draws are (below). Its text, cost and
what the engine runs of it exist only on a known card, so a hidden card
can't be played, cast or discarded or have a characteristic read, and
`Game::card` is `None` for it; it can only be cast face down, a 2/2 that
is the same whatever its card (CR 708.2a), and is then named only as a
card with morph. `Game::reveal` names it once, which is
sound because nothing in the game could have told the difference before.
A hidden card that reaches a graveyard (Strategic Planning's two, a
countered face-down spell) is one everyone saw (CR 404.2) and the game
didn't, and the game refuses to go on with one there: it could be a card
whose ability works there (CR 113.6b). Unless its caller presumes it has
none (`Game::presume_graveyard_inert`), as the replay does; then the game
records each card it took so (`Game::presumed`), refuses naming one later
as a card that may have such an ability, and still refuses what reads a
graveyard's cards by what they are while one is hidden: a count of them
by name or type, a target there when it sees none.
A deck's `hidden` count is how many it brings; a deck file's cards are all
known, so a goldfish never has one. `deck::read` makes a
player's cards from a `.deck.toml` and the card index (`decks/index.jsonl`),
`deck::card` one card by name. The engine then runs until a player has to
choose and returns a `Decision`, and `game.step(Answer)` takes an answer
among the legal ones, refuses any other with the game unchanged, and runs
on. Turn-based and state-based actions are never decisions.

- `OpeningHand { player, cards }`: once the mulligans are done, the
  starting player first, a player whose opening hand has a card that
  lets them "begin the game with it on the battlefield" puts any of
  those there (CR 103.6, 103.6a), answered `Begin`.
- `Priority { player, actions }`: pass, play a land, `Cast(card)` from
  hand or a commander from the command zone, `PlayBack(card)` and
  `CastBack(card)`, a card's other face (below), `CastFaceDown(card)` and
  `TurnFaceUp(permanent)` (below), activate a mana ability
  (`Mana(ManaActivation { source, ability, adds })`, one action for each
  mana its text lets it add), or activate another activated ability
  (`Activate(Activation { source, ability })`), whose costs the engine
  pays as it goes on the stack.
- `PayOrEnterTapped { player, card, life }`: a shock land's "As this land
  enters, you may pay 2 life. If you don't, it enters tapped", asked
  before it enters (CR 614.1c, 614.12a) and only of a player with the life
  to pay (CR 119.4), answered `PayLife(bool)`.
- `RevealOrEnterTapped { player, card, legal, unsure }`: Fortified
  Village's "As this land enters, you may reveal a Forest or Plains card
  from your hand. If you don't, this land enters tapped", asked before it
  enters (CR 614.1c, 614.12a), answered `Pick`: a card of `legal`, which
  stays in the hand (CR 701.20b), or `None` to have it enter tapped.
  `unsure` counts the hidden cards in hand. Only basic land types are
  read: "an Elf card" could be a changeling's (CR 702.73a) and is
  refused by name, as is a hand holding a card whose type line the engine
  can't read.
- `DiscardToEnter { player, card, legal, unsure }`: Mox Diamond's "If
  this artifact would enter, you may discard a land card instead",
  answered `Pick`: it enters for the card discarded, and goes to its
  owner's graveyard for `None` (CR 614.1a).
- `EnterAsCopy { player, card, of, may }`: Vesuva's "You may have this
  land enter tapped as a copy of any land on the battlefield", asked
  before it enters and before anything else of how it enters is read,
  since that is read from the copy (CR 707.5, 614.12a, 616.1), answered
  `Copy` with one of `of`, or `None` to enter as itself when `may`.
- `Kicker { player, card, cost }`: a spell with kicker is being cast,
  and its caster announces whether they pay `cost` more (CR 601.2b,
  702.33a), before its targets, answered `Kick(bool)`.
- `Targets { player, card, slots }`: each target slot's legal targets,
  asked as a spell is cast, before its cost (CR 601.2c), and as a
  triggered ability is put on the stack (CR 603.3d), answered
  `Targets(Vec<Target>)`, a player or a permanent per slot.
- `Order { player, triggers }`: a player's triggered abilities that
  triggered together, put on the stack in the order they choose (CR
  603.3b), answered `Order` with a permutation.
- `ChooseFromHand { player, whose, hand, legal, unsure }`: Thoughtseize's
  "You choose a nonland card from it", answered `Pick`; `None` only when
  no card can match, none hidden and none the engine can't read
  (CR 701.20a).
- `Scry { player, cards }`: answered `Scry { top, bottom }` (CR 701.22a).
- `May { player, card }`: an instruction that says "you may", asked as
  it is reached (CR 608.2d; a triggered ability's as it resolves, CR
  603.5), answered `May(bool)`.
- `Reveal { player, cards }`: hidden cards of a library are revealed
  (CR 701.20a), and what each is must be said, answered `Reveal` with a
  card for each. A deck file's cards are known, so only a replay is asked.
- `ChooseAmong { player, cards, n }`: Impulse's "put one of them into
  your hand", answered `Choose`; `Arrange { player, cards, top }`: put
  cards back on top or bottom in any order (CR 401.4), answered `Arrange`,
  the first topmost.
- `PutFromHand { player, hand, legal, unsure }`: Goblin Lackey's "put a
  Goblin permanent card from your hand onto the battlefield", answered
  `Pick`, `None` only when no card can match.
- `Search { player, filter, known, hidden }`: a resolving ability searches
  the player's library (CR 701.23a), answered `Find(Found)`: `Nothing`
  (CR 701.23b), a known card, or `Hidden(card, text)`, a hidden card of
  the library named as it is found. Either must match the filter, a
  card's own types and supertypes ("a Mountain or Forest card", "a basic
  land card"), or the answer is illegal.
- `Pay { player, spell, owed, actions }`: the spell is on the stack and
  its total cost determined (CR 601.2a–f). The answers are `Payment::Mana`
  (a mana ability, CR 601.2g), `Payment::Spend(mana)`, offered for every
  amount of the pool that pays `owed` exactly (CR 601.2h; which mana paid
  which symbol changes nothing modelled), and `Payment::Cancel`, which
  puts the game back as it was before the cast, mana abilities included
  (CR 734.1). A cost no pool pays offers only `Cancel`.
- `Attackers { player, can, defenders }`: the active player declares
  attackers (CR 508.1), answered `Attack` with each attacker and the
  player it attacks, none for no attack; asked only when a creature can
  attack: untapped, under its controller's control since their turn
  began or with haste (CR 302.6), and without defender (CR 702.3b).
- `Blockers { player, can, attackers }`: each defending player declares
  blockers (CR 509.1), answered `Block` with each blocker and the
  attacker it blocks, legal when a creature with flying is blocked only
  by flying or reach and one with menace by two or more (CR 702.9b,
  702.111b).
- `Assign { player, source, power, to, lethal }`: a creature blocked by
  two or more, or with trample, divides its combat damage (CR 510.1c,
  702.19b), answered `Assign` with an amount for each.
- `Discard { player, count, hand }` in cleanup (CR 514.1) or as an
  instruction says (CR 701.9a),
  `ReturnCommander { player, card }` (CR 903.9a, answered
  `CommandZone(bool)`), `LegendRule { player, among }` (CR 704.5j,
  answered `Keep(id)`), and `Over`.

A card can have **two faces** (`deck::Oracle::TwoFaces`): a modal
double-faced card (CR 712.3), a transforming one (CR 712.2) or an
adventurer card (CR 716.1). Each face
is read through Insight as a card of its own, its own name, cost, type
line and text, and which is up is the card's state in the game, a
`deck::Side` that only a card with two faces has (the game's `Face::Two`): its
front in every zone but the stack and the battlefield, where it has only
the front's characteristics (CR 712.6a, 716.4), and the face cast or
played on them (CR 712.6e, 716.3b), turned back to the front as it
leaves. The layers then read the face up like any card. A modal card is
played as a land by its land face (`PlayBack`, CR 712.9) or cast by
either face, only that face evaluated (`CastBack`, CR 712.8b–c). An
adventurer card is cast as its Adventure (`CastBack`, CR 716.3), with
only the Adventure's characteristics on the stack (CR 716.3a–b); as it
resolves it is exiled, and its caster may then cast the creature from
exile, though not as an Adventure again (CR 716.3d); countered, or with
its targets gone, it goes to the graveyard as any spell does. A
transforming card is cast and put onto the battlefield front face up
(CR 712.8, 712.11) and turns over only as an instruction transforms it:
"transform this creature", the same permanent with its other face's
characteristics and a new timestamp, its back face's mana value its
front's (CR 701.27a, 712.6d, 712.15, 613.7g), and what waits for it to
transform into a face triggers (CR 701.27f). An ability names the face
it is printed on, so one on the stack when its permanent transforms is
still its own, and its "transform" does nothing then (CR 701.27g); one
whose back face the engine can't run is refused whole. Delver of
Secrets's "look at the top card … You may reveal that card. If an
instant or sorcery card is revealed this way" reveals the card looked at,
naming it if it is hidden (CR 701.20a), and reads it. A card of another
layout with more than one face (split, flip, prepare …) is refused by
name, "a multi-faced card (split)", and `Side` grows a case where a
layout needs one. The card index keeps a
face's own text only for a card with more than one
(`chip_scryfall::index::Face::oracle`), so an index built before it
plays none of them.

A permanent can be a **copy** (CR 707): its copiable values are then
another object's, the text the game runs of it and the name a line calls
it by, in place of its card's face (`Game::card`). They are layer 1 (CR
613.2a): the layers start every object from its copiable values
(`model::Object::printed`), written as a copy effect begins, the latest
being the one that shows. A permanent entering as a copy is one from the
start (CR 707.5), so the copied text's own "enters tapped", choices and
enters triggers apply (Vesuva as Glimmerpost gains the life), and it is
its own card again in any other zone (CR 400.7). One that becomes a copy
where it is stays the same permanent, nothing entering, its timestamp,
counters and the effects on it kept (CR 707.4): Thespian's Stage's "This
land becomes a copy of target land, except it has this ability", whose
exception adds the ability's own line to the copied rules text (CR
707.9a). Copiable values are kept for the game (`Printed::Copy`), so an
ability of them on the stack is still the copy's once its permanent has
left (CR 113.7a), as one of a face is the face's when it transforms. A
face-down permanent is never copied, a copy effect that ends (Cytoshape's
"until end of turn") isn't lowered, and an exception other than "it has
this ability" is refused by name ("a copy except AlsoIs", Glasspool
Mimic's Shapeshifter Rogue): each is one more case of the same copy.

Covered: every step of the turn with priority, all players passing with
the stack empty ending the step (CR 117.4, 500.2) and with it non-empty
resolving the top (CR 405.5, 608.1), after which the active player gets
priority (CR 117.3b); the turn as a structure effects add to, not a
fixed sequence (`game::plan`): extra turns directly after this one, the
most recently created taken first and the turn order resuming after
them (CR 500.7: Time Warp, Temporal Manipulation, Capture of Jingzhou,
Walk the Aeons, Karn's Temporal Sundering), phases added directly after
this phase or this main phase, each main phase after the first a
postcombat one and "second main phase" counted (CR 500.8, 505.1a,
505.1b: Seize the Day, Relentless Assault, Aggravated Assault), none
outside a main phase for "after this main phase", as their rulings say,
with
"creatures that attacked this turn" those declared as attackers in any
of its combats (CR 508.1a, 508.4), a step added after a phase in a phase of its
own whose other steps are skipped (CR 500.10, Obeka's, which Insight
doesn't read yet), and each "skip your next" turn, untap, upkeep or draw
step or combat phase spent on that player's next occurrence not skipped
already (CR 500.11, 614.10, 614.10a: Meditate, Fatigue, Blinding Angel),
the game refusing by name a step two skip effects apply to, its
player's choice (CR 616.1e),
a player who has left beginning no turn, extra or not (CR 800.4k); untap
(CR 502.3); the starting player skipping their
first draw in a two-player game and no one in a larger one (CR 103.8a,
103.8c); one land a turn, only in your main phase with priority and the
stack empty, and another for each "You may play an additional land on
each of your turns" its player controls (CR 305.1–305.2a: Exploration); casting (CR 601.2) at sorcery speed, or any
time you have priority for an instant or a card with flash (CR 117.1a);
morph: a card cast face down from hand for {3} at sorcery speed, a 2/2
creature spell and permanent with no name, text, subtypes, colour or
mana cost, which is what cost changes, targets and triggers on spells see
(CR 702.37c, 708.2a, 708.4), and which enters with nothing of its own
applying (CR 708.3); turned face up as a special action any time its
controller has priority by paying its morph cost, without the stack,
the same object with its card's characteristics and a new timestamp, its
controller getting priority again (CR 702.37e, 116.2b, 116.3, 708.8,
613.7f); a card whose text the engine can't run is still cast face down,
and only turning it face up is refused;
mana costs of generic, coloured, colourless and hybrid symbols (CR 107.4,
202.1a); commander tax (CR 903.8); kicker's mana added to the cost before
cost changes (CR 601.2f, 702.33a), and "if this spell was kicked", alone
or as the "instead" that replaces the instruction before it, Burst
Lightning's "it deals 4 damage instead" dealt to the target that
instruction chose (CR 702.33d); a static's generic cost change for
spells a filter matches, cast by anyone, its controller or their
opponents (Thalia's "Noncreature spells cost {1} more", Goblin
Warchief's "Goblin spells you cast cost {1} less"), for each permanent a
filter matches and only during its controller's turn (Temur
Battlecrier's), increases added and
reductions taken from the generic component alone, never below {0} (CR
601.2f, 118.7a); a permanent spell entering under its
caster's control (CR 608.3a) and an instant or sorcery going to the
graveyard (CR 608.2n); an Aura spell targeting what its enchant ability
says, a permanent ("Enchant land", "enchant creature you control", CR
303.4a, 702.5a), entering attached to it as it resolves and not resolving
if it has become illegal (CR 608.3b–c), its "enchanted land" the
permanent it is attached to; mana abilities that tap, pay life (CR 119.4) and
deal their controller damage, as painlands do (CR 120.3a), pay mana
from the pool, as filter lands and Signets do (CR 605.3a), put a counter
on their source or take one off it (Wall of Roots's -0/-1, Gemstone
Mine's mining counter, sacrificed when none are left, CR 602.2b, 118.3), sacrifice their
source or a permanent a filter matches (Lotus Petal, Skirk Prospector's
"Sacrifice a Goblin", CR 701.21a), or are
limited by "Activate only if you control a creature with power 4 or
greater" (CR 602.5) or to once each turn (CR 602.5b), adding fixed
mana, a choice of it, any colour, a colour of the commander's identity
(CR 903.4), or mana for each permanent a filter matches, counted as it is
activated (Gaea's Cradle, CR 608.2h), without the stack (CR 605.3b),
with what the triggered mana abilities a permanent tapped for mana
triggers add, at once and to its controller (Wild Growth's "Whenever
enchanted land is tapped for mana, its controller adds an additional
{G}", CR 106.12a, 605.1b, 605.4a), a
creature's only once it has been yours since your turn began (CR 302.6)
or has haste; other activated abilities any time you have priority (CR
117.1b), or only once each turn or if an opponent lost life this turn
(CR 602.5, 602.5b: Hired Claw), costing a tap, life, sacrificing their source and mana, paid
as a spell's is (CR 602.2, 602.2b, 701.21a), or cards: a discard of a
card a filter matches (Survival of the Fittest's "Discard a creature
card", CR 701.9a) or cards exiled from their activator's graveyard
(Grim Lavamancer's "Exile two cards from your graveyard"), chosen as the
cost is paid after the targets, before the mana (CR 601.2h), and
offered only with as many cards to take, or counters removed from their
source (Triskelion's "Remove a +1/+1 counter from this creature",
Khalni Heart Expedition's three quest counters), taken off as it is
activated and offered only while it has as many (CR 602.2b, 118.3), or once only
for less the turn their permanent entered (power-up, CR 702.193a,
702.193b: Quicksilver's {4}{R} less its {R}),
their targets chosen as
they are activated (Mogg Fanatic, Wasteland, Rishadan Port's "Tap target
land", CR 701.26a), "becomes a 2/2 Assembly-Worker artifact creature
until end of turn. It's still a land", which keeps every type it had (CR
205.1b), on the stack and resolving independently of their source (CR
113.7a), with the instructions a spell's are lowered into, among them
the fetchlands' effects, and Aether Vial's, which counts its
charge counters as it resolves, as the Vial last existed if it has left
(CR 608.2h); instants' and sorceries'
instructions in order (CR 608.2c), going to the graveyard after (CR
608.2n), each acting on one object or on each permanent a filter
matches as it is followed ("put a +1/+1 counter on each other Human you
control", "destroy all creatures", "2 damage to each creature", dealt at
once): draw, discard, a hand revealed and a card chosen from it to
discard, the top cards of a library revealed or looked at and bound for
the instructions after them (Insight's `With`, a slot per binder): put
into a hand, those of them a filter matches ("all Goblin cards revealed
this way", Goblin Ringleader) and the rest, one chosen among them, put back on top or the bottom in
any order, "if it's a land card" and "its mana value", destroy (CR
701.8a), exile (CR 701.13a), return to its owner's hand, sacrifice
(CR 701.21a), counters put on, a keyword counter giving its keyword
(Quicksilver's "a double strike counter", CR 122.1b, 613.1f) in layer 6
in the order of its kind's last counter put on, so one put on after an
effect removing all abilities still gives it (CR 613.7c), counter
target spell (CR 701.6a; a spell is never its own
target, CR 115.5) or target activated or triggered ability, an object on
the stack of its own (CR 113.1c; never a mana ability, which doesn't go
on the stack, CR 605.3b), which only leaves the stack (Stifle), and "its controller" and "its power" of a permanent
gone, as it last existed (CR 608.2h), a search of the searching player's own
library for a card a filter matches, bound for what follows (CR 701.23a,
701.23b: it may find nothing), only a card the engine runs if it is put
onto the battlefield, then put onto the battlefield (tapped, under the
searcher's control), into a hand or on top, and a shuffle of any
player's library (CR 701.24a), a "may" being anyone's (Path to Exile's
is its target's controller's), creating a token whose text the
instruction gives, its creator its owner and controller, named for its
subtypes (CR 111.1–111.4), a card refused if a token it makes can't run, gain and lose life, 1 life
"for each Locus on the battlefield" counted as it resolves (Glimmerpost,
CR 608.2h), damage to any target, a player, a player or
planeswalker or a creature (CR 120.3, lethal damage and deathtouch as
state-based actions, CR 704.5g–h, removed in cleanup, CR 514.2, with
lifelink, CR 702.15b), scry and +1/+1, other power and toughness
(CR 122.1a) or named counters, mana added to the pool (Dark
Ritual, CR 106.3), life "for each land card discarded this way", of
the cards the discard bound (Gerrard's Verdict), damage "where X is the number of Goblins on the
battlefield", counted as it is dealt (CR 608.2h), "can't be regenerated", which restricts nothing
while no regeneration lowers (CR 701.19a–c), a card name chosen, of a
real card with the characteristics asked (Cabal Therapy's "a nonland
card name", CR 201.4a), a hand revealed, its hidden cards named (CR
701.20a), "discards all cards with that name" (CR 701.9a), "counter target
spell unless its controller pays {3}" and echo's "sacrifice it unless
you pay" (CR 118.12a, 702.30a: Mana Leak, Goblin Patrol), the payer
activating mana abilities first or declining, an "unless" paid by
discarding a card (Masticore, Solitary Confinement, CR 701.9a) or by
sacrificing any number of creatures with total power 12 or greater
(Phyrexian Dreadnought, itself among them, CR 701.21a), and "then if
you control four or more lands", "that land" being the permanent a card
found became (Fabled Passage); their targets
chosen as they are cast, and checked again as they resolve, an illegal
one left alone and a spell with every target illegal not resolving (CR
608.2b); triggered abilities that trigger when a permanent a filter
matches enters, itself or "another Human you control" (CR 603.6a), put on
the stack the next time a player would receive priority, the active
player's first, each player's in the order they choose (CR 603.3b),
with their targets, removed if a target slot has no legal choice (CR
603.3d), and resolving independently of their source (CR 113.7a), on a
permanent entering, a creature attacking (CR 508.3a), a player, its
controller or an opponent casting a spell a filter matches, "that
player" its caster (CR 601.2i: Eidolon of the Great Revel, Warmth), a
player, you or an opponent drawing a card, "that player" the one who
drew (CR 121.2: Razorkin Needlehead), its owner cycling the card, from
the graveyard it went to (Gempalm Incinerator, CR 702.29a), a permanent being dealt damage, with the
amount for "that much" (CR 120.3; combat damage dealt at once is one
event, CR 510.2), a permanent dealing damage, or combat damage, to a
player, a creature dying, its own "when this creature dies" looking back
at it as it last existed (CR 700.4, 603.6c, 603.10a), a permanent
dealing damage to anything, with all it dealt at once for "that much"
(Exalted Angel, CR 120.3, 510.2), a permanent turned face up (Nantuko
Vigilante, CR 702.37e), its controller
attacking with one or more creatures a filter matches (Hired Claw's
Lizards, CR 508.3a), and the beginning
of an upkeep, draw step or end step, yours,
each or an opponent's (CR 503.1a, 504.2, 513.1a), and a delayed trigger
an instruction creates, "Draw a card at the beginning of the next turn's
upkeep", triggering once (CR 603.7a–c: Portent), or "Sacrifice them at
the beginning of the next end step", this turn's if it hasn't begun,
naming the tokens the instruction before it made as those objects (CR
513.2, 603.7c: Devastating Onslaught), an "intervening if"
that counts what its controller controls, checked as it triggers and as
it resolves, "other" than the object its event names when it says so
(Valakut's "if you control at least five other Mountains", CR 603.4), or
echo's "if this permanent came under your control since the beginning of
your last upkeep" (CR 702.30a),
with exalted, prowess, training and echo written
out as the triggers they are (CR 702.83a, 702.108a, 702.149a, 702.30a) and "until end of
turn" effects ending in cleanup (CR 514.2); combat: attackers tapping
unless they have vigilance (CR 508.1f), blockers, the declare blockers
and combat damage steps skipped with no attackers (CR 508.8), a
first-strike damage step for first and double strike (CR 510.4),
combat damage assigned and dealt at once (CR 510.1–510.2), to the player
an unblocked creature attacks or the creatures blocking and blocked,
deathtouch and lifelink as for any damage; a basic land
type's intrinsic mana ability (CR 305.6), which the layers grant after
layer 4, so Yavimaya's Forests tap for {G}, Blood Moon's Mountains for {R}
alone (CR 305.7), and a land that loses all abilities for nothing; "enters
tapped", "unless you control" or "if you control" a number of permanents
a filter, or any of its alternatives, matches ("two or fewer other lands",
"two or more basic lands", "a Mountain or a Plains"), not counting the
land itself, a shock land's life or tapped, and entering with counters
(Gemstone Mine, CR 614.1c, 122.6), all read off the
permanent as it would enter (CR 614.12); mana pools emptying as each step ends (CR 500.5);
a player with hexproof (Leyline of Sanctity's "You have hexproof") never
a legal target of an opponent's spell or ability (CR 702.11c, 115.4),
and one with shroud never anyone's (CR 702.18a); a player's draw step
skipped while a permanent of theirs says so as it would begin (CR
614.10), and all damage that would be dealt to them prevented, a pain
land's too (CR 615.1a: Solitary Confinement);
shroud, and hexproof against an opponent's (CR 702.18a, 702.11b), never
a legal target; indestructible, never destroyed by an instruction or
lethal damage (CR 702.12b); shadow, blocking and blocked only with
shadow (CR 702.28b);
protection from a colour, from multicolored or from everything: never a
legal target of a spell or ability from a source with the quality, never
blocked by a creature with it, and its damage prevented (CR 702.16b,
702.16e–f, 702.16j), never enchanted by an Aura with it (CR 702.16c),
an Equipment never attaching yet;
state-based actions whenever a player would get priority (CR 704.3) for a
token in a zone other than the battlefield ceasing to exist (CR 704.5d,
111.7), 0
life, drawing from an empty library, toughness 0 or less and the legend
rule (CR 704.5a–b, 704.5f, 704.5j), an Aura attached to nothing, to
itself or to what it can't enchant going to its owner's graveyard (CR
704.5m, 303.4c–d), and a commander's return to the
command zone (CR 903.9a); a loser leaving the game with what they own and
a multiplayer game going on without them (CR 800.4a).

A card the game can't run is refused by name when played or cast rather
than run without what it can't do: an instruction with no lowering, named
by its node (`Effect::Destroy`, `Effect::May(Move)`), a triggered ability
on any other event (`Trigger::When(Event::DealsDamageTo)`,
`Trigger::At(Step::Upkeep)`), a reference the ability's binders don't
resolve to a target or its source, a static that isn't
"enters tapped", a mana ability with a cost or effect beyond those above,
`{X}`, Phyrexian or snow mana, a planeswalker or battle (their counters),
an Aura enchanting a player (CR 702.5d) or with two enchant abilities, a
triggered mana ability other than one adding fixed mana to the
controller of a permanent tapped for mana, and a keyword other than
flash, cycling, transmute, enchant, flashback, suspend (one whose cost
is more than mana is refused), kicker (a kicker whose cost is more than mana is carried and
never paid; two kickers are refused), morph (a morph cost that isn't
mana is carried and never paid; megamorph is refused), partner, exalted, prowess, training and the layers' own (flying, reach,
menace, first and double strike, defender, haste, vigilance, trample,
deathtouch, lifelink, shroud, hexproof, indestructible, shadow, and
protection from a colour, from multicolored or from everything); cycling
for mana is activated from its owner's hand, discarding it to draw a card
(CR 702.29a), and landcycling and transmute are carried, never
offered. A card is cast for an alternative cost (CR 118.9) rather than
its mana cost from the zone that cost allows: Fireblast's "sacrifice two
Mountains rather than pay this spell's mana cost" from a hand, and
flashback from a graveyard, only an instant or sorcery (CR 702.34a),
the alternative's mana, `{0}` when it has none, changed by cost changes
like any (CR 118.9d), the rest of it (life, sacrificing permanents a
filter matches) paid after the mana (CR 601.2h), offered only when it
can be, and a spell cast for flashback exiled whenever it would leave the
stack; one whose cost isn't mana, life or a sacrifice is carried, never
offered. A card whose own ability lets it be cast from its owner's
graveyard (CR 601.3, 113.6f: Gravecrawler's "as long as you control a
Zombie") is offered there for its mana cost as its type allows, the
condition counted over the permanents its owner controls by what each
is; one relative to anything else is refused. Suspend is a special action whenever the card could begin to
be cast from hand, a card with no mana cost too (Lotus Bloom, Ancestral
Vision): its cost paid, it is exiled with its time counters without the
stack (CR 702.62a, 116.2f); at its owner's upkeep its trigger removes
one, and when the last is removed its other trigger lets its owner cast
it without paying its mana cost, its targets chosen then, a creature
cast this way having haste while it stays on the battlefield. A
non-mana activated ability
the engine can't run (a limit, another cost, another effect) is
carried and never offered, so the card plays and the ability doesn't.

**59 of Loam's 90 distinct cards are played or cast and resolved, 50 of
them with every ability running** (the basics, Birds of Paradise, Elvish
Mystic, Command Tower, Karplusan Forest, Yavimaya, Cradle of Growth, the
fetchlands Misty Rainforest, Prismatic Vista, Scalding Tarn and Wooded
Foothills, the shock lands Breeding Pool, Steam Vents and Stomping
Ground, Nature's Lore, since a search is an instruction like any other,
Fiery Islet and Waterlogged Grove, since an activated ability can cost
mana: "{1}, {T}, Sacrifice this land: Draw a card", and the six more
since cycling runs: Coastal Peak, Desert of the Fervent, Forgotten Cave,
Ketria Triome, Lonely Sandbar and Sheltered Thicket, Deep Analysis,
whose flashback runs, and Lotus Cobra, whose landfall adds mana of a
colour chosen, and Cultivate, Kodama's Reach and Flare of Cultivation,
since a search can find up to two, measured 2026-11-04, and Trade Routes,
since an activated ability can cost a discard, 30 of them from
2026-11-12, and Izzet Charm, since a modal spell's mode is chosen, 31
from 2026-11-22, and Desperate Ravings, since a discard can be at
random, 32 the same day, and Squee, Goblin Nabob, since an ability can
work from a graveyard, 33, and Frantic Search, since "untap up to three
lands" is chosen as it resolves, 34, and Cephalid Coliseum, since an
activated ability can be limited to threshold, 35, 2026-11-24, and
Ramunap Ruins, since damage can be dealt to each opponent, 36,
2026-11-28, and Izzet Boilerworks and Simic Growth Chamber, since "return
a land you control to its owner's hand" is chosen as it resolves, 38,
2026-12-03, and Argoth, Sanctum of Nature, since a player can mill
("Create a 2/2 green Bear creature token, then mill three cards."), 39,
2026-12-07, and Spellseeker, since a search can describe a card by its
mana value ("an instant or sorcery card with mana value 2 or less"), 40,
2026-12-09, and Blast Zone, since an instruction's "each nonland
permanent" is the battlefield's, 41, 2026-12-11, and Exotic Orchard,
since mana can be of a type another land could produce, 42,
2026-12-19, and Malevolent Rumble, since a token can have a quoted
ability ("Create a 0/1 colorless Eldrazi Spawn creature token with
"Sacrifice this token: Add {C}.""), 43, 2026-12-20, and Aftermath
Analyst, its activated ability carried until then, since every card a
filter matches in a graveyard can be returned to the battlefield
("Return all land cards from your graveyard to the battlefield
tapped."), 44, 2026-12-21), and Glint-Horn
Buccaneer since a trigger can wait for a discard, its activated ability
carried, 46, 2026-11-29, 48, 2026-12-03, 49, 2026-12-07, 50, 2026-12-09,
and Wrenn and Six and Wrenn and Seven, since a planeswalker enters with its
loyalty, their loyalty abilities carried, 52, 2026-12-19, 53 the same
day, 54, 2026-12-20, and Lumra, Bellow of the Woods, since its "Then
return all land cards from your graveyard to the battlefield tapped"
runs, 55 and 45 whole, 2026-12-21, and Stock Up, since "Put two of them
into your hand" chooses that many, 56 and 46 whole, 2026-12-24, and
Drownyard Temple, since "{3}: Return this card from your graveyard to the
battlefield tapped." works from a graveyard, 56 and 47 whole, 2026-12-25,
and Midnight Tilling, since "Mill four cards, then you may return a
permanent card from among them to your hand." chooses among the cards
milled, 57 and 48 whole, 2026-12-26, and Noxious Revival, since "Put
target card from a graveyard on top of its owner's library." runs, 58
and 49 whole, 2026-12-28, and Beast Within, since "Its controller
creates a 3/3 green Beast creature token." is the target permanent's
controller, 59 and 50 whole, 2026-12-30:
`cargo test -p chancellor-of-the-spires --test game loam_coverage --
--nocapture` plays each in a game of its own and prints the rest by the
node refused. The most refused: discarding more than a card and playing
from another zone (3 each). `tests/game.rs` scripts the rules above, and plays
Loam against a goldfish for six turns, casting what it can.

Not yet: most instructions (modal spells, "if", a predefined token
other than the eleven of one type and one ability CR 111.10 defines, or
one its effect adds to, or a token with abilities beyond keywords), X,
activated abilities with limits or costs beyond a tap, life, mana,
sacrificing their source and a discard or an exile from a graveyard,
triggers on any other event (leaving the battlefield other than dying), an "intervening if" other than "if you control …" (CR 603.4), a card that triggers from a
graveyard, attacking a planeswalker or battle, requirements and
restrictions on attacking and blocking beyond flying, reach, menace and
defender, a creature blocking two, an Aura put onto the battlefield
other than by resolving, which enters attached to nothing and so goes to
the graveyard rather than its player choosing what it enchants (CR
303.4f), and a land's back face (CR 712). State-based actions run one creature after the other rather than at
once (CR 704.3), so of two creatures dying together, the one put into
the graveyard second sees the first die but not the other way round (CR
603.10a).

## What the layers cover

A static "as long as you control a Mountain" or "as long as it's your
turn" exists only while its condition holds, read from the battlefield
as the layers have made it so far (CR 611.3a), so a land Blood Moon makes
a Mountain in layer 4 grows Wild Nacatl in 7c, and an effect that would
change whether the condition holds is one it depends on (CR 613.8a).
Layers 4 (adding types and subtypes, setting a basic land type, CR 305.7),
5 (colour), 6 (granting, removing, removing all), 7a (a
characteristic-defining power and toughness, counted as the layer is
reached: creatures its controller controls, cards or card types in all
graveyards, CR 604.3, 613.4a) and 7b–7d (setting, modifying, switching),
counters in 7c, filters over type, supertype,
subtype, colour, controller, "nontoken", "other", "this" and "enchanted",
and alternatives of one type, supertype or colour each ("artifact or
enchantment"). A static that says it works while its card is in its
owner's graveyard (Wonder, Anger) comes from there, its "you" the owner
and its timestamp the one the card got entering the graveyard (CR 113.6b,
109.5, 613.7a, 613.7d); one reading its card as a permanent ("other",
"this", "enchanted", its counters) is refused.
`tests/layers.rs` has CR 613.4d, 613.5, 613.6 and 613.9's worked
examples, built by hand since their cards are hypothetical. `tests/oracle.rs`
reads real cards from their Oracle text: Glorious Anthem with counters,
Giant Growth under Humility, Inspired Charge's fixed set against Glorious
Anthem (CR 611.2c), Blood Moon with Urborg and Humility with Opalescence in
both timestamp orders against their Gatherer rulings, March of the Machines
(CR 613.6, 205.1b), Crusade, and Humility with Toph, the First Metalbender,
including Toph's own earthbend (CR 701.66a) on a Forest and on a Sol Ring
Toph made a land.

Layer 1 is each object's copiable values, the game's to write as a copy
effect begins (above, *The game*).

Not yet: a copy effect that ends, layers 2–3 (control, text),
characteristic-defining abilities other than power and toughness, and so
CDAs first in layers 2–6 (CR 613.3), dependency through "what it does"
(CR 613.8a), abilities granted with a
later timestamp (CR 613.7a), effects on players and rules (CR 613.10–11),
and conditional statics other than "as long as you control …" and "as
long as it's your turn" (life totals, cards in hand, "if").

## Deck construction

`deckbuilding::judge` takes a deck's commanders and cards and says where
each card stands against the commanders' colour identity (CR 903.5c):
in it, let in by a Rulebreaker, outside, or unjudged. A Rulebreaker is
read from the commander's own text by Insight (`Static::DeckWith`) and its
filters are lowered here, so no Rulebreaker is kept by hand. Of the 14
printed, 11 read; Alesha's "trans characters", The Mystery Booster's set
allowlist and Hadran's "of power 4 or greater" don't, and a commander whose
Rulebreaker doesn't read leaves every card outside its identity unjudged,
not outside. A Rulebreaker never changes the commander's identity (CR
903.4), only what the deck may hold, so Arcane Signet still makes only the
commander's colours. Tolabow's one extra colour is chosen for the deck: the
one that lets in the most of its instants and sorceries. `gauntlet identity`
prints the judgement.

## Lowering

`lower::card` lowers the statics `Modify`, `BasePt`, `BasePtEqual` (its
mana value), `Loses` (all abilities), `AlsoIs` with listed types, and `Is`
setting a basic land type or making an artifact creature (CR 205.1b);
filters over type, supertype, subtype, colour, "nontoken", "other", "you
control", "enchanted" and "equipped"; and, as they resolve, `Modify` and
earthbend. Everything else that changes no characteristic is carried as
`Ability::Unread` so an effect can still remove it: triggered, activated,
loyalty and chapter abilities, keywords the model doesn't name, and an
explicit list of statics (costs, enters tapped, a shock land's choice, restrictions, replacement
and prevention effects, `lower::not_characteristics`). A reference in a
static ("its mana value") is read through the `Let` that binds it, and an
ability carried unread keeps its `Let`, its targets and trigger objects
bound for the state machine. Any other node is
refused by name, never dropped. `insight card <name>` shows what a card
reads as.

**531 of the 574 cards in the Modern metagame lower whole** (557 of 600
faces), measured 2026-11-12 against the Scryfall bulk file:
`cargo test --release -p chancellor-of-the-spires --test coverage -- --ignored --nocapture`
prints the number and the refusals by node. It was 528 until a card
entering as a copy ("You may have this land enter tapped as a copy of
any land on the battlefield") was carried for the state machine, and 526
until "as this
enters, choose a creature type" was carried for the state machine, its
"the chosen type" read off the permanent, and "your opponents control"
lowered, and 524 until a rule that
holds only during its controller's turn ("During your turn, spells you
cast cost {1} less", Temur Battlecrier's kind) was carried
for the state machine rather than refused, and 523 until the layers
named first and double strike, menace, reach, defender and protection, so
a static granting one lowers, and 522 until "as long as you control …" and "as long as it's your
turn" lowered with a static over its own object, and 495 until a shock
land's "As this land enters, you may pay 2 life" (19 cards) and a static
"if" over rules alone ("If you control two or more other lands, this land
enters tapped", 8) were carried, since neither changes a characteristic.
The most refused are modifying by an amount (8), "as this enters" (5, other choices, or a copiable effect if
it sets a size, CR 613.2a), "as long as" over an amount (4) and 7a's
characteristic-defining abilities (`SetPt`, 3). Karn Liberated and two others don't parse:
they are cards with a rule of their
own, which Insight's headline leaves out.

## Real games

The engine's acceptance test will be real games replayed
([ADR-0043](../../docs/adr/0043-chancellor-plays-a-game-as-a-state-machine-that-stops-at-every-decision.md)):
Magic Online's own logs of matches PDBot watched, from
logs.pennydreadfulmagic.com, each line a play the client already judged
legal.
The site's operator is fine with `fetch` taking them (asked 2026-12-20),
whatever its `robots.txt` says to crawlers in general.

- `cargo run --release -p chancellor-of-the-spires --bin chancellor-logs -- fetch --max 3000`
  crawls the Freeform listing (all of it, about 1,660 matches), then Penny
  Dreadful's newest first, and saves each match's export as
  `~/.cache/chancellor/pdlogs/<id>.txt` until the cache holds `--max`
  matches. It skips what is cached, so it resumes, and makes at most one
  request a second. The logs carry players' names and are the site's, so
  they are never committed.
- `fetch --formats Commander,PennyDreadfulCommander,DuelCommander --max 5000`
  takes PDBot's Commander rooms into the same cache (`--max` counts the
  whole cache, so it has to be above what is there). On 2026-12-20 that
  was **101 matches and 104 games in 111 requests and 116 s**: Commander
  49 matches (46 of four players, 3 of two), Penny Dreadful Commander 50
  (24 of four, 9 of three, 7 of two, 10 of one) and Duel Commander 2 (two
  players, 5 games), as
  [the research](../../docs/research/commander-game-logs.md) counted them.
  `coverage --commander` and `replay --commander` read only those rooms'
  logs, and the bare commands only the others, so neither moves the
  other's numbers.
- `log::parse` reads an export into typed events: the header, each game's
  entries with their turn (`Turn 3: alice`) and an actor that is always one
  of the match's players, cards, hidden permanents ("face-down creature
  #1"), targets with their mode or divided damage, and how a spell was
  cast. It is pure text in, so it builds for wasm. A line it can't read is
  `Event::Unrecognised`, never dropped.
- `chancellor-logs coverage` parses the cache and reports the numbers
  below, the unrecognised line kinds by count, and the worklist: the cards
  that keep Insight from reading a game whole, ranked by how many games,
  read from the Scryfall bulk file `scryfall sync` keeps.

**Of 6,934 games in 3,000 matches, 6,562 (94.6%) parse into events whole,
and in 1,336 (19.3%) Insight reads every card the log names** (tokens
aside; 23.0% of Freeform's 3,893 games, 14.5% of Penny Dreadful's 3,041),
measured 2026-11-01. 2,203 of the Freeform games say Modern in their
comment or Gatherling event. The 587 unread lines fall into 247 kinds, none
more than 27 lines: a retarget with "no other legal targets", Timesifter,
proliferate, votes, two events printed on one line. The cards blocking the
most games are Fervent Champion (340), River of Tears (319), Kytheon (251),
Kellan, Planar Trailblazer (237) and Thran Portal (221); 19 names aren't in
the bulk file, mostly tokens the log doesn't call tokens (Ragavan, Marit
Lage), dungeons, and digital-only cards.

After Insight's mtgo-logs milestone, **on 2026-12-20, of 9,166 games in 4,000
matches, Insight reads every card in 6,883 (75.1%)**, and 6,570 (71.7%) both
parse whole and are read whole. The cards still blocking a game are 414, none
holding up more than 30 games (Shallow Grave, Shining Shoal), 85 of them one
game each; they are round 2 of Insight's mtgo-logs milestone.

A Commander game prints four kinds of line no two-player game does, and
`log::parse` reads each as an event: the commanders chosen before the
mulligans (`ChoosesCommander`, one or a partner pair, `Commanders`), the
combat damage a commander has dealt a player so far
(`CommanderDamage`, CR 903.10a), the defending player of each attack
("is being attacked by", which the two-player logs already printed), and
leaving the game: a concession, a loss to commander damage
(`LosesToCommanderDamage`, CR 704.6c), a disconnection time-out
(`TimedOut`), "is now a watcher" (`NowWatching`) and the votes to eject a
player (`VotesToEject`). **Of the 104 Commander games, 49 (47.1%) parse
into events whole, from 11 (10.6%), and the unread lines are 228 in 128
kinds, from 886 in 136**, measured 2026-12-20. The four the research
counted were 644 of those lines: the commander choice (283, and 18 of
partners), commander damage (219) and "is now a watcher" (124). None left
is more than 14 lines ("has no creature tokens to copy", a token's
creator printed as a player). Insight reads every card in 18 games, 17 of
them parsed whole too: the commanders are cards the log names now, and
the worklist is led by Surveyor's Scope and Jacob Hauken, Inspector (5
games each).

### Replay

`chancellor-logs replay [--top N] [--game ID] [--finished F] [--lines F] [--json F]` plays the cached games
through the engine with `replay::replay`: a two-player constructed game,
20 life, the starting player from "chooses to play first" (or a skipped
first draw, or turn 1's player), the London mulligans the log shows, and
each library **60 hidden cards** (the log never says the deck size; 60 is
constructed's minimum, CR 100.2a). A card is named as it first shows up in
a hand: played, cast or discarded. Then each line becomes answers: priority
passed until the turn and step the line can happen in (the engine's turn
has to be the log's, counting each player's turns), a land played, a spell
cast with its payment found by searching the mana abilities the engine
offers (fewest first, the least flexible sources tapped first, a
filter land or Signet after the sources whose mana it spends, and an
earlier payment chosen again if a later spell can't be paid), the draw
step's draw on the logs that print it, the cleanup discard, and an ability
activated. A spell or ability on the stack resolves before the next line
unless that line targets it, and what was put on the stack above the one
it targets resolves first only if casting above it leaves a later line
unfollowed, the top first (Polluted Delta's ability, activated in
response to a spell, finding the Island for the Force Spike cast at it).
A spell that answers nothing on the stack is cast after all of it has
resolved, or in response to all of it, or, going back, once only the top
of it has resolved, one object more each time: Cunning Nightbonder let
resolve to make the Brineborn Cutthroat cast next cost {1} less, the
Golos under it left for the Mana Leak cast at it after. Chat, spectators and the client's notices are
the only lines passed over.

A fetchland's search is the log's to say and it doesn't: it prints the
activation, and a failed search ("fails to find"), never the card found,
which a basic land rarely shows again. So unless the log says the search
failed, the replay answers it with a hidden card of the library named as
it is found, choosing as it chooses a payment: each basic land, first a
colour the player's spells this game need that no land the log shows
them playing in the match makes (Goblins' Wooded Foothills finding the
Forest for its Tranquil Domain, which going back to it from five turns
on can take more retries than the replay has), then the colours their
spells need most, then each land the log
shows the player playing anywhere in the match (their deck has it), then
each their opponent plays, then each card it shows them casting or
playing later in the game (a tutor's find shows up again), and last, as
a hypothesis, a real land the log never names at all: one of the Scryfall
bulk file's lands legal in the game's format that the search's filter
matches, those making the colours the player's spells need most first,
at most eight. Only Modern has a legality the bulk file gives (a
Freeform match whose comment or event says Modern); Penny Dreadful's
isn't in it, so its games and other Freeform ones get no such land. The
engine refuses any find that doesn't match what was searched for, the
hypothesis included; and if a later spell can't be paid for, it goes
back and finds the next. The report counts the games whose replay, as it
ended, relies on a land the log never names, apart from games to the
end: the way it reports, the one that got furthest, not the last it
tried (which counted 7 more games until 2026-11-12). A shock
land's life is the same: no line says it was paid and life totals aren't
printed, so the replay doesn't pay and the land enters tapped, unless that
leaves a later spell unpaid for, when it goes back and pays. Life is paid
only when something that follows needs the land untapped. A Phyrexian
mana symbol is alike (CR 107.4f): paid with mana first, and with 2 life
only once paying mana leaves a later spell unpaid, never with all the
life a player has while the log plays on. A creature
type chosen as a permanent enters is the log's "chooses Beast for
[Engineered Plague]" line, read ahead to the end of the turn. The game it
replays is one consistent with the log, not necessarily the one played.
Going back, a later choice's other way can stop earlier, for a reason no
search or payment explains (a "may" declined that the next line shows
taken); the stop that sent it back still stands for the choices both
ways made, so the replay goes on back to them (a Bloodstained Mire's
Mountain for a Lightning Bolt three turns on, past Squee's return).
A counter line for a mana ability's cost that no permanent can pay any
more this turn, right after the same line followed as one, is a stop of
its own: real logs print three "puts a -0/-1 counter on [Wall of Roots]"
lines for two Walls, and the replay can't say why (MTGO lets no Wall of
Roots be activated while a cost is paid, so it is no activation reversed
with an abandoned spell, CR 734.1), so it neither follows the line nor
calls it a divergence.

The cards the log puts onto the battlefield before the first turn
("puts [Leyline of Sanctity] onto the battlefield") are named in the
hand each player keeps, as they keep it, and begin the game there (CR
103.6a); a mulligan's bottomed cards are others.
An activation line names the card, not which of its abilities: the
replay takes the one whose Oracle text shares the most words with the
text the line prints of it (Mishra's Factory's "becomes a 2/2" or its
"+1/+1"), and stops if two tie. A play never offered goes back to an
earlier payment as a spell no land pays for does, since a permanent
tapped for mana can't then block or tap again. A spell's targets are the log's: a player by their seat, a card by a
permanent of that name among the legal targets; when two share the name,
which nothing the log says tells apart, an opponent's first (most spells
aimed at a permanent are removal: Naturalize on one of two Mox Diamonds),
the caster's own first for an Aura, and the other if a later play can't
be made, as for an activated ability's target (Rishadan Port on one of
two Forests). A hand revealed to
Duress or Thoughtseize names its hidden cards: the log prints the hand,
after the discard in older logs and all of it in newer ones, and the card
discarded, and the engine's hand must have as many cards or the replay
stops (`HandSize`). The cards a scry looks at are hidden alike, so the
first as many as the log says go back on top and the rest to the bottom.
A card revealed from a library (Dark Confidant, Goblin Guide) is named
by the log's "reveals [X] with [Y]'s ability" line for it, read ahead
from the line being followed to the end of the turn, and the replay
stops if there is none. A card only looked at (Impulse, Mirri's Guile)
stays hidden: the log never names it, so the replay takes the first of
those looked at as the one chosen, a hidden card in the hand until a line
plays it, and puts the rest back in the order they were; its place is
the engine's, so the library's order stays honest though its names are
unknown. Fact or Fiction's five are revealed but never printed, and
nothing it goes on to do reads what they are, so they stay hidden (the
engine's blind reveal); its piles aren't printed either, so the replay
takes a pile of two of them first and goes back to try every other size
when a later line shows the hand or graveyard otherwise: a card the
hand doesn't hold, a hand revealed or discarded down to another size.
The other pile goes to the graveyard hidden. The replay presumes a card
no one named in a graveyard has no ability that works there, since the
log would show it working (a trigger's line, a play only it allows), and
names it when a line does (a cost exiling it, a cast from there); a line
targeting a card there it can't find stops. Accumulated Knowledge
counting such a graveyard by name is refused, and the replay goes back to
try another pile. The report counts the games relying on the presumption. A "put a card on the bottom of the library" line must match a
card the engine put on the bottom that turn, and a "creates three
Goblin Tokens" line as many tokens the engine created.
A "may" is answered by its own line when the log prints one ("chooses
to use", "chooses not to use" or "declines to use [X]'s ability") from
the line being followed to the end of the turn; with none, the replay
follows it and keeps a checkpoint to go back and decline it if any later
line can't then be followed, since the log either shows what the
instruction did or nothing at all. Goblin Lackey's is the second: the card
it puts onto the battlefield is never named as it happens, so the replay
names the first card of the player's a later line shows on the
battlefield (a trigger's source, an ability activated, an attacker) more
times than they have permanents of it and lines have cast or played it
since (a second Goblin Warchief attacking beside one cast after the
trigger); with none, it declines.
A triggered ability goes on the stack because the rules put it there,
never because a line says so, and each "puts triggered ability from [X]
onto the stack" line is matched to one of the engine's: a trigger the
engine puts on the stack that no line shows, or one a line shows that the
engine never triggered, stops the replay (`UnloggedTrigger`,
`Untriggered`), and a trigger's targets and the order of several are read
from the lines that show them. A draw "with" a spell or ability is the
engine's own as it resolves. An attack is the log's "is being attacked
by" line, its attackers by name, and the blocks the "[X] blocks [Y]"
lines after it, the first of two creatures of one name where the log
can't tell them apart; a turn whose lines show no attack declares none.
How a creature blocked by two divides its damage is never printed, so
the replay assigns each blocker lethal damage in turn and the rest to the
last, or past them to the player with trample. The log doesn't say when
a spell resolved either: the stack resolves before a line's play,
down to what a later line shows resolving ("reveals their hand to
[Duress]"), so a fetchland activated in response to Duress is activated
with Duress on the stack. A spell that targets a permanent a spell on the
stack targets is cast in response to it too, and so is any spell whose
casting after the stack resolved leaves a trigger the log doesn't show,
or misses one it does (Warmth's on an opponent's red spell, cast in
response to Warmth): the replay goes back and casts it so. A "removed from the
stack because it has no legal targets" line must match the engine's
spell or ability leaving the stack unresolved (CR 608.2b).

A cast line says how the spell was cast when it wasn't plainly from
hand for its mana cost ("from the graveyard", "with Flashback{1U}, Pay 3
life from the graveyard", "by sacrificing 2 Mountains"), and whether it
was kicked ("with kicker", "(with kicker)", beside any of those), and
the replay casts it that way, its kicker paid only when the line says so, by the card's alternative cost from that zone ("from the graveyard" by
flashback or the card's own permission to be cast from there, whichever
it has); older
logs print nothing for Fireblast's sacrifice, so a line that says nothing
is cast for the mana cost and, if that can't be paid, for an
alternative cost from a hand. The permanents sacrificed to pay are never
named: the replay sacrifices first a creature whose dies trigger the lines
right after show, then one no later line names, and goes back to another
if a later line can't be followed. The card Cabal Therapy names is the
log's "names [X] for [Cabal Therapy]" line, the hand revealed to it names
the hidden cards of it, and each "discards" line after must match a card
the engine discarded by that instruction. An ability of a permanent a
spell or ability on the stack targets is activated in response to it
(Mogg Fanatic sacrificed to Seal of Fire's damage), and only an ability
that can target a spell is aimed at one; of permanents of one name, the
replay activates one not yet activated this turn (a second Mishra's
Factory animated, not the first again), and goes back to another if a
later play can't be made; a payment taps last what a later line this
turn attacks, blocks or activates with, and sacrifices for mana last of
all; a "puts a -0/-1 counter on [Wall of Roots]" line is its mana
ability activated then, the mana floating; a spell its caster casts in
their own upkeep or draw step with nothing to answer is cast in their
main phase instead (Dark Ritual's mana would empty first), earlier only
if what follows needs it; mana of the wrong colour in the pool is no
reason to stop tapping lands, and a payment may run a filter land on
mana it leaves over, the rest floating for a later spell, tried only
when a later spell can't be paid otherwise (Flooded Grove's {G}{G}
paying two Fyndhorn Elves); a City of Brass trigger line with nothing on
the stack is the land tapped for mana then, in its controller's main
phase if it is their turn; a counters line resolves the stack only until
the counters it shows are there, each line's counted apart from those
before; a split card's halves listed beside it in a revealed hand are
one card; an "unless" the log shows paid only for echo ("paid the echo
cost for [X]"), so echo is paid when that line follows and not
otherwise, cumulative upkeep, which no line shows paid or not, is paid
unless a later line can't then be followed (its age counter lines go on
while the permanent stays), an attack's cost (Elephant Grass's) is paid
with the first payment found, and anything else, Mana Leak's {3}, isn't paid unless a later
line can't be followed then; a discard paying an "unless" is the
player's next "discards [X]" line that turn, and with none it isn't
paid; Phyrexian Dreadnought's sacrifice is never paid, which no log
shows; a target "Triggered ability from Phyrexian Dreadnought", or a
source's name unbracketed ("casts [Stifle] targeting Rishadan Port.",
where a permanent's would be bracketed), is the topmost ability on the
stack of that source, and the spell is cast in response to it; a "skips their draw step." line past the first turn is a
permanent's skip the engine made too (CR 614.10); a payment never activates a mana ability
whose counter the log would print (Wall of Roots); a "draws two cards
with [Sylvan Library]'s ability" line is its "may" taken, the "kept a
card." and "put a card on top of …'s library." lines after it answer
each card's "pay 4 life or" in the order printed, and since the cards
drawn are hidden and the log never says which two were chosen, the
replay chooses the first two drawn; a "reveals [X] from their opening
hand." line before the first turn names X in the hand kept, as a
Leyline's line does, and reveals it; a "reveals [X]" line names the card
only of a search whose instruction reveals what it finds, and one that
doesn't (Viridian Emissary's, resolving first) is answered as a
fetchland's is; which of the lands Flare of Cultivation found goes onto
the battlefield is never printed, so the replay puts the first revealed
there and goes back to the other if a later line can't be followed, as
for any choice among named cards the log doesn't show; and mana a line shows
made for a sorcery-speed spell in its caster's turn is made in a main
phase, the other player passing to its controller first when it is
theirs to act (a Wall of Roots tapped for mana while blocking); a
"removes a mining counter from [Gemstone Mine]" line is its mana
ability, the colour the next spell asks first; two block lines naming attackers of one
name block two of them; the legend rule's choice, which the log never
shows, keeps the first and goes back to another if a later line can't be
followed; and a spell whose casting after the stack resolves leaves a
choice the log doesn't show (Duress's) is cast in response, as one that
leaves an unshown trigger is. A "returns [Island] and [Island] to its
owner's hand with [Gush]'s ability" line beside a line casting Gush, before
or after it, is Gush cast for its alternative cost, even when the cast
line doesn't say so, the permanents returned those it names, tapped ones
first; since the log never shows a mana ability, those not tapped already
are tapped for mana before they go, the mana floating for what is cast
next, as a land returned untapped would have made nothing. Any other
"returns … to its owner's hand" line must match as many permanents the
engine returned to a hand that turn, each in a hand now. A "discards [X]"
line just before its player activates an ability whose cost discards
(Survival of the Fittest) is that cost, never a resolving instruction's
discard, and an "exiles [Bloodstained Mire] and [Shock] with [Grim
Lavamancer]'s ability" line just before an activation of that card is
its cost, whichever player the line names (Magic Online sometimes names
the activator's opponent); the cards paid are those the line names, a
hidden card in hand named as one, a spell named that is still on the
stack resolving first, and the line tells apart two abilities the log
prints alike (Psychatog's "+1/+1", one costing a discard, one an exile).
A "removes a +1/+1 counter from [Triskelion]." line just before an
activation of that card is its cost, the counters taken off as it is
paid.
An activation is made after what is on the stack resolves, or in
response to it if what follows says so, as a spell is (Grim Lavamancer
activated while Rishadan Port's ability waits to tap the land that pays
for it), and a discard the log doesn't show is reason to go back to it
(Gerrard's Verdict resolving before Survival of the Fittest answers it).
A spell's cost sacrificing as many permanents as its caster has that it
takes (Fireblast's two Mountains) taps the untapped ones for mana first,
as Gush's does. A search's land the log never names is tried only after
every other choice of that turn, a response among them; and a spell
of the name an activation is of resolves before it, though a later line
draws "with" it (Insolent Neonate's ability); and a spell cast in its caster's combat
with nothing to answer is cast in their postcombat main phase instead if
what follows needs it (the Dark Ritual for the Phyrexian Arena cast
next), as one cast in the beginning phase is cast in the first.

A line names a two-faced card by the face it shows: "plays [Hagra
Broodpit]" is Hagra Mauling // Hagra Broodpit played by its land face,
"casts [Steam Clean]" Scalding Viper cast as its Adventure, "is being
attacked by [Scalding Viper]" the permanent whichever face's name a line
uses. A cast of an adventurer card whose player has one on an adventure
is of the one in exile, which the line never says, before one in hand;
and a return-to-hand line beside a cast is the cast's cost, as Gush's
is, only for a card with an alternative cost from a hand, Steam Clean's
being its own instruction. Delver of Secrets's "may" is taken when a
"reveals [Lightning Bolt]." line, which says nothing of what revealed
it, names the card it looked at, and declined otherwise; a "[Delver of
Secrets] transforms into [Insectile Aberration]." line resolves the
stack until the engine has transformed one more permanent that turn,
which must have that face up.

What a card entering as a copy copied is never printed either: the log
shows only what the copy does after, by the name it then has ("targeting
[Cloudpost]" for a Vesuva that copied one, "returns [Vesuva] to its
owner's hand" once it has left). So the replay tries one permanent of
each name it may copy, those a later line of the game names first, then
its player's own, then entering as itself, and goes back to the next if
any later line can't be followed: a Vesuva that copied a Forest leaves
too little mana for a later spell that two Cloudposts pay for.

A card cast face down ("casts a card face down.", "Cast face-down with
Morph.") is one the log hides, and each is "face-down creature #N"
after, numbered by the casts. A later line names it: "reveals face-down
creature #1 as Exalted Angel." as it leaves the battlefield or the stack
(CR 708.9), or, once a "turns face-down creature #1 face up." line, the
first card with morph a line after that names (the trigger from [Nantuko
Vigilante], an attack by [Exalted Angel]). The replay reads that ahead
and casts that card of the hand face down, a hidden one named as it; with
no line naming it, a hidden card is cast face down unnamed, the 2/2
being the same whatever it is. Targets, attackers and blockers named
"face-down creature #N" are that permanent, which no line naming a card
matches while it is face down; the reveal line resolves the stack until
it has left; and the turn face up line is the special action, taken in
response to what is on the stack.

The log stops printing as the game ends, so what was on the stack and
ended it is never shown resolving (the second of two Razorkin Needlehead
triggers on a draw): a "wins the game" line resolves the stack, passing
as a line with nothing to show does, and the game replays to the end
when that ends it with the log's winner (CR 104.2a), and diverges
(`LogOver`) when it doesn't; an attack the log shows last deals its
combat damage first.

The first line the engine won't follow ends the game's replay with a
typed `Stop`: a card refused by the node of its text the engine can't run,
an answer it calls illegal, a state that disagrees with the log (a play it
never offers that turn, a spell it can't pay for, a turn out of step), or
a kind of line not followed yet (an exile, a creature put onto the
battlefield). A disagreement is a divergence only once every way of
making the choices the log doesn't show that could have caused it has
been tried; one met after
the replay ran out of its 512 tries going back, with earlier choices
left untried, is `GaveUp` and reported apart from the divergences, since
it may be a search too big: game 962326960's two Valakut triggers need
a Fabled Passage and a Topiary Stomper to have found Mountains, a
Nature's Lore a Stomping Ground and Hour of Promise two Valakuts, four
searches back, and with those finds forced it replays past both. Nor is it one when a way
the engine refused got anywhere: that way may be the game's, so the
furthest refusal of a card no one has named in a graveyard is what
stops it (a Fact or Fiction pile whose size agrees with the log but
leaves hidden cards in the graveyard, where every other size diverges).
That way may not be the game's, though, so the divergence every other way
met is kept beside the refusal (`End::Masked`), and the report lists
these as **divergences masked by a refusal**, apart from the divergences:
game 924320202 stops at line 83, Accumulated Knowledge refused, and every
way past it discards 1 card at line 85 where the engine asks for 4. `--game ID` prints one game line by line with what the engine
did and each player's life as it ended; `--finished F` writes the ids of the games replayed to the end, to
diff against a run before a change for a finished game it broke, and
`--lines F` each game's lines followed, its lines, its stop and the lands
the log never names it relied on, one game a row, to diff for a game a
change made follow fewer, and `--json F` each milestone game's end, its
stop by kind, its lines and the cards it presumed in a graveyard
(`ratchet::Run`); the report ranks stops by games, with an example line, players
renamed P1 and P2.

`chancellor-logs gate BASELINE.json AFTER.json [--allow F]...` is the ratchet
a batch passes (`.claude/skills/chancellor-batch`): it compares two
`--json` runs game by game, since totals hide a finished game traded for
a diverging one, and exits nonzero naming each milestone game that newly
diverges, newly has a divergence masked by a refusal, newly gives up going
back, follows fewer lines, newly presumes a card in a graveyard, or is no
longer replayed. A game that newly gives up is replayed again going back
64 times as often, and passes if it then gets past its line. The allow
file is the batch's, one `<kind> <game> <why>` a line: `refusal` lets a
game that now stops at a refusal follow fewer lines (a silent guess made a
refusal), `gave-up` a give-up shown to be the search by forcing the finds,
`presumed` a new presumption read and found safe, and `masked` a masked
divergence shown from the log to be a wrong way's, every way past the
refusal having made a choice the log contradicts. `--allow` may be
given more than once, and the gate allows what any of the files allows.

**Of 1,061 games replayed, 85 replay to the end** (82 to the log's winner
line), 66 of them past the first turn, and **31.62% of their lines are
followed** (24,723 of 78,183: the lines before each game's stop, all of a
finished game's, a measure that moves before a game's last stop goes),
measured 2026-11-13, and 8 games rely on a land the log never names (1
of them to the end); it was 84 games and 31.55% before power-up and
keyword counters, 83 games and 31.50% before counters as
activation costs, 79 games and 31.40% before Stifle, 78 games
and 30.62% before suspend, 72
games and 30.14% before activated
abilities' cards costs, 71 games and 30.05% before copies, 29.95%
before transforming cards, 70 games
and 29.56% before modal double-faced and adventurer cards, 65 games and 29.39% before the "unless" costs
other than mana, 57 games and 28.75% before morph, 20 games and 20.96% before the milestone's
work (below), and 15 games before spells' effects, triggers and combat
ran. They are the
1,299 games that parse whole and that Insight reads whole, less 238 with
no turn in them (empty logs, concessions during the mulligans). 265 stop
in the first turn, 341 in the second, 199 in the third, 125 later, and 46
at the setup (21 logs name one player, 6 begin mid-game, 3 aren't London
mulligans, 2 disagree on who started, the rest mostly a card begun on
the battlefield that the engine refuses: Leyline Axe, Leyline of the
Void, Gemstone Caverns). Lands stop few games now: fetchlands, shock, fast, battle and
check lands all run, Cloudpost's "for each Locus on the battlefield" too,
and the most a land stops is Fabled Passage's "then if you control four
or more lands, untap that land" (12). A refused spell or trigger is
ranked by the node it needs. From 19 games and 19.07% of lines on
2026-11-02 (morning), each step's numbers were: Cloudpost's count 19.40%;
"may" and Goblin Lackey 19.67%; upkeep, draw and end step triggers with
Aether Vial 19.83%; revealing and looking at a library's top cards 20
games, 20.43%; Leylines 20.55%; "as long as" 20.62%; destroy, exile,
bounce, counter and dying 20.72%; search as an instruction 20.81%;
responses 20.84%; tokens 20.96%; then the milestone's work took it to
23.99% and on to 27.27% (below). Games to the end barely moved: a game
that gets past one stop meets the next, most in its first two turns. The
stops now, by games: `Trigger::When(Event::Or)` (45:
Stitcher's Supplier), a restriction (32), modal spells (28: Pyroblast,
Hydroblast, Red Elemental Blast), modifying by an amount (26), looking at
a hand (25: Gitaxian Probe) and "with" (25), Cavern of
Souls's "spend this mana only" (24), one player named (21),
moving cards a search found (21), and a power set (20: Tarmogoyf); an
exile line not followed, the top stop at 77 games before suspend and
activated abilities' cards costs ran, stops 19: an alternative cost
exiling a card from hand (the Shoals, Force of Virtue, Reverent Mantra,
Commandeer: 14, four of them Blazing Shoal in Quicksilver's games) and Simian Spirit Guide's mana ability (5). Of the 55 games two faces stopped, one
replays to the end and 32 stop at other cards; 15 stop at a
transforming card's other text (Invasion of Ixalan's "With" in 4, Thing
in the Ice's "remove an ice counter", Search for Azcanta's surveil, a
back face refused: Ashling, Revealing Eye) and 7 at a split or prepare
card. None is the engine disagreeing with Magic Online; those that
were are fixed: Gaea's Cradle's "Add {G} for each creature" not read as a
mana ability (CR 605.1a), and Champion of the Parish's "another Human"
missing a Human, since a creature type said with no card type was read
as no creature's (CR 205.3m), and Cloudpost's "Locus", a land type said
with no card type, read as no land's (CR 205.3i), which counted no Locus
once "on the battlefield" lowered. 10 games stop on a spell no land pays for
after a fetchland found what the replay chose, where the land it found
was one the log never shows played (a Watery Grave from Polluted Delta).
`tests/replay.rs` replays hand-written logs, a short game to its end and
the plays that must stop it: a second land, a spell no land pays for, a
land in the opponent's turn; a fetchland whose search the replay answers
again when the first land it found can't pay for a later spell, and one
the log says found nothing; a shock land paid for only when a spell
that turn needs it; and Duress's revealed hand and Champion of the
Parish's trigger, which must each match the engine's; an attack and
a block; Goblin Lackey's "may" read from the lines after it, Aether
Vial's upkeep trigger, a Leyline from the opening hand, and a Swords to
Plowshares cast in response to a Lightning Bolt at the same creature;
and a Gush whose return line comes before a cast line that says nothing
of its cost, its Islands' floating mana paying for what follows; and two
cards cast face down, one named by the line revealing it as it dies, the
other by the Exalted Angel attacking once a line turned it face up; and
a Solitary Confinement kept by a discard line, its controller's draw
step skipped, then sacrificed with none; and Pelakka Caverns played by
its face's name, Steam Clean cast as an Adventure and the Scalding Viper
cast after it from exile; and Delver of Secrets declining to reveal,
then revealing a Lightning Bolt and attacking as Insectile Aberration;
and a Vesuva gone back to and copied as Cloudpost when its copy of a
Forest can't pay for two Bronze Sables; and Goblin Matron's search
taken by the line revealing its Goblin, and three draw triggers, two
of one name, each resolved by its own draw line; and Elephant Grass
taxing an attack for {2}, never offered with one Mountain, and its
cumulative upkeep paid; and Eternal Dragon's plainscycling in response
to Rishadan Port's ability, so the Wasteland stays untapped. `tests/effects.rs` runs Thoughtseize, Lightning Bolt (at a
player, at a creature, and at one already gone), Preordain, Champion of
the Parish, Temple of Deceit, and combat: an unblocked attacker,
flying against a block, a trade, first strike, exalted, prowess,
Scorch Spitter's attack trigger and Jackal Pup's damage trigger;
Cloudpost, Goblin Lackey's "may" taken and declined, Aether Vial, Dark
Confidant, Goblin Guide, Impulse, Leyline of Sanctity's hexproof, Wild
Nacatl, Swords to Plowshares, Counterspell, Festering Goblin's dies
trigger, Path to Exile, Khalni Garden's token, Silver Knight's
protection from red, Goblin Warchief's and Thalia's cost changes, and
Sylvan Library keeping one card for 4 life and putting the other back,
Bonesplitter equipped only at sorcery speed, staying unattached when
its creature dies, Chancellor of the Forge's Goblin at the first
upkeep, Flare of Cultivation cast by sacrificing Llanowar Elves, and
Accumulated Knowledge drawing one more for each in a graveyard, and
Nimble Mongoose growing from the seventh card in its graveyard, and Gush
returning two Islands rather than paying its mana cost, and Engineered
Plague and Plague Engineer shrinking the creature type chosen as they
enter, and Exalted Angel cast face down as a 2/2 and turned face up for
its morph cost, gaining the life it deals, and Nantuko Vigilante turned
face up destroying an artifact, and Masticore kept by a discard or
sacrificed, Phyrexian Dreadnought sacrificed unless twelve power is,
and Solitary Confinement skipping its controller's draw step, giving
them shroud and preventing a Jackal Pup's damage to them, and Pelakka
Predation // Pelakka Caverns played by its land face, a land alone on the
battlefield, and cast by its sorcery face, and Steam Clean cast as an
Adventure, bouncing Grizzly Bears into exile and the Scalding Viper cast
from there, and Delver of Secrets transforming into a 3/2 of mana value
1 when the card it reveals is an instant and staying a 1/1 otherwise,
and Vesuva entering tapped as a Cloudpost, a Locus each Cloudpost
counts, or untapped as itself, and as a Glimmerpost gaining the life
its trigger counts, and Thespian's Stage becoming a Cloudpost that keeps
its copy ability, and Goblin Cadets, blocked, triggering once and going
to its attacker's opponent, out of combat, and Prismatic Omen making
Forests Mountains and Islands, and two Valakuts entering at once
triggering four times, and Sleight of Hand bottoming the card not
chosen and Strategic Planning putting the two not chosen into the
graveyard, and Elephant Grass's cumulative upkeep asking {1}, then {2}
and sacrificed, and its "can't attack you" refusing Walking Corpse and
taxing Grizzly Bears {2}, and Eternal Dragon's plainscycling finding a
Plains, revealed, for the hand, and Powder Keg with one fuse counter
destroying Raging Goblin and not Grizzly Bears. `tests/oracle.rs` reads Skyknight Squire flying
and a Knight from its third +1/+1 counter.

### MTG Arena

Arena's own client logs are the second source of real games, and the
first that says what is true rather than only what was done (`arena`).
With detailed logging on, `Player.log` holds every message Arena's rules
engine sent the client: each game state, whole or as a diff, with typed
annotations of what changed. `arena::import` rebuilds the board from them
and reads each match into the same `log::Match` a Magic Online log gives
(a land played, a spell cast with its targets, an attack, a trigger),
plus each deck's size (40 in Limited) and, at each turn's first main
phase, a `log::Event::State`: every player's life, their hand, library
and graveyard, and the permanents they control. The replay checks the
engine's game against each one and stops at the first that differs as
`Divergence::Disagrees { what }`. The watcher's client shows only what
they saw (CR 402.3), so an opponent's hand is a count. The watcher is the
seat the GRE's messages went to alone (`systemSeatIds`; a timer or a die
roll goes to both); the room's `reservedPlayers` seat both players and
say nothing of whose client it is, so they only check the watcher sits
at the table. A match whose messages go to no one seat
(`Malformed::NoWatcher`), to both (`WatcherSeats`) or to a seat no
player has (`WatcherNotSeated`) is refused, never given a watcher. A
connection's answer names no match and comes before the match's first
state, so `split` files it with the next match, and an import reads one
with no message after it as the next match's: pulls before that filed
it under the match before, and 3 of the 14 matches end on one for the
other seat.

- `chancellor-logs arena pull [--host saturn]` reads Arena's
  `Player-prev.log` and `Player.log` over ssh with `cat` (nothing on the
  host is written), splits them per match into
  `~/.cache/chancellor/arena/matches/<match id>.jsonl`, merged with what an
  earlier pull kept, and reads Arena's card database
  (`Raw_CardDatabase_*.mtga`, SQLite) into `cards.tsv` when its hash
  changes. The logs carry screen names and account ids, so like PDBot's
  they are never committed.
- `chancellor-logs coverage --arena` and `replay --arena` read the Arena
  cache the way the bare commands read Magic Online's. An Arena game is
  replayed whatever Insight reads of it: a card it can't read is refused
  by name at the line that needs it.
- `chancellor-logs arena show MATCH` prints a match's games as lines,
  with each state.
- `chancellor-logs arena fixture MATCH --game N --states K --out PREFIX`
  cuts a match down to a test fixture: only the fields an import reads,
  players as `P1` and `P2`, the match id replaced by
  `arena::FIXTURE_MATCH`, and the card database rows it names.
  `tests/arena/` holds a Traditional Ladder game and a Premier Draft game
  made this way, which `tests/arena.rs` reads and replays.

**Of 16 games in 14 matches (10 Constructed, 6 Limited), all 16 parse
into events whole and Insight reads every card in 4 (all Constructed);
the replay follows 244 of their 1,613 lines (15.13%) and none to the end,
every stop but one a refusal (Station, 4 games), the other a turn line
the engine doesn't reach (`Unlogged`), and no state it reaches disagrees
with the engine**, measured 2026-12-21. Every match's messages go to one
seat, 6 matches seat 1's and 8 seat 2's. The worklist is led
by Captain James T. Kirk and Common Goal, 4 games each.
The Magic Online replay is unchanged by the import: its `--json` run was
byte for byte main's.

### Commander

`replay --commander` plays PDBot's Commander rooms' games as Commander
games (CR 903), three or four players each:

- The players sit in the order of the first round of turns, the one who
  chose to play first leading (CR 101.4, 103.1); a game whose first round
  misses a player who left before their turn stops at the setup
  (`TurnOrder`), since their seat is unknown. The log numbers each
  player's turns, and with players gone the engine's count of turns is the
  log's turn lines so far (CR 800.4k).
- Each player starts at 40 life (CR 903.7), the commanders their "chooses
  [X] as their commander" line names (two for partners) in the command
  zone (CR 903.6), and a library of 100 hidden cards less those (CR
  903.5a). The first mulligan is free (CR 103.5c).
- A cast of a commander's name casts it from the command zone while it is
  there, with its tax (CR 903.8): no other card of a Commander deck has
  the name (CR 903.5b). A commander put into a graveyard or exile goes
  back to the command zone, which the log never says (CR 903.9a), and
  staying is the way back a later line can need.
- An attack's "is being attacked by" lines, one for each defending player
  printed one after another, are one declaration (CR 508.1b).
- The engine counts the combat damage each commander deals each player
  (`Game::commander_damage`, CR 903.10a), and 21 from one loses the game
  (CR 704.6c). **Each "has been dealt N total damage by P's commander"
  line is a check**: the replay passes on through combat until the
  engine's count is N, and stops as `Disagrees { what: CommanderDamage }`
  if it isn't by combat's end; "loses the game due to being dealt 21 or
  more damage" checks the engine's count is 21 or more and the player out.
- A concession, a disconnection time-out or a loss to inaction has the
  player leave (`Game::concede`, CR 104.3a, 800.4a) and the rest play on;
  "loses the game" and "is now a watcher" after it check they have left,
  and a loss the engine hasn't made yet passes on, this turn, until it
  has. Votes to eject a player are Magic Online's, nothing in the game.

The two-player rooms (Duel Commander, and Commander or Penny Dreadful
Commander with two players) are refused at the setup
(`TwoPlayerCommanderLife`). CR 903.7 sets 40 life in every Commander
game, two-player ones included (CR 903.2), but Duel Commander's own rules
start at 20 and Magic Online's 1v1 room may follow either, and no line of
these logs prints a life total: the 14 two-player games were searched for
one (a loss to life, a total revealed) and only concessions and losses to
commander damage end them. Unlike the two-player replay, a Commander game
is replayed to its first line the log doesn't read or card the engine
refuses, whatever else it names: the games are few and long, and every
commander-damage line before the stop is a check.

**Of the 104 Commander games, 88 are replayed (16 have no first turn);
none to the end, and 1,689 of their 25,256 lines are followed (6.69%).
The one commander-damage line reached agrees with the engine (Magda,
Brazen Outlaw's 2), and 222 lie after their game's stop**, measured
2026-12-21. 28 games stop at the setup: the two-player rooms (14), a
single player named (8), a first round missing a player (3), no
commander line in the log (2) and a log begun late (1). Of the other 60,
52 stop at one of 44 cards the engine or Insight refuses, Restless
Ridgeline in 3 games, Urza's Saga, Treasure Map, Path of Ancestry, Norin
the Wary, Myr Retriever and Land Tax in 2 each and the rest in 1, by node
Insight breaking on the text (8), "no maximum hand size" (3) and a
binder of another target (3) first; 7 at a
line the replay doesn't follow ("plays P4", a cast kicked); and none
diverges. `tests/commander.rs` replays
`tests/commander/three-player.txt`, a real game's first 29 lines cut by
`chancellor-logs fixture` with its players as `P1` to `P3`, to its
commander-damage check, and hand-written games for a concession, a
total the engine disagrees with and the refused setups.

`tests/xmage.rs` plays hand-picked ports of XMage's Commander and
multiplayer rules tests as scripted games, the cases written up in
[`scenarios/commander.md`](scenarios/commander.md) 3–10 and
[`scenarios/multiplayer.md`](scenarios/multiplayer.md): commander cast
and tax with partners, the command-zone return, 21 commander damage
counted per commander, a player leaving (their commander, permanents,
turn, extra turn, a spell's target and the combat damage that isn't
assigned to them, CR 800.4e), and two refusals by name. Each case
follows the CR where XMage doesn't (its 20-life Commander bases, a land
commander played from the command zone).

### The milestone

General features barely move games to the end: the 6,648 games use 4,008
distinct cards, a median of 19 a game and 630 seen once, and a game
finishes only when all of its cards work. Insight's lesson holds here too:
open-ended coverage plateaus, a fixed card pool is doable. So the replay
has a milestone, worked card by card as Insight's round 9 was.

`chancellor-logs milestone --games 500` takes the games the replay plays,
less those that stop at the setup (the log's shape, one player named or a
game begun late, which no work on the engine changes), and chooses 500
greedily: each time the game needing the fewest cards not yet in the
pool, the lowest id on a tie. It writes
[`milestones/replay-500.txt`](milestones/replay-500.txt), Magic Online's
numeric game ids and the sorted card pool, nothing of the logs. `replay`
then reports each milestone apart: its games to the end, its lines
followed, and its stops ranked by games, each naming the card and node.

**replay-500 is 500 games and 804 cards.** At its writing
(2026-11-02) **20 of them replayed to the end and 24.53% of their lines
were followed** (7,766 of 31,659); the top of its worklist was Mox
Diamond's replacement effect (19 games), Fanatic of Rhonas's "only if"
mana ability, Hired Claw's attack trigger and Portent's delayed draw (15
each), and Cabal Therapy's named card (13).

`chancellor-logs milestone --commander` writes the Commander milestone,
[`milestones/commander-60.txt`](milestones/commander-60.txt): every
cached game of PDBot's Commander rooms that `replay --commander` plays
past the setup, there being too few to choose among. `replay --commander`
reports it as `replay` does replay-500, with its commander-damage checks
(CR 903.10a), and `gate` holds it to a `replay --commander --json` run
the way it holds replay-500 to a `replay --json` one; each run reports
only the milestone whose games it plays. **commander-60 is 60 games and
2,614 cards. At its writing (2026-12-20) 14 of the games parse into
events whole and Insight reads every card in 1; none replays to the end,
1,683 of their 21,478 lines are followed (7.84%), and of their 203
commander-damage lines the 1 reached agrees with the engine and none
diverges**, the other 202 lying after their game's stop. The top of its
worklist is Restless Ridgeline's binder of another target and a land
played as a player's name ("plays P4"), 3 games each, then Land Tax, Myr
Retriever, Norin the Wary, Path of Ancestry, Treasure Map and Urza's Saga
(2 each), and none of its games diverges. Howling Moon's "Whenever an opponent casts their second spell each turn"
triggered on an opponent's first spell, the "second" lost in lowering; a
cast trigger now counts the caster's spells this turn that its filter
matches, "their second spell each turn" and "your first spell during
each opponent's turn" alike, and refuses any other count by name.

Worked card by card from there, **on 2027-01-02 371 of the 500 replay to
the end and 88.57% of their lines are followed** (28,039 of 31,659), 3
of them relying on a land the log never names (2 to the end) and 18 on a
card no one named in a graveyard having no ability there (8 to the end),
and 424 games have no card the engine refuses before any game (from 21). The
general rules each card needed, in the order the worklist asked:
protection and the keywords the layers name; cost changes (Thalia, Goblin
Warchief); "for each" sizes counted on resolution (Goblin Piledriver);
activated abilities with targets and mana costs (Mogg Fanatic, Rishadan
Port); a land becoming a creature until end of turn (Mishra's Factory);
mana abilities that cost mana (filter lands, Signets) or count what you
control (Fanatic of Rhonas); triggers on anyone's spell (Eidolon of the
Great Revel); shroud, hexproof, indestructible and shadow; mana added by
a spell (Dark Ritual); instructions on each permanent a filter matches
(Thalia's Lieutenant, Pyroclasm, Wrath of God); cycling; attacking with
a creature type (Hired Claw); delayed triggers (Portent); a discard
instead of entering (Mox Diamond); revealed cards a filter sorts (Goblin
Ringleader); alternative costs and flashback, a card name chosen and a
hand revealed (Cabal Therapy); training (Hopeful Initiate); an
intervening "if" (Valakut); "then if you control" (Fabled Passage); draw
triggers (Razorkin Needlehead); mana abilities costing a counter, once
each turn (Wall of Roots), or a sacrifice (Skirk Prospector); damage a
source you control deals an opponent, a spell's too (Quest for Pure
Flame), and piles an opponent separates, cards revealed that no
one names left hidden and a hidden card in a graveyard refused (Fact or
Fiction); void's "if a nonland permanent left the battlefield this
turn", the permanents that left as they last existed there, and an
"instead" said in a paragraph of its own (CR 207.2c, 608.2h: Plasma
Bolt); Phyrexian mana, each symbol paid with one mana of its colour or
2 life, while the player has that much (CR 107.4f, 119.4: Vault Skirge,
Dismember, Phyrexian Metamorph); exile until this leaves the
battlefield, what it exiled returning as it leaves (CR 610.3: Sheltered
by Ghosts, Glass Casket, Banisher Priest); a card no one named in a
graveyard presumed by the replay to have no ability that works there,
named when a line exiles or casts it from there, and refused when a
count by name, a target or that naming would read what it is, or once
its owner has shown a card whose ability works from a graveyard unseen
by the log, as Anger's haste does (CR 404.2,
113.6b: Strategic Planning's milled cards, Fact or Fiction's pile, a
countered face-down spell, whose 8 games go on, one to the end); the beginning of combat (Luminarch
Aspirant); becoming tapped
(City of Brass); mana of a colour chosen as an instruction resolves
(Outcaster Trailblazer); "unless" paid or not (Mana Leak, echo); a
cycling trigger and an X counted (Gempalm Incinerator); entering with
counters and a mana ability taking one off (Gemstone Mine); another land
a turn (Exploration); an activated ability limited to once a turn and
to an opponent having lost life (Hired Claw); a cost change for each
permanent during its controller's turn (Temur Battlecrier); "for each
land card discarded this way" (Gerrard's Verdict); kicker and "if this
spell was kicked", with Insight reading "it deals 4 damage instead" as
the spell's damage, not its target's (Burst Lightning); Auras cast
targeting what they enchant, attached as they resolve and put into the
graveyard when what they enchant is gone, and a triggered mana ability
(Wild Growth); a draw step "may" drawing more, a choice of the cards
drawn this turn and "for each of those cards, pay 4 life or" put it
back, with Insight reading "the card" as the loop's one card (Sylvan
Library); equip, an ability activated only as a sorcery, attaching its
Equipment, which comes off a creature gone or no longer one (Leyline
Axe); a card revealed from the opening hand for a delayed trigger at the
first upkeep, and tokens counted as they are made (Chancellor of the
Forge); a search for up to two, none finding what one before found
(Flare of Cultivation); a number of cards drawn counted as it
resolves, of cards in graveyards by name (Accumulated Knowledge), and
threshold's "as long as there are seven or more cards in your
graveyard", the layers reading each graveyard's size (Nimble Mongoose);
returning permanents to hand as an alternative cost (Gush); a creature
type chosen as a permanent enters, which "the chosen type" in its
abilities reads, and "your opponents control" (Engineered Plague, Plague
Engineer); morph, cast face down as a nameless 2/2 and turned face up as
a special action, "whenever this creature deals damage" (Exalted Angel),
"when this creature is turned face up" and a target that is any of
several types, "artifact or enchantment" (Nantuko Vigilante, which
Naturalize and Disenchant read through too); an "unless" paid by
discarding a card or sacrificing creatures of a total power (Masticore,
Phyrexian Dreadnought), and a player's draw step skipped, their shroud
and all damage to them prevented (Solitary Confinement); a card's faces
read apart, the one up the card's state, a modal double-faced card
played or cast by either (Hagra Broodpit, Pelakka Caverns), an Adventure
exiled as it resolves and its creature cast from exile, and "return
target nonland permanent" (Scalding Viper // Steam Clean); transforming,
an ability on the face it is printed on, and a card looked at then
revealed (Delver of Secrets); a copy's copiable values as layer 1,
entering as a copy and becoming one (Vesuva, Thespian's Stage), and "1
life for each Locus" (Glimmerpost); an activated ability costing a
discard of a card a filter matches or cards exiled from a graveyard
(Survival of the Fittest, Grim Lavamancer, Psychatog); suspend, its time
counters and the cast as the last goes (Rift Bolt, Search for Tomorrow,
Ancestral Vision, Profane Tutor); an ability on the stack as a target,
countered (Stifle); counters removed from its source as an activated
ability's cost (Triskelion); power-up and keyword counters
(Quicksilver); a trigger on either of two events, once for an event
that is both, blocking and becoming blocked, and control changed in
layer 2, which removes a creature from combat (Goblin Cadets); every
basic land type added in layer 4, with each one's mana ability, and the
permanents one instruction puts onto the battlefield entering at once,
each seeing the others enter (Prismatic Omen, and two Valakuts Hour of
Promise finds triggering four times); a static ability existing as long
as its permanent has so many counters of a kind (Skyknight Squire); the
cards looked at put on the bottom with no order said (Sleight of Hand)
or into a graveyard (Strategic Planning); cumulative upkeep, an age
counter and then its cost asked once for each (CR 702.24a), and a
static's restriction on attacking its controller, or its cost to,
checked as attackers are declared and paid before they attack (CR
508.1c, 508.1h–j: Elephant Grass's "Black creatures can't attack you"
and {2} for each nonblack attacker); typecycling, its search for a card
of its type revealed into the hand (CR 702.29e: Eternal Dragon's
plainscycling; a card type or supertype as that, not a subtype); a mana value compared with an amount counted as the
instruction is followed, the counters on its source as it last existed
(CR 608.2h: Powder Keg destroying each artifact and creature of mana
value equal to its fuse counters, sacrificed to pay); the beginning of
the second main phase (CR 505.1b), an intervening "if this creature is
tapped", "up to one target", which may be none (CR 115.6), a target card
in a graveyard (CR 115.2), and the cards an object's own abilities exile
linked to it, which "exiled with this creature" counts (CR 607.2a:
Veteran Survivor, and Withered Wretch's "exile target card from a
graveyard"); a target by its mana value, or one an opponent controls
(CR 202.3: Smother); damage to each player, each counting for
themselves what "that player controls" (CR 120.2b: Price of Progress);
a cost change for spells with flash, which the same spells can't be
countered beside (CR 702.8a, 101.2: Cunning Nightbonder); a modal
spell's "choose one", its mode announced first and only one whose
targets can be chosen offered, a mode the engine can't run refused as
it is chosen (CR 601.2b, 700.2a: Boros Charm, Red Elemental Blast);
"if it's blue" of a target, read as the spell resolves (CR 608.2c:
Pyroblast and Hydroblast, either mode); a characteristic-defining
power and toughness in layer 7a, counted as the layers reach it (CR
604.3, 613.4a: Tarmogoyf's card types in all graveyards, Terravore's
land cards, and the game refused while a graveyard holds a card it
can't see, rather than counted low); landwalk, no block while the defending player controls a
land of its type (CR 702.14c: Goblin King's mountainwalk); "whenever
you attack" (CR 508.3d), tokens put onto the battlefield tapped and
attacking each opponent, attacking but never attacked (CR 508.4), and a
printed star counted as 0 until layer 7a sets it, so a "*/4" keeps its 4
(CR 208.2a: Adeline, Resplendent Cathar); ward of generic mana,
printed or granted, triggering as an opponent's spell or ability
targets the permanent and countering it unless that player pays (CR
702.21a: Flowering of the White Tree); damage dealt to an opponent as
a trigger, "that player" the one dealt it, and a discard at random,
chance's pick that a replay takes from its log (CR 510.2, 701.9b:
Hypnotic Specter); an ability that works from its card's graveyard,
triggering there at a step's beginning (CR 113.6m: Squee, Goblin
Nabob's return), and the game refused while a card it can't run has
one there (CR 113.6b: Anger, Wonder, Bridge from Below), which took 27
lines and one game to the end that went on without them; plot, a
special action in its owner's main phase with the stack empty, exiling
the card for its plot cost, and the plotted card cast from exile
without paying its mana cost in a main phase of a later turn, a card
exiled anew being no longer plotted (CR 702.170a–d, 116.2k, 400.7:
Outcaster Trailblazer, whose 13 games now stop at other cards,
Phantasmal Image's and Phyrexian Metamorph's copy in 4 of them); a
copy's exceptions as part of its copiable values, a type "in addition
to its other types" added where its type line spells it, a creature
type only to a creature, and a quoted ability it "has" added to its
text, and "when this creature becomes the target of a spell or
ability", once however many of one spell's slots name it (CR 707.9a–b,
205.1b, 205.3d, 603.2c: Phantasmal Image, whose 6 games now stop at
other cards, Phyrexian Metamorph's Phyrexian mana in 2); a player's
graveyard exiled, each card linked to the permanent whose ability
exiled it and a commander among them free to go to the command zone
(CR 701.13a, 406.2, 607.2a, 903.9a: Tormod's Crypt, whose 4 games go on,
two of them to the end, and Bojuka Bog); cards drawn and life lost by an
X a "where X is" counts (CR 107.3i, 608.2h: Graveborn Muse, whose 5
games go on, two of them to the end); each opponent exiling a card of
their choosing from their hand, chosen in APNAP order and exiled at once
(CR 101.4: Yarok's Fenlurker, whose 4 games go on, to Geralf's
Messenger's undying, Escape to the Wilds, a "chooses" line and Quest for
Pure Flame); a creature's own "can't attack", "can't block" or "can't
attack or block", unless you control enough of something (CR 508.1c,
509.1b: Topiary Stomper, Bloodsoaked Champion, Scrapheap Scrounger and
War Falcon, whose 12 games go on); "untap up to three lands", chosen
by its controller among the tapped lands as it resolves (CR 608.2d,
701.26b: Frantic Search, whose 5 games go on, one to the end); "if
any source you control would deal damage to a permanent or player this
turn, it deals double that damage instead", a replacement effect on
every damage its controller's sources deal, a spell's controlled by its
caster, ending in cleanup (CR 614.1a, 112.2, 514.2: Quest for Pure
Flame, whose 7 games go on, four to the end, the rest stopping at
Plasma Bolt and Stomp); sneak, cast for its cost in its caster's
declare blockers step by returning an unblocked creature of theirs to
hand, a permanent spell's sneak carried and never offered until it can
enter attacking (CR 702.190a–b, 509.1h), and "put up to two creature
cards with total mana value 6 or less from among them onto the
battlefield", the rest on the bottom in a random order (CR 202.3:
Michelangelo's Technique, whose 7 games go on, one to the end, two to
Devastating Onslaught, one to Magmatic Hellkite and three to a card no
line names entering); provoke, a requirement on blocking that a
declaration must obey as often as it can without breaking a
restriction, its target untapped, and "defending player" the one the
creature attacked (CR 702.39a, 509.1c, 508.5), and "prevent all combat
damage that would be dealt to and dealt by this creature this turn", a
shield ending in cleanup (CR 615.1, 615.6, 514.2: Deftblade Elite,
whose 5 games go on, one to the end, the rest to Kor Spiritdancer,
Student of Warfare's levels, Benevolent Bodyguard and Lurrus's
companion line); a card a modal spell's mode finds, which Insight binds
around all the modes, bound in the modes that read it and bound to
nothing in the others, and "Otherwise, …" after an "if" of a card, or after
several of one card, the answer they gave (none held) and not asked again, nothing found being no card
that matches and a hidden card, an unread one or several refused
(CR 700.2c, 608.2c, 701.23b: Archdruid's Charm, whose 5 games go on,
one to Valakut's triggers off Hour of Promise, which gives up going back
before trying two more Valakuts and replays past them when they are
forced, one to Blast Zone's X, one to See Beyond, one to Escape to the
Wilds and one to Titania's Command's "choose two"; Coiling Oracle,
Thrasios, Zoologist, Call of the Wild, Lurking Predators, Neurok
Familiar, Skyward Eye Prophets and Bison Whistle run with it); an
alternative cost exiling a card from the hand, and a spell's X set by
it, the mana value of the card exiled, which "+X/+0" or "-X/-X" until
end of turn applies that many times and anything reading an X no cost
set refuses (CR 118.9, 107.3a, 601.2h: Blazing Shoal and Sickening
Shoal, whose 7 games go on, two to the end, the rest to Fury of the
Horde, Shriekmaw's evoke, Geralf's Messenger's undying, Raubahn's ward
and Wayward Guide-Beast); a spell countered, which the engine records
with the card that countered it, the log's "counters [X] with [Y]"
followed by resolving the stack until a spell of that name has been
countered by that card, and stopping where it hasn't (CR 701.6a: Mana
Leak, Spell Snare, Spell Pierce, Archmage's Charm and Disdainful
Stroke, whose 36 games go on, one to the end and the rest to other
cards, Malcolm's discard in 3, Cascading Cataracts' mana in 3,
Snapcaster Mage, Deduce and Swift Response in 2 each; Quest for Pure
Flame's 4 to Shark Typhoon, Swift Response, Stomp and Malcolm); "discard
a card" bound for what follows, an "if" over the counters on the
permanent counted as it resolves, and a card cast while an instruction
resolves read and refused by name as it is reached (CR 701.9b, 608.2h,
608.2g: Malcolm, Alluring Scoundrel, whose 5 games go on to other cards,
Aang's Iceberg in 2, Chrome Host Seedshark, Choking Tethers and
Spectacular Pileup, none reaching its free cast at four chorus
counters); an activated ability limited to when a condition holds,
offered only while it does: threshold's seven cards in its controller's
graveyard and "an opponent controls more lands than you" (CR 602.5:
Barbarian Ring and Weathered Wayfarer, whose 6 games go on, two to the
end, the rest to Ramosian Sergeant, Reckless Abandon, Ravenous Baloth
and a cast the replay doesn't follow); an {X} in an activation cost, X
announced as the ability is activated, each {X} that much generic mana,
and the ability's instructions reading it, "put X charge counters" too
(CR 107.3a, 107.3k, 107.4b: Pernicious Deed and Blast Zone, whose 6
games go on, one to the end, two to Blast Zone's refused "Destroy each
nonland permanent", the rest to Arch of Orazca, Ravenous Baloth and
Siege-Gang Commander); a target creature card from a graveyard put
onto the battlefield under its caster's control, and the life lost by
that card's mana value as it was in the graveyard, whatever it entered
as a copy of (CR 110.2a, 608.2h: Reanimate, whose 3 games go on, two to
the end and one to Ghastly Demise); "target attacking creature" read
from combat, a permanent put on the bottom of its owner's library, and
"its controller gains life equal to its toughness" as it last existed,
the log's line for the move followed by resolving until the card is
newly at that end of a library, the top too since Azorius Charm
(CR 508.1k, 400.3, 608.2h: Condemn, whose 3 games go on to Damn's
overload, Jirina and Plunder the Trollshaws); an activated ability's
cost sacrificing other permanents a filter matches, the source among
them, paid after its mana so a creature tapped for that mana can be one,
and no mana ability offered toward it that would sacrifice what the
cost still needs (CR 602.2b, 601.2g–h, 701.21a, 734.1: Siege-Gang
Commander, Ravenous Baloth, Goblin Sledder and Dust Bowl, whose 7 games
go on, two to the end, three to Chain of Vapor, Recurring Nightmare and
Tempting Wurm, and two to lines the replay doesn't follow, a trigger
removed for want of targets and a land played); "damage can't be
prevented this turn", the prevention effects applying and preventing
nothing until cleanup, and "whenever this creature becomes the target of
a spell" apart from a spell or ability, "that spell's controller" the
one whose spell targeted it (CR 615.12, 514.2, 603.2c, 115.1: Bonecrusher
Giant // Stomp, whose 3 games go on, two to the end and one to Senu,
Keen-Eyed Protector); an "if" comparing two amounts as the spell
resolves, a target permanent's power, toughness or mana value among
them, a negative power compared as it is and an amount of a target gone
not found, so what it guards isn't done (CR 608.2h, 107.1b, 608.2b:
Ghastly Demise against the cards in its caster's graveyard, Overload's
mana value 2 or less or 5 if kicked, whose 11 games go on, three to the
end and three to Cursed Scroll); ward of life, a number or the
permanent's power as the ward resolves, the replay taking it unpaid
unless a later line needs it paid, "attach up to one target Equipment
you control to target attacking creature", an Equipment moving only onto
a creature it could equip, and "up to one target" permanent, left empty
dealt no damage (CR 702.21a–b, 119.4, 701.3a–b, 301.5c, 115.6: Raubahn,
Bull of Ala Mhigo, whose 17 games go on, one to the end and two each to
Dragonfire Blade, Kellan, Planar Trailblazer and Heartless Act, and Zul
Ashur, Lich Lord's one to the end); a trigger whose event says whose
turn it happens in, "whenever you cast a spell during an opponent's
turn", checked as it happens and never again (CR 603.2: Brineborn
Cutthroat, whose 4 games go on, to Cascading Cataracts's mana, Sword of
Fire and Ice, Enduring Curiosity and a discard to Disfigure's line); a
mana ability's own "instead" once its controller has played a land this
turn (CR 305.4, 614.15: River of Tears, in no milestone game but 3 of
the rest); and "three mana of any one color" (CR 106.1a: Lotus Bloom,
whose 3 games go on, one to the end and the others to Atarka's Command
and Professional Face-Breaker); and each opponent putting any number of
the cards of their hand a filter matches onto the battlefield, chosen in
APNAP order, none included, and entering at once under the control of the
player who put each (CR 107.1c, 101.4, 110.2a: Tempting Wurm, whose 6
games go on, four to the end, one to Phyrexian Negator and one to
Anger), and "each player may put a … card", up to one each (CR 608.2d:
Show and Tell, whose game replays to the end), with a card chosen whose
characteristics the layers can't read refused by name, never taken for
one the filter doesn't match; and cards exiled from the top of a library
that their caster may play until the end of their next turn, a land as a
land play and a spell as its type allows, with another land this turn
(CR 406.3, 611.2a, 305.2a, 514.2: Escape to the Wilds, whose 5 games go
on, three to the end, one to Titania's Command and one to Valakut's
triggers off a Nature's Lore and a Fabled Passage whose finds it gives
up going back before trying, and replays to the end with them forced);
and a player sacrificing that many permanents of their choice as an
instruction resolves, asked even when every one of them goes, as many as
they have (CR 701.21a, 101.3), a "may"'s sacrifice refused, since fewer
than it says wouldn't pay for its "if you do", and annihilator's defending
player the one it attacked, though it has left combat (CR 702.86a, 508.5:
Phyrexian Negator, whose 3 games go on, two to the end and one to Basking
Rootwalla's madness, Diabolic Edict, and Chain of Vapor refused by name);
and evoke, a card cast from a hand for its evoke cost and sacrificed as
the permanent it became enters, which no later object of the card is,
and "when you cast this spell", triggering from the stack, never for a
spell cast face down (CR 702.74a, 113.6k, 400.7, 708.2: Nulldrifter,
whose 6 games go on, one to the end, the rest to Devastating Onslaught,
Combustible Gearhulk, Phyrexian Obliterator, Shark Typhoon and Forbid's
buyback); and madness, a discard of a card with it replaced by exile and
its trigger from there, its owner casting it for its madness cost as the
trigger resolves, or not, when it goes to the graveyard, the active
player getting priority after such a cast and a cleanup step's trigger
giving priority there, a card the engine refuses that has madness
refused as it is discarded, and one with no legal target not cast (CR
702.35a, 608.2g, 117.3b, 514.3a, 601.2c: Basking Rootwalla, whose 5 games go on, one to the end, the rest to
Circular Logic, Genesis (2) and Opposition; and Psychatog's discard of a
Circular Logic, refused there now, which went to the graveyard before);
and a card bound for an instruction that no search finds refused by
name, where it had resolved to nothing (CR 400.11, 400.11a: Living
Wish's card from outside the game, whose 2 games stop at it a line
earlier); and "you may reveal a Dinosaur or land card from among them and
put it into your hand", a choice of up to one card of those looked at
that the filter matches, none the "may" declined, the "may" folded into
the choice so a card chosen and kept back can't be (CR 609.3, 701.20a:
Commune with Dinosaurs, whose 3 games go on to Tail the Suspect,
Unmoored Ego and Magmatic Hellkite; Ancient Stirrings, Peer Through
Depths and Grisly Salvage run too); and "unless its controller pays {1}
for each card in your graveyard", the mana once for each card in the
counterspell's controller's graveyard as it resolves, hidden cards
counted too (CR 608.2h, 118.12a: Circular Logic); and "a spell that's
white, blue, black, or red", the colours said after the noun as they
would be before it (CR 105.2, 601.2i: Quirion Dryad, whose 3 games go on,
two to the end and one to Snuff Out); "whenever this or another black
creature you control enters", one ability triggering on either, once for
an event that is both, and "each opponent loses 1 life", each opponent
still in the game (CR 603.2c, 119.3, 800.4a: Ayara, First of Locthwain,
whose 4 games go on to Reactor Raid, Phyrexian Obliterator's damage
trigger, Arahbo and a choice the replay doesn't follow; Plague Belcher,
whose game goes on to Wight of the Reliquary); and a card's own "you
may cast this card from your graveyard as long as you control a
Zombie", cast for its mana cost as its type allows while its owner
controls one, by what each permanent is (CR 601.3, 113.6f:
Gravecrawler, whose 4 games go on to Oath of Nissa, Headless Rider,
Cascading Cataracts and Underworld Breach); "Activate only as a sorcery"
on any activated ability, a cost returning its source to its owner's
hand, which can't then be the creature the same cost sacrifices, and
"return target creature card from your graveyard to the battlefield"
under the control of the player following it, an Aura returned that way
refused, as an ability whose source a cost sacrifices beside a target in
a graveyard and one moving its own card out of a graveyard are (CR
602.5d, 601.2h, 110.2a, 303.4f, 113.6m: Recurring Nightmare, whose 3
games replay to the end); and a static that says it works while its card
is in its owner's graveyard, "you" being that owner and its timestamp the
one the card got entering the graveyard, refused where it reads its card
as a permanent (CR 113.6b, 109.4, 109.5, 613.7a, 613.7d: Wonder, whose 5
games go on, four to the end and one to Gaea's Blessing, and Anger, whose
2 go on, now both to the end); and an ability's cost returning a permanent to its
owner's hand, the one the line before names, and a permanent no cost can
return a divergence (CR 602.2b, 601.2h: Quirion Ranger, Wirewood
Symbiote, whose 9 games go on, 4 to the end, one with Gaea's Cradle
below); and a mana ability's cost tapping untapped permanents besides its
source, any it controls that the cost's filter matches, its source among
them unless the cost's {T} taps it already, sick creatures too, and no
permanent tapped by two activations of one payment (CR 602.2b, 701.26a,
302.6, 106.12: Birchlore Rangers, whose 3 games now finish, and Heritage
Druid); and undying and persist, a creature's own trigger as it dies
read with its intervening "if" from it as it last existed, as every
"dies" trigger's now is, returning the card it became in the graveyard
and no later one under its owner's control with the counter on it as it
enters, a choice as it enters or a noncreature with either refused by
name, and +1/+1 and -1/-1 counters removed in pairs (CR 702.93a,
702.79a, 603.4, 603.10a, 400.7e, 122.6, 704.5q: Geralf's Messenger,
whose 3 games go on, one to the end, and Kitchen Finks); and a spell's
additional cost, added to its mana cost or to the alternative cost it is
cast for, and to madness's, a cast offered only when it can be paid and
one face down paying none, an alternative moving what the additional
cost moves too left dormant and an additional cost of mana, a second one
or one on a card cast for free refused by name (CR 118.8, 601.2f,
601.2h, 118.9d, 702.37c: Reckless Abandon and Shard Volley, whose 6 games
go on, 3 to the end); and "add X mana of any one color, where X is" a
count, one way for each color, all X of it that one, any other "where X
is" mana left unoffered, and a source like it never tapped first in a
color no line names before a cost returns what it counts (CR 106.1a,
107.3, 605.3b: Sanctum Weaver, which lets Phyrexian Obliterator's game
961760048 past Solitary Confinement); and "whenever a source deals
damage to this creature", once for each source that deals it damage at
once, that source's amount, "that source's controller" read as the
trigger resolves, a permanent's now or as it last existed and a spell's
its caster, a narrower source refused by name (CR 120.2, 603.2c, 510.2,
608.2h: Phyrexian Obliterator, whose 4 games go on). And a bare plural,
Soltari Champion's "other creatures you control get +1/+1 until end of
turn" and Basri, Tomorrow's Champion's "Cats you control gain hexproof
and indestructible until end of turn", each permanent its filter matches
as the instruction resolves (CR 611.2c: those two and Jirina, Dauntless
General). And "deals 3
damage to each opponent", each of its controller's opponents still in
the game, every other player (CR 102.2, 806.1, 120.3a: Atarka's Command's
mode, and Ramunap Ruins's sacrifice ability, which now runs whole in Loam). And "Choose two —",
each pair of modes its caster may choose, their instructions in the order
written and their targets their own, offered only where the pair's
targets can all be chosen, a pair whose modes would share one target slot
refused by name, and the log's modes read from the cast line or the
"Chosen mode:" lines after it (CR 700.2a, 700.2c, 700.2d, 608.2c:
Kolaghan's, Atarka's and Titania's Command, whose 4 games go to the end
and 2 to a filter of alternatives in Titania's). And "When a legendary
creature you control attacks and isn't blocked, if this card is exiled,
put it onto the battlefield attacking": a trigger once every defending
player has declared blockers, for each attacker none was declared for;
an intervening "if" saying its card is exiled, so the ability works
only there, checked again as it resolves against the card's exile
timestamp, a card that left and came back being a new object; and the
card entering attacking the one defending player, unblocked, a choice
among several refused by name; with Senu's "{T}, Exile Senu" as an activation
cost (CR 509.1h, 509.3g, 113.6b, 603.4, 400.7, 508.4, 508.4d, 802.2,
602.2b: Senu, Keen-Eyed Protector, whose 4 games go on, one to the
end). And "This creature can't attack unless you've cast a creature spell
this turn": a record of the spells each player has cast this turn, as
their cards were printed, cleared as a turn begins, so a mana value it
would compare, which an X on the stack sets, is refused (CR 508.1c,
601.2i, 202.3e: Mogg Conscripts, whose 3 games go on, one to the end).
And a predefined token, a Treasure, Food, Gold, Shard, Clue, Blood,
Powerstone, Map, Junk, Lander or Mutagen, made with the one ability CR
111.10 gives it and named for its type and "Token" (CR 111.4), and one
its effect adds to, or of a definition not read yet, refused by name
(Restless Anchorage's Map, whose 4 games go on, and Blood Fountain's
Blood, whose game goes to the end). And "That artifact deals damage equal
to its mana value to this creature": damage another object deals, a
target permanent as it is now or last existed, its controller then the
damage's, and nothing dealt if that target is illegal; one dealt to each,
or by an object a filter narrows, refused by name (CR 120.2b, 608.2h,
608.2b, 400.7: Goblin Tinkerer, whose 3 games go to the end).
And heroic's "Whenever you cast a spell that targets this creature": a
cast trigger that reads the targets the spell was cast with, once however
many of its slots name the permanent, and "prevent all damage that would
be dealt to it this turn", a shield on all damage to one object, combat
or not; a copy "except it has this ability" made by a triggered ability
keeps that ability's line, and a copy the engine can't make is refused,
never left uncopied (CR 601.2c, 601.2i, 603.2c, 615.1, 615.6, 514.2,
707.9a: Favored Hoplite, whose 3 games go on, one to the end).
And "This creature gets +1/+1 for each creature card in your graveyard":
a bonus once for each thing a count finds, counted as layer 7c is
reached, the cards of a graveyard by their owner and "your" the
ability's controller; a count of permanents by their power, and a
hidden card in a graveyard, refused by name (CR 613.4c, 611.3a, 109.5,
404.1: Wight of the Reliquary, whose 4 games go on).
And "This creature gets +2/+2 for each Aura attached to it": the
permanents attached to the creature whose static it is, counted the
same way; said of another creature, refused by name (CR 613.4c, 303.4b,
301.5a: Kor Spiritdancer, whose 3 games go on, one to the end).
And "Whenever you cycle or discard another card": a trigger on each card
a player discards, cycling's cost one of them, a cycle and a discard in
one "or" the one event; "one or more cards", a discard read by more than
its kind, and a card the engine can't read whose kind the trigger asks,
refused by name (CR 701.9a, 702.29a, 702.29d, 603.2c: Curator of
Mysteries, Horror of the Broken Lands and Archfiend of Ifnir, whose 6
games go on, one to the end).
And an activated ability's "Sacrifice another creature": a creature of
its controller's other than the permanent whose ability it is, read
against that permanent as the ability is offered and activated (CR
602.2b, 601.2h, 701.21a: Wight of the Reliquary, whose 2 games go on,
one to the end).
And a spell with {X} in its mana cost cast for that cost: its X
announced after its kicker and before its targets, each {X} that much
generic mana, and on the stack its mana value counting the X; cast any
other way, nothing sets its X and what reads one refuses (CR 601.2b,
107.3a, 107.4b, 202.3e: Stroke of Genius, Mind Spring and Sickening
Shoal run, and Devastating Onslaught is refused at its token copies
rather than its cost; no milestone game moves, and 23 lines of the
whole cache do).
And "Add five mana in any combination of colors": each of the 126 ways
to make five mana of the five colors (CR 106.1a, 605.3b: Cascading
Cataracts, whose 4 games go on, one to the end).
And "Create X tokens that are copies of target artifact or creature you
control", each a copy of what it is now, sacrificed at the beginning of
the next end step if still there (CR 111.1, 707.2, 513.2, 603.7c:
Devastating Onslaught: of its 5 games one goes to the end and one on,
and three stop at its cost, two of them the replay's search).
And a Siege: it enters with its printed defense in defense counters, its
controller's one opponent its protector, damage dealt to it removes that
many, and its last one removed it is refused by name, since casting it
transformed isn't run yet; a battle of no Siege type and a Siege with
several opponents are refused too, and an attack on a battle is a line
the replay doesn't follow yet (CR 310.4b, 310.12a, 120.3h, 310.12b,
704.5v); and "a permanent card", nothing more said of
it, any card of a permanent type, where it had matched none (CR 110.4a:
Invasion of Ixalan, whose 5 games go on, two to the end).
And a companion: revealed before the game, which the log never prints
but the line putting it into its owner's hand names, and put there for
{3} in its owner's main phase with the stack empty, once a game (CR
702.139a, 116.2g); and a permanent's permission to cast a spell from its
controller's graveyard once in each of their turns, "a permanent spell"
any of the permanent types, one with {X} refused by name since the
permission would bound its X, and a card two permissions allow a line
the replay doesn't follow (CR 601.3, 110.4b, 202.3e: Lurrus of the
Dream-Den, whose 4 games go on, none to the end).
And an "instead" asked as its spell resolves, the instruction it replaces
followed only when it doesn't hold: fateful hour's life total, refused
after an instruction that could change it, and "if this spell was cast
from a graveyard", the stack recording the zone each spell was cast from
(CR 614.1a, 608.2c, 207.2c, 601.2a: Gather the Townsfolk and Plunder the
Trollshaws, whose 6 games go on, one to the end).
And a colour chosen as an instruction resolves, which the objects it
affects gain protection from until end of turn, refused where anything
else reads it (CR 105.4, 608.2d, 702.16a: Brave the Elements and
Benevolent Bodyguard, whose 5 games go on, three to the end); and a
spell or ability that leaves the stack with every target illegal,
counting an "up to one" slot left empty as none, recorded as it leaves
(CR 608.2b, 115.6).
And gift, an opponent its caster may choose as an additional cost, who
draws a card before the spell's other instructions, and "if the gift was
promised", refused on a permanent and where the promised part targets
(CR 702.174a, 702.174e, 702.174j, 702.174m); a card chosen from a
revealed hand and exiled rather than discarded, "a card" with nothing
more said of it now any card; and a permission to cast an exiled card for
as long as it remains exiled, which plays no land, with mana of any type,
a cost with a Phyrexian symbol refused (CR 701.13a, 611.2a, 116.2a,
601.3, 118.14, 609.4b: Cruelclaw's Heist, whose 6 games go on, three to
the end).
And a permanent "you control" returned to its owner's hand, chosen by its
controller as the instruction resolves, as many as they have, refused
inside a "may" whose "if you do" it pays (CR 608.2d, 400.3, 609.3:
Wayward Guide-Beast, two of whose 3 games go to the end, and the karoo
lands).
And a target player's graveyard exiled bound as "exiled this way", so a
life gained for each card exiled this way counts them, "exiled this way"
refused after more than one instruction that exiles (CR 701.13a, 406.2:
Titania's Command, two of whose 3 games go to the end).
And an enters trigger's intervening "if it was kicked" read of the
kicked spell the permanent was, and of it as it last existed if it has
left as the trigger resolves, refused on any other trigger (CR 603.4,
400.7d, 608.2h: Gatekeeper of Malakir, whose 3 games go on).
And a hand looked at, its hidden cards named by the line that lists them
and left hidden when the log never prints the look (CR 701.20e: Gitaxian
Probe, whose 2 games go to the end).
And entering with a counter for each card of a kind in its controller's
graveyard, counted as it enters, refused when a card there is hidden or
has an ability the engine can't read, which may define what it is, as
changeling does, and when it is returned from the graveyard it counts,
itself among those cards (CR 614.1c, 122.6, 604.3: Diregraf Colossus,
one of whose 2 games goes to the end).
And a land that enters tapped unless its controller reveals a card of a
basic land type from their hand, chosen before it enters, the card
staying in the hand, refused for any other kind of card, which a
changeling's types could match, and for a hand holding a card whose type
line the engine can't read (CR 614.1c, 614.12a, 701.20b, 702.73a:
Fortified Village and Frostboil Snarl, whose 4 games go on to Spider
Umbra, Abundant Growth and Electrodominance); the log never prints the
reveal, so the replay reveals nothing unless a later play can't be made
otherwise, then a card the hand shows or a hidden one named as a land
its player plays in the match, and stops at the land by name when none
explains it.
And the top card of a library exiled face down, which no one may look at
and which has no abilities there, linked to the object whose ability
exiled it, so "put all cards exiled with this creature into their
owners' hands" returns only its own cards, refused with no object;
"Discard your hand" as an activation cost, paid by an empty hand too
and refused beside a target in a graveyard, the cards it discards
named by the run of lines before the activation, one card each, a hand
of another size a divergence (CR 406.3, 406.3a, 607.2a, 701.9a: Bomat
Courier, whose 3 games go on to Shadows' Verdict, Feldon, Ronom
Excavator and Mirrex).
And a quoted mana ability a static grants another object, the object's
own while the static applies, read from the granting source's text,
refused for any other granted ability and for one activated only once
each turn (CR 113.10, 113.7, 613.1f: Abundant Growth, whose 3 games go on
to Ethereal Armor and Sheltered by Ghosts).
And a keyword granted beside a bonus counted for each permanent, in
layer 6 while the count waits for 7c (CR 613.1f, 613.4c: Ethereal
Armor, one of whose 4 games goes to the end and the others on to
Shardmage's Rescue, Secluded Courtyard and Spider Umbra).
And "that spell's mana value" in a cast trigger, the spell's as it was
cast, X its number, read past any binder nearer than the trigger's, and an
X/X token sized by it once as it is made, the trigger's spell filtered by
its own binder rather than matching any spell (CR 202.3e, 608.2h: Shark
Typhoon's cast trigger, whose games still stop at its cycling trigger's X).
And an {X} in a cycling cost, announced as the card is cycled and read by
its "when you cycle this card" trigger, which a cycling cost with no {X}
refuses by name; the log never prints that X, so the replay announces the
most its cycler can pay and goes back down to 0 when a later line can't
be followed (CR 702.29a, 107.3a, 107.3e: Shark Typhoon, one of whose 3
games goes to the end and the others on to Kozilek, Butcher of Truth and
Lamplight Phoenix).
And a "you may pay {X}. If you do," whose X no cost sets, chosen and paid
as the instruction resolves and read by what follows "if you do", only
where that makes tokens, since the log never prints the X and the replay
reads it back from the tokens a line of its player's says the card made:
the least X that makes that many of that token, a line whose tokens no X
makes passed over, the other payments kept to go back to; with no such
line, or the card's own draw reached first, declined, and with lines no
X explains, stopped by name. An X a "where" or the ability's cost
already defines refuses by name (CR 107.3f, 118.12: Decree of Justice's
cycle trigger, one of whose 3 games goes to the end and the others on to
Duress's exile and an exile of Decree of Justice itself).
And a "may" priced by a sacrifice whose "if the player does" buys a copy
of the spell, offered only to a player who controls enough to pay it,
"the player" after it the one who paid, and the copy read but not made,
refused by name when it is chosen; the log prints neither the land nor
the choice, so the replay pays only where a copy's line ("changes
targets of", or the copy removed for no legal targets) of the player
asked follows before the next cast of that name, and declines otherwise
(CR 608.2d, 707.10, 707.10c: Chain of Vapor, two of whose 4 games go
to the end and the others on to a land play the log names as a player
and Counterspell's exile line). Any other
"you may sacrifice" (Springbloom Druid, Reactor Raid) stays refused.
And mana that may be spent only to cast a spell of one card type or
activate an ability of a source of it, of the creature type its source
chose too where it says so: held apart in the pool and emptied with it,
offered only toward a spell or ability it may pay for, never toward an
"unless", an X paid as an instruction resolves, an attack's cost or a
special action, and spent before the mana that pays for anything (CR
106.4, 106.6: Secluded Courtyard and Fabrication Foundry, whose 5 games
go on, two to the end). Any other restriction on spending (Pillar of the
Paruns, Cavern of Souls's "can't be countered") stays refused.
And "up to one other target" in a permanent's own enters trigger naming
no target before it, other than that permanent, with the replay reading
"Triggered ability from" (or "Ability") a source's name as that
player's trigger removed for no legal targets (CR 115.6, 608.2b: Aang's
Iceberg, whose 3 games go on, two to the end, and a Bone Shredder game
on to Genesis); "other" after a target before it (Rally Maneuver) is a
rule on choosing (CR 115.3) and stays refused.
And "you may spend mana as though it were mana of any color to cast"
spells of one card type, a permanent's permission to its controller:
each coloured symbol of such a spell's cost paid by mana of any type,
{C} still by colourless, and a Phyrexian symbol under it refused (CR
609.4b, 106.1b, 107.4c: Oath of Nissa, whose 4 games go on, one to the
end, the rest to Stony Silence, Sky Tether and a Restless Cottage
activation the replay doesn't follow). Any other shape of it (Chromatic
Orrery's for any cost) stays refused.
And a card's "when this card is put into a graveyard from anywhere",
triggering from the graveyard it went to from any zone, controlled by its
owner, with "its owner shuffles their graveyard into their library" (CR
113.6k, 603.6c, 603.3a, 701.24a, 701.24d: Kozilek, Butcher of Truth,
whose 3 games go on, one to the end, the others to Sanctum of Ugin and
Portent of Calamity); a commander among the cards shuffled in is refused
(CR 903.9b), and so is a card the engine can't run whose words say it
goes to a graveyard from somewhere, triggered or replaced (Emrakul, the
Aeons Torn; Darksteel Colossus), rather than go on as if nothing
happened. The replay's draw line passes over a trigger of the same name
above it that draws nothing, its unlogged choices made as any other's,
so Outcaster Trailblazer's mana trigger above its draw is no longer
taken for the draw (a game on to the end).
And an upkeep trigger whose intervening "if" says its card is in its
owner's graveyard, which works only from there and is checked again as
it resolves (CR 113.6b, 603.4); "you may pay {2}{G}. If you do, …", paid
only as it resolves, what follows only if it was (CR 118.12); and
"return target creature card from your graveyard to your hand" (CR
608.2b: Genesis, whose 3 games go on, two to the end, the third to a
Dark Ritual exile the replay doesn't follow; Raise Dead and Gravedigger
run too). A trigger that works from a graveyard on any event but a
step's beginning or its own card's going there is refused (Masked
Admirers' "Whenever you cast a creature spell, you may pay {G}{G}"), as
the engine looks for it nowhere else.
And umbra armor, an Aura's replacement of its enchanted permanent's
destruction, by an instruction or by lethal damage or deathtouch, with
the Aura's own and all damage removed, decided for everything destroyed
at once so an Aura destroyed beside its creature still saves it (CR
702.89a, 701.8a, 704.5g, 704.5h: Spider Umbra, whose 3 games go on, one
to the end, the others to a cast the log names a player for and
Shardmage's Rescue); toughness 0 isn't destruction and isn't replaced
(CR 704.5f), and two such Auras on one permanent, a choice of
replacements (CR 616.1), are refused.
And "with flying" and "without flying" in a filter, a keyword the
layers name as the layers leave it, or a card's own (CR 613.1f, 109.3),
in a target, a static or a count (Quicksand, whose 2 games go on, one to
the end and one to Flash of Insight's flashback; Favorable Winds runs
too); a keyword the layers carry unread, and hexproof, which "hexproof
from" also answers (CR 702.11e), are refused.
And a spell's X as newer logs print it, "(X is 1)." after the line's own
full stop, which the cast line took for its route (Earthquake and Flash
of Insight, whose 5 games now stop where they did, at the engine's
refusals of damage to several recipients and of an amount of X).
And "as long as this Aura entered this turn", true the turn the
permanent entered as the object it is now, which a change of control
leaves the same (CR 611.3a, 400.7: Shardmage's Rescue, whose 3 games go
on, one to the end and the others to Ethereal Armor and Settle the
Wreckage); "entered this turn" said of another object is refused.
And an activated ability's costs paid after its targets are chosen (CR
602.2b, 601.2c, 601.2h), so a land that sacrifices itself can target
itself (Wasteland).
And "sacrifice it unless you return a non-Lair land you control to its
owner's hand", paid by returning one permanent the filter matches, with
fewer legal than asked going straight to the sacrifice (CR 118.3:
Darigaaz's Caldera, Treva's Ruins, Rith's Grove, whose games 883136794,
901624902 and 914373742 go to the end).
And damage to each creature a filter matches and each player, or each
opponent, dealt by one instruction at once (CR 120.2b, 608.2f: Earthquake's
"Earthquake deals X damage to each creature without flying and each
player.", and Plague Spitter's upkeep trigger, whose games 882251086 and
929861304 go to the end).
And the top X cards of a library looked at or revealed, X the one
announced for the spell's cost (CR 107.3a: Flash of Insight, whose three
games each go on to a later line).
And a life loss equal to a creature's power or toughness, read from it as
it last existed (CR 608.2h: Vendetta's "You lose life equal to that
creature's toughness.", whose game 913955408 goes to the end).
And buyback, an optional additional cost announced before X, its discards
the "discards" lines just before the cast, and the spell to its owner's
hand only as it resolves (CR 702.27a, 601.2b: Forbid's "Buyback—Discard
two cards.", whose game 961537038 goes to the end and whose two others
go on to Fanatic of Rhonas's eternalize). And an activation of a keyword
the engine carries and never offers, eternalize among them, stops as a
refusal of the card by name rather than a search back over earlier
choices.
And a target "with mana value X", X the one announced for the spell's or
ability's cost before its targets, checked again as it resolves, and an
X no such target has not announced at all (CR 107.3a, 601.2b–c, 608.2b:
Repeal's "Return target nonland permanent with mana value X to its
owner's hand.", whose game 898245294 goes to the end and whose other
goes on to a prepare card).
And a token said to be colorless, which has no color (CR 105.2c: Siege
Veteran's "create a 1/1 colorless Soldier artifact creature token.",
whose game 907742200 goes to the end, and the Thopters and Servos of
other cards).
And a creature's own evasion, what may block it (CR 509.1b: Stromkirk
Noble's "This creature can't be blocked by Humans.", whose game 907760276
goes to the end and whose other goes on to Grim Lavamancer, Secret
Tunnel's "This land can't be blocked.", whose game 962032410 goes to the
end, and "can't be blocked except by …"); one under a condition, on
other permanents, or "by more than one creature" still refuses.
And a creature's own "attacks each combat if able", a requirement each
declaration of attackers obeys where some player is free for it to
attack, a cost to attack never one it must pay (CR 508.1d: Monstrous
Carabid's "This creature attacks each combat if able.", whose game
898245708 goes to the end and whose other goes on to Shardless Agent's
cascade); a log leaving one home stops as that divergence, not as the
log's illegal play.
And preparation cards: one entering prepared has its controller make a
copy of its prepare spell in exile, which they own and may cast while it
stays there; the cast unprepares the permanent, and the copy, off the
stack, or its permanent gone, ceases to exist. The prepare spell is never
cast from hand (CR 723.3, 723.3a, 723.3c, 112.2a, 704.5e: Vastlands
Scavenger's "This creature enters prepared.", whose game 961825724 goes
to the end and whose others go on to Deduce and a Phantasmal Image
copying it; Jadzi, Steward of Fate's "Jadzi enters prepared.", whose
game 962081176 goes to the end and whose other goes on to Annex; and
Studious First-Year's, whose game 949999958 goes to the end). The replay
follows "[X]
prepares Bind to Life" as the copy made, a Clone that line names as the
copy of X, and a cast of the spell as that copy; two copies of it are a
choice the log never shows. A copy of a preparation card, a prepare spell
that is a permanent spell and "becomes prepared" still refuse.
And investigating, a Clue token made (CR 701.16a: Deduce's "Draw a card.
Investigate.", whose games 931795474 and 961981612 go to the end and
whose other goes on to Bind to Life; Tail the Suspect's, whose games go
on to Kellan's attack trigger and Portent of Calamity); another player
investigating, "may" or not, still refuses. The replay follows
"investigates." as the Clue the next line creates, and a token's ability
activated, or drawn with, by the name the log gives the token (CR
111.3, 111.4).
And a death this turn replaced by exile, on the one object a spell named
(CR 614.1a, 700.4, 514.2: Magma Spray's "If that creature would die this
turn, exile it instead.", which takes Studious First-Year's game
949999958 to the end and another on to Scrapshooter's gift; Scorching Dragonfire's "that
creature or planeswalker" reads too). The object, exiled, never dies, so
nothing triggers on its death; a creature "dealt damage this way" (Pillar
of Flame) or another destination still refuses.
And milling (CR 701.17a, 701.17b: Restless Reef's "Whenever this land
attacks, target player mills four cards.", whose game 962747954 goes to
the end; Mental Note's; Bind to Life's game goes on to its "Then put a
creature card from among them onto the battlefield.", Brain Freeze's to
storm). The replay
follows "P mills [X] and [Y]." as the cards the engine milled, each it
knows taking a name of its own and the hidden ones named as milled: a
card named so leaves the presumption that it has no ability in the
graveyard, unless one may have worked there in the step that milled it.
Cards milled that a later instruction reads ("from among them") still
refuse.
And Gaea's Blessing's "Target player shuffles up to three target cards
from their graveyard into their library." (CR 701.24a, 701.24c, 601.2c),
whose game 917083804 goes to the end and 907732060 on 23 lines: a card
"from their graveyard" is listed from every graveyard, as which player
is chosen with it, and the answer is checked whole, the card in that
player's graveyard and no card twice for one word "target"; exactly N
such cards still refuse. Its "When this card is put into your graveyard
from your library, shuffle your graveyard into your library." triggers
on a mill, never on its going there from the stack. The replay takes a
graveyard card of a name from the graveyard of the player the line
aimed at, never the same one twice for one word, and leaves the last
"up to" slots of a word empty when the line names fewer.
And "Whenever equipped creature deals combat damage to a player" (CR
510.2, 603.10: Sword of Fire and Ice's and Sword of Light and Shadow's,
whose games 961917632 and 962631666 go to the end): the creature the
Equipment or Aura is attached to just after the damage, never the other
attackers; its dying or leaving still refuses. "Return up to one target
creature card from your graveyard to your hand" may choose none (CR
115.6). A line "returns no cards" with it resolves one ability of that
source's, or follows the "chooses to use" line that resolved it, and
checks the engine returned nothing more that turn.
And "Search your library for a card" (CR 701.23a: Profane Tutor's and
Demonic Tutor's, whose game 962425462 goes on 32 lines): a card search
nothing narrows finds any card, where it found none before, and so do
"discard a card", "a card revealed this way" and the like that read
through the same filter. A draw line under a spell that searches without
revealing resolves the search on the way, as `pass` answers it with a
way back per card; one that reveals prints its own line first, so the
draw line stops there.
And a card described by its mana value or as a permanent card (CR
110.4a, 202.3: Ramosian Sergeant's "Search your library for a Rebel
permanent card with mana value 2 or less", and Auntie's Sentence's "You
choose a nonland permanent card from it", whose game 961212926 goes to
the end): what a search may find or a player choose is the description
whole, and an Aura a search puts onto the battlefield refuses, since what
it enchants is chosen as it enters (CR 303.4f). A card paid for a cost is
read the same way, and refuses where the description says more than
that. The card such a search finds may be one no line ever names: with a
hidden card left in the library and nothing the log names legal, the
replay stops there by name ("a card found by a search that no line
names"), unless the engine refused a permanent later lines show with no
line casting or playing it, which may be what the search found, where
it still diverges.
And "is put into a graveyard from the battlefield" (CR 700.4: Syr
Ginger, the Meal Ender's "Whenever another artifact you control is put
into a graveyard from the battlefield", and Nihil Spellbomb's "When this
artifact is put into a graveyard from the battlefield", whose game
941124198 goes to the end): any permanent dies, not only a creature, and
what a "dies" trigger waits for is its filter's to say. Undying or
persist on a noncreature still refuses. And "as long as an opponent
controls a planeswalker" (CR 102.2–102.3): one permanent any opponent
controls matches; a count, or a condition over power, refuses.
A mana ability's "Activate only if" reads every condition an activated
ability's does, each checked as it would begin to be activated (CR
602.5), and "this land entered this turn" is the object it is now (CR
400.7: Mirrex's "{T}: Add one mana of any color. Activate only if this
land entered this turn.").
A target described by its power, "target creature with power 2 or less"
(Last Breath) or "with power 4 or greater" (Giant Killer's Chop Down),
reads the creature's power after the layers as it is chosen and again as
the spell resolves (CR 601.2c, 608.2b), a negative power as it is (CR
107.1b).
"That player" of a step trigger of each player's or each opponent's is
the player whose turn it is (CR 102.1, 603.2b: Bottomless Pit's "At the
beginning of each player's upkeep, that player discards a card at
random." and Spiteful Visions's "At the beginning of each player's draw
step, that player draws an additional card."), from a graveyard too; in
a step of yours, or beside "each opponent", it refuses. And the replay
reads a "draws a card with" line as one of the objects of that name that
were waiting, not a count of them, since a draw can put another of the
name on the stack.
"Whenever you tap this land for mana" triggers as a mana ability with
{T} in its cost resolves and makes mana of its own, Wild Growth's on
top not counted, from a permanent its controller taps (CR 106.12,
106.12a, 602.2), and a player a target names creates a token, owning
and controlling it (CR 111.2: Forbidden Orchard's "Whenever you tap
this land for mana, target opponent creates a 1/1 colorless Spirit
creature token."); one that adds mana is a triggered mana ability and
refuses (CR 605.1b, 605.4a).
A spell's own "This spell can't be countered." works on the stack, and a
counter there does nothing to it, but a face-down spell has no text to
say it (CR 113.6g, 101.2, 708.2: Abrupt Decay's "This spell can't be
countered. Destroy target nonland permanent with mana value 3 or
less."); said of other spells, outside a cost change, it still refuses.
A search of a player's graveyard, hand and library for up to so many
cards of a name chosen finds only cards of that name, none twice, which
are exiled, and that player shuffles and draws one for each found in
their hand (CR 701.23a–b, 701.24a: Unmoored Ego's "Choose a card name.
Search target opponent's graveyard, hand, and library for up to four
cards with that name and exile them. That player shuffles, then draws a
card for each card exiled from their hand this way."); a hidden card in
that graveyard refuses, and "any number" and "all" still refuse.
Ascend on a permanent gives its controller the city's blessing for the
rest of the game once they control ten permanents, read through the
layers, so not face down or under Blood Moon, and checked with
state-based actions; "Activate only if you have the city's blessing"
reads it (CR 702.131b–c: Arch of Orazca); ascend on an instant or
sorcery still refuses.
A card name chosen as a permanent enters is chosen before it enters,
the log's "names … for" line, and "Activated abilities of sources with
the chosen name can't be activated unless they're mana abilities" takes
those abilities out of what is offered, on the battlefield and cycling
from a hand, mana abilities left (CR 614.12a, 201.4, 602.5, 605.1a:
Pithing Needle). Naming a card with two faces or halves refuses, and so
does a way onto the battlefield that skips the choice; a permanent that
becomes a copy without entering has chosen no name and bans nothing.
A permanent filter's "that's a Cat, Elemental, Nightmare, Dinosaur, or
Beast" said after the noun matches any one of those subtypes (CR 205.3m:
Kaheera, the Orphanguard's "Each other creature you control that's a
Cat, Elemental, Nightmare, Dinosaur, or Beast gets +1/+1 and has
vigilance."); a word no creature type said of creatures (Brenard's
"Food"), and alternatives that aren't subtypes, still refuse.
A filter's alternatives share the words each of them says, and each adds
one, a subtype too: "other Squirrels, Bats, Lizards, and Rats you
control" is another permanent you control of any of those types, counted
for an X as each instruction resolves (CR 608.2h: Valley Rotcaller's
"Whenever this creature attacks, each opponent loses X life and you gain
X life, where X is the number of other Squirrels, Bats, Lizards, and
Rats you control."); said with no noun, a word no creature type
(Champion of the Flame's "each Aura and Equipment") still refuses.
A permanent target's "with no counters on it" or "with a +1/+1 counter
on it" reads the counters on each permanent as it is chosen and again as
it resolves; counters are no characteristic (CR 109.3), so only a target
says them (Heartless Act's "Destroy target creature with no counters on
it.").
An instruction's "each nonland permanent" or "all white permanents" is
each permanent on the battlefield the words match, as "each creature"
is (Blast Zone's "Destroy each nonland permanent with mana value equal
to the number of charge counters on this land.", Anarchy's "Destroy all
white permanents.").
Said of each permanent an instruction acts on, "with" or "without a fate
counter on it" reads the counters too, and "remove all fate counters
from all permanents" takes every counter of the kind off each (Oblivion
Stone's "Destroy each nonland permanent without a fate counter on it,
then remove all fate counters from all permanents.").
A hand looked at (CR 701.20e) and a "may" choice from it, none a legal
answer, follows its "if you do" only when a card was chosen, the card
bound for it (CR 608.2d, 608.2c: Vendilion Clique's "look at target
player's hand. You may choose a nonland card from it. If you do, that
player reveals the chosen card, puts it on the bottom of their library,
then draws a card.").
An alternative cost behind "If it's not your turn" is offered only while
another player is the active player (CR 118.9, 102.1: Force of Virtue's
"If it's not your turn, you may exile a white card from your hand rather
than pay this spell's mana cost.").
A permanent's "can't" closes the graveyards for every player while the
layers leave it the ability (CR 101.2): a creature card there stays where
it is as a reanimation or undying would move it, the rest of the
instruction still followed, and no spell is cast from one by flashback or
a permission (Kunoros, Hound of Athreos's "Creature cards in graveyards
can't enter the battlefield." and "Players can't cast spells from
graveyards."); said of libraries too (Grafdigger's Cage), it still refuses.
A card chosen from a revealed hand and exiled "until this creature leaves
the battlefield" goes back to its owner's hand when the creature leaves,
and doesn't move if the creature has left already (CR 610.3, 610.3b:
Brain Maggot's "target opponent reveals their hand and you choose a
nonland card from it. Exile that card until this creature leaves the
battlefield.", Kitesail Freebooter's the same); a face-down creature dies
with no trigger of its card read, its characteristics as it last existed
naming none, though no line ever names the card (CR 708.2a, 603.10a);
an additional cost exiling cards from the graveyard, X of them the X
announced for the mana cost's {X}, an X more than the graveyard holds
refused by name as it is paid, and an X of cards with no {X} in the mana
cost refused (CR 601.2h, 107.3a: Skeletal Scrying, Stitched Drake);
damage divided among any number of target creatures, one target for each
point at most, the first required and no object twice for the one word
"target", the division announced as the spell is cast, each target at
least 1, and each dealt its share at once, a target gone none, a
division by an ability refused (CR 601.2c–d, 608.2b: Pyrokinesis); a
replacement adding to each life gain of its controller's, never to a
gain of 0, and a static on as long as its controller has at least some
life more than their starting life total (CR 614.1a, 119.10, 103.4:
Leyline of Hope); a player's life total becoming a number, the
difference gained or lost (CR 119.5: Providence); a permanent that
doesn't untap during its controller's untap step, by its own static,
said of another permanent or another player's step refused (CR 502.3:
Goblin Sharpshooter); a permanent becoming a creature of some types for
good, its card types and the subtypes of their sets replaced and a
subtype of a card type it loses gone with it, its supertypes kept, on
an object with a subtype of no set the engine knows (an Aura, an
Equipment) refused as it resolves, types set to a noncreature or with
abilities refused, and an intervening "if this permanent is an
enchantment", read of the source as it last existed if it has left (CR
205.1a, 205.4b, 208.3, 611.2a, 603.4, 608.2h: Hidden Gibbons); a dies
trigger's "return it to the battlefield under its owner's control" of
its own card, and what it is as it returns, an enchantment or an
artifact, its creature types gone, applying as it enters so nothing
waiting for a creature to enter sees it, a card with a subtype of no set
the engine knows refused, and an intervening "if it was a creature" of
its own dying read of it as it last existed, so as an enchantment it
dies for good (CR 603.4, 603.10a, 400.7e, 611.2e, 205.1a: Enduring
Curiosity); the life each player has gained this turn, counted after
what replaced each gain, and an intervening "if you gained 2 or more
life this turn" read of the ability's controller, refused on a trigger
that works from a graveyard, and a permanent becoming prepared by its
own trigger if it is still there (CR 119.3, 603.4, 109.5, 723.3a:
Scheming Silvertongue); an adventurer's or a prepare card's face the
colours of its own mana cost, which Scryfall gives only for the card,
a colour indicator it does give kept and a mana symbol the rules don't
name refused (CR 202.2, 202.2d, 202.2e: Stomp red, not colourless);
damage divided among "one or two targets", each a creature, player,
planeswalker or battle and none chosen twice, as many slots as the text
allows up to the damage, a division by any other count of any targets
refused (CR 601.2c, 601.2d, 115.4: Forked Bolt, for Fire); a split
card, cast by either half and only that half evaluated, on the stack
that half alone and anywhere else both halves together, its mana value
theirs added, each half's types and either half's name, a Room refused
(CR 709.3, 709.3a, 709.3b, 709.4, 709.4a–c, 709.5: Fire // Ice); a
permanent's "[objects] enter tapped" for whatever else enters, judged as
it would exist on the battlefield, a face-down one as the 2/2 creature
it is, and only by a permanent already there with the ability, never one
entering with it (CR 614.1d, 614.12, 708.2a, 708.3: Authority of the
Consuls); stun counters, one coming off instead of each untapping of a
tapped permanent, in the untap step or by an effect, and a card found
put onto the battlefield with counters, one choosing as it enters, or
with a counter of a name no rule the engine runs gives meaning, refused
(CR 122.1d, 122.6, 701.26b: Magmatic Hellkite, and Freeze in Place's
and Tranquilize's counters, inert until now); exert as a creature
attacks, an optional cost chosen once the attack is declared, before
it is paid for, the creature not untapping in its exerter's next untap
step, and its "When you do" a trigger on its own exerting, while
"Whenever you exert a creature" is refused (CR 508.1g, 607.2h,
701.43a, 701.43b, 701.43d: Glorybringer); a counter put on a
permanent whose name a rule the engine doesn't run gives meaning
(shield, finality, decayed, exalted, loyalty) refused rather than put
on to do nothing, and each hone counter on an Equipment giving its
creature +1/+0 (CR 122.1b, 122.1c, 122.1e, 122.1h, 122.1j: Dwalin,
Weaponmaster, whose game ran to the end with its counters inert);
escape a permanent grants the cards in its controller's graveyard that
its filter matches, each cast from there for its own mana cost, {X}
announced, and the grant's other costs, an alternative cost whatever
else it has, going back to the graveyard as it resolves, while one
whose additional cost or buyback moves the same kind of thing is
refused (CR 702.138a, 613.1f, 118.9, 107.3a, 702.27a: Underworld Breach,
its "exile three other cards from your graveyard" the line before the
cast); storm a trigger as its spell is cast, counting the spells anyone
cast before it this turn as it triggers, which with none copies nothing
and with any is refused by name, since the engine makes no copy of a
spell yet (CR 702.40a, 707.10: Brain Freeze, two of whose games end with
its trigger on the stack); and each player's life total becoming a
number counted for each of them, each gaining or losing the difference
(CR 119.5, 608.2h: Biorhythm's "Each player's life total becomes the
number of creatures they control"); and "can't be blocked this turn" on
one object, a restriction on its blockers until cleanup (CR 509.1b,
514.2, 400.7: Creeping Tar Pit's "It can't be blocked this turn.");
and a source of damage chosen as an instruction resolves, the next damage
it would deal its chooser this turn prevented if it still matches then,
used up by what it prevents, while a source off the battlefield chosen,
or a shield beside another prevention of the same damage, is refused by
name, and the log's lines of damage prevented read against what the
engine prevented (CR 609.7a, 609.7b, 615.6, 615.9, 616.1e: Circle of
Protection: Red's "The next time a red source of your choice would deal
damage to you this turn, prevent that damage."); and threshold's
"instead", the cards in its controller's graveyard counted as it
resolves, after an instruction that only adds mana (CR 207.2c, 608.2c:
Cabal Ritual's "Threshold — Add {B}{B}{B}{B}{B} instead if there are
seven or more cards in your graveyard."); and a spell's one target
changed as an instruction resolves, to another target legal for it as
its controller would choose, the instruction's own spell among them while
it resolves, and left as it is with none, the new one becoming its target
(CR 115.7a, 608.2n, 115.5: Misdirection's "Change the target of target
spell with a single target.", whose new target no line prints, each
legal one a way back); and collecting evidence in a "may", offered only
to a player whose graveyard can pay it, the cards chosen as it resolves,
with a dies trigger's "exile it" the card its permanent became, which
does nothing once that card has left, and "return this card" in the same
"may" that card from exile (CR 701.59a–b, 400.7e, 400.7j, 609.3:
Lamplight Phoenix's "When this creature dies, you may exile it and
collect evidence 4. If you do, return this card to the battlefield
tapped.", whose evidence no line names, each set of cards that pays it a
way back); and an activated ability's "the sacrificed creature", the one
permanent its cost sacrificed, read as it last existed and never acted
on (CR 601.2h, 602.2b, 608.2h: Altar of Dementia's "Sacrifice a
creature: Target player mills cards equal to the sacrificed creature's
power."); "attacking or blocking" read from combat, blockers kept as
attackers are until combat ends, and a permanent put on top of its
owner's library, the card drawn next (CR 508.1k, 509.1g, 511.3, 400.3,
121.1: Azorius Charm's "Put target attacking or blocking creature on top
of its owner's library."), while a dies trigger on an attacking or
blocking creature is refused, since what died is known as it last
existed and that doesn't keep whether it was in combat (CR 603.10a); and
an "if" on what a target permanent "was", read as it last existed once
an instruction before moved it, "that land" read as the target when its
words only restate the target's, and damage to a target permanent's
controller, as it is or last existed (CR 608.2h: Choking Sands' "Destroy
target non-Swamp land. If that land was nonbasic, Choking Sands deals 2
damage to the land's controller."), while a spell's controller, gone
from the stack, is refused (Ionize); and the permanents
leaving the battlefield in one event, a destruction of several or a round
of state-based actions, each one's dies trigger seeing the others die as
they last existed, whichever left first (CR 603.10a, 704.3: Goblin
Sharpshooter's "Whenever a creature dies, untap this creature."
triggering for each creature Wrath of God destroys with it), while one
that reads what a source gone beside the creature was attached to or
chose, or has an intervening "if", is refused; and a static's "can't attack" or
"can't block" on the permanents a filter matches, not only its own,
read as each permanent sees them, and under threshold's "as long as" (CR
508.1c, 509.1b, 611.3a: Kirtar's Desire's "Enchanted creature can't
attack." and "Threshold — Enchanted creature can't block as long as
there are seven or more cards in your graveyard.", whose game replays
to the end; Pacifism and Moat run too), while another "as long as" is
refused; and an alternative cost "if you control" a
permanent of a kind, offered only while its caster does as they propose
the spell, and the log's "by paying 4 life" for it (CR 118.9, 601.2b:
Snuff Out's "If you control a Swamp, you may pay 4 life rather than pay
this spell's mana cost.", whose game goes on to Cunning Wish), while a
condition reading more than what each permanent is leaves the cost
dormant; and "you may cast a spell with mana value X or less from your
hand without paying its mana cost", a nonland card of the hand that can
begin to be cast, a split card by the half cast, cast as the instruction
resolves, which then goes on resolving with no player getting priority
(CR 608.2g, 118.9, 709.3a: Electrodominance, whose 2 games go on past
Crashing Footfalls, to a block the log prints twice and a stun counter),
while the same cast of a kind of spell is refused; and embalm and
eternalize from their owner's graveyard as a sorcery, the card exiled as
the cost is paid and the token a copy of it, white or black and 4/4, with
no mana cost and a Zombie besides its other types (CR 702.128a, 702.129a,
707.9b: Fanatic of Rhonas's "Eternalize {2}{G}{G}", whose 2 games go on,
one to the end and one to its winner line, where the search runs out
among eight creatures of its name), while a copy whose exception sets
what a characteristic-defining ability defines is refused (CR 707.9d);
and planeswalkers, which enter with their printed loyalty in loyalty
counters and activate one loyalty ability a turn, in their controller's
main phase with the stack empty, for loyalty counters put on or taken
off, a −X's X at most what is on it, damage to one removing that many
and one at 0 loyalty put into its owner's graveyard (CR 306.5b, 606.3,
606.4, 606.6, 120.3c, 704.5i: Ugin, the Spirit Dragon's "+2: Ugin deals
3 damage to any target.", whose 2 games go on, one to the end and one to
Kozilek, Butcher of Truth, and Elspeth, Sun's Champion and Ob Nixilis
Reignited, whose games go on too), and "each permanent … that's one or
more colors" (CR 105.2c), while a planeswalker printed with an X
loyalty, a "+X" cost and a card transforming into a planeswalker are
refused, and no creature attacks one yet (CR 506.3); the log's "puts two
loyalty counters on" a planeswalker before the line activating its
ability is that ability's cost, checked against the cost of the one the
engine activates; and a spell's change to its own cost, on the stack
while its condition holds as its total cost is determined (CR 113.6d,
601.2f: Hagra Mauling's "This spell costs {1} less to cast if an
opponent controls no basic lands.", any one opponent still in the game),
which leaves 7 more games with no card refused before any game, or by
"the total power of creatures you control" (CR 107.1b: Volcanic Salvo,
now refused at its "up to two target creatures and/or planeswalkers"
instead), while an increase, one for
each, any other condition or amount, and a total power read of a
creature with no power are refused;
a target card exiled from a graveyard bound for "exiled this way", and
a draw trigger on a player's second card of the turn (CR 608.2c, 121.2:
Raven Eagle's "If a creature card is exiled this way, create a Clue
token." and "Whenever you draw your second card each turn, each opponent
loses 1 life and you gain 1 life."); and a word "target" naming more
than one permanent, each slot of it up to one where it says "up to" and
no object chosen twice, the instruction acting on each legal target and
damage dealt to them all at once (CR 115.3, 120.2b, 608.2b: Volcanic
Salvo's "each of up to two target creatures and/or planeswalkers",
Choking Tethers' "Tap up to four target creatures."), while several
target cards in a graveyard are refused;
and a commander put into a graveyard or exile from anywhere, a countered
spell's card too, offered the command zone at the next check while it is
still there (CR 903.9a); and the top "that many" cards of a library
exiled face up, one of them chosen from those still in exile, and that
one playable until the end of your next turn (CR 406.3, 400.7, 611.2a:
Feldon, Ronom Excavator's "Whenever Feldon is dealt damage, exile that
many cards from the top of your library. Choose one of them. Until the
end of your next turn, you may play that card."); and a card a player
owns from outside the game brought into their hand, the player's
companion if it is the one named, refused by name in a Commander game
(CR 903.11a) and for a nontraditional card (CR 108.5), with a spell's own
"Exile ~" exiling it as it finishes resolving (CR 400.11b, 608.2m: Living
Wish's "You may reveal a creature or land card you own from outside the
game and put it into your hand. Exile Living Wish.", which the replay
reads from the bare "chooses" line next after it); and a player who
can't cast spells this turn offered no cast and no suspend until cleanup,
an instruction casting for them refused by name (CR 101.2, 116.2f,
514.2: Xantid Swarm's "Whenever this creature attacks, defending player
can't cast spells this turn.", the defending player the one it attacked,
CR 508.5); and mana of a type the lands a filter matches could produce,
what each of their mana abilities would add if it resolved, costs and
limits on activating it aside, one asking already adding nothing when
asked again, so two Reflecting Pools alone add none, and with no type
the ability still activated, adding nothing (CR 106.7, 605.2: Reflecting
Pool's "{T}: Add one mana of any type that a land you control could
produce.", and Fellwar Stone's and Exotic Orchard's "any color that a
land an opponent controls could produce", which never adds {C}),
refused by name as it is activated when one of those lands adds mana
by an ability the engine doesn't read as a mana ability (Crumbling
Vestige's enters trigger); and a static's "loses" of a keyword, taken
away in layer 6 by timestamp (CR 613.1f, 613.7: Sky Tether's "Enchanted
creature has defender and loses flying."); and a permanent's own "can
block only" some attackers, each block it is in checked against them
(CR 509.1b: Cloud Pirates's and Dreamcaller Siren's "This creature can
block only creatures with flying."); and "if you control another" of a
kind, one other than the source it is read from, refused in an
instruction, which has none (CR 603.4: Dreamcaller Siren's "When this
creature enters, if you control another Pirate, tap up to two target
nonland permanents."); and an ability that adds mana and draws, mills,
surveils or searches as no mana ability, activated onto the stack and
adding its mana as it resolves (CR 605.1a: Chromatic Sphere's "{1}, {T},
Sacrifice this artifact: Add one mana of any color. Draw a card."); and
a count of the cards in your hand, its controller's, however many of
them are hidden, the number being public (CR 402.3, 604.3, 613.4c:
Psychosis Crawler's "Psychosis Crawler's power and toughness are each
equal to the number of cards in your hand.", and Empyrial Armor's
"Enchanted creature gets +1/+1 for each card in your hand."); and
protection from a creature type, printed or granted, a source of that
type its quality (CR 702.16a, 205.3m: Baneslayer Angel's "protection
from Demons and from Dragons"); "+X/+X, where X is" a count, the bonus
once for each thing counted (CR 613.4c); and a count of "permanents you
control that are" a creature type or a card type (Katilda's Rising
Dawn's "Spirits and/or enchantments"); and a Vehicle's crew carried and never
offered, the Vehicle no creature unless something else makes it one,
and a line crewing it refused by name (CR 702.122a: Smuggler's Copter's
"Crew 1"); and a transforming card whose back face the engine can't run
played by its front, the back refused as the card would transform (CR
712.6a, 701.27a), and disturb carried and never offered, a line casting
with it stopping by name (CR 702.146a: Katilda, Dawnhart Martyr, whose
back face's "If Katilda's Rising Dawn would be put into a graveyard from
anywhere, exile it instead." waits, and Concealing Curtains); and an
activated ability that moves its card out of its owner's graveyard,
offered there and only there, for mana alone and at its timing, "this
card" no object once it has left (CR 113.6m, 400.7: Eternal Dragon's
"{3}{W}{W}: Return this card from your graveyard to your hand. Activate
only during your upkeep."), and "Activate only during your upkeep" (CR
602.5, 503.1); and a counter whose spell's card goes on top of its
owner's library, into their hand or into exile instead of their
graveyard, flashback's exile still applied after it and a commander put
into a hand or library refused (CR 701.6a, 614.15, 702.34a, 903.9b:
Memory Lapse's "Counter target spell. If that spell is countered this
way, put it on top of its owner's library instead of into that player's
graveyard.", Remand, Dissipate); and an alternative cost's X of cards,
announced as it is cast with no mana for it, the X its text reads (CR
107.3a, 107.3i: Flash of Insight's "Flashback—{1}{U}, Exile X blue cards
from your graveyard.", the line before its cast "from the graveyard"
naming the cards); and a cost tapping untapped permanents of yours a
filter matches, for an activated ability or a spell, after its mana,
which may not tap what the cost then must, summoning sickness no bar
without a {T} (CR 602.2b, 601.2g–h, 118.3, 302.6: Cryptbreaker's "Tap
three untapped Zombies you control: You draw a card and lose 1 life.",
Battle Screech's "Flashback—Tap three untapped white creatures you
control.", Opposition); and a trigger on a player losing life, however
they lose it, "that much" its amount, once for the combat damage dealt
at once (CR 119.3, 120.3a, 510.2, 603.2c: Bloodthirsty Conqueror's
"Whenever an opponent loses life, you gain that much life."); and a
keyword action by a target permanent's controller, read as it last
existed (CR 701.16a, 608.2h: Fateful Absence's "Destroy target creature
or planeswalker. Its controller investigates."); and mana spent only to
cast a spell of a supertype or a chosen creature type, no ability, that
makes the spell it is spent on uncounterable (CR 106.6, 101.2, 400.7:
Cavern of Souls's "Spend this mana only to cast a creature spell of the
chosen type, and that spell can't be countered.", Delighted Halfling's
"… a legendary spell …"); and counters removed from an ability's source
as its instruction, as many as it has if fewer, and "if it has no ice
counters on it" read of the source as it is or last existed (CR 609.3,
608.2h: Thing in the Ice's "Whenever you cast an instant or sorcery
spell, remove an ice counter from this creature. Then if it has no ice
counters on it, transform it."), a "may" removing them offered only with
them there (CR 608.2d: Lattice-Blade Mantis's "you may remove an oil
counter from it. If you do, …"); and toxic printed on a creature,
its combat damage to a player giving that many poison counters, and ten
of them losing the game, a granted toxic refused since a set of
abilities can't hold two of one N (CR 702.164a–c, 122.1f, 704.5c:
Skrelv, Defector Mite's "Toxic 1"); and keywords lost until end of
turn in layer 6, and a filter of creatures or a subtype said alone of
another kind (CR 613.1f, 613.7, 205.3: Spectacular Pileup's "All
creatures and Vehicles lose indestructible until end of turn, then
destroy all creatures and Vehicles."), an artifact's or enchantment's
type its own beside a creature type (CR 205.3g–h: Bound in Silence's
"Kindred Enchantment — Rebel Aura"); and a modal triggered ability's
mode chosen as it is put on the stack, before its targets, a mode whose
targets can't be chosen not offered and the ability removed with none,
"choose one" only and refused whole for a mode the engine can't run
(CR 603.3c, 700.2b: Dread Presence's "Whenever a Swamp you control
enters, choose one — • You draw a card and you lose 1 life. • This
creature deals 2 damage to any target and you gain 2 life.", one of
whose 2 games goes to the end, past Scheming Silvertongue's second
Sign in Blood); and a static +X/+0 counted from the counters of a kind
on its own permanent as layer 7c is reached, a characteristic-defining
ability counting its own counters refused, and "whenever one or more
creatures die" triggering once each event, the creatures sacrificed
together for one cost, "unless" or instruction, and the legend rule's,
each one event (CR 613.4c, 603.2c, 603.10a, 704.3: Chainsaw's "Whenever
one or more creatures die, put a rev counter on this Equipment." and
"Equipped creature gets +X/+0, where X is the number of rev counters on
this Equipment.", whose 2 games go on to Goblin Engineer and Breya's
Apprentice); and a modal activated ability's mode announced as it is
activated, before its X and targets, a mode whose targets can't be
chosen not offered and the ability not with none, "choose one" only and
refused whole for a mode the engine can't run or one working from a
graveyard, and "you may play that card" of the cards an instruction
exiled themselves (CR 602.2b, 601.2b, 700.2a, 611.2a: Breya's
Apprentice's "{T}, Sacrifice an artifact: Choose one — • Exile the top
card of your library. Until the end of your next turn, you may play
that card. • Target creature gets +2/+0 until end of turn.", one of
whose 2 games goes to the end, and Reckless Impulse's "Exile the top two
cards of your library. Until the end of your next turn, you may play
those cards."); and a token's quoted abilities and its keywords with a
number its text, said in Insight's words and read again, refused where
they don't read back as the trees they were said from, and an
instruction making a token whose text doesn't run refused, not its card
(CR 111.3, 702.164a: Mirrex's "{3}, {T}: Create a 1/1 colorless
Phyrexian Mite artifact creature token with toxic 1 and "This token
can't block."", whose 2 games go on to Terror of the Peaks and Jadar,
Ghoulcaller of Nephalia); and a creature's "deals combat damage" a
damage trigger on combat damage alone, to anything (CR 120.2a, 510.2:
Drinker of Sorrow's "Whenever this creature deals combat damage,
sacrifice a permanent.", whose game goes on to line 69); and "a spell
from a graveyard" a cast trigger's, read from where the spell was put on
the stack from, a player's own graveyard or another zone refused (CR
601.2a, 702.34a: Ash Zealot's "Whenever a player casts a spell from a
graveyard, this creature deals 3 damage to that player.", whose game
goes on to Scrawling Crawler); and "enchanted creature" a damage
trigger's, the creature its Aura is attached to just after the damage
(CR 603.10, 303.4m: Armadillo Cloak's "Whenever enchanted creature deals
damage, you gain that much life.", whose game goes to the end); and
"each player draws a card", the active player's draws first, then each
other player's in turn order, for a printed number only (CR 121.2c:
Scrawling Crawler's "At the beginning of your upkeep, each player draws
a card.", whose 2 games go on, one to the end); and the beginning of
the first main phase, the turn's only precombat one (CR 505.1a: Ashling,
Rekindled's "At the beginning of your first main phase, you may pay {U}.
If you do, transform Ashling.", whose 2 games go on, one to the end); and
"one or more creatures you control deal combat damage to a player", once
for a combat damage step however many of them did, "that player"
refused, as the step names none (CR 510.2, 603.2c: Professional
Face-Breaker's "Whenever one or more creatures you control deal combat
damage to a player, create a Treasure token.", whose game goes to the
end); and "this creature leaves the battlefield", its own leaving for
any zone, looked back at as it last existed, one naming its own card or
read through an intervening "if" refused (CR 603.6c, 603.10a), with a
card put from a hand by any comparison of its mana value with a count,
and warp cast from a hand for its cost, exiled at the next end step and
cast from exile after that turn (CR 702.185a: Anticausal
Vestige's "When this creature leaves the battlefield, draw a card, then
you may put a permanent card with mana value less than or equal to the
number of lands you control from your hand onto the battlefield
tapped.", whose 2 games go to the end); and an intervening "if you
control seven or more lands with different names", the count of their
names, a face-down permanent's none and one no one has seen or of two
names refused (CR 201.2b, 603.4: Field of the Dead's "Whenever this land
or another land you control enters, if you control seven or more lands
with different names, create a 2/2 black Zombie creature token.", whose
game goes on to its last line); and a target card from a graveyard an
activated ability's own binder names, exiled, and "if it was a creature
card" read off its card's face as it was there (CR 608.2h: Scavenging
Ooze's "{G}: Exile target card from a graveyard. If it was a creature
card, put a +1/+1 counter on this creature and you gain 1 life.", whose
game goes on to Searing Blaze); and incubate, an Incubator token that
enters with its +1/+1 counters, a double-faced token whose faces are
each read as a token's must be, and the replay's "incubates N." line the
newest permanent, an Incubator of that player's with N counters, a
double-faced token called by the face up (CR 701.53a, 701.53b, 122.6:
Chrome Host Seedshark's "Whenever you cast a noncreature spell,
incubate X, where X is that spell's mana value.", one of whose 2 games
goes to the end and the other on to Galvanic Discharge's choice); and a
card put from a hand onto the battlefield attacking, by a mana value an
X a "where" counts, attacking the one defending player, a planeswalker
or battle of theirs to choose among or a choice as it enters refused,
and the replay's line naming it the put of a trigger of that player's
on top, the card it names the one tried and refused by name if the
engine refuses it (CR 508.4, 608.2h: Kinscaer Sentry's "Whenever this
creature attacks, you may put a creature card with mana value X or less
from your hand onto the battlefield tapped and attacking, where X is the
number of attacking creatures you control.", whose game goes on to
Serra Ascendant); and a static "as long as you have N or more life",
its controller's life total as it applies, below 0 too (CR 109.5,
107.1b, 611.3a: Serra Ascendant's "As long as you have 30 or more life,
this creature gets +5/+5 and has flying.", whose 2 games go on, the
Sentry's to a Valakut trigger it gives up going back to and replays
past going back 64 times as often); and energy counters on a player,
"you get {E}{E}" putting them on its controller and the log's line of
energy counters on a player checked against all the energy the engine
gave them this game (CR 107.14, 122.1: Tune the Narrative's "Draw a
card. You get {E}{E} (two energy counters).", whose game goes on to
Aria of Flame); "each opponent gains N life", each opponent still in the
game (CR 119.3: Aria of Flame's "When this enchantment enters, each
opponent gains 10 life.", whose game goes on to Ill-Timed Explosion); and "choose target …" chosen as the spell is cast and
doing nothing as it resolves, another player's choice of a target
refused, and "you may pay any amount of {E}", the energy its payer
chooses to remove, which the replay reads from the line removing it
once the engine asks and nowhere else, and "that much" after it the
energy paid, refused where it could also be the trigger's own amount or
two payments' (CR 107.14, 115.1a, 601.2c: Galvanic Discharge's "Choose
target creature or planeswalker. You get {E}{E}{E} (three energy
counters), then you may pay any amount of {E}. Galvanic Discharge deals
that much damage to that permanent.", whose game goes on to a line
naming a player for the card cast); and a coin flip, called and won or
lost as the log says, "if you win the flip" read from it, one in a
"may" or a second flip refused, control of a spell gained, the
permanent it becomes entering under its new controller, and new
targets for a spell with targets refused (CR 705.2, 112.2, 608.3a:
Invert Polarity's "Choose target spell, then flip a coin. If you win
the flip, gain control of that spell and you may choose new targets for
it. If you lose the flip, counter that spell.", whose games go on, the
lost flip's to the end); and a reflexive trigger after a "may" that
discards, made only if the discard is, put on the stack once the spell
has resolved and reading the greatest mana value among the cards
discarded, a discard bigger than the hand no option, and one with a
target or after another action refused (CR 603.12, 603.7d, 608.2d:
Ill-Timed Explosion's "Draw two cards. Then you may discard two cards.
When you do, Ill-Timed Explosion deals X damage to each creature, where
X is the greatest mana value among cards discarded this way.", whose
game, declining it, replays to the end); and an intervening "if that
player has N or fewer cards in hand" of a step's beginning, read of the
hand of the player whose step it is as it triggers and again as it
resolves, and of any other event refused (CR 603.4, 102.1: Lavaborn
Muse's "At the beginning of each opponent's upkeep, if that player has
two or fewer cards in hand, this creature deals 3 damage to that
player.", whose game replays to the end); and a target spell exiled,
off the stack and linked to the permanent whose ability exiled it, and
the card so exiled cast by its owner as that permanent's other ability
resolves refused by name, nothing cast with none (CR 701.13a, 607.2a,
608.2g: Spell Queller's "When this creature enters, exile target spell
with mana value 4 or less." and "When this creature leaves the
battlefield, the exiled card's owner may cast that card without paying
its mana cost.", of whose two games one replays to the end and the other
goes on to All Aboard); and "players can't gain life this turn", no gain
by any effect until cleanup and nothing replacing one, a life total set
higher left as it is (CR 119.7, 119.5, 514.2: Skullcrack's "Players
can't gain life this turn. Damage can't be prevented this turn.
Skullcrack deals 3 damage to target player or planeswalker.", cast in
answer to Kitchen Finks's gain, whose game replays to the end); and a
quoted triggered ability a permanent's own ability gives it until end
of turn beside what it becomes, one of its card's abilities that is in
its characteristics only while the effect lasts, a second instance
refused, and a target card in the graveyard of the player its source
attacks, or attacked before it left combat (CR 113.10, 613.1f, 611.2c,
113.2c, 508.5: Hive of the Eye Tyrant's "{3}{B}: Until end of turn,
this land becomes a 3/3 black Beholder creature with menace and
"Whenever this creature attacks, exile target card from defending
player's graveyard." It's still a land.", of whose two games one
replays to the end and the other goes on to Courser of Kruphix); and
any number of cards of a hand revealed where they are, a reflexive
trigger on that reveal however many it showed, with a target of its own
chosen as it is put on the stack, "X plus 2", and "any other target",
any target but the ability's source (CR 701.20a–b, 603.12, 603.3d,
115.4: Invasion of Tarkir's "When this Siege enters, reveal any number
of Dragon cards from your hand. When you do, this Siege deals X plus 2
damage to any other target, where X is the number of cards revealed
this way. (X can be 0.)"; a changeling card a filter checks in a hand
or library refused by name, not taken for a card it isn't, CR 702.73a).
Magic Online prints no line for that reveal, so its two games stop there
by name rather than take none revealed, which one game's Baral, Chief of
Compliance, recast the next turn, shows wrong. And mana spent only to cast a spell of one card type, perhaps with a
creature type, and never on an ability (CR 106.6, 205.3m: Ancient
Ziggurat's "Spend this mana only to cast a creature spell." and Haven of
the Spirit Dragon's "Spend this mana only to cast a Dragon creature
spell.", which the Tarkir game behind that reveal plays later). And
mana spent only on spells of a creature type said alone, or abilities
of permanents of it: plural or not, "abilities of Dragons", with no
noun, a Dragon permanent's and never a Dragon card's cycling, as
"abilities of artifact sources" are a source's in any zone (CR 106.6,
205.3m, 109.2, 109.2c: Orb of Dragonkind's "{1}, {T}: Add two mana in
any combination of colors. Spend this mana only to cast Dragon spells
or activate abilities of Dragons.", whose game now plays on 22 lines to
that same Tarkir reveal). And a replacement effect on counters being put on a
permanent, as an effect puts them, as a cost does or as it enters with
them, these one event of each kind however many abilities give them, of
the permanents already there but not those entering with it nor its
own (CR 614.1a, 122.6, 614.12, 616.1: Hardened Scales's "If one or more
+1/+1 counters would be put on a creature you control, that many plus
one +1/+1 counters are put on it instead.", whose game now replays to
the end; "twice that many", Corpsejack Menace's, refused by name).
And overload, its cost an alternative one and the spell's text changed
as it is cast for it, "target" to "each", so that it has no targets and
destroys what none could be (CR 702.96a, 702.96b: Damn's "Destroy target
creature. A creature destroyed this way can't be regenerated." over a
hexproof creature, whose two games now play on past it); a target "each"
can't replace, "any target" or "up to two target creatures", carried
and never offered, and a line casting the card for it refused by name.
And surveil, the cards looked at put into the graveyard or back on top
(CR 701.25a: Underground Mortuary's "When this land enters, surveil 1.";
Search for Azcanta still stops at its "Then if you have seven or more
cards in your graveyard, you may transform Search for Azcanta."), the
replay reading
which from the player's next "puts
[X] into their graveyard" or "puts 1 card on top of their library"
line, naming the hidden cards it shows as they go.
And an instruction of each opponent's or each player's: "each opponent
sacrifices a creature of their choice", the one player with a choice
sacrificing as an edict's would, several refused by name, since they
choose in APNAP order before any sacrifices (CR 101.4); and "exile all
opponents' graveyards" (CR 701.13a). The log prints such a sacrifice in
some games and never Kaya's Guile's, so one whose line isn't the next
is chosen by the lines after it, each other choice a way back. And
entwine, the choice of every mode at once for its cost more (CR 702.42a,
702.42b: Kaya's Guile's "Choose two — … Entwine {3}", whose four
"Chosen mode:" lines are its entwine paid; one of its two games now
replays to the end, the other plays on to Concealing Curtains).
And a hand revealed and a card of it chosen or none, "if you do"
followed only if one was (CR 701.20a, 608.2d, 608.2c), as Vendilion
Clique's hand looked at already was: Revealing Eye's "When this creature
transforms into Revealing Eye, target opponent reveals their hand. You
may choose a nonland card from it. If you do, that player discards that
card, then draws a card.", the card chosen discarded if it is still in
that hand (CR 701.9a), so Kaya's Guile's second game replays to the end.
The replay reads such a reveal printed before the discard as the whole
hand, the card discarded in it, as every cached log prints it (Cabal
Therapy's, Persecute's and Revealing Eye's alike), and a discard whose
next line cycles that card is that cost's, not the card chosen.
And a card of each card type exiled from among cards revealed, each
given a type no other is (an artifact creature is of either, CR
205.2b), and the exiled cards put into a hand from exile: Portent of
Calamity's "Reveal the top X cards of your library. For each card type,
you may exile a card of that type from among them. Put the rest into
your graveyard. You may cast a spell from among the exiled cards
without paying its mana cost if you exiled four or more cards this way.
Then put the rest of the exiled cards into your hand.", four or more
exiled refused by name at its cast, so both its games replay to the
end. The replay reads the exiled cards off the unbracketed "chooses
Swamp and Nature's Lore." right after the reveal, as a list of the
revealed names, commas inside a name and all.
And a static's "you control" in layer 2, the controller being the
static's own object's controller as the layers have it (CR 109.5,
613.1b), which waits for an effect changing that object's control (CR
613.8a: Steal Enchantment on the Aura): Annex's "You control enchanted
land.", so its game replays to the end. A permanent whose controller
changes, by a static or a resolved effect, is sick again under its new
controller and leaves combat (CR 302.6, 506.4). The replay follows
"gains control of [Cloudpost] from …" once what changes it has
resolved, and a permanent of that name still the other player's is a
divergence that goes back over the target and what paid for it.
And every card a filter matches in a graveyard put onto the battlefield
together under the control of the player who puts them there (CR
110.2a), what waits for them to enter triggering once all have (CR
603.6a) and a lock read once, before any has moved (CR 101.2):
Replenish's "Return all enchantment cards from your graveyard to the
battlefield.", so its game replays to the end. A hidden card in those
graveyards, a card the engine can't run, an Aura (CR 303.4f) and a card
counting a graveyard as it enters (CR 614.1c) are refused by name.
And "a creature dealt damage this way" read from the damage just before
it, each object dealt damage that is a creature when it would die (CR
700.4), one whose damage was all prevented none (CR 615.1): Pillar of
Flame's "If a creature dealt damage this way would die this turn, exile
it instead.", so its game replays to the end.
And all combat damage prevented until the turn ends (CR 615.1, 514.2:
Fog, Holy Day, Moment's Peace), and a permanent kept from untapping in
the next untap step of whoever controls it then (CR 502.3; Spore Cloud's
ruling: such an effect doesn't track controllers): Tangle's
"Prevent all combat damage that would be dealt this turn. Each
attacking creature doesn't untap during its controller's next untap
step.", so its game replays to the end. Its log prints each attacker's
damage prevented, and an amount only the other of two Champions of the
Parish explains, Luminarch Aspirant's counter on it, sends the replay
back over that target as a payment it can't make does.
And a dies trigger on "this creature or another" (CR 603.2c, 603.10a),
one ability on either event, as Ayara's enters trigger is, its own death
and each other creature's its filter matches looked back at as it last
existed, whichever of them left first in an event that destroys them
together: Headless Rider's "Whenever this creature or another nontoken
Zombie you control dies, create a 2/2 black Zombie creature token.".
And a player locked out during another's turn (CR 101.2, 602.5): Grand
Abolisher's "During your turn, your opponents can't cast spells or
activate abilities of artifacts, creatures, or enchantments.", so its
game replays to the end. The permanents' mana abilities are locked too
(CR 605.1a), and the cards' cycling and graveyard abilities are not (CR
109.2). A locked-out player's madness card goes to the graveyard (CR
702.35a), and an instruction letting them cast from their hand offers
none of it, as one letting a player who "can't cast spells this turn"
now does, where it used to refuse.
And the same lock on every player, its controller too: Stony Silence's
"Activated abilities of artifacts can't be activated.", so its game
replays to the end. Spells are still cast under it.
And "Activate only during your turn" (CR 602.1b, 602.5), and "an
opponent", untargeted, as the one opponent still in the game (CR 806.1,
800.4a), among several refused by name: Wishclaw Talisman's "{1}, {T},
Remove a wish counter from this artifact: Search your library for a
card, put it into your hand, then shuffle. An opponent gains control of
this artifact. Activate only during your turn." An ability from a
graveyard with that limit is refused. The replay reads an ability of a
card its player has suspended, whose text says it works only then
(Greater Gargadon's "Activate only if this card is suspended."), as the
exiled card's, a stop by name, where it looked for a permanent of that
name to come from the stack and gave up.
And "as long as an opponent has eight or more cards in their graveyard"
(CR 611.3a), the graveyard of any player but the static's controller,
and "or fewer" refused, since a player who left the game has none there
(CR 800.4a); and "each opponent mills two cards" (CR 701.17a), among
several opponents refused by name, as the log prints a line apiece:
Thieves' Guild Enforcer, whose game now stops at Kitsune's Technique's
sneak. And a "may" priced by its player's sacrifice, offered only to
one who can pay all of it (CR 608.2d), what follows "if you do" only
if paid, the sacrifice chosen by the lines after it since no line
prints it, a draw of the card's showing it taken: Reactor Raid's "You
may sacrifice an artifact or creature. If you do, draw two cards.",
whose game now stops at Michelangelo's Technique's hidden find.
And "target tapped creature", a permanent's status read from the
battlefield as the target is chosen and as it resolves (CR 110.5,
601.2c, 608.2b): Swift Response's "Destroy target tapped creature.",
whose game goes to the end.
And a card put from its controller's hand that what follows names:
"You may put a creature card from your hand onto the battlefield. That
creature gains haste. Sacrifice the creature at the beginning of the
next end step.", the card chosen of the hand if one matches (CR 609.3),
"that creature" the permanent it became, its haste with no duration
lasting the game (CR 611.2a, 611.2c), and the delayed sacrifice
following that object as the trigger is created, so one that left and
came back is untouched (CR 603.7c, 400.7): Sneak Attack, which runs
whole. And splice, which works only from a hand as a spell of its
quality is cast (CR 702.47a), carried and never offered, a log line
splicing a card a stop by name: Through the Breach, whose 2 games go
on, one to the end. And "until end of turn" said once before several
parts, each lasting that long as if it said so itself (CR 611.2a), its
objects fixed as it begins (CR 611.2c), and a "where X" around them
lifted only where X, counted once (CR 608.2h), can't change between the
parts: Wargling's "until end of turn, this creature gets +1/+0 and
creatures you control gain trample." And a base size set until end of
turn, both stats a number, in layer 7b (CR 613.4b): Mirkwood
Meditator's "you may have this creature's base power and toughness
become 4/2 until end of turn."
And
the replay's inferences: a hand of one card revealed to Duress, which
Magic Online prints without its count ("reveals [Disenchant] with
[Duress]."), read as the whole hand, as its "reveals 5 cards with
[Duress]: …" is; a modal activated ability's mode, quoted after
"choosing" on its line or its text, one of the ability's bullets, a
line saying none of them a stop (Breya's Apprentice); a trigger on
going to a graveyard of a permanent still on the battlefield whose own
mana ability sacrifices it, which no line shows, a stop by name (CR
605.3b: Terrarion's "{2}, {T}, Sacrifice this artifact: Add two mana in
any combination of colors."); a modal trigger's mode, the text of the next
line of its player's from a card of that name being one of the
ability's bullets, a line saying none of them a stop (Dread Presence);
a spell cast by a name that is a prepared permanent's prepare spell, a
card of its own too, cast as that permanent's copy, and going back, from
the hand, when what follows says so (a hand of another size, a
"prepares" line a permanent prepared already couldn't have: CR 723.3a,
723.3c: Scheming Silvertongue's Sign in Blood, "Target player draws two
cards and loses 2 life."); a line of poison counters on a player after
the attacking player's attack, the turn gone on through combat damage
until the engine has them, and no more than the turn's lines show
(Skrelv's toxic); a line removing counters from a permanent
whose own ability on top of the stack removes that kind, that ability
resolving whole, the count checked against the engine's (Thing in the
Ice's ice counter); tokens a line creates "under [a player]'s
control", the newest of that name, checked to be that player's (Fateful
Absence's Clue); the permanents a cost taps, which no line
names, first those no later line of the turn names, each other choice
a way back, and more ways than 128 stopped by name (Battle Screech's
Birds, the Elite Vanguard that attacks after left untapped); a
permanent its own trigger may sacrifice,
tapped for mana first by its controller at priority, the mana floating
until the step ends, or left untapped to go back to (CR 605.3a, 106.4:
Sanctum of Ugin's {C}, sacrificed for the Kozilek, Butcher of Truth cast
with it after), and so is a land a trigger's "unless" returns (Rith's
Grove's Forest, its {G} for the Armageddon after), and so is the one
permanent of its name an ability is about to untap, untapped now, which
the untap would leave as it was (Quirion Ranger's "Untap target
creature." of Fyndhorn Elves, their {G} for the Uktabi Orangutan after);
a draw by an ability that adds mana and draws in a log that never shows
it activated, a mana ability on MTGO when the log was played, stopped
by name, as when its mana was spent no line says (Chromatic Sphere);
mana made for a
sorcery-speed cast with only its maker's objects on the stack and no line
acting before the cast, made once those resolve and the turn reaches the
main phase (CR 117.1a: Gemstone Mine tapped after Windswept Heath's
ability in the upkeep); a spell or ability the log removes for its
targets that the engine resolved instead, a reason to go back to casting
what came after it in response (CR 608.2b: Reverent Mantra above the
second of two Mogg Fanatic abilities); a card exiled with a spell on the
line before a cast line that says nothing of how, the alternative cost
that pays for it, whatever its condition, and with no alternative cost
from a hand the engine runs a stop by name, the card's own refusal first
(CR 118.9: Pyrokinesis, Force of Virtue, Reverent Mantra), or the
additional cost's for a spell with one (Skeletal Scrying), the cards a
spell's graveyard cost exiles that no line names a stop by name; the
division of damage, each target's "for 3" on the cast line, one with
none a stop by name; a hand revealed to Brain Maggot or Kitesail
Freebooter, which the log lists whole before the exile without naming the
card taken, stopped by name, or followed when the source has left and
nothing moves; the card chosen from a hand looked at, which
only its "reveals [X] and puts it on the bottom" line names, none when no
such line comes; the permanent an instruction returned, the one
its "returns" line names, each line answering only as many returns as it
names; the card an instruction exiled from a revealed
hand, which no line names, the one the hand listed after it leaves out,
hidden until a line casts it from exile; a trigger line
reached while the legend rule waits on a choice, which comes before the
trigger goes on the stack (CR 704.3, 704.5j), the copy kept the first and
each other a way back; what a search putting its find onto the battlefield
found, a permanent later lines show acting that no line casts or plays
tried first (Hour of Promise's second Valakut, shown only by its
triggers); what Unmoored Ego found, which no line prints, as many of the
hand as the line after draws for, the graveyard's cards of the name, and
none of the library; a card put from among those looked at that no
line shows acting, taken, behind every name one does, from a target of
a spell its player casts by the end of their next turn whose name no
public zone holds and no line names before (Michelangelo's Technique's
Temur Battlecrier, which Devastating Onslaught later copies); the colour chosen, which few logs print, tried
first among the colours of the opponent's spells and abilities on the
stack, and every colour a way back; a line saying a spell left with its
targets illegal followed only by one of its name that did, not one that
resolved, and a target sacrificed for mana in response (Skirk
Prospector), which no line prints, a way back where it would resolve; a draw by a spell under another that resolves
first, whose shock land's choice no line shows, made on the way (Izzet
Charm under Archdruid's Charm), and any other choice of that spell's
still stopping the draw, since its answer would be read from lines after
it; a card played or cast while its player may
play cards from exile taken from there before the hand, the hand the
way back when what is left in it says so; a mana ability adding mana
for each permanent it counts (Gaea's Cradle) tapped last of a spell's
payments, and tapped first, its mana floating, before a cost returns a
permanent it counts, left untapped the way back (CR 605.3a, 608.2h,
106.4); a card a line returns from the graveyard by its own trigger
waited for until that trigger's "may" is answered (CR 608.2d, 113.6m:
Squee, Goblin Nabob, whose 5 games go on, 2 to the end); and triggers a concession
leaves unshown put on the stack after those it shows; the permanents an
instruction has a player sacrifice, from the log's "sacrifices" lines,
one each, every other choice of permanents of those names a way back;
a cast "by paying {2U} with evoke" for that cost, and a cast line saying
nothing of how never evoke's;
the card chosen from among those looked at and revealed, the log's
"reveals [X] with [Commune with Dinosaurs]" line before the next cast of
the card, and none with no such line;
a card madness exiled cast only by the line its trigger resolved before,
and otherwise put into the graveyard, a cast from the hand of another
card of its name the way back;
an exert, which no line prints, read from the "when you do" lines after
the attack line, of each name as many as name it, and none where none
shows, which takes a Glorybringer with nothing to hit as not exerted;
a line saying a player applied a replacement effect, which comes as the
event it modifies happens and nothing else logs that event, followed
once the engine has applied that card's replacement to an event of that
player's, as what is on the stack resolves or the turn goes on to combat
damage, a card whose text the engine records no such replacement of a
stop by name before anything resolves, one it reads but never applied a
divergence, and in a log that shows replacements an application no line
shows a divergence at the next turn's line, a line for each (CR 614.1a,
614.5: Leyline of Hope, recorded for life gains only);
a spell that answers nothing cast once only the top of the stack has
resolved, in response to the rest (CR 608.1: Cunning Nightbonder before
a Mana Leak at the spell under it);
a card put onto the battlefield attacking where the line before put its
own trigger on the stack, that trigger resolved first, and a divergence
if the engine's trigger put it nowhere (CR 603.4, 508.4: Senu,
Keen-Eyed Protector's "When a legendary creature you control attacks
and isn't blocked, if this card is exiled, put it onto the battlefield
attacking.", whose 2 games replay to the end);
"activates an ability of [X] (Eternalize {2GG})", X a card of that name
in its player's graveyard, a divergence if there is none;
"casts [X] without paying its mana cost with [Y]", Y its player's spell
on top of the stack, the card of the hand Y's instruction casts as it
resolves, only the next cast line read for it, and none cast when the
next cast is another (CR 608.2g: Electrodominance's Crashing Footfalls),
a back face or a spell with a mode or an optional cost so cast stopped by
name; more lines blocking with a token than the engine has creatures of
its name, each the same block, where the engine has every one the log's
"creates" lines made for the blocking player, stopped by name as the log
printing a block twice (CR 509.1a), and a divergence otherwise;
a trigger to be ordered beside others that no line of the turn shows
stopped as one the log doesn't have, as a lone one is, so a City of
Brass tapped to pay beside another trigger is paid for otherwise;
counters that leave the creature dead to state-based actions on it as it
last existed, the trigger of its dying the next line's;
"from the graveyard" by flashback or by the card's own permission,
whichever it has, and stopped by name if it has both;
which of a card's abilities a
line activates, a spell cast in response when the triggers after say so,
a search's card from the line that reveals it, the card a Shoal exiles
from the line before its cast, whoever that line names exiling, with
the log's "(X is 12.)" checked against the engine's X, and an
ability's X announced as the log's "(X is 1)" says, a line whose text
reads more like an ability the engine refuses than any it offers stopped
at that refusal, a -0/-1 counter put by a mana ability the replay
activated accepted once it left its permanent dead (Wall of Roots's
fifth), "puts [X] on bottom of their library with [Y]" followed
by resolving the stack until it is there, a shuffle matched to an
instruction's, the creature sacrificed for flashback, a land the log never
names as a hypothesis, which of two permanents of one name an
activation is of, the cards Michelangelo's Technique puts onto the
battlefield (the sources of the trigger lines right after it, each a
source itself, then a card a later line shows on the battlefield more
times than its player has, as for Goblin Lackey; only choices whose
triggers are the lines', stopping when none is, and none put when no
line shows any, stopping by name at a line of that player's by the end of
their next turn that no way can follow (a spell they can't pay for, a play
never offered them) when every way has diverged, since a hidden card put
may explain it, nor tried when one by the end of its player's next turn
does, and choices taking no more of a name than the lines show tried
before those taking more, so a hand of hidden cards isn't all taken for
the one name a line shows; Tempting Wurm's opponent's cards from their
hand the same way),
the creature sneak returns, another gone back to,
a trigger that draws nothing (Outcaster Trailblazer's mana) resolved
before a play though a later line shows its source drawing, a winner line resolving what ended the game, and
a "becomes plotted" line, which names nobody, as the turn's player's
plot, unless a card of that name on the stack or in exile and not
plotted may be an effect's, and a later cast "without paying its mana
cost" as that plotted card's, and which of the cards drawn this turn
Sylvan Library chooses, which
land Flare of Cultivation puts onto the battlefield, and which card was
cast face down, from the line revealing it or the card with morph a line
names once it is turned face up, looked for in the hand once its player
has priority, after the draw a line in their upkeep comes before, and
resolved before a line turns it face up (CR 702.37e), and the card
Yarok's Fenlurker has an opponent exile, which the log never names, a
hidden card of their hand first and each other name in it after, the
lands Frantic Search untaps, as many of its caster's own as it lets
them and each other set of them by name after, the discard paying an "unless"
from the next discard line, and which face of a two-faced card a line
names and which copy of an adventurer card it casts, and what Vesuva
entered as a copy of, and the cards an activation's cost takes from the
line before it, an activation made in response to what is on the stack
(Grim Lavamancer's, while Rishadan Port's ability waits), Fireblast's
Mountains tapped for mana before they are sacrificed, and a land the
log never names tried only after the turn's other choices, and a
suspended card's time counter lines and the cast its last trigger's
"may" reads ahead, and the ability a target names by its source, a
trigger's "Triggered ability from" or an activated one's source
unbracketed, the counter line before an activation as its cost, and a
counters line naming two kinds ("puts a +1/+1 and a double strike
counter on [Quicksilver, Brash Blur].") as one of each, and an
ability, not only a spell, removed from the stack for want of a legal
target (Mogg Fanatic's, its target sacrificed in response), a search's
find tried among the permanents a later line shows triggering or
activated (Valakut, never cast or played), a trigger line taken for one
of its source's triggered abilities only if its text has as many words in
common with that ability's as with any other of the source's (Phyrexian
Metamorph copying Outcaster Trailblazer adds mana as it enters; a line
drawing a card is the other's), and a trigger line still
unmatched when the turn reaches an attack the log shows after it taken
for a trigger that never came, so an earlier choice is gone back to,
and a "reveals [Goblin Piledriver]" line taking the "may" of a search
that reveals what it finds (Goblin Matron's), and a "draws a card with
[Argothian Enchantress]'s ability" line resolving only the topmost
trigger of that name, not every one down to the last (two Argothian
Enchantress triggers with Enchantress's Presence's between them), and
an attack's cost and cumulative upkeep, neither ever printed paid, paid
with the first payment found, the upkeep declined if a later line
can't then be followed, and an ability its controller activates in
their own combat with nothing to answer activated after combat damage
when the engine's game outlasts the log's (Mogg Fanatic attacking, then
sacrificed for the last point), and an activated ability's target, of
two permanents of one name, tried as the other too (Rishadan Port on one
of two Forests), triggered abilities of one name put on the stack in
the other order when what follows says so (two suspended Search for
Tomorrows, the one with a counter left resolving second), and a card cycled in response to what is on the stack
if what follows says so (Eternal Dragon cycled with the Swamp Rishadan
Port's ability is about to tap, keeping the Wasteland activated next
untapped), and a trigger line naming no target for an "up to one"
slot taken as none chosen, and a modal spell's mode from the quoted
text on its line or the "Chosen mode:" line after it, the log's digits
read as the card's number words, and its targets read for that mode
alone in saying whether it answers a spell on the stack (Izzet Charm's
2 damage at a Noble Hierarch cast just before it, once it resolved), and a permanent a cost sacrifices that the log never names, of those
a later line names as a permanent the one it names last first, a land
played or a card cast naming another card of its name (Dust Bowl's
land, a Plains before the Mishra's Factory activated three turns on), and
a card discarded to pay for its own ability, a cost discarding "this
card", activated from a hand, where the engine activates nothing yet: a
line not followed, whatever the stack holds, rather than a search for a
permanent of its name (Sokenzan, Crucible of Defiance's channel in
response to Scrawling Crawler's trigger), and a "you may pay" whose
payment would do what the engine refuses (Ashling's transforming into a
back face it can't run) declined with no way to go back to, never the
payment called illegal, and a trigger line that never came, or one the
log doesn't show, gone back for to the searches, targets and choices
before it, but to a spell's payment only where the trigger's card may
trigger on a tapping (City of Brass) or the ways of paying differ in
more than which permanents tap, in life, damage, a counter or a
sacrifice (Valakut, the Molten Pinnacle's "Whenever a Mountain you
control enters, if you control at least five other Mountains, you may
have this land deal 3 damage to any target.", whose game goes to the
end once the Stomping Ground Nature's Lore found 33 lines before it is
reached past the payments since), and a search's find that enters the
battlefield tried first as a permanent of its player's that later
lines show triggering, then as the one with the most of the basic land
types those permanents' text names, a land the log never names still
last (CR 205.3i: Hour of Promise's two Valakuts, each triggering for the
Cinder Glade after, and the Mountains a Fabled Passage and a Topiary
Stomper found for Valakut's five, three of its games now replaying
to the end, where going back through every earlier find ran out of
tries). One divergence was the engine's own, found by the full
run: a resolved effect's fixed set held a creature that had left the
battlefield, and the layers panicked reading it (CR 400.7, fixed). The
top of the worklist now: Adeline, Cunning Nightbonder, Fact or Fiction
and Michelangelo's Technique (5 each); of the 6 games Veteran Survivor
stopped, one replays to the end and the rest stop at other cards
(Horror of the Broken Lands's cycling trigger, Hopeful Initiate's
training, Lurrus, Deftblade Elite's provoke, Malcolm's discard), and a
target card in a graveyard let Withered Wretch's game replay to the end
too; of the 8 games Tarmogoyf and Terravore stopped, four replay to the
end; of the 4 games Goblin King stopped, three replay to the end and one
stops at Tormod's Crypt; of the 18 games a modal spell stopped, seven
replay to the end, one stops at Ghastly Demise's "if" after Pyroblast's
"if it's blue", four at
Archdruid's Charm, whose modes a search's "With" wraps, one at
Kolaghan's Command's "choose two", and the rest at other cards
(Tarmogoyf, Huntmaster of the Fells, Nulldrifter, Phyrexian Obliterator,
Forbidden Orchard); of the 5 games Cunning Nightbonder stopped, one replays to the end
and four stop at other cards (Malcolm's discard, Brain Freeze's mill,
Outcaster Trailblazer's plot, Nulldrifter's cast trigger); of the 4
games Price of Progress stopped, three replay to the end
and one stops at Earthquake's X; of the 5 games Smother stopped, two replay to the end and three
stop at other cards (Ghastly Demise's "if", Siege-Gang Commander's
sacrifice, Pyroblast's modes); of the 5 games Powder Keg stopped, two replay to the end and three stop at
other cards (Siege-Gang Commander's sacrifice, Goblin Tinkerer, Circular
Logic); of the 5 games Eternal Dragon's landcycling stopped, two
replay to the end and three stop at other cards (Decree of Justice's X,
Soltari Champion, an exile line of Swords to Plowshares); of the 7 games
Elephant Grass stopped, two replay to the end, three stop at other cards
(Thermokarst, Hypnotic Specter, Reckless Abandon) and two at a log that
names a player where a card should be ("plays P1"); of the 7 games Quicksilver stopped, one replays to
the end, four stop at Blazing Shoal's exile from hand, one at Wayward
Guide-Beast and one at Frostboil Snarl; of the 9 games a counter line before an
activation stopped, Triskelion's replays to the end, Quest for Pure
Flame's four stop at its own "With", and the rest at other cards'
abilities (Shriekhorn's mill, Barbarian Ring's threshold, Wishclaw
Talisman's "only during your turn"), one of them, Khalni Heart
Expedition's, at a Lightning Helix its opponent's fetchland must have
found a red source for, which the 512 choices the replay goes back
through don't reach; of the 9 games Stifle stopped, four replay to the end and the
rest stop at Hydroblast (2) and Red Elemental Blast, modal spells, at
Overload's "if" and at Goblin Tinkerer's damage; of the 11 games Grim Lavamancer's exile line stopped, four replay
to the end and the rest stop at other cards (Triskelion, Recurring
Nightmare, Smother, Tarmogoyf, Red Elemental Blast among them), of
Psychatog's two one does and the other stops at Fact or Fiction, and of
the 12 a discard paying an ability stopped (Survival of the Fittest's
mostly) one does, the rest stopping at Squee, Goblin Nabob (4), Wirewood
Symbiote's return (3), Basking Rootwalla's madness (2), Goblin
Piledriver and Goblin Sharpshooter; of the 15 games a suspend line
stopped, one of Ancestral Vision's two replays to the end, Lotus
Bloom's 2 stop at its mana ability ("three mana of any one color"),
Greater Gargadon's 4 at its own ability from exile (2) and other cards
(Escape to the Wilds, Wayward Guide-Beast), and the rest at other cards
(Boros Charm in 2, Kozilek, Elite Spellbinder, Prismatic Omen,
Scavenging Ooze, Kinscaer Sentry, Sea-Dasher Octopus's mutate); of the 8 games Vesuva stopped and the 2 Thespian's Stage did,
one of the Stage's replays to the end and the rest stop at other cards
(Harmonic Prodigy's additional trigger, Pithing Needle's card name,
Search for Tomorrow's suspend, Trading Post's counters, Price of
Progress's "each player" among them); of the 34 games two faces stopped, Hagra
Broodpit's and Scalding Viper's among them, one replays to the end and
18 stop at other cards (Stomp, Lizard Blades, Ayara), 10 at a
transforming card's other text (Invasion of Ixalan's "With" in 4) and 5
at a split or prepare card; of the
Solitary Confinement and Masticore games, five now replay to the end
and the rest stop at other cards (Elephant Grass's cumulative upkeep,
Replenish, Goblin King, Eternal Dragon's landcycling). No
divergence is left: those the run found were the replay's (the game's
last trigger never shown resolving, a payment search that stopped adding
sources once it had as much mana as the cost, of the wrong colour from
Wild Growth's Forest, a block or
an activation of the wrong one of two permanents of one name, a ritual's
mana cast away in the draw step, a filter land's floating mana never
tried, a fetchland's find behind more than the 64 later choices the
replay went back through, now 512; and, once morph and "artifact or
enchantment" let games run further, Goblin Lackey's card taken for one
cast because another of its name was, Naturalize aimed at its caster's
own Mox Diamond rather than its opponent's, a winner line after an
attack that never dealt its combat damage, a Dark Ritual cast in combat
for a Phyrexian Arena that waits for the second main phase, and the
discard paying Survival of the Fittest taken for Gerrard's Verdict's,
until the cost ran, as an activation in response; and, once Masticore let a game run on, a Goblin
Lackey "may" guessed taken reported as a divergence where declining it
reached the same line and stopped at Eternal Dragon's landcycling, now
the stop reported, since a line not followed yet says more than a
guess's divergence there), each fixed; and one was the engine's
reading, Cavern of Souls's mana ability, whose "spend this mana only"
binds a description and no target, taken for an ability that isn't a
mana ability and carried, where now the card is refused by name (CR
605.1a).

### Post-rotation Standard

The player wants post-rotation Standard playable first, ahead of
Commander, so the engine has a card milestone beside the replayed games:
[`post-rotation-standard.txt`](../vivisurgeons-insight/milestones/post-rotation-standard.txt),
Insight's list of the 3,825 cards Scryfall makes legal in Standard after
the early-2027 rotation. It has no games. Each card either runs or is
stopped by name.

```
chancellor-logs cards crates/vivisurgeons-insight/milestones/post-rotation-standard.txt --top 40 --json cards.json
chancellor-logs gate-cards cards-baseline.json cards-after.json --allow cards-allow.txt
chancellor-logs card NAME...      # one card, as `cards` reads it
```

`cards` reads every name of a list (`#` lines aside) and gives each card
one of four statuses, worst first: **not in the bulk file**; **Insight
can't read it**, a line of the card, or of a token it makes, that
Insight's grammar breaks on (`Whose::Insight` on the refusal, so the
engine never sees the card and Insight's own batches, which work the same
list first, own it); **refused** at a reason, the node `Unrunnable::node`
names (what the worklist ranks by, most cards first, with examples); or
**runs**. A card that runs **runs whole** when it carries nothing (below):
every ability it has is one a game offers. `cards` counts both, and ranks
the kinds of ability the cards that run carry (an activated ability, crew,
warp, …) by the cards carrying each, as it ranks refusals. The JSON holds
the counts and each card's status, with its reason and the whole message
when it is refused, or what it carries when it runs. `gate-cards` fails,
naming each card, on a card that ran and no longer runs, one that ran
whole and now carries an ability, one that still runs but carries more
abilities nothing offers, a card whose status got worse, or a card gone
from the run. A card refused at one node and then another is no breach: a
rule that gets it past its first stop shows its next. Otherwise it passes
and prints the cards gained.

Its `--allow` file is the replay gate's, card by card: one line per
allowance, `<kind> <card> | <why>` (a card's name has spaces, and none has
a `|`), `#` comments and blank lines aside, and a line without a why fails
the gate. `refusal` lets a card that ran be refused, or carry what it ran,
because a silent guess became a named refusal; `insight` lets a card become
one Insight can't read, because Insight now breaks on a line it read
wrong. Nothing allows a card gone from the run or from the bulk file. The
gate prints each allowance used with its why, and every line no card used,
to delete. A missing file allows nothing. An allowance says why the card
was wrong before; it is never a way to raise the baseline.

**What "runs" means** is exactly what `card` has always said "runs" for:
`Game::reads` refuses nothing. That is, before any game:

- the card is in the bulk file, and Insight reads every line of every face
  it can be cast or played by: its front, and its back unless it is a
  transforming card (CR 701.27a), whose back face is reached only by
  transforming;
- the engine lowers every ability of those faces but the non-mana
  activated abilities below, and every token it creates runs too. A mana
  ability it can't run refuses the card, except a "where X is" amount
  other than a count, which `mana_ability` carries as a non-mana
  ability (Redshift, Rocketeer Chief's);
- a land needs nothing more. Any other card can be cast for its mana cost,
  or for an alternative cost or by suspend when it has one. A battle must
  be a Siege (CR 310.9a), and an Aura must have an enchant ability the
  engine reads (CR 303.4a).

It does **not** mean that every ability works. A non-mana activated
ability the engine can't run is carried, so the card still runs, and
nothing offers that ability. It is refused only if a game's line
activates it. This covers loyalty, power-up and exhaust abilities, equip,
crew, and the alternative costs and keyword costs `card` lists
(sneak, kicker, flashback, typecycling and the rest). So does a
transforming card's back face that the engine refuses, refused only as it
transforms. `card` prints each of these as "carried, never offered: …",
and the JSON keeps them as the card's `carried`. A game can still refuse
a card that runs at a check only play makes: a hidden card named, a cost
the moment can't pay.

**At its writing (2026-12-21) 1,591 of the 3,825 ran (41.6%)**, 1,851 were
refused by the engine at 379 reasons, Insight couldn't read 383, and none
was missing from the bulk file. 283 of the cards that ran carried at least
one ability nothing offers. The top of the worklist was KeywordOn (66
cards: exhaust, max speed and boast), Effect::Action (59), Chapter (48),
Effect::Move (46), Station (42), Effect::If (41) and With (37).

Exhaust came first, a general rule: "Exhaust — [Cost]: [Effect]" is that
ability, activated only once (CR 702.177a), the once-only limit
power-up's already had (CR 702.193a), kept apart from power-up's cost
reduction. An exhaust or power-up mana ability is refused by that name
(Loot, the Pathfinder). So is any card that reads exhaust abilities: Sala, Deck
Boss's "with an exhaust ability", Boom Scholar's cost change and the
triggers on activating one. **That ran 23 more cards, 1,614 of 3,825
(42.2%)**, among them Prowcatcher Specialist, Camera Launcher, Liliana the
Repentant and Shimmering Citadel. 293 of the cards that run carry at least
one ability nothing offers, so 1,321 run whole (34.5%). Ten of the 23 are among them, and in four
the exhaust ability itself is carried, so nothing the text adds is
offered: Greasewrench Goblin's "Discard up to two cards", Rebellious
Captives' earthbend, Riverchurn Monument's "any number of target
players" and Spire Mechcycle's tapping cost. That is "runs" as it has
always been for an activated ability. The exhaust cards that still stop now stop at
their next node: Afterburner Expert's trigger on an exhaust activation,
Jeong Jeong's firebending. KeywordOn is down to 33 cards, max speed's and
Baron Helmut Zemo's boast, below Effect::Action (59), Chapter (48), Effect::Move (46),
Station (42), Effect::If (41) and With (37). What keeps the 293 from
running whole, by the cards carrying each kind: an activated ability the
engine can't run (220), crew (36), warp (17), a loyalty ability (10), a
transforming card's back face (7), sneak (7) and kicker (3).

Sagas came next. A chapter symbol is a triggered ability (CR 715.2): "{rN}—[Effect]"
triggers when lore counters put on its own Saga take their number from
below N to at least N (CR 715.2b), once for each chapter one event
crosses (CR 715.2c). A Saga enters with a lore counter (CR 715.3a), the
active player puts one on each of their Sagas with a chapter ability as
their precombat main phase begins (CR 505.4, 715.3c), and a Saga with as
many as its final chapter number is sacrificed once no chapter ability of
its is waiting or on the stack (CR 715.4). Read ahead (CR 702.155) is
refused by name. A flavour word ("I, II, III, IV — Stampede! — …") has no
rules meaning (CR 207.2d), so the instructions are read without it.
**That ran 8 more cards, 1,622 of 3,825 (42.4%), 1,329 of them whole
(34.7%)**, all eight whole: Avengers: Under Siege; Burn, Burn, Tree and
Fern; Year of Hell; and five Summons (Anima, Choco/Mog, Esper Ramuh, Fat
Chocobo, G.F. Ifrit). The other 40 Sagas now
stop at a chapter's own instructions: Effect::During, Effect::Move,
Effect::DelayedNext and the rest. Chapter is gone from the worklist, whose
top is now Effect::Action (61), most of it empower Jace.

Empower Jace came next (CR 701.71a): if its controller controls no Jace
planeswalker token, it creates a blue Jace planeswalker token with 0
loyalty, "[−1]: Surveil 1." and "[−3]: Draw a card.", then puts N loyalty
counters on the Jace planeswalker token they control. A Jace that isn't a
token and an opponent's Jace token get none, and a choice among several of
one's own Jace tokens is refused by name. **That ran 9 more cards, 1,631
of 3,825 (42.6%), 1,337 of them whole (35.0%)**: Academic Ascent, Arcane
Amphisbaena, Keeper of the Quiet Hour, Mindseeker Oculus, No Admittance,
Protege's Awakening, Repurposed Enforcer and Solve for Disappointment whole,
and Theorist's Proxy carrying an activated ability. The other ten stop at a
second node. Effect::Action is down to 42, most of it earthbend, connive,
endure and blight.

Then connive (CR 701.50a): a permanent's own "it connives" has its
controller draw a card and discard a card, then put a +1/+1 counter on it
if the card discarded was nonland. A conniver that has left still
connives, its last controller drawing and discarding (CR 701.50b), with
the counter going on nothing. A target that connives is refused by name,
since one that has become illegal connives not at all (CR 608.2b), and so
is "connive X". Counting the discarded cards by type now refuses a card
whose type line the engine can't read, rather than counting it as a land.
**That ran 6 more cards, 1,637 of 3,825 (42.8%), 1,344 of them whole
(35.1%)**: A.I.M. Scientists; Doc Ock's Henchmen; Kang, Temporal Tyrant;
Madame Masque; Prowler, Clawed Thief; and Red Room Recruit.
Effect::Action is down to 32, most of it earthbend, endure and blight.

Station came next (CR 702.184a): "Tap another untapped creature you
control: Put a number of charge counters on this permanent equal to the
tapped creature's power. Activate only as a sorcery", the rule's own
words read by Insight and offered as any activated ability is. The
tapped creature is the one the cost named, as "the sacrificed creature"
was, and its power is read as the ability resolves (CR 608.2h). "Another"
now keeps an activated ability's tapping cost off its own source, as it
did a sacrifice's. A station symbol "{N+}[abilities]" is a static ability
on itself while it has N or more charge counters (CR 722.2a), read where
its abilities are keywords the layers grant or a static that changes
characteristics; a row of a triggered, activated or rules-only ability is
refused by name. The power and toughness box makes the permanent an
artifact creature with that base power and toughness at its threshold
and leaves it none before (CR 722.2b–c). Only the reminder text says which
striation holds it, which Insight doesn't read, so a card with one station
symbol is read and one with several is refused by name. Oracle text prints
the rest of a striation on lines after its symbol, which Insight reads as
abilities the card always has: those are refused by name and on Insight's
queue. **That ran 16 more cards, 1,653 of 3,825 (43.2%), 1,360 of them
whole (35.6%)**, all sixteen whole: Atmospheric Greenhouse, Class-F
Shuttlecraft, Enterprise NX-01, Extinguisher Battleship, Galvanizing
Sawship, Oberth-Class Starship, Pinnacle Kill-Ship, Rescue Skiff,
Susurian Dirgecraft, Suurok-Class Science Vessel, U.S.S. Cerritos, U.S.S.
Enterprise-A, Uthros Scanship, Warmaker Gunship, Wedgelight Rammer and
Wurmwall Sweeper. Station is gone from the worklist; the other station
cards stop at a row of a triggered or activated ability, a striation's
next line, or a node of their own. Since Insight's b117 a striation's next
line is its symbol's row too (Insight's [station-striation]), so those
cards are refused at what the row holds instead, and a power and
toughness box is read beside several rows of one threshold. Class-4
Tactical Cube runs; no card of the milestone moved (1,680 run, 1,385
whole, before and after).

Then changeling (CR 702.73a): "This object is every creature type", a
characteristic-defining ability that works in every zone (CR 604.3) and
applies first in layer 4 (CR 613.3), so the card's own characteristics
hold every creature type Insight's vocabulary names, in a hand, a library
and a graveyard too, and no effect removing abilities undoes it. A
changeling card the engine can't lower is still every creature type
wherever a filter reads it, its "Changeling" line read off its words. On
what is neither a creature nor kindred it is refused by name (CR 205.3d).
**That ran 13 more cards, 1,666 of 3,825 (43.6%), 1,373 of them whole
(35.9%)**, all thirteen whole: Changeling Wayfinder, Chitinous Graspling,
Chomping Changeling, Feisty Spikeling, Firdoch Core, Flock Impostor,
Gangly Stompling, Graveshifter, Mischievous Sneakling, Prideful
Feastling, Sizzling Changeling, Taurean Mauler and Three Tree Mascot.

Then several target cards returned from a graveyard: "Return up to two
target creature cards from your graveyard to your hand" is one word
"target" naming up to two cards, each slot up to one and no card chosen
twice (CR 115.6, 601.2c), each returned as one target is, and an illegal
one left where it is (CR 608.2b). Only from the graveyard of the player
whose hand they go to; an exact number of targets is refused by name. A
commander returned from a graveyard to a hand is now refused by name, as
it was from the battlefield, since its owner may put it into the command
zone instead (CR 903.9b). **That ran 5 more
cards, 1,671 of 3,825 (43.7%), 1,378 of them whole (36.0%)**, all five
whole: Fight On!, Ishgard, the Holy See // Faith & Grief, Macabre Waltz,
Pull from the Grave and Rite of Renewal.

Then "This ability triggers only once each turn", printed on a triggered
ability: each object's ability triggers at most once each turn, a later
triggering that turn none at all, and a new object's is another (CR
400.7). The limit is applied once, as each trigger becomes pending, so a
trigger waiting to be ordered or for another's targets isn't counted
twice. One from a card off the battlefield, which nothing keys, is
refused by name as it triggers, and a granted one is refused. **That ran 8 more cards,
1,679 of 3,825 (43.9%), 1,385 of them whole (36.2%)**: Battle-Scarred
Survivalist; Crossbones, Malicious Mercenary; Flying Octobot; G'raha
Tia; Grand Nagus Zek; Mary Jane Watson; and Mechan Assembler whole, and
Venat, Heart of Hydaelyn carrying its back face.

Then "whenever you gain life", read as whenever a source causes you to
(CR 119.9): each source's gain is its own event, so two lifelinkers'
combat damage dealt at once triggers it twice (CR 120.3f, 510.2), a
gain of 0 or under "can't gain life" none, and "that much" is the life
gained, a replacement's "plus 1" included. "You", "a player" and "an
opponent" are read; any other player is refused. **That ran 15 more
cards, 1,695 of 3,825 (44.3%), 1,399 of them whole (36.6%)**: Ajani's
Pridemate; Blech, Loafing Pest; Bloombrute; Comforting Counsel; Drogskol
Reaver; Excalibur II; Lyra, Archangel of Dawn; Marauding Blight-Priest;
Minwu, White Mage; Neelix, Moral Support; Pest Mascot; Tigra, Feline
Fury; Twinblade Paladin; and Unflinching Hortimancer whole, and Leonardo,
Cutting Edge carrying its sneak.

Then "return a land card from your graveyard to your hand" with no
target: the card is chosen as the instruction resolves (CR 608.2d,
115.10a), from the cards of that kind in the graveyard of the player
following it, with nothing to choose when there are one or none. A
graveyard holding a card the game can't read is refused by name, since
that card may be one of them, and a commander chosen is refused, as a
target one is (CR 903.9b). The replay answers the choice with the card
the log's "is returned to … hand from the graveyard" line names, and a
line naming none of them is unfollowed. In a replay the mill before
such a return leaves cards the log hasn't named yet, so Inspiration from
Beyond and its kin refuse there. **That ran 4 more cards, 1,699 of 3,825
(44.4%), 1,402 of them whole (36.7%)**: Fell Gravship, Inspiration from
Beyond and Pothole Mole whole, and Carrion Cruiser carrying its crew.

Then an intervening "if" of what happened this turn (CR 603.4): morbid's
"if a creature died this turn", counted ("two or more") and "under your
control" read of each permanent as it last existed on the battlefield
(CR 700.4, 608.2h), from a record of what died this turn; disappear's
"if a permanent left the battlefield under your control this turn" and
void's "if a nonland permanent left the battlefield this turn", from the
record of what left; "if you gained life this turn"; and "if an
opponent lost life this turn" (CR 119.3). A land that died doesn't
count for a creature, and a creature of another player's doesn't for
"under your control". **That ran 19 more cards, 1,718 of 3,825 (44.9%),
1,419 of them whole (37.1%)**: Bloodline Recollector, Cackling Prowler,
Elegy Acolyte, Emeritus of Woe, Essenceknit Scholar, Foot Mystic,
Insatiable Skittermaw, Insectoid Exterminator, Interceptor Mechan,
Kavaron Skywarden, Michelangelo, Game Master, Needletooth Pack,
Planetary Bombardment, Slumbering Cerberus, Stromkirk Bloodthief,
Voidforged Titan and Wardens of the Cycle whole, and Lord Dregg, Insect
Invader and Rat King, Verminister carrying an activated ability.

Then the same intervening "if" of what entered and what was cast this
turn: "if an artifact entered the battlefield under your control this
turn", read of each permanent as it entered (CR 603.10) from a record of
what entered this turn, wherever it is now, "another" other than the
ability's source; and "if you've cast two or more spells this turn",
counted among the spells its controller cast, by their characteristics
as each became cast (CR 601.2i). A spell's mana value cast this turn is
refused, since the record keeps no X (CR 202.3e). **That ran 4 more
cards, 1,722 of 3,825 (45.0%), 1,423 of them whole (37.2%)**: Iron Man,
Master of Machines; Reverberating Summons; Sulu, Space Swashbuckler; and
Wary Farmer, all whole.

Then infusion's static "as long as you gained life this turn", read of
the static's controller (CR 109.5, 119.3) by the layers each time they
run (CR 611.3a), so another player's gain doesn't count and the effect
ends with the turn. **That ran 2 more cards, 1,724 of 3,825 (45.1%),
1,425 of them whole (37.3%)**: Thornfist Striker and Ulna Alley
Shopkeep, both whole.

Then the same conditions said of an instruction rather than of a
trigger: Old-Growth Educator's "put two +1/+1 counters on it if you
gained life this turn" and Thoughtweft Charge's "If a creature entered
the battlefield under your control this turn, draw a card", read as the
instruction is followed (CR 608.2c), "you" its controller (CR 109.5).
**That ran 3 more cards, 1,728 of 3,825 (45.2%), 1,428 of them whole
(37.3%)**: Old-Growth Educator, Poisoner's Apprentice and Thoughtweft
Charge, all whole.

Then a spell's later paragraph that names the earlier one's target,
infusion's "If you gained life this turn, that creature's controller
loses 3 life." after Foolish Fate's "Destroy target creature.": the two
lowered as one, in order (CR 608.2c), the later one's reference the
earlier one's target. Only a later paragraph that binds nothing of its
own is, and only a reference to the paragraph just before; a cast
trigger's target is refused. **That ran 2 more cards, 1,730 of 3,825
(45.2%), 1,430 of them whole (37.4%)**: Efflorescence and Foolish Fate,
both whole.

Then South Pole Voyager's "If this is the second time this ability has
resolved this turn, draw a card.": the game counts each permanent's
printed triggered and activated abilities as they resolve this turn,
of the permanent as the object it is (CR 400.7), one removed for its
targets or its intervening "if" not counted (CR 608.2b, 603.4). A
spell's count of its own is refused as it is read, and a delayed or
reflexive trigger's as it resolves, since the game counts neither.
**That ran 4 more cards, 1,734 of 3,825 (45.3%), 1,434 of them whole
(37.5%)**: Jake Sisko, War Correspondent; South Pole Voyager; Tannuk,
Memorial Ensign; and Venom Connoisseur, all whole.

Then Stock Up's "Put two of them into your hand and the rest on the
bottom of your library in any order.": as "one of them" is, that many of
the cards looked at, chosen as it resolves, all of them when there are no
more (CR 609.3). Only "two of them" itself is: a kind among them ("two
creature cards from among them") is still refused. The replay, which
would take the first two and couldn't take them back, stops there by
name. **That ran 2 more cards, 1,736 of 3,825 (45.4%), 1,436 of them
whole (37.5%)**: Rakshasa's Bargain and Stock Up, both whole.

Then Springbloom Druid's "you may sacrifice a land. If you do, search
your library for up to two basic land cards": a "may" whose first
instruction is its player's sacrifice of one or a number of permanents
is offered only to a player who can pay all of it (CR 608.2d), the
permanents chosen as it resolves, and what follows "if you do" is
followed only if it was paid. The log prints neither the sacrifice nor
the choice, so the replay takes the "may" first, declining the way
back, and chooses the permanent by the lines after it; a draw line of
the card's shows it taken. **That ran 6 more cards, 1,744 of 3,825
(45.6%), 1,443 of them whole (37.7%)**: Entrust the Spark; In the Pale
Moonlight; Larval Scoutlander; Midgar, City of Mako // Reactor Raid;
Springbloom Druid; and Vengeful Villagers.

Then High-Society Hunter's "you may sacrifice another creature": one
permanent other than the ability's source (CR 113.7), read as it
resolves, so one with no permanent for its source (a spell's, or a
trigger's from a hand, a graveyard or exile) is refused by name, as is
each player's sacrifice of another. **That ran 8 more cards, 1,752 of
3,825 (45.8%), 1,450 of them whole (37.9%)**: Automated Warfare System;
Beetle-Headed Merchants; Comet Crawler; High-Society Hunter; Namazu
Trader; Swarm Culler; and Vampire Gourmand, all whole; and Sephiroth,
Fabled SOLDIER, its back face carried.

Insight's own batches then took the count to 1,755, 1,451 of them whole.
Then blight: "blight 2" puts that many -1/-1 counters on a creature its
controller controls (CR 701.68a), chosen as it resolves, none with no
creature (CR 609.3), and a "may" that begins with it isn't offered to a
player who controls none (CR 701.68b); one that blights after something
else, "the blighted creature" (CR 701.68c), "blight X" and an
opponent's blight stay refused by name. Magic Online prints the choice,
"blights [Goblin Matron] 1.", which the replay reads it from, and a
"may" no such line shows is declined. **That ran 4 more cards, 1,759 of
3,825 (46.0%), 1,455 of them whole (38.0%)**: Blighted Blackthorn;
Boggart Mischief; Scuzzback Scrounger; and Sourbread Auntie, all whole.

Then a reflexive trigger after a "may" priced by a sacrifice or a
blight: Dahar Master's "you may sacrifice another nonland permanent.
When you do, this creature deals 2 damage to any target" makes its
trigger only once the price is paid, which the "may" is offered only if
it can be (CR 603.12, 608.2d, 701.68b), and the trigger's targets are its
own, chosen as it is put on the stack, the trigger removed with none
legal (CR 603.3d). It binds nothing the price chose, so "the sacrificed
creature" stays refused, as does a reflexive trigger after any other
"may" but a discard. **That ran 8 more cards, 1,767 of 3,825 (46.2%),
1,463 of them whole (38.2%)**: Dahar Master; Felothar, Dawn of the
Abzan; Gastal Blockbuster; General Traag, Heart of Stone; Lithobraking;
Selfcraft Mechan; Warren Torchmaster; and Winter, Tormented Loner.

Then a reflexive trigger after a "may" priced by mana: Weapons Vendor's
"you may pay {1}. When you do, attach target Equipment you control to
target creature you control" pays as the "may" resolves, offered only
to a player who can (CR 118.12, 608.2d), and makes its trigger only once
paid (CR 603.12). Magic Online prints no payment, so the replay declines
first and pays on the way back a trigger's line asks for. {X}, a cost of
more than mana, and another player's mana stay refused by name. With
Insight's batches since, at 1,769 and 1,463 whole, **that ran 1 more
card, 1,770 of 3,825 (46.3%), 1,464 of them whole (38.3%)**:
Weapons Vendor; Ty Lee, Speed, Ant-Man, Lich's Relic and Passenger Ferry
now stop at their trigger's instructions instead.

Then "target creature can't block this turn": a restriction on that
object as it is now (CR 400.7, 509.1b), which no declaration of blockers
may disobey until cleanup ends it (CR 514.2). Over a set of creatures,
whose restriction would reach ones arriving later (CR 611.2c), it stays
refused by name. **That ran 5 more cards, 1,775 of 3,825 (46.4%), 1,470
of them whole (38.4%)**: Duel Tactics; Frenzied Goblin; Summit
Intimidator; Ty Lee, Artful Acrobat; and Zog, Triceraton Castaway, all
whole; and Sower of Chaos's activated ability is now offered.

Then a discard's reflexive trigger with a target, as the sacrifice's
already had: Tether Technician's "you may discard a card. When you do,
this creature deals 2 damage to any target" chooses its target as the
trigger is put on the stack (CR 603.3d). **That ran 2 more cards, 1,777
of 3,825 (46.5%), 1,472 of them whole (38.5%)**: Awaken the Honored Dead
and Tether Technician, both whole.

Then an owner's choice of an end of their library: Trip Up's "Target
nonland permanent's owner puts it on their choice of the top or bottom
of their library" asks the permanent's owner, not the spell's
controller, as it resolves (CR 608.2d), and puts it in their own
library (CR 400.3); one no longer there is left alone (CR 608.2b), and a
commander, which its owner may send to the command zone instead (CR
903.9b), stays refused. Magic Online prints the choice, "puts [X] on top
of their library with [Trip Up].", which the replay answers it from as
that line is followed. A target other than a permanent, and a player
other than the owner choosing, stay refused by name. With Insight's
batches since, at 1,778 and 1,472 whole, **that ran 4 more cards, 1,782
of 3,825 (46.6%), 1,476 of them whole (38.6%)**: Lost in
Space; Return to the Sewers; Trip Up; and Uncharted Voyage, all whole.
Plan for All Outcomes now stops at its "up to one other target" instead.

Then "another target" beyond a permanent's own enters trigger: Loxodon
Battle Priest's "At the beginning of combat on your turn, put a +1/+1
counter on another target creature you control" may target any creature
but the ability's source (CR 113.7), in any triggered or activated
ability naming no target before it, the trigger removed with none legal
(CR 603.3d), and a `Let`-bound one is read again ("If that creature is a
Bear"). A source that is no permanent (a card cycled into a graveyard)
is none of them, as for "any other target". A spell's "another target",
a target card in a graveyard and an up-to-one binder stay refused by
name. **That ran 15 more cards, 1,797 of 3,825 (47.0%), 1,500 of them
whole (39.2%)**: Ascendant Dustspeaker; Blooming Stinger; Fang Guardian;
Foot Elite; Gladiolus Amicitia; Guru Pathik; Little Bear; Loxodon Battle
Priest; Nanoform Sentinel; Passenger Ferry; Riling Dawnbreaker; Saru,
Unthreatened; Shredder, Unrelenting; Starling, Aerial Ally; and
Tributary Vaulter, all whole but Passenger Ferry and Shredder; and the
activated abilities of Aetherjacket; Deserter's Disciple; D'Vana Tendi,
Optimistic Ensign; Eardrum Rattler; Earth Kingdom Protectors; Formidable
Speaker; Goblin Smuggler; Ingenious Leonin; Liliana the Faultless;
Patriot, Shield Wielder; and Rescue Girl, First Responder are now
offered, so they run whole too.

Then an "up to one" target bound and read again: Beorn the Fierce's "put
a trample counter on up to one target creature you control. It becomes a
Bear in addition to its other types" binds one slot that may be left
empty (CR 115.6), and each later "it" reads an empty one as an illegal
target is read (CR 608.2b): an instruction on it does nothing, and an
amount of it ("life equal to that creature's power") is refused rather
than read as 0. "Up to one other target" binds the same way. An up-to
binder that is a card in a graveyard or a spell stays refused by name,
and so does "you may … up to one target …. If you do", which no longer
reads a may that acted on nothing as done. **That ran 7 more cards,
1,804 of 3,825 (47.2%), 1,506 of them whole (39.4%)**: Agonasaur Rex;
Beorn the Fierce; Chandra, Spark Hunter; Plan for All Outcomes;
Subcommander T'Pol; Tam's Resistance; and Utrom Scientists, all whole
but Chandra.

Then a flicker: Personify's "Exile target creature you control, then
return that card to the battlefield under its owner's control" binds the
card the exile put in exile, which the return finds there (CR 400.7j), a
new object (CR 400.7) entering under its owner's control whoever
controlled it (CR 110.2a). A token exiled stays there (CR 111.8), and an
Aura returned, which is attached as it enters (CR 303.4f), is refused by
name. With Insight's batches since, at 1,805 and 1,507 whole, **that
ran 3 more cards, 1,808 of 3,825 (47.3%), 1,510 of them whole
(39.5%)**: Flickering Hound; Personify; and Skycoach Conductor, all
whole. The delayed return ("Return that card … at the beginning of
the next end step") and one with counters (Daydream) stay refused.

Then the delayed return: S.H.I.E.L.D. Flying Car's "exile up to one
target creature you control. Return that card to the battlefield under
its owner's control at the beginning of the next end step" carries the
card the exile put there into the delayed trigger, which finds it only
if it is still in exile with the timestamp it had then: a card that
left and came back is a new object, which the trigger doesn't name (CR
603.7c, 400.7). "Return that creature", the permanent that left, is
still refused. **That ran 4 more cards, 1,812 of 3,825 (47.4%), 1,513
of them whole (39.6%)**: Explosive Getaway; Ghost of Illyria; Kykar,
Zephyr Awakener; and S.H.I.E.L.D. Flying Car, all whole but the Flying
Car, which carries crew. Ennis, Debate Moderator now stops at its
intervening if, "if one or more cards were put into exile this turn".

Then raid (an ability word, CR 207.2c): "if you attacked this turn" is
its controller having declared attackers this turn, which only the
active player does (CR 508.1), as an intervening if or an instruction's
condition, and Chart a Course's "Then discard a card unless you attacked
this turn" negates it, as it negates any of what happened this turn.
**That ran 10 more cards, 1,822 of 3,825 (47.6%), 1,522 of them whole
(39.8%)**: Chart a Course; Fire Nation Engineer; Fire Nation Raider;
Gorehorn Raider; Gutless Plunderer; Midnight Snack; Searslicer Goblin;
Skyship Buccaneer; Storm Fleet Spy; and Strongbox Raider, all whole but
Midnight Snack, which carries an activated ability.

Then what a target was: Tainted Treats' "Destroy target artifact or
creature. If its mana value was 4 or less, create a Food token" reads
the power, toughness or mana value of a target permanent as it is, or
as it last existed once it has left (CR 608.2h), against a number; any
other amount "was" is of an earlier moment and stays refused. **That ran
2 more cards, 1,824 of 3,825 (47.7%), 1,524 of them whole (39.8%)**:
Seedship Impact and Tainted Treats, both whole.

Then each opponent's discard: Burglar Rat's "When this creature enters,
each opponent discards a card" has its controller's one opponent still in
the game discard as a targeted player would (CR 701.9a, 800.4a); among
several opponents, who would choose in APNAP order and discard at once
(CR 101.4), it is refused by name as it resolves. **That ran 11 more
cards, 1,835 of 3,825 (48.0%), 1,536 of them whole (40.2%)**: Arbiter of
Woe; Bloodtithe Collector; Burglar Rat; Dream Seizer; Fugitive Listener;
Hecteyes; Rank Rat; Ripclaw Wrangler; Send in the Pest; Stony-Voiced
Goblins; and Virus Beetle, all whole but Ripclaw Wrangler, which carries
crew. Everything Pizza and Ninja of the Hand, which carried an activated
ability with it, now run whole.

Then attacking alone: "Whenever a creature you control attacks alone" is
the only creature declared as an attacker being one the filter matches
(CR 506.5), as exalted already read it, and its "it" is that creature,
the trigger's own object. "Attacks a player alone" (CR 506.6) is still
refused. **That ran 4 more cards, 1,839 of 3,825 (48.1%), 1,540 of them
whole (40.3%)**: Agent 13, Sharon Carter; Black Widow, Double Agent;
HYDRA Infiltration; and Luke Cage, Power Man, all whole.

Then affinity: "Affinity for artifacts" means "This spell costs {1} less
to cast for each artifact you control" (CR 702.41a), a change to its own
cost on the stack, counted once of its caster's permanents as the total
cost is worked out (CR 601.2f) and taken from the generic part (CR
118.7a). What it counts is read of the permanents' own types, subtypes,
supertypes and colours; "other", tokens or anything read of a source stay
refused. **That ran 9 more cards, 1,850 of 3,825 (48.4%), 1,549 of them
whole (40.5%)**: Claws Out; Gearseeker Serpent; Memory Guardian; Salt
Road Packbeast; Sapling Nursery; Thrumming Hivepool; Travel the
Overworld; Valkyrie Aerial Unit; and Voyage Home, all whole but Sapling
Nursery, which carries an activated ability.

Then what an Aura or Equipment is attached to, whatever it is:
Hardlight Containment's "Enchanted permanent has ward {1}" reads
"enchanted permanent" as the permanent the source is attached to (CR
303.4m, 301.5f), with no type to match. **That ran 1 more card, 1,851 of
3,825 (48.4%), 1,550 of them whole (40.5%)**: Hardlight Containment,
whole.

Then the same in an instruction: Fire-Rim Form's "When this Aura enters,
enchanted creature gains first strike until end of turn" acts on
whatever its source is attached to as the ability resolves, or was
attached to as it last existed once it has left (CR 303.4m, 301.5f,
608.2h); an unattached Equipment's "equipped creature" is nothing, and a
spell's is refused. **That ran 7 more cards, 1,858 of 3,825 (48.6%),
1,559 of them whole (40.8%)**: Adventuring Gear; Aquitect's Defenses;
Captain's Tutelage; Fire-Rim Form; Gilt-Leaf's Embrace; Silken Strength;
and Super Speed, all whole. Path to Redemption and Uneasy Alliance, which
carried an activated ability with it, now run whole. Sleep Magic,
Starlight Snare, Ringing Strike Mastery and Tractor Beam now stop at
their untap restriction on the creature they enchant.

Then the permanent a trigger is about: Good-Fortune Unicorn's "Whenever
another creature you control enters, put a +1/+1 counter on that
creature" names, in "that creature" or "it", the one permanent that
entered, attacked or became blocked, which the engine records as the
trigger's own object and reads as it is or last existed (CR 608.2h); one
gone before the trigger resolves is a new object and gets nothing (CR
400.7). A dying records no object yet, so its "it" stays refused, as
does a reference saying more than its one card type. **That ran 3 more
cards, 1,861 of 3,825 (48.7%), 1,562 of them whole (40.8%)**: Agents of
S.H.I.E.L.D.; Good-Fortune Unicorn; and Wartime Protestors, all whole.

Then an attack trigger on the creature an Equipment or Aura is attached
to: Tricorder's "Whenever equipped creature attacks, surveil 1." watches
whatever its permanent is attached to as the attackers are declared (CR
301.5f, 303.4m, 508.2a), alone (CR 506.5) or not, and S.H.I.E.L.D. Spy
Kit's "untap it" is the creature that attacked. **That ran 4 more cards,
1,865 of 3,825 (48.8%), 1,566 of them whole (40.9%)**: S.H.I.E.L.D. Spy
Kit; Stormbeacon Blade; Tricorder; and Ultima Weapon, all whole. The
Commander rooms follow 1,747 lines, from 1,718.

Then Ancestor Dragon's "Whenever one or more creatures you control
attack": the declaration of attackers, once however many (CR 603.2c), as
"whenever you attack with one or more" already read it (CR 508.3d). One
of another player's creatures stays refused, as does what the attackers
are ("they", "that many"). **That ran 1 more card, 1,866 of 3,825
(48.8%), 1,567 of them whole (41.0%)**: Ancestor Dragon, whole.

Then speed. A player has none until a rule sets it (CR 702.179b);
controlling a permanent with start your engines! with none, theirs
becomes 1, a state-based action (CR 704.5aa), read from the permanent as
it is now, as ascend is. Speed's own triggered ability, "Whenever one or
more opponents lose life during your turn, if your speed is less than 4,
your speed increases by 1. This ability triggers only once each turn."
(CR 702.179d), has no source, so it is its own kind of object on the
stack: Stifle can target and counter it, and it deals no damage. Beside
another triggered ability of its controller's it would be put in the
order they choose (CR 603.3b), which the game can't offer for an ability
with no source yet, so it refuses by name; the replay, which has no log
showing one, refuses one too. **That ran 1 more card, 1,867 of 3,825
(48.8%), 1,567 of them whole (41.0%)**: Point the Way, carrying its
activated ability. Hazoret, Godseeker; Momentum Breaker; and The Speed
Demon now stop at their next node, and the Raceways at max speed.

Then max speed: "Max speed — [Ability]" means "As long as your speed is
4, this object has '[Ability].'" (CR 702.178a), read as the station
symbol's row is, a static ability whose condition is its controller's
max speed (CR 702.179e). Only keywords the layers grant and statics that
change characteristics are read; one over a rule, a graveyard static, a
triggered, activated or mana ability is refused by name ("max speed over
Activated"). **That ran 7 more cards, 1,874 of 3,825 (49.0%), 1,574 of
them whole (41.2%)**: Burnout Bashtronaut; Gastal Raider; Gastal
Thrillseeker; Nesting Bot; Streaking Oilgorger; Swiftwing Assailant; and
Walking Sarcophagus, all whole. The full replay follows 180,600 lines,
from 180,582.

Then "those creatures". An instruction on each permanent a filter
matches, followed by one naming them again (Felidar Retreat's "Put a
+1/+1 counter on each creature you control. Those creatures gain
vigilance until end of turn."), binds the permanents it matched as it is
followed, and every instruction after it acts on those objects (CR
608.2c, 608.2h), one that left no longer among them (CR 400.7). A
reference that says more than the instruction did ("those Humans") is
refused by name, as is any read of one of them ("its power") and a cast
of them as cards from exile. **That ran 2 more cards, 1,876 of 3,825
(49.0%), 1,576 of them whole (41.2%)**: Felidar Retreat and Summon:
Knights of Round, both whole. Broadcast Takeover, Day of Black Sun,
Inspiring Call and Zealous Display now stop at their next node.

Then a search for a number of cards of a stated quality, Planar
Engineering's "Search your library for four basic land cards", is one
for up to that many: a player searching a hidden zone for cards with a
stated quality "isn't required to find some or all of those cards even
if they're present in that zone" (CR 701.23b). "Two cards" of no
quality, which must be found (CR 701.23d), and a search that also looks
in a graveyard stay refused. **That ran 2 more cards, 1,878 of 3,825
(49.1%), 1,578 of them whole (41.3%)**: Grow from the Ashes and Planar
Engineering, both whole. The full replay follows 180,613 lines, from
180,600.

Then "if it's your turn" and "if it's not your turn", said of the
instructions after them: its controller is or isn't the active player,
"the player whose turn it is" (CR 102.1, 109.5), checked as the
instruction is followed (CR 608.2c). A plain "if" now takes any check an
"instead" already reads (the controller's life, a spell cast from a
graveyard) the same way. **That ran 2 more cards, 1,880 of 3,825
(49.2%), 1,580 of them whole (41.3%)**: Rapier Wit and Zealous Display,
both whole.

Then toughness in a filter, Gallant Strike's "Destroy target creature
with toughness 4 or greater": compared as the layers make it, as power
already was (CR 208.1), and nothing for a noncreature (CR 208.3). Every
refusal that kept a static or a layer 7c count from reading power now
keeps it from reading toughness too. **That ran 1 more card, 1,881 of
3,825 (49.2%), 1,582 of them whole (41.4%)**: Gallant Strike, whole,
and Baxter Building's "Activate only if you control a creature with
toughness 4 or greater" is no longer carried. Valorous Stance's and
Surgical Precision's destroy modes read too.

Then an Equipment attaching itself, Coral Sword's "When this Equipment
enters, attach it to target creature you control": the ability's source
moves onto the creature it could equip (CR 701.3a), and doesn't move
once it has left the battlefield (CR 400.7), onto what it can't equip
(CR 301.5b) or as no Equipment (CR 701.3b). An Aura or a Fortification
attaching itself is refused by its type line, and an Equipment made a
Fortification is refused as it resolves onto a land (CR 301.6). **That
ran 14 more cards, 1,895 of 3,825 (49.5%), 1,595 of them whole
(41.7%)**: Celestial Armor; Coral Sword; Doc Ock's Tentacles; Dwarven
Mattock; Falcon's Wing Harness; Hylderblade; Illvoi Light Jammer; Iron
Man Armor; Meltstrider's Gear; Pirate's Cutlass; Squire's Lightblade;
Stolen Stark Tech; Super Suit; and Twin Blades, all whole but Iron Man
Armor.

Then "tokens" and "permanents" in a static's filter, Gideon's Memorial's
"Creature tokens you control get +1/+0 and have vigilance" and The Walls
of Ba Sing Se's "Other permanents you control have indestructible": the
static applies to the permanents on the battlefield (CR 110.1, 611.3a),
every one of them for "permanents" and only the tokens for "tokens" (CR
111.1), by whatever else its filter says. **That ran 5 more cards, 1,900
of 3,825 (49.7%), 1,599 of them whole (41.8%)**: A Realm Reborn;
Gideon's Memorial; Okoye, Dora Milaje Leader; Starry-Eyed Skyrider; and
The Walls of Ba Sing Se, all whole but Gideon's Memorial. The full
replay follows 180,758 lines, from 180,621.

Then the tokens an instruction made, named after it: "Create a 2/2 red
Dwarf creature token, then attach this Equipment to it" binds the
tokens the creation made, and the instructions after it act on those
objects (CR 608.2c, 400.7), the delayed "Sacrifice it at the beginning
of the next end step" too (CR 603.7c). An Equipment attaching itself to "it" goes onto the
one token made, and is refused as it resolves where several were made,
since it equips one creature (CR 301.5c). Job select is read as what it
means: "When this Equipment enters, create a 1/1 colorless Hero
creature token, then attach this Equipment to it" (CR 702.182a).
**That ran 16 more cards, 1,916 of 3,825 (50.1%), 1,615 of them whole
(42.2%)**: Additive Evolution; Auxiliary Boosters; Bard's Bow; Dragoon's
Lance; Dwarven Shortsword; Kyoshi Battle Fan; L'Rell, Fierce Visionary;
Machinist's Arsenal; Monk's Fist; Old Hob, Alleycat Blues; Paladin's
Arms; Retrieve the Esper; Salt Road Skirmish; Samurai's Katana; Warrior's
Sword; and Wild Hypothesis, all whole but Old Hob.

Then earthbend as an instruction: "Earthbend N" is "Target land you
control becomes a 0/0 land creature with haste in addition to its other
types. Put N +1/+1 counters on it. When that land dies or is put into
exile, return it to the battlefield tapped under your control" (CR
701.66a), N a number or an X its "where X is" counts. Its last sentence
is a delayed triggered ability (CR 603.7a) of a kind the engine didn't
have, waiting on one object leaving the battlefield rather than on a
step: it triggers once (CR 603.7b), looking back at the land (CR
603.10a), on the land put into its owner's graveyard or exile, and
returns the card it became there only if it is still that object (CR
603.6c, 400.7), past no graveyard lock (CR 101.2). A modal
double-faced card whose front is an instant or sorcery stays where it is
(CR 712.11b), and a land returned to a hand stays there. One whose entering asks a choice (Cavern of Souls) is
refused by name as it returns. **That ran 7 more cards, 1,924 of 3,825
(50.3%), 1,625 of them whole (42.5%)**: Earth Village Ruffians;
Earthbending Lesson; Haru, Hidden Talent; Rockalanche; The Boulder,
Ready to Rumble; The Cave of Two Lovers; and Toph, the First
Metalbender, all whole, and Ba Sing Se and Rebellious Captives, which
ran carrying their earthbend abilities, now run whole.

Then a triggered ability one permanent's static grants another, Web-Shooters'
"Equipped creature gets +1/+1 and has reach and "Whenever this creature
attacks, tap target creature an opponent controls."": the object that has
it triggers it as its own (CR 113.10, 613.1f), its source (CR 113.7), so
"this creature" is the equipped creature and "you" its controller, while
the text stays the granter's. Only a trigger on what happens while the
object is on the battlefield, attacking, blocking, dealing or dealt
damage, becoming tapped or a spell cast: one looking back at it leaving
(CR 603.10a), on its entering, from another zone, modal, limited, with
an intervening "if" (CR 603.4), or reading itself as a printed ability
(transforming, copying, sacrificing itself) is refused by name. **That
ran 10 more cards, 1,934 of 3,825 (50.6%), 1,635 of them whole
(42.7%)**: Antagonist Incorporator; Black Mage's Rod; Medic's Kitesail;
Ninja's Blades; Quintessential Katana; Red Mage's Rapier; Sage's
Nouliths; Thief's Knife; Web-Shooters; and White Mage's Staff, all
whole.

Then tokens created tapped and attacking with no one named, Suki, Kyoshi
Warrior's "Whenever Suki attacks, create a 1/1 white Ally creature token
that's tapped and attacking.": each attacks what its controller chooses
as it enters (CR 508.4), which with one defending player, no planeswalker
of theirs and no battle they protect is that player. With more to choose
from, the game can't stop for the choice and refuses by name as the
instruction resolves, so every such token in a Commander room is refused.
Made outside its controller's combat, it enters attacking nothing; made
in the beginning of combat step, before the engine's combat is declared,
it is refused (CR 506.2). Mobilize is read as what it means: "Whenever
this creature attacks, create N 1/1 red Warrior creature tokens. Those
tokens enter tapped and attacking. Sacrifice them at the beginning of the
next end step" (CR 702.181a), N a number; "Mobilize X, where X is …" is
refused by name. **That ran 11 more cards, 1,946 of 3,825 (50.9%), 1,647
of them whole (43.1%)**: Bone-Cairn Butcher; Dalkovan Packbeasts;
Dragonback Lancer; Nightblade Brigade; Reigning Victor; Shock Brigade;
Stadium Headliner; Suki, Kyoshi Warrior; Venerated Stormsinger; War
Effort; and Zurgo's Vanguard, all whole. The full replay follows 182,267
lines (from 181,248), 531 games to the end (from 527); the milestone's
games are unchanged.

Then mana that lasts until end of combat. Firebending is read as what
it means: "Whenever this creature attacks, add N {R}. Until end of
combat, you don't lose this mana as steps and phases end" (CR
702.189a), N a number; "Firebending X, where X is …" is refused by name.
"This mana" is the mana the add just before it made. Each player's pool
holds, beside its mana, how much of it an effect keeps. As each step
ends, effects lasting until then expire, then the pool empties of all
but the kept (CR 500.5), and "until end of combat" expires as the combat
phase does (CR 500.5a). Kept mana is of the same types as the rest, so
mana spent is taken to be the rest first, as its player would choose,
and the kept shrinks only to what is left as it is spent: mana added
after it is spent is still lost. Kept with no combat, it is refused by
name. **That ran 9 more cards, 1,955 of 3,825 (51.1%), 1,653 of them
whole (43.2%)**: Azula, On the Hunt; Fire Nation Attacks; Fire Sages;
Jeong Jeong, the Deserter; Rough Rhino Cavalry; Tundra Tank; Uncle Iroh;
Vindictive Warden; and Zuko, Exiled Prince, all whole but Jeong Jeong,
Tundra Tank and Zuko, which carry an activated ability or crew.

Then convoke, a spell paid for partly by its caster's creatures: "For
each colored mana in this spell's total cost, you may tap an untapped
creature of that color you control rather than pay that mana. For each
generic mana in this spell's total cost, you may tap an untapped
creature you control rather than pay that mana" (CR 702.51a), on the
total cost once its changes are made (CR 702.51b). Paying for a spell
with convoke offers each untapped creature its caster controls, one
that came under their control this turn too (CR 302.6), with each
symbol it may pay: a generic mana, or a coloured symbol of one of its
colours, hybrid, Phyrexian and {2/G} among them. {C} is neither. Once a
creature is tapped the cost is being paid, so no more mana abilities
are activated (CR 601.2g–h), and a spell cast face down has no convoke
(CR 708.2). The log never says which creatures convoked a spell, so the
replay refuses a convoke spell cast while its caster has a creature to
tap for it by name, rather than paying with mana alone. **That ran 9
more cards, 1,964 of 3,825 (51.3%), 1,662 of them whole (43.5%)**:
Disruptor of Currents; Lofty Dreams; Merrow Skyswimmer; Protective
Response; Sun-Dappled Celebrant; Unexpected Assistance; Vote Out; Web
of Life and Destiny; and Winter, Team Player, all whole. The replay is
unchanged.

Then ward of a card discarded: "Ward—Discard a card" is "Whenever this
permanent becomes the target of a spell or ability an opponent controls,
counter that spell or ability unless that player" discards a card (CR
702.21a), any card of their hand they choose (CR 701.9b), the spell or
ability countered when they have none (CR 118.3). One discarding at
random, a card of a kind or more than one card isn't read. The log never
shows a ward paid, so the replay takes the next discard line of that
player's this turn as the payment, with a way back that doesn't pay if
it is a later discard (cleanup's, an enters trigger's). **That ran 4
more cards, 1,968 of 3,825 (51.5%), 1,666 of them whole (43.6%)**:
Forum Necroscribe; Scavenger Regent; Sunset Saboteur; and Tragedy
Feaster, all whole. The replay is unchanged.

Then firebending and mobilize of an X: "Firebending X, where X is this
creature's power" adds X {R} and "Mobilize X, where X is the number of
creature cards in your graveyard" creates X Warriors, each X counted as
the trigger resolves (CR 608.2h), with nothing done at 0 (CR 609.3). The
mana kept until end of combat is the add's, counted at the same point of
the same resolution. "Add X {R}" by an amount of a count or of an
object's power is read in any spell or triggered ability. **That ran 3
more cards, 1,971 of 3,825 (51.5%), 1,669 of them whole (43.6%)**:
Avenger of the Fallen; Firebending Student; and Sun Warriors, all
whole. Zuko, Firebending Master's experience counters stay refused. The
replay is unchanged.

Then activated abilities a static grants: Way of the Pyromancer's
"Planeswalkers you control have "[+1]: Add {R}."" and Ragost, Deft
Gastronaut's artifacts' "{2}, {T}, Sacrifice this artifact: You gain 3
life." are activated as the object's own (CR 113.10a), its source the
object that has it (CR 113.7), and resolve once the granter is gone
(CR 113.7a). A planeswalker's granted loyalty ability is one of its
loyalty abilities, once a turn with the rest (CR 606.3). "Max speed —
[Ability]" grants its triggered or activated ability to itself while
its controller's speed is 4 (CR 702.178a), and so does a station
symbol's row while the permanent has its charge counters (CR 722.2a).
What the engine keeps by an ability's place on its object or reads off
its printed text is refused for a granted one by name: "activate only
once", "this ability has resolved", transforming. So is one from a
graveyard, since no granted ability functions there (CR 702.178b). The
replay stops by name wherever a granted ability is offered for the card
a line activates, since no Oracle line of the card prints its text.
**That ran 19 more cards, 1,990 of 3,825 (52.0%), 1,688 of them whole
(44.1%)**: Amonkhet Raceway; Avishkar Raceway; Debris Field Crusher;
Endrider Catalyzer; Evendo, Waking Haven; Gas Guzzler; Hour of Victory;
Kavaron, Memorial World; Kickoff Celebrations; Muraganda Raceway;
Perilous Snare; Ragost, Deft Gastronaut; Sledge-Class Seedship;
Starting Column; Uthros, Titanic Godcore; Way of the Deathbringer; Way
of the Pyromancer; Way of the Warlord; and Way of the Wildspeaker, all
whole. Max speed's triggers on what its controller does (Aether Syphon,
Risen Necroregent) stay refused, as any granted trigger the engine looks
for among printed ones only.

Then filters over counters: Badgermole's "Creatures you control with
+1/+1 counters on them have trample." reads each creature's counters as
the static applies (CR 611.3a), and so do Delta Bloodflies's "if you
control a creature with a counter on it" and every "as long as you
control" of the same words. Counters aren't characteristics (CR 109.3,
122.1), so no layer changes them and a static reading them depends on
nothing (CR 613.8a). Meltstrider Eulogist's "Whenever a creature you
control with a +1/+1 counter on it dies, draw a card." reads the
counters the creature had as it last existed (CR 603.10a), and Phlox,
Unorthodox Doctor's and Haliya, Ascendant Cadet's combat damage
triggers read the counters on the creatures that dealt it. The
pairing of +1/+1 and -1/-1 counters (CR 704.5q) now leaves alone a
creature dying in the same check, since all of them happen at once (CR
704.3): one killed by -1/-1 counters dies with its +1/+1 counters, as
undying and a dies trigger see it. Any other trigger or filter over
counters stays refused. **That ran 14 more cards, 2,004 of 3,825
(52.4%), 1,698 of them whole (44.4%)**: Badgermole; Delta Bloodflies;
Dominion Supervisor; Haliya, Ascendant Cadet; Inspiring Paladin;
Meltstrider Eulogist; Phlox, Unorthodox Doctor; Training Regimen;
Vigorbloom Vanguard // Seed Suture; and Yathan Tombguard, whole, and
Drix Fatemaker; Emil, Vastlands Roamer; Gallia, the Merrymaker; and
Rayblade Trooper, which carry warp or an activated ability. Dai Li
Agents's count of "creatures you control with +1/+1 counters on them"
stays refused. The replay is unchanged.

Then the mana spent to cast a spell: the game records it as the spell's
total cost is paid (CR 601.2h), from nothing as the spell is put on the
stack, and convoke and delve, paying "rather than pay that mana" (CR
702.51a, 702.66a), add none. A cast trigger that reads it records it as
the ability triggers, its cost paid before it became cast (CR 601.2i),
so a spell countered or resolved before the ability does still counts.
Opus's "If five or more mana was spent to cast that spell, … instead"
(Thunderdrum Soloist, Tackle Artist), Muse Seeker's "unless five or more
mana was spent to cast that spell", and the intervening "if at least
four mana was spent to cast it" (Prompto Argentum, Ultros, Obnoxious
Octopus, CR 603.4) read it, never the spell's mana value: with Thalia,
Guardian of Thraben out, Worn Powerstone spends four. A trigger holds
one amount of its event, so one reading both the mana value and the
mana spent is refused, and so is the mana spent of anything but the spell
whose casting triggered it. **That ran 14 more cards, 2,018 of 3,825
(52.8%), 1,710 of them whole (44.7%)**: Deluge Virtuoso, Elemental
Mascot, Exhibition Tidecaller, Expressive Firedancer, Molten-Core
Maestro, Muse Seeker, Prompto Argentum, Sahagin, Spectacular Skywhale,
Tackle Artist, Thunderdrum Soloist and Ultros, Obnoxious Octopus, whole,
and Blazing Bomb and The Prima Vista, which carry an activated ability
and crew. Tellah, Great Sage's "it deals that much damage" and
Colorstorm Stallion's copy of itself stay refused. The replay is unchanged.

Then tapped and untapped in a filter. They are a permanent's status (CR
110.5), not a characteristic (CR 110.5a), and a card off the battlefield
has none (CR 110.5d), so only a reader of the battlefield as it is now
says them: a permanent target, Deadly Riposte's "target tapped creature"
and Asphyxiate's "Destroy target untapped creature.", chosen and checked
again as it resolves (CR 601.2c, 608.2b), and an intervening "if you
control two or more tapped creatures" (Flight-Deck Coordinator, Sami,
Ship's Engineer), read as it triggers and as it resolves (CR 603.4).
Every other reader still refuses them: the layers keep no status, so
Adept Watershaper's "Other tapped creatures you control have
indestructible." stays refused, and so does a count of tapped creatures.
**That ran 9 more cards, 2,027 of 3,825 (53.0%), 1,719
of them whole (44.9%)**: Deadly Riposte; Flight-Deck Coordinator;
Frontline War-Rager; Henchbots; Sami, Ship's Engineer; Summon: Primal
Garuda; Super Villain Lockup; and U.S.S. Excelsior, Cutting Edge, whole,
and Sunstar Chaplain, which carries an activated ability. The replay's
Swift Response, "Destroy target tapped creature.", now runs, and its
game goes to the end: 367 of the 500.

Then a card returning itself from its graveyard to the battlefield.
Reassembling Skeleton's "{1}{B}: Return this card from your graveyard
to the battlefield tapped." moves its own card out of the graveyard, so
it functions only there (CR 113.6m), as Squee's return to the hand
does, and the card enters under the control of the player following
the instruction (CR 110.2a), unless it has left the graveyard by then.
**That ran 3 more cards whole, 2,027 of 3,825 (53.0%), 1,722 of them
whole (45.0%)**: Reassembling Skeleton, Teacher's Pest and Tunnel Rats,
whose abilities were carried until then. Darklight Phoenix and Flamewake
Phoenix now stop at their intervening "if", which the graveyard's scan
doesn't read. Loam's Drownyard Temple runs whole: 47 of its 56. The
replay is unchanged.

Then a target card in a graveyard that a later sentence reads back,
returned to its owner's hand from their own graveyard (CR 400.3) or put
onto the battlefield under the control of the player following the
instruction (CR 110.2a), whether or not the text says "under your
control". Zuko's Conviction's "Return target creature card from your
graveyard to your hand. If this spell was kicked, instead put that card
onto the battlefield tapped." does either. Another player's instruction
to put a card onto the battlefield, other than a card they found
(Erode's "its controller may search their library for a basic land
card, put it onto the battlefield tapped"), is refused by name, since
the card would enter under theirs. **That ran 1 more card, 2,029 of
3,825 (53.0%) with Insight's reading since, 1,723 of them whole
(45.0%)**: Zuko's Conviction, whole.
Cemetery Recruitment and Tune Up now stop at "If it's a Zombie card"
and "If it's a Vehicle", Lie in Wait and Golbez, Crystal Collector at
that card's power. The replay is unchanged.

Then a token named by the effect that creates it (CR 111.4): Heartstring
Puller's "create a 2/2 colorless Wizard Soldier creature token named
Cadet" makes a 2/2 Wizard Soldier named Cadet, not "Wizard Soldier
Token", and its quoted abilities read "this token" under that name. A
predefined token given a name keeps its definition (CR 111.10): Urza's
Hot Dog Stand's "Create two Food tokens named Hot Dog" makes Foods named
Hot Dog. **That ran 15 more cards, 2,044 of 3,825 (53.4%), 1,745 of
them whole (45.6%)**: Heartstring Puller, Koma, World-Eater, Doctor
Doom, Way of the Healer and 11 more, and seven that ran carrying an
activated ability that names its token now run whole. Weapons Manufacturing's Munitions
now stop at their own leaves-the-battlefield trigger, Dáin Ironfoot at
"when you do". The replay is unchanged.

Then cards leaving a graveyard as a trigger event. Ark of Hunger's
"Whenever one or more cards leave your graveyard" triggers once for each
event, however many cards leave in it (CR 603.2c); Hologram Stalker's
"Whenever a card leaves your graveyard" once for each card the filter
matches, by the card's own characteristics. Both look back in time (CR
603.10a): the event is announced as the cards leave, before they arrive
anywhere, so a Spirit Mascot returned from the graveyard doesn't see
itself leave. A token is no card (CR 108.2b), and the two targets of
Fight On!'s "Return up to two target creature cards from your graveyard
to your hand" leave together, as one event. Every way out of a graveyard
goes through one type, which hands back the cards that left only for
the game to announce, so a way out added later can't skip the event
without clippy failing. **That ran 13 more cards, 2,057 of 3,825
(53.8%), 1,756 of them whole (45.9%)**: Ark of Hunger, Spirit Mascot,
Hologram Stalker, Kishla Skimmer and 9 more. Dredger's Insight stops at
its milled cards and Along the Crooked Way at amass. The replay is
unchanged.

Then target cards put onto the battlefield from a graveyard, up to one
or several. Salvation Engine's "return up to one target artifact card
from your graveyard to the battlefield" may choose none and return
nothing (CR 115.6), and Pull Through the Weft's "return up to two target
land cards from your graveyard to the battlefield tapped" is one word
"target" of two slots, each up to one. The cards a word names leave the
graveyard together, one event announced before the first enters (CR
603.2c, 603.10a), and enter one at a time as Replenish's do. A card that
counts its controller's graveyard as it enters (Diregraf Colossus) is
refused beside a card leaving that graveyard, or one whose entering
discards into it, or a copy that may become one that counts: putting
them there one at a time, the game would count what the CR counts before
any had moved. **That ran 2 more cards, 2,064 of 3,825 (54.0%), 1,761
of them whole (46.0%)**: Salvation Engine and Pull Through the Weft.
Leonardo's Technique and Behold the Sinister Six! now stop at what their
targets are beyond where. The replay is unchanged.

Then a target card in a graveyard of a printed mana value: Carnage,
Crimson Chaos's "return target creature card with mana value 3 or less
from your graveyard to the battlefield" offers only the cards of that
mana value there (CR 202.3), an {X} counted as 0 (CR 202.3e), and is
checked again as it resolves (CR 608.2b). Any other description of the
card ("with different names", "with total mana value", "mana value X or
less") is still refused. **That ran 9 more cards, 2,073 of 3,825
(54.2%), 1,771 of them whole (46.3%)**: Leonardo's Technique, Driver of
the Dead, Rewrite Regrets, Scrounge for Eternity, Daily Bugle Reporters
and 4 more. The milestone is unchanged; the full replay follows 184,249
lines (from 184,127) and one more game to the end, 533. Goblin
Engineer's activated ability now runs, and game 962192240 gives up going
back at it where it used to refuse: its search found Syr Ginger, the
Meal Ender first, and with Chainsaw forced as the find it replays to the
end.

Then the object a trigger names, checked by its types: Aunt May's
"Whenever another creature you control enters, you gain 1 life. If it's
a Spider, put a +1/+1 counter on it." reads the creature that entered as
the layers make it now, or as it last existed once it has left the
battlefield (CR 608.2h). Anything but its characteristics (its counters,
whether it's tapped) is still refused. **That ran 2 more cards, 2,075 of
3,825 (54.2%), 1,773 of them whole (46.4%)**: Aunt May and Koth, the
Geomancer. The replay is unchanged.

Then where a search's find goes, which the decision now says: onto the
battlefield, into a graveyard or elsewhere. The replay tried a card that
later lines show acting but no line casts or plays first only for a find
entering the battlefield; it now does so for a find put into a
graveyard too, from where something can return it unseen. Goblin
Engineer's "search your library for an artifact card, put it into your
graveyard" finds Chainsaw, never cast and triggering later, before Syr
Ginger, the Meal Ender, cast later. A card the engine can't run returned
from a graveyard to the battlefield is now refused by name, where the
game used to panic. **The milestone is 368 of 500 to the end, 88.22% of
its lines** (27,931, from 27,897): game 962192240 replays to the end. The
full replay goes 534 games to the end (from 533), 184,284 lines (from
184,249).

Then a delayed trigger on one creature dying this turn: A Good Day to
Die's "Target creature gets +2/+0 until end of turn. When that creature
dies this turn, you draw a card." waits, once created (CR 603.7a), for
that permanent to be put into a graveyard from the battlefield (CR 700.4)
during the turn it was made in, looking back at it (CR 603.10a). Its
instructions are read apart from the spell's and name nothing of it; one
with a target (Fatal Fissure's earthbend) is still refused. **That ran 3
more cards, 2,078 of 3,825 (54.3%), 1,776 of them whole (46.4%)**: A Good
Day to Die, Grim Javelineer and Scarblade's Malice. The replay is
unchanged.

Then tokens doubled: Exalted Sunborn's "If one or more tokens would be
created under your control, twice that many of those tokens are created
instead." is a replacement effect (CR 614.1a) on the tokens an effect
creates under its controller's control. Each applies once to an event
(CR 614.5), so k of them, in whatever order their controller chooses (CR
616.1), make 2^k times as many. A token an instruction makes one at a
time (a token copy, embalm's, empower Jace's) is refused by name while a
doubler is out, and any other replacement of tokens created (Quina's
"plus a 1/1 green Frog") is refused. **That ran 2 more cards, 2,080 of
3,825 (54.4%), 1,776 of them whole (46.4%)**: Exalted Sunborn and
Elspeth, Storm Slayer, each carrying another ability the engine doesn't
offer (warp, a loyalty ability). The replay is unchanged.

Then "Choose one or both —" and "Choose one or more —" (CR 700.2a,
700.2d): Pinecone Strike's caster chooses either mode or the pair, and
Clash of the Eikons's any nonempty set of its three, each mode with
targets of its own and one with no legal target left out. A choice bound
by more than its number, each mode a different player's or escalate paid
per mode, is still refused by name. **That ran 14 more cards, 2,094 of
3,825 (54.7%), 1,790 of them whole (46.8%)**, Pinecone Strike, Clash of
the Eikons and Brilliance Unleashed among them. The milestone is
unchanged; the full replay follows 6 more lines.

Then a spell's cost read from its targets: Ride's End's "This spell costs
{3} less to cast if it targets a tapped permanent." holds when a
permanent its filter matches is among the targets chosen, which come
before the total cost is determined (CR 601.2c, 601.2f), so the spell's
cost is reckoned only once they are, and a floor (Trinisphere) still
applies last. A condition on something other than one permanent target
is refused. **That ran 13 more cards, 2,107 of 3,825 (55.1%), 1,803 of
them whole (47.1%)**: Ride's End, Swampsnare Trap, Run Over and ten
more. Dark Endurance ("blocking creature") and Uneasy Partings
("nontoken" in a target's filter) still refuse there.

Then an additional cost with mana offered instead: Eaten Alive's "As an
additional cost to cast this spell, sacrifice a creature or pay {3}{B}."
is announced with the spell's other costs (CR 601.2b): the mana, added
to its cost before cost changes apply (CR 601.2f), or the other cost,
which can't be chosen when it can't be paid (CR 601.2h). A spell is
castable if either way can be paid. Where the other way would clash with
an alternative cost or a buyback, those are still left dormant or
refused. The replay stops there by name, since no line says which way
was paid. **That ran 5 more cards, 2,112 of 3,825 (55.2%), 1,808 of them
whole (47.3%)**: Deadly Precision, Eaten Alive, Silence the Echo, Soaring
Stoneglider and Stir Up Trouble. The cards whose other way is behold or
blight, a discard or a target refuse at that.

Then "nontoken" in a target: The Mighty Thor, Jane Foster's "exile up to
one target nontoken artifact or creature" reads whether each permanent
is a token from the battlefield, since being one is no characteristic
(CR 111.6, 109.3), and so do the state-based actions checking an Aura's
"Enchant nontoken creature" (CR 704.5m). **That ran 3 more cards, 2,115
of 3,825 (55.3%), 1,811 of them whole (47.3%)**: The Mighty Thor, Jane
Foster, Uneasy Partings and Wiccan, Rising Magician. "Target creature
token" is still refused, as a target of a kind of object.

Then counts after "where X is": Savanti Romero's "Then you draw X cards
and lose X life, where X is the number of counters on Savanti Romero."
names no kind of counter, so it counts every counter on the source, or
on the source
as it last existed (CR 122.1, 608.2h). A "where X is" now reads any
amount an instruction reads: counters of one kind on the source, as
Aerith Gainsborough's dies trigger does, and cards in a graveyard, as
Master Pakku's "the number of Lesson cards in your graveyard" does. A
count of the source's counters as a spell resolves, with no permanent
to read them from, is refused rather than read as 0. **That ran 5 more
cards, 2,120 of 3,825 (55.4%), 1,816 of them whole (47.5%)**: Aerith
Gainsborough, Jadzia Dax, Living Legacy, Master Pakku, Savanti Romero,
Time's Exile and The Final Days. Spider-Man Noir's "the number of
counters on it" counts another creature's counters and is still
refused.

Then "token" as a noun, wherever only a permanent on the battlefield is
read: Hardened Tactician's "{1}, Sacrifice a token: Draw a card." may
sacrifice only a token of its controller's, Belladonna Took's "Whenever
a token you control enters" triggers only for one, and Duskwatch
Hunter's "This creature can't be blocked by tokens." is blocked only by
cards. Being a token is no characteristic (CR 111.1, 109.3), so each is
read of the permanent through what the battlefield records, as
"nontoken" in a target is. A trigger on a token dying reads it as it
last existed. **That ran 2 more cards, 2,122 of 3,825 (55.5%), and 4
more whole, 1,820 (47.6%)**: Belladonna Took and Duskwatch Hunter run,
and Hardened Tactician and Lord Dregg, Insect Invader now run whole.
"Untap all tokens you control" and a token in a target are still
refused.

Then "+X/+X until end of turn, where X is" a count: Marshal of the
Lost's "Whenever you attack, target creature gets +X/+X until end of
turn, where X is the number of attacking creatures." multiplies +1/+1 by
the count, determined once as the effect is applied (CR 608.2h), as a
spell's X already was; the "where" defines X (CR 107.3c). Thoughtweft
Imbuer's Goblin stays as big when another Kithkin enters after. The
abilities gained beside it, Craterhoof Behemoth's trample or Pedal to the
Metal's first strike, are no longer refused and aren't multiplied.
**That ran 8 more cards, 2,130 of 3,825 (55.7%), and 9 more whole, 1,829
(47.8%)**: Craterclaw Colossus, Craterhoof Behemoth, Marshal of the
Lost, Pedal to the Metal, Summon: Titan, Team Avatar, Thoughtweft
Imbuer and Yuriko, Hope from the Shadows. The milestone is unchanged; the
full replay goes 535 games to the end (from 534), 185,021 lines (from
184,998).

Then amass (CR 701.47a): Goblin-town Flunkies' "When this creature
enters, amass Goblins 1." makes a 0/0 black Goblin Army creature token
first if its controller has no Army creature, and puts the counter on
the Army. An Army that isn't a Goblin becomes one in addition to its
other types, from then on. A changeling is an Army too (CR 702.73a), so
one beside an Army token is a choice of two, which the engine doesn't
ask yet and refuses by name, as it does "the Army you amassed" (CR
701.47c) read by a later instruction. **That ran 10 more cards, 2,140 of
3,825 (55.9%), and 10 more whole, 1,839 (48.1%)**: Along the Crooked
Way, Bothersome Noisemaker, Down, Down to Goblin-town, Fearsome Goblin
Pair, Gathering of Darkness, Goblin-town Flunkies, Great Ugly-Looking
Goblin // Clap! Snap!, Misty Mountains Raider, Rage into the Valley and
Tidings of War. The milestone is unchanged; the full replay goes 536
games to the end (from 535), 185,374 lines (from 185,021).

Then fight (CR 701.14a): Kapow!'s "Put a +1/+1 counter on target
creature you control. It fights target creature an opponent controls."
reads both powers before either creature deals damage, a negative one
as 0 (CR 107.1b), and each creature deals its own damage, so its
deathtouch, lifelink and protection apply. One gone, no longer a
creature or an illegal target, or an "up to one target" left empty, and
neither fights (CR 701.14b). A creature fighting itself is refused by
name: CR 701.14c's twice its power is one event of damage, which two
dealings would trigger on twice. **That ran 7 more cards, 2,147 of 3,825
(56.1%), and 8 more whole, 1,847 (48.3%)**: Amok Time, Chelonian Tackle,
Kapow!, Mind Meanderer, Pitiless Fists, Troll Negotiations and
Yoshimaru, Scrappy Stray. Affectionate Indrik and Primal Might now stop
at "you don't control", Rhino's Rampage at its excess-damage trigger.
The milestone and the full replay are unchanged.

Insight's commits since then brought the list to 2,150 cards that run,
1,848 whole. Then cards milled that a later instruction reads: Midnight
Tilling's "Mill four cards, then you may return a permanent card from
among them to your hand." binds the four milled and offers up to one of
them the filter matches, among those still in the graveyard (CR
701.17c), none chosen the "may" declined, and the card chosen leaves the
graveyard for the hand, which a "leaves your graveyard" trigger sees.
Milled cards put anywhere but a hand, another player's or each
opponent's milled cards, and a milled card any other instruction reads
are refused by name. **That ran 4 more cards, 2,154 of 3,825 (56.3%),
and 7 more whole, 1,855 (48.5%)**: Dredger's Insight, Midnight Tilling,
Rapid Rescue and Something Worth Saving, and Eerie Gravestone, Rick
Jones, Destined Sidekick and Temporal Anomaly run their activated
abilities. Ainok Wayfarer and Ostrich-Horse now stop at "If you don't",
Town Greeter at "If you put a Town card into your hand this way". The
milestone is unchanged; the full replay follows 185,701 lines (from
185,694).

Then a card put from among them with no "may": Speak Secrets's "Mill
four cards, then put an instant or sorcery card from among them into
your hand." chooses one if one matches (CR 609.3), and none chosen is
illegal while a card left matches, refused by name while one left is
hidden. Silvan Rally's "put up to two land cards from among them into
your hand" chooses up to two. The replay reads the card chosen from
among cards in a graveyard off Magic Online's "chooses [X] with [Y]'s
ability" line, after the "chooses to use" of the ability's "may"; an
empty choice there, or "declines to use", is none, and with no line
none is taken only where none of them matches, and otherwise the
replay stops at the choice unlogged. **That ran 2 more cards, 2,156 of
3,825 (56.4%), and 2 more whole, 1,857 (48.5%)**: Most Decrepit Old
Bird and Thranduil, Sindarin Liege. The milestone is unchanged; the
full replay goes 537 games to the end (from 536), 185,757 lines (from
185,701).

Then milled cards put on top of a library and onto the battlefield:
Lluwen's "mill four cards, then you may put a creature or land card from
among the milled cards on top of your library." takes the card chosen out
of the graveyard to the top of its owner's library (CR 701.17c, 400.3),
and Bind to Life's "Mill seven cards. Then put a creature card from among
them onto the battlefield." puts the creature chosen, one if one matches
(CR 609.3), onto the battlefield under its controller's control (CR
110.2a), as a reanimation's card is. Several milled cards put on a
library, or more than one put onto the battlefield, are refused by name.
Magic Online names no card put onto the battlefield that way, so the
replay tries each name among the cards that match, those a later line
shows first, and goes back to the others when a line can't be followed;
a name whose put the engine refuses stops the replay there by name.
**That ran 2 more cards, and with Insight's commits since, which ran
Beckett Mariner, 2,159 of 3,825 (56.4%) and 1,860 whole (48.6%)**:
Lluwen, Imperfect Naturalist and Vastlands Scavenger. The milestone
follows 27,941 lines (from 27,931): game 961300876 goes past Bind to Life
to Through the Breach. The full replay follows 185,769 lines (from
185,757), and 185,851 of 586,299 with Insight's commits.

Then all the milled cards a filter matches: Cantankerous Keepers's "mill
four cards, then put all Elf cards from among them into your hand." puts
every Elf of them still in the graveyard into the hand, with no choice. A
milled card that is hidden, or whose characteristics the engine can't
read, may be one, so it is refused by name; all of them put anywhere but
a hand are too. **That ran 1 more card, 2,160 of 3,825 (56.5%), and 1
more whole, 1,861 (48.7%)**: Cantankerous Keepers. The milestone and the
full replay are unchanged.

Then "if you don't" after a card chosen from among them: Ainok
Wayfarer's "You may put a land card from among them into your hand. If
you don't, put a +1/+1 counter on this creature." The card chosen is the
"may" taken, so "if you don't" is none chosen, and its instructions are
followed only then. **That ran 2 more cards, 2,162 of 3,825 (56.5%), and
2 more whole, 1,863 (48.7%)**: Ainok Wayfarer and Ostrich-Horse. The
milestone is unchanged; the full replay follows 185,857 lines (from
185,851).

Then "unless" of an amount or of what you control: Anthropological
Mission's "Then discard a card unless this enchantment has three or more
quest counters on it" and The Spot's Portal's "You lose 2 life unless you
control a Villain". Each is followed when the opposite comparison or
count holds; "unless it equals" has no opposite and is still refused.
**That ran 2 more cards, 2,164 of 3,825 (56.6%), and 2 more whole, 1,865
(48.8%)**: those two. The milestone is unchanged.

Then "if you put a card into your hand this way" after a card chosen
from among others: Town Greeter's "You may put a land card from among
them into your hand. If you put a Town card into your hand this way, you
gain 2 life." The card the "may" chose is the one put there, so the
condition counts that card if the filter matches, and "if you didn't"
counts none. It holds only where that put is the ability's only one: a
search to the hand beside it, or a second put, is refused by name.
**That ran 2 more cards, 2,166 of 3,825 (56.6%), and 2 more whole, 1,867
(48.8%)**: Town Greeter and Pulsar Squadron Ace. The milestone is
unchanged; with the "unless" rule before it, the full replay follows
185,907 lines (from 185,857).

Then an instruction's sacrifice binds the permanent it sacrificed:
Tribute to Hunger's "Target opponent sacrifices a creature of their
choice. You gain life equal to that creature's toughness." The
permanent sacrificed is read as it last existed (CR 608.2h), and none
sacrificed, the opponent controlling no creature, gains nothing (CR
609.3). Rhovanion Rampager's "you may sacrifice another creature. If
you do, put a number of +1/+1 counters on this creature equal to the
sacrificed creature's power" lowers the same way, and the card now stops at its
second ability. **That ran 1 more card, 2,167 of 3,825 (56.7%), and 1
more whole, 1,868 (48.8%)**: Tribute to Hunger. The milestone is
unchanged; the full replay plays 538 games to the end (from 537) and
follows 185,950 lines (from 185,907).

Then "if it has a +1/+1 counter on it" of a target permanent: Dual-Sun
Technique's "Target creature you control gains double strike until end
of turn. If it has a +1/+1 counter on it, draw a card." The counters of
the kind on the permanent are counted as the instruction is followed, or
as it last existed (CR 608.2h); a target illegal by then gives no
answer, so neither "has" nor "has no" is followed (CR 608.2b), and a
permanent the game has no record of is refused, never read as none.
**That ran 1 more card, 2,168 of 3,825 (56.7%), and 1 more whole, 1,869
(48.9%)**: Dual-Sun Technique. The milestone and the full replay are
unchanged; with Insight's commits before it, the full replay follows
185,969 lines of 586,347.

Then a filter's alternatives, each read whole: Radiant Strike's "Destroy
target artifact or tapped creature. You gain 3 life." Where the
alternatives differ by more than one word each, every alternative's own
words become a filter of their own and the object matches any of them,
the words they all share and what is said after the noun ("you
control") read once, outside. Off a target, each is of characteristics
alone (CR 109.3), and one saying a token, an attack or the source is
refused by name; a target's may also say a status (CR 110.5), read from
the battlefield as it is chosen and checked again (CR 601.2c, 608.2b).
Puppet Crafting's "Enchant artifact or non-Aura enchantment" and Sapling
Nursery's "Treefolk and Forests you control" read the same way. A
filter with no adjective at all, refused as "a filter with
alternatives" before, is now refused as what it is: "a filter over a
kind of object". **That ran 2 more cards, 2,170 of 3,825 (56.7%), and 3
more whole, 1,872 (48.9%)**: Radiant Strike and Puppet Crafting, and
Sapling Nursery whole. The milestone is unchanged; the full replay plays
539 games to the end (from 538) and follows 186,042 lines (from 185,969).

Then a spell's cost less for each card in its caster's graveyard:
Tolarian Terror's "This spell costs {1} less to cast for each instant and
sorcery card in your graveyard." The cards are counted as the total cost
is determined, the spell on the stack by then (CR 601.2a, 601.2f), each
by its own characteristics; a card there the engine doesn't know, or
can't read, refuses the cast by name, never counted as one that doesn't
match. A "for each" of anything but cards in your graveyard is refused.
**That ran 3 more cards, 2,173 of 3,825 (56.8%), and 3 more whole, 1,875
(49.0%)**: Tolarian Terror, Chitin Gravestalker and Ravenous Cosmozoan.
Diamond Weapon, Tecton and The Dawning Archaic now stop at another
ability. The milestone and the full replay are unchanged.

Then "if there is" a card of a kind in its controller's graveyard:
Dawnhand Eulogist's "When this creature enters, mill three cards. Then if
there is an Elf card in your graveyard, each opponent loses 2 life and
you gain 2 life." A card the description matches in that zone (CR
109.2a), looked for after the instructions before it (CR 608.2c) and
once, as the instruction is followed (CR 608.2h). A card there the
engine doesn't know refuses by name. So now does a known card whose type
line the layers can't read, which a count of graveyard cards by what
they are read before as one that doesn't match. Another player's
graveyard, or a card said by more than its characteristics, is refused.
**That ran 3 more cards, 2,176 of 3,825 (56.9%), and 2 more whole, 1,877
(49.1%)**: Dawnhand Eulogist; Leaves from the Vine, whose "creature or
Lesson card" reads the same way; and Trystan, Callous Cultivator, whose
back face is carried. The milestone and the full replay are unchanged:
with Insight's commit before Tolarian Terror's rule, the full replay
plays 539 games to the end and follows 186,375 lines of 587,864, and
Insight can't read 204 of the list.

Then "draw a card for each" permanent you control: The Spirit Oasis's
"When The Spirit Oasis enters, draw a card for each Shrine you control."
As many draws as there are permanents counted (CR 121.2), counted once as
the instruction is followed (CR 608.2h), so it is "draw cards equal to
the number of Shrines you control". Only "you" draws so: a drawer named
by each permanent would be a different player each pass, and a count of
cards in a zone is no count of permanents; both are refused. **That ran
2 more cards, 2,178 of 3,825 (56.9%), and 2 more whole, 1,879 (49.1%)**:
The Spirit Oasis and Infinite Guideline Station. The milestone and the
full replay are unchanged.

Then a target of two kinds of permanent, the second said with words of
its own: Broken Wings's "Destroy target artifact, enchantment, or
creature with flying." Each kind is read as a target of its own and the
permanent may be either, checked as the target is chosen and again as it
resolves (CR 601.2c, 608.2b); what the kinds share ("an opponent
controls") is said of both. A second kind that is no permanent ("target
nonland permanent or spell") is refused by name. **That ran 4 more
cards, 2,182 of 3,825 (57.0%), and 4 more whole, 1,883 (49.2%)**:
Broken Wings, Airship Crash, Shattered Wings and Mutant Chain Reaction.
The milestone and the full replay are unchanged.

Then a color chosen as a permanent enters: Uncharted Haven's "This land
enters tapped. As it enters, choose a color." and "{T}: Add one mana of
the chosen color." The choice is a replacement effect on how it enters
(CR 614.1c), made before it enters (CR 614.12a), of one of the five
colors (CR 105.4), or of those a Thriving land's "a color other than
red" leaves; its mana is that color, or the {R} it may add instead.
"The chosen color" on a card that chooses none, on a granted ability,
or on a permanent that reached the battlefield by a way that can't ask
the choice yet (a token copy) is refused by name, never read as no
color. The replay takes the color from the log's "chooses blue for
[Uncharted Haven]" and stops by name where no line prints one.
**That ran 4 more cards, 2,186 of 3,825 (57.2%), and 4 more whole, 1,887
(49.3%)**: Uncharted Haven, Night Market, Room of Refuge and Crossroads
Village. The milestone is unchanged; the full replay follows 186,428
lines (from 186,375), the Thriving lands and Mirage Mesa among them.
Insight's next commit ran one more, 2,187 run, and the full replay
186,536 lines of 588,268.

Then crew, offered: Bomat Bazaar Barge's "Crew 3 (Tap any number of
creatures you control with total power 3 or more: This Vehicle becomes an
artifact creature until end of turn.)" It is CR 702.122a's activated
ability, "Tap any number of other untapped creatures you control with
total power N or greater", so the Vehicle never crews itself, and a
creature cast this turn crews, since no {T} is in the cost (CR 302.6).
The powers are summed as they are, a power below 0 too (CR 107.1b); a
creature the layers give no power is refused by name if it is tapped.
The Vehicle becomes an artifact creature until cleanup (CR 514.2). The
replay, whose log never says what crewed, tries every set that reaches
the total, the fewest first and those no later line of the turn names
before those it does, and stops by name past 128 sets or 12 creatures.
A crew the engine can't read is still carried. **That ran no more cards
and 39 more whole, 1,926 of 3,825 (50.4%)**, of 2,187 that run (57.2%):
the Vehicles whose only carried ability was crew, Adventurer's Airship,
Cargo Ship and 37 more. The milestone is unchanged; the full replay follows 186,570 lines
(from 186,536).

Then saddle, and what it is for: Gilded Ghoda's "Whenever this creature
attacks while saddled, create a Treasure token." and "Saddle 1". Saddle
is crew's cost with "Activate only as a sorcery" (CR 702.171a), and
saddled a designation the permanent keeps until the turn ends or it
leaves the battlefield (CR 702.171b); "attacks while saddled" triggers
only if its source is saddled as it attacks (CR 603.2). Kolodin, Triumph
Caster's "it becomes saddled until end of turn" sets the same
designation. Any other condition on a "while" still refuses, as do the
filters that read "saddled". **That ran 13 more cards, 2,200 of 3,825
(57.5%), and 14 more whole, 1,940 (50.7%)**: Gilded Ghoda, Alacrian
Jaguar, Kolodin and 10 more, and Guidelight Matrix whole. The milestone
is unchanged; the full replay follows 186,599 lines (from 186,570).

Then "enters with X counters": Endless One's "This creature enters with X
+1/+1 counters on it." The X is the one the spell that became it was
cast with (CR 107.3m), an Aura's too (Endless Scream's scream counters),
and 0 for a card put onto the battlefield that no spell became, whose X
off the stack is 0 (CR 107.3g). A card that says it with no {X} in its
mana cost, or a spell cast a way the engine announces no X for (without
paying its mana cost, an alternative cost), is refused by name.
**That ran 2 more cards, 2,202 of 3,825 (57.6%), and 2 more whole, 1,942
(50.8%)**: Guiding Hydra and Pterafractyl. The milestone is unchanged;
the full replay plays 540 games to the end (from 539) and follows 187,177
lines (from 186,599; 187,093 before Insight's The Serpent Society
commit beneath it), Hangarback Walker and Walking Ballista among them.

Then the same X in an enters trigger: Morlun, Devourer of Spiders's "When
Morlun enters, he deals X damage to target opponent." An object's own
enters trigger that refers to X takes the X of the spell that became it
(CR 107.3m), read as the permanent last existed if it has left before the
trigger resolves (CR 608.2h), and 0 if no spell became it (CR 107.3g). A
permanent entering as a copy has the copied abilities, which define no X,
so its X is 0 (CR 107.3j), its "enters with X counters" too. A spell cast
a way the engine announces no X for is still refused by name.
**That ran 2 more cards, 2,204 of 3,825 (57.6%), and 2 more whole, 1,944
(50.8%)**: Morlun and Ajani's Anguish. Triceraton Commander now stops at
"other than this creature", Wan Shi Tong, Librarian at "half X". The
milestone and the full replay are unchanged.

Then sacrifice as its own event: Pirate Peddlers's "Whenever you
sacrifice another permanent, put a +1/+1 counter on this creature." To
sacrifice a permanent is for its controller to move it to its owner's
graveyard (CR 701.21a), and every way the engine does that is now one:
a cost, a mana ability's cost, an instruction, "sacrifice it unless", and
a Saga after its last chapter (CR 704.5s). The legend rule, destruction
and toughness 0 are not. The trigger looks back in time (CR 603.10a), so a
source sacrificed beside the permanent sees it, and a permanent that
returns from exile as the sacrifice frees it does not. A source gone
beside it whose filter reads what it chose, or whose ability has an
intervening "if" or "during your turn", is refused by name, as is a Saga
creature destroyed in the same check that sacrifices it.
**That ran 5 more cards, 2,209 of 3,825 (57.8%), and 5 more whole, 1,949
(51.0%)**: Pirate Peddlers, Lightless Evangel, Biotech Specialist,
Tecton, Malignant Ruin and Zhao, Ruthless Admiral. The milestone is
unchanged; the full replay follows 187,305 lines (from 187,177).

Then ferocious's "while": Ravening Warg's "Whenever this creature attacks
while you control a creature with power 4 or greater, you gain 2 life."
What its controller controls is part of the trigger event (CR 603.2), so
it is counted as the creature attacks, by the same count an intervening
"if" makes, and not again as the ability resolves.
**That ran 6 more cards, 2,215 of 3,825 (57.9%), and 6 more whole, 1,955
(51.1%)**: Ravening Warg, Courageous Goblin, Nighthowl Pursuer, Ruby,
Daring Tracker, The Chief Warg and Wilderland Scrounger. Wargling and
Social Snub stop elsewhere. The milestone and the full replay are
unchanged.

Then teamwork: "Teamwork 2 (As an additional cost to cast this spell,
you may tap any number of creatures you control with total power 2 or
more.)" It is announced as kicker is (CR 702.194a, 601.2b), only while the
caster's untapped creatures have that much power, and paid after the
mana by tapping creatures of that total power (CR 601.2h); a mana ability
may not tap a creature the teamwork then must. A card has one optional
cost, kicker's or teamwork's, and each "if" reads its own: a spell cast
using teamwork was not kicked (CR 702.33d, 702.194b). Helicarrier Strike's
"If this spell was cast using teamwork, it deals 4 damage to that
creature instead." is the "instead" kicker has, and Widow's Bite's
"Choose one. If this spell was cast using teamwork, choose both
instead." makes choosing both modes casting it using teamwork, and one
not. A target only teamwork chooses (CR 702.194c, Cruel Alliance's), an
"if it was kicked" outside a spell's own instructions, and teamwork
beside another cost that taps are refused by name, as is any teamwork in
a replayed line, which no log read yet prints.
**That ran 8 more cards, 2,223 of 3,825 (58.1%), and 8 more whole, 1,963
(51.3%)**: Helicarrier Strike, Team Tactics, We Say Thee Nay!, Go Nuts!,
Murdock's Crusade, Widow's Bite, HULK SMASH! and Atlantis Attacks. The
milestone and the full replay are unchanged.

Then the rest of "Spend this mana only to …" (CR 106.6). The mana may
pay for spells, abilities or both, and each side names any one of
several characteristics. Turtle Lair's "Spend this mana only to cast a
Ninja or Turtle spell" is one of two subtypes, The Emperor of
Palamecia's "a noncreature spell" is any spell that isn't a creature,
and Pit Automaton's "Spend this mana only to activate abilities" is any
ability and no spell. The spell side and the ability side no longer have
to name the same thing: Guidelight Optimizer's "Spend this mana only to
cast an artifact spell or activate an ability". A granted mana ability
with such a restriction runs unless the restriction reads a chosen type,
whose choice it is being the open question (Resonating Lute's lands).
Colours, zones ("spells from exile"), kicked spells and equip abilities
are still refused by name.
**That ran 11 more cards, 2,234 of 3,825 (58.4%), and 7 more whole, 1,970
(51.5%)**: Great Hall of the Biblioplex, Guidelight Optimizer,
Hydro-Channeler, Maelstrom of the Spirit Dragon, Pit Automaton, Purple
Dragon Punks, Resonating Lute, Steelswarm Operator, The Emperor of
Palamecia, Turtle Lair and White Lotus Hideout. The milestone is
unchanged; the full replay follows 187,354 lines (from 187,305).

Then a spell's own cost change "if you control" one of something:
Wrath of the Bloodmane's "This spell costs {1} less to cast if you
control a legendary creature." holds while its caster controls a
permanent of those types, supertypes or colours as its total cost is
determined (CR 601.2f, 113.6d), and another player's doesn't count. A
count ("two or more") and anything read beyond types and colours, as
Bolt Bend's "a creature with power 4 or greater", are refused by name.
**That ran 7 more cards, 2,241 of 3,825 (58.6%), and 7 more whole, 1,977
(51.7%)**: Arcane Epiphany, Mistmeadow Council, Saved by the Shell, Truck
Toss, Venom's Hunger, Visions of Villainy and Wrath of the Bloodmane.
The milestone and the full replay are unchanged.

Then web-slinging (CR 702.188a): Spider-Man, Web-Slinger's "Web-slinging
{W}" casts it from its owner's hand for {W} and the return of a tapped
creature they control to its owner's hand, rather than its mana cost,
with the timing its type has. The creature is chosen once the mana is
paid, of those tapped then (CR 601.2h), and with none tapped as the
spell is proposed the cost isn't offered. A cast's line names
web-slinging as it names evoke, so the replay never casts a card for it
on a line that says nothing of how. "If it was cast using web-slinging"
is still refused by name.
**That ran 4 more cards, 2,245 of 3,825 (58.7%), and 4 more whole, 1,981
(51.8%)**: Silk, Web Weaver, Spider-Man India, Spider-Man, Brooklyn
Visionary and Spider-Man, Web-Slinger.

Then a spell's own cost change "if" something happened this turn, read
as an intervening "if" reads it, of the caster: Dreaded Bat-Cloud's
"This spell costs {3} less to cast if a creature died this turn." and
Traxos, Academy Guardian's "if you've cast a noncreature spell this
turn", by each spell's characteristics as it became cast. Focus the
Mind's "if you've cast another spell this turn" counts every spell cast
this turn, since a spell's total cost is determined before it becomes
cast (CR 601.2f, 601.2i). What the intervening "if" doesn't read, Wilt
in the Heat's "if one or more cards left your graveyard this turn", is
refused by name.
**That ran 6 more cards, 2,251 of 3,825 (58.8%), and 6 more whole, 1,987
(51.9%)**: Dreaded Bat-Cloud, Focus the Mind, Gigastorm Titan, Rally the
Monastery, Temporal Intervention and Traxos, Academy Guardian. The
milestone and the full replay are unchanged.

Then behold as an additional cost beside mana: Mudbutton Cursetosser's
"As an additional cost to cast this spell, behold a Goblin or pay {2}."
is beheld with a Goblin its caster controls or a Goblin card in their
hand, which stays there (CR 701.4a), the choice announced with the costs
(CR 601.2b). The spell itself, on the stack by then (CR 601.2a), and
another player's Goblin don't count. A hidden card in the hand may be
one, so beholding is offered beside one, and beholding with nothing else
the game sees is refused by name. "Behold … and exile it" (the
Champions), "behold two" and "you may behold" are still refused by name.
**That ran 6 more cards, 2,257 of 3,825 (59.0%), and 6 more whole, 1,993
(52.1%)**: Caustic Exhale, Countersculpt, Kinsbaile Aspirant, Mudbutton
Cursetosser, Silvergill Mentor and Soulbright Seeker. The milestone and
the full replay are unchanged.

Then an intervening "if" that says "not" (CR 603.4): Edgar, Moonlit
Sovereign's "if you didn't cast a spell this turn" holds where "if you
cast a spell this turn" doesn't, as it triggers and as it resolves. Only
what is read of the game then is negated: a card type, what happened
this turn and an opponent's lost life. Where the ability works from, how
its source was cast, life gained, a tapped status and what its source
controls are refused by name under "not", the last two because a source
that has left reads as untapped and as choosing nothing. With it, a
spell cast's trigger reads "their turn" as its caster's: March of the
World Ooze's "Whenever an opponent casts a spell, if it's not their
turn, you create a 3/3 green Elephant creature token." (CR 102.1).
"Their turn" of any other event is refused by name.
**That ran 3 more cards, 2,260 of 3,825 (59.1%), and 3 more whole, 1,996
(52.2%)**: Edgar, Moonlit Sovereign, March of the World Ooze and
Sarcophagus, Ship of the Dead. The milestone and the full replay are
unchanged.

Then "that player" of a death: Massacre Wurm's "Whenever a creature an
opponent controls dies, that player loses 2 life." names the dead
creature's controller as it last existed (CR 603.10), whether the Wurm
is still on the battlefield or left in the same event (CR 603.10a).
Only a trigger on one creature's death an opponent controls reads it;
"one or more" and a trigger whose instructions name players for each
are refused by name.
**That ran 2 more cards, 2,262 of 3,825 (59.1%), and 2 more whole, 1,998
(52.2%)**: Massacre Wurm and
Shriek, Treblemaker. The milestone and the full replay are unchanged.

Then warp (CR 702.185a), which the cards that ran had carried and never
offered: Germinating Wurm's "Warp {1}{G}" casts it from its owner's hand
for that cost, with the timing its type has, and the permanent it
becomes is exiled at the beginning of the next end step by a delayed
trigger that leaves a new object alone (CR 603.7c, 400.7). Its owner may
cast the warped card from exile, for its mana cost, once that turn has
ended (CR 702.185b), and void's "or a spell was warped this turn" now
holds on a turn anyone's spell was cast for its warp cost (CR 702.185c).
The replay casts a card for warp only on a line that says "with warp",
follows "exiles [it] with its own ability." as that trigger resolving,
and refuses by name a warp the engine carries or a card with another
alternative cost from a hand beside it. A warp granted by another card
(Tannuk, Steadfast Second) is still refused.
**That ran 20 more cards whole, 2,262 of 3,825 run (59.1%) and 2,018 of
them whole (52.8%)**: All-Fates Stalker, Anticausal Vestige, Bygone
Colossus, Codecracker Hound, Drix Fatemaker, Eusocial Engineering,
Exalted Sunborn, Germinating Wurm, Knight Luminary, Mechanozoa, Memorial
Team Leader, Nova Hellkite, Pinnacle Emissary, Rayblade Trooper, Red
Tiger Mechan, Sinister Cryologist, Starbreach Whale, Susurian Voidborn,
Weftblade Enhancer and Weftstalker Ardent. The milestone is unchanged;
the full replay follows 68 more lines, 187,422 of 588,565.

Then sneak on a permanent spell, which the engine had carried: Foot
Ninjas cast for "Sneak {3}{W/B}" in its caster's declare blockers step,
an unblocked attacker of theirs returned to hand, enters tapped and
attacking the player that creature attacked (CR 702.190b), read before
it left combat (CR 506.4). It is never declared an attacker, so nothing
that triggers on attacking sees it (CR 508.4); it is blocked by no one
(CR 506.3d); a noncreature permanent enters tapped and attacking no one
(CR 506.3a), and none attacks a player who has left (CR 506.3c). "If its
sneak cost was paid" is still refused by name (Leonardo, Leader in
Blue). **That ran 9 more cards whole, 2,262 of 3,825 run (59.1%) and
2,027 of them whole (53.0%)**: Donatello, Gadget Master; Elektra,
Daughter of the Hand; Foot Ninjas; Leonardo, Big Brother; Leonardo,
Cutting Edge; Oroku Saki, Shredder Rising; Raphael, the Nightwatcher;
Shredder, Unrelenting; and Splinter, Hamato Yoshi.

Then "your life total" as an amount: Space-Time Anomaly's "Target player
mills cards equal to your life total." and Ajani, Caller of the Pride's
"where X is your life total" read the resolving spell's or ability's
controller's life (CR 109.5) as the instruction is followed (CR 608.2h),
0 for one below 0 (CR 107.1b). A comparison uses a life total below 0 as
it is, so an "if" or a mana value compared with one is refused by name.
**That ran 1 more card, 2,263 of 3,825 (59.2%), and 2 more whole, 2,029
(53.0%)**: Space-Time Anomaly and Ajani, Caller of the Pride. Ajani,
Outland Chaperone's last ability now stops at Effect::Move. The milestone
and the full replay are unchanged.

Then an optional additional cost a spell's text lists (CR 118.8b):
"As an additional cost to cast this spell, you may blight 1." is
announced as the spell is cast, beside kicker and teamwork (CR 601.2b),
and can't be chosen by a player who controls no creature (CR 701.68b).
It is paid once the spell's mana is (CR 601.2h): its caster chooses the
creature its -1/-1 counters go on (CR 701.68a), and a creature gone as
the mana was made is refused by name rather than undoing the cast (CR
734.1). "If this spell's additional cost was paid" reads it, and of a
kicker reads the kicker, an optional additional cost too (CR 702.33a).
"Choose one. If this spell's additional cost was paid, choose both
instead." chooses both only by paying it, as teamwork's does. A target
chosen only if it was paid, a kicker's modes so changed, and the phrase
on a card with no optional cost the game offers are each refused by
name, as is every optional additional cost but a blight, named for its
action (behold, waterbend). **That ran 3 more cards, all whole, 2,266 of
3,825 (59.2%) and 2,032 whole (53.1%)**: Cinder Strike, Pyrrhic Strike
and Requiting Hex. Burning Curiosity now stops at With. The milestone
and the full replay are unchanged.

Then the optional behold: "As an additional cost to cast this spell, you
may behold a Dragon." is announced as the blight is, and can't be chosen
with no Dragon in its caster's hand or under their control (CR 701.4a).
With none the game sees but a hidden card in the hand, paying it is
refused by name. It is checked again once the mana is made (CR 601.2h),
so a Dragon sacrificed for that mana is refused by name too. "If a
Dragon was beheld" reads it (CR 701.4b), and only of that cost's quality:
of another quality, or on a card with no optional behold (a mandatory
"behold a Kithkin or pay {2}"), it is refused by name. **That ran 3 more
cards, all whole, 2,269 of 3,825 (59.3%) and 2,035 whole (53.2%)**:
Dispelling Exhale, Osseous Exhale and Piercing Exhale. The milestone and
the full replay are unchanged.

Then a kicker that sacrifices: "Kicker—Sacrifice an artifact or
creature." is announced as a mana kicker is (CR 601.2b), can't be by a
player with nothing to sacrifice (CR 601.2h), and its sacrifice is added
to the spell's other costs and paid with them (CR 702.33a, 601.2f). A
kicker cost moving what another of the spell's costs moves, or beside an
additional cost mana may pay instead, is refused by name. A kicker
costing life, or returning, tapping or discarding, is still carried and
the spell cast unkicked: the game checks a life cost only as it is
announced. A replayed kick whose sacrifice the engine's game can't pay
diverges. **That ran 3 more cards whole, 2,269 of 3,825 run (59.3%) and
2,038 of them whole (53.3%)**: Eject the Warp Core, Stomped by the Foot
and Vayne's Treachery. The milestone and the full replay are unchanged.

Then revealing until a card is found: "reveal cards from the top of your
library until you reveal a creature card" reveals the library's cards from
the top (CR 701.20a), one at a time as the card's text says, stopping at
the first the filter matches, or at none once all of it is revealed (as
discover and cascade spell out for theirs, CR 701.57a, 702.85a). "Exile
cards … until you exile a nonland card" exiles each face up instead (CR
406.3). The card found and "the rest", or "all other cards revealed this
way", are bound for what follows. A hidden card reached is named before the
next is, so a replay is asked the hidden ones' names up to the card found,
and a name past it, or too few, diverges; the log prints them as a
"reveals [X]." line a card (Gamekeeper's) or a line of the resolving
card's (Spinner of Souls's), from the line being followed, and a reveal
after another line, or another card's, is no reveal of these. One by a
player other than the controller is refused by name, and so is a move of
the rest of cards exiled this way. **That ran 2 more cards, 2,271 of 3,825
(59.4%), and 3 more whole, 2,041 (53.4%)**: Spinner of Souls and The
Regalia, and Identity Echo, which ran carrying its activated ability. The
milestone plays 369 of 500 to the end (from 368), Gamekeeper's game
933380242, and the full replay 541 (from 540), following 187,564 lines
(from 187,422).

Then a permission for this turn: "You may play that card this turn" lets
the controller play the card a resolution exiled until the turn's cleanup
ends "this turn" effects (CR 514.2), whoever's turn it was given in, and
"You may cast that card this turn" the same, except that a land is played
and never cast, so a land exiled that way stays where it is (CR 116.2a,
305.9, 601.3). **That ran 4 more cards, 2,275 of 3,825 (59.5%), and 5
more whole, 2,046 (53.5%)**: Count on Luck, Redcap Gutter-Dweller,
Territorial Bruntar and Exploratory Mission, and Zuko, Exiled Prince and
Chandra, Flameshaper, which ran carrying that permission. The milestone
still plays 369 of 500 to the end and follows 28,007 lines (88.46%, from
27,996), and the full replay 187,593 (from 187,564).

Then two keyword actions: recruit draws a card, then discards one, and
makes a 1/1 white Human Soldier if the card discarded was nonland (CR
701.70a). Endure N asks the permanent's controller whether to put N
+1/+1 counters on it, and if they don't, they make an N/N white Spirit
(CR 701.63a). Endure 0 does nothing (CR 701.63b), and a permanent that
has left can take no counters, so its controller as it last existed
makes the Spirit with no choice (CR 608.2h). The log never prints the
choice, so the replay tries the counters first and goes back to the
Spirit when a later line contradicts them. **That ran 16 more cards,
2,291 of 3,825 (59.9%), 2,062 of them whole (53.9%)**: Fortress
Kin-Guard, Warden of the Grove, Anafenza, Unyielding Lineage and six more
that endure, and Patient Instructor, The Queen of Dale and five more that
recruit. The milestone is unchanged, and the full replay follows 187,607
lines (from 187,593).

Then a permission for as long as its source stays yours: "You may play
that card for as long as you control ~" lets the card be played while
the permanent whose ability gave it is on the battlefield under its
controller's control. It ends once another player controls it, and
doesn't begin again when control comes back (CR 611.2b and Lightning,
Security Sergeant's ruling), or once the permanent leaves (CR 400.7).
Given while another player controls it, it never begins. Said by a spell,
which is no permanent, it is refused by name. **That ran 1 more card,
2,292 of 3,825 (59.9%), 2,063 of them whole (53.9%)**: Lightning,
Security Sergeant. Gwen Stacy now stops at her back face's "Whenever you
play a land from exile". The milestone and the full replay are unchanged.

Then a search for one card or another: "a basic Plains card or a creature
card with mana value 1 or less" finds a card either description matches,
each read with its own words, so the mana value narrows only the creature
(CR 701.23a). **That ran 2 more cards, 2,294 of 3,825 (60.0%), 2,064 of
them whole (54.0%)**: Starfield Shepherd, and Genesis Device, carrying
its sacrifice of any number of lands. Final Frontier and Prishe's
Wanderings, which search for "a basic land card or Planet card" and
"Town card", now stop at beam me up and at "When you search your library
this way". The milestone and the full replay are unchanged.

Then a card from a graveyard into a library: "Put target card from a
graveyard on the bottom of its owner's library" puts the card, if it is
still there (CR 608.2b), into its owner's library (CR 400.3) at that end,
and "on top of your library" reads only a card of your graveyard, since
any other would go to its owner's. A commander, which its owner may put
into the command zone instead (CR 903.9b), is refused by name. **That ran
1 more card, 2,295 of 3,825 (60.0%), and 4 more whole, 2,068 (54.1%)**:
Monastery Messenger, and Chrome Companion, Jade-Cast Sentinel and
Cybernetic Specialist, which ran carrying that ability. Loam's Noxious
Revival runs too. The milestone is unchanged, and the full replay follows
187,609 lines (from 187,607).

Then "until end of turn" said once before several parts: each part that
states no duration of its own lasts until end of turn (CR 611.2a), its
objects fixed as it begins (CR 611.2c), so long as each is a
modification, a "becomes" or a keyword lost. A "where X" around several
parts is lifted only where X counts permanents by type and controller,
which none of them changes, since X is counted once (CR 608.2h). **That
ran 2 more cards, 2,297 of 3,825 (60.1%), 2,070 of them whole (54.1%)**:
Wargling and Monoist Circuit-Feeder. I'm a Doctor, Not a . . . now stops
at its "becomes a Doctor". The milestone, the full replay and the
Commander rooms are unchanged.

Then a base size set until end of turn: "base power and toughness become
4/2" sets both in layer 7b (CR 613.4b), under any modification of layer
7c, for as long as it says or as "until end of turn" said before it. A
size counted from the game (Galion, Elvenking's Butler's "equal to
Galion's power and toughness") or one stat set alone is refused. **That
ran 2 more cards, 2,299 of 3,825 (60.1%), 2,072 of them whole (54.2%)**:
Mirkwood Meditator, and Moon Girl and Devil Dinosaur. The milestone, the
full replay and the Commander rooms are unchanged.

Then a search for up to a counted number of cards: "search your library
for up to X basic land cards, where X is the number of Shrines you
control" counts X once as the search starts (CR 608.2h) and is that many
searches of one, none finding a card one before found, ended by the
first that finds nothing (CR 701.23b, 701.23h). "That many" of the damage
dealt counts the same way; "that many" of the creatures that attacked
(The Earth King) is refused, as is "up to X cards" of no stated quality.
**That ran 2 more cards, 2,301 of 3,825 (60.2%), 2,074 of them whole
(54.2%)**: Kyoshi Island Plaza and Hexhaven Invigorator. The milestone,
the full replay and the Commander rooms are unchanged.

Then how many creatures may block a creature, by a static of its own:
"can't be blocked by more than one creature" makes a second blocker
illegal, and "can't be blocked except by three or more creatures" one or
two (CR 509.1b), as menace does for one (CR 702.111b). A requirement to
block it, provoke's, is obeyed where enough other blockers can join (CR
509.1c). The same restriction on other creatures (Rocksteady's "Boars
you control") stays refused. **That ran 3 more cards, 2,304 of 3,825
(60.2%), 2,076 of them whole (54.3%)**: Professional Wrestler, Safewright
Cavalry and Relentless X-ATM092, which carries its activated ability
unoffered. The milestone, the full replay and the Commander rooms are
unchanged.

Then increment, written out as CR 702.191a defines it: a trigger on each
spell its controller casts, if the permanent is a creature and the mana
spent on the spell is greater than its power or its toughness, which
puts a +1/+1 counter on it, the "if" read again as it resolves (CR
603.4). **That ran 3 more cards, 2,307 of 3,825 (60.3%), 2,079 of them whole (54.4%)**: Cuboid Colony, Hungry Graffalon and
Textbook Tabulator. Berta, Fractal Tender, Pensive Professor, Tester of
the Tangential and Topiary Lecturer now stop at their next ability. The
milestone, the full replay and the Commander rooms are unchanged.

Then counters put as a trigger event (CR 122.6): every way the engine
puts counters on a permanent, an instruction, a cost, a turn-based
action or entering with them, names the player who puts them (the
object's controller for those it enters with, CR 122.6a) and is one
event for that permanent however many kinds, announced after the others
entering beside it have entered (CR 603.6a). "One or more" triggers once
for the event, "a counter" once for each counter (CR 603.2c), the
permanent read by the trigger's filter. **That ran 9 more cards, 2,316 of
3,825 (60.5%), 2,088 of them whole (54.6%)**: Ant-Man, Colony Commander,
Berta, Wise Extrapolator, Exemplar of Light, Inspired Tethermage, Knight
of Wundagore, Mikey & Leo, Chaos & Order, Pensive Professor, The Great
Goblin and Wildwood Scourge. Invisible Woman, Sue Storm's "on one or more
other Heroes", one event across several permanents, is refused by name.
The milestone and the Commander rooms are unchanged; the full replay
follows 28 more lines, 187,672.

Then a static's "as long as" over what happened this turn, read from the
turn's record as an intervening "if" reads it: spells its controller
cast (counted as each becomes cast, CR 601.2i), permanents that entered,
left or died, life lost, attackers declared. The game reads it for each
static as it reads the layers, for whoever controls the static's object
then (CR 611.3a), and "another creature" is any but that object.
**That ran 2 more cards, 2,318 of 3,825 (60.6%), 2,090 of them whole
(54.6%)**: Brightspear Zealot and Bristlebane Outrider. Mechan
Shieldmate and Starfleet Spanner Jockey now stop at attacking as though
they didn't have defender. The milestone, the full replay and the
Commander rooms are unchanged.

Then counters you put this turn, in the turn's record: every counters
event (CR 122.6), on the battlefield or entering, is kept with who put
them, the permanent's characteristics then and the kinds, so an
intervening "if" and an "as long as" ask whether the asking ability's
controller put a counter of a kind, or of any kind, on this object (and
no earlier one of its card, CR 400.7) or on one a filter matches.
**That ran 3 more cards, 2,321 of 3,825 (60.7%), 2,093 of them whole
(54.7%)**: Beast, Erudite Aerialist, Fractal Tender and Lasting Tarfire.
The milestone, the full replay and the Commander rooms are unchanged.

Then "where X is this creature's power": X as the power or toughness of
one permanent (the ability's own, a target permanent, the trigger's
object, what it is attached to, or what a cost tapped or sacrificed),
read as each instruction using it is applied, as it is or last existed
(CR 107.3c, 608.2h), and floored at 0 (CR 107.1b). X of a card or a
spell, or read by several instructions, each after the one before
changed it, is refused by name. **That ran 8 more cards, 2,329 of 3,825
(60.9%), 2,103 of them whole (55.0%)**: Arni, Renowned Champion, Ashroot
Animist, Captain America, Wings of Freedom, Halana and Alena, Partners,
Hemosymbic Mite, Ouroboroid, Rhovanion Rampager and War Machine, Legacy
of Iron; Heroes' Bane and Picard, Leading by Example, which carried
their activated ability, now run whole. Self-Destruct now stops at its
two instructions.

Then the creature that died, as a dies trigger's object: one creature's
dying ("whenever another creature you control dies", not "one or
more") is recorded as the trigger's object, as a battlefield source
sees it or one that died beside it (CR 603.10a), and its power or
toughness is read as it last existed, counters included (CR 608.2h).
Only those are read of it: any other instruction on it, as "return that
card", which would find the card in the graveyard it went to (CR
603.6c), is still refused. **That ran 3 more cards, 2,332 of 3,825
(61.0%), 2,105 of them whole (55.0%)**: Beifong's Bounty Hunters, South
Wind Avatar and Vincent Valentine // Galian Beast.

Then a permanent that exiles itself and returns: "Exile this Saga, then
return it to the battlefield transformed under your control" finds the
card it became in exile (CR 400.7j) and puts it onto the battlefield as
a new object, under its owner's control, or the ability's controller's
when it says "your" or says nothing (CR 110.2a). Transformed, it enters
back face up (CR 712.11a); untransformed, front face up (CR 712.11). A
card with no back face, or one whose back is an instant or sorcery,
stays in exile (CR 712.11a, 712.11b), and a back face the engine can't
run, or a modal double-faced card, is refused by name as it would
enter. **That ran 3 more cards, 2,335 of 3,825 (61.0%), 2,108 of them
whole (55.1%)**: Jecht, Reluctant Guardian // Braska's Final Aeon, The
Legend of Kuruk // Avatar Kuruk and The Legend of Roku // Avatar Roku;
Jill, Shiva's Dominant // Shiva, Warden of Ice, which carried its
activated ability, now runs whole.

Then a blocker as a block trigger's object, and "with power or toughness
1 or less" as a filter: "Whenever a creature an opponent controls with
power or toughness 1 or less blocks" records the blocking creature as
the trigger's object (CR 509.3a, 509.3f), so "that creature's
controller" is dealt damage as the creature is or last existed (CR
608.2h). Either half within the bound matches; a static or a count over
it is refused, as for power alone, since layer 7 changes both. **That ran
2 more cards, 2,337 of 3,825 (61.1%), 2,110 of them whole (55.2%)**:
Arnyn, Deathbloom Botanist and Tetsuko Umezawa, Pursuer. Hawkeye's Bow
(equipped creature becoming tapped) is still refused, since "it deals 1
damage to each opponent" from another object isn't read.

Then a token created by "its controller": Stroke of Midnight's "Destroy
target nonland permanent. Its controller creates a 1/1 white Human
creature token." is created by the player who controls the target
permanent as it is, or as it last existed once the spell destroyed or
exiled it (CR 608.2h), and that player owns and controls the token (CR
111.2). A target spell's controller isn't read so once the spell has
left the stack, so An Offer You Can't Refuse is still refused. **That
ran 5 more cards, 2,342 of 3,825 (61.2%), 2,115 of them whole
(55.3%)**: Crib Swap, Emergency Eject, Harsh Annotation, Stroke of
Midnight and Zuko's Exile. Loam's Beast Within now plays. With the rule
before it, the milestone and the Commander rooms are unchanged, and the
full replay follows 187,769 lines, up from 187,765.

Then the mana spent to cast a permanent: a spell's mana is recorded by
type as its total cost is paid (CR 601.2h), and the permanent it becomes
keeps it, entering as a copy too, since mana spent is no copiable value
(CR 707.2). Wistfulness's "When this creature enters, if {U}{U} was
spent to cast it, draw two cards, then discard a card." holds when at
least that much of each type was, as it triggers and as it resolves,
then as it last existed once evoke's trigger sacrificed it (CR 603.4,
608.2h). Of its own entering only. **That ran 5 more cards, 2,347 of
3,825 (61.4%), 2,120 of them whole (55.4%)**: Catharsis, Deceit,
Emptiness, Vibrance and Wistfulness. The milestone, the full replay and
the Commander rooms are unchanged.

Then "if you cast it": the player who puts a spell on the stack casts it
(CR 601.2a), and stays its caster whoever controls it later, so an
Iridescent Tiger taken by Invert Polarity enters under the taker's control
uncast by them. A creature cast face down was cast too (CR 708.4). "When
this creature enters, if you cast it" asks it of the permanent itself, and
The Sibsig Ceremony's "Whenever a creature you control enters, if you cast
it" of the creature that entered, as it is or last existed (CR 608.2h);
"you" is the ability's controller as it triggered (CR 109.5). **That ran
3 more cards, 2,350 of 3,825 (61.4%), 2,123 of them whole (55.5%)**:
Crystalline Entity, Iridescent Tiger and The Sibsig Ceremony. North Wind
Avatar and Yathan Roadwatcher now stop at their effects instead.

Then "where X is the amount of mana spent to cast that spell" in a cast
trigger: the trigger records the mana spent on the spell cast once its
total cost was paid (CR 601.2h), as Opus's "if five or more mana was
spent" already did, so a kicked Burst Lightning gives Shantotto,
Tactician Magician +5/+0, not its mana value's +1/+0. Uncover the
Moon-Letters's "you may draw X cards … If you do, discard two cards." is
refused by name, since with X 0 whether the may was done is a ruling the
engine doesn't have. **That ran 2 more cards, 2,352 of 3,825 (61.5%),
2,125 of them whole (55.6%)**: Aberrant Manawurm and Shantotto,
Tactician Magician. With the rule before it, the milestone, the full
replay and the Commander rooms are unchanged.

Then the mana spent on the resolving spell itself: Molten Note's "deals
damage to target creature equal to the amount of mana spent to cast this
spell" reads the spell's record of its total cost paid (CR 601.2h), so
flashed back for {6}{R}{W} it deals 8 though its X is 0 (CR 107.3b), and
converge's "the number of colors of mana spent to cast this spell" counts
the colors among it, colorless none (CR 106.1b, 207.2c). A spell's
delayed trigger resolves as a trigger, with no such record, and is
refused by name. **That ran 3 more cards, 2,355 of 3,825
(61.6%), 2,128 of them whole (55.6%)**: Molten Note, Snarl Song and Together
as One. The milestone, the full replay and the Commander rooms are
unchanged.

Then the damage a "deals damage to a player" trigger names: each
occurrence, one for each player a source dealt damage (CR 603.2c),
records how much, so "that many" is the damage dealt. Lathril, Blade of
the Elves's "create that many 1/1 green Elf Warrior creature tokens"
makes 5 after Giant Growth, and a draw or counters of "that many" read
the event's amount as other instructions already did. After another
instruction, "that many" may count what that one did (Barbed Shocker's
"discards all the cards in their hand, then draws that many cards"), so
it is refused there by name, in every trigger whose event has an amount.
**That ran 5 more cards, 2,360 of 3,825 (61.7%), 2,132 of them whole
(55.7%)**: April, Reporter of the Weird; Drake Hatcher; Lathril, Blade
of the Elves; Starwinder; and Venus, Torn Between Worlds. The milestone
and the Commander rooms are unchanged, and the full replay follows
187,796 lines, up from 187,769.

Then a permanent's own counters for the mana spent to cast it: the
record of the spell it was (CR 601.2h) gives converge's "This creature
enters with a +1/+1 counter on it for each color of mana spent to cast
it" its colors and Dyadrine, Synthesis Amalgam's "equal to the amount of
mana spent to cast it" its total, and none to a permanent that wasn't
cast. Sunburst is the same count, of charge counters on a noncreature
(CR 702.44a–b). **That ran 2 more cards, 2,362 of 3,825 (61.8%), 2,134
of them whole (55.8%)**: Engineered Explosives and Rancorous Archaic.
Dyadrine now stops at its attack trigger, and Wildgrowth Archaic at its
cast trigger's X. The milestone, the full replay and the Commander rooms
are unchanged.

Then a permanent's own counters counted over the battlefield as it
enters: Luxknight Breacher's "for each other creature and/or artifact
you control" counts the permanents its filter matches, and Prime Speaker
Zegana's "where X is the greatest power among other creatures you
control" takes their greatest power, 0 among none (CR 107.2). The count
is part of its entering (CR 603.6d), so it is never of itself or of one
entering with it, and the others are seen without its own statics (CR
614.12). **That ran 1 more card, 2,363 of 3,825 (61.8%), 2,135 of them
whole (55.8%)**: Luxknight Breacher. Zegana now stops at its "draw cards
equal to its power".

Then that draw: "draw cards equal to its power" reads the object's power
as the ability resolves, or as it last existed (CR 608.2h), as a mill or
a life loss of its power already did. **That ran 1 more card, 2,364 of
3,825 (61.8%), 2,136 of them whole (55.8%)**: Prime Speaker Zegana.

Then two conditions an intervening "if" (CR 603.4) and an "as long as"
read. "If you've drawn two or more cards this turn" counts its
controller's draws this turn, each draw one card (CR 121.2) and a card
put into a hand without "draw" none (CR 121.5). Threshold's "if there
are seven or more cards in your graveyard" (CR 207.2c) counts every card
there, a hidden one too, and "two or more creature cards" counts those
its filter matches, refused by name where a hidden card or a type line
the engine can't read could turn the answer. **That ran 7 more cards,
2,371 of 3,825 (62.0%), 2,141 of them whole (56.0%)**: Crypt Feaster;
Emet-Selch, Unsundered; Foggy Swamp Hunters; Kiora, the Rising Tide;
Lake-town Toymaker; Lyra, Tolarian Archangel; and Messenger Hawk.
Exdeath, Void Warlock's "six or more permanent cards" is still refused,
as a count of permanent cards, and June, Bounty Hunter now stops at its
"can't be blocked as long as". The milestone, the full replay and the
Commander rooms are unchanged.

Then two trigger events. "Whenever this creature becomes the target of
a spell or ability an opponent controls" sees a spell or ability whose
controller isn't the trigger's (CR 102.2–102.3), once however many of
its slots name the permanent (CR 603.2c), as ward's and heroic's
targeting already did. "Whenever you scry or surveil" triggers after
the cards looked at are where they go, and on a scry or surveil of one
or more from an empty library, which is one all the same; scry 0 and
surveil 0 are no event (CR 701.22b, 701.22d, 701.25c, 701.25d). Other
keyword actions in that place (investigate, proliferate) are still
refused. **That ran 10 more cards, 2,381 of 3,825 (62.2%), 2,151 of
them whole (56.2%)**: Denzilore Fatehold; Diviner of Victory; MACO
Strike Team; Matoya, Archon Elder; Old Fat Spider; Proft, Consulting
Detective; Prudent Fateseer; Ruric Thar, Biomagus; Saheeli, Consul of
Oversight; and Tenured Concocter. The milestone and the Commander
rooms are unchanged; the full replay follows 24 more lines, 187,820.

Then "if a card left your graveyard this turn" (CR 603.4), an
intervening "if" over a record each player keeps, of their own
graveyard, set on every way out of it that the game announces and
cleared as each turn begins; a token or a copy ceasing to exist there
is no card (CR 108.2b). A filtered card ("a creature card"), a count and
another player's graveyard are refused. **That ran 2 more cards, 2,383
of 3,825 (62.3%), 2,153 of them whole (56.3%)**: Living History and
Primary Research. The milestone, the full replay and the Commander rooms
are unchanged.

Then "whenever you activate an exhaust ability" and "a loyalty ability",
which trigger once the ability is activated (CR 602.2b, 601.2i), for
its activator, an opponent or any player. Power-up's "only once" is no
exhaust (CR 702.193a). A filter beyond the kind ("of a Chandra
planeswalker", "an ability of a creature") is refused, and so is
Afterburner Expert's trigger, which works from a graveyard. **That ran
5 more cards, 2,388 of 3,825 (62.4%), 2,157 of them whole (56.4%)**:
Adrenaline Jockey, Ajani Unrelenting, Rangers' Aetherhive, Rangers'
Refueler and Way of the Paradox. The milestone and the Commander rooms
are unchanged; the full replay follows 99 more lines, 187,919.

Then beam me up (CR 702.196a): flashback's cast from a graveyard, an
instant or sorcery exiled as it leaves the stack, its cost also
returning a creature its caster controls to its owner's hand. A beam me
up cost of more than mana and life is refused, and so is a cast whose
mana left too few permanents to return (CR 601.2h), Gush's too, rather
than waiting on a choice no answer makes. "Can't be beamed up" (CR
702.196b) isn't read. **That ran 8 more cards, 2,396 of 3,825 (62.6%),
2,165 of them whole (56.6%)**: Adversary by Algorithm, Boarding Action,
Energize, Federation Resupply, Final Frontier, Open Communications,
Pattern Buffer Preservation and Transporter Malfunction. The milestone,
the full replay and the Commander rooms are unchanged.

Then "you may pay 2 life. If you do, …": the life a cost of what follows
(CR 118.12), offered only to a player with that much (CR 119.4), and
what follows only if it is paid. Only a number of life: "life equal to
its power" (Madame Null) stays refused. The replay declines it, since the
log never prints life paid, and goes back to pay where a later line
needs it. **That ran 4 more cards, 2,400 of 3,825 (62.7%), 2,169 of them
whole (56.7%)**: Crossway Troublemakers, Hive Mind Coprocessor, Seymour
Flux and Voracious Tome-Skimmer. The milestone, the full replay and the
Commander rooms are unchanged.

Then "you may pay {2}. If you don't, blight 2.", which means the same as
"blight 2 unless you pay {2}" (CR 118.12a) and is asked as any "unless"
of mana is. An {X}, or a payer other than the player who may, is
refused. **That ran 2 more cards, 2,402 of 3,825 (62.8%), 2,171 of them
whole (56.8%)**: Chaos Spewer and Koya, Death from Above. The milestone,
the full replay and the Commander rooms are unchanged.

Then "discard a card. If you do, …" and its kin: the action before "if
you do" is a cost paid as the ability resolves, and what follows is
followed only if its player started to pay it (CR 118.12). The engine
reads four such actions: discarding a card (a card in hand), sacrificing
the ability's own permanent (still there under its controller's
control), and exiling a target or returning it to its owner's hand (the
target still there, none for an empty "up to" slot). Where the action is
under an "if" ("If it has six or more quest counters on it, sacrifice
it. If you do, …"), the "if you do" is read inside it. Any other action
before "if you do", an exile from a graveyard among them, is refused by
name. **That ran 4 more cards, 2,407 of 3,825 (62.9%), 2,175 of them
whole (56.9%)**: Mirkwood Nurturer, Roll-Roll-Roll-Roll, Stormshriek
Feral // Flush Out and The Misty Mountains Cold, after Insight's reading
of Sandman, Shifting Scoundrel ran one more (2,403). The milestone and
the Commander rooms are unchanged; the full replay follows 20 more
lines, 188,089.

Then "you may blight 2. If you don't, …", "target opponent may have you
create two Lander tokens. If they don't, …": what follows "if you don't"
is followed where the player answered no to the "may", or couldn't
choose it (CR 118.12, 608.2d). Only a "may" of one action the engine
offers only where it can be done (a blight, a discard, a sacrifice) or
that always can (creating tokens, drawing): a yes to anything else
could be a yes to nothing, which skips what follows. A target player's
"may" beside another target is refused, since the ability could resolve
with that player gone and asked nothing. **That ran 2 more cards,
2,409 of 3,825 (63.0%), 2,177 of them whole (56.9%)**: Gutsplitter Gang
and Terrapact Intimidator. The milestone and the Commander rooms are
unchanged; with Insight's batches since, the full replay follows 188,348
lines.

Then "If this enchantment has six or more quest counters on it, create
two of those tokens instead": an "instead" that counts counters of one
kind on its own ability's source, as it is or last existed (CR 614.1a,
608.2h), lowered as the instruction it replaces where the count doesn't
hold and the "instead" where it does. That asks the count twice, which
is one answer only while the replaced instruction creates tokens, draws,
makes a player lose life or puts counters of another kind; anything else
before it, or an "instead" naming a target of its own, is refused by
name. **That ran 3 more cards, 2,412 of 3,825 (63.1%), 2,180 of them
whole (57.0%)**: Conquest Mission, Support Mission and Vengeance Mission.
The milestone, the full replay and the Commander rooms are unchanged.

Then raid's "This creature enters with a +1/+1 counter on it if you
attacked this turn", disappear's "… if a permanent left the battlefield
under your control this turn", "… if you've cast two or more spells this
turn" and "If this creature was kicked, it enters with two +1/+1 counters
on it": an "enters with counters" asked as the permanent enters (CR
614.1c, 614.12), of what its controller did this turn, as an "if" of
this turn reads it, or of the kicker paid for the spell that became it
(CR 702.33d). One put onto the battlefield some other way wasn't kicked.
A condition on what entered or what had counters put on it this turn is
refused, since the permanent asking is itself entering with counters
(CR 122.6), and so is any other condition. **That ran 5 more cards,
2,417 of 3,825 (63.2%), 2,185 of them whole (57.1%)**: Cruel
Administrator, Effortless Master, Gnarlid Colony, Goblin Boarders and
Putrid Pals. The milestone, the full replay and the Commander rooms are
unchanged.

Then mayhem, "As long as you discarded this card this turn, you may cast
it from your graveyard by paying [cost] rather than paying its mana
cost" (CR 702.187b): an alternative cost from the graveyard, as its type
allows, and back to the graveyard as it resolves, since nothing exiles
it. A discard records the graveyard timestamp the card got, and the cost
is offered only while the card still has it, so one that left the
graveyard and came back, a new object (CR 400.7), or one put there by
other than a discard, has no mayhem. Mayhem without a cost, which plays
the card (CR 702.187c), and a cost the engine can't pay are refused.
**That ran 6 more cards, and Insight's readings since 3 more, 2,426 of
3,825 (63.4%), 2,192 of them whole (57.3%)**: Electro's Bolt, Raging
Goblinoids, Scarlet Spider, Kaine, Spider-Islanders, Swarm, Being of Bees
and Ultimate Green Goblin.
Sandman's Quicksand now stops at its "If this spell's mayhem cost was
paid, … instead".

Then Dose of Dawnglow's "Then if it isn't your main phase, blight 2":
checked as the instruction is followed (CR 608.2c), it is your main
phase when the spell's controller is the active player (CR 102.1, 109.5)
and the step is a main phase, precombat or postcombat, an added one
postcombat (CR 505.1, 505.1a). Only the negated form is read, since no
card the engine meets says "if it's your main phase". **That ran 1 more
card, 2,427 of 3,825 (63.5%), 2,193 of them whole (57.3%)**: Dose of
Dawnglow.

Then harmonize, "You may cast this card from your graveyard by paying
[cost] and tapping up to one untapped creature you control rather than
paying this spell's mana cost" (CR 702.180a): an alternative cost from
the graveyard, exiled as it leaves the stack. The creature, or none, is
chosen as the cost is (CR 702.180b, 601.2b), its power comes off the
total cost's generic mana (CR 118.7a), a negative power taking off
nothing (CR 107.1b), and it is tapped as the cost is paid. No mana
ability that taps or sacrifices it is offered toward that cost, nor is
it offered to convoke. Harmonize on a permanent card, whose exile as it
resolves the engine doesn't apply, is refused, and the replay stops by
name at a harmonize cast, since no line read yet says which creature it
tapped. **That ran 7 more cards, and Insight's readings since 4 more,
2,438 of 3,825 (63.7%), 2,204 of them whole (57.6%)**: Channeled
Dragonfire, Mammoth Bellow, Roamer's Routine, Unending Whisper, Ureni's
Rebuff, Wild Ride and Winternight Stories. The milestone and the
Commander rooms are unchanged.

Then the statics that change damage a source deals, Twinflame Tyrant's
"If a source you control would deal damage to an opponent or a permanent
an opponent controls, it deals double that damage instead." (CR 614.1a):
from any source its controller controls or only a creature (Gratuitous
Violence), to anyone or only an opponent and their permanents, all
damage or only noncombat damage (Tomik, Izzet Sparkmage), doubled,
tripled or plus an amount read as the damage is dealt: a number, the
permanent's power (Hawkeye, Young Avenger), 0 when it has none (CR 208.3,
107.2), or its counters of a kind (Fated Firepower). 0 damage is no event
to replace (CR 120.8), and a negative sum is 0 (CR 107.1b). The player or
controller dealt the damage orders the replacements (CR 616.1), so the
engine follows every order, Quest for Pure Flame's doubling for the turn
among them, and refuses by name when two deal different damage (a
doubling beside a plus 1). **That ran 5 more cards, 2,443 of 3,825
(63.9%), 2,209 of them whole (57.8%)**: Fated Firepower, Gratuitous
Violence, Hawkeye, Young Avenger, Tomik, Izzet Sparkmage and Twinflame
Tyrant. Neriv, Heart of the Storm, whose "would deal damage" names no
recipient and whose creature must have entered this turn, is still
refused.

Then the object of every trigger event that is of one object, where
before only entering, attacking and blocking were: Daru Spiritualist's
"Whenever a Cleric creature you control becomes the target of a spell or
ability, it gets +0/+2 until end of turn." The object a `Let` binds ("a
Cleric creature you control") is the event's filter, and the one the
engine records as the trigger fires is the ability's "it", read as it is
or last existed (CR 608.2h): the permanent that became the target, was
dealt damage, dealt it (to a player or not, combat or not, now recorded
as the damage's source), became tapped, was tapped for mana, turned face
up, transformed or attacked unblocked. "Enchanted creature" and "equipped
creature" becoming tapped or being dealt damage are whatever the trigger's
permanent is attached to just after the event (CR 303.4m, 301.5f,
603.10), as for attacking. Post-rotation Standard is unchanged, 2,443 of
3,825 run, 2,209 of them whole: its four cards stop at a second node
(Cryoshatter's "it" of two binders, Hawkeye's Bow's damage by another
object to each opponent, Impostor Syndrome's copy, Quilled Greatwurm's
cast from a graveyard by removing counters). Outside it Daru Spiritualist, Necropolis Regent, Shaman of
the Great Hunt, Rite of Passage, Insolence, Betrayal, Spirit Shackle,
Soul Link, Binding Agony and Stinging Licid run. The milestone follows
28,035 of its lines (88.55%, from 28,013), Daru Spiritualist's game now
past the card to a Goblin Lackey "may" the replay takes for the wrong
card (it puts the first card a later line shows and never goes back over
the others); the full replay follows 188,620 lines (from 188,515), and
the Commander rooms are unchanged.

Then that "may": Goblin Lackey's "you may put a Goblin permanent card
from your hand onto the battlefield", which the log never names. The
replay tries the first card a later line shows acting and now goes back
to each of the others in turn before it declines: in game 895537004 the
first is Gempalm Incinerator, whose line is its cycling trigger from the
hand, and the card put is the Goblin Piledriver that attacks after
it. That game replays to the end with no find forced by hand, and the
milestone is 371 of 500 to the end, 28,039 of its lines (88.57%).

Then loyalty counters a spell or ability puts, where before only a
loyalty ability's cost put them and any other was refused by name. A
loyalty counter on a planeswalker is its loyalty wherever it came from
(CR 122.1e, 306.5c), which the engine already counted and state-based
actions already read (CR 704.5i). The replay reads a line of them that
is no cost as that many more than the permanent has now, not than
earlier lines showed: a planeswalker enters with loyalty no line prints
(CR 306.5b) and spends it as costs and damage (CR 606.4, 120.3c), so the
old running count found Teyo's counter among the two Ajani entered with
before Teyo's trigger resolved. **That ran 7 more cards, 2,450 of 3,825
(64.1%), 2,213 of them whole (57.9%)**: Ajani Resolute, Kaito, Cunning
Infiltrator, Teyo, Diamondblade Mage, Teyo, Lightshield Expert, Tezzeret,
Cruel Captain, Way of the Mentor and Way of the Necromancer (Ajani,
Kaito and Tezzeret carry their emblem abilities). Measured together with
the rule before it, the milestone is as above, the Commander rooms follow
the same 1,780 lines, and the full replay follows 188,593 lines (from
188,705).

Then "each player discards a card", Liliana of the Veil's +1, and Burglar
Rat's "each opponent discards a card" among several opponents, which
before were refused by name. The players choose in APNAP order, each as a
lone discard does, and then every chosen card is discarded at once (CR
101.4, 701.9a); one with an empty hand has nothing to choose (CR 101.3).
The log prints the discards in either order, so a line of a player asked
after another is read with the other's line below it, and a discard no
line shows diverges. No post-rotation Standard card was waiting on it
(2,450 of 3,825 still run, 2,213 whole) and the milestone is unchanged,
but the full replay follows 189,077 lines (from 188,593) and 547 games to
the end (from 544); no game stops at Liliana's +1 now (46 did).

Then a loyalty ability the engine refuses keeps its printed cost (CR
606.4), so the line paying it is that activation's cost and the game
stops at the refusal by name (Ugin, the Ineffable's +1, Wrenn and
Realmbreaker's), where before the line was read as counters something
else put and diverged.

Then the game counts the loyalty counters spells and abilities put on
each permanent each turn, not a cost's nor those it entered with, and a
loyalty line reports those put since the last line that began an action
(a cast, an activation, a trigger, a land, an attack or block, a turn)
that no line has shown yet. So Way of the Paradox's "empower Jace 5" is
followed through "creates a Jace Token." and then its five counters (CR
701.71a), and Fatehold Charm's "Draw a card. Empower Jace 2." through
its draw line, where the replay had asked for more counters than the
token had. No post-rotation Standard card was waiting on either rule
(2,450 of 3,825 still run, 2,213 whole). The milestone and the
Commander rooms are unchanged, and the full replay follows 189,211 lines
and 548 games to the end (from 189,077 and 547).

Then an activated ability whose cost exiles its own card from its
owner's graveyard ("Exile this card from your graveyard", renew's among
them) functions only there (CR 113.6m) and is offered there at its
timing, with a target if it has one and only when every target slot can
be filled (CR 601.2c). Its targets are chosen with the card still in the
graveyard, and the card is exiled as the cost is paid (CR 601.2h), so a
payment taken back puts it back. Such an ability is carried when its
cost is more than mana, when it names its own card (the damage's source,
a copy of it, the cards exiled with it), which is a new object in exile
by the time it resolves (CR 400.7), or when it aims at a card in a
graveyard, which could be that card. So Adorned Crocodile's and Agent of
Kotis's renew, Goldmeadow Nomad's and Stoic Grove-Guide's tokens,
Relentless Drednok's draw and 12 more run whole: **2,450 of 3,825 still
run, and 2,230 run whole (58.3%, from 2,213)**. The milestone, the
Commander rooms and the full replay are unchanged.

Then an instruction putting counters of several kinds at once puts them
on whatever it names, not only on its own permanent, as one event (CR
603.2c), and the replay reads Magic Online's line of three or more kinds,
"puts a deathtouch, a flying, and a lifelink counter on [X].". So the
renew of Champion of Dusan, Sagu Pummeler, Kheru Goldkeeper and Qarsi
Revenant runs too: **2,450 of 3,825 still run, 2,234 whole (58.4%)**. The
milestone and the Commander rooms are unchanged, and the full replay
follows 189,278 lines and 549 games to the end (from 189,211 and 548).

Then an activated ability whose cost discards its own card ("Discard
this card") functions only in its owner's hand (CR 113.6m) and is
offered there at its timing, but for a card whose name is banned (CR
602.5), and only when every target slot can be filled. Its targets are
chosen with the card still in the hand, and the card is discarded as the
cost is paid (CR 601.2h, 701.9a), so a payment taken back puts it back.
Such an ability is carried when its cost is more than mana, when it is
limited by more than its timing, or when it names its own card, which is
a new object in a graveyard by the time it resolves (CR 400.7): Gideon's
Memorial's and Team Avatar's "It deals …". The replay reads "discards
[X]." then "activates an ability of [X] (…)" as that activation only when
the line's effect is that ability's and no other of the card's, stops by
name when two read the same, and waits within the turn for its timing.
So Steel Wrecking Ball, Sureshot Sower, Visionary's Dance, The Masters of
Evil and 4 more run whole: **2,450 of 3,825 still run, 2,242 whole
(58.6%)**. The milestone and the Commander rooms are unchanged, and
the full replay follows 189,287 lines (from 189,278).

Then "Remove a counter from this creature" and "Remove two counters from
this creature" as a cost take counters of any kind off the ability's
permanent, which is offered only with as many on it (CR 602.2b, 118.3).
Which kind comes off is the payer's choice. The engine doesn't ask for
it, so it pays only where nothing is left to choose: one kind on the
permanent, or as many counters on it as the cost takes. Any other
payment is refused by name as it is paid. So Glen Elendra Guardian,
Moonlit Lamenter, Loch Mare's two abilities and 7 more run whole:
**2,450 of 3,825 still run, 2,250 whole (58.8%)**. The milestone and
the Commander rooms are unchanged, and the full replay follows 189,330
lines and 550 games to the end (from 189,287 and 549).

Then an activated ability's own "This ability costs {1} less to
activate for each Island you control" takes that much generic mana off
its total cost (CR 601.2f, 118.7a), counted as it is activated: for each
of its activator's permanents a filter of characteristics matches, or
for each counter of a kind on its own permanent. Nothing it counts can
change before the total cost is locked in, since its targets don't count
and an X beside it is refused. Also refused by name: a cost increase, a
condition, a count of anything else, a filter relative to the ability's
permanent, and a hand or graveyard ability with such a reduction, whose
payment reads none. So Waterbending Scroll, Diary of Dreams, The Lonely
Mountain and Qiqirn Merchant run whole: **2,450 of 3,825 still run,
2,254 whole (58.9%)**. The milestone, the Commander rooms and the full
replay are unchanged.

## Speed

On the research's game-scale board (300 objects; two layer 4 effects, 14
setters and 14 anthems), one from-scratch run takes **1.1 ms** natively
(release, `timing_on_the_research_board`, ignored by default). The research's
toy took 0.34–0.51 ms but never re-decided its order after each effect.
Layer 7 skips the dependency check, since nothing a filter reads changes
there; without that the same board took 53 ms. Not measured in wasm yet.
