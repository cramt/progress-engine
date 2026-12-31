//! Trigger conditions: steps and events.

use super::*;

pub(super) fn whose_step(p: &mut P) -> Option<Whose> {
    alt!(p;
        |p| p.words("your next").map(|_| Whose::YourNext),
        // "your first upkeep": of the game. "Your first main phase" is the
        // precombat one of each turn (CR 505.1a), read by `step`.
        |p| { p.words("your first")?; (p.peek_word() != Some("main")).then_some(Whose::YourFirst) },
        |p| p.word("your").map(|_| Whose::Yours),
        // "at the beginning of the first upkeep": the game's.
        |p| { p.words("the first")?; (p.peek_word() == Some("upkeep")).then_some(Whose::First) },
        |p| p.words("each opponent 's").map(|_| Whose::EachOpponent),
        |p| p.words("each other player 's").map(|_| Whose::EachOther),
        |p| p.one_of(&["enchanted player 's", "enchanted opponent 's"]).map(|_| Whose::EnchantedPlayers),
        |p| p.words("the chosen player 's").map(|_| Whose::ChosenPlayers),
        |p| p.words("each player 's").map(|_| Whose::Each),
        |p| p.word("each").map(|_| Whose::EachTurns),
        |p| p.words("that player 's").map(|_| Whose::ThatPlayers),
        |p| p.word("that").map(|_| Whose::That),
        |p| p.words("the next turn 's").map(|_| Whose::NextTurns),
        |p| p.words("the next").map(|_| Whose::Next),
        |p| p.word("the").map(|_| Whose::The),
    )
}

pub(super) fn step(p: &mut P) -> Option<Step> {
    // "each of your main phases": both of them (CR 505.1).
    if p.attempt(|p| p.words("each of your main phases")).is_some() {
        return Some(Step::Main(Whose::Yours));
    }
    // "each of your postcombat main phases": every main phase after the
    // first (CR 505.1a), as "your postcombat main phase" begins each one
    // ([each-of-your-postcombat-main-phases]).
    if p.attempt(|p| p.words("each of your postcombat main phases"))
        .is_some()
    {
        return Some(Step::PostcombatMain(Whose::Yours));
    }
    // "at the beginning of your first main phase of the game" (Chancellor of
    // the Tangle): the precombat main phase of your first turn (CR 505.1a).
    if p.attempt(|p| p.words("your first main phase of the game"))
        .is_some()
    {
        return Some(Step::PrecombatMain(Whose::YourFirst));
    }
    // "the upkeep of enchanted creature's controller" (One Thousand
    // Lashes): the upkeep of the player who controls it
    // ([upkeep-of-controller]).
    // "the end step of …" (Lingering Death), "the draw step of …"
    // (Righteous Authority) the same.
    if let Some(s) = p.attempt(|p| {
        p.word("the")?;
        let step: fn(Whose) -> Step = alt!(p;
            |p| p.word("upkeep").map(|_| Step::Upkeep as fn(Whose) -> Step),
            |p| p.words("draw step").map(|_| Step::DrawStep as fn(Whose) -> Step),
            |p| p.words("end step").map(|_| Step::EndStep as fn(Whose) -> Step),
        )?;
        p.word("of")?;
        let what = objects(p)?;
        // Only the permanent the Aura is attached to: a step can't wait on
        // a target, which is chosen only as the trigger is put on the stack.
        (what.quant == Quant::Enchanted).then_some(())?;
        p.words("'s controller")?;
        Some(step(Whose::ControllersOf(Box::new(what))))
    }) {
        return Some(s);
    }
    let w = p.attempt(whose_step);
    let named = w.is_some();
    let w = w.unwrap_or(Whose::The);
    let s = alt!(p;
        |p| p.words("untap step").map(|_| Step::Untap(w.clone())),
        |p| p.word("upkeep").map(|_| Step::Upkeep(w.clone())),
        |p| p.words("draw step").map(|_| Step::DrawStep(w.clone())),
        |p| p.one_of(&["precombat main phase", "first main phase"]).map(|_| Step::PrecombatMain(w.clone())),
        |p| p.words("postcombat main phase").map(|_| Step::PostcombatMain(w.clone())),
        |p| p.words("second main phase").map(|_| Step::SecondMain(w.clone())),
        |p| p.words("main phase").map(|_| Step::Main(w.clone())),
        |p| p.words("end step").map(|_| Step::EndStep(w.clone())),
        |p| p.words("cleanup step").map(|_| Step::Cleanup(w.clone())),
        |p| p.words("end of combat step").map(|_| Step::EndOfCombat(w.clone())),
        |p| p.words("end of combat").map(|_| Step::EndOfCombat(w.clone())),
        |p| p.word("combat").map(|_| Step::Combat(w.clone())),
    )?;
    // "At the beginning of combat on your turn": the turn says whose.
    if p.attempt(|p| p.words("on your turn")).is_some() {
        return (!named || w == Whose::The).then(|| step_of(s, Whose::Yours));
    }
    if p.attempt(|p| p.words("on each opponent 's turn")).is_some() {
        return (!named && matches!(s, Step::Combat(_))).then(|| step_of(s, Whose::EachOpponent));
    }
    named.then_some(s)
}

pub(super) fn step_of(s: Step, w: Whose) -> Step {
    match s {
        Step::Upkeep(_) => Step::Upkeep(w),
        Step::DrawStep(_) => Step::DrawStep(w),
        Step::PrecombatMain(_) => Step::PrecombatMain(w),
        Step::Combat(_) => Step::Combat(w),
        Step::EndStep(_) => Step::EndStep(w),
        Step::EndOfCombat(_) => Step::EndOfCombat(w),
        Step::SecondMain(_) => Step::SecondMain(w),
        Step::PostcombatMain(_) => Step::PostcombatMain(w),
        Step::Main(_) => Step::Main(w),
        Step::Untap(_) => Step::Untap(w),
        Step::DeclareAttackers(_) => Step::DeclareAttackers(w),
        Step::DeclareBlockers(_) => Step::DeclareBlockers(w),
        Step::Cleanup(_) => Step::Cleanup(w),
    }
}

