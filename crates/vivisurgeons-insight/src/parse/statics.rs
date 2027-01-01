//! Static abilities, replacement effects among them.

use super::*;

/// "damage that would reduce your life total to less than N reduces it to N
/// instead": the player and the floor, said twice and the same both times.
pub(super) fn damage_life_floor(p: &mut P) -> Option<(Player, u32)> {
    p.words("damage that would reduce")?;
    let who = whose(p)?;
    p.words("life total to less than")?;
    let floor = number(p)?;
    p.words("reduces it to")?;
    (number(p)? == floor).then_some(())?;
    p.word("instead")?;
    Some((who, floor))
}

/// "a charge counter on it for each time it was kicked", "a fellowship
/// counter on it for each creature you control …", "three +1/+1 counters on
/// it for each creature card exiled this way" (Mimeoplasm, Revered One):
/// the counters put on as it enters, `n` of them for each, one event
/// ([counters-for-each]). `n` as read when no "for each" follows; `None`
/// for a multiple an `Amount` can't say.
pub(super) fn counters_for_each(p: &mut P, n: Amount) -> Option<Amount> {
    let each = p.attempt(|p| {
        p.words("for each")?;
        alt!(p;
            |p| p.words("time it was kicked").map(|_| Amount::TimesKicked),
            // Converge: "for each color of mana spent to cast it".
            |p| { p.words("color of mana spent to cast")?; objects(p).map(|o| Amount::ColorsOfManaSpentToCast(Box::new(o))) },
            |p| objects(p).map(|o| Amount::CountOf(Box::new(o))),
        )
    });
    match each {
        Some(each) if n == Amount::N(1) => Some(each),
        // "an additional loyalty counter on him for each …".
        Some(each) if n == Amount::Additional(Box::new(Amount::N(1))) => {
            Some(Amount::Additional(Box::new(each)))
        }
        // "two +1/+1 counters on it for each creature that convoked
        // it" (Ancient Imperiosaur): that many for each.
        Some(each) if n == Amount::N(2) => Some(Amount::Twice(Box::new(each))),
        Some(each) if n == Amount::N(3) => Some(Amount::Thrice(Box::new(each))),
        Some(_) => None,
        None => Some(n),
    }
}

/// The event an object's gerund names before "causes a triggered ability":
/// "a creature entering", "a creature you control attacking", "a creature
/// dying" ([additional-trigger], [causes-trigger]). "Entering the
/// battlefield" is the same event (CR glossary, "enters"); dying is being
/// put into a graveyard from the battlefield (CR 700.4).
pub(super) fn cause_gerund(p: &mut P, what: &Objects) -> Option<Event> {
    alt!(p;
        // "a creature entering under an opponent's control" (Aboleth Spawn).
        |p| {
            p.word("entering")?;
            p.attempt(|p| p.words("the battlefield"));
            let under = p.attempt(|p| { p.word("under")?; let w = whose(p)?; p.word("control")?; Some(w) });
            Some(Event::Enters { what: what.clone(), under, state: None })
        },
        |p| p.word("attacking").map(|_| Event::Attacks(what.clone())),
        |p| p.word("dying").map(|_| Event::Dies(what.clone())),
        // "a creature you control dealing combat damage to a player" (Felix
        // Five-Boots), "a creature you control being dealt damage" (Wayta)
        // ([additional-trigger]). Only these words: "dealing damage" alone
        // or "to a player or planeswalker" is another event.
        |p| p.words("dealing combat damage to a player").map(|_| Event::DealsCombatDamageToPlayer(what.clone())),
        |p| p.words("being dealt damage").map(|_| Event::IsDealtDamage(what.clone())),
        // The object read the trailing "attacking" as its state.
        |p| {
            if p.peek_word() != Some("causes") { return None; }
            let mut x = what.clone();
            let [g] = &mut x.filter.alts[..] else { return None };
            (g.pop()? == Adj::State(State::Attacking)).then_some(Event::Attacks(x))
        },
    )
}

pub(super) fn static_sentence(p: &mut P) -> Option<Vec<Static>> {
    if let Some(s) = p.attempt(|p| {
        let s = deck_with(p)?;
        p.end_sentence()?;
        Some(vec![s])
    }) {
        return Some(s);
    }
    // "All creatures able to block this creature do so." ([all-able-block]).
    if let Some(s) = p.attempt(|p| {
        let (what, rule, this_turn) = all_able_block(p)?;
        if this_turn {
            return None;
        }
        p.end_sentence()?;
        Some(vec![Static::Restrict { what, rule }])
    }) {
        return Some(s);
    }
    // "Damage isn't removed from this creature during cleanup steps."
    // (Ancient Adamantoise) ([damage-not-removed]).
    if let Some(s) = p.attempt(|p| {
        p.words("damage isn't removed from")?;
        let what = objects(p)?;
        p.words("during cleanup steps")?;
        p.end_sentence()?;
        Some(vec![Static::DamageNotRemoved(what)])
    }) {
        return Some(s);
    }
    // "Damage can't be prevented." ([damage-cant-be-prevented]).
    if let Some(s) = p.attempt(|p| {
        let combat = p.attempt(|p| p.word("combat")).is_some();
        p.word("damage")?;
        // "Damage that would be dealt by this creature can't be
        // prevented" (Malignus): only that source's ([damage-cant-be-prevented]).
        let by = p.attempt(|p| {
            p.words("that would be dealt by")?;
            objects(p)
        });
        p.words("can't be prevented")?;
        p.end_sentence()?;
        Some(vec![Static::DamageCantBePrevented { combat, by }])
    }) {
        return Some(s);
    }
    // "The "legend rule" doesn't apply to permanents you control."
    // ([legend-rule-doesnt-apply]). A duration ("… this turn", Hall of
    // Echoes) makes it an effect, not this static.
    if let Some(s) = p.attempt(|p| {
        p.word("the")?;
        p.tok(&Tok::Quote)?;
        p.words("legend rule")?;
        p.tok(&Tok::Quote)?;
        p.words("doesn't apply")?;
        let to = p.attempt(|p| {
            p.word("to")?;
            objects(p)
        });
        p.end_sentence()?;
        Some(vec![Static::LegendRuleDoesntApply(to)])
    }) {
        return Some(s);
    }
    // "You don't lose unspent green mana as steps and phases end."
    // ([keeps-unspent-mana]): the effect's words, with no duration.
    if let Some(s) = p.attempt(|p| {
        let who = player(p)?;
        p.one_of(&["don't lose", "doesn't lose"])?;
        p.word("unspent")?;
        let color = p.attempt(|p| {
            let c = color_word(p.peek_word()?)?;
            p.bump();
            Some(c)
        });
        p.words("mana as steps and phases end")?;
        p.end_sentence()?;
        Some(vec![Static::KeepsMana { who, color }])
    }) {
        return Some(s);
    }
    // "Your opponents can't block with creatures with even mana values"
    // (Void Winnower, [cant-block-with]): a player blocks or attacks only
    // with creatures they control, so the rule is those creatures'.
    if let Some(s) = p.attempt(|p| {
        let who = player(p)?;
        if !matches!(who, Player::You | Player::Each | Player::EachOpponent) {
            return None;
        }
        p.word("can't")?;
        let rule = alt!(p;
            |p| p.words("block with").map(|_| Restriction::CantBlock),
            |p| p.words("attack with").map(|_| Restriction::CantAttack),
        )?;
        let mut what = objects(p)?;
        if what.quant != Quant::Plural
            || what
                .filter
                .posts
                .iter()
                .any(|p| matches!(p, Post::Controller(_)))
        {
            return None;
        }
        p.end_sentence()?;
        what.filter.posts.push(Post::Controller(who));
        Some(vec![Static::Restrict { what, rule }])
    }) {
        return Some(s);
    }
    // "If it's neither day nor night, it becomes day as this creature
    // enters" (Sunstreak Phoenix): the "as … enters" said last ([day-night]).
    if let Some(s) = p.attempt(|p| {
        p.word("if")?;
        let cond = condition(p)?;
        if !matches!(cond, Condition::TimeOfDay(_)) {
            return None;
        }
        p.tok(&Tok::Comma)?;
        let e = effect(p)?;
        p.word("as")?;
        let what = objects(p)?;
        p.verb("enter")?;
        p.end_sentence()?;
        Some(vec![Static::AsEnters {
            what,
            then: vec![Effect::If {
                order: ClauseOrder::Leading,
                cond,
                then: vec![e],
            }],
        }])
    }) {
        return Some(s);
    }
    // "As this land enters, you may pay 2 life. If you don't, it enters
    // tapped." runs over several sentences, so it reads its own periods.
    if let Some(s) = p.attempt(|p| {
        p.word("as")?;
        let what = objects(p)?;
        p.verb("enter")?;
        p.attempt(|p| p.words("the battlefield"));
        p.tok(&Tok::Comma)?;
        effects(p).map(|then| vec![Static::AsEnters { what, then }])
    }) {
        return Some(s);
    }
    // "You may activate each of those abilities only once each turn.": the
    // abilities a `HasAbilitiesOf` said before it grants.
    if let Some(s) = p.attempt(|p| {
        if !p.t[..p.i]
            .iter()
            .any(|t| matches!(t, Tok::Word(w) if w == "ability" || w == "abilities"))
        {
            return None;
        }
        p.words("you may activate each of those abilities only once each turn")?;
        p.end_sentence()?;
        Some(vec![Static::GrantedAbilitiesLimit(Limit::TimesPerTurn(1))])
    }) {
        return Some(s);
    }
    // "X can't be greater than the number of players in the game." alone.
    if let Some(s) = p.attempt(|p| {
        let x = super::x_limit(p)?;
        p.end_sentence()?;
        Some(vec![Static::X(x)])
    }) {
        return Some(s);
    }
    // "Enchanted land is a 3/3 black Ooze creature with haste. It's still a
    // land.": a "becomes" that holds while the static does.
    if let Some(s) = p.attempt(|p| {
        let s = is_a(p)?;
        p.end_sentence()?;
        Some(s)
    }) {
        return Some(s);
    }
    // "You may exert this creature as it attacks. When you do, …" (CR
    // 701.43d), and Combat Celebrant's "If this creature hasn't been exerted
    // this turn, you may exert it as it attacks."
    if let Some(s) = p.attempt(|p| {
        let cond = p.attempt(|p| {
            p.word("if")?;
            let what = objects(p)?;
            p.words("hasn't been exerted this turn ,")?;
            let e = Event::Exerts {
                who: Player::You,
                what,
            };
            Some(Condition::Not(Box::new(Condition::DidThisTurn(Box::new(
                e,
            )))))
        });
        p.words("you may exert")?;
        let what = objects(p)?;
        p.word("as")?;
        p.one_of(&["it", "he", "she"])?;
        p.word("attacks")?;
        let then = p
            .attempt(|p| {
                p.end_sentence()?;
                if !p.at("when") {
                    return None;
                }
                effects(p)
            })
            .or_else(|| p.end_sentence().map(|_| Vec::new()))?;
        let s = Static::ExertAsAttacks { what, then };
        Some(vec![match cond {
            Some(cond) => Static::If {
                order: ClauseOrder::Leading,
                cond,
                then: vec![s],
            },
            None => s,
        }])
    }) {
        return Some(s);
    }
    // "Once each turn, you may cast …", "Once during each of your turns, you
    // may cast a creature spell from your graveyard."
    if let Some(s) = p.attempt(|p| {
        let yours = p.one_of(&["once during each of your turns ,", "once each turn ,"])?
            != "once each turn ,";
        let then = static_sentence(p)?;
        Some(vec![Static::Once { yours, then }])
    }) {
        return Some(s);
    }
    // "As this creature transforms into ~, you get an emblem with …".
    if let Some(s) = p.attempt(|p| {
        p.word("as")?;
        let what = objects(p)?;
        p.verb("transform")?;
        p.word("into")?;
        let into = objects(p)?;
        p.tok(&Tok::Comma)?;
        effects(p).map(|then| vec![Static::AsTransforms { what, into, then }])
    }) {
        return Some(s);
    }
    // "While an opponent is searching their library, they exile each card
    // they find. You may play those cards …": the sentences after it are
    // about what happens while it holds.
    if let Some(s) = p.attempt(|p| {
        p.word("while")?;
        let cond = condition(p)?;
        p.tok(&Tok::Comma)?;
        effects(p).map(|then| vec![Static::While { cond, then }])
    }) {
        return Some(s);
    }
    let s = alt!(p;
        // "This effect doesn't remove this Aura." (CR 702.16n)
        |p| {
            p.words("this effect doesn't remove")?;
            objects(p).map(|what| vec![Static::ProtectionDoesntRemove(what)])
        },
        |p| {
            let what = objects(p)?;
            let mut keywords = Vec::new();
            loop {
                let k = alt!(p;
                    |p| p.verb("saddle").map(|_| "saddle"),
                    |p| p.verb("crew").map(|_| "crew"),
                    |p| p.verb("station").map(|_| "station"),
                )?;
                keywords.push((k.to_string(), objects(p)?));
                if p.attempt(|p| p.word("and")).is_none() {
                    break;
                }
            }
            p.words("as though its power were")?;
            let by = amount(p)?;
            p.word("greater")?;
            Some(vec![Static::PowerGreaterFor { what, keywords, by }])
        },
        // "As long as this creature is paired with another creature, both
        // creatures have flying" (Wingcrafter), "… each of those creatures
        // gets +2/+2" (Druid's Familiar): soulbond's pair, this card and
        // the creature it is paired with ([soulbond-pair]).
        |p| {
            p.words("as long as")?;
            let what = objects(p)?;
            if what.quant != Quant::SelfRef {
                return None;
            }
            p.words("is paired with another creature ,")?;
            p.one_of(&["both creatures", "each of those creatures"])?;
            let pair = Objects { quant: Quant::PairedPair, filter: Filter::default() };
            let mut then = predicate_static(p, &pair)?;
            while let Some(more) = p.attempt(|p| {
                p.one_of(&[", and", ",", "and"])?;
                predicate_static(p, &pair)
            }) {
                then.extend(more);
            }
            Some(vec![Static::AsLongAs { order: ClauseOrder::Leading, cond: Condition::Paired(what), then }])
        },
        |p| {
            p.words("as long as")?;
            let cond = condition(p)?;
            p.tok(&Tok::Comma)?;
            // "As long as you have one or fewer cards in hand, if you would
            // draw one or more cards, …": a replacement while it holds.
            let then = alt!(p; replacement, is_a, static_joined)?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Leading, cond, then }])
        },
        // "During your turn, as long as ~ has one or more loyalty counters on
        // him, he's a 3/4 Ninja creature and has hexproof."
        |p| {
            p.words("during your turn , as long as")?;
            let cond = condition(p)?;
            p.tok(&Tok::Comma)?;
            let then = static_joined(p)?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Leading, cond: Condition::ItsYourTurn, then: vec![Static::AsLongAs { order: ClauseOrder::Leading, cond, then }] }])
        },
        |p| {
            p.words("during your turn ,")?;
            let then = static_joined(p)?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Leading, cond: Condition::ItsYourTurn, then }])
        },
        // "During your end step, Warrior tokens you control have …" (Zurgo,
        // Thunder's Decree), "During each opponent's end step, you may cast
        // spells as though they had flash" (Final-Word Phantom): while it
        // is that step ([during-step-static]).
        |p| {
            p.word("during")?;
            let step = alt!(p;
                |p| p.words("your end step").map(|_| Step::EndStep(Whose::Yours)),
                |p| p.words("each opponent 's end step").map(|_| Step::EndStep(Whose::EachOpponent)),
            )?;
            p.tok(&Tok::Comma)?;
            let then = static_joined(p)?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Leading, cond: Condition::InStep(step), then }])
        },
        // "During turns other than yours, this creature gets +0/+2" (Mesa
        // Lynx): while it isn't your turn ([turns-other-than-yours]).
        |p| {
            p.words("during turns other than yours ,")?;
            let then = static_joined(p)?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Leading, cond: Condition::NotYourTurn, then }])
        },
        // "During combat, players can't cast spells …" (Yuriko, Blade of the
        // Mighty): while it's the combat phase ([during-combat-static]).
        |p| {
            p.words("during combat ,")?;
            let then = static_joined(p)?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Leading, cond: Condition::DuringCombat, then }])
        },
        |p| {
            p.word("if")?;
            let cond = condition(p)?;
            p.tok(&Tok::Comma)?;
            // "If you control a creature, damage that would reduce your life
            // total …" (Worship): a replacement while it holds.
            let then = alt!(p; replacement, static_joined)?;
            Some(vec![Static::If { order: ClauseOrder::Leading, cond, then }])
        },
        |p| {
            let then = static_joined(p)?;
            p.words("during your turn")?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Trailing, cond: Condition::ItsYourTurn, then }])
        },
        // "Players can't cast spells during combat" (Basandra).
        |p| {
            let then = static_joined(p)?;
            p.words("during combat")?;
            Some(vec![Static::AsLongAs { order: ClauseOrder::Trailing, cond: Condition::DuringCombat, then }])
        },
        |p| {
            let then = static_joined(p)?;
            p.words("as long as")?;
            let cond = condition(p)?;
            if let Some(inside) = defending_player_inside(&then, &cond) {
                return Some(inside);
            }
            Some(vec![Static::AsLongAs { order: ClauseOrder::Trailing, cond, then }])
        },
        // "This land doesn't untap during your untap step if it has a
        // depletion counter on it" (Land Cap), "This creature can't block if
        // you control an untapped land" (Branded Brawlers): a restriction
        // while the condition holds, as the leading "If …," says it
        // ([static-trailing-if]). Only restrictions: a trailing "if" after
        // another static is left to the rules that read it.
        |p| {
            let then = static_joined(p)?;
            if !then.iter().all(|s| matches!(s, Static::Restrict { .. })) {
                return None;
            }
            p.word("if")?;
            let cond = condition(p)?;
            if let Some(inside) = defending_player_inside(&then, &cond) {
                return Some(inside);
            }
            Some(vec![Static::If { order: ClauseOrder::Trailing, cond, then }])
        },
        replacement,
        static_joined,
    )?;
    p.end_sentence()?;
    Some(s)
}

