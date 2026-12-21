//! XMage's Commander and multiplayer rules tests, ported as scripted games
//! (`scenarios/commander.md` and `scenarios/multiplayer.md` hold each case
//! and the XMage file it came from). Each case is our own board for the
//! rule the XMage test checks, judged by the CR rather than by XMage's
//! expectation where the two differ. Players are seats `P1` to `P4`, in
//! turn order.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

use chancellor_of_the_spires::deck::{self, CardText, DeckCards};
use chancellor_of_the_spires::game::*;
use chancellor_of_the_spires::model::{pt, ObjectId, PlayerId};
use chip_scryfall::index::IndexFile;

const P1: PlayerId = PlayerId(0);
const P2: PlayerId = PlayerId(1);
const P3: PlayerId = PlayerId(2);
const P4: PlayerId = PlayerId(3);

fn index() -> &'static IndexFile {
    static INDEX: OnceLock<IndexFile> = OnceLock::new();
    INDEX.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        IndexFile::open(&root.join("decks/index.jsonl")).expect("decks/index.jsonl")
    })
}

fn card(name: &str) -> CardText {
    deck::card(name, index()).unwrap_or_else(|e| panic!("{e}"))
}

fn copies(c: &CardText, n: usize) -> Vec<CardText> {
    (0..n).map(|_| c.clone()).collect()
}

fn basics(names: &[&str], each: usize) -> Vec<CardText> {
    names
        .iter()
        .flat_map(|n| copies(&CardText::basic(n), each))
        .collect()
}

fn deck(commanders: &[&str], library: Vec<CardText>) -> DeckCards {
    DeckCards {
        hidden: 0,
        companion: None,
        commander: commanders.iter().map(|c| card(c)).collect(),
        library,
    }
}

/// A seat that only plays lands and passes.
fn goldfish() -> DeckCards {
    deck(&[], basics(&["Swamp"], 60))
}

fn named(game: &Game, c: CardId) -> &str {
    &game.card(c).expect("a known card").name
}

fn in_hand(game: &Game, p: PlayerId, name: &str) -> Option<CardId> {
    game.player(p)
        .hand()
        .iter()
        .copied()
        .find(|c| named(game, *c) == name)
}

fn hand_has(game: &Game, p: PlayerId, name: &str, n: usize) -> bool {
    game.player(p)
        .hand()
        .iter()
        .filter(|c| named(game, **c) == name)
        .count()
        >= n
}

fn permanent(game: &Game, c: CardId) -> Option<ObjectId> {
    game.permanents()
        .iter()
        .find(|(_, p)| p.card == c)
        .map(|(id, _)| *id)
}

fn commander(game: &Game, owner: PlayerId, name: &str) -> CardId {
    game.commanders_of(owner)
        .into_iter()
        .find(|c| named(game, *c) == name)
        .unwrap_or_else(|| panic!("{name} is not {owner:?}'s commander"))
}

/// How each seat answers what this file doesn't script: every attack
/// that `attack` names, no blocks, a commander home whenever its owner
/// may (CR 903.9a), the first cards to a discard.
/// Who attacks whom, from those who can and the players they may attack.
type Attacks = dyn Fn(&Game, &[ObjectId], &[PlayerId]) -> Vec<(ObjectId, PlayerId)>;

struct Pilot<'a> {
    attack: &'a Attacks,
    home: bool,
}

fn no_attacks(_: &Game, _: &[ObjectId], _: &[PlayerId]) -> Vec<(ObjectId, PlayerId)> {
    Vec::new()
}

const PASSIVE: Pilot<'static> = Pilot {
    attack: &no_attacks,
    home: true,
};