/// The step of a printed trigger ("At the beginning of the end step, …"):
/// "the" there is every such step, each turn, not this turn's only (CR
/// 603.2: the ability triggers each time its event occurs), so it is
/// `Whose::EachTurns`. `Whose::The` is left to delayed triggers, which happen
/// once ([printed-the-step]).
pub(super) fn printed_step(p: &mut P) -> Option<Step> {
    step(p).map(|s| match s {
        Step::EndStep(Whose::The) => Step::EndStep(Whose::EachTurns),
        s => s,
    })
}

/// A player's verb in a trigger that takes an object: "you cast", "you copy".
pub(super) fn player_verb(p: &mut P, who: &Player) -> Option<Box<dyn Fn(Objects) -> Event>> {
    let who = who.clone();
    alt!(p;
        |p| { p.verb("cast")?; let w = who.clone(); Some(Box::new(move |what| casts(w.clone(), what)) as Box<dyn Fn(Objects) -> Event>) },
        |p| { p.verb("copy")?; let w = who.clone(); Some(Box::new(move |what| Event::Copies { who: w.clone(), what }) as Box<dyn Fn(Objects) -> Event>) },
        |p| { p.verb("create")?; let w = who.clone(); Some(Box::new(move |what| Event::Creates { by: Actor::Player(w.clone()), what, under: None }) as Box<dyn Fn(Objects) -> Event>) },
        |p| { p.verb("sacrifice")?; let w = who.clone(); Some(Box::new(move |what| Event::Sacrifices { who: w.clone(), what }) as Box<dyn Fn(Objects) -> Event>) },
        |p| { p.verb("discard")?; let w = who.clone(); Some(Box::new(move |what| Event::Discards { who: w.clone(), what }) as Box<dyn Fn(Objects) -> Event>) },
        // "you cycle or discard another card".
        |p| { p.verb("cycle")?; let w = who.clone(); Some(Box::new(move |what| Event::Cycles { who: w.clone(), what: Some(what) }) as Box<dyn Fn(Objects) -> Event>) },
        |p| { p.verb("activate")?; let w = who.clone(); Some(Box::new(move |what| Event::Activates { who: w.clone(), what }) as Box<dyn Fn(Objects) -> Event>) },
    )
}