/// "This creature can't attack if defending player controls an untapped
/// land" (Branded Brawlers), "This creature can't be blocked as long as
/// defending player controls an artifact" (Bouncing Beebles): "defending
/// player" is the one player each attacking creature attacks (CR 802.2a),
/// and a restriction on attacking that player applies only to creatures
/// attacking them (CR 802.3a), so the condition goes inside each
/// restriction as the mirror "can't attack unless defending player …"
/// (Armored Galleon) already reads, `Unless(rule, Not(cond))`
/// ([defending-player-restriction]).
fn defending_player_inside(then: &[Static], cond: &Condition) -> Option<Vec<Static>> {
    if !cond.names_defending_player() {
        return None;
    }
    then.iter()
        .map(|s| match s {
            Static::Restrict { what, rule } => Some(Static::Restrict {
                what: what.clone(),
                rule: Restriction::Unless(
                    Box::new(rule.clone()),
                    Condition::Not(Box::new(cond.clone())),
                ),
            }),
            _ => None,
        })
        .collect()
}

/// "can't attack or block, and its activated abilities can't be activated".
/// "Enchanted land is a 3/3 black Ooze creature with haste. It's still a
/// land.", "As long as Grist isn't on the battlefield, it's a 1/1 Insect
/// creature in addition to its other types": a "becomes" that holds while
/// the static does.
fn is_a(p: &mut P) -> Option<Vec<Static>> {
    // "As long as Grist isn't on the battlefield, it's a 1/1 Insect
    // creature in addition to its other types": "it's" the subject and
    // verb, as for `AlsoIs`.
    let what = alt!(p;
        |p| p.word("it's").map(|_| antecedent()),
        |p| { let w = objects(p)?; p.one_of(&["is", "are"])?; Some(w) },
    )?;
    p.one_of(&["a", "an"])?;
    let pt = match p.peek()? {
        Tok::Pt(pt) if !pt.signed => *pt,
        _ => return None,
    };
    p.bump();
    let types = becomes_types(p);
    types
        .iter()
        .any(|a| *a == Adj::Type("creature".into()))
        .then_some(())?;
    let has = p
        .attempt(|p| {
            p.word("with")?;
            keyword_list(p)
        })
        .unwrap_or_default();
    let keeps = match p.attempt(keeps) {
        Some(k) => k,
        None => p
            .attempt(still)
            .unwrap_or_else(|| Keeps::implied_by(&types)),
    };
    // The sentence ends here; the caller reads its end.
    matches!(p.peek(), None | Some(Tok::Period)).then_some(())?;
    Some(vec![Static::IsA {
        what,
        pt,
        types,
        has,
        keeps,
    }])
}

pub(super) fn static_joined(p: &mut P) -> Option<Vec<Static>> {
    let mut v = static_body(p)?;
    while let Some(more) = p.attempt(|p| {
        p.one_of(&[", and", "and"])?;
        static_body(p)
    }) {
        v.extend(more);
    }
    Some(v)
}

/// What a replacement effect watches for, after "would".
pub(super) fn would(p: &mut P, what: &Objects) -> Option<Event> {
    alt!(p;
        |p| p.verb("die").map(|_| Event::Dies(what.clone())),
        |p| { p.words("be put into")?; let to = zone(p)?; p.word("from")?; let from = zone(p)?; Some(Event::PutInto { what: what.clone(), to, from }) },
        // "would be put into a graveyard": from anywhere, as the event says
        // in a trigger.
        |p| { p.words("be put into")?; let to = zone(p)?; Some(Event::PutInto { what: what.clone(), to, from: Zone::Anywhere }) },
        |p| p.words("leave the battlefield").map(|_| Event::Leaves { what: what.clone(), from: Zone::Battlefield }),
        // "If a source would deal damage to you or a permanent you control,
        // prevent half that damage" (Gisela): one recipient, either kind
        // ([recipient-or]). Only here, where nothing refers back to it.
        |p| {
            p.words("deal damage to you or")?;
            let o = objects(p)?;
            Some(Event::DealsDamageTo { what: what.clone(), to: vec![Recipient::Or(vec![Recipient::Player(Player::You), Recipient::Objects(o)])] })
        },
        |p| { p.words("deal damage to")?; let to = recipients(p)?; Some(Event::DealsDamageTo { what: what.clone(), to }) },
        // "If a source would deal 4 or more damage to a permanent or
        // player" (Divine Presence) ([damage-at-least]).
        |p| {
            p.word("deal")?;
            let n = number(p)?;
            p.words("or more damage to")?;
            let to = recipients(p)?;
            Some(Event::DamageAtLeast { n, event: Box::new(Event::DealsDamageTo { what: what.clone(), to }) })
        },
        |p| { p.words("deal noncombat damage to")?; let to = recipients(p)?; Some(Event::DealsNoncombatDamageTo { what: what.clone(), to }) },
        // "If this creature would deal combat damage to a player, it deals
        // double that damage to that player instead" (Charging Tuskodon):
        // the event a trigger reads the same words to ([combat-damage-would]).
        |p| {
            p.words("deal combat damage to")?;
            let to = recipients(p)?;
            Some(match <[Recipient; 1]>::try_from(to) {
                Ok([Recipient::Player(Player::APlayer)]) => Event::DealsCombatDamageToPlayer(what.clone()),
                Ok([to]) => Event::DealsCombatDamageTo { what: what.clone(), to },
                Err(v) => Event::DealsCombatDamageTo { what: what.clone(), to: Recipient::Or(v) },
            })
        },
        |p| p.words("deal combat damage").map(|_| Event::DealsCombatDamage(what.clone())),
        |p| p.words("deal damage").map(|_| Event::DealsDamage(what.clone())),
        |p| p.words("be dealt damage").map(|_| Event::IsDealtDamage(what.clone())),
        |p| { p.verb("enter")?; p.attempt(|p| p.words("the battlefield")); Some(Event::Enters { what: what.clone(), under: None, state: None }) },
    )
}

/// "one or more +1/+1 counters", "one or more counters".
pub(super) fn counters_phrase(p: &mut P) -> Option<(Quant, Option<CounterKind>)> {
    let n = quant(p)?;
    let kind = p.attempt(counter_kind);
    p.one_of(&["counters", "counter"])?;
    Some((n, kind))
}

/// "damage dealt to a planeswalker you control of the chosen type would
/// result in all loyalty counters on it being removed, instead all but one
/// of those counters are removed" (Deification), after "if": the counters
/// the damage removes are that many less one, so one stays
/// ([all-counters-removed-by-damage]).
fn damage_removes_all_counters(p: &mut P) -> Option<Vec<Static>> {
    p.words("damage dealt to")?;
    let to = objects(p)?;
    p.words("would result in all")?;
    let kind = counter_kind(p)?;
    p.words("counters on it being removed , instead all but one of those counters are removed")?;
    let it = Objects {
        quant: Quant::Unresolved(Hint::Antecedent),
        filter: Filter::default(),
    };
    Some(vec![Static::Replacement {
        event: Box::new(Event::DamageRemovesAllCounters {
            to,
            kind: kind.clone(),
        }),
        instead: vec![Effect::RemoveCounters {
            n: Amount::Minus(Box::new(Amount::ThatMany), Box::new(Amount::N(1))),
            kind,
            from: it,
        }],
    }])
}

/// "All damage that would be dealt to you is dealt to enchanted creature
/// instead" (Pariah): damage from any source to the first recipients,
/// redirected to the second (CR 614.9) ([damage-redirected]).
fn damage_redirected(p: &mut P) -> Option<Vec<Static>> {
    p.words("all damage that would be dealt to")?;
    let to = recipients(p)?;
    // "by unblocked creatures" (Veteran Bodyguard): the sources it covers.
    let by = p.attempt(|p| {
        p.word("by")?;
        objects(p)
    });
    p.words("is dealt to")?;
    let new = recipients(p)?;
    p.word("instead")?;
    let what = by.unwrap_or_else(|| Objects {
        quant: Quant::One,
        filter: Filter {
            kind: Some(Noun::Source),
            ..Filter::default()
        },
    });
    Some(vec![Static::Replacement {
        event: Box::new(Event::DealsDamageTo { what, to }),
        instead: vec![Effect::RedirectDamage(new)],
    }])
}

pub(super) fn replacement(p: &mut P) -> Option<Vec<Static>> {
    // "Damage that would reduce your life total to less than 1 reduces it
    // to 1 instead" ([damage-life-floor]), alone or after "If you control
    // a creature," (Worship) or "As long as you have 7 or more life,".
    if let Some((who, floor)) = p.attempt(damage_life_floor) {
        return Some(vec![Static::DamageLifeFloor { who, floor }]);
    }
    if let Some(s) = p.attempt(damage_redirected) {
        return Some(s);
    }
    // "The first time you would create one or more tokens each turn, you may
    // instead …" (Moonlit Meditation): the replacement applies to the first
    // such event of each turn only ([first-time-would]).
    let first = p.attempt(|p| p.words("the first time")).is_some();
    if !first {
        p.word("if")?;
        if let Some(s) = p.attempt(damage_removes_all_counters) {
            return Some(s);
        }
    }
    let event = alt!(p;
        // "If damage would be dealt to this creature" (Phantom Centaur):
        // all damage is dealt by a source (CR 120.1), so it is "a source
        // would deal damage to" ([damage-would-be-dealt]).
        |p| {
            let noncombat = p.attempt(|p| p.word("noncombat")).is_some();
            p.words("damage would be dealt to")?;
            let to = recipients(p)?;
            let what = Objects { quant: Quant::One, filter: Filter { kind: Some(Noun::Source), ..Filter::default() } };
            Some(if noncombat { Event::DealsNoncombatDamageTo { what, to } } else { Event::DealsDamageTo { what, to } })
        },
        // Tekuthal: "If you would proliferate, proliferate twice instead":
        // the keyword action a trigger reads as `Performs` ([performs-proliferate]).
        |p| {
            p.words("you would")?;
            p.verb("proliferate")?;
            Some(Event::Performs { who: Player::You, action: "proliferate".into() })
        },
        // Unpredictable Cyclone: "a cycling ability of another nonland card
        // would cause you to draw a card".
        |p| {
            p.words("a cycling ability of")?;
            let of = objects(p)?;
            p.words("would cause")?;
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.words("to draw a card")?;
            Some(Event::DrawsByCycling { who, of })
        },
        |p| {
            let by = alt!(p; actor, |p| p.word("you").map(|_| Actor::Player(Player::You)))?;
            p.words("would create")?;
            let what = objects(p)?;
            let under = p.attempt(|p| { p.word("under")?; let w = whose(p)?; p.word("control")?; Some(w) });
            Some(Event::Creates { by, what, under })
        },
        |p| {
            let what = objects(p)?;
            p.words("would be created")?;
            let under = p.attempt(|p| { p.word("under")?; let w = whose(p)?; p.word("control")?; Some(w) });
            Some(Event::Creates { by: Actor::Passive, what, under })
        },
        |p| {
            let by = p.attempt(|p| alt!(p; actor, |p| p.word("you").map(|_| Actor::Player(Player::You))));
            let (n, kind, on) = alt!(p;
                |p| { p.words("would put")?; let (n, kind) = counters_phrase(p)?; p.word("on")?; Some((n, kind, objects(p)?)) },
                |p| { let (n, kind) = counters_phrase(p)?; p.words("would be put on")?; Some((n, kind, objects(p)?)) },
            )?;
            Some(Event::CountersPut { by, counters: Event::counters(n, kind), on })
        },
        // "If a spell or ability an opponent controls causes you to discard
        // this card, put it onto the battlefield instead of putting it into
        // your graveyard" (Obstinate Baloth): no "would", since the discard
        // happens and only where the card goes is replaced.
        |p| {
            let by = objects(p)?;
            p.verb("cause")?;
            let who = player(p)?;
            p.words("to discard")?;
            let what = objects(p)?;
            Some(Event::CausedBy { by, event: Box::new(Event::Discards { who, what }) })
        },
        // "If you tap a permanent for mana, it produces three times as much
        // of that mana instead" (Nyxbloom Ancient), "If a land is tapped for
        // mana": no "would", since the replacement is on the mana it
        // produces ([produces-instead]).
        |p| {
            let who = player(p)?;
            p.verb("tap")?;
            let what = objects(p)?;
            p.words("for mana")?;
            Some(Event::TapsForMana { who, what })
        },
        |p| {
            let what = objects(p)?;
            p.words("is tapped for mana")?;
            Some(Event::TappedForMana(what))
        },
        // "If a land is tapped for two or more mana": no "would", since the
        // replacement is on the mana it produces.
        |p| {
            let what = objects(p)?;
            p.words("is tapped for")?;
            let n = number(p)?;
            p.words("or more mana")?;
            Some(Event::TappedForAtLeast { what, n })
        },
        |p| {
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.word("would")?;
            alt!(p;
                |p| p.words("draw one or more cards").map(|_| Event::DrawsOneOrMore(who.clone())),
                |p| p.words("mill one or more cards").map(|_| Event::MillsOneOrMore(who.clone())),
                |p| {
                    p.words("draw a card except the first one")?;
                    p.one_of(&["you draw in each of your draw steps", "they draw in each of their draw steps"])?;
                    Some(Event::DrawsExceptFirstInDrawStep(who.clone()))
                },
                |p| p.words("draw a card").map(|_| Event::Draws(who.clone())),
                |p| p.words("gain life").map(|_| Event::GainsLife(who.clone())),
                |p| p.words("lose life").map(|_| Event::LosesLife(who.clone())),
                // [unspent-mana-becomes].
                |p| p.words("lose unspent mana").map(|_| Event::LosesUnspentMana(who.clone())),
                |p| p.words("begin an extra turn").map(|_| Event::BeginsExtraTurn(who.clone())),
                // "If an opponent would search a library" (Aven
                // Mindcensor) ([search-portion]).
                |p| did(p, who.clone()).filter(|e| matches!(e, Event::Searches { .. })),
            )
        },
        |p| { let what = objects(p)?; p.word("would")?; would(p, &what) },
    )?;
    // "If you would draw a card while your library has no cards in it".
    let event = match p.attempt(|p| {
        alt!(p;
            |p| { p.word("while")?; condition(p) },
            // "If an opponent would lose life during your turn".
            |p| p.words("during your turn").map(|_| Condition::ItsYourTurn),
        )
    }) {
        Some(cond) => Event::While {
            event: Box::new(event),
            cond: Box::new(cond),
        },
        None => event,
    };
    // "If a nontoken creature would enter and it wasn't cast".
    let event = match p.attempt(|p| {
        p.word("and")?;
        condition(p)
    }) {
        Some(cond) => Event::AndIf {
            event: Box::new(event),
            cond: Box::new(cond),
        },
        None => event,
    };
    let event = if first {
        p.words("each turn")?;
        Event::FirstTimeEachTurn(Box::new(event))
    } else {
        event
    };
    p.tok(&Tok::Comma)?;
    // "instead create one of each" (Academy Manufactor): that many of each
    // predefined token the event names ([one-of-each]).
    if let Some(instead) = p.attempt(|p| {
        p.words("instead create one of each")?;
        one_of_each(&event, &Player::You)
    }) {
        return Some(vec![Static::Replacement {
            event: Box::new(event),
            instead,
        }]);
    }
    // "you may instead choose land or nonland and reveal cards …" (Abundance):
    // the option replaces the event, and the sentences after an until-found
    // reveal are part of it ([may-instead]).
    if let Some(mut then) = p.attempt(|p| {
        p.words("you may instead")?;
        clauses(p)
    }) {
        if then.iter().any(|e| matches!(e, Effect::UntilFound { .. })) {
            while let Some(more) = p.attempt(|p| {
                p.tok(&Tok::Period)?;
                p.attempt(|p| p.word("then"));
                clauses(p)
            }) {
                then.extend(more);
            }
        }
        let mut instead = vec![Effect::May {
            who: Player::You,
            then,
        }];
        created_as(&event, &mut instead);
        return Some(vec![Static::Replacement {
            event: Box::new(event),
            instead,
        }]);
    }
    // "that player searches the top four cards of that library instead"
    // (Aven Mindcensor): the search the event names, of part of its
    // library (CR 701.23f) ([search-portion]).
    if matches!(event, Event::Searches { .. }) {
        if let Some(n) = p.attempt(|p| {
            p.words("that player searches the top")?;
            let n = amount(p)?;
            p.words("cards of that library instead")?;
            Some(n)
        }) {
            return Some(vec![Static::Replacement {
                event: Box::new(event),
                instead: vec![Effect::SearchesTopCards(n)],
            }]);
        }
    }
    // "that mana becomes colorless instead" (Horizon Stone), "… becomes red
    // instead" (Ozai): the mana stays, of that type ([unspent-mana-becomes]).
    if matches!(event, Event::LosesUnspentMana(_)) {
        if let Some(to) = p.attempt(|p| {
            p.words("that mana becomes")?;
            let to = match super::objects::color_word(p.peek_word()?)? {
                Color::Colorless => ManaType::Colorless,
                Color::Multicolored | Color::Monocolored => return None,
                c => ManaType::Color(c),
            };
            p.bump();
            p.word("instead")?;
            Some(to)
        }) {
            return Some(vec![Static::Replacement {
                event: Box::new(event),
                instead: vec![Effect::ManaBecomes(to)],
            }]);
        }
    }
    // "instead" may lead or trail; either way the clauses replace the event.
    p.attempt(|p| p.word("instead"));
    let mut instead = clauses(p)?;
    p.attempt(|p| p.word("instead"));
    // "… you may discard a land card instead. If you do, …. If you don't, …"
    // "If a creature an opponent controls would die, exile it instead. When
    // you do, create a 2/2 green Wolf creature token" (Head of the Hunt):
    // a reflexive trigger on the replacing exile, part of what replaces the
    // event ([replacement-when-you-do]); an "If you do" after it is inside
    // it (Valentin, Dean of the Vein).
    while let Some(more) = p.attempt(|p| {
        p.tok(&Tok::Period)?;
        if !matches!(p.peek_word(), Some("if" | "when")) {
            return None;
        }
        let c = clause(p)?;
        matches!(
            c.first(),
            Some(Effect::IfYouDo(_) | Effect::IfYouDont(_) | Effect::WhenYouDo(_))
        )
        .then_some(c)
    }) {
        match (instead.last_mut(), &more[..]) {
            (Some(Effect::WhenYouDo(v)), [Effect::IfYouDo(_) | Effect::IfYouDont(_), ..]) => {
                v.extend(more)
            }
            _ => instead.extend(more),
        }
    }
    // "instead exile cards from the top of your library until you exile a
    // card …. You may cast that card …. Then put the exiled cards that
    // weren't cast this way on the bottom …": what is done with the cards
    // found is part of what replaces the event.
    if matches!(instead.first(), Some(Effect::UntilFound { .. })) {
        while let Some(more) = p.attempt(|p| {
            p.tok(&Tok::Period)?;
            p.attempt(|p| p.word("then"));
            clauses(p)
        }) {
            instead.extend(more);
        }
    }
    // "prevent that damage. Remove a +1/+1 counter from this creature"
    // (Phantom Centaur): the rest of a prevention effect, done right after
    // the damage is prevented (CR 615.5) ([prevention-rest]).
    if instead == [Effect::PreventThatDamage] {
        while let Some(more) = p.attempt(|p| {
            p.tok(&Tok::Period)?;
            // "When damage is prevented this way, …" is a reflexive
            // trigger, not the effect's rest.
            if matches!(p.peek_word(), Some("when" | "whenever" | "if")) {
                return None;
            }
            clauses(p)
        }) {
            instead.extend(more);
        }
    }
    created_as(&event, &mut instead);
    Some(vec![Static::Replacement {
        event: Box::new(event),
        instead,
    }])
}