impl Pilot<'_> {
    /// Answer until `stop` holds of the decision, and return it.
    fn until(&self, game: &mut Game, stop: impl Fn(&Game, &Decision) -> bool) -> Decision {
        for _ in 0..20_000 {
            let d = game.decision();
            if stop(game, &d) {
                return d;
            }
            let answer = match d {
                Decision::Priority { .. } => Answer::Act(Action::Pass),
                Decision::Discard { count, hand, .. } => Answer::Discard(hand[..count].to_vec()),
                Decision::ReturnCommander { .. } => Answer::CommandZone(self.home),
                Decision::Attackers { can, defenders, .. } => {
                    Answer::Attack((self.attack)(game, &can, &defenders))
                }
                Decision::Blockers { .. } => Answer::Block(vec![]),
                other => panic!("unscripted: {other:?}"),
            };
            game.step(answer).unwrap_or_else(|e| panic!("{e}"));
        }
        panic!("never stopped: {:?}", game.decision())
    }

    /// Until `who` holds priority in `step` of `whose` turn.
    fn to(&self, game: &mut Game, whose: PlayerId, step: Step, who: PlayerId) -> Decision {
        self.until(game, |g, d| {
            matches!(d, Decision::Priority { player, .. } if *player == who)
                && g.active() == whose
                && g.step_now() == step
        })
    }

    /// Until `p`'s next precombat main phase, with priority theirs.
    fn main(&self, game: &mut Game, p: PlayerId) {
        if game.active() == p && game.step_now() >= Step::PrecombatMain {
            let turn = game.turn();
            self.until(game, |g, _| g.turn() != turn || g.active() != p);
        }
        self.to(game, p, Step::PrecombatMain, p);
    }
}

fn act(game: &mut Game, a: Action) -> Decision {
    game.step(Answer::Act(a)).unwrap_or_else(|e| panic!("{e}"))
}

/// Play the land in hand of whichever basic type `p` controls fewest of,
/// among `types`, so the colours come in turn.
fn play_land(game: &mut Game, p: PlayerId, types: &[&str]) {
    let on_field = |game: &Game, t: &str| {
        game.permanents()
            .values()
            .filter(|perm| named(game, perm.card) == t)
            .count()
    };
    let mut wanted: Vec<&str> = types.to_vec();
    wanted.sort_by_key(|t| on_field(game, t));
    let land = wanted
        .iter()
        .find_map(|t| in_hand(game, p, t))
        .unwrap_or_else(|| panic!("no land of {types:?} in {p:?}'s hand"));
    act(game, Action::PlayLand(land));
}

/// The cost owed as `c` is cast, and the game left at its payment.
fn owed(game: &mut Game, c: CardId) -> String {
    match act(game, Action::Cast(c)) {
        Decision::Pay { owed, .. } => owed.to_string(),
        other => panic!("{other:?}"),
    }
}

fn cancel(game: &mut Game) {
    game.step(Answer::Pay(Payment::Cancel)).unwrap();
}

/// Pay what is owed with the active player's lands: a land that adds a
/// colour still lacking first, else the one with fewest choices. False if
/// the lands can't pay it, the cast cancelled.
fn pay(game: &mut Game) -> bool {
    loop {
        let Decision::Pay { owed, actions, .. } = game.decision() else {
            panic!("not paying: {:?}", game.decision());
        };
        if let Some(spend) = actions.iter().find(|a| matches!(a, Payment::Spend(_))) {
            game.step(Answer::Pay(*spend)).unwrap();
            return true;
        }
        let payer = match game.decision() {
            Decision::Pay { player, .. } => player,
            _ => unreachable!(),
        };
        let pool = *game.player(payer).pool();
        let lacks = |m: Mana| {
            let wanted = owed.shards.iter().filter(|s| **s == Shard::One(m)).count() as u32;
            wanted > pool.get(m)
        };
        let mut choices: BTreeMap<ObjectId, usize> = BTreeMap::new();
        for a in &actions {
            if let Payment::Mana(m) = a {
                *choices.entry(m.source).or_default() += 1;
            }
        }
        let best = actions
            .iter()
            .filter_map(|a| match a {
                Payment::Mana(m) => Some(*m),
                _ => None,
            })
            .min_by_key(|m| {
                let useful = Mana::ALL.iter().any(|c| m.adds.get(*c) > 0 && lacks(*c));
                (!useful, choices[&m.source])
            });
        match best {
            Some(m) => {
                game.step(Answer::Pay(Payment::Mana(m))).unwrap();
            }
            None => {
                cancel(game);
                return false;
            }
        }
    }
}