/// One of several things a player does in a trigger: "attacks you with two
/// or more creatures", "draws their second card each turn".
fn player_predicate(p: &mut P, who: &Player) -> Option<Event> {
    alt!(p;
        |p| {
            p.verb("attack")?;
            let start = p.i;
            let at = p.attempt(|p| alt!(p; player_simple, |p| p.word("you").map(|_| Player::You)));
            if p.attempt(|p| p.word("with")).is_none() {
                // "an opponent attacks you and/or one or more planeswalkers
                // you control" (Cunning Rhetoric): the attacker is the
                // player, whatever they attack ([player-attacks]).
                // Only a player, a planeswalker or a battle can be attacked
                // (CR 508.1b): "you attack a creature" is not this event.
                p.i = start;
                let attackable = |p: &mut P| {
                    let r = recipient(p)?;
                    let ok = match &r {
                        Recipient::Player(_) => true,
                        // "a player attacks one or more of your opponents"
                        // (Jolene) ([players-dealt-damage]).
                        Recipient::Objects(o) if o.quant == Quant::AtLeast(Amount::N(1)) && o.filter.kind == Some(Noun::Opponent) => true,
                        Recipient::Objects(o) => !o.filter.alts.is_empty() && o.filter.alts.iter().all(|a| a.iter().any(|x| matches!(x, Adj::Type(t) if t == "planeswalker" || t == "battle"))),
                        _ => false,
                    };
                    ok.then_some(r)
                };
                let mut to = Vec::new();
                if let Some(r) = p.attempt(attackable) {
                    to.push(r);
                    while let Some(r) = p.attempt(|p| { p.one_of(&["or", "and/or"])?; attackable(p) }) { to.push(r); }
                }
                // "… attacks you while you're the monarch" (Emberwilde
                // Captain): the condition is the trigger's.
                let ends = matches!(p.peek(), Some(Tok::Comma)) || p.peek_word() == Some("while");
                // "you attack" alone is `YouAttack`; "Whenever you attack a
                // player" (Horizon Explorer) once per player attacked
                // ([you-attack-a-player]).
                return (ends && (*who != Player::You || !to.is_empty())).then(|| Event::PlayerAttacks { who: who.clone(), at: to });
            }
            let what = objects(p)?;
            Some(Event::AttacksWith { who: who.clone(), what, at: at.map(Recipient::Player) })
        },
        // "an opponent attacks a planeswalker you control with one or more
        // creatures" (Oath of Kaya): besides a player, only a planeswalker
        // or a battle can be attacked (CR 508.1b).
        |p| {
            p.verb("attack")?;
            let at = objects(p)?;
            let attackable = |a: &Vec<Adj>| a.iter().any(|x| matches!(x, Adj::Type(t) if t == "planeswalker" || t == "battle"));
            (!at.filter.alts.is_empty() && at.filter.alts.iter().all(attackable)).then_some(())?;
            p.word("with")?;
            let what = objects(p)?;
            Some(Event::AttacksWith { who: who.clone(), what, at: Some(Recipient::Objects(at)) })
        },
        |p| {
            p.verb("draw")?;
            whose_pronoun(p)?;
            let n = ordinal(p)?;
            // "your first or second card each turn" (Lady Octopus): either
            // draw triggers it ([draws-nth-or]).
            let or = p.attempt(|p| { p.word("or")?; ordinal(p) });
            p.words("card each turn")?;
            let one = |n| Event::DrawsNth { who: who.clone(), n };
            Some(match or {
                Some(m) => Event::Or(vec![one(n), one(m)]),
                None => one(n),
            })
        },
        // "you play a land", "you play another land" (City of Traitors), "you
        // play a land from exile" (Pia Nalaar): a land, and the zone it was
        // played from as `CastFrom` ([plays-land]).
        |p| {
            p.verb("play")?;
            let mut what = objects(p)?;
            let land = |alt: &Vec<Adj>| alt.iter().any(|a| matches!(a, Adj::Type(t) if t == "land"));
            if !matches!(what.quant, Quant::One | Quant::Another) || what.filter.kind.is_some() || what.filter.alts.is_empty() || !what.filter.alts.iter().all(land) {
                return None;
            }
            for q in what.filter.posts.iter_mut() {
                if let Post::In(z) = q {
                    *q = Post::CastFrom(z.clone());
                }
            }
            Some(Event::PlaysLand { who: who.clone(), what })
        },
        // "you win a coin flip", "a player wins a coin flip" ([wins-coin-flip]).
        |p| {
            let won = alt!(p; |p| p.verb("win").map(|_| true), |p| p.verb("lose").map(|_| false))?;
            p.words("a coin flip")?;
            Some(Event::WinsFlip { who: who.clone(), won })
        },
        // "When you lose control of this enchantment" ([loses-control]).
        |p| {
            p.verb("lose")?;
            p.words("control of")?;
            let what = objects(p)?;
            Some(Event::LosesControl { who: who.clone(), what })
        },
        // "you unlock this door", "you fully unlock a Room" (CR 709.5h, 709.5i).
        |p| {
            let fully = p.attempt(|p| p.word("fully")).is_some();
            p.verb("unlock")?;
            let what = if fully { Unlocked::Fully(objects(p)?) } else { p.words("this door").map(|_| Unlocked::ThisDoor)? };
            Some(Event::Unlocks { who: who.clone(), what })
        },
        |p| {
            p.verb("tap")?;
            let what = objects(p)?;
            p.word("for")?;
            let mana = mana(p)?;
            Some(Event::TapsFor { who: who.clone(), what, mana })
        },
        |p| {
            p.verb("put")?;
            let (n, kind) = counters_phrase(p)?;
            p.word("on")?;
            let on = objects(p)?;
            Some(Event::CountersPut { by: Some(Actor::Player(who.clone())), counters: Event::counters(n, kind), on })
        },
        |p| {
            p.verb("put")?;
            let what = objects(p)?;
            let to = put_to(p)?;
            Some(Event::Puts { who: who.clone(), what, to: to.zone() })
        },
        |p| { p.verb("exile")?; let what = objects(p)?; Some(Event::Exiles { who: who.clone(), what }) },
        |p| { p.verb("exert")?; let what = objects(p)?; Some(Event::Exerts { who: who.clone(), what }) },
        |p| { p.verb("become")?; p.words("the monarch")?; Some(Event::BecomesMonarch(who.clone())) },
        // "Whenever a player loses the game" ([loses-the-game]).
        |p| { p.verb("lose")?; p.words("the game")?; Some(Event::LosesGame(who.clone())) },
        // "Whenever you become the target of a spell" (Amulet of
        // Safekeeping, Dormant Gomazoa) ([you-or-permanent-targeted]).
        |p| { p.verb("become")?; p.words("the target of")?; let of = p.attempt(objects); Some(Event::PlayerBecomesTarget { who: who.clone(), of }) },
        |p| { p.verb("commit")?; p.words("a crime")?; Some(Event::CommitsCrime(who.clone())) },
        // "Whenever you face a dilemma" (CR 700.17, [faces-dilemma]).
        |p| { p.verb("face")?; p.words("a dilemma")?; Some(Event::FacesDilemma(who.clone())) },
        // "Whenever you expend 4" (CR 700.14).
        |p| { p.verb("expend")?; let n = number(p)?; Some(Event::Expends { who: who.clone(), n }) },
        // "Whenever you scry or surveil", "Whenever you investigate": a
        // keyword action with no object.
        |p| {
            let action = ["scry", "surveil", "investigate", "proliferate"].into_iter().find(|a| p.verb(a).is_some())?;
            Some(Event::Performs { who: who.clone(), action: action.into() })
        },
        |p| { let v = player_verb(p, who)?; objects(p).map(v) },
    )
}

/// The player a bare player noun names ("a player", "an opponent",
/// "enchanted player"); a described one ("an opponent who …") is none.
fn dealt_player(what: &Objects) -> Option<Player> {
    let f = &what.filter;
    if !f.alts.is_empty() || !f.posts.is_empty() || f.or.is_some() {
        return None;
    }
    match (&what.quant, f.kind.as_ref()?) {
        (Quant::One, Noun::Player) => Some(Player::APlayer),
        (Quant::One, Noun::Opponent) => Some(Player::AnOpponent),
        (Quant::Enchanted, Noun::Player) => Some(Player::Enchanted),
        _ => None,
    }
}

/// "damage", "combat damage", "noncombat damage" after "dealt".
pub(super) fn damage_kind(p: &mut P) -> Option<DamageKind> {
    let kind = alt!(p;
        |p| p.word("combat").map(|_| DamageKind::Combat),
        |p| p.word("noncombat").map(|_| DamageKind::Noncombat),
        |_| Some(DamageKind::Any),
    )?;
    p.word("damage")?;
    Some(kind)
}

