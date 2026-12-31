//! Conditions: what "if", "unless" and "as long as" test.

use super::*;

pub(super) fn holding(p: &mut P) -> Option<Holding> {
    alt!(p;
        |p| p.word("life").map(|_| Holding::Life),
        |p| p.one_of(&["cards in hand", "cards in their hand", "cards in your hand"]).map(|_| Holding::CardsInHand),
        |p| p.one_of(&["cards in your graveyard", "cards in their graveyard"]).map(|_| Holding::CardsInGraveyard),
        |p| p.word("opponents").map(|_| Holding::Opponents),
        |p| { let k = counter_kind(p)?; p.word("counters")?; Some(Holding::Counters(k)) },
    )
}

pub(super) fn condition(p: &mut P) -> Option<Condition> {
    let you_first = p.peek_word() == Some("you");
    let first = condition_one(p)?;
    // "this card is in your opening hand and you're not the starting player".
    let mut v = vec![first];
    while let Some(c) = p.attempt(|p| {
        p.word("and")?;
        // "If you control a Whale and haven't begun an extra turn this
        // game" (H.M.S. Bounty): "you" said once for both
        // ([not-begun-extra-turn]).
        if you_first && p.peek_word() == Some("haven't") {
            return not_begun_extra_turn(p, Player::You);
        }
        condition_one(p)
    }) {
        v.push(c);
    }
    let c = if v.len() == 1 {
        v.remove(0)
    } else {
        Condition::And(v)
    };
    // "if a nonland permanent left the battlefield this turn or a spell was
    // warped this turn": either one.
    let mut alts = vec![c];
    while let Some(c) = p.attempt(|p| {
        // "Activate only if this land entered this turn or if you control a
        // basic land": "if" said again.
        p.one_of(&["or if", "or"])?;
        condition_one(p)
    }) {
        alts.push(c);
    }
    let c = if alts.len() == 1 {
        alts.remove(0)
    } else {
        Condition::Or(alts)
    };
    Some(match p.attempt(|p| p.words("as you cast this spell")) {
        Some(_) => Condition::AsYouCastIt(Box::new(c)),
        None => c,
    })
}

/// A vote's choice: a word or two with no rules meaning (CR 701.38b), read
/// to `stop`. A choice that starts like an object ("a creature you don't
/// control") is an object vote, which this doesn't read.
pub(super) fn vote_option(p: &mut P, stop: &str) -> Option<String> {
    // Look before reading, so a line that is no vote keeps its break point.
    let near = (p.i..p.i + 4).any(|j| match p.t.get(j) {
        Some(Tok::Word(w)) => w == stop,
        Some(Tok::Period) => stop == ".",
        _ => false,
    });
    if !near {
        return None;
    }
    let mut words = Vec::new();
    while let Some(Tok::Word(w)) = p.peek() {
        if w == stop {
            break;
        }
        words.push(w.clone());
        p.bump();
    }
    let first = words.first()?.as_str();
    if words.len() > 3 || ["a", "an", "the", "up", "another", "each", "no"].contains(&first) {
        return None;
    }
    Some(words.join(" "))
}

/// "haven't begun an extra turn this game": no extra turn of the player's
/// has begun earlier in the game ([not-begun-extra-turn]).
fn not_begun_extra_turn(p: &mut P, who: Player) -> Option<Condition> {
    p.word(if who == Player::You {
        "haven't"
    } else {
        "hasn't"
    })?;
    p.words("begun an extra turn this game")?;
    Some(Condition::Not(Box::new(Condition::DidThisGame(Box::new(
        Event::BeginsExtraTurn(who),
    )))))
}