/// "If you would create one or more tokens, you may instead create that
/// many 2/2 green Cat creature tokens with haste or …" (Jinnie Fay), "If you
/// would create a Fish token, create a 3/3 blue Shark creature token
/// instead" (Fisher's Talent): the creating player's own "create" replaces
/// what the tokens are, not the tokens; they are still created by the
/// creating effect, each as the named token ([tokens-created-as]). "That
/// many", or a lone "a" when the event names one token; one creation alone,
/// so Bilbo's "a Food token and a Treasure token" stays two creations.
fn created_as(event: &Event, instead: &mut [Effect]) {
    let Event::Creates {
        by: Actor::Player(by),
        what,
        ..
    } = event
    else {
        return;
    };
    if what.filter.kind != Some(Noun::Token) {
        return;
    }
    let one = what.quant == Quant::One;
    fn as_those(e: &mut Effect, by: &Player, one: bool) -> bool {
        match e {
            Effect::Create { who, n, token }
                if who == by && (*n == Amount::ThatMany || (one && *n == Amount::N(1))) =>
            {
                *e = Effect::CreateThoseAs {
                    by: Actor::Player(by.clone()),
                    n: Amount::ThatMany,
                    token: token.clone(),
                };
                true
            }
            Effect::Or(es) if !one => {
                let mut t = es.clone();
                (t.iter_mut().all(|e| as_those(e, by, one)))
                    .then(|| *es = t)
                    .is_some()
            }
            _ => false,
        }
    }
    match instead {
        [Effect::May { who, then }] if who == by && then.len() == 1 => {
            as_those(&mut then[0], by, one);
        }
        [e] => {
            as_those(e, by, one);
        }
        _ => {}
    }
}

pub(super) fn static_body(p: &mut P) -> Option<Vec<Static>> {
    if let Some(s) = p.attempt(static_body_first) {
        return Some(s);
    }
    if let Some(s) = p.attempt(static_body_base) {
        return Some(s);
    }
    p.attempt(static_body_more)
}