pub(super) fn single_event(p: &mut P) -> Option<Event> {
    alt!(p;
        // "Whenever you're dealt damage" (Sun Droplet): once per damage
        // event however many sources deal it, which "a source deals damage
        // to you" is not ([dealt-damage-player]).
        |p| {
            p.one_of(&["you're dealt", "you are dealt"])?;
            let damage = damage_kind(p)?;
            Some(Event::PlayerDealtDamage { who: Player::You, damage })
        },
        // "When one or more of your opponents are dealt combat damage"
        // (Fblthp): one event however many are dealt it at once
        // ([players-dealt-damage]).
        |p| {
            let who = match p.one_of(&["one or more of your opponents", "one or more opponents", "one or more players"])? {
                "one or more players" => Player::APlayer,
                _ => Player::AnOpponent,
            };
            if p.attempt(|p| p.words("are attacked")).is_some() {
                return Some(Event::PlayersAttacked(who));
            }
            p.words("are dealt")?;
            let damage = damage_kind(p)?;
            Some(Event::PlayersDealtDamage { who, damage })
        },
        // "When excess damage is dealt to the creature an opponent controls
        // this way" (Rhino's Rampage): the damage said first, the same
        // event as "is dealt excess damage" ([dealt-excess-damage]).
        |p| {
            p.word("excess")?;
            let damage = damage_kind(p)?;
            p.words("is dealt to")?;
            let what = objects(p)?;
            dealt_player(&what).is_none().then_some(Event::IsDealtExcessDamage { what, damage })
        },
        // "Whenever a creature you control attacking causes a triggered
        // ability of that creature to trigger" (Firebender Ascension): the
        // ability triggering is the event, its cause said as a gerund
        // ([causes-trigger]).
        |p| {
            let what = objects(p)?;
            let cause = super::statics::cause_gerund(p, &what)?;
            p.words("causes a triggered ability")?;
            let of = p.attempt(|p| { p.word("of")?; objects(p) });
            p.words("to trigger")?;
            let ability = Objects {
                quant: Quant::One,
                filter: Filter {
                    alts: vec![vec![Adj::Ability(AbilityKind::Triggered)]],
                    kind: Some(Noun::Ability),
                    ..Filter::default()
                },
            };
            Some(Event::CausesTrigger { cause: Box::new(cause), ability, of })
        },
        // "Whenever you or a permanent you control becomes the target of a
        // spell or ability an opponent controls" (Leovold): one trigger for
        // you and one for each permanent targeted, so two events; "you
        // and/or at least one permanent" (Leyline of Combustion) triggers
        // once a spell, and is not this ([you-or-permanent-targeted]).
        |p| {
            p.words("you or")?;
            let what = objects_no_player(p)?;
            p.words("becomes the target of")?;
            let of = objects(p)?;
            Some(Event::Or(vec![
                Event::PlayerBecomesTarget { who: Player::You, of: Some(of.clone()) },
                Event::BecomesTarget { what, of: Some(of) },
            ]))
        },
        // "Whenever a player or permanent becomes the target of an ability
        // you control" (Loki, God of Mischief): one article over both
        // subjects, the same two events ([you-or-permanent-targeted]).
        |p| {
            p.words("a player or")?;
            let filter = super::objects::filter(p)?;
            if matches!(filter.kind, Some(Noun::Player | Noun::Opponent)) {
                return None;
            }
            p.words("becomes the target of")?;
            let of = objects(p)?;
            Some(Event::Or(vec![
                Event::PlayerBecomesTarget { who: Player::APlayer, of: Some(of.clone()) },
                Event::BecomesTarget { what: Objects { quant: Quant::One, filter }, of: Some(of) },
            ]))
        },
        // "Whenever you attack with two or more creatures" is the player's
        // attack with objects, read below.
        // "Whenever you attack a player" names who is attacked, read below
        // as a player's attack ([you-attack-a-player]).
        |p| { p.words("you attack")?; (!matches!(p.peek_word(), Some("with" | "a" | "an"))).then_some(Event::YouAttack) },
        // [day-night]
        |p| p.words("day becomes night or night becomes day").map(|_| Event::DayNightChanges),
        // "an opponent attacks you with two or more creatures, draws their
        // second card each turn, or casts their second spell each turn": one
        // player, a list of verbs.
        |p| {
            let who = alt!(p;
                player,
                // "Whenever another player attacks with two or more
                // creatures" (Firemane Commando).
                |p| p.words("another player").map(|_| Player::Another),
            )?;
            let mut v = vec![player_predicate(p, &who)?];
            // Each item with where it started and whether "or" led it: a
            // list ends in "or", so a trailing bare comma ends the trigger.
            let mut items = Vec::new();
            while let Some(item) = p.attempt(|p| {
                let start = p.i;
                let sep = p.one_of(&[", or", ",", "or"])?;
                Some((start, sep != ",", player_predicate(p, &who)?))
            }) {
                items.push(item);
            }
            while let Some(&(start, false, _)) = items.last() {
                p.i = start;
                items.pop();
            }
            v.extend(items.into_iter().map(|(_, _, e)| e));
            // A lone verb the rules below read is theirs to read.
            if v.len() == 1 && !matches!(v[0], Event::AttacksWith { .. } | Event::PlayerAttacks { .. } | Event::PlaysLand { .. } | Event::TapsFor { .. } | Event::CountersPut { .. } | Event::Puts { .. } | Event::Exiles { .. } | Event::Performs { .. } | Event::Exerts { .. } | Event::BecomesMonarch(_) | Event::LosesGame(_) | Event::PlayerBecomesTarget { .. } | Event::CommitsCrime(_) | Event::FacesDilemma(_) | Event::Expends { .. } | Event::Unlocks { .. } | Event::WinsFlip { .. } | Event::LosesControl { .. }) {
                return None;
            }
            Some(if v.len() == 1 { v.remove(0) } else { Event::Or(v) })
        },
        |p| p.words("enchanted player is attacked").map(|_| Event::IsAttacked(Player::Enchanted)),
        // "Whenever the Ring tempts you" ([ring-tempts]).
        |p| p.words("the ring tempts you").map(|_| Event::RingTempts(Player::You)),
        |p| {
            p.word("the")?;
            let n = ordinal(p)?;
            let kind = counter_kind(p)?;
            p.words("counter is put on")?;
            let on = objects(p)?;
            Some(Event::NthCounterPutOn { n, kind, on })
        },
        |p| {
            let (n, kind) = counters_phrase(p)?;
            p.one_of(&["are put on", "is put on"])?;
            let on = objects(p)?;
            Some(Event::CountersPut { by: None, counters: Event::counters(n, kind), on })
        },
        // "Whenever a time counter is removed from this card"
        // ([counters-removed]).
        |p| {
            let (n, kind) = counters_phrase(p)?;
            p.one_of(&["are removed from", "is removed from"])?;
            let from = objects(p)?;
            Some(Event::CountersRemoved { counters: Event::counters(n, kind), from })
        },
        |p| {
            let of = objects_no_player(p)?;
            p.tok(&Tok::Possessive)?;
            p.words("ability causes")?;
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.words("to add one or more mana of")?;
            let pal = palette_named(p)?;
            Some(Event::AddsMana { who, by_ability_of: of, of: pal })
        },
        // "When you spend this mana to cast a Dragon creature spell", "When
        // that mana is spent": the delayed trigger on mana an ability added
        // (CR 106.6).
        |p| {
            p.one_of(&["you spend this mana", "that mana is spent"])?;
            if let Some(e) = p.attempt(|p| {
                p.words("to cast a spell or activate an ability")?;
                matches!(p.peek(), Some(Tok::Comma)).then_some(())?;
                Some(Event::ManaSpent(vec![SpendUse::CastOrActivate(Objects {
                    quant: Quant::One,
                    filter: Filter {
                        kind: Some(Noun::SpellOrAbility),
                        ..Filter::default()
                    },
                })]))
            }) {
                return Some(e);
            }
            Some(Event::ManaSpent(p.attempt(super::spend_uses).unwrap_or_default()))
        },
        |p| {
            let who = player(p)?;
            p.verb("draw")?;
            whose_pronoun(p)?;
            let nth = |p: &mut P| ["first", "second", "third"].iter().position(|w| p.word(w).is_some()).map(|i| i as u32 + 1);
            let n = nth(p)?;
            // "your first or second card each turn" (Lady Octopus): either
            // draw triggers it ([draws-nth-or]).
            let or = p.attempt(|p| { p.word("or")?; nth(p) });
            // "your third card in a turn": the same count as "each turn".
            p.one_of(&["card each turn", "card in a turn"])?;
            Some(match or {
                Some(m) => Event::Or(vec![Event::DrawsNth { who: who.clone(), n }, Event::DrawsNth { who, n: m }]),
                None => Event::DrawsNth { who, n },
            })
        },
        // "you cast or copy an instant or sorcery spell": two verbs, one object.
        |p| {
            let who = player(p)?;
            let first = player_verb(p, &who)?;
            let mut verbs = vec![first];
            while let Some(v) = p.attempt(|p| { p.word("or")?; player_verb(p, &who) }) {
                verbs.push(v);
            }
            let what = objects(p)?;
            Some(match verbs.len() {
                1 => verbs[0](what),
                _ => Event::Or(verbs.iter().map(|v| v(what.clone())).collect()),
            })
        },
        |p| { let who = player(p)?; p.verb("cast")?; let what = objects(p)?; Some(casts(who, what)) },
        // "an opponent gains control of a permanent from you" (Zidane)
        // ([gains-control-from]).
        |p| {
            let who = player(p)?;
            p.verb("gain")?;
            p.words("control of")?;
            let what = objects(p)?;
            p.word("from")?;
            let from = player(p)?;
            Some(Event::GainsControl { who, what, from })
        },
        |p| { let who = player(p)?; p.verb("gain")?; p.word("life")?; Some(Event::GainsLife(who)) },
        |p| {
            let who = player(p)?;
            p.verb("roll")?;
            let each_die = p.one_of(&["one or more dice", "a die"])? == "a die";
            Some(Event::RollsDice { who, each_die })
        },
        |p| { let who = player(p)?; p.verb("lose")?; p.word("life")?; Some(Event::LosesLife(who)) },
        |p| {
            let who = player(p)?;
            p.verb("draw")?;
            p.word("a")?;
            p.words("card except the first one")?;
            p.one_of(&["they draw in each of their draw steps", "you draw in each of your draw steps"])?;
            Some(Event::DrawsExceptFirstInDrawStep(who))
        },
        |p| { let who = player(p)?; p.verb("draw")?; p.words("a card")?; Some(Event::Draws(who)) },
        |p| {
            let who = player(p)?;
            p.verb("search")?;
            let w = whose(p)?;
            p.word("library")?;
            Some(Event::Searches { who, zone: Zone::Library(w) })
        },
        |p| { let who = player(p)?; p.verb("discard")?; let what = objects(p)?; Some(Event::Discards { who, what }) },
        // "a spell or ability an opponent controls causes you to discard this card".
        |p| {
            let by = objects(p)?;
            p.verb("cause")?;
            let who = player(p)?;
            p.words("to discard")?;
            let what = objects(p)?;
            Some(Event::CausedBy { by, event: Box::new(Event::Discards { who, what }) })
        },
        |p| { let who = player(p)?; p.verb("cycle")?; let what = p.attempt(objects); Some(Event::Cycles { who, what }) },
        |p| { let who = player(p)?; p.verb("sacrifice")?; let what = objects(p)?; Some(Event::Sacrifices { who, what }) },
        |p| { let who = player(p)?; p.verb("tap")?; let what = objects(p)?; p.words("for mana")?; Some(Event::TapsForMana { who, what }) },
        // [player-taps]: "you tap an untapped creature an opponent controls";
        // "for mana" is the arm above.
        |p| { let who = player(p)?; p.verb("tap")?; let what = objects(p)?; Some(Event::Taps { who, what }) },
        |p| {
            // "enters or attacks": one subject, several predicates.
            let mut what = objects(p)?;
            // "another creature you control or a land you control" (Long
            // Feng), "a creature you control or a creature spell you
            // control" (Surrak): one object either filter holds of, as
            // [groups-and-groups] joins two plural groups
            // ([one-or-another-subject]).
            if let Some(b) = p.attempt(|p| {
                p.word("or")?;
                let b = objects(p)?;
                let one = |x: &Objects| matches!(x.quant, Quant::One | Quant::Another) && !x.filter.posts.is_empty() && x.filter.or.is_none();
                (one(&what) && b.quant == Quant::One && one(&b)).then_some(b)
            }) {
                if what.quant == Quant::Another {
                    what.quant = Quant::One;
                    for g in &mut what.filter.alts {
                        g.insert(0, Adj::State(State::Other));
                    }
                }
                what.filter.or = Some(Box::new(b.filter));
            }
            let first = predicate(p, &what)?;
            let mut v = vec![first];
            while let Some(e) = p.attempt(|p| { p.word("or")?; predicate(p, &what) }) {
                v.push(e);
            }
            Some(if v.len() == 1 { v.remove(0) } else { Event::Or(v) })
        },
    )
}