pub(super) fn condition_one(p: &mut P) -> Option<Condition> {
    alt!(p;
        |p| { p.word("you")?; not_begun_extra_turn(p, Player::You) },
        // "if that creature has greater power or toughness than this
        // creature" (Evolving Adaptive, Hulkling): its power is greater or
        // its toughness is, as Sharp-Eyed Rookie spells it out
        // ([greater-power-or-toughness]).
        |p| {
            let a = objects(p)?;
            p.words("has greater power or toughness than")?;
            let b = objects(p)?;
            let gt = |n: Amount, value: Amount| Condition::AmountIs { n, op: Op::Gt, value };
            Some(Condition::Or(vec![
                gt(Amount::PowerOf(Box::new(a.clone())), Amount::PowerOf(Box::new(b.clone()))),
                gt(Amount::ToughnessOf(Box::new(a)), Amount::ToughnessOf(Box::new(b))),
            ]))
        },
        // "if you have a full party": four creatures in your party, the
        // most it can hold (CR 700.8) ([full-party]).
        |p| p.words("you have a full party").map(|_| Condition::AmountIs {
            n: Amount::PartySize(Player::You),
            op: Op::Eq,
            value: Amount::N(4),
        }),
        // "If carnage gets more votes", "or the vote is tied" (CR 701.38).
        |p| {
            let option = vote_option(p, "gets")?;
            p.words("gets more votes")?;
            Some(Condition::GetsMoreVotes(option))
        },
        |p| p.words("the vote is tied").map(|_| Condition::VoteTied),
        // "If you revealed a Dragon card or controlled a Dragon as you cast
        // this spell" (Draconic Roar): the reveal is the spell's own
        // additional cost, the way "as you cast this spell" names
        // ([revealed-as-you-cast]); `condition` wraps the pair in
        // `AsYouCastIt`.
        |p| {
            p.words("you revealed")?;
            let what = objects(p)?;
            p.words("or controlled")?;
            let control = objects(p)?;
            let at = p.i;
            p.words("as you cast this spell")?;
            p.i = at;
            Some(Condition::Or(vec![
                Condition::ThisWay(Box::new(Event::Reveals { who: Player::You, what })),
                Condition::Past(Box::new(Condition::YouControl(control))),
            ]))
        },
        |p| {
            let who = alt!(p;
                |p| p.word("they're").map(|_| Player::That),
                |p| { let w = player_simple(p)?; p.one_of(&["is", "are"])?; Some(w) },
            )?;
            p.word("searching")?;
            let w = whose(p)?;
            p.one_of(&["library", "libraries"])?;
            Some(Condition::Searching { who, zone: Zone::Library(w) })
        },
        |p| {
            p.word("it's")?;
            p.word("your")?;
            let mut v = vec![ordinal(p)?];
            while let Some(n) = p.attempt(|p| { p.one_of(&[", or", ",", "or"])?; ordinal(p) }) {
                v.push(n);
            }
            p.words("turn of the game")?;
            Some(Condition::YourNthTurn(v))
        },
        |p| { p.word("it's")?; step(p).map(Condition::InStep) },
        // "Then if it isn't your main phase, blight 2" (Dose of Dawnglow):
        // not during that step or phase ([not-in-step]).
        |p| {
            p.one_of(&["it isn't", "it's not"])?;
            let s = step(p)?;
            Some(Condition::Not(Box::new(Condition::InStep(s))))
        },
        // "it's the second creature spell you cast this turn".
        |p| {
            p.words("it's the")?;
            let n = ordinal(p)?;
            let mut spell = filter(p)?;
            let who = match spell.posts.pop()? {
                Post::WillCastThisTurn(w) => w,
                _ => return None,
            };
            Some(Condition::NthSpellThisTurn { what: antecedent(), n, spell, who })
        },
        // "five or more mana was spent to cast that spell", "at least four
        // mana was spent to cast it": how much, of any kind.
        |p| {
            let value = alt!(p;
                |p| { let n = amount(p)?; p.words("or more")?; Some(n) },
                |p| { p.words("at least")?; amount(p) },
            )?;
            p.words("mana was spent to cast")?;
            let what = objects(p)?;
            Some(Condition::AmountIs { n: Amount::ManaSpentToCast(Box::new(what)), op: Op::Ge, value })
        },
        |p| {
            let mana = mana(p)?;
            p.words("was spent to cast")?;
            let what = objects(p)?;
            Some(Condition::ManaSpent { mana, what })
        },
        // Adamant: "at least three white mana was spent to cast this
        // spell" is {W}{W}{W} spent ([adamant]).
        |p| {
            p.words("at least")?;
            let n = number(p)?;
            let sym = match p.peek_word()? {
                "white" => "W",
                "blue" => "U",
                "black" => "B",
                "red" => "R",
                "green" => "G",
                "colorless" => "C",
                _ => return None,
            };
            p.bump();
            p.words("mana was spent to cast")?;
            let what = objects(p)?;
            (n >= 2).then_some(())?;
            Some(Condition::ManaSpent { mana: Mana(vec![sym.to_string(); n as usize]), what })
        },
        |p| p.words("you have the city 's blessing").map(|_| Condition::CitysBlessing(Player::You)),
        |p| p.words("you're the monarch").map(|_| Condition::IsMonarch(Player::You)),
        // [completed-dungeon].
        |p| p.words("you've completed a dungeon").map(|_| Condition::CompletedDungeon(Player::You)),
        // [has-initiative].
        |p| { let who = player(p)?; p.one_of(&["have the initiative", "has the initiative"])?; Some(Condition::HasInitiative(who)) },
        |p| p.words("there is no monarch").map(|_| Condition::NoMonarch),
        // [day-night]
        |p| p.words("it's neither day nor night").map(|_| Condition::TimeOfDay(None)),
        // [tribute-not-paid]
        |p| p.words("tribute wasn't paid").map(|_| Condition::TributeNotPaid),
        |p| p.words("it's day").map(|_| Condition::TimeOfDay(Some(DayNight::Day))),
        |p| p.words("it's night").map(|_| Condition::TimeOfDay(Some(DayNight::Night))),
        |p| { let who = player(p)?; p.words("is the monarch")?; Some(Condition::IsMonarch(who)) },
        |p| p.words("you have max speed").map(|_| Condition::MaxSpeed(Player::You)),
        // "if it's the first time that creature has become tapped this
        // turn", "… counters have been put on that creature this turn"
        // ([first-time-this-turn]): before "it's the first time" alone,
        // which is the resolution count's.
        |p| {
            p.words("it's the first time")?;
            let e = alt!(p;
                |p| {
                    let what = objects(p)?;
                    p.one_of(&["has become tapped", "have become tapped"])?;
                    Some(Event::BecomesTapped(what))
                },
                |p| {
                    let kind = p.attempt(counter_kind);
                    p.words("counters have been put on")?;
                    let on = objects(p)?;
                    Some(Event::CountersPut { by: None, counters: Event::counters(Quant::AtLeast(Amount::N(1)), kind), on })
                },
            )?;
            p.words("this turn")?;
            Some(Condition::FirstTimeThisTurn(Box::new(e)))
        },
        // "this is the fourth time this ability has resolved this turn", and
        // after the first, "it's the second time".
        |p| {
            p.one_of(&["this is the", "it's the"])?;
            let n = ordinal(p)?;
            p.word("time")?;
            p.attempt(|p| p.words("this ability has resolved this turn"));
            Some(Condition::NthResolution(n))
        },
        |p| { p.word("the")?; let m = mana(p)?; p.words("cost was paid")?; Some(Condition::CostPaid(m)) },
        |p| p.words("this spell 's additional cost was paid").map(|_| Condition::AdditionalCostPaid),
        // "if its prowl cost was paid", "If this spell's surge cost was
        // paid", "if his sneak cost was paid" ([keyword-cost-paid]): a
        // keyword whose cost is an alternative cost, and not "… was paid
        // this turn" (Karai). Kicker and bargain have conditions of their
        // own (`WasKicked`, `WasBargained`), so no other keyword is read.
        // Emerge's cost sacrifices a creature that "the sacrificed
        // creature" names after it (Adipose Offspring), which no binder
        // reaches yet: not read.
        |p| {
            p.one_of(&["its", "her", "his", "this spell 's", "this creature 's"])?;
            let k = p.peek_word()?.to_string();
            const ALTERNATIVE: [&str; 7] =
                ["prowl", "surge", "spectacle", "freerunning", "madness", "mayhem", "sneak"];
            ALTERNATIVE.contains(&k.as_str()).then_some(())?;
            p.bump();
            p.words("cost was paid")?;
            (p.peek_word() != Some("this")).then_some(Condition::KeywordCostPaid(k))
        },
        |p| p.words("you win the flip").map(|_| Condition::WonFlip(true)),
        // A bare "you win" is a clash's: a coin flip always says "the flip".
        |p| { p.words("you win")?; (p.peek() == Some(&Tok::Comma)).then_some(Condition::WonClash) },
        |p| p.words("you lose the flip").map(|_| Condition::WonFlip(false)),
        |p| {
            p.words("it was kicked with its")?;
            let m = mana(p)?;
            p.word("kicker")?;
            Some(Condition::KickedWith(m))
        },
        |p| p.words("damage is prevented this way").map(|_| Condition::DamagePreventedThisWay),
        // "If excess damage was dealt to a permanent this way" (Bottle-Cap
        // Blast) ([excess-damage]).
        |p| {
            p.words("excess damage was dealt")?;
            let to = p.attempt(|p| { p.word("to")?; objects(p) });
            p.words("this way")?;
            Some(Condition::ExcessDamageDealt(to))
        },
        // "there is an instant card and a sorcery card in your graveyard":
        // each in the zone said once after the last.
        |p| {
            p.words("there is")?;
            let mut v = vec![objects(p)?];
            while let Some(o) = p.attempt(|p| { p.word("and")?; objects(p) }) { v.push(o); }
            if v.len() < 2 { return None; }
            let zone = match v.last()?.filter.posts.last()? { Post::In(z) => z.clone(), _ => return None };
            for o in v.iter_mut().rev().skip(1) {
                o.filter.posts.push(Post::In(zone.clone()));
            }
            Some(Condition::ThereAre(v))
        },
        // "there's a Lesson card in your graveyard": one object in a zone.
        |p| {
            p.one_of(&["there's", "there is"])?;
            let o = objects(p)?;
            if !matches!(o.filter.posts.last(), Some(Post::In(_))) { return None; }
            Some(Condition::ThereAre(vec![o]))
        },
        |p| p.words("you have an enduring story").map(|_| Condition::EnduringStory(Player::You)),
        // "you both own and control this land and a creature named Hanweir
        // Garrison".
        |p| {
            p.words("you both own and control")?;
            let first = objects(p)?;
            p.word("and")?;
            let second = objects(p)?;
            Some(Condition::OwnAndControl(vec![first, second]))
        },
        // "If Mishra, Claimed by Gix and a creature named Phyrexian Dragon
        // Engine are attacking, and you both own and control them": this
        // card attacking, and the meld's test over it and an attacking
        // creature so named, one object said once ([meld-attacking]).
        |p| {
            let first = p.card_name()?;
            p.word("and")?;
            let mut second = objects(p)?;
            p.words("are attacking")?;
            p.tok(&Tok::Comma)?;
            p.words("and you both own and control them")?;
            for alt in &mut second.filter.alts {
                alt.push(Adj::State(State::Attacking));
            }
            Some(Condition::And(vec![
                Condition::Is {
                    what: first.clone(),
                    filter: Filter { alts: vec![vec![Adj::State(State::Attacking)]], ..Filter::default() },
                },
                Condition::OwnAndControl(vec![first, second]),
            ]))
        },
        // "you sacrificed a creature this way", "you sacrificed a permanent
        // this turn", "if you've sacrificed an artifact this turn" (Count
        // Nefaria, Furtive Courier) ([sacrificed-this-turn]).
        |p| {
            let who = alt!(p;
                |p| p.one_of(&["you", "you've"]).map(|_| Player::You),
                player_simple,
            )?;
            p.word("sacrificed")?;
            let what = objects(p)?;
            let e = Box::new(Event::Sacrifices { who, what });
            alt!(p;
                |p| p.words("this way").map(|_| Condition::ThisWay(e.clone())),
                |p| p.words("this turn").map(|_| Condition::DidThisTurn(e.clone())),
            )
        },
        // "if you've activated a loyalty ability this turn" (Kiora of Salt
        // and Sand) ([activated-this-turn]).
        |p| {
            let who = alt!(p;
                |p| p.one_of(&["you", "you've"]).map(|_| Player::You),
                player_simple,
            )?;
            p.word("activated")?;
            let what = objects(p)?;
            if what.filter.kind != Some(Noun::Ability) {
                return None;
            }
            p.words("this turn")?;
            Some(Condition::DidThisTurn(Box::new(Event::Activates { who, what })))
        },
        // "if you discarded a card this turn" (Mysterio's Mirage), "if
        // you've discarded a card this turn" (Recalibrate), "if an
        // opponent discarded a card this turn" (Tinybones), "If you
        // discarded a card this way" (Fanatic of the Harrowing)
        // ([discarded-this-turn]).
        |p| {
            let who = alt!(p;
                |p| p.one_of(&["you", "you've"]).map(|_| Player::You),
                player_simple,
            )?;
            p.word("discarded")?;
            let what = objects(p)?;
            let e = Box::new(Event::Discards { who, what });
            alt!(p;
                |p| p.words("this way").map(|_| Condition::ThisWay(e.clone())),
                |p| p.words("this turn").map(|_| Condition::DidThisTurn(e.clone())),
            )
        },
        // "If you lost life this way, draw that many cards" (Mister Negative).
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.words("lost life this way")?;
            Some(Condition::ThisWay(Box::new(Event::LosesLife(who))))
        },
        // "you exiled four or more cards this way".
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.word("exiled")?;
            let what = objects(p)?;
            p.words("this way")?;
            Some(Condition::ThisWay(Box::new(Event::Exiles { who, what })))
        },
        // "unless you revealed a Soldier card this way" (Fortified
        // Beachhead), "if you revealed it this way" (Fisher's Talent): the
        // reveal the ability's own earlier words offered ([revealed-this-way]).
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.word("revealed")?;
            let what = objects(p)?;
            p.words("this way")?;
            Some(Condition::ThisWay(Box::new(Event::Reveals { who, what })))
        },
        // "you had a land enter the battlefield under your control this turn".
        |p| {
            p.words("you had")?;
            let what = objects(p)?;
            p.words("enter the battlefield under your control this turn")?;
            Some(Condition::DidThisTurn(Box::new(Event::Enters { what, under: Some(Player::You), state: None })))
        },
        // "a graveyard has twenty or more cards in it": some one graveyard.
        |p| {
            let zone = alt!(p;
                |p| p.words("a graveyard").map(|_| Zone::AGraveyard),
                |p| p.words("a library").map(|_| Zone::ALibrary),
            )?;
            p.word("has")?;
            let n = number(p)?;
            let op = alt!(p;
                |p| p.words("or more").map(|_| Op::Ge),
                |p| p.words("or fewer").map(|_| Op::Le),
            )?;
            p.words("cards in it")?;
            Some(Condition::ZoneHasCards { zone, op, n })
        },
        |p| { p.words("you controlled")?; objects(p).map(|o| Condition::Past(Box::new(Condition::YouControl(o)))) },
        // "if that spell's mana cost or that ability's activation cost
        // contains {X}" (Unbound Flourishing): the trigger's spell or ability.
        |p| {
            p.words("that spell 's mana cost or that ability 's activation cost contains")?;
            p.tok(&Tok::Sym("X".into()))?;
            Some(Condition::CostHasX(Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: Filter { kind: Some(Noun::SpellOrAbility), ..Filter::default() } }))
        },
        // "you descended this turn": a permanent card was put into your
        // graveyard from anywhere this turn (CR 700.11) ([descended]).
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.words("descended this turn")?;
            Some(Condition::DidThisTurn(Box::new(crate::ast::descended(who))))
        },
        // "if you faced a dilemma this turn" (The Caretaker, CR 700.17), "as
        // long as you've committed a crime this turn" (CR 700.13)
        // ([faces-dilemma]).
        |p| {
            let who = alt!(p;
                |p| p.word("you've").map(|_| Player::You),
                |p| { let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?; p.attempt(|p| p.one_of(&["has", "have"])); Some(who) },
            )?;
            let e = alt!(p;
                |p| p.words("faced a dilemma").map(|_| Event::FacesDilemma(who.clone())),
                |p| p.words("committed a crime").map(|_| Event::CommitsCrime(who.clone())),
                // "if you've scried or surveilled this turn" (Proctor of
                // Potential), "as long as you've surveilled this turn"
                // ([scried-this-turn]).
                |p| {
                    let past = |p: &mut P| alt!(p;
                        |p| p.word("scried").map(|_| "scry"),
                        |p| p.word("surveilled").map(|_| "surveil"),
                    );
                    let did = |a: &str| Event::Performs { who: who.clone(), action: a.into() };
                    let a = past(p)?;
                    Some(match p.attempt(|p| { p.word("or")?; past(p) }) {
                        Some(b) => Event::Or(vec![did(a), did(b)]),
                        None => did(a),
                    })
                },
            )?;
            p.words("this turn")?;
            Some(Condition::DidThisTurn(Box::new(e)))
        },
        // "As long as you've put one or more +1/+1 counters on ~ this turn"
        // (Beast, Erudite Aerialist; Sigardian Paladin): the perfect of "if
        // you put a counter on a creature this turn", the same event
        // ([put-counters-this-turn]).
        |p| {
            p.one_of(&["you've", "you have"])?;
            p.word("put")?;
            let (n, kind) = counters_phrase(p)?;
            p.word("on")?;
            let on = objects(p)?;
            p.words("this turn")?;
            Some(Condition::DidThisTurn(Box::new(Event::CountersPut { by: Some(Actor::Player(Player::You)), counters: Event::counters(n, kind), on })))
        },
        // "if you've played a land this turn" (Rock Jockey): "you played a
        // land this turn" with the tense that says nothing more.
        |p| {
            p.words("you've played a land this turn")?;
            Some(Condition::DidThisTurn(Box::new(Event::PlaysLand { who: Player::You, what: a_land() })))
        },
        // "you gained life this turn", "an opponent searched their library
        // this turn".
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            let e = alt!(p;
                |p| p.words("gained life").map(|_| Event::GainsLife(who.clone())),
                |p| p.words("lost life").map(|_| Event::LosesLife(who.clone())),
                // "an opponent was dealt damage this turn", "… has been
                // dealt noncombat damage this turn" ([dealt-damage-player]).
                |p| {
                    p.one_of(&["was dealt", "were dealt", "has been dealt", "have been dealt"])?;
                    let damage = super::triggers::damage_kind(p)?;
                    // "an opponent was dealt combat damage by a legendary
                    // creature this turn" (Blitzball): the creature dealt
                    // it, the event a combat damage trigger reads
                    // ([dealt-combat-damage-by]).
                    if damage == DamageKind::Combat {
                        if let Some(by) = p.attempt(|p| { p.word("by")?; objects(p) }) {
                            return Some(match who {
                                Player::APlayer => Event::DealsCombatDamageToPlayer(by),
                                _ => Event::DealsCombatDamageTo { what: by, to: Recipient::Player(who.clone()) },
                            });
                        }
                    }
                    Some(Event::PlayerDealtDamage { who: who.clone(), damage })
                },
                // "If you played a land this turn, add {B} instead" (River
                // of Tears).
                |p| p.words("played a land").map(|_| Event::PlaysLand { who: who.clone(), what: a_land() }),
                // "if you put a counter on a creature this turn".
                |p| {
                    p.word("put")?;
                    let (n, kind) = counters_phrase(p)?;
                    p.word("on")?;
                    let on = objects(p)?;
                    Some(Event::CountersPut { by: Some(Actor::Player(who.clone())), counters: Event::counters(n, kind), on })
                },
                |p| {
                    p.word("searched")?;
                    let w = whose(p)?;
                    p.word("library")?;
                    Some(Event::Searches { who: who.clone(), zone: Zone::Library(w) })
                },
            )?;
            // "if an opponent lost life last turn" ([did-last-turn]): only
            // the life and damage events, whose past the renderer says.
            let life = matches!(e, Event::GainsLife(_) | Event::LosesLife(_) | Event::PlayerDealtDamage { .. });
            if life && p.attempt(|p| p.words("last turn")).is_some() {
                return Some(Condition::DidLastTurn(Box::new(e)));
            }
            p.words("this turn")?;
            Some(Condition::DidThisTurn(Box::new(e)))
        },
        // Hellbent: "you have no cards in hand" is at most zero, and so is
        // "if that player has no cards in hand" (Ghirapur Orrery), "unless a
        // player has no cards in hand" (Lupine Prototype), hellbent's test of
        // another player ([no-cards-in-hand]).
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.one_of(&["have", "has"])?;
            p.words("no cards in hand")?;
            Some(Condition::PlayerHas { who, op: Op::Le, n: 0, what: Holding::CardsInHand })
        },        // "an opponent has 10 or less life": "you have" reads as its own.
        // "if you have exactly thirteen cards in your hand"
        // (Triskaidekaphile) ([has-exactly]).
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.one_of(&["have", "has"])?;
            p.word("exactly")?;
            let n = number(p)?;
            let what = holding(p)?;
            Some(Condition::PlayerHas { who, op: Op::Eq, n, what })
        },
        // "as long as you have six or more unspent mana" (Ozai, the Phoenix
        // King): the amount in your pool ([unspent-mana-becomes]).
        |p| {
            p.words("you have")?;
            let n = number(p)?;
            p.words("or more")?;
            let unspent = super::amounts::unspent_mana_noun(p)?;
            Some(Condition::AmountIs { n: unspent, op: Op::Ge, value: Amount::N(n) })
        },
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.one_of(&["have", "has"])?;
            let n = number(p)?;
            p.one_of(&["or less", "or fewer"])?;
            let what = holding(p)?;
            Some(Condition::PlayerHas { who, op: Op::Le, n, what })
        },
        // "if you have fewer than seven cards in hand".
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.one_of(&["have", "has"])?;
            p.words("fewer than")?;
            let n = number(p)?;
            let what = holding(p)?;
            Some(Condition::PlayerHas { who, op: Op::Lt, n, what })
        },
        // "an opponent has more life than you", "you have more cards in hand
        // than each opponent" (Akuta, Born of Ash) ([has-more]).
        |p| {
            let who = alt!(p;
                |p| p.words("you have").map(|_| Player::You),
                |p| { let w = alt!(p; that_player_or_controller, player_simple, |p| p.words("that opponent").map(|_| Player::That))?; p.word("has")?; Some(w) },
            )?;
            p.word("more")?;
            let what = holding(p)?;
            p.word("than")?;
            // "than each opponent": more than every one of them.
            let than = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You),
                |p| p.words("each opponent").map(|_| Player::EachOpponent),
                |p| p.words("another of your opponents").map(|_| Player::AnotherOpponentThan(Box::new(who.clone()))))?;
            Some(Condition::HasMore { who, what, than })
        },
        // "if no opponent has more life than that player" (Guild Artisan):
        // not even one opponent has more ([no-opponent-has-more]).
        |p| {
            p.words("no opponent has more")?;
            let what = holding(p)?;
            p.word("than")?;
            let than = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?;
            Some(Condition::Not(Box::new(Condition::HasMore { who: Player::AnOpponent, what, than })))
        },
        // "while you have the most life or are tied for most life"
        // (Preacher of the Schism) ([most-life]).
        |p| {
            p.words("you have the most life")?;
            let or_tied = p.attempt(|p| p.words("or are tied for most life")).is_some();
            Some(Condition::HasMost { who: Player::You, what: Holding::Life, or_tied })
        },
        |p| { p.words("no mana was spent to cast")?; objects(p).map(Condition::NoManaSpentToCast) },
        // "mana from a Treasure was spent to cast it", "… to activate this
        // ability", "… to cast it or activate it".
        |p| {
            p.words("mana from")?;
            let from = objects(p)?;
            p.words("was spent to")?;
            let on = alt!(p;
                |p| p.words("activate this ability").map(|_| SpentFor::ThisAbility),
                |p| {
                    p.word("cast")?;
                    let x = objects(p)?;
                    match p.attempt(|p| { p.words("or activate")?; objects(p) }) {
                        Some(_) => Some(SpentFor::CastOrActivate(x)),
                        None => Some(SpentFor::Cast(x)),
                    }
                },
            )?;
            Some(Condition::ManaFromSpent { from, on })
        },
        // "When this creature enters, if it was bargained, …" (Troublemaker
        // Ouphe): the card's spell, as "it was kicked" is ([bargained]).
        // "This spell costs {2} less to cast if it's bargained" (Hamlet
        // Glutton): the intention to pay is declared before the cost is
        // worked out (CR 601.2b, 601.2f), so it is the same fact.
        |p| p.one_of(&["this spell was bargained", "~ was bargained", "it was bargained", "it's bargained"]).map(|_| Condition::WasBargained),
        // [evidence-collected]
        |p| p.words("evidence was collected").map(|_| Condition::EvidenceCollected),
        // "if there are no charge counters on this Vehicle".
        |p| {
            p.words("there are no")?;
            let kind = p.attempt(counter_kind);
            p.words("counters on")?;
            let what = objects(p)?;
            Some(Condition::Not(Box::new(Condition::HasCounter { what, kind })))
        },
        // "If a creature card was exiled this way".
        |p| {
            let what = objects(p)?;
            if !matches!(what.quant, Quant::One | Quant::Another | Quant::AtLeast(_) | Quant::N(_)) { return None; }
            p.one_of(&["is", "was", "are", "were"])?;
            let how = alt!(p;
                super::objects::marked,
                // "If an Equipment is put onto the battlefield this way".
                |p| p.words("put onto the battlefield").map(|_| Marked::PutOntoBattlefield),
            )?;
            p.words("this way")?;
            Some(Condition::DoneThisWay { what, how })
        },
        // "an opponent lost 2 or more life this turn", "an opponent was dealt
        // 7 or more damage this turn".
        |p| {
            let who = super::amounts::life_subject(p)?;
            let n = alt!(p;
                |p| p.word("lost").map(|_| Amount::LifeLostThisTurn(who.clone())),
                // "if you've gained 3 or more life this turn".
                |p| p.word("gained").map(|_| Amount::LifeGainedThisTurn(who.clone())),
                |p| p.words("was dealt").map(|_| Amount::DamageDealtThisTurn(who.clone())),
            )?;
            let value = amount(p)?;
            let op = alt!(p;
                |p| p.words("or more").map(|_| Op::Ge),
                |p| p.words("or less").map(|_| Op::Le),
            )?;
            let unit = if matches!(n, Amount::DamageDealtThisTurn(_)) { "damage" } else { "life" };
            p.word(unit)?;
            p.words("this turn")?;
            Some(Condition::AmountIs { n, op, value })
        },
        // "If it's a land card, you may put it onto the battlefield. If you
        // don't put the card onto the battlefield, put it into your hand":
        // the put this ability offered didn't happen, whether the "if"
        // before failed or the option was declined.
        |p| {
            // "If you didn't put a card into your hand this way" (Adventure
            // Awaits): the same, said in the past with its "this way".
            let past = p.one_of(&["you don't put", "you didn't put"])? == "you didn't put";
            let what = objects(p)?;
            let to = put_to(p)?.zone();
            if past {
                p.words("this way")?;
            } else {
                p.attempt(|p| p.words("this way"));
            }
            Some(Condition::Not(Box::new(Condition::ThisWay(Box::new(Event::Puts { who: Player::You, what, to })))))
        },
        // "Sacrifice a creature. If you can't, sacrifice this artifact": the
        // instruction before could not be done ([if-cant]). The bare verb
        // only: "if you can't cast spells" is not this.
        |p| {
            // "If the player can't" (Woebringer Demon): the player named
            // before, as "that player" ([that-player]).
            let who = alt!(p;
                |p| p.word("you").map(|_| Player::You),
                |p| p.words("the player").map(|_| Player::That),
                player_simple,
            )?;
            p.word("can't")?;
            matches!(p.peek(), Some(Tok::Comma)).then_some(Condition::Cant(who))
        },
        // "You may cast it without paying its mana cost. If you don't cast
        // it, put it into your hand": the cast this ability offered didn't
        // happen ([didnt-put]).
        |p| {
            p.words("you don't cast")?;
            let what = objects(p)?;
            p.attempt(|p| p.words("this way"));
            Some(Condition::Not(Box::new(Condition::ThisWay(Box::new(Event::Casts { who: Player::You, what })))))
        },
        // "draw a card if you control …. If you don't draw a card this way"
        // (Trade Route Envoy): the draw didn't happen ([didnt-put]).
        |p| {
            p.words("you don't draw a card this way")?;
            Some(Condition::Not(Box::new(Condition::ThisWay(Box::new(Event::Draws(Player::You))))))
        },
        // "you didn't create a token this way": the event, not done.
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.word("didn't")?;
            let verb = player_verb(p, &who)?;
            let what = objects(p)?;
            p.words("this way")?;
            Some(Condition::Not(Box::new(Condition::ThisWay(Box::new(verb(what))))))
        },
        // "you've cast another spell named ~ this game".
        |p| {
            p.word("you've")?;
            p.word("cast")?;
            let what = objects(p)?;
            p.words("this game")?;
            Some(Condition::DidThisGame(Box::new(casts(Player::You, what))))
        },
        // "if the two spells have the same mana value" (Powerbalance): the
        // card cast and the spell the trigger saw.
        |p| {
            p.words("the two spells have the same mana value")?;
            Some(two_spells_same_mana_value())
        },
        // "if none of those creatures attacked you" (Firemane Commando): not
        // one of the creatures the trigger saw attacks you.
        |p| {
            p.words("none of")?;
            let those = objects(p)?;
            if those.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
            p.words("attacked you")?;
            Some(none_attacked_you(those))
        },
        // "an opponent protects it" (Portent Tracker, CR 310.9).
        |p| {
            let who = player_simple(p)?;
            p.verb("protect")?;
            let what = objects(p)?;
            Some(Condition::Protects { who, what })
        },
        // "you've cycled a card named ~ four or more times this game" (Yidaro).
        |p| {
            p.words("you've cycled")?;
            let what = objects(p)?;
            let value = number(p)?;
            p.words("or more times this game")?;
            let n = Amount::TimesThisGame(Box::new(Event::Cycles { who: Player::You, what: Some(what) }));
            Some(Condition::AmountIs { n, op: Op::Ge, value: Amount::N(value) })
        },
        // "you control an Urza's Mine and an Urza's Power-Plant": one test per object.
        |p| {
            p.words("you control")?;
            let mut v = vec![objects(p)?];
            while let Some(o) = p.attempt(|p| { p.word("and")?; if !matches!(p.peek_word(), Some("a" | "an")) { return None; } objects(p) }) {
                v.push(o);
            }
            // "and an opponent controls …" starts a second condition instead.
            let players = v.iter().any(|o| matches!(o.filter.kind, Some(Noun::Player | Noun::Opponent)));
            let ends = matches!(p.peek(), Some(Tok::Comma | Tok::Period));
            (v.len() > 1 && !players && ends).then(|| Condition::And(v.into_iter().map(Condition::YouControl).collect()))
        },
        |p| p.words("you're the starting player").map(|_| Condition::YouAreStartingPlayer),
        |p| p.words("the gift was promised").map(|_| Condition::GiftPromised),
        |p| p.words("both targets are still legal as this ability resolves").map(|_| Condition::TargetsStillLegal),
        |p| { p.words("you cast this spell during")?; step(p).map(Condition::CastDuring) },
        // "an opponent has cast a blue or black spell this turn", "you haven't
        // cast a spell this turn", "an opponent cast three or more spells this turn".
        |p| {
            // "you've cast another spell this turn", "you didn't cast a
            // spell this turn".
            let (who, not) = alt!(p;
                |p| p.word("you've").map(|_| (Player::You, Some(false))),
                |p| {
                    let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
                    let not = p.attempt(|p| p.one_of(&["has", "have", "haven't", "hasn't", "didn't"])).map(|w| w.ends_with("n't"));
                    Some((who, not))
                },
            )?;
            let not = not.unwrap_or(false);
            // "if you cycled two or more cards this turn".
            let cycled = p.one_of(&["cast", "cycled"])? == "cycled";
            // "if you've cast both a creature spell and a noncreature spell
            // this turn" (Eshki Dragonclaw): each cast this turn ([cast-both]).
            if !cycled && !not {
                if let Some((a, b)) = p.attempt(|p| {
                    p.word("both")?;
                    let a = objects(p)?;
                    p.word("and")?;
                    let b = objects(p)?;
                    p.words("this turn")?;
                    Some((a, b))
                }) {
                    let did = |what| Condition::DidThisTurn(Box::new(casts(who.clone(), what)));
                    return Some(Condition::And(vec![did(a), did(b)]));
                }
            }
            let what = objects(p)?;
            p.words("this turn")?;
            let e = if cycled { Event::Cycles { who, what: Some(what) } } else { casts(who, what) };
            let c = Condition::DidThisTurn(Box::new(e));
            Some(if not { Condition::Not(Box::new(c)) } else { c })
        },
        // "you've drawn two or more cards this turn".
        |p| {
            p.words("you've drawn")?;
            let value = number(p)?;
            p.words("or more cards this turn")?;
            Some(Condition::AmountIs { n: Amount::CardsDrawnThisTurn(Player::You), op: Op::Ge, value: Amount::N(value) })
        },
        |p| { p.words("you control no")?; objects(p).map(Condition::YouDontControl) },
        |p| { let who = player_simple(p)?; p.words("controls no")?; let o = objects(p)?; Some(Condition::ControlsNone(who, o)) },
        |p| {
            let w = whose(p)?;
            p.words("library has no cards in it")?;
            let cards = Objects { quant: Quant::Plural, filter: Filter { kind: Some(Noun::Card), posts: vec![Post::In(Zone::Library(w))], ..Filter::default() } };
            Some(Condition::AmountIs { n: Amount::CountOf(Box::new(cards)), op: Op::Eq, value: Amount::N(0) })
        },
        |p| { let e = event(p)?; p.words("this way")?; Some(Condition::ThisWay(Box::new(e))) },
        |p| {
            p.words("you attacked with")?;
            let what = objects(p)?;
            if p.attempt(|p| p.words("this combat")).is_some() {
                return Some(Condition::AttackedWithThisCombat(what));
            }
            p.words("this turn")?;
            Some(Condition::AttackedWithThisTurn(what))
        },
        // "there are four or more card types among cards in your graveyard".
        |p| {
            p.words("there are")?;
            let value = number(p)?;
            p.words("or more card types among")?;
            let among = objects(p)?;
            Some(Condition::AmountIs { n: Amount::NumberOfCardTypes(Box::new(among)), op: Op::Ge, value: Amount::N(value) })
        },
        // "if there are five colors among permanents you control" (Puca's
        // Eye, Happily Ever After): the colors those permanents have between
        // them number that many ([colors-among]).
        |p| {
            p.words("there are")?;
            let value = number(p)?;
            p.words("colors among")?;
            let among = objects(p)?;
            let n = Amount::NumberOfColors(Box::new(Palette::ColorsOf(Box::new(among))));
            Some(Condition::AmountIs { n, op: Op::Eq, value: Amount::N(value) })
        },
        // "there are five or more mana values among cards in your graveyard"
        // (Gimbal, Gremlin Prodigy's kin): that many distinct mana values
        // ([different-values-among]).
        |p| {
            p.words("there are")?;
            let value = number(p)?;
            p.words("or more mana values among")?;
            let among = objects(p)?;
            let n = Amount::DifferentValuesAmong { stat: Stat::ManaValue, among: Box::new(among) };
            Some(Condition::AmountIs { n, op: Op::Ge, value: Amount::N(value) })
        },
        // [different-names-among]: "there are nine or more lands with
        // different names among the basic, Sphere, and Locus lands you
        // control" (Monument to Perfection), the noun the type every
        // alternative of the set names.
        |p| {
            p.words("there are")?;
            let value = number(p)?;
            p.words("or more")?;
            let noun = match p.peek()? { Tok::Word(w) => w.clone(), _ => return None };
            p.bump();
            p.words("with different names among the")?;
            // Every such land, not lands said before.
            let among = Objects { quant: Quant::Plural, filter: super::objects::filter(p)? };
            let typed = !among.filter.alts.is_empty()
                && among.filter.alts.iter().all(|a| matches!(a.last(), Some(Adj::Type(t)) if format!("{t}s") == noun));
            typed.then_some(())?;
            Some(Condition::AmountIs { n: Amount::DifferentNamesAmong(Box::new(among)), op: Op::Ge, value: Amount::N(value) })
        },
        // "X is 10 or more", "its power is greater than each other creature's power".
        |p| {
            let n = measure(p)?;
            let past = p.one_of(&["is", "was"])? == "was";
            let (op, value) = comparison(p)?;
            let c = Condition::AmountIs { n, op, value };
            // "if its mana value was 2 or less": as it was when the event
            // happened, as "if it was a creature" is.
            Some(if past { Condition::Past(Box::new(c)) } else { c })
        },
        |p| p.words("you're not the starting player").map(|_| Condition::Not(Box::new(Condition::YouAreStartingPlayer))),
        |p| {
            p.word("you")?;
            p.word("created")?;
            let what = objects(p)?;
            p.words("this turn")?;
            Some(Condition::DidThisTurn(Box::new(Event::Creates { by: Actor::Player(Player::You), what, under: None })))
        },
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.one_of(&["have", "has"])?;
            let n = number(p)?;
            p.words("or more")?;
            let what = holding(p)?;
            Some(Condition::PlayerHas { who, op: Op::Ge, n, what })
        },
        |p| {
            let who = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?;
            p.one_of(&["controls", "control"])?;
            p.word("more")?;
            let what = filter(p)?;
            p.word("than")?;
            let than = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?;
            Some(Condition::ControlsMore { who, what, than })
        },
        |p| { let who = player_simple(p)?; p.one_of(&["controls", "control"])?; let o = objects(p)?; Some(Condition::PlayerControls(who, o)) },
        // "as long as any player controls a black permanent" (Knight of
        // Grace): some player does, as "a player" ([any-player-controls]).
        |p| { p.words("any player controls")?; let o = objects(p)?; Some(Condition::PlayerControls(Player::APlayer, o)) },
        |p| { p.words("you cast it from")?; zone(p).map(|zone| Condition::YouCastItFrom { what: antecedent(), zone }) },
        // "if you cast them" (Ran and Shaw): a card named in the plural
        // ([plural-self-name]).
        |p| p.one_of(&["you cast it", "you cast them"]).map(|_| Condition::YouCastIt(antecedent())),
        // The werewolf conditions are casts last turn ([did-last-turn]): "no
        // spells were cast" is no player cast a spell, and "a player cast
        // two or more spells" is one player who did.
        |p| p.words("no spells were cast last turn").map(|_| Condition::Not(Box::new(spells_cast_last_turn(Quant::One)))),
        |p| p.words("a player cast two or more spells last turn").map(|_| spells_cast_last_turn(Quant::AtLeast(Amount::N(2)))),
        // "unless you control five or more differently named lands" (Field
        // of the Dead's kin): that many lands with different names
        // ([differently-named-control]).
        |p| {
            p.words("you control")?;
            let n = number(p)?;
            p.words("or more differently named")?;
            let filter = super::objects::filter(p)?;
            if filter.alts.is_empty() || !filter.posts.is_empty() {
                return None;
            }
            let mut filter = filter;
            filter.posts.push(Post::DifferentNames);
            Some(Condition::YouControl(Objects { quant: Quant::AtLeast(Amount::N(n)), filter }))
        },
        |p| { p.words("you control")?; objects(p).map(Condition::YouControl) },
        |p| { p.words("you don't control")?; objects(p).map(Condition::YouDontControl) },
        |p| { p.words("an opponent controls")?; objects(p).map(|o| Condition::Opponent(Box::new(Condition::YouControl(o)))) },
        |p| p.words("it's your turn").map(|_| Condition::ItsYourTurn),
        |p| p.words("you've been attacked this step").map(|_| Condition::YouWereAttackedThisStep),
        |p| {
            p.words("it's the first combat phase of")?;
            let your_turn = p.one_of(&["the turn", "your turn"])? == "your turn";
            Some(Condition::FirstCombatPhase { your_turn })
        },
        |p| p.words("it's not your turn").map(|_| Condition::NotYourTurn),
        // "if it isn't that player's turn" (Tataru Taru), "if it's not their
        // turn": not the turn of the player the trigger names.
        |p| {
            p.one_of(&["it's not", "it isn't"])?;
            p.one_of(&["their", "that player 's"])?;
            p.word("turn")?;
            Some(Condition::Not(Box::new(Condition::TheirTurn)))
        },
        |p| p.words("it's an opponent 's turn").map(|_| Condition::OpponentsTurn),
        |p| {
            p.words("you have at least")?;
            let n = number(p)?;
            p.words("life more than your starting life total")?;
            let value = Amount::Plus(Box::new(Amount::StartingLifeTotal(Player::You)), n);
            Some(Condition::AmountIs { n: Amount::LifeTotal(Player::You), op: Op::Ge, value })
        },
        // "your life total is at least 10 greater than your starting life
        // total" (Elenda, Saint of Dusk): the same comparison
        // ([starting-life]).
        |p| {
            p.words("your life total is at least")?;
            let n = number(p)?;
            p.words("greater than your starting life total")?;
            let value = Amount::Plus(Box::new(Amount::StartingLifeTotal(Player::You)), n);
            Some(Condition::AmountIs { n: Amount::LifeTotal(Player::You), op: Op::Ge, value })
        },
        // "Companion — Your starting deck contains at least twenty cards more
        // than the minimum deck size" (Yorion, Sky Nomad).
        |p| {
            p.words("your starting deck contains at least")?;
            let n = number(p)?;
            p.words("cards more than the minimum deck size")?;
            let cards = Objects {
                quant: Quant::Plural,
                filter: Filter { kind: Some(Noun::Card), posts: vec![Post::In(Zone::StartingDeck(Player::You))], ..Filter::default() },
            };
            let value = Amount::Plus(Box::new(Amount::MinimumDeckSize), n);
            Some(Condition::AmountIs { n: Amount::CountOf(Box::new(cards)), op: Op::Ge, value })
        },
        // "When ~ enters, if he was kicked" (Josu Vess): the card, as "it".
        |p| { p.one_of(&["this spell was kicked", "~ was kicked", "it was kicked", "he was kicked", "she was kicked"]).map(|_| Condition::WasKicked) },
        // "Then if it wasn't kicked, discard three cards" (Sphinx of Lost
        // Truths): the same card's kicker, negated ([was-not-past]).
        |p| p.words("it wasn't kicked").map(|_| Condition::Not(Box::new(Condition::WasKicked))),
        // "If this creature was kicked, it enters with …": "this <any
        // descriptor>" is the card, as "this spell" is.
        |p| {
            p.word("this")?;
            let w = p.peek_word().filter(|w| crate::vocab::is_self_descriptor(w))?.to_string();
            p.word(&w)?;
            p.words("was kicked").map(|_| Condition::WasKicked)
        },
        |p| p.words("you attacked this turn").map(|_| Condition::YouAttackedThisTurn),
        // "No card in your starting deck has more than one of the same mana
        // symbol in its mana cost" (Jegantha, the Wellspring): there are no
        // such cards, as "there are no Zombies" reads ([repeated-mana-symbol]).
        |p| {
            p.word("no")?;
            let mut filter = filter(p)?;
            p.words("has more than one of the same mana symbol in its mana cost")?;
            filter.posts.push(Post::RepeatedManaSymbol);
            let n_of = Amount::CountOf(Box::new(Objects { quant: Quant::Plural, filter }));
            Some(Condition::AmountIs { n: n_of, op: Op::Eq, value: Amount::N(0) })
        },
        // "if no creatures are on the battlefield" (Pestilence): "there are
        // no creatures on the battlefield" ([no-x-on-battlefield]).
        |p| {
            p.word("no")?;
            let mut filter = filter(p)?;
            p.one_of(&["are on the battlefield", "is on the battlefield"])?;
            if filter.posts.iter().any(|q| matches!(q, Post::In(_))) { return None; }
            filter.posts.push(Post::In(Zone::Battlefield));
            let n_of = Amount::CountOf(Box::new(Objects { quant: Quant::Plural, filter }));
            Some(Condition::AmountIs { n: n_of, op: Op::Eq, value: Amount::N(0) })
        },
        // "if there are no Zombies on the battlefield": none of them, the
        // count "there are N or more" reads, at zero.
        |p| {
            p.words("there are no")?;
            let filter = filter(p)?;
            if !filter.posts.contains(&Post::In(Zone::Battlefield)) { return None; }
            let n_of = Amount::CountOf(Box::new(Objects { quant: Quant::Plural, filter }));
            Some(Condition::AmountIs { n: n_of, op: Op::Eq, value: Amount::N(0) })
        },
        |p| {
            p.words("there are")?;
            let n = number(p)?;
            p.words("or more")?;
            let filter = filter(p)?;
            let n_of = Amount::CountOf(Box::new(Objects { quant: Quant::Plural, filter }));
            Some(Condition::AmountIs { n: n_of, op: Op::Ge, value: Amount::N(n) })
        },
        // One subject, read once, for every predicate that follows one.
        |p| {
            let what = objects(p)?;
            alt!(p;
                |p| { p.one_of(&["remain exiled", "remains exiled"])?; Some(Condition::In { what: what.clone(), zone: Zone::Exile }) },
                |p| { p.one_of(&["remain on the battlefield", "remains on the battlefield"])?; Some(Condition::In { what: what.clone(), zone: Zone::Battlefield }) },
                // "for as long as this artifact remains tapped": tapped now, as
                // "remains exiled" is in exile now ([remains-tapped]).
                |p| {
                    p.one_of(&["remain tapped", "remains tapped"])?;
                    let filter = Filter { alts: vec![vec![Adj::State(State::Tapped)]], ..Filter::default() };
                    Some(Condition::Is { what: what.clone(), filter })
                },
                |p| { p.one_of(&["is attached to", "are attached to"])?; let to = objects(p)?; Some(Condition::AttachedTo { what: what.clone(), to }) },
                |p| p.words("died this turn").map(|_| Condition::DidThisTurn(Box::new(Event::Dies(what.clone())))),
                // "as long as it hasn't dealt damage yet" (Karakyk Guardian),
                // "… they haven't dealt combat damage yet" (Ruric Thar): no
                // such damage since it became this object, which is all of
                // its game (CR 400.7) ([not-dealt-damage-yet]).
                |p| {
                    p.one_of(&["hasn't", "haven't"])?;
                    p.word("dealt")?;
                    let combat = p.attempt(|p| p.word("combat")).is_some();
                    p.words("damage yet")?;
                    let e = if combat { Event::DealsCombatDamage(what.clone()) } else { Event::DealsDamage(what.clone()) };
                    Some(Condition::Not(Box::new(Condition::DidThisGame(Box::new(e)))))
                },
                // "if an Assassin crewed it this turn" (Adrestia): a crew
                // event this turn, the crewer described as it was tapped
                // ([crewed-it]).
                |p| {
                    let saddle = p.one_of(&["crewed", "saddled"])? == "saddled";
                    let vehicle = objects(p)?;
                    p.words("this turn")?;
                    Some(Condition::DidThisTurn(Box::new(Event::Crews { by: what.clone(), what: vehicle, saddle })))
                },
                // "a creature died under your control this turn": one you
                // controlled as it died.
                // "a creature died under an opponent's control this turn"
                // (Sidequest: Hunt the Mark): one an opponent controlled.
                |p| {
                    p.words("died under")?;
                    let who = alt!(p;
                        |p| p.word("your").map(|_| Player::You),
                        |p| { p.words("an opponent")?; p.tok(&Tok::Possessive)?; Some(Player::AnOpponent) },
                    )?;
                    p.words("control this turn")?;
                    let mut x = what.clone();
                    x.filter.posts.push(Post::Controller(who));
                    Some(Condition::DidThisTurn(Box::new(Event::Dies(x))))
                },
                |p| {
                    let not = p.one_of(&["was", "wasn't"])? == "wasn't";
                    p.words("cast this way")?;
                    let c = Condition::ThisWay(Box::new(Event::WasCast(what.clone())));
                    Some(if not { Condition::Not(Box::new(c)) } else { c })
                },
                // "If it shares a creature type with this creature" (Kinship),
                // "if it shares a card type with the exiled card": the
                // `SharesType` post as a test of the object ([shares-type-if]).
                |p| {
                    p.one_of(&["shares a", "share a", "shares at least one", "share at least one"])?;
                    let card_type = p.peek_word().filter(|w| *w == "card" || vocab().card_types.contains(*w))?.to_string();
                    p.bump();
                    p.word("type")?;
                    p.word("with")?;
                    let with = Some(Box::new(objects(p)?));
                    Some(Condition::Is { what: what.clone(), filter: Filter { posts: vec![Post::SharesType { card_type, with }], ..Filter::default() } })
                },
                // "it wasn't put onto the battlefield with this ability".
                |p| {
                    let past = matches!(p.one_of(&["wasn't", "isn't", "weren't", "aren't"])?, "wasn't" | "weren't");
                    let q = post(p)?;
                    let c = Condition::Not(Box::new(Condition::Is { what: what.clone(), filter: Filter { posts: vec![q], ..Filter::default() } }));
                    Some(if past { Condition::Past(Box::new(c)) } else { c })
                },
                // "If it doesn't have suspend, it gains suspend" (Suspend),
                // "If that creature has toxic": a keyword the object has now
                // ([has-keyword]). Only a keyword: "has the chosen name" and
                // "has a +1/+1 counter on it" are other tests.
                |p| {
                    let not = p.one_of(&["has", "have", "doesn't have", "don't have"])?.contains('\'');
                    let k = keyword_name(p)?;
                    let q = if not { Post::WithoutKeyword(k) } else { Post::WithKeyword(k) };
                    Some(Condition::Is { what: what.clone(), filter: Filter { posts: vec![q], ..Filter::default() } })
                },
                // "if this creature isn't prepared". Not an adjective
                // elsewhere: Codie's "prepared spell" is no permanent's state.
                |p| {
                    let not = p.one_of(&["is", "isn't"])? == "isn't";
                    p.word("prepared")?;
                    let f = Filter { alts: vec![vec![Adj::State(State::Prepared)]], ..Filter::default() };
                    let c = Condition::Is { what: what.clone(), filter: f };
                    Some(if not { Condition::Not(Box::new(c)) } else { c })
                },
                // [is-chosen-type]: "if … the revealed card is the chosen
                // type" (Celestial Reunion): of the creature type chosen.
                |p| {
                    p.words("is the chosen type")?;
                    Some(Condition::Is { what: what.clone(), filter: Filter { posts: vec![Post::OfChosenType], ..Filter::default() } })
                },
                // "if this land isn't a creature": the present test, negated.
                // "if it wasn't a Demon" (Infernal Vessel), "if it wasn't
                // blocking": the test as it was, as "if it was a creature"
                // reads ([was-not-past]).
                |p| {
                    let past = matches!(p.one_of(&["isn't", "aren't", "wasn't", "weren't"])?, "wasn't" | "weren't");
                    p.attempt(|p| p.one_of(&["a", "an"]));
                    let f = filter(p)?;
                    // "if this creature wasn't kicked" (Skizzik): the card's
                    // own kicker, which `WasKicked` already is ([this-was-kicked]).
                    let kicked = Filter { alts: vec![vec![Adj::State(State::Kicked)]], ..Filter::default() };
                    if past && what.quant == Quant::SelfRef && what.filter == Filter::default() && f == kicked {
                        return Some(Condition::Not(Box::new(Condition::WasKicked)));
                    }
                    let c = Condition::Not(Box::new(Condition::Is { what: what.clone(), filter: f }));
                    Some(if past { Condition::Past(Box::new(c)) } else { c })
                },
                // "two or more of those creatures are attacking you and/or
                // planeswalkers you control".
                |p| {
                    p.one_of(&["is attacking", "are attacking"])?;
                    let mut v = vec![recipient(p)?];
                    while let Some(r) = p.attempt(|p| { p.one_of(&["and/or", "or"])?; recipient(p) }) {
                        v.push(r);
                    }
                    Some(Condition::Is { what: what.clone(), filter: Filter { posts: vec![Post::AttackingAnyOf(v)], ..Filter::default() } })
                },
                // Eminence: "if ~ is in the command zone or on the
                // battlefield" (Edgar Markov), either zone
                // ([in-command-zone-or-battlefield]).
                |p| {
                    p.one_of(&["is", "are"])?;
                    p.words("in the command zone or on the battlefield")?;
                    Some(Condition::Or(vec![
                        Condition::In { what: what.clone(), zone: Zone::CommandZone },
                        Condition::In { what: what.clone(), zone: Zone::Battlefield },
                    ]))
                },
                |p| { p.one_of(&["is", "are"])?; p.one_of(&["on", "in"])?; let zone = zone(p)?; Some(Condition::In { what: what.clone(), zone }) },
                // "If it was dealt damage this turn, create a Clue token"
                // (Sold Out), "if this creature was dealt damage this turn"
                // (Wall of Resistance): the object post "that was dealt
                // damage this turn" already reads, said of the subject
                // ([was-dealt-damage-if]).
                |p| {
                    p.one_of(&["was", "were"])?;
                    p.word("dealt")?;
                    let combat = p.attempt(|p| p.word("combat")).is_some();
                    p.words("damage this turn")?;
                    let post = Post::WasDealtDamageThisTurn { by: None, combat };
                    let c = Condition::Is { what: what.clone(), filter: Filter { posts: vec![post], ..Filter::default() } };
                    // Sold Out's "it" is the exiled target, a new object in
                    // exile (CR 400.7) that was never dealt damage: the test
                    // is of it as it last existed (CR 608.2h), as "wasn't
                    // dealt damage" already reads. The card itself (Wall of
                    // Resistance) is still where it was: present tense.
                    Some(if what.quant == Quant::SelfRef { c } else { Condition::Past(Box::new(c)) })
                },
                // "if this card is exiled" (Senu): in exile ([is-exiled]).
                |p| {
                    p.one_of(&["is exiled", "are exiled"])?;
                    let exiled = Condition::In { what: what.clone(), zone: Zone::Exile };
                    if p.peek_word() != Some("with") { return Some(exiled); }
                    // Darigaaz Reincarnated's "if this card is exiled with an
                    // egg counter on it": in exile, and the counter on it
                    // ([exiled-with-counter]).
                    p.word("with")?;
                    p.one_of(&["a", "an"])?;
                    let kind = counter_kind(p)?;
                    p.words("counter on")?;
                    pronoun(p)?;
                    Some(Condition::And(vec![exiled, Condition::HasCounter { what: what.clone(), kind: Some(kind) }]))
                },
                // "this enchantment has seven or more quest counters on it",
                // "it has two or fewer oil counters on it" (Evolved
                // Spinoderm, Faithbound Judge: [fewer-counters-on]).
                // "if this creature has fewer than three +1/+1 counters on
                // it" (Runaway Steam-Kin), "has exactly four +1/+1 counters
                // on it" (Ayara's Oathsworn): the same count, below or at N.
                |p| {
                    p.one_of(&["has", "have"])?;
                    let (value, op) = alt!(p;
                        |p| { let n = number(p)?; p.word("or")?; let op = alt!(p; |p| p.word("more").map(|_| Op::Ge), |p| p.word("fewer").map(|_| Op::Le))?; Some((n, op)) },
                        |p| { p.words("fewer than")?; Some((number(p)?, Op::Lt)) },
                        |p| { p.word("exactly")?; Some((number(p)?, Op::Eq)) },
                    )?;
                    // "has three or more counters on it" (Warden of the
                    // Inner Sky): of every kind together, as the parity arm
                    // below counts them ([fewer-counters-on]).
                    let kind = p.attempt(counter_kind);
                    p.words("counters on it")?;
                    let counters = Objects { quant: Quant::Plural, filter: Filter { kind: Some(Noun::Counter(kind)), posts: vec![Post::On(Box::new(what.clone()))], ..Filter::default() } };
                    Some(Condition::AmountIs { n: Amount::CountOf(Box::new(counters)), op, value: Amount::N(value) })
                },
                // "unless it has an even number of counters on it", "if it
                // has an odd number of counters on it" (Sab-Sunen): counters
                // of every kind together ([amount-parity]).
                |p| {
                    p.one_of(&["has", "have"])?;
                    p.word("an")?;
                    let parity = alt!(p; |p| p.word("odd").map(|_| Parity::Odd), |p| p.word("even").map(|_| Parity::Even))?;
                    p.words("number of counters on")?;
                    p.one_of(&["it", "them"])?;
                    let counters = Objects { quant: Quant::Plural, filter: Filter { kind: Some(Noun::Counter(None)), posts: vec![Post::On(Box::new(what.clone()))], ..Filter::default() } };
                    Some(Condition::AmountParity { n: Amount::CountOf(Box::new(counters)), parity })
                },
                // "if this enchantment has no charge counters on it".
                // "When this creature dies, if it had no counters on it"
                // (Unstoppable Slasher): as it was when it left.
                |p| {
                    let past = p.one_of(&["has no", "have no", "had no"])? == "had no";
                    let kind = p.attempt(counter_kind);
                    p.words("counters on")?;
                    p.one_of(&["it", "them"])?;
                    let c = Condition::Not(Box::new(Condition::HasCounter { what: what.clone(), kind }));
                    Some(if past { Condition::Past(Box::new(c)) } else { c })
                },
                // "if it had counters on it": as it was when it left. "As
                // long as this creature has a counter on it" (Demon Wall):
                // one counter of any kind is the same ([has-a-counter]).
                |p| {
                    let past = p.one_of(&["has", "have", "had"])? == "had";
                    if !past {
                        p.attempt(|p| p.words("a counter on it"))
                            .map_or_else(|| p.words("counters on it"), Some)?;
                    } else {
                        p.words("counters on it")?;
                    }
                    let c = Condition::HasCounter { what: what.clone(), kind: None };
                    Some(if past { Condition::Past(Box::new(c)) } else { c })
                },
                // "if it had a -1/-1 counter on it", "if it had one or more
                // counters on it": as it was when it left.
                |p| {
                    p.word("had")?;
                    let kind = alt!(p;
                        |p| p.words("one or more counters on it").map(|_| None),
                        |p| p.words("a counter on it").map(|_| None),
                        |p| { p.word("a")?; let k = counter_kind(p)?; p.words("counter on it")?; Some(Some(k)) },
                    )?;
                    Some(Condition::Past(Box::new(Condition::HasCounter { what: what.clone(), kind })))
                },
                |p| {
                    let not = p.one_of(&["has", "doesn't have"])? != "has";
                    p.words("the same name as")?;
                    let mut as_any_of = vec![objects(p)?];
                    while let Some(o) = p.attempt(|p| { p.word("or")?; objects(p) }) {
                        as_any_of.push(o);
                    }
                    let c = Condition::SameName { what: what.clone(), as_any_of };
                    Some(if not { Condition::Not(Box::new(c)) } else { c })
                },
                // "if it has the least power or is tied for least power among
                // creatures on the battlefield" (Wretched Banquet): no other
                // has less ([tied-for-extreme]). Only with the tie said.
                |p| {
                    p.words("has the")?;
                    let end = p.one_of(&["greatest", "least"])?;
                    let stat = super::amounts::stat(p)?;
                    p.words("or is tied for")?;
                    p.word(end)?;
                    (super::amounts::stat(p)? == stat).then_some(())?;
                    p.word("among")?;
                    let among = Box::new(objects(p)?);
                    let (op, value) = if end == "greatest" {
                        (Op::Ge, Amount::Greatest { stat, among })
                    } else {
                        (Op::Le, Amount::Least { stat, among })
                    };
                    Some(Condition::AmountIs { n: super::amounts::stat_of(stat, what.clone()), op, value })
                },
                // "If that card has the chosen name" (Cursed Scroll): it is a
                // card with that name ([has-chosen-name]).
                |p| {
                    p.words("has the chosen name")?;
                    Some(Condition::Is { what: what.clone(), filter: Filter { posts: vec![Post::WithChosenName], ..Filter::default() } })
                },
                |p| { p.words("was cast from")?; let zone = zone(p)?; Some(Condition::CastFrom { what: what.clone(), zone }) },
                |p| { p.words("wasn't cast from")?; let zone = zone(p)?; Some(Condition::Not(Box::new(Condition::CastFrom { what: what.clone(), zone }))) },
                |p| p.words("wasn't cast").map(|_| Condition::Not(Box::new(Condition::WasCast(what.clone())))),
                // "When this creature enters, if it was cast, …" (Doomsday
                // Excruciator) ([was-cast]): the clause ends there; "was cast
                // from", "using", "this turn" say more and are their own.
                |p| {
                    p.words("was cast")?;
                    matches!(p.peek(), None | Some(Tok::Comma | Tok::Period)).then(|| Condition::WasCast(what.clone()))
                },
                |p| p.word("escaped").map(|_| Condition::Escaped(what.clone())),
                |p| p.words("wasn't cycled").map(|_| Condition::Not(Box::new(Condition::WasCycled(what.clone())))),
                // "if a Pirate and a Vehicle attacked this combat" (Fearless
                // Swashbuckler): each attacked, one object may be both
                // ([attacked-each]).
                |p| {
                    p.word("and")?;
                    let b = objects(p)?;
                    p.word("attacked")?;
                    let this_combat = p.one_of(&["this combat", "this turn"])? == "this combat";
                    Some(Condition::And(vec![
                        Condition::Attacked { what: what.clone(), this_combat },
                        Condition::Attacked { what: b, this_combat },
                    ]))
                },
                |p| {
                    p.words("attacked or blocked")?;
                    let this_combat = p.one_of(&["this combat", "this turn"])? == "this combat";
                    Some(Condition::AttackedOrBlocked { what: what.clone(), this_combat })
                },
                |p| {
                    p.word("attacked")?;
                    let this_combat = p.one_of(&["this combat", "this turn"])? == "this combat";
                    Some(Condition::Attacked { what: what.clone(), this_combat })
                },
                // "if this creature didn't attack this turn" (Air Nomad
                // Student, Aggression) ([didnt-attack]).
                |p| {
                    p.words("didn't attack")?;
                    let this_combat = p.one_of(&["this combat", "this turn"])? == "this combat";
                    Some(Condition::Not(Box::new(Condition::Attacked { what: what.clone(), this_combat })))
                },
                |p| { p.one_of(&["is", "are"])?; p.words("face down")?; Some(Condition::FaceDown(what.clone())) },
                // "a card is exiled with this land".
                |p| {
                    p.one_of(&["is", "are"])?;
                    p.words("exiled with")?;
                    // "if a card is exiled with it": the card itself (CR 607.2a).
                    let with = alt!(p; |p| p.word("it").map(|_| self_ref()), objects)?;
                    Some(Condition::Is { what: what.clone(), filter: Filter { posts: vec![Post::ExiledWith(Box::new(with))], ..Filter::default() } })
                },
                // "it entered from your library or was cast from your library",
                // "it entered under your control".
                |p| {
                    let entered = |p: &mut P| -> Option<Condition> {
                        p.word("entered")?;
                        alt!(p;
                            |p| { p.word("from")?; let z = zone(p)?; Some(Condition::Entered { what: what.clone(), from: Some(z), under: None }) },
                            |p| { p.word("under")?; let w = whose(p)?; p.word("control")?; Some(Condition::Entered { what: what.clone(), from: None, under: Some(w) }) },
                        )
                    };
                    let first = entered(p)?;
                    match p.attempt(|p| { p.words("or was cast from")?; zone(p) }) {
                        Some(z) => Some(Condition::Or(vec![first, Condition::CastFrom { what: what.clone(), zone: z }])),
                        None => Some(first),
                    }
                },
                // "~ has one or more loyalty counters on him".
                |p| {
                    p.one_of(&["has", "have"])?;
                    p.words("one or more")?;
                    let kind = counter_kind(p)?;
                    p.word("counters")?;
                    p.word("on")?;
                    pronoun(p)?;
                    Some(Condition::HasCounter { what: what.clone(), kind: Some(kind) })
                },
                // "it has mana value 2 or less".
                |p| { p.one_of(&["has", "have"])?; let cmp = compare(p)?; Some(Condition::Has { what: what.clone(), cmp }) },
                |p| { p.one_of(&["targets", "target"])?; let target = objects(p)?; Some(Condition::Targets { what: what.clone(), target }) },
                // "this land entered this turn", "two or more creatures
                // entered the battlefield under your control this turn".
                |p| {
                    p.word("entered")?;
                    let full = p.attempt(|p| p.words("the battlefield")).is_some();
                    let under = p.attempt(|p| { p.word("under")?; let w = whose(p)?; p.word("control")?; Some(w) });
                    if under.is_some() && !full { return None; }
                    p.words("this turn")?;
                    Some(Condition::DidThisTurn(Box::new(Event::Enters { what: what.clone(), under, state: None })))
                },
                // "if this creature didn't enter the battlefield this turn"
                // (Cactuar): the same, negated ([didnt-enter-this-turn]).
                |p| {
                    p.words("didn't enter")?;
                    p.attempt(|p| p.words("the battlefield"));
                    p.words("this turn")?;
                    let entered = Event::Enters { what: what.clone(), under: None, state: None };
                    Some(Condition::Not(Box::new(Condition::DidThisTurn(Box::new(entered)))))
                },
                // "a nonland permanent left the battlefield this turn".
                |p| {
                    p.words("left the battlefield this turn")?;
                    Some(Condition::DidThisTurn(Box::new(Event::Leaves { what: what.clone(), from: Zone::Battlefield })))
                },
                // "one or more cards were put into exile this turn".
                |p| {
                    p.one_of(&["was put into", "were put into"])?;
                    let to = zone(p)?;
                    let from = p.attempt(|p| { p.word("from")?; zone(p) }).unwrap_or(Zone::Anywhere);
                    p.words("this turn")?;
                    Some(Condition::DidThisTurn(Box::new(Event::PutInto { what: what.clone(), to, from })))
                },
                // "a card left your graveyard this turn".
                |p| {
                    p.word("left")?;
                    let from = zone(p)?;
                    if from == Zone::Battlefield { return None; }
                    p.words("this turn")?;
                    Some(Condition::DidThisTurn(Box::new(Event::Leaves { what: what.clone(), from })))
                },
                // "if a Dragon was beheld": by this spell's cost (CR 701.4b).
                |p| p.words("was beheld").map(|_| Condition::Beheld(what.clone())),
                // "a spell was warped this turn": cast for its warp cost (CR
                // 702.185c).
                |p| {
                    p.words("was warped this turn")?;
                    Some(Condition::DidThisTurn(Box::new(Event::CastUsing { what: what.clone(), keyword: "warp".into() })))
                },
                // "this spell was cast using teamwork": its teamwork cost was
                // declared as it was cast (CR 702.194b). "if they were cast
                // using web-slinging" (Spiders-Man): a card named in the
                // plural ([plural-self-name]).
                |p| {
                    p.one_of(&["was", "were"])?;
                    p.words("cast using")?;
                    let keyword = keyword_name(p)?;
                    Some(Condition::CastUsing { what: what.clone(), keyword })
                },
                // "a permanent left the battlefield under your control this turn".
                |p| {
                    p.words("left the battlefield under")?;
                    let who = whose(p)?;
                    p.words("control this turn")?;
                    Some(Condition::DidThisTurn(Box::new(Event::LeftUnderControlOf { what: what.clone(), who })))
                },
                |p| {
                    p.one_of(&["has", "have"])?;
                    p.word("a")?;
                    let kind = counter_kind(p)?;
                    p.words("counter on it")?;
                    Some(Condition::HasCounter { what: what.clone(), kind: Some(kind) })
                },
                |p| { p.words("have total")?; let cmp = compare(p)?; Some(Condition::Total { what: what.clone(), cmp }) },
                // "if enchanted creature is white and untapped": two
                // predicates of one object, both to hold. A filter reads
                // "white and untapped" as alternatives, as a list of kinds is.
                |p| {
                    p.word("is")?;
                    let plain = |g: &Vec<Adj>| !g.iter().any(super::objects::is_typed);
                    let a = group(p).filter(plain)?;
                    p.word("and")?;
                    let b = group(p).filter(plain)?;
                    let is = |g| Condition::Is { what: what.clone(), filter: Filter { alts: vec![g], ..Filter::default() } };
                    Some(Condition::And(vec![is(a), is(b)]))
                },
                // "if it was a creature": as it was when the event happened.
                // "if they were a creature" (Tom, Bert, and William): the
                // same of a card named in the plural ([plural-self-name]).
                |p| {
                    let past = matches!(p.one_of(&["is", "was", "are", "were"])?, "was" | "were");
                    p.attempt(|p| p.one_of(&["a", "an"]));
                    let f = filter(p)?;
                    let c = Condition::Is { what: what.clone(), filter: f };
                    Some(if past { Condition::Past(Box::new(c)) } else { c })
                },
            )
        },
        |p| { p.word("it's")?; p.one_of(&["on", "in"])?; let zone = zone(p)?; Some(Condition::In { what: antecedent(), zone }) },
        // "Whenever a time counter is removed from this card while it's
        // exiled" (Aeon Chronicler): in exile, as "this card is exiled"
        // reads ([is-exiled], [counters-removed]).
        |p| { p.words("it's exiled")?; Some(Condition::In { what: antecedent(), zone: Zone::Exile }) },
        // "if it's attacking one of your opponents" (Scriv's Contract): the
        // post "that's attacking …" of the object referred to.
        |p| {
            p.words("it's attacking")?;
            let pl = player_simple(p).or_else(|| p.word("you").map(|_| Player::You))?;
            Some(Condition::Is { what: antecedent(), filter: Filter { posts: vec![Post::AttackingPlayer(pl)], ..Filter::default() } })
        },
        |p| { p.word("it's")?; p.attempt(|p| p.one_of(&["a", "an"])); let f = filter(p)?; Some(Condition::Is { what: antecedent(), filter: f }) },
        // "If it's not a creature, it becomes …": the same as "it isn't".
        // "if they're not a token" (The Notary Hobbits): a card named in the
        // plural ([plural-self-name]).
        |p| { p.one_of(&["it's not", "they're not"])?; p.attempt(|p| p.one_of(&["a", "an"])); let f = filter(p)?; Some(Condition::Not(Box::new(Condition::Is { what: antecedent(), filter: f }))) },
    )
}