fn static_body_base(p: &mut P) -> Option<Vec<Static>> {
    alt!(p;
        |p| p.words("you may cast this spell without paying its mana cost").map(|_| vec![Static::CastWithoutPaying]),
        // "No more than one creature can attack each combat", "… can
        // attack you each combat" ([no-more-than-declared]).
        |p| {
            p.words("no more than")?;
            let n = number(p)?;
            p.one_of(&["creature", "creatures"])?;
            p.word("can")?;
            let decl = alt!(p;
                |p| { p.word("attack")?; let at = p.attempt(recipient); Some(Declaration::Attackers { at }) },
                |p| p.word("block").map(|_| Declaration::Blockers),
            )?;
            p.words("each combat")?;
            Some(vec![Static::AtMostDeclared { n, decl }])
        },
        |p| {
            p.words("if a triggered ability of")?;
            let of = objects(p)?;
            p.one_of(&["triggers , it triggers an additional time", "triggers , that ability triggers an additional time"])?;
            Some(vec![Static::AdditionalTrigger { of, cause: None }])
        },
        |p| {
            p.word("if")?;
            let what = objects(p)?;
            // "a creature entering", "a creature attacking"; "entering the
            // battlefield" is the same event (CR glossary, "enters").
            let cause = cause_gerund(p, &what)?;
            p.words("causes a triggered ability of")?;
            let of = objects(p)?;
            p.words("to trigger , that ability triggers an additional time")?;
            Some(vec![Static::AdditionalTrigger { of, cause: Some(cause) }])
        },
        |p| {
            // "As long as enchanted permanent is a Vehicle, it's a creature in
            // addition to its other types": "it's" is the subject and verb.
            let what = alt!(p;
                |p| p.word("it's").map(|_| antecedent()),
                |p| { let w = objects(p)?; p.one_of(&["is", "are"])?; Some(w) },
            )?;
            let types = alt!(p;
                |p| p.one_of(&["the chosen type", "the chosen creature type"]).map(|_| TypeSet::Chosen),
                |p| p.words("every basic land type").map(|_| TypeSet::EveryBasicLandType),
                |p| p.words("every nonbasic land type").map(|_| TypeSet::EveryNonbasicLandType),
                |p| { p.attempt(|p| p.one_of(&["a", "an"])); group(p).map(TypeSet::Listed) },
            )?;
            p.one_of(&["in addition to its other types", "in addition to its other land types", "in addition to their other types", "in addition to their other land types", "in addition to its other creature types", "in addition to their other creature types"])?;
            // "… in addition to its other types and has "…"": a second
            // predicate of the same subject, which the predicate list reads.
            if p.peek_word() == Some("and") && matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if w == "has" || w == "have") {
                return None;
            }
            Some(vec![Static::AlsoIs { what, types }])
        },
        // "Creatures you control are every creature type": with no "in
        // addition", the new types replace the old (CR 205.1b).
        |p| {
            // "As long as ~ has a slumber counter on it, it's a land"
            // (Arixmethes): "it's" is the subject and verb, as for `AlsoIs`.
            let what = alt!(p;
                |p| p.word("it's").map(|_| antecedent()),
                |p| { let w = objects(p)?; p.one_of(&["is", "are"])?; Some(w) },
            )?;
            let types = alt!(p;
                |p| p.one_of(&["every creature type", "all creature types"]).map(|_| TypeSet::EveryCreatureType),
                // "Enchanted land is the chosen type" (Phantasmal Terrain):
                // a subtype chosen as it entered, replacing the subtypes of
                // its set as a named one does ([nth-chosen-type]).
                |p| p.one_of(&["the chosen type", "the chosen creature type"]).map(|_| TypeSet::Chosen),
                // "This creature is the chosen color" (Alloy Golem): its color
                // is the one chosen, replacing its others (CR 105.3)
                // ([is-chosen-color]).
                |p| p.words("the chosen color").map(|_| TypeSet::ChosenColor),
                |p| { p.word("the")?; let n = first_or_second(p)?; p.words("chosen type").map(|_| TypeSet::NthChosen(n)) },
                |p| p.words("every basic land type").map(|_| TypeSet::EveryBasicLandType),
                |p| p.words("every nonbasic land type").map(|_| TypeSet::EveryNonbasicLandType),
                |p| {
                    p.attempt(|p| p.one_of(&["a", "an"]));
                    // Only what a card's type line and color say: "is
                    // attacking" is a condition, not a static.
                    let g = group(p).filter(|g| g.iter().all(|a| matches!(a, Adj::Type(_) | Adj::Subtype(_) | Adj::Supertype(_) | Adj::Color(_))))?;
                    // "Nonbasic lands are Mountains": subtypes replace only
                    // their own set (CR 205.1a, 305.7).
                    Some(set_of(g))
                },
            )?;
            // "is a colorless land with "…"": the predicate list reads what
            // the new object has.
            // "is a Wizard in addition to its other types and has …": the
            // types are added, which the rule before or the predicate list reads.
            if matches!(p.peek_word(), Some("with" | "in")) { return None; }
            Some(vec![is_static(what, types)])
        },
        |p| {
            p.words("you may play")?;
            let n = amount_a(p)?;
            p.word("additional")?;
            p.one_of(&["lands", "land"])?;
            p.words("on each of your turns")?;
            Some(vec![Static::ExtraLand(n)])
        },
        // "Your life total can't change. (You can't gain or lose life. …)"
        // (Platinum Emperion): the reminder text's two rules
        // ([life-total-cant-change]).
        |p| {
            let who = super::objects::whose(p)?;
            p.words("life total can't change")?;
            Some(vec![Static::PlayerRestrict { who, rules: vec![PlayerRule::CantGainLife, PlayerRule::CantLoseLife] }])
        },
        // "Each player who has cast a nonartifact spell this turn can't
        // cast additional nonartifact spells" (Ethersworn Canonist): no more
        // than one such spell each turn ([cast-additional]).
        |p| {
            p.words("each player who has cast")?;
            p.one_of(&["a", "an"])?;
            let what = filter(p)?;
            p.words("this turn can't cast additional")?;
            (filter(p)? == what).then_some(())?;
            Some(vec![Static::PlayerRestrict {
                who: Player::Each,
                rules: vec![PlayerRule::CantCastMoreThanEachTurn { n: 1, what }],
            }])
        },
        // "All damage is dealt to you as though its source had infect"
        // (Phyrexian Unlife) ([damage-as-though-had]).
        |p| {
            p.words("all damage is dealt")?;
            let to = p.attempt(|p| {
                p.word("to")?;
                player(p)
            });
            p.words("as though its source had")?;
            let keyword = super::keywords::keyword(p)?;
            Some(vec![Static::DamageAsThoughSourceHad { to, keyword }])
        },
        // "You don't lose the game for having 0 or less life" (Phyrexian
        // Unlife, Lich) ([no-loss-at-zero-life]).
        |p| {
            let who = player(p)?;
            p.one_of(&["don't", "doesn't"])?;
            p.words("lose the game for having")?;
            (number(p)? == 0).then_some(())?;
            p.words("or less life")?;
            Some(vec![Static::PlayerRestrict { who, rules: vec![PlayerRule::NoLossForZeroLife] }])
        },
        |p| {
            let who = player(p)?;
            let mut rules = vec![player_rule(p)?];
            while let Some(r) = p.attempt(|p| { p.word("or")?; player_rule_bare(p) }) {
                rules.push(r);
            }
            if shared_qualifier(&rules) {
                return None;
            }
            let mut v = vec![Static::PlayerRestrict { who, rules }];
            // "You can't lose the game and your opponents can't win the
            // game": two players' rules in one sentence ([cant-lose-win]).
            if let Some(s) = p.attempt(|p| {
                p.word("and")?;
                let who = player(p)?;
                Some(Static::PlayerRestrict { who, rules: vec![player_rule(p)?] })
            }) {
                v.push(s);
            }
            Some(v)
        },
        |p| {
            p.word("untap")?;
            let what = objects(p)?;
            p.word("during")?;
            let step = step(p)?;
            Some(vec![Static::UntapDuring { what, step }])
        },
        |p| {
            let who = alt!(p;
                |p| p.words("you have").map(|_| Player::You),
                |p| p.words("players have").map(|_| Player::Each),
            )?;
            p.words("no maximum hand size")?;
            Some(vec![Static::NoMaxHandSize(who)])
        },
        |p| { p.words("you have")?; keyword_list(p).map(|k| vec![Static::YouHave(k)]) },
        // "You and creatures you control have protection from the chosen card
        // type" (Serra's Emissary): the player has it, and so do the
        // permanents ([you-and-have]).
        |p| {
            p.words("you and")?;
            let what = objects(p)?;
            p.word("have")?;
            let k = keyword_list(p)?;
            Some(vec![Static::YouHave(k.clone()), Static::Modify { what, pt: None, has: k, per: None }])
        },
        // "You, planeswalkers you control, and other creatures you control
        // have hexproof" (Shalai, Voice of Plenty): a list of three or more,
        // each permanent group with the keywords as the pair above
        // ([you-and-have]).
        |p| {
            p.word("you")?;
            p.tok(&Tok::Comma)?;
            let mut whats = vec![objects(p)?];
            loop {
                p.tok(&Tok::Comma)?;
                let last = p.attempt(|p| p.word("and")).is_some();
                whats.push(objects(p)?);
                if last {
                    break;
                }
            }
            p.word("have")?;
            let k = keyword_list(p)?;
            let mut v = vec![Static::YouHave(k.clone())];
            v.extend(whats.into_iter().map(|what| Static::Modify { what, pt: None, has: k.clone(), per: None }));
            Some(v)
        },
        |p| p.words("~ can be your commander").map(|_| vec![Static::CanBeCommander]),
        |p| {
            p.words("a deck can have")?;
            let n = alt!(p;
                |p| p.words("any number of").map(|_| None),
                |p| { p.words("up to")?; number(p).map(Some) },
            )?;
            p.words("cards named ~")?;
            Some(vec![Static::DeckCanHave(n)])
        },
        |p| p.words("you may look at the top card of your library any time").map(|_| vec![Static::LookAtTopAnyTime]),
        // "You may look at cards exiled with this creature" (Grimoire
        // Thief, Bane Alley Broker): the cards this permanent exiled face
        // down (CR 607.2a), looked at any time ([look-at-exiled-with]).
        |p| {
            p.words("you may look at")?;
            // "look at the cards exiled with this enchantment" (Colfenor's
            // Plans) is all of them, as [exiled-with-it] reads "the".
            let the = p.attempt(|p| p.word("the")).is_some();
            let mut what = objects(p)?;
            if the {
                what.quant = Quant::All;
            }
            let linked = matches!(what.quant, Quant::Plural | Quant::All)
                && what.filter.kind == Some(Noun::Card)
                && what.filter.alts.is_empty()
                && matches!(what.filter.posts.as_slice(), [Post::ExiledWith(s)] if s.quant == Quant::SelfRef);
            // "You may look at face-down creatures you don't control any
            // time" (Keeper of the Lens, Found Footage).
            let face_down = !the
                && what.quant == Quant::Plural
                && what.filter.alts.len() == 1
                && what.filter.alts[0].contains(&Adj::State(State::FaceDown));
            if face_down {
                p.words("any time")?;
                return Some(vec![Static::LookAt { who: Player::You, what }]);
            }
            if !linked {
                return None;
            }
            let mut v = vec![Static::LookAt { who: Player::You, what }];
            // "…, and you may play lands and cast spells from among those
            // cards" (Kheru Mind-Eater, Colfenor's Plans): the cards looked
            // at, a reference back to them.
            if p.attempt(|p| p.words(", and you may play lands and cast spells from among those cards")).is_some() {
                let from = |kind: Filter| Objects {
                    quant: Quant::Plural,
                    filter: Filter { posts: vec![Post::pool()], ..kind },
                };
                v.push(Static::PlayFrom {
                    verb: CastVerb::Play,
                    what: from(Filter { alts: vec![vec![Adj::Type("land".into())]], ..Filter::default() }),
                    zone: Zone::Exile,
                });
                v.push(Static::PlayFrom {
                    verb: CastVerb::Cast,
                    what: from(Filter { kind: Some(Noun::Spell), ..Filter::default() }),
                    zone: Zone::Exile,
                });
            }
            Some(v)
        },
        |p| {
            p.words("as an additional cost to cast this spell ,")?;
            let mut c = costs(p)?;
            let mut alts = Vec::new();
            while let Some(more) = p.attempt(|p| { p.word("or")?; costs(p) }) {
                alts.push(more);
            }
            if !alts.is_empty() {
                // One alternative is several costs only if written as one: keep
                // each alternative a single cost, or the "or" is ambiguous.
                if c.len() != 1 || alts.iter().any(|a| a.len() != 1) { return None; }
                c.extend(alts.into_iter().flatten());
                c = vec![Cost::OneOf(c)];
            }
            Some(vec![Static::AdditionalCost(c)])
        },
        // "Any player may pay {2} for that player to ignore this effect
        // until end of turn" (Leonin Arbiter, CR 116.2d).
        |p| {
            let who = alt!(p;
                |p| { p.word("any")?; p.word("player").map(|_| Player::Each) },
                player,
            )?;
            p.word("may")?;
            let cost = costs(p)?;
            p.words("for that player to ignore this effect")?;
            let dur = duration(p)?;
            Some(vec![Static::IgnoreThisEffect { who, cost, dur }])
        },
        |p| {
            p.words("you may")?;
            let c = costs(p)?;
            p.words("rather than pay this spell 's mana cost")?;
            // "… if there are thirteen or more creatures on the battlefield".
            Some(vec![match p.attempt(|p| { p.word("if")?; condition(p) }) {
                Some(cond) => Static::If { order: ClauseOrder::Trailing, cond, then: vec![Static::AlternativeCost(c)] },
                None => Static::AlternativeCost(c),
            }])
        },
        |p| {
            let who = p.attempt(|p| alt!(p;
                |p| p.word("players").map(|_| Player::Each),
                |p| p.word("you").map(|_| Player::You),
            ));
            p.words("play with the top card of")?;
            let whose = whose(p)?;
            p.one_of(&["library", "libraries"])?;
            p.word("revealed")?;
            // The players who play so are the libraries' owners.
            if who.as_ref().is_some_and(|w| *w == Player::Each) != (whose == Player::That) { return None; }
            Some(vec![Static::PlayWithTopRevealed(who.unwrap_or(whose))])
        },
        // "Players play with their hands revealed" (Revelation), "Your
        // opponents play with their hands revealed" (Telepathy), "Play with
        // your hand revealed" (Enduring Renewal): each such player's own
        // hand ([play-with-hand-revealed]).
        |p| {
            if !p.next_words_are(&["play", "with"]) && !p.next_words_are(&["players", "play", "with"]) && !p.next_words_are(&["your", "opponents", "play", "with"]) { return None; }
            let who = alt!(p;
                |p| p.words("players play with their hands revealed").map(|_| Player::Each),
                |p| p.words("your opponents play with their hands revealed").map(|_| Player::EachOpponent),
                |p| p.words("play with your hand revealed").map(|_| Player::You),
            )?;
            Some(vec![Static::PlayWithHandRevealed(who)])
        },
        |p| { p.word("skip")?; step(p).map(|s| vec![Static::SkipStep(s)]) },
        // "Players skip their untap steps" (Stasis): every untap step is
        // skipped, each player's own ([players-skip]).
        |p| { p.words("players skip their untap steps")?; Some(vec![Static::SkipStep(Step::Untap(Whose::Each))]) },
        // "You control your opponents while they're searching their libraries."
        |p| {
            p.words("you control")?;
            let who = player(p)?;
            p.word("while")?;
            let cond = condition(p)?;
            // "while they're searching their libraries": each opponent while that
            // one searches, not every opponent while some "that" player does.
            if who == Player::EachOpponent && cond == (Condition::Searching { who: Player::That, zone: Zone::Library(Player::That) }) {
                let cond = Condition::Searching { who: Player::AnOpponent, zone: Zone::Library(Player::That) };
                return Some(vec![Static::AsLongAs { order: ClauseOrder::Trailing, cond, then: vec![Static::ControlPlayer(Player::That)] }]);
            }
            Some(vec![Static::AsLongAs { order: ClauseOrder::Trailing, cond, then: vec![Static::ControlPlayer(who)] }])
        },
        |p| { p.words("you control")?; objects(p).map(|o| vec![Static::Control(o)]) },
        |p| {
            // "Any player may cast Sliver spells as though they had flash" (Quick
            // Sliver): each player may ([any-player-may]).
            let who = alt!(p;
                |p| p.words("you may cast").map(|_| Player::You),
                |p| p.words("any player may cast").map(|_| Player::Each),
            )?;
            let mut what = objects(p)?;
            // "colorless spells and artifact spells": two kinds, one list.
            if let Some(more) = p.attempt(|p| { p.word("and")?; objects(p) }) {
                if what.quant != Quant::Plural || more.quant != Quant::Plural || what.filter.or.is_some() { return None; }
                what.filter.or = Some(Box::new(more.filter));
            }
            p.one_of(&["as though they had flash", "as though it had flash"])?;
            // "if you pay {2} more to cast it", "if you behold a Dragon as an
            // additional cost to cast it": a cost for the permission.
            if let Some(cost) = p.attempt(|p| {
                p.words("if you")?;
                alt!(p;
                    |p| { p.word("pay")?; let m = mana(p)?; p.words("more to cast it")?; Some(vec![Cost::Mana(m)]) },
                    |p| { let c = costs(p)?; p.words("as an additional cost to cast it")?; Some(c) },
                )
            }) {
                if who != Player::You { return None; }
                return Some(vec![Static::CastAsThoughFlashFor { what, cost }]);
            }
            let cast = Static::CastAsThoughFlash { who, what };
            // "You may cast this spell as though it had flash if you control
            // a Human": the permission only while the condition holds.
            Some(vec![match p.attempt(|p| { p.word("if")?; condition(p) }) {
                Some(cond) => Static::If { order: ClauseOrder::Trailing, cond, then: vec![cast] },
                None => cast,
            }])
        },
        // "Cycling abilities you activate cost {2} less to activate".
        |p| {
            let kind = match descriptor(p)? { Adj::Ability(k) => k, _ => return None };
            p.word("abilities")?;
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            p.verb("activate")?;
            // "Equip abilities you activate that target this creature".
            let targeting = p.attempt(|p| { p.words("that target")?; objects(p) });
            p.verb("cost")?;
            let by = mana(p)?;
            let less = p.one_of(&["less", "more"])? == "less";
            p.words("to activate")?;
            Some(vec![Static::ActivatedCostChange { kind, who, targeting, by, less }])
        },
        // "Activated abilities of artifacts you control cost {1} less to
        // activate".
        |p| {
            let kind = match descriptor(p)? { Adj::Ability(k) => k, _ => return None };
            p.words("abilities of")?;
            let mut of = objects(p)?;
            // "… of Equipment you control that target this creature": the
            // abilities target, not the Equipment.
            let mut targeting = None;
            if let Some(i) = of.filter.posts.iter().position(|q| matches!(q, Post::Targets(_))) {
                if i + 1 != of.filter.posts.len() || of.filter.or.is_some() { return None; }
                let Some(Post::Targets(t)) = of.filter.posts.pop() else { return None };
                targeting = Some(*t);
            }
            p.verb("cost")?;
            // "Mana abilities of this land cost an additional 1 life to
            // activate" (Thran Portal), "… cost an additional "Sacrifice a
            // land" to activate": an additional cost, not an increase.
            if let Some(cost) = p.attempt(|p| {
                p.words("an additional")?;
                let cost = alt!(p;
                    |p| { let n = amount(p)?; p.word("life")?; Some(vec![Cost::PayLife(n)]) },
                    |p| { p.tok(&Tok::Quote)?; let c = costs(p)?; p.tok(&Tok::Quote)?; Some(c) },
                )?;
                p.words("to activate")?;
                Some(cost)
            }) {
                if targeting.is_some() { return None; }
                return Some(vec![Static::AbilityAdditionalCost { kind, of, cost }]);
            }
            let by = mana(p)?;
            let less = p.one_of(&["less", "more"])? == "less";
            p.words("to activate")?;
            let floor = less
                && p.attempt(|p| {
                    p.end_sentence()?;
                    p.words("this effect can't reduce the mana in that cost to less than one mana")
                })
                .is_some();
            let shift = match (less, floor) {
                (false, _) => CostShift::More,
                (true, false) => CostShift::Less,
                (true, true) => CostShift::LessToAtLeastOne,
            };
            Some(vec![Static::AbilityCostChange { kind, of, targeting, by, shift }])
        },
        // "Counters can't be put on artifacts, creatures, enchantments, or
        // lands" (Solemnity, [counters-cant-be-put]): the objects that can't
        // have counters put on them, said passively.
        |p| {
            p.words("counters can't be put on")?;
            let what = objects(p)?;
            (what.quant == Quant::Plural).then(|| vec![Static::Restrict { what, rule: Restriction::CantHaveCountersPut }])
        },
        // "Activated abilities of artifacts your opponents control can't be
        // activated", perhaps "unless they're mana abilities".
        |p| {
            p.words("activated abilities of")?;
            let what = objects(p)?;
            p.words("can't be activated")?;
            let rule = match p.attempt(|p| p.words("unless they're mana abilities")) {
                Some(_) => Restriction::NoNonManaActivatedAbilities,
                None => Restriction::NoActivatedAbilities,
            };
            Some(vec![Static::Restrict { what, rule }])
        },
        // "Enchanted creature's activated abilities can't be activated"
        // (Detainment Spell): the same rule, its objects said as the
        // abilities' owner ([possessive-activated-abilities]).
        |p| {
            let what = objects(p)?;
            p.tok(&Tok::Possessive)?;
            p.words("activated abilities can't be activated")?;
            let rule = match p.attempt(|p| p.words("unless they're mana abilities")) {
                Some(_) => Restriction::NoNonManaActivatedAbilities,
                None => Restriction::NoActivatedAbilities,
            };
            Some(vec![Static::Restrict { what, rule }])
        },
        |p| {
            p.words("you may activate abilities of")?;
            let what = objects(p)?;
            p.words("as though")?;
            // "those creatures": the objects just named.
            if pronoun(p)?.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
            p.words("had haste")?;
            Some(vec![Static::ActivateAsThoughHaste(what)])
        },
        // "You may have this creature assign its combat damage as though it
        // weren't blocked", "For each non-Human creature you control, you
        // may have that creature assign …", "Enchanted creature's controller
        // may have it assign …".
        |p| {
            let what = alt!(p;
                |p| { p.words("you may have")?; let what = objects(p)?; p.word("assign")?; Some(what) },
                |p| {
                    p.words("for each")?;
                    let what = objects(p)?;
                    p.words(", you may have that creature assign")?;
                    Some(what)
                },
                |p| {
                    let what = objects(p)?;
                    p.words("'s controller may have it assign")?;
                    Some(what)
                },
            )?;
            p.words("its combat damage as though it weren't blocked")?;
            Some(vec![Static::AssignAsThoughUnblocked(what)])
        },
        // "Humans you control have each of the chosen abilities" (Greymond).
        |p| {
            let what = objects(p)?;
            p.one_of(&["have", "has"])?;
            p.words("each of the chosen abilities")?;
            Some(vec![Static::HasChosenAbilities(what)])
        },
        // "you may pay {0} rather than pay cycling costs", "… the equip cost of
        // the first equip ability you activate each turn" (Bruenor).
        |p| {
            p.words("you may pay")?;
            let cost = costs(p)?;
            p.words("rather than pay")?;
            let (keyword, first) = alt!(p;
                |p| { let k = p.peek_word().filter(|w| *w == "cycling" || *w == "equip")?.to_string(); p.bump(); p.word("costs")?; Some((k, None)) },
                |p| {
                    p.word("the")?;
                    let k = p.peek_word().filter(|w| *w == "cycling" || *w == "equip")?.to_string();
                    p.bump();
                    p.words("cost of the first")?;
                    if k == "cycling" { p.words("card you cycle")?; } else { p.words("equip ability you activate")?; }
                    let each = alt!(p;
                        |p| p.words("each turn").map(|_| EachTurn::Turn),
                        |p| p.words("during each of your turns").map(|_| EachTurn::YourTurn),
                    )?;
                    Some((k, Some(each)))
                },
            )?;
            Some(vec![Static::KeywordCostPaying { keyword, cost, first }])
        },
        // "You may remove a loyalty counter from a planeswalker you control
        // rather than pay ~'s crew cost" (Heart of Kiran).
        |p| {
            p.words("you may")?;
            let cost = costs(p)?;
            p.words("rather than pay ~ 's")?;
            p.words("crew cost")?;
            Some(vec![Static::OwnKeywordCostPaying { keyword: "crew".into(), cost }])
        },
        // "For each {B} in a cost, you may pay 2 life rather than pay that
        // mana" (K'rrik).
        |p| {
            p.words("for each")?;
            let m = mana(p)?;
            (m.0.len() == 1).then_some(())?;
            p.words("in a cost")?;
            p.tok(&Tok::Comma)?;
            p.words("you may pay")?;
            let life = amount(p)?;
            p.words("life rather than pay that mana")?;
            Some(vec![Static::LifeForMana { mana: m, life }])
        },
        // "If you casting or copying an instant or sorcery spell causes a
        // triggered ability of a permanent you control to trigger, …".
        |p| {
            p.word("if")?;
            let who = alt!(p; |p| p.word("you").map(|_| Player::You), player_simple)?;
            // "If a player drawing a card causes …" (Krang), "If you gaining
            // life causes …" (Dr. Beverly Crusher): an event with no object.
            if let Some(cause) = p.attempt(|p| alt!(p;
                |p| p.words("drawing a card").map(|_| Event::Draws(who.clone())),
                |p| p.words("gaining life").map(|_| Event::GainsLife(who.clone())),
            )) {
                p.words("causes a triggered ability of")?;
                let of = objects(p)?;
                p.words("to trigger , that ability triggers an additional time")?;
                return Some(vec![Static::AdditionalTrigger { of, cause: Some(cause) }]);
            }
            type Verb = fn(Player, Objects) -> Event;
            let gerund = |p: &mut P| alt!(p;
                |p| p.word("casting").map(|_| casts as Verb),
                |p| p.word("copying").map(|_| (|who, what| Event::Copies { who, what }) as Verb),
            );
            let mut verbs = vec![gerund(p)?];
            while let Some(g) = p.attempt(|p| { p.word("or")?; gerund(p) }) {
                verbs.push(g);
            }
            let what = objects(p)?;
            p.words("causes a triggered ability of")?;
            let of = objects(p)?;
            p.words("to trigger , that ability triggers an additional time")?;
            let mut events: Vec<Event> = verbs.into_iter().map(|v| v(who.clone(), what.clone())).collect();
            let cause = if events.len() == 1 { events.remove(0) } else { Event::Or(events) };
            Some(vec![Static::AdditionalTrigger { of, cause: Some(cause) }])
        },
        |p| {
            let what = objects(p)?;
            p.one_of(&["isn't", "aren't"])?;
            p.attempt(|p| p.one_of(&["a", "an"]));
            let types = group(p)?;
            Some(vec![Static::IsNot { what, types }])
        },
        |p| {
            p.words("you may choose not to untap")?;
            let what = objects(p)?;
            p.words("during your untap step")?;
            Some(vec![Static::Restrict { what, rule: Restriction::MayNotUntap }])
        },
        // "Enchanted permanent can't attack or block, and its activated
        // abilities can't be activated unless they're mana abilities"
        // (Faith's Fetters): its mana abilities still can be, as for
        // "Activated abilities of … can't be activated unless they're mana
        // abilities" above ([non-mana-abilities-cant]).
        |p| {
            p.words("its activated abilities can't be activated")?;
            let rule = match p.attempt(|p| p.words("unless they're mana abilities")) {
                Some(_) => Restriction::NoNonManaActivatedAbilities,
                None => Restriction::NoActivatedAbilities,
            };
            Some(vec![Static::Restrict { what: antecedent(), rule }])
        },
        |p| {
            let what = objects(p)?;
            p.tok(&Tok::Possessive)?;
            p.words("power is equal to")?;
            let equal_to = measure(p)?;
            Some(vec![Static::SetPower { what, equal_to }])
        },
        // "~'s toughness is equal to the number of Forests you control"
        // (People of the Woods): the toughness alone, a characteristic-
        // defining ability as the power's is ([toughness-equal-to]).
        |p| {
            let what = objects(p)?;
            p.tok(&Tok::Possessive)?;
            p.words("toughness is equal to")?;
            let equal_to = measure(p)?;
            Some(vec![Static::SetToughness { what, equal_to }])
        },
        // "You may pay {0} rather than pay the mana cost for Zombie creature
        // spells you cast": the same alternative cost (CR 118.9), said
        // with the cost first.
        |p| {
            p.words("you may")?;
            let mut paid = vec![cost(p)?];
            while let Some(c) = p.attempt(|p| { p.word("and")?; cost(p) }) {
                paid.push(c);
            }
            p.words("rather than pay the mana cost for")?;
            let what = objects(p)?;
            let cast = Static::CastPaying { what, zone: None, cost: paid, rather: true };
            // "… for a spell you cast with mana value X or less, where X is
            // the number of time counters on this enchantment" (As
            // Foretold): X defined for the permission, as for a static
            // bonus ([where-x-binds]).
            if let Some(x) = p.attempt(|p| { p.words(", where x is")?; measure(p) }) {
                return Some(vec![Static::Where { inner: Box::new(cast), x }]);
            }
            Some(vec![cast])
        },
        // "You may cast this card from your graveyard by paying {2}{W} rather
        // than paying its mana cost" (Raffine's Guidance).
        |p| {
            p.words("you may cast")?;
            let mut what = objects(p)?;
            let zone = match what.filter.posts.last() {
                Some(Post::In(z)) => { let z = z.clone(); what.filter.posts.pop(); Some(z) }
                _ => p.attempt(|p| { p.word("from")?; zone(p) }),
            };
            // "You may cast spells from your hand without paying their mana
            // costs" (Omniscience): the alternative cost of nothing (CR
            // 118.9) ([cast-without-paying]).
            let (cost, rather) = match p.attempt(|p| {
                p.one_of(&["without paying its mana cost", "without paying their mana costs"])
            }) {
                Some(_) => (Vec::new(), true),
                None => paying(p)?,
            };
            Some(vec![Static::CastPaying { what, zone, cost, rather }])
        },
        // "You may play lands and cast spells from the top of your library":
        // each verb and object, from the one zone named last.
        |p| {
            p.words("you may")?;
            let verb = |p: &mut P| alt!(p;
                |p| p.word("play").map(|_| CastVerb::Play),
                |p| p.word("cast").map(|_| CastVerb::Cast),
            );
            let first = verb(p)?;
            let mut items = vec![(first, objects(p)?)];
            while let Some(item) = p.attempt(|p| {
                p.word("and")?;
                let v = p.attempt(verb).unwrap_or(items.last().map(|(v, _)| *v)?);
                Some((v, objects(p)?))
            }) {
                items.push(item);
            }
            // "You may play lands and cast spells from among cards exiled
            // with this creature" (Nightveil Specter), "You may play cards
            // exiled with this Class" (Rogue Class): cards in exile linked
            // to this permanent (CR 607.2a), each item one of them, so the
            // "from among" said once after the last is every item's
            // ([play-exiled-with]).
            let linked = |o: &Objects| {
                matches!(o.filter.posts.as_slice(), [Post::ExiledWith(s)] if s.quant == Quant::SelfRef)
            };
            let exiled_with = match &items.last()?.1.filter.posts[..] {
                [Post::FromAmong(set)] if set.quant == Quant::Plural && set.filter.kind == Some(Noun::Card) && set.filter.alts.is_empty() && linked(set) => {
                    Some(set.filter.posts[0].clone())
                }
                _ if linked(&items.last()?.1) && items.len() == 1 && items[0].1.filter.kind == Some(Noun::Card) => {
                    Some(items[0].1.filter.posts[0].clone())
                }
                _ => None,
            };
            if let Some(post) = exiled_with {
                if items.iter().take(items.len() - 1).any(|(_, o)| !o.filter.posts.is_empty()) {
                    return None;
                }
                let items = items.into_iter().map(|(verb, mut what)| {
                    what.filter.posts = vec![post.clone()];
                    Static::PlayFrom { verb, what, zone: Zone::Exile }
                });
                return Some(items.collect());
            }
            // The last object's own "from your graveyard" got there first.
            let last = &mut items.last_mut()?.1;
            let zone = match last.filter.posts.last() {
                Some(Post::In(z)) => { let z = z.clone(); last.filter.posts.pop(); z }
                _ => { p.word("from")?; zone(p)? }
            };
            // "you may cast a spell from the top of your library if it
            // shares a card type with a card exiled with this creature"
            // (Cemetery Illuminator): only such a spell ([play-if-shares]).
            if items.len() == 1 {
                if let Some(with) = p.attempt(|p| { p.words("if it shares a card type with")?; objects(p) }) {
                    items[0].1.filter.posts.push(Post::SharesType { card_type: "card".into(), with: Some(Box::new(with)) });
                }
            }
            Some(items.into_iter().map(|(verb, what)| Static::PlayFrom { verb, what, zone: zone.clone() }).collect())
        },
        |p| {
            let cost = costs(p)?;
            p.words("rather than pay its mana cost")?;
            Some(vec![Static::PaysRather { what: antecedent(), cost }])
        },
        |p| {
            let may = p.attempt(|p| p.words("you may have")).is_some();
            let what = objects(p)?;
            p.verb("enter")?;
            let tapped = p.attempt(|p| p.word("tapped")).is_some();
            p.words("as a copy of")?;
            let of = objects(p)?;
            let except = p.attempt(exceptions).unwrap_or_default();
            Some(vec![Static::EntersAsCopy { may, tapped, what, of, except }])
        },
        |p| {
            let what = objects(p)?;
            p.word("can")?;
            let keyword = keyword_name(p)?;
            let times = alt!(p;
                |p| p.word("twice").map(|_| 2),
                |p| { let n = number(p)?; p.word("times")?; Some(n) },
            )?;
            p.words("during each of")?;
            let during = alt!(p;
                |p| p.word("your").map(|_| Whose::Yours),
                |p| p.word("their").map(|_| Whose::ThatPlayers),
            )?;
            p.words("turns rather than once")?;
            Some(vec![Static::ActivationsPerTurn { what, keyword, times, during }])
        },
        |p| {
            // "Each opponent who controls more creatures than you can't cast
            // creature spells. The same is true for artifacts and
            // enchantments." (Ward of Bones): the count changes kind with
            // the spells, which `SameFor`, the same static for more objects,
            // can't say ([controls-more-than]).
            if p.said_before(&["who", "controls", "more"]) {
                return None;
            }
            p.words("the same is true for")?;
            let mut v = vec![objects(p)?];
            while let Some(o) = p.attempt(|p| { p.one_of(&[", and", "and", ","])?; objects(p) }) {
                v.push(o);
            }
            Some(vec![Static::SameFor(v)])
        },
        // "The escape cost is equal to the card's mana cost plus exile three
        // other cards from your graveyard."
        // "Its encore cost is equal to its mana cost" (Wire Surgeons): each
        // object's own mana cost ([keyword-cost-its]).
        |p| {
            p.one_of(&["the", "its"])?;
            let keyword = keyword_name(p)?;
            p.words("cost is equal to")?;
            let of = match p.attempt(|p| p.words("its mana cost")) {
                Some(_) => Objects { quant: Quant::Itself, filter: Filter::default() },
                None => {
                    let of = objects(p)?;
                    p.tok(&Tok::Possessive)?;
                    p.words("mana cost")?;
                    of
                }
            };
            let mut cost = vec![super::effects::mana_cost_less(p, of)];
            if p.attempt(|p| p.word("plus")).is_some() {
                cost.extend(costs(p)?);
            }
            Some(vec![Static::KeywordCost { keyword, cost }])
        },
        // "This creature and enchanted creature each get +X/+X, where X is
        // …": one static for each subject.
        |p| {
            let a = objects(p)?;
            p.word("and")?;
            let b = objects(p)?;
            p.word("each")?;
            let v = predicate_static(p, &a)?;
            let mut t = v.clone();
            for s in &mut t {
                match s {
                    Static::Where { inner, .. } => match &mut **inner {
                        Static::Modify { what, .. } => *what = b.clone(),
                        _ => return None,
                    },
                    Static::Modify { what, .. } => *what = b.clone(),
                    _ => return None,
                }
            }
            let mut v = v;
            v.extend(t);
            Some(v)
        },
        // "Equipped creature has ward {2}, is an Assassin in addition to its
        // other types, and can't be blocked": one subject, several predicates.
        |p| {
            let mut what = objects(p)?;
            // "Skeletons you control and other Zombies you control get +1/+1"
            // (Death Baron): one group of the objects either filter holds
            // of, so a Zombie Skeleton gets +1/+1 once ([groups-and-groups]).
            if let Some(b) = p.attempt(|p| {
                p.word("and")?;
                let b = objects(p)?;
                let group = |x: &Objects| x.quant == Quant::Plural && !x.filter.posts.is_empty() && x.filter.or.is_none();
                (group(&what) && group(&b)).then_some(b)
            }) {
                what.filter.or = Some(Box::new(b.filter));
            }
            let mut v = predicate_static(p, &what)?;
            while let Some(more) = p.attempt(|p| {
                p.one_of(&[", and", ",", "and"])?;
                // "…, and it loses all other abilities": the same subject again.
                p.attempt(|p| p.one_of(&["it", "they"]));
                predicate_static(p, &what)
            }) {
                v.extend(more);
            }
            Some(v)
        },
        |p| {
            let what = objects(p)?;
            p.tok(&Tok::Possessive)?;
            p.words("power and toughness are each equal to")?;
            let n = measure(p)?;
            Some(vec![Static::SetPt { what, each_equal_to: n }])
        },
    )
}