pub(super) fn predicate(p: &mut P, what: &Objects) -> Option<Event> {
    alt!(p;
        // "a creature attacks you or a planeswalker you control": before a
        // bare "attacks" takes the verb.
        |p| {
            p.verb("attack")?;
            let mut to = vec![recipient(p)?];
            while let Some(r) = p.attempt(|p| { p.one_of(&["or", "and/or"])?; recipient(p) }) { to.push(r); }
            // "attacks a player alone" is `AttacksAlone`'s ([attacks-alone]).
            if p.peek_word() == Some("alone") { return None; }
            Some(Event::AttacksAnyOf { what: what.clone(), to })
        },
        |p| {
            let e = alt!(p;
                |p| p.verb("attack").map(|_| Event::Attacks(what.clone())),
                |p| p.verb("block").map(|_| Event::Blocks(what.clone())),
            )?;
            p.words("for the first time each turn")?;
            Some(Event::FirstTimeEachTurn(Box::new(e)))
        },
        // "When this creature enters from your graveyard": the move from
        // that zone onto the battlefield ([enters-from]).
        |p| {
            p.verb("enter")?;
            p.attempt(|p| p.words("the battlefield"));
            p.word("from")?;
            let from = zone(p)?;
            Some(Event::PutInto { what: what.clone(), to: Zone::Battlefield, from })
        },
        |p| {
            p.verb("enter")?;
            p.attempt(|p| p.words("the battlefield"));
            let under = p.attempt(|p| { p.word("under")?; let w = whose(p)?; p.word("control")?; Some(w) });
            let state = p.attempt(|p| alt!(p;
                |p| p.word("untapped").map(|_| State::Untapped),
                |p| p.word("tapped").map(|_| State::Tapped),
            ));
            Some(Event::Enters { what: what.clone(), under, state })
        },
        // "When it dies under your control this turn" (Desperate Measures):
        // the object referred to, which you controlled as it died
        // ([dies-under-your-control]). Only of a reference; a described
        // creature says "a creature you control dies".
        |p| {
            p.verb("die")?;
            p.words("under your control")?;
            matches!(what.quant, Quant::Unresolved(_)).then_some(())?;
            let mut x = what.clone();
            x.filter.posts.push(Post::Controller(Player::You));
            Some(Event::Dies(x))
        },
        |p| p.verb("die").map(|_| Event::Dies(what.clone())),
        // "Whenever a creature you control attacks a player alone" (Yuriko,
        // Blade of the Mighty) ([attacks-alone]).
        |p| {
            p.verb("attack")?;
            let at = p.attempt(|p| { let r = recipient(p)?; (p.peek_word() == Some("alone")).then_some(r) });
            p.word("alone")?;
            Some(Event::AttacksAlone { what: what.clone(), at })
        },
        |p| {
            p.verb("attack")?;
            let at = p.attempt(recipient);
            p.words("and isn't blocked")?;
            Some(Event::AttacksUnblocked { what: what.clone(), at })
        },
        |p| { p.verb("transform")?; p.word("into")?; let into = objects(p)?; Some(Event::TransformsInto { what: what.clone(), into }) },
        |p| { p.verb("leave")?; let from = zone(p)?; Some(Event::Leaves { what: what.clone(), from }) },
        |p| p.one_of(&["is countered", "are countered"]).map(|_| Event::Countered(what.clone())),
        // "blocks or becomes blocked by a creature", "becomes blocked by a
        // creature", "blocks a creature": the other side of the block said.
        |p| {
            let how = alt!(p;
                |p| { p.verb("block")?; p.words("or")?; p.verb("become")?; p.words("blocked by")?; Some(BlockHow::Either) },
                |p| { p.verb("become")?; p.words("blocked by")?; Some(BlockHow::BlockedBy) },
                |p| p.verb("block").map(|_| BlockHow::Blocks),
            )?;
            let other = objects(p)?;
            // "Whenever a creature blocks a black or red creature, the
            // blocking creature gets +1/+1" (Righteous Indignation): with
            // neither side this card or the equipped creature, nothing
            // tells a reference which side it means, so it is left unread
            // ([block-sides]).
            let fixed = |o: &Objects| matches!(o.quant, Quant::SelfRef | Quant::Equipped);
            if !fixed(what) && !fixed(&other) {
                return None;
            }
            Some(Event::BlockedWith { what: what.clone(), other, how })
        },
        |p| p.verb("attack or block").map(|_| Event::AttacksOrBlocks(what.clone())),
        |p| p.verb("attack").map(|_| Event::Attacks(what.clone())),
        |p| p.verb("block").map(|_| Event::Blocks(what.clone())),
        |p| {
            let action = alt!(p;
                |p| p.verb("explore").map(|_| PermanentAction::Explores),
                |p| p.verb("connive").map(|_| PermanentAction::Connives),
                |p| p.verb("mutate").map(|_| PermanentAction::Mutates),
            )?;
            Some(Event::PermanentActs { what: what.clone(), action })
        },
        |p| p.one_of(&["becomes blocked", "become blocked"]).map(|_| Event::BecomesBlocked(what.clone())),
        |p| {
            p.verb("deal")?;
            p.words("combat damage to")?;
            let to = match p.one_of(&["a player or planeswalker", "a player", "an opponent", "one or more players", "one or more of your opponents", "one or more opponents"])? {
                // "a player or battle" is the recipient rule's.
                "a player" if p.attempt(|p| p.words("or battle")).is_some() => return None,
                "a player" => return Some(Event::DealsCombatDamageToPlayer(what.clone())),
                "an opponent" => Recipient::Player(Player::AnOpponent),
                "one or more players" => Recipient::Objects(Objects { quant: Quant::AtLeast(Amount::N(1)), filter: Filter { kind: Some(Noun::Player), ..Filter::default() } }),
                // [players-dealt-damage]
                "one or more of your opponents" | "one or more opponents" => Recipient::Objects(Objects { quant: Quant::AtLeast(Amount::N(1)), filter: Filter { kind: Some(Noun::Opponent), ..Filter::default() } }),
                _ => Recipient::Or(vec![
                    Recipient::Player(Player::APlayer),
                    Recipient::Objects(Objects { quant: Quant::One, filter: Filter { alts: vec![vec![Adj::Type("planeswalker".into())]], ..Filter::default() } }),
                ]),
            };
            Some(Event::DealsCombatDamageTo { what: what.clone(), to })
        },
        // "deals combat damage to a creature", "… to a player or battle".
        |p| { p.verb("deal")?; p.words("combat damage to")?; let to = recipient(p)?; Some(Event::DealsCombatDamageTo { what: what.clone(), to }) },
        // "Whenever equipped creature deals combat damage, …": to anything.
        |p| { p.verb("deal")?; p.words("combat damage")?; (p.peek() == Some(&Tok::Comma) || p.peek_word() == Some("during")).then(|| Event::DealsCombatDamage(what.clone())) },
        |p| { p.one_of(&["is exiled", "are exiled"])?; Some(Event::Exiled(what.clone())) },
        |p| { p.one_of(&["is returned to hand", "are returned to hand"])?; Some(Event::ReturnedToHand(what.clone())) },
        // "Whenever a source you control deals noncombat damage to an opponent"
        // (Chandra's Pyreling): damage not dealt as a result of combat (CR 120.2a, 120.2b).
        |p| { p.verb("deal")?; p.words("noncombat damage to")?; let to = recipients(p)?; Some(Event::DealsNoncombatDamageTo { what: what.clone(), to }) },
        // "deals 5 or more damage to a player", "deals 4 or more damage":
        // that much at once ([damage-at-least]).
        |p| {
            p.verb("deal")?;
            let n = number(p)?;
            p.words("or more damage")?;
            let event = match p.attempt(|p| { p.word("to")?; recipients(p) }) {
                Some(to) => Event::DealsDamageTo { what: what.clone(), to },
                None => Event::DealsDamage(what.clone()),
            };
            Some(Event::DamageAtLeast { n, event: Box::new(event) })
        },
        |p| { p.verb("deal")?; p.words("damage to")?; let to = recipients(p)?; Some(Event::DealsDamageTo { what: what.clone(), to }) },
        |p| { p.verb("deal")?; p.word("damage")?; Some(Event::DealsDamage(what.clone())) },
        |p| { p.one_of(&["becomes level", "become level"])?; let n = number(p)?; Some(Event::BecomesLevel { what: what.clone(), n }) },
        // A player being dealt damage is one event per damage event, as for
        // "you" ([dealt-damage-player]); a permanent keeps IsDealtDamage.
        // "is dealt excess noncombat damage" ([dealt-excess-damage]); a
        // player is never dealt excess damage (CR 120.10 names permanents).
        |p| {
            p.one_of(&["is dealt excess", "are dealt excess"])?;
            let damage = damage_kind(p)?;
            dealt_player(what).is_none().then(|| Event::IsDealtExcessDamage { what: what.clone(), damage })
        },
        // "Whenever this creature is dealt 3 or more damage" (Innocent
        // Bystander) ([damage-at-least]); a player's is unread.
        |p| {
            p.one_of(&["is dealt", "are dealt"])?;
            let n = number(p)?;
            p.words("or more damage")?;
            dealt_player(what).is_none().then(|| Event::DamageAtLeast { n, event: Box::new(Event::IsDealtDamage(what.clone())) })
        },
        |p| {
            p.one_of(&["is dealt", "are dealt"])?;
            let damage = damage_kind(p)?;
            Some(match (dealt_player(what), damage) {
                (Some(who), damage) => Event::PlayerDealtDamage { who, damage },
                (None, DamageKind::Any) => Event::IsDealtDamage(what.clone()),
                (None, _) => return None,
            })
        },
        |p| p.one_of(&["becomes crewed", "become crewed"]).map(|_| Event::BecomesCrewed(what.clone())),
        |p| {
            p.one_of(&["becomes", "become"])?;
            let designation = designation(p)?;
            Some(Event::BecomesDesignated { what: what.clone(), designation })
        },
        // "Whenever this creature crews a Vehicle": tapped to pay its crew
        // cost (CR 702.122a).
        |p| { p.verb("crew")?; let v = objects(p)?; Some(Event::Crews { by: what.clone(), what: v, saddle: false }) },
        // "Whenever this creature saddles a Mount": tapped to pay its saddle
        // cost (CR 702.171a), as "that saddled it" reads ([saddles-or-crews]).
        |p| { p.verb("saddle")?; let v = objects(p)?; Some(Event::Crews { by: what.clone(), what: v, saddle: true }) },
        // "When this creature exploits a creature": its controller
        // sacrificed one as its exploit ability resolved (CR 702.110b).
        |p| { p.verb("exploit")?; let v = objects(p)?; Some(Event::Exploits { by: what.clone(), what: v }) },
        // "When a Faerie is championed with this creature" (CR 702.72c)
        // ([championed]).
        |p| { p.one_of(&["is championed with", "are championed with"])?; let by = objects(p)?; Some(Event::Championed { what: what.clone(), by }) },
        |p| p.one_of(&["becomes tapped", "become tapped"]).map(|_| Event::BecomesTapped(what.clone())),
        |p| p.one_of(&["becomes untapped", "become untapped"]).map(|_| Event::BecomesUntapped(what.clone())),
        |p| p.one_of(&["is turned face up", "are turned face up"]).map(|_| Event::TurnedFaceUp(what.clone())),
        |p| p.one_of(&["is tapped for mana", "are tapped for mana"]).map(|_| Event::TappedForMana(what.clone())),
        // "Whenever one or more cards are put into exile from your library
        // and/or your graveyard" (Laelia, the Blade Reforged): from any of
        // the zones.
        |p| {
            p.one_of(&["is put into", "are put into"])?;
            let to = zone(p)?;
            p.word("from")?;
            let mut zs = vec![zone(p)?];
            while let Some(z) = p.attempt(|p| { p.one_of(&["and/or", "or"])?; zone(p) }) {
                zs.push(z);
            }
            let from = if zs.len() == 1 { zs.remove(0) } else { Zone::AnyOf(zs) };
            Some(Event::PutInto { what: what.clone(), to, from })
        },
        // "is put into exile" with no "from": from any zone, as "from anywhere" says.
        |p| { p.one_of(&["is put into", "are put into"])?; let to = zone(p)?; Some(Event::PutInto { what: what.clone(), to, from: Zone::Anywhere }) },
        |p| { p.one_of(&["becomes the target of", "become the target of"])?; let of = p.attempt(objects); Some(Event::BecomesTarget { what: what.clone(), of }) },
        // "Whenever a spell or ability you control counters a spell".
        |p| { p.verb("counter")?; let v = objects(p)?; Some(Event::Counters { by: what.clone(), what: v }) },
    )
}