/// Cast `c` and pay for it, its targets `targets` if it asks.
fn cast(game: &mut Game, c: CardId, targets: Vec<Target>) {
    let mut d = act(game, Action::Cast(c));
    if let Decision::Targets { .. } = d {
        d = game
            .step(Answer::Targets(targets))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(matches!(d, Decision::Pay { .. }), "{d:?}");
    assert!(pay(game), "couldn't pay for {}", named(game, c));
}

/// Everyone passes until the stack is empty and someone holds priority.
fn resolve(game: &mut Game) {
    PASSIVE.until(game, |g, d| {
        g.stack().is_empty() && matches!(d, Decision::Priority { .. })
    });
}

/// The first seed from 0 whose opening hands `ok` accepts.
fn seed(decks: impl Fn() -> Vec<DeckCards>, ok: impl Fn(&Game) -> bool) -> u64 {
    (0..10_000)
        .find(|s| ok(&Game::new(decks(), *s)))
        .expect("a seed with those hands")
}

/// The players whose turns begin, in order, over the next `n` turns.
fn next_turns(game: &mut Game, n: usize) -> Vec<PlayerId> {
    let mut seen = Vec::new();
    for _ in 0..n {
        let (turn, active) = (game.turn(), game.active());
        PASSIVE.until(game, |g, _| g.turn() != turn || g.active() != active);
        seen.push(game.active());
    }
    seen
}

// Commander: cast, tax, the command zone, commander damage.

const PARTNERS: [&str; 2] = ["Thrasios, Triton Hero", "Ishai, Ojutai Dragonspeaker"];
const UGW: [&str; 3] = ["Island", "Forest", "Plains"];

fn partners() -> DeckCards {
    deck(&PARTNERS, basics(&UGW, 32))
}

fn bolts() -> DeckCards {
    let bolt = card("Lightning Bolt");
    deck(&[], [basics(&["Mountain"], 30), copies(&bolt, 30)].concat())
}

/// commander.md 3: each partner is cast from the command zone, the
/// second untaxed by the first (CR 903.8, 702.124d).
#[test]
fn partners_are_each_cast_from_the_command_zone_without_the_others_tax() {
    let decks = || vec![partners(), goldfish()];
    let s = seed(decks, |g| UGW.iter().all(|t| hand_has(g, P1, t, 1)));
    let mut game = Game::new(decks(), s);
    let thrasios = commander(&game, P1, PARTNERS[0]);
    let ishai = commander(&game, P1, PARTNERS[1]);
    assert!(game.command().contains(&thrasios) && game.command().contains(&ishai));

    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    assert_eq!(owed(&mut game, thrasios), "{G}{U}");
    assert!(pay(&mut game));
    resolve(&mut game);
    for _ in 0..2 {
        PASSIVE.main(&mut game, P1);
        play_land(&mut game, P1, &UGW);
    }
    assert_eq!(owed(&mut game, ishai), "{2}{W}{U}");
    assert!(pay(&mut game));
    resolve(&mut game);

    assert!(permanent(&game, thrasios).is_some() && permanent(&game, ishai).is_some());
    assert_eq!(game.commander_casts(thrasios), 1);
    assert_eq!(game.commander_casts(ishai), 1);
    assert!(game.command().is_empty());
}

/// commander.md 4: Thrasios, bolted, goes to the command zone as its
/// owner chooses (CR 903.9a) and costs {2} more cast again (CR 903.8);
/// Ishai, never cast, costs only its own (CR 702.124d).
#[test]
fn a_bolted_commander_goes_home_and_costs_two_more_but_its_partner_does_not() {
    let decks = || vec![partners(), bolts()];
    let s = seed(decks, |g| {
        UGW.iter().all(|t| hand_has(g, P1, t, 1))
            && hand_has(g, P2, "Mountain", 1)
            && hand_has(g, P2, "Lightning Bolt", 1)
    });
    let mut game = Game::new(decks(), s);
    let thrasios = commander(&game, P1, PARTNERS[0]);
    let ishai = commander(&game, P1, PARTNERS[1]);

    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    PASSIVE.main(&mut game, P2);
    play_land(&mut game, P2, &["Mountain"]);
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    cast(&mut game, thrasios, vec![]);
    resolve(&mut game);
    let id = permanent(&game, thrasios).expect("Thrasios on the battlefield");

    PASSIVE.main(&mut game, P2);
    let bolt = in_hand(&game, P2, "Lightning Bolt").unwrap();
    cast(&mut game, bolt, vec![Target::Object(id)]);
    let d = PASSIVE.until(&mut game, |_, d| {
        matches!(d, Decision::ReturnCommander { .. })
    });
    assert_eq!(
        d,
        Decision::ReturnCommander {
            player: P1,
            card: thrasios
        }
    );
    assert!(game.player(P1).graveyard().contains(&thrasios));
    game.step(Answer::CommandZone(true)).unwrap();
    assert!(game.command().contains(&thrasios));

    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    assert_eq!(owed(&mut game, thrasios), "{2}{G}{U}");
    cancel(&mut game);
    assert_eq!(owed(&mut game, ishai), "{2}{W}{U}");
    cancel(&mut game);
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    assert_eq!(owed(&mut game, thrasios), "{2}{G}{U}");
    assert!(pay(&mut game));
    resolve(&mut game);
    assert!(permanent(&game, thrasios).is_some());
    assert_eq!(game.commander_casts(thrasios), 2);
    assert_eq!(game.commander_casts(ishai), 0);
}

/// Attack the first defender with every creature that can.
fn all_at_first(_: &Game, can: &[ObjectId], defenders: &[PlayerId]) -> Vec<(ObjectId, PlayerId)> {
    can.iter().map(|a| (*a, defenders[0])).collect()
}

/// commander.md 5: 21 combat damage from one commander loses the game,
/// at 18 life of 40 (CR 903.7, 903.10a, 704.6c).
#[test]
fn twenty_one_combat_damage_from_one_commander_loses_with_life_to_spare() {
    let decks = || {
        vec![
            deck(&["Isamaru, Hound of Konda"], basics(&["Plains"], 99)),
            goldfish(),
        ]
    };
    let mut game = Game::new(decks(), 0);
    let isamaru = commander(&game, P1, "Isamaru, Hound of Konda");
    let attacking = Pilot {
        attack: &all_at_first,
        home: true,
    };
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Plains"]);
    cast(&mut game, isamaru, vec![]);
    resolve(&mut game);
    for hits in 1..=10 {
        attacking.main(&mut game, P1);
        attacking.to(&mut game, P1, Step::PostcombatMain, P1);
        assert_eq!(game.commander_damage(P2, isamaru), 2 * hits);
    }
    assert_eq!(game.player(P2).life(), 20);
    assert!(!game.player(P2).has_left());
    let d = attacking.until(&mut game, |_, d| matches!(d, Decision::Over(_)));
    assert_eq!(d, Decision::Over(Outcome::Won(P1)));
    assert_eq!(game.commander_damage(P2, isamaru), 22);
    assert_eq!(game.player(P2).life(), 18);
}

/// commander.md 6: two partners' combat damage is counted apart, so 22
/// between them, neither with 21, loses nothing (CR 702.124d, 903.10a).
#[test]
fn partners_combat_damage_is_counted_apart() {
    let decks = || vec![partners(), goldfish()];
    let s = seed(decks, |g| UGW.iter().all(|t| hand_has(g, P1, t, 1)));
    let mut game = Game::new(decks(), s);
    let thrasios = commander(&game, P1, PARTNERS[0]);
    let ishai = commander(&game, P1, PARTNERS[1]);
    let attacking = Pilot {
        attack: &all_at_first,
        home: true,
    };
    attacking.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    attacking.main(&mut game, P1);
    play_land(&mut game, P1, &UGW);
    cast(&mut game, thrasios, vec![]);
    resolve(&mut game);
    for _ in 0..2 {
        attacking.main(&mut game, P1);
        play_land(&mut game, P1, &UGW);
    }
    cast(&mut game, ishai, vec![]);
    resolve(&mut game);
    while game.commander_damage(P2, thrasios) + game.commander_damage(P2, ishai) < 22 {
        attacking.main(&mut game, P1);
        attacking.to(&mut game, P1, Step::PostcombatMain, P1);
    }
    assert_eq!(game.commander_damage(P2, thrasios), 12);
    assert_eq!(game.commander_damage(P2, ishai), 10);
    assert_eq!(game.player(P2).life(), 40 - 22);
    assert!(!game.player(P2).has_left());
    assert!(matches!(game.decision(), Decision::Priority { .. }));
}

// Multiplayer: a player leaving, turn order.

fn isamaru() -> DeckCards {
    deck(&["Isamaru, Hound of Konda"], basics(&["Plains"], 99))
}

/// multiplayer.md 1: a player who concedes takes their commander from
/// the command zone with them (CR 104.3a, 800.4a), and the others' stay.
#[test]
fn a_player_who_leaves_takes_their_commander_from_the_command_zone() {
    let mut game = Game::new(vec![isamaru(), isamaru(), isamaru()], 0);
    let theirs = [P1, P2, P3].map(|p| game.commanders_of(p)[0]);
    PASSIVE.main(&mut game, P1);
    game.concede(P1).unwrap();
    assert!(game.player(P1).has_left());
    assert!(!game.command().contains(&theirs[0]));
    assert!(game.command().contains(&theirs[1]) && game.command().contains(&theirs[2]));
    assert_eq!(next_turns(&mut game, 1), [P2]);
}

/// multiplayer.md 2: turns go round in turn order (CR 103.1); a player
/// who leaves in another's turn takes their permanents with them (CR
/// 800.4a), and their turns no longer begin (CR 800.4k).
#[test]
fn turns_go_round_in_order_and_pass_over_a_player_who_left() {
    let mut game = Game::new(vec![isamaru(), isamaru(), isamaru(), isamaru()], 0);
    let dog = game.commanders_of(P1)[0];
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Plains"]);
    cast(&mut game, dog, vec![]);
    resolve(&mut game);
    assert_eq!(next_turns(&mut game, 4), [P2, P3, P4, P1]);
    assert!(permanent(&game, dog).is_some());
    PASSIVE.to(&mut game, P3, Step::PostcombatMain, P1);
    game.concede(P1).unwrap();
    assert!(permanent(&game, dog).is_none());
    assert!(!game.command().contains(&dog));
    assert!(!game.player(P1).graveyard().contains(&dog));
    assert_eq!(game.active(), P3);
    assert_eq!(next_turns(&mut game, 4), [P4, P2, P3, P4]);
}

/// multiplayer.md 3: P2 leaves in their own upkeep and the turn goes on
/// without an active player, priority passing to the next player in turn
/// order (CR 800.4j); P1 bolts P3 in it.
#[test]
fn a_turn_goes_on_after_its_active_player_leaves() {
    let bolter = || {
        let bolt = card("Lightning Bolt");
        deck(
            &["Isamaru, Hound of Konda"],
            [basics(&["Mountain"], 60), copies(&bolt, 39)].concat(),
        )
    };
    let decks = || vec![bolter(), isamaru(), isamaru(), isamaru()];
    let s = seed(decks, |g| {
        hand_has(g, P1, "Mountain", 1) && hand_has(g, P1, "Lightning Bolt", 1)
    });
    let mut game = Game::new(decks(), s);
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Mountain"]);
    let d = PASSIVE.to(&mut game, P2, Step::Upkeep, P2);
    assert!(matches!(d, Decision::Priority { player: P2, .. }));
    game.concede(P2).unwrap();
    assert_eq!(game.active(), P2);
    let d = game.decision();
    assert!(matches!(d, Decision::Priority { player: P3, .. }), "{d:?}");
    PASSIVE.to(&mut game, P2, Step::PrecombatMain, P1);
    let bolt = in_hand(&game, P1, "Lightning Bolt").unwrap();
    cast(&mut game, bolt, vec![Target::Player(P3)]);
    resolve(&mut game);
    assert_eq!(game.player(P3).life(), 37);
    assert_eq!(game.active(), P2);
    assert_eq!(next_turns(&mut game, 1), [P3]);
}

/// multiplayer.md 4: Giant Growth's "until end of turn" outlasts its
/// caster leaving: only effects giving the leaver control end (CR
/// 800.4a), and this one ends in the cleanup step (CR 514.2).
#[test]
fn an_until_end_of_turn_effect_outlasts_the_player_who_made_it() {
    let grower = || {
        let growth = card("Giant Growth");
        deck(&[], [basics(&["Forest"], 60), copies(&growth, 39)].concat())
    };
    let decks = || vec![grower(), isamaru(), isamaru()];
    let s = seed(decks, |g| {
        hand_has(g, P1, "Forest", 1) && hand_has(g, P1, "Giant Growth", 1)
    });
    let mut game = Game::new(decks(), s);
    let dog = game.commanders_of(P2)[0];
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Forest"]);
    PASSIVE.main(&mut game, P2);
    play_land(&mut game, P2, &["Plains"]);
    cast(&mut game, dog, vec![]);
    resolve(&mut game);
    let id = permanent(&game, dog).unwrap();

    PASSIVE.main(&mut game, P1);
    let growth = in_hand(&game, P1, "Giant Growth").unwrap();
    cast(&mut game, growth, vec![Target::Object(id)]);
    resolve(&mut game);
    assert_eq!(game.characteristics()[&id].pt, Some(pt(5, 5)));
    game.concede(P1).unwrap();
    assert!(game.player(P1).has_left());
    assert_eq!(game.characteristics()[&id].pt, Some(pt(5, 5)));
    PASSIVE.to(&mut game, P1, Step::End, P2);
    assert_eq!(game.characteristics()[&id].pt, Some(pt(5, 5)));
    assert_eq!(next_turns(&mut game, 1), [P2]);
    assert_eq!(game.characteristics()[&id].pt, Some(pt(2, 2)));
}

/// multiplayer.md 5: P1's Time Warp gives P2 an extra turn, P2 concedes
/// before it, and it doesn't begin (CR 800.4k): P3's turn comes next.
#[test]
fn an_extra_turn_of_a_player_who_left_does_not_begin() {
    let warper = || {
        let warp = card("Time Warp");
        deck(&[], [basics(&["Island"], 60), copies(&warp, 39)].concat())
    };
    let decks = || vec![warper(), isamaru(), isamaru()];
    let s = seed(decks, |g| {
        hand_has(g, P1, "Island", 5) && hand_has(g, P1, "Time Warp", 1)
    });
    let mut game = Game::new(decks(), s);
    for _ in 0..5 {
        PASSIVE.main(&mut game, P1);
        play_land(&mut game, P1, &["Island"]);
    }
    let warp = in_hand(&game, P1, "Time Warp").unwrap();
    cast(&mut game, warp, vec![Target::Player(P2)]);
    resolve(&mut game);
    game.concede(P2).unwrap();
    assert_eq!(next_turns(&mut game, 3), [P3, P1, P3]);
}

/// commander.md 7: Swords to Plowshares exiles P1's commander; P1 may
/// put it into the command zone (CR 903.9a) and declines, and once
/// state-based actions have been checked it stays in exile, never asked
/// again. P1, its controller, gains 2 (its power).
#[test]
fn a_commander_exiled_may_go_home_and_declined_stays_in_exile() {
    let swordsman = || {
        let swords = card("Swords to Plowshares");
        deck(&[], [basics(&["Plains"], 60), copies(&swords, 39)].concat())
    };
    let decks = || vec![isamaru(), swordsman()];
    let s = seed(decks, |g| {
        hand_has(g, P2, "Plains", 1) && hand_has(g, P2, "Swords to Plowshares", 1)
    });
    let mut game = Game::new(decks(), s);
    let dog = game.commanders_of(P1)[0];
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Plains"]);
    cast(&mut game, dog, vec![]);
    resolve(&mut game);
    let id = permanent(&game, dog).unwrap();
    PASSIVE.main(&mut game, P2);
    play_land(&mut game, P2, &["Plains"]);
    let swords = in_hand(&game, P2, "Swords to Plowshares").unwrap();
    cast(&mut game, swords, vec![Target::Object(id)]);
    let d = PASSIVE.until(&mut game, |_, d| {
        matches!(d, Decision::ReturnCommander { .. })
    });
    assert_eq!(
        d,
        Decision::ReturnCommander {
            player: P1,
            card: dog
        }
    );
    assert!(game.exile().contains(&dog));
    game.step(Answer::CommandZone(false)).unwrap();
    let stays = Pilot {
        attack: &no_attacks,
        home: false,
    };
    let asked = stays.until(&mut game, |g, d| {
        matches!(d, Decision::ReturnCommander { .. }) || g.active() == P1
    });
    assert!(matches!(asked, Decision::Priority { .. }), "{asked:?}");
    assert!(game.exile().contains(&dog));
    assert!(!game.command().contains(&dog));
    assert_eq!(game.player(P1).life(), 42);
}

/// multiplayer.md 6: Lightning Helix aimed at P2, who concedes with it on
/// the stack, doesn't resolve: its only target is gone (CR 800.4a,
/// 608.2b), so P1 gains nothing.
#[test]
fn a_spell_aimed_only_at_a_player_who_left_does_not_resolve() {
    let helixer = || {
        let helix = card("Lightning Helix");
        deck(
            &[],
            [basics(&["Mountain", "Plains"], 30), copies(&helix, 39)].concat(),
        )
    };
    let decks = || vec![helixer(), isamaru(), isamaru()];
    let s = seed(decks, |g| {
        hand_has(g, P1, "Mountain", 1)
            && hand_has(g, P1, "Plains", 1)
            && hand_has(g, P1, "Lightning Helix", 1)
    });
    let mut game = Game::new(decks(), s);
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Mountain", "Plains"]);
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Mountain", "Plains"]);
    let helix = in_hand(&game, P1, "Lightning Helix").unwrap();
    cast(&mut game, helix, vec![Target::Player(P2)]);
    let d = act(&mut game, Action::Pass);
    assert!(matches!(d, Decision::Priority { player: P2, .. }), "{d:?}");
    game.concede(P2).unwrap();
    resolve(&mut game);
    assert!(game.player(P1).graveyard().contains(&helix));
    assert_eq!(game.player(P1).life(), 40);
    assert_eq!(game.player(P3).life(), 40);
}

/// multiplayer.md 7: Isamaru attacks P2, who concedes before combat
/// damage; none is assigned to them (CR 800.4e), so none is counted as
/// commander damage either (CR 903.10a).
#[test]
fn combat_damage_is_not_assigned_to_a_player_who_left() {
    let mut game = Game::new(vec![isamaru(), isamaru(), isamaru()], 0);
    let dog = game.commanders_of(P1)[0];
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Plains"]);
    cast(&mut game, dog, vec![]);
    resolve(&mut game);
    let attacking = Pilot {
        attack: &all_at_first,
        home: true,
    };
    attacking.main(&mut game, P1);
    attacking.to(&mut game, P1, Step::DeclareBlockers, P1);
    let d = act(&mut game, Action::Pass);
    assert!(matches!(d, Decision::Priority { player: P2, .. }), "{d:?}");
    game.concede(P2).unwrap();
    attacking.to(&mut game, P1, Step::PostcombatMain, P1);
    assert_eq!(game.commander_damage(P2, dog), 0);
    assert_eq!(game.player(P2).life(), 40);
    assert_eq!(game.player(P3).life(), 40);
    assert!(permanent(&game, dog).is_some());
}

/// multiplayer.md 8: Garruk's Companion, a trampler, is blocked by P2's
/// Isamaru, and P2 concedes before damage, Isamaru leaving with them: the
/// blocked trampler assigns no damage past a blocker to the player who
/// left (CR 800.4e, 702.19e).
#[test]
fn a_trampler_assigns_nothing_to_a_player_who_left() {
    let trampler = || {
        let companion = card("Garruk's Companion");
        deck(
            &[],
            [basics(&["Forest"], 60), copies(&companion, 39)].concat(),
        )
    };
    let decks = || vec![trampler(), isamaru(), isamaru()];
    let s = seed(decks, |g| {
        hand_has(g, P1, "Forest", 2) && hand_has(g, P1, "Garruk's Companion", 1)
    });
    let mut game = Game::new(decks(), s);
    let dog = game.commanders_of(P2)[0];
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Forest"]);
    PASSIVE.main(&mut game, P2);
    play_land(&mut game, P2, &["Plains"]);
    cast(&mut game, dog, vec![]);
    resolve(&mut game);
    PASSIVE.main(&mut game, P1);
    play_land(&mut game, P1, &["Forest"]);
    let companion = in_hand(&game, P1, "Garruk's Companion").unwrap();
    cast(&mut game, companion, vec![]);
    resolve(&mut game);
    let attacker = permanent(&game, companion).unwrap();
    let blocker = permanent(&game, dog).unwrap();
    let attacking = Pilot {
        attack: &|g, can, _| match g.active() {
            P1 => can.iter().map(|a| (*a, P2)).collect(),
            _ => vec![],
        },
        home: true,
    };
    attacking.main(&mut game, P1);
    let d = attacking.until(&mut game, |_, d| matches!(d, Decision::Blockers { .. }));
    assert!(matches!(d, Decision::Blockers { player: P2, .. }), "{d:?}");
    game.step(Answer::Block(vec![(blocker, attacker)])).unwrap();
    attacking.to(&mut game, P1, Step::DeclareBlockers, P1);
    let d = act(&mut game, Action::Pass);
    assert!(matches!(d, Decision::Priority { player: P2, .. }), "{d:?}");
    game.concede(P2).unwrap();
    assert!(permanent(&game, dog).is_none());
    attacking.to(&mut game, P1, Step::PostcombatMain, P1);
    // Damage dealt to them would still show on their life total.
    assert_eq!(game.player(P2).life(), 40);
    assert_eq!(game.player(P3).life(), 40);
    assert_eq!(game.permanents()[&attacker].damage, 0);
}

/// commander.md 8: a land named as a commander can't be played from
/// the command zone, nor cast: a land is played only from the hand (CR
/// 305.1) and the command zone lets a commander be cast (CR 903.8), never
/// a land (CR 305.9). XMage plays it there.
#[test]
fn a_land_in_the_command_zone_is_neither_played_nor_cast() {
    let decks = || {
        vec![
            deck(&["Academy Ruins"], basics(&["Island"], 99)),
            goldfish(),
        ]
    };
    let mut game = Game::new(decks(), 0);
    let ruins = game.commanders_of(P1)[0];
    PASSIVE.main(&mut game, P1);
    let Decision::Priority { actions, .. } = game.decision() else {
        panic!("{:?}", game.decision())
    };
    assert!(actions
        .iter()
        .any(|a| matches!(a, Action::PlayLand(c) if named(&game, *c) == "Island")));
    assert!(!actions
        .iter()
        .any(|a| matches!(a, Action::PlayLand(c) | Action::Cast(c) if *c == ruins)));
}

// Refused by name: XMage's cards for these rules the engine can't run yet.

fn refused_at(name: &str) -> String {
    let (refusal, _) = Game::reads(&card(name));
    refusal.unwrap_or_else(|| panic!("{name} runs now")).node
}

/// commander.md 10: Remand counters P1's commander and would put it
/// into P1's hand, where P1 may put it into the command zone instead (CR
/// 903.9b); the engine doesn't offer that choice, so it refuses Remand
/// by name.
#[test]
fn a_commander_remanded_is_refused() {
    let remander = || {
        let remand = card("Remand");
        deck(&[], [basics(&["Island"], 60), copies(&remand, 39)].concat())
    };
    let decks = || vec![isamaru(), remander()];
    let s = seed(decks, |g| {
        hand_has(g, P2, "Island", 2) && hand_has(g, P2, "Remand", 1)
    });
    let mut game = Game::new(decks(), s);
    let dog = game.commanders_of(P1)[0];
    for p in [P1, P2, P1, P2, P1] {
        PASSIVE.main(&mut game, p);
        play_land(&mut game, p, &["Plains", "Island"]);
    }
    cast(&mut game, dog, vec![]);
    let d = act(&mut game, Action::Pass);
    assert!(matches!(d, Decision::Priority { player: P2, .. }), "{d:?}");
    let remand = in_hand(&game, P2, "Remand").unwrap();
    cast(&mut game, remand, vec![Target::Spell(dog)]);
    act(&mut game, Action::Pass);
    match game.step(Answer::Act(Action::Pass)) {
        Err(Rejected::Refused { card, refusal }) => {
            assert_eq!(card, "Remand");
            assert_eq!(refusal.node, "a commander countered into a hand or library");
        }
        other => panic!("{other:?}: {:?}", game.player(P1).hand().contains(&dog)),
    }
}

/// commander.md 9: Ob Nixilis of the Black Oath, XMage's default
/// commander, is a planeswalker that "can be your commander" (CR 903.3a).
#[test]
fn a_planeswalker_that_can_be_your_commander_is_refused() {
    assert_eq!(refused_at("Ob Nixilis of the Black Oath"), "CanBeCommander");
}