/// Static templates no older rule reads any part of, tried only when those
/// fail.
fn static_body_more(p: &mut P) -> Option<Vec<Static>> {
    alt!(p;
        // "Permanents entering don't cause abilities of permanents your
        // opponents control to trigger", "Creatures entering don't cause
        // abilities to trigger".
        |p| {
            let what = objects(p)?;
            p.words("entering don't cause abilities")?;
            let of = p.attempt(|p| { p.word("of")?; objects(p) });
            p.words("to trigger")?;
            Some(vec![Static::EnteringDoesntTrigger { what, of }])
        },
        |p| {
            let who = player(p)?;
            p.words("can cast")?;
            let what = objects(p)?;
            p.words("only any time they could cast a sorcery")?;
            Some(vec![Static::CastOnlyAsSorcery { who, what }])
        },
        // "Cast this spell only during combat", "… only during the declare
        // attackers step and only if you've been attacked this step"
        // ([cast-only]).
        |p| {
            p.words("cast this spell only")?;
            let mut v = vec![super::activate_only(p)?];
            while let Some(l) = p.attempt(|p| {
                p.one_of(&[", and only", "and only"])?;
                super::activate_only(p)
            }) {
                v.push(l);
            }
            v.iter().all(|l| matches!(l, Limit::OnlyDuringYourTurn | Limit::OnlyDuringYourUpkeep | Limit::OnlyIf(_)))
                .then_some(vec![Static::CastOnly(v)])
        },
        // "Spend only mana produced by creatures to cast this spell", "You
        // can't spend mana to cast this spell" ([cast-spending]). This
        // spell only: a rule on other spells is not this.
        |p| {
            let mana = alt!(p;
                |p| { p.words("spend only mana produced by")?; objects(p).map(CastMana::ProducedBy) },
                |p| p.words("you can't spend mana").map(|_| CastMana::None),
            )?;
            p.words("to cast this spell")?;
            Some(vec![Static::CastSpending(mana)])
        },
        |p| {
            p.words("you may")?;
            let (mana, uses) = spend_as_any_color(p)?;
            Some(vec![Static::SpendAsAnyColor { mana, uses }])
        },
        |p| {
            alt!(p;
                |p| p.words("you may spend mana as though it were mana of any type"),
                |p| p.words("mana of any type can be spent"),
                // "You can spend mana of any type to cast creature spells"
                // (Vizier of the Menagerie) ([any-type-spent]).
                |p| p.words("you can spend mana of any type"),
            )?;
            spend_uses(p).map(|u| vec![Static::SpendAsAnyType(u)])
        },
        |p| {
            p.words("prevent all noncombat damage that would be dealt to")?;
            recipients(p).map(|r| vec![Static::PreventNoncombat(r)])
        },
        // On a permanent the prevention lasts as long as the static applies.
        |p| match prevent(p)? {
            Effect::Prevent { combat_only, n: None, to, by, dur: Duration::Permanent, then } if then.is_empty() => {
                Some(vec![Static::PreventDamage { combat_only, to, by }])
            }
            _ => None,
        },
        |p| {
            let what = objects(p)?;
            p.words("can't cause their controller to search their library")?;
            Some(vec![Static::CantCauseSearch(what)])
        },
        |p| {
            let who = whose(p)?;
            p.words("maximum hand size is")?;
            let n = number(p)?;
            Some(vec![Static::MaxHandSizeIs { who, n }])
        },
        // "If you cast it any time a sorcery couldn't have been cast, the
        // controller of the permanent it becomes sacrifices it at the
        // beginning of the next cleanup step" (Necromancy), after its flash
        // permission ([cast-at-instant-time]). Only that wording: "the
        // permanent it becomes" is this card on the battlefield.
        |p| {
            p.words("if you cast it any time a sorcery couldn't have been cast ,")?;
            p.words("the controller of the permanent it becomes sacrifices it at the beginning of the next cleanup step")?;
            let card = || Objects { quant: Quant::SelfRef, filter: Filter::default() };
            let then = vec![Effect::Delayed {
                step: Step::Cleanup(Whose::Next),
                then: vec![Effect::Sacrifice { who: Player::ControllerOf(Box::new(card())), what: card() }],
            }];
            Some(vec![Static::IfCastAtInstantTime { then }])
        },
        // "… you may sacrifice one or more creatures. When you do, copy this
        // spell for each creature sacrificed this way." (Plumb the Forbidden).
        |p| {
            p.words("as an additional cost to cast this spell , you may")?;
            let cost = costs(p)?;
            p.end_sentence()?;
            p.words("when you do ,")?;
            let then = super::sentences::clauses(p)?;
            Some(vec![Static::OptionalAdditionalCostWhenPaid { cost, then }])
        },
        |p| {
            p.words("as an additional cost to cast this spell , you may")?;
            costs(p).map(|c| vec![Static::OptionalAdditionalCost(c)])
        },
    )
}