pub(super) fn event(p: &mut P) -> Option<Event> {
    let first = single_event(p)?;
    let mut rest = Vec::new();
    // "Whenever another creature dies, or a creature card is put into …".
    while let Some(e) = p.attempt(|p| {
        p.attempt(|p| p.tok(&Tok::Comma));
        p.word("or")?;
        single_event(p)
    }) {
        rest.push(e);
    }
    if rest.is_empty() {
        Some(first)
    } else {
        let mut v = vec![first];
        v.extend(rest);
        Some(Event::Or(v))
    }
}

pub(super) fn trigger(p: &mut P) -> Option<Trigger> {
    alt!(p;
        |p| {
            p.words("at the beginning of")?;
            let s = printed_step(p)?;
            // "At the beginning of your upkeep and whenever you cast a white
            // spell" (Shrine of Loyal Legions): the two trigger conditions of
            // "When … and at the beginning of …" (CR 603.1b), the step said
            // first ([when-and-at]).
            match p.attempt(|p| { p.word("and")?; p.one_of(&["whenever", "when"])?; event(p) }) {
                Some(e) => Some(Trigger::WhenAndAt(Box::new(e), s)),
                None => Some(Trigger::At(s)),
            }
        },
        // "At end of combat on your turn" (Lara Croft, Tomb Raider), "At the
        // end of combat on your turn" (Sidequest: Play Blitzball): the end
        // of combat step of your turns only ([at-end-of-combat]).
        |p| {
            p.word("at")?;
            p.attempt(|p| p.word("the"));
            p.words("end of combat on your turn")?;
            Some(Trigger::At(Step::EndOfCombat(Whose::Yours)))
        },
        // "At end of combat, …": as each end of combat step begins (CR
        // 511.2), printed so every one ([printed-the-step]).
        |p| p.words("at end of combat").map(|_| Trigger::At(Step::EndOfCombat(Whose::EachTurns))),
        |p| {
            p.one_of(&["whenever", "when"])?;
            let e = event(p)?;
            // "Whenever you gain life for the first time each turn".
            let e = match p.attempt(|p| p.words("for the first time each turn")) {
                Some(_) => Event::FirstTimeEachTurn(Box::new(e)),
                None => e,
            };
            // "Whenever you gain life for the first time during each of your
            // turns" (Cat Collector), "an opponent loses life for the first
            // time during each of their turns" (Valgavoth): the first such
            // event of the turn, on a turn that is yours (theirs); one
            // gained before this was on the battlefield still counts, as
            // Cat Collector's ruling says ([first-time-during-each]).
            let e = match p.attempt(|p| {
                p.words("for the first time during each of")?;
                let cond = alt!(p;
                    |p| p.words("your turns").map(|_| Condition::ItsYourTurn),
                    |p| p.words("their turns").map(|_| Condition::TheirTurn),
                )?;
                Some(cond)
            }) {
                Some(cond) => Event::While { event: Box::new(Event::FirstTimeEachTurn(Box::new(e))), cond: Box::new(cond) },
                None => e,
            };
            // "Whenever you cast an instant or sorcery spell during your turn",
            // "… while this creature has a -1/-1 counter on it": the event,
            // only while the condition holds.
            let e = match p.attempt(|p| alt!(p;
                |p| p.words("during your turn").map(|_| Condition::ItsYourTurn),
                |p| p.words("during an opponent 's turn").map(|_| Condition::OpponentsTurn),
                |p| p.words("during their turn").map(|_| Condition::TheirTurn),
                |p| p.words("during combat").map(|_| Condition::DuringCombat),
                // "… crews a Vehicle during your main phase" (Canyon
                // Vaulter): only while it's that step, as "if it's your main
                // phase" reads `InStep` ([saddles-or-crews]).
                |p| { p.word("during")?; step(p).map(Condition::InStep) },
                // "Whenever this creature attacks while saddled": the
                // attacker is saddled (CR 702.171b).
                |p| {
                    p.words("while saddled")?;
                    let Event::Attacks(x) = &e else { return None };
                    let f = Filter { alts: vec![vec![Adj::State(State::Saddled)]], ..Filter::default() };
                    Some(Condition::Is { what: x.clone(), filter: f })
                },
                |p| { p.word("while")?; condition(p) },
            )) {
                Some(cond) => Event::While { event: Box::new(e), cond: Box::new(cond) },
                None => e,
            };
            // "When this creature enters and whenever an opponent draws …":
            // two trigger conditions for one effect (CR 603.1b), which is
            // one trigger on either event.
            // "When this artifact enters and at the beginning of your upkeep".
            if let Some(s) = p.attempt(|p| { p.words("and at the beginning of")?; printed_step(p) }) {
                return Some(Trigger::WhenAndAt(Box::new(e), s));
            }
            Some(Trigger::When(Box::new(match p.attempt(|p| { p.word("and")?; p.one_of(&["whenever", "when"])?; event(p) }) {
                Some(more) => Event::Or(vec![e, more]),
                None => e,
            })))
        },
        // "When you control no Islands, sacrifice this creature": a state
        // trigger (CR 603.8), whose condition runs to the comma.
        |p| {
            p.word("when")?;
            let c = condition(p)?;
            (p.peek() == Some(&Tok::Comma)).then(|| Trigger::State(Box::new(c)))
        },
    )
}