/// Some one player cast `quant` spells during the previous turn.
fn spells_cast_last_turn(quant: Quant) -> Condition {
    let spells = Objects {
        quant,
        filter: Filter {
            kind: Some(Noun::Spell),
            ..Filter::default()
        },
    };
    Condition::DidLastTurn(Box::new(Event::Casts {
        who: Player::APlayer,
        what: spells,
    }))
}

/// "the two spells have the same mana value" (Powerbalance): the card the
/// effect casts ("that card") against the spell the trigger saw.
pub(crate) fn two_spells_same_mana_value() -> Condition {
    let card = Objects {
        quant: Quant::Unresolved(Hint::Antecedent),
        filter: Filter {
            kind: Some(Noun::Card),
            ..Filter::default()
        },
    };
    let spell = Objects {
        quant: Quant::Unresolved(Hint::Triggering),
        filter: Filter {
            kind: Some(Noun::Spell),
            ..Filter::default()
        },
    };
    Condition::Has {
        what: card,
        cmp: Compare {
            stat: Stat::ManaValue,
            op: Op::Eq,
            value: Amount::ManaValueOf(Box::new(spell)),
        },
    }
}

/// "none of those creatures attacked you": no one of them is attacking you.
pub(crate) fn none_attacked_you(those: Objects) -> Condition {
    let one = Objects {
        quant: Quant::AtLeast(Amount::N(1)),
        filter: Filter {
            posts: vec![Post::FromAmong(Box::new(those))],
            ..Filter::default()
        },
    };
    let attacking = Filter {
        posts: vec![Post::AttackingAnyOf(vec![Recipient::Player(Player::You)])],
        ..Filter::default()
    };
    Condition::Not(Box::new(Condition::Is {
        what: one,
        filter: attacking,
    }))
}