/// Statics an older rule would read a shorter part of and commit to: "you
/// may cast this card from your graveyard" before "using its bestow
/// ability", "~'s power is equal to …" before "and its toughness …", a
/// copy before ". When you do, …".
fn static_body_first(p: &mut P) -> Option<Vec<Static>> {
    alt!(p;
        // "As long as this creature is tapped, it's a Human Citizen with
        // base power and toughness 1/1 and can't be blocked" (Futurist
        // Operative): "it's" the subject and verb of "is a … with base
        // power and toughness", then the same subject's other predicates,
        // the tree of "This creature is a …" ([base-size-said-after]).
        // Here, before the bare "it's a Human Citizen" reads and leaves
        // "with".
        |p| {
            p.word("it's")?;
            let what = antecedent();
            p.one_of(&["a", "an"])?;
            let types = group(p).filter(|g| g.iter().all(|a| matches!(a, Adj::Type(_) | Adj::Subtype(_) | Adj::Supertype(_) | Adj::Color(_))))?;
            p.word("with")?;
            // "it's an artifact creature with power and toughness each
            // equal to its mana value" (Animate Artifact), as March of the
            // Machines' "is an artifact creature with …" reads.
            let size = alt!(p;
                |p| {
                    p.words("base power and toughness")?;
                    let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
                    p.bump();
                    Some(Static::BasePt { what: what.clone(), pt })
                },
                |p| {
                    p.words("power and toughness each equal to")?;
                    measure(p).map(|n| Static::BasePtEqual { what: what.clone(), each_equal_to: n })
                },
            )?;
            let mut v = vec![is_static(what.clone(), set_of(types)), size];
            while let Some(more) = p.attempt(|p| {
                p.one_of(&[", and", ",", "and"])?;
                predicate_static(p, &what)
            }) {
                v.extend(more);
            }
            Some(v)
        },
        // "You can't cast this spell unless there are seven or more cards
        // in your graveyard" (Proft), "You can't cast ~ unless an opponent
        // lost life this turn" (Rakdos, Lord of Riots): "cast this spell
        // only if" said the other way round ([cant-cast-unless]). The spell
        // itself only: "you can't cast creature spells unless" is a rule on
        // other spells, and never this. "You can't cast ~ if you've played a
        // land this turn" (Rock Jockey) is "only if not", and "during your
        // first, second, or third turns of the game" (Jace Reawakened) is
        // "if it's your first, second, or third turn of the game".
        |p| {
            p.words("you can't cast")?;
            alt!(p; |p| p.words("this spell"), |p| p.words("~"))?;
            let c = alt!(p;
                |p| { p.word("unless")?; condition(p) },
                |p| { p.word("if")?; condition(p).map(|c| Condition::Not(Box::new(c))) },
                |p| {
                    p.words("during your")?;
                    let mut v = vec![ordinal(p)?];
                    while let Some(n) = p.attempt(|p| {
                        p.one_of(&[", or", ",", "or"])?;
                        ordinal(p)
                    }) {
                        v.push(n);
                    }
                    p.words("turns of the game")?;
                    Some(Condition::Not(Box::new(Condition::YourNthTurn(v))))
                }
            )?;
            Some(vec![Static::CastOnly(vec![Limit::OnlyIf(c)])])
        },
        // "this creature has the full text of that card and has the text
        // "{2}: Discard a card."" (Volrath's Shapeshifter) ([full-text]).
        |p| {
            let what = objects(p)?;
            if what.quant != Quant::SelfRef { return None; }
            p.verb("have")?;
            p.words("the full text of")?;
            let of = objects(p)?;
            let mut and_text = Vec::new();
            while let Some(a) = p.attempt(|p| { p.word("and")?; p.verb("have")?; p.words("the text")?; quoted(p) }) {
                and_text.push(a);
            }
            Some(vec![Static::HasFullTextOf { what, of, and_text }])
        },
        // "each spell that would cost less than three mana to cast costs
        // three mana to cast" (Trinisphere) ([cost-floor-total]).
        |p| {
            p.words("each spell that would cost less than")?;
            let n = number(p)?;
            p.words("mana to cast costs")?;
            if number(p)? != n {
                return None;
            }
            p.words("mana to cast")?;
            let what = Objects { quant: Quant::Each, filter: Filter { kind: Some(Noun::Spell), ..Filter::default() } };
            Some(vec![Static::CostFloor { what, n }])
        },
        // "You may cast this card from your graveyard using its bestow ability."
        |p| {
            p.words("you may cast this card from")?;
            let zone = zone(p)?;
            p.words("using its")?;
            let keyword = keyword_name(p)?;
            p.word("ability")?;
            Some(vec![Static::CastFromUsing { zone, keyword }])
        },
        // Duplicant: "this creature has the power, toughness, and creature
        // types of the last creature card exiled with it. It's still a
        // Shapeshifter."
        |p| {
            if !p.ahead("has the power") { return None; }
            let what = objects(p)?;
            p.words("has the power , toughness , and creature types of")?;
            let of = objects(p)?;
            let still = match p.attempt(super::effects::still) {
                Some(Keeps::Listed(v)) => v,
                Some(_) => return None,
                None => vec![],
            };
            let values = vec![CopiedValue::Power, CopiedValue::Toughness, CopiedValue::CreatureTypes];
            Some(vec![Static::HasValuesOf { what, values, of, still }])
        },
        // "~'s power is equal to … and its toughness is equal to that number
        // plus 1."
        |p| {
            let what = objects(p)?;
            p.tok(&Tok::Possessive)?;
            p.words("power is equal to")?;
            let power = measure(p)?;
            p.words("and its toughness is equal to")?;
            let toughness = measure(p)?;
            let its = if what.quant == Quant::SelfRef { what.clone() } else { antecedent() };
            Some(vec![
                Static::SetPower { what, equal_to: power },
                // "its toughness": the same object, by pronoun; this one
                // when the power was this one's ([self-reference]).
                Static::SetToughness {
                    what: its,
                    equal_to: toughness,
                },
            ])
        },
        // "You may have ~ enter as a copy of …, except …. When you do, exile
        // that card.": the choice, and a reflexive trigger on it.
        |p| {
            // Only a choice can be followed by "When you do", so the
            // statics it could be are not read twice.
            if !p.at("you") { return None; }
            let mut s = static_body_base(p)?;
            if s.len() != 1 || !matches!(s[0], Static::EntersAsCopy { may: true, .. }) { return None; }
            p.words(". when you do ,")?;
            let then = clauses(p)?;
            Some(vec![Static::Reflexive { inner: Box::new(s.remove(0)), then }])
        },
    )
}

/// What a static says of its subject, read once for each predicate.
fn predicate_static(p: &mut P, what: &Objects) -> Option<Vec<Static>> {
    alt!(p;
        // "Noncreature spells with mana value 4 or greater can't be cast"
        // (Gaddock Teeg), "Spells with the chosen name can't be cast"
        // (Meddling Mage): no player may cast them ([cant-be-cast]).
        |p| {
            if what.quant != Quant::Plural || what.filter.kind != Some(Noun::Spell) { return None; }
            p.words("can't be cast")?;
            Some(vec![Static::PlayerRestrict { who: Player::Each, rules: vec![PlayerRule::CantCast(what.clone())] }])
        },
        // "have all activated abilities of all creature cards exiled with ~".
        |p| {
            p.verb("have")?;
            // "has each activated ability of the exiled cards used to craft
            // it" (The Enigma Jewel) says the same, [each-ability].
            let each = p.one_of(&["all", "each"])? == "each";
            let kind = match descriptor(p)? { Adj::Ability(k) => k, _ => return None };
            p.words(if each { "ability of" } else { "abilities of" })?;
            let of = objects(p)?;
            Some(vec![Static::HasAbilitiesOf { what: what.clone(), kind, of }])
        },
        // "has vigilance if it's white, hexproof if it's blue, …, and
        // trample if it's green".
        |p| {
            p.verb("have")?;
            let one = |p: &mut P| {
                let k = keyword(p)?;
                p.word("if")?;
                Some((vec![k], condition_one(p)?))
            };
            let mut pairs = vec![one(p)?];
            while let Some(x) = p.attempt(|p| { p.one_of(&[", and", ","])?; one(p) }) { pairs.push(x); }
            (pairs.len() > 1).then(|| vec![Static::HasIf { what: what.clone(), pairs }])
        },
        |p| { p.verb("enter")?; p.word("prepared")?; Some(vec![Static::EntersPrepared(what.clone())]) },
        // "Equipped creature gets +1/+1 and is every creature type": a
        // predicate after another (CR 205.1b: no "in addition", so the
        // creature types are all of them).
        |p| {
            p.one_of(&["is", "are"])?;
            p.one_of(&["every creature type", "all creature types"])?;
            Some(vec![Static::Is { what: what.clone(), types: TypeSet::EveryCreatureType }])
        },
        // "he's a 3/4 Ninja creature": a size and types, the size its base
        // power and toughness (CR 613.4b).
        |p| {
            // A pronoun's "'s", not a possessive: "it's", "he's". The word
            // before it says which; "this creature's" is a possessive.
            if !matches!(what.quant, Quant::Unresolved(Hint::Antecedent) | Quant::SelfRef) || what.filter != Filter::default() { return None; }
            if matches!(p.t.get(p.i.wrapping_sub(1)), Some(Tok::Word(w)) if is_self_descriptor(w)) { return None; }
            p.tok(&Tok::Possessive)?;
            p.one_of(&["a", "an"])?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            let types = group(p)?;
            Some(vec![is_static(what.clone(), set_of(types)), Static::BasePt { what: what.clone(), pt }])
        },
        // "gets +2/+0 for every seven cards in your graveyard".
        |p| {
            p.verb("get")?;
            let pt = pt_signed(p)?;
            p.words("for every")?;
            let n = number(p)?;
            let of = objects(p)?;
            Some(vec![Static::Modify { what: what.clone(), pt: Some(pt), has: vec![], per: Some(Amount::Every { n, of: Box::new(of) }) }])
        },
        |p| {
            p.verb("get")?;
            // "it gets an additional +1/+1" (Heavy Mattock): one more bonus
            // beside the first, as any other is ([static-gets-additional]).
            p.attempt(|p| p.words("an additional"));
            let pt = pt_signed(p)?;
            let per = p.attempt(|p| {
                p.words("for each")?;
                alt!(p;
                    |p| { p.words("color among")?; objects(p).map(|o| Amount::NumberOfColors(Box::new(Palette::ColorsOf(Box::new(o))))) },
                    // "gets +1/+1 for each of its colors": the colors of each
                    // object getting it, each its own ([per-its-colors]).
                    |p| {
                        p.words("of its colors")?;
                        let itself = Objects { quant: Quant::Itself, filter: Filter::default() };
                        Some(Amount::NumberOfColors(Box::new(Palette::ColorsOf(Box::new(itself)))))
                    },
                    // Domain: "gets +1/+1 for each basic land type among lands
                    // you control".
                    |p| { p.words("basic land type among")?; objects(p).map(|o| Amount::NumberOfBasicLandTypes(Box::new(o))) },
                    // "for each unspent green mana you have" (Omnath, Locus
                    // of Mana) ([unspent-mana-becomes]).
                    super::amounts::unspent_mana,
                    |p| {
                        p.word("time")?;
                        let o = alt!(p;
                            |p| { let o = objects(p)?; p.word("has")?; Some(o) },
                            |p| p.word("it's").map(|_| antecedent()),
                        )?;
                        p.words("attacked this turn")?;
                        Some(Amount::TimesAttackedThisTurn(Box::new(o)))
                    },
                    |p| objects(p).map(|o| Amount::CountOf(Box::new(o))),
                )
            });
            let has_per = per.is_some();
            let has = p.attempt(|p| { p.word("and")?; p.verb("have")?; keyword_list(p) }).unwrap_or_default();
            let modify = Static::Modify { what: what.clone(), pt: Some(pt), has, per };
            // "This creature gets -X/-X, where X is your life total."
            if let Some(x) = p.attempt(|p| { p.words(", where x is")?; measure(p) }) {
                return Some(vec![Static::Where { inner: Box::new(modify), x }]);
            }
            let mut v = vec![modify];
            // "get +1/+1 for each creature you control and +1/+1 for each Aura
            // you control" (Eidolon of Countless Battles): a bonus for each.
            if has_per {
                // "+1/+1 for each land you control and each land card in your
                // graveyard" (Multani, Cid): the same bonus for each of
                // either, said once ([each-and-each]).
                while let Some(of) = p.attempt(|p| {
                    if !matches!(v.last(), Some(Static::Modify { per: Some(Amount::CountOf(_)), has, .. }) if has.is_empty()) { return None; }
                    p.words("and each")?;
                    objects(p)
                }) {
                    v.push(Static::Modify { what: what.clone(), pt: Some(pt), has: vec![], per: Some(Amount::CountOf(Box::new(of))) });
                }
                while let Some((pt, of)) = p.attempt(|p| {
                    p.word("and")?;
                    let pt = pt_signed(p)?;
                    p.words("for each")?;
                    Some((pt, objects(p)?))
                }) {
                    v.push(Static::Modify { what: what.clone(), pt: Some(pt), has: vec![], per: Some(Amount::CountOf(Box::new(of))) });
                }
            }
            // "gets +2/+2 and is goaded".
            if p.attempt(|p| p.words("and is goaded")).is_some() {
                v.push(Static::Goaded(what.clone()));
            }
            // "gets +1/+1 and has trample and "Whenever …"", "gets +2/+2 and has "…"".
            if let Some(a) = p.attempt(|p| {
                p.word("and")?;
                p.attempt(|p| p.verb("have"));
                quoted(p)
            }) {
                v.push(Static::HasAbility { what: what.clone(), ability: Box::new(a) });
            }
            Some(v)
        },
        |p| {
            p.verb("have")?;
            let k = keyword_list(p)?;
            let modify = Static::Modify { what: what.clone(), pt: None, has: k, per: None };
            // "~ has annihilator X, where X is the number of +1/+1 counters on it."
            let mut v = vec![match p.attempt(|p| { p.words(", where x is")?; measure(p) }) {
                Some(x) => Static::Where { inner: Box::new(modify), x },
                None => modify,
            }];
            // "Enchanted creature has flying and "Sacrifice a creature: …""
            // (Fallen Ideal).
            if let Some(a) = p.attempt(|p| { p.one_of(&[", and", "and"])?; quoted(p) }) {
                v.push(Static::HasAbility { what: what.clone(), ability: Box::new(a) });
            }
            Some(v)
        },
        |p| { p.one_of(&["is", "are"])?; p.words("all colors")?; Some(vec![Static::IsAllColors(what.clone())]) },
        |p| { p.one_of(&["is", "are"])?; p.word("goaded")?; Some(vec![Static::Goaded(what.clone())]) },
        // "Enchanted creature has base power and toughness 9/9".
        |p| {
            p.verb("have")?;
            p.words("base power and toughness")?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            let base = Static::BasePt { what: what.clone(), pt };
            // "Equipped creature has base power and toughness X/X, where X
            // is your life total" (Aettir and Priwen): X is counted all the
            // time the static applies, as "gets +X/+X, where X is" is.
            Some(vec![match p.attempt(|p| { p.words(", where x is")?; measure(p) }) {
                Some(x) => Static::Where { inner: Box::new(base), x },
                None => base,
            }])
        },
        // "has base power and base toughness each equal to its mana value"
        // (Opalescence).
        |p| {
            p.verb("have")?;
            p.one_of(&["base power and base toughness", "base power and toughness"])?;
            p.words("each equal to")?;
            let n = measure(p)?;
            Some(vec![Static::BasePtEqual { what: what.clone(), each_equal_to: n }])
        },
        // "This creature escapes with two +1/+1 counters on it".
        |p| {
            p.verb("escape")?;
            p.word("with")?;
            let (n, kind) = match p.attempt(counter_choice) {
                Some(k) => (Amount::N(1), k),
                None => (amount_a(p)?, counter_kind(p)?),
            };
            p.one_of(&["counters", "counter"])?;
            p.one_of(&["on it", "on him", "on her"])?;
            Some(vec![Static::EscapesWithCounters { what: what.clone(), n, kind }])
        },
        |p| {
            p.verb("enter")?;
            p.attempt(|p| p.words("the battlefield"));
            p.words("tapped unless")?;
            let unless = condition(p)?;
            Some(vec![Static::EntersTappedUnless { what: what.clone(), unless }])
        },
        |p| {
            // "lose all land types and abilities, and they gain "{T}: …""
            // (Alpine Moon): a static's "gain" grants for as long as the
            // static applies, as "have" does ([static-gain-is-have]).
            alt!(p; |p| p.verb("have"), |p| p.verb("gain"))?;
            let a = quoted(p)?;
            let mut v = vec![Static::HasAbility { what: what.clone(), ability: Box::new(a) }];
            // "has "{T}: Add {C}" and "{T}, Pay 1 life: Add one mana of any
            // color."" (Lithoform Blight): one grant per quoted ability.
            while let Some(a) = p.attempt(|p| { p.one_of(&[", and", "and"])?; quoted(p) }) {
                v.push(Static::HasAbility { what: what.clone(), ability: Box::new(a) });
            }
            // "have "Equipped creature gets +2/+0" and equip {2}" (Armed
            // with Proof): the keyword after the ability, "have" said once.
            if let Some(has) = p.attempt(|p| { p.one_of(&[", and", "and"])?; keyword_list(p) }) {
                v.push(Static::Modify { what: what.clone(), pt: None, has, per: None });
            }
            Some(v)
        },
        // "Creatures with flying can't attack you or block creatures you
        // control" (Storm, Windrider): two rules, as below
        // ([cant-attack-or-block]).
        |p| {
            p.words("can't attack")?;
            let pl = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?;
            p.words("or block")?;
            let f = filter(p)?;
            Some(vec![
                Static::Restrict { what: what.clone(), rule: Restriction::CantAttackPlayer(pl) },
                Static::Restrict { what: what.clone(), rule: Restriction::CantBlockAny(f) },
            ])
        },
        // "can't block or be blocked by non-Spirit creatures": two rules.
        |p| {
            p.words("can't block or be blocked by")?;
            let f = filter(p)?;
            Some(vec![
                Static::Restrict { what: what.clone(), rule: Restriction::CantBlockAny(f.clone()) },
                Static::Restrict { what: what.clone(), rule: Restriction::CantBeBlockedBy(f) },
            ])
        },
        |p| {
            let rule = restriction(p)?;
            // "As long as equipped creature's toughness is greater than its
            // power, it assigns combat damage …" (Bark of Doran): the "it"
            // binds nothing, as an object said only inside an amount
            // introduces none, so a bare "it" is not read for this rule yet
            // ([damage-by-toughness]).
            if rule == Restriction::AssignsDamageByToughness
                && what.quant == Quant::Unresolved(Hint::Antecedent)
                && what.filter == Filter::default()
            {
                return None;
            }
            let restrict = Static::Restrict { what: what.clone(), rule };
            // "… unless their controller pays {X} for each of those
            // creatures, where X is the number of enchantments you control".
            let restrict = match p.attempt(|p| { p.words(", where x is")?; measure(p) }) {
                Some(x) => Static::Where { inner: Box::new(restrict), x },
                None => restrict,
            };
            let mut v = vec![restrict];
            // "can't be blocked and has shroud".
            if let Some(has) = p.attempt(|p| { p.word("and")?; p.verb("have")?; keyword_list(p) }) {
                v.push(Static::Modify { what: what.clone(), pt: None, has, per: None });
            }
            Some(v)
        },
        |p| {
            p.verb("enter")?;
            p.attempt(|p| p.words("the battlefield"));
            p.word("tapped")?;
            let mut v = vec![Static::EntersTapped(what.clone())];
            // "enters tapped with two charge counters on it" ([enters-tapped-with]).
            if let Some((n, kind)) = p.attempt(|p| {
                p.word("with")?;
                let n = amount_a(p)?;
                let kind = counter_kind(p)?;
                p.one_of(&["counters", "counter"])?;
                p.one_of(&["on it", "on them"])?;
                Some((n, kind))
            }) {
                v.push(Static::EntersWithCounters { what: what.clone(), n, kind });
            }
            Some(v)
        },
        |p| { p.verb("enter")?; p.attempt(|p| p.words("the battlefield")); p.word("untapped")?; Some(vec![Static::EntersUntapped(what.clone())]) },
        |p| { p.verb("lose")?; lost(p).map(|lost| vec![Static::Loses { what: what.clone(), lost }]) },
        |p| {
            p.verb("enter")?;
            p.attempt(|p| p.words("the battlefield"));
            p.word("with")?;
            // "with a number of +1/+1 counters on it equal to …".
            let counted = p.attempt(|p| p.words("a number of")).is_some();
            let choice = if counted { None } else { p.attempt(counter_choice) };
            let n = match (&choice, counted) {
                (Some(_), _) => Amount::N(1),
                (None, true) => Amount::X,
                (None, false) => amount_a(p)?,
            };
            // "an additional +1/+1 counter": one more than it would have.
            let n = match p.attempt(|p| p.word("additional")) {
                Some(_) => Amount::Additional(Box::new(n)),
                None => n,
            };
            let kind = match choice { Some(k) => k, None => counter_kind(p)? };
            p.one_of(&["counters", "counter"])?;
            p.one_of(&["on it", "on them", "on him", "on her"])?;
            // "with X +1/+1 counters on it, where X is …": the measure.
            if n == Amount::X {
                if let Some(m) = p.attempt(|p| { p.words(", where x is")?; measure(p) }) {
                    return Some(vec![Static::EntersWithCounters { what: what.clone(), n: m, kind }]);
                }
            }
            if counted {
                p.words("equal to")?;
                let m = measure(p)?;
                let n = match n { Amount::Additional(_) => Amount::Additional(Box::new(m)), _ => m };
                return Some(vec![Static::EntersWithCounters { what: what.clone(), n, kind }]);
            }
            let n = counters_for_each(p, n)?;
            let enters = Static::EntersWithCounters { what: what.clone(), n, kind };
            // "enters with a +1/+1 counter on it if you attacked this turn":
            // the replacement applies only if the condition holds as it
            // enters.
            Some(vec![match p.attempt(|p| { p.word("if")?; condition(p) }) {
                Some(cond) => Static::If { order: ClauseOrder::Trailing, cond, then: vec![enters] },
                None => enters,
            }])
        },
        // "costs {1} less to cast for each card type among cards in your
        // graveyard": a count of types, not of objects.
        |p| {
            p.verb("cost")?;
            let by = mana(p)?;
            let less = p.one_of(&["less", "more"])? == "less";
            p.words("to cast for each")?;
            let per = alt!(p;
                |p| { p.words("card type among")?; objects(p).map(|o| Amount::NumberOfCardTypes(Box::new(o))) },
                |p| { p.words("creature type among")?; objects(p).map(|o| Amount::NumberOfCreatureTypes(Box::new(o))) },
                |p| { p.words("basic land type among")?; objects(p).map(|o| Amount::NumberOfBasicLandTypes(Box::new(o))) },
                // Vivid: "This spell costs {1} less to cast for each color
                // among permanents you control" (Wildvine Pummeler): the
                // colors those permanents have between them, as "for each
                // color among" counts them elsewhere ([colors-among]).
                |p| { p.words("color among")?; objects(p).map(|o| Amount::NumberOfColors(Box::new(Palette::ColorsOf(Box::new(o))))) },
                // "for each different mana value among cards in your
                // graveyard" (Oskar) ([different-values-among]).
                |p| {
                    p.word("different")?;
                    let stat = alt!(p;
                        |p| p.words("mana value").map(|_| Stat::ManaValue),
                        |p| p.word("power").map(|_| Stat::Power),
                        |p| p.word("toughness").map(|_| Stat::Toughness),
                    )?;
                    p.word("among")?;
                    objects(p).map(|o| Amount::DifferentValuesAmong { stat, among: Box::new(o) })
                },
                // "for each creature in your party" ([party]).
                |p| p.words("creature in your party").map(|_| Amount::PartySize(Player::You)),
                // Inspired Fire: "for each card you've drawn this turn"
                // ([for-each-card-drawn]).
                |p| p.words("card you've drawn this turn").map(|_| Amount::CardsDrawnThisTurn(Player::You)),
                // Rakdos, Lord of Riots: "for each 1 life your opponents
                // have lost this turn" ([for-each-life-point]).
                super::amounts::one_life_this_turn,
                // Strive, Fireball: "for each target beyond the first", the
                // spell's own targets less one ([targets-beyond-the-first]).
                |p| {
                    if what.quant != Quant::SelfRef { return None; }
                    p.words("target beyond the first")?;
                    Some(Amount::Minus(Box::new(Amount::NumberOfTargets(Box::new(what.clone()))), Box::new(Amount::N(1))))
                },
                // Hinata: "Spells you cast cost {1} less to cast for each
                // target": each such spell's own targets
                // ([targets-beyond-the-first]).
                |p| {
                    if what.filter.kind != Some(Noun::Spell) { return None; }
                    p.word("target")?;
                    if p.peek() != Some(&Tok::Period) { return None; }
                    let of = if what.quant == Quant::SelfRef { what.clone() } else { antecedent() };
                    Some(Amount::NumberOfTargets(Box::new(of)))
                },
            )?;
            Some(vec![Static::CostChangePer { what: what.clone(), by, less, per }])
        },
        |p| {
            p.verb("cost")?;
            let by = mana(p)?;
            let less = p.one_of(&["less", "more"])? == "less";
            let cast = p.one_of(&["to cast", "to activate"])? == "to cast";
            let per = p.attempt(|p| { p.words("for each")?; objects(p) });
            // "Each spell costs {3} more to cast except during its
            // controller's turn" (Defense Grid): the spells whose controller
            // isn't taking this turn ([except-controllers-turn]).
            let mut what = what.clone();
            if cast && per.is_none() && what.filter.kind == Some(Noun::Spell) && p.attempt(|p| p.words("except during its controller 's turn")).is_some() {
                what.filter.posts.push(Post::NotDuringControllersTurn);
            }
            let change = Static::CostChange { what, by, less, per };
            let change = match p.attempt(|p| { p.words(", where x is")?; measure(p) }) {
                Some(x) => Static::Where { inner: Box::new(change), x },
                None => change,
            };
            // "This spell costs {3} less to cast if you control a creature with power 4 or greater."
            Some(vec![match p.attempt(|p| { p.word("if")?; condition(p) }) {
                Some(cond) => Static::If { order: ClauseOrder::Trailing, cond, then: vec![change] },
                None => change,
            }])
        },
        |p| {
            p.verb("cost")?;
            p.words("an additional")?;
            let cost = alt!(p;
                |p| { let n = amount(p)?; p.word("life")?; Some(vec![Cost::PayLife(n)]) },
                |p| mana(p).map(|m| vec![Cost::Mana(m)]),
            )?;
            p.words("to cast")?;
            Some(vec![Static::AdditionalCostFor { what: what.clone(), cost }])
        },
        |p| {
            p.one_of(&["is", "are"])?;
            p.attempt(|p| p.one_of(&["a", "an"]));
            let types = group(p)?;
            // "is a black Zombie in addition to its other colors and types"
            // (Ghoulflesh): a color is added only where its colors are kept
            // too; said with "its other types" alone it would replace them
            // (CR 105.3), which `AlsoIs` can't say ([also-is-color]).
            if types.iter().any(|a| matches!(a, Adj::Color(_))) {
                p.one_of(&["in addition to its other colors and types", "in addition to their other colors and types"])?;
            } else {
                p.one_of(&["in addition to its other types", "in addition to their other types", "in addition to its other creature types", "in addition to their other creature types"])?;
            }
            Some(vec![Static::AlsoIs { what: what.clone(), types: TypeSet::Listed(types) }])
        },
        // "is an Insect artifact creature with base power and toughness 0/1",
        // "is a colorless land with "{T}: Add {C}"": types that replace the
        // old, and what the new object has.
        |p| {
            p.one_of(&["is", "are"])?;
            p.attempt(|p| p.one_of(&["a", "an"]));
            // "a green and white Citizen creature" (Witness Protection): the
            // colors joined by "and" before the rest of the group.
            let mut colors = Vec::new();
            if let Some(c) = p.attempt(|p| {
                let a = super::objects::color_word(p.peek_word()?)?;
                p.bump();
                p.word("and")?;
                Some(a)
            }) {
                colors.push(Adj::Color(c));
            }
            let mut types = group(p).filter(|g| g.iter().all(|a| matches!(a, Adj::Type(_) | Adj::Subtype(_) | Adj::Supertype(_) | Adj::Color(_))))?;
            if !colors.is_empty() {
                if !matches!(types.first(), Some(Adj::Color(_))) { return None; }
                colors.append(&mut types);
                types = colors;
            }
            let mut v = vec![is_static(what.clone(), set_of(types.clone()))];
            if p.attempt(|p| p.word("with")).is_some() {
                v.push(alt!(p;
                    |p| {
                        p.words("base power and toughness")?;
                        let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
                        p.bump();
                        Some(Static::BasePt { what: what.clone(), pt })
                    },
                    // "is an artifact creature with power and toughness each
                    // equal to its mana value" (March of the Machines).
                    |p| {
                        p.words("power and toughness each equal to")?;
                        measure(p).map(|n| Static::BasePtEqual { what: what.clone(), each_equal_to: n })
                    },
                    |p| quoted(p).map(|a| Static::HasAbility { what: what.clone(), ability: Box::new(a) }),
                    // "is a Vehicle artifact with crew 5" (Swift Reconfiguration).
                    |p| keyword_list(p).map(|has| Static::Modify { what: what.clone(), pt: None, has, per: None }),
                )?);
                // "… with base power and toughness 4/4, flying, and "{R}: …""
                // (Goddric), "… 1/1 and "{T}: Add {C}"" (Honest Work): more
                // that the new object has, after its size ([is-a-with-list]).
                if matches!(v.last(), Some(Static::BasePt { .. })) {
                    while let Some(s) = p.attempt(|p| {
                        p.one_of(&[", and", ",", "and"])?;
                        alt!(p;
                            |p| quoted(p).map(|a| Static::HasAbility { what: what.clone(), ability: Box::new(a) }),
                            |p| keyword_list(p).map(|has| Static::Modify { what: what.clone(), pt: None, has, per: None }),
                        )
                    }) {
                        v.push(s);
                    }
                }
                // "… with base power and toughness 1/1 named Legitimate
                // Businessperson" (Witness Protection) ([is-named]).
                if let Some(name) = p.attempt(|p| { p.word("named")?; super::effects::card_name(p, &[]) }) {
                    v.push(Static::IsNamed { what: what.clone(), name });
                }
                // "… with base power and toughness 0/2 in addition to its
                // other types": the types are added, not replacing.
                if p.attempt(|p| p.one_of(&["in addition to its other types", "in addition to their other types", "in addition to its other creature types", "in addition to their other creature types"])).is_some() {
                    v[0] = Static::AlsoIs { what: what.clone(), types: TypeSet::Listed(types) };
                }
            }
            Some(v)
        },
    )
}

/// What "loses" takes: "flying", "all abilities", "all other card types and
/// abilities". "Other" is said once for the whole list.
pub(super) fn lost(p: &mut P) -> Option<Vec<Lost>> {
    if let Some(k) = p.attempt(keyword_list) {
        return Some(vec![Lost::Keywords(k)]);
    }
    p.word("all")?;
    let other = p.attempt(|p| p.word("other")).is_some();
    let one = |p: &mut P| {
        alt!(p;
            |p| p.one_of(&["abilities", "ability"]).map(|_| Characteristic::Abilities),
            |p| p.words("card types").map(|_| Characteristic::CardTypes),
            |p| p.words("creature types").map(|_| Characteristic::CreatureTypes),
            |p| p.words("land types").map(|_| Characteristic::LandTypes),
        )
    };
    let mut v = vec![Lost::All { other, of: one(p)? }];
    while let Some(of) = p.attempt(|p| {
        p.one_of(&[", and", ",", "and"])?;
        one(p)
    }) {
        v.push(Lost::All { other, of });
    }
    Some(v)
}

pub(super) fn statics(p: &mut P) -> Option<Vec<Static>> {
    let mut v = Vec::new();
    while let Some(s) = p.attempt(static_sentence) {
        v.extend(s);
        if let Some(s) = p.attempt(|p| cast_this_way_enters(p, &v)) {
            v.push(s);
        }
        if let Some(s) = p.attempt(|p| static_otherwise(p, &v)) {
            v.push(s);
        }
    }
    static_permission_rules(&mut v);
    (!v.is_empty()).then_some(v)
}

/// "Enchanted creature gets +2/+2 as long as it's a Vampire. Otherwise, it
/// gets -2/-2." (Gift of Fangs): the rule that applies while the condition
/// before it doesn't hold, `AsLongAs { cond: Not(<that condition>) }`
/// ([static-otherwise]). Only right after a static whose condition trails
/// it: the copied condition's "it" is that static's subject, an earlier
/// object, wherever the "Otherwise" sentence names it.
fn static_otherwise(p: &mut P, v: &[Static]) -> Option<Static> {
    let (cond, iff) = match v.last()? {
        Static::AsLongAs {
            order: ClauseOrder::Trailing,
            cond,
            ..
        } => (cond.clone(), false),
        Static::If {
            order: ClauseOrder::Trailing,
            cond,
            ..
        } => (cond.clone(), true),
        _ => return None,
    };
    p.word("otherwise")?;
    p.tok(&Tok::Comma)?;
    // "Otherwise, it gets -2/-2": the rule is said of the object the
    // static before it was, by "it". "Otherwise, prevent all damage that
    // would be dealt by enchanted creature" (Armament of Nyx) leaves the
    // copied condition's "it" with nothing to point at.
    (p.peek_word() == Some("it")).then_some(())?;
    let then = static_sentence(p)?;
    struct Earlier;
    impl Visitor for Earlier {
        fn enter(&mut self, o: &mut Objects) -> bool {
            if o.quant == Quant::Unresolved(Hint::ClauseObject) {
                o.quant = Quant::Unresolved(Hint::Antecedent);
            }
            true
        }
    }
    let mut cond = cond;
    cond.walk(&mut Earlier);
    // "… during your turn. Otherwise, …" (Hunter's Blowgun): not your turn
    // is `NotYourTurn`, as "it's not your turn" reads, never a second
    // encoding of it ([static-otherwise]).
    let cond = match cond {
        Condition::ItsYourTurn => Condition::NotYourTurn,
        c => Condition::Not(Box::new(c)),
    };
    let order = ClauseOrder::Leading;
    Some(match iff {
        true => Static::If { order, cond, then },
        false => Static::AsLongAs { order, cond, then },
    })
}

/// "You may cast this card from your graveyard. If you do, it enters with
/// a finality counter on it" (Hundred-Battle Veteran): "If you do" right
/// after a permission to cast this card is "If you cast this card this
/// way", a rule for the spell cast through it, which
/// `static_permission_rules` folds ([if-you-do-cast-this-way]). Only an
/// enters-with rule of this card follows it.
fn cast_this_way_enters(p: &mut P, v: &[Static]) -> Option<Static> {
    let this = Objects {
        quant: Quant::SelfRef,
        filter: Filter::default(),
    };
    let permits_this = |s: &Static| match s {
        Static::PlayFrom {
            verb: CastVerb::Cast,
            what,
            ..
        }
        | Static::CastPaying { what, .. } => what.quant == Quant::SelfRef,
        _ => false,
    };
    if !v.last().is_some_and(permits_this) {
        return None;
    }
    p.words("if you do ,")?;
    let rule = match &static_sentence(p)?[..] {
        [Static::EntersWithCounters { what, n, kind }]
            if matches!(what.quant, Quant::SelfRef | Quant::Unresolved(_))
                && what.filter == Filter::default() =>
        {
            Static::EntersWithCounters {
                what: this.clone(),
                n: n.clone(),
                kind: kind.clone(),
            }
        }
        _ => return None,
    };
    Some(Static::If {
        order: ClauseOrder::Leading,
        cond: Condition::ThisWay(Box::new(Event::Casts {
            who: Player::You,
            what: this,
        })),
        then: vec![rule],
    })
}

/// "can't cast spells or play lands with a name originally printed in …"
/// (City in a Bottle), "can't play lands or cast spells from your hand":
/// the qualifier after the last rule's noun is said once for both, so a
/// bare noun before it is not every spell or land. Neither rule can say
/// that alone, so the sentence is left unread rather than read as
/// forbidding every spell or every land ([cant-play-lands]).
fn shared_qualifier(rules: &[PlayerRule]) -> bool {
    let noun = |r: &PlayerRule| match r {
        PlayerRule::CantCast(o) | PlayerRule::CantPlayLands(o) => Some(o.filter.posts.is_empty()),
        _ => None,
    };
    rules.len() > 1
        && noun(rules.last().expect("two or more")) == Some(false)
        && rules[..rules.len() - 1]
            .iter()
            .any(|r| noun(r) == Some(true))
}

/// What a player can't do: "can't cast spells", "can't activate abilities of …".
pub(super) fn player_rule(p: &mut P) -> Option<PlayerRule> {
    p.word("can't")?;
    player_rule_bare(p)
}

pub(super) fn player_rule_bare(p: &mut P) -> Option<PlayerRule> {
    alt!(p;
        |p| {
            p.words("cast more than")?;
            let n = number(p)?;
            let what = filter(p)?;
            p.words("each turn")?;
            Some(PlayerRule::CantCastMoreThanEachTurn { n, what })
        },
        // "can't untap more than one artifact during their untap steps",
        // "during your untap step": the player's own untap step, whatever
        // the subject ([cant-untap-more-than]).
        |p| {
            p.words("untap more than")?;
            let n = number(p)?;
            let what = filter(p)?;
            p.word("during")?;
            p.one_of(&["their untap steps", "your untap step"])?;
            Some(PlayerRule::CantUntapMoreThan { n, what })
        },
        |p| p.words("gain life").map(|_| PlayerRule::CantGainLife),
        // "Players can't draw cards" ([cant-draw-cards]).
        |p| p.words("draw cards").map(|_| PlayerRule::CantDrawCards),
        |p| p.words("lose life").map(|_| PlayerRule::CantLoseLife),
        |p| p.words("lose the game").map(|_| PlayerRule::CantLoseGame),
        |p| p.words("win the game").map(|_| PlayerRule::CantWinGame),
        |p| p.words("get counters").map(|_| PlayerRule::CantGetCounters),
        // "can't attack you or planeswalkers you control".
        |p| {
            p.word("attack")?;
            super::objects::attacked_list(p).map(PlayerRule::CantAttack)
        },
        |p| p.words("search libraries").map(|_| PlayerRule::CantSearchLibraries),
        |p| { p.word("cast")?; objects(p).map(PlayerRule::CantCast) },
        // "You can't sacrifice Treasure tokens" ([cant-sacrifice]).
        |p| { p.word("sacrifice")?; objects(p).map(PlayerRule::CantSacrifice) },
        // "can't play lands" ([cant-play-lands]).
        |p| {
            p.word("play")?;
            let o = objects(p)?;
            (o.filter.alts.iter().all(|a| a.contains(&Adj::Type("land".into()))) && !o.filter.alts.is_empty()).then_some(PlayerRule::CantPlayLands(o))
        },
        |p| { p.words("activate abilities of")?; objects(p).map(PlayerRule::CantActivateAbilitiesOf) },
        // "activate abilities that aren't mana abilities [or loyalty
        // abilities]" ([cant-activate-except]).
        |p| {
            p.words("activate abilities that aren't")?;
            let kind = |p: &mut P| {
                let k = p.one_of(&["mana", "loyalty"])?;
                p.word("abilities")?;
                Some(if k == "mana" { AbilityKind::Mana } else { AbilityKind::Loyalty })
            };
            let mut v = vec![kind(p)?];
            if let Some(k) = p.attempt(|p| {
                p.word("or")?;
                kind(p)
            }) {
                v.push(k);
            }
            Some(PlayerRule::CantActivateAbilitiesExcept(v))
        },
        |p| {
            p.words("draw more than")?;
            let n = number(p)?;
            p.one_of(&["cards", "card"])?;
            p.words("each turn")?;
            Some(PlayerRule::CantDrawMoreThanEachTurn(n))
        },
    )
}

/// "You may cast noncreature spells from the top of your library. If you
/// cast a spell this way, you may cast it as though it had flash": the
/// "if" is the rules for each spell cast through the permissions before
/// it (`Static::PermissionRules`), not a condition that holds for a while.
fn static_permission_rules(v: &mut Vec<Static>) {
    fn permits(s: &Static) -> bool {
        match s {
            Static::PlayFrom { .. } => true,
            // "You may cast artifact spells from your graveyard by paying 3
            // life …. If you cast a spell this way, …" (Noctis).
            Static::CastPaying { .. } => true,
            Static::If { then, .. } | Static::AsLongAs { then, .. } | Static::Once { then, .. } => {
                then.iter().any(permits)
            }
            _ => false,
        }
    }
    let rule = matches!(
        v.last(),
        Some(Static::If { cond: Condition::ThisWay(e), .. })
            if matches!(&**e, Event::Casts { who: Player::You, .. })
    );
    if !rule || !v[..v.len() - 1].iter().any(permits) {
        return;
    }
    let Some(Static::If {
        cond: Condition::ThisWay(e),
        then,
        ..
    }) = v.pop()
    else {
        unreachable!("matched above");
    };
    let Event::Casts { what, .. } = *e else {
        unreachable!("matched above");
    };
    let permissions = std::mem::take(v);
    v.push(Static::PermissionRules {
        permissions,
        spell: what,
        rules: then,
    });
}

/// What "is a …" sets. Subtypes with no card type replace only the
/// subtypes of their set, and a color said with them the color (CR 205.1a,
/// 305.7, 105.3): Blood Moon's lands are still lands, Lignify's Treefolk
/// and Eye of Nidhogg's black Dragon still creatures ([is-subtypes]).
/// "Lands you control … are basic", "Enchanted permanent is legendary": a
/// supertype alone is gained, and the object keeps every type it had (CR
/// 205.4b; Rootpath Purifier's ruling, [supertype-is-added]). "Each
/// noncreature artifact is an artifact creature" keeps every prior card
/// type and subtype too (CR 205.1b, [artifact-creature-keeps]): March of
/// the Machines' artifact land is still a land. Anything else with a card
/// type, subtype or color in it is set, replacing its own kind.
fn is_static(what: Objects, types: TypeSet) -> Static {
    match &types {
        TypeSet::Listed(v) if !v.is_empty() && v.iter().all(|a| matches!(a, Adj::Supertype(_))) => {
            Static::AlsoIs { what, types }
        }
        TypeSet::Listed(v)
            if v.iter().all(|a| matches!(a, Adj::Type(_)))
                && Keeps::implied_by(v) == Keeps::OtherTypes =>
        {
            Static::AlsoIs { what, types }
        }
        _ => Static::Is { what, types },
    }
}

fn set_of(g: Vec<Adj>) -> TypeSet {
    let subtype = g.iter().any(|a| matches!(a, Adj::Subtype(_)));
    if subtype && !g.iter().any(|a| matches!(a, Adj::Type(_))) {
        TypeSet::Subtypes(g)
    } else {
        TypeSet::Listed(g)
    }
}

/// "If this card is in your opening hand, you may begin the game with it on
/// the battlefield", Gemstone Caverns' "… and you're not the starting player
/// … with a luck counter on it. If you do, exile a card from your hand", and
/// "You may reveal this card from your opening hand. If you do, …": an
/// opening-hand action (CR 103.6, [opening-hand]).
pub(super) fn opening_hand(p: &mut P) -> Option<Ability> {
    // "Any time you could mulligan and this card is in your hand, you may
    // …" (Serum Powder) ([any-time-could-mulligan]).
    if p.attempt(|p| {
        p.words("any time you could mulligan and")?;
        pronoun(p)?;
        p.words("is in your hand , you may")
    })
    .is_some()
    {
        return Some(Ability::OpeningHandAction(
            OpeningHandAction::AnyTimeCouldMulligan(effects(p)?),
        ));
    }
    if p.attempt(|p| p.words("you may reveal this card from your opening hand . if you do ,"))
        .is_some()
    {
        return Some(Ability::OpeningHandAction(OpeningHandAction::Reveal(
            effects(p)?,
        )));
    }
    p.word("if")?;
    pronoun(p)?;
    p.words("is in your opening hand")?;
    let not_starting_player = p
        .attempt(|p| p.words("and you're not the starting player"))
        .is_some();
    p.words(", you may begin the game with")?;
    // "it", "~": the card itself, which the tree need not name.
    pronoun(p)?;
    p.words("on the battlefield")?;
    let counters = p.attempt(|p| {
        p.word("with")?;
        let n = amount_a(p)?;
        let kind = counter_kind(p)?;
        p.one_of(&["counters", "counter"])?;
        p.one_of(&["on it", "on them"])?;
        Some((n, kind))
    });
    p.tok(&Tok::Period)?;
    let if_you_do = p
        .attempt(|p| {
            p.words("if you do ,")?;
            effects(p)
        })
        .unwrap_or_default();
    Some(Ability::OpeningHandAction(
        OpeningHandAction::BeginOnBattlefield {
            not_starting_player,
            counters,
            if_you_do,
        },
    ))
}

/// Rulebreaker's sentence: "A deck with this commander can have Aura cards
/// of any color identity and any basic land cards.", "If ~ is your
/// Commander, you may include …", "A deck with this commander has no
/// maximum deck size."
fn deck_with(p: &mut P) -> Option<Static> {
    alt!(p;
        |p| {
            p.words("a deck with")?;
            let commander = alt!(p;
                |p| p.words("this commander").map(|_| CommanderSaid::ThisCommander),
                |p| p.words("~ as commander").map(|_| CommanderSaid::NameAsCommander),
            )?;
            let rules = alt!(p;
                |p| p.words("has no maximum deck size").map(|_| vec![DeckRule::NoMaximumSize]),
                |p| { p.words("can have")?; can_have(p) },
            )?;
            Some(Static::DeckWith { commander, rules })
        },
        |p| {
            p.words("if ~ is your commander ,")?;
            let mut rules = vec![deck_clause(p)?];
            while let Some(more) = p.attempt(|p| {
                p.words(", and")?;
                deck_clause(p)
            }) {
                rules.push(more);
            }
            Some(Static::DeckWith { commander: CommanderSaid::IfNameIsYourCommander, rules })
        },
    )
}

/// What follows "can have": "Aura cards of any color identity and any
/// basic land cards".
fn can_have(p: &mut P) -> Option<Vec<DeckRule>> {
    let mut rules = vec![can_have_one(p)?];
    while let Some(more) = p.attempt(|p| {
        p.word("and")?;
        can_have_one(p)
    }) {
        rules.push(more);
    }
    Some(rules)
}

fn can_have_one(p: &mut P) -> Option<DeckRule> {
    alt!(p;
        |p| {
            p.word("any")?;
            let cards = filter(p)?;
            Some(DeckRule::AnyIdentity { cards, said: AnyIdentitySaid::Any })
        },
        |p| {
            let cards = filter(p)?;
            p.words("of any color identity")?;
            Some(DeckRule::AnyIdentity { cards, said: AnyIdentitySaid::OfAnyColorIdentity })
        },
    )
}

/// One clause after "If ~ is your commander,".
fn deck_clause(p: &mut P) -> Option<DeckRule> {
    alt!(p;
        |p| {
            p.words("you may include all")?;
            let cards = filter(p)?;
            p.words("in your deck regardless of color identity")?;
            Some(DeckRule::AnyIdentity { cards, said: AnyIdentitySaid::IncludeAll })
        },
        |p| {
            p.words("you may include")?;
            let cards = filter(p)?;
            p.words("of any color in your deck regardless of color identity")?;
            Some(DeckRule::AnyIdentity { cards, said: AnyIdentitySaid::IncludeOfAnyColor })
        },
        |p| {
            p.words("the color identity of")?;
            let cards = filter(p)?;
            p.words("in your deck can include one color of your choice not in your commander 's color identity")?;
            Some(DeckRule::OneMoreColor { cards })
        },
        |p| {
            p.words("your deck can have")?;
            can_have_one(p)
        },
    )
}
