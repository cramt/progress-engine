//! Effects joined into clauses and sentences, with what may lead or trail them.

use super::*;

/// "You gain 2 life for each basic land type among lands you control"
/// (Wandering Stream), "you gain 1 life for each creature you control": a
/// life gain, a token creation (named or not), a counter placement, a life
/// loss, damage, a mill or a discard is one event of that many, never one event per thing
/// counted (the Ajani's Pridemate ruling; CR 701.9b), so the count is the
/// verb's own amount ([for-each-is-the-amount]). The clause comes back
/// unchanged when its verb has no amount of one to four to scale.
pub(crate) fn per_count(e: Effect, per: Amount) -> Result<Effect, Box<Effect>> {
    let scaled = |n: &Amount| match n {
        Amount::N(1) => Some(per.clone()),
        Amount::N(2) => Some(Amount::Twice(Box::new(per.clone()))),
        Amount::N(3) => Some(Amount::Thrice(Box::new(per.clone()))),
        // "You gain 4 life for each creature you control" (Marshaling the
        // Troops): twice twice that many, there being no amount for four
        // times.
        Amount::N(4) => Some(Amount::Twice(Box::new(Amount::Twice(Box::new(
            per.clone(),
        ))))),
        _ => None,
    };
    // "discards a card": a described card ("a creature card") is left
    // looping, as [for-each-basic-land-type] first left it.
    let one_card = |what: &Objects| {
        what.quant == Quant::One
            && what.filter
                == (Filter {
                    kind: Some(Noun::Card),
                    ..Filter::default()
                })
    };
    Ok(match e {
        Effect::GainLife { who, n } if scaled(&n).is_some() => Effect::GainLife {
            who,
            n: scaled(&n).unwrap(),
        },
        Effect::LoseLife { who, n } if scaled(&n).is_some() => Effect::LoseLife {
            who,
            n: scaled(&n).unwrap(),
        },
        Effect::Create { who, n, token } if scaled(&n).is_some() => Effect::Create {
            who,
            n: scaled(&n).unwrap(),
            token,
        },
        Effect::CreateNamed {
            who,
            n,
            token,
            name,
        } if scaled(&n).is_some() => Effect::CreateNamed {
            who,
            n: scaled(&n).unwrap(),
            token,
            name,
        },
        Effect::PutCounters { n, kind, on } if scaled(&n).is_some() => Effect::PutCounters {
            n: scaled(&n).unwrap(),
            kind,
            on,
        },
        // "remove a +1/+1 counter from this creature for each card in
        // target opponent's hand" (Descendant of Masumaro): one removal of
        // that many, as its putting half.
        Effect::RemoveCounters { n, kind, from } if scaled(&n).is_some() => {
            Effect::RemoveCounters {
                n: scaled(&n).unwrap(),
                kind,
                from,
            }
        }
        Effect::Damage {
            source,
            n,
            to,
            unpreventable,
            excess_to,
        } if scaled(&n).is_some() => Effect::Damage {
            source,
            n: scaled(&n).unwrap(),
            to,
            unpreventable,
            excess_to,
        },
        Effect::Mill { who, n } if scaled(&n).is_some() => Effect::Mill {
            who,
            n: scaled(&n).unwrap(),
        },
        Effect::Discard { who, what } if one_card(&what) => Effect::Discard {
            who,
            what: Objects {
                quant: Quant::N(per),
                filter: what.filter,
            },
        },
        e => return Err(Box::new(e)),
    })
}

/// Whether a clause, before binding, says a reference back to an object or
/// a player ("it", "that creature", "its controller", "that player") that
/// may be a loop's pass's: in a loop "for each" `players` or not, any
/// object said back, but "that player" only when the loop is over players.
/// "For each card exiled this way, that player loses 1 life" (Suffer the
/// Past) names the player the cards were exiled from.
fn names_pass(e: &Effect, players: bool) -> bool {
    struct Back(bool, bool);
    impl Visitor for Back {
        fn enter(&mut self, o: &mut Objects) -> bool {
            self.0 |= matches!(o.quant, Quant::Unresolved(_) | Quant::Itself);
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        fn player(&mut self, p: &mut Player) {
            self.0 |= self.1 && *p == Player::That;
        }
    }
    let mut v = Back(false, players);
    e.clone().walk(&mut v);
    v.0
}

/// "Create a 2/2 green Wolf creature token for each time it was kicked",
/// "For each 1 damage prevented this way, put a +1/+1 counter on that
/// creature", "For each odd result, create …": a lone clause counted once
/// per kick, point, result or vote is the verb's own amount where it has one
/// ([for-each-is-the-amount]), and a `Repeat` of the clauses otherwise. The
/// `Err` is the clause that keeps looping, for a caller that marks it first.
pub(crate) fn repeat(times: Amount, then: Vec<Effect>) -> Effect {
    match <[Effect; 1]>::try_from(then) {
        Ok([e]) => per_count(e, times.clone()).unwrap_or_else(|e| Effect::Repeat {
            times,
            then: vec![*e],
        }),
        Err(then) => Effect::Repeat { times, then },
    }
}

/// What can trail an effect and qualify it: "unless that player pays {1}",
/// "for each creature you control", "where X is …", "if …", a delayed step.
pub(super) fn suffixed(p: &mut P, mut e: Effect) -> Effect {
    // "Create X … tokens with toxic 1 and "This token can't block." If X is
    // 5 or more, destroy all other creatures." (White Sun's Twilight): the
    // quote's period ended the sentence, so nothing after it qualifies the
    // clause ([quote-ends-sentence]).
    if p.after_quoted_period() {
        return e;
    }
    loop {
        if let Some((who, cost)) = p.attempt(|p| {
            p.word("unless")?;
            // "unless any player pays {1}" (Rhystic Cave): each player in
            // turn order may pay, and one payment is enough
            // ([unless-any-player]).
            let who = alt!(p; |p| p.words("any player").map(|_| Player::APlayer), player)?;
            let cost = unless_costs(p)?;
            // "unless you sacrifice three creatures, pay 3 life, and have …":
            // a list of what stops it that this rule reads only the first of.
            // Leaving the rest as instructions of their own would misread it.
            if p.attempt(|p| { p.tok(&Tok::Comma)?; p.one_of(&["pay", "sacrifice", "discard", "and"]) }).is_some() {
                return None;
            }
            Some((who, cost))
        }) {
            e = Effect::Unless {
                effect: Box::new(e),
                who,
                cost,
            };
        } else if let Some(post) = matches!(&e, Effect::Exile(o) | Effect::Destroy { what: o, .. } if matches!(o.quant, Quant::Each | Quant::All))
            .then(|| p.attempt(unless_each))
            .flatten()
        {
            // "exile each permanent unless it's colorless or it's only the
            // color its controller chose" (Selective Obliteration): the
            // "unless" says which permanents, each tested on its own, so it
            // is the objects' filter and not one condition on the spell.
            if let Effect::Exile(o) | Effect::Destroy { what: o, .. } = &mut e {
                o.filter.posts.push(post);
            }
        } else if let Some(mut cond) = p.attempt(|p| {
            // "unless it has the same name as another card exiled this way".
            p.word("unless")?;
            condition(p)
        }) {
            after_clause(&e, &mut cond);
            e = Effect::If {
                order: ClauseOrder::Trailing,
                cond: Condition::Not(Box::new(cond)),
                then: vec![e],
            };
        } else if let Some(per) = p.attempt(|p| {
            // Domain: "gets -1/-1 until end of turn for each basic land type
            // among lands you control" is the clause once per type counted
            // as it resolves, as "for each time" is ([for-each-basic-land-type]).
            // A pump that also grants keywords grants them outside the
            // loop ([grant-outside-loop]). "for each card type among cards
            // discarded this way" (Kefka) counts the same way
            // ([for-each-card-type]).
            p.words("for each")?;
            let kind = p.one_of(&["basic land type", "card type", "creature type", "different mana value", "different power", "different toughness"])?;
            p.word("among")?;
            let among = Box::new(objects(p)?);
            Some(match kind {
                "basic land type" => Amount::NumberOfBasicLandTypes(among),
                "card type" => Amount::NumberOfCardTypes(among),
                // "Draw a card for each different mana value among nonland
                // permanents you control" (Lunar Insight) ([different-values-among]).
                "different mana value" => Amount::DifferentValuesAmong { stat: Stat::ManaValue, among },
                // "Draw a card for each different power among creatures
                // you control" (Golden Ratio).
                "different power" => Amount::DifferentValuesAmong { stat: Stat::Power, among },
                "different toughness" => Amount::DifferentValuesAmong { stat: Stat::Toughness, among },
                _ => Amount::NumberOfCreatureTypes(among),
            })
        }) {
            // A draw is a card at a time anyway (CR 121.2) and a pump has
            // no amount of its own, so those repeat.
            e = per_count(e, per.clone()).unwrap_or_else(|e| Effect::Repeat {
                times: per,
                then: vec![*e],
            });
        } else if let Some(counted) = p.attempt(|p| {
            // "~ deals 2 damage to target tapped creature for each card
            // you've drawn this turn" (Niko Aris), "Add {C} for each card
            // you've drawn this turn" (Kydele): a count as domain's is, the
            // verb's amount, or a repeat of an added mana
            // ([for-each-card-drawn]). A pump is left unread: under
            // "Until end of turn" its grant split from the loop kept a second,
            // unbound target (Fists of Flame).
            p.words("for each card you've drawn this turn")?;
            let per = Amount::CardsDrawnThisTurn(Player::You);
            match per_count(e.clone(), per.clone()) {
                Ok(c) => Some(c),
                Err(e) if matches!(*e, Effect::AddMana(_)) => Some(Effect::Repeat { times: per, then: vec![*e] }),
                Err(_) => None,
            }
        }) {
            e = counted;
        } else if p.attempt(|p| p.words("for each creature in your party")).is_some() {
            // A count as domain's is, the verb's amount or a repeat ([party]).
            let per = Amount::PartySize(Player::You);
            e = per_count(e, per.clone()).unwrap_or_else(|e| Effect::Repeat {
                times: per,
                then: vec![*e],
            });
        } else if let Some(counted) = p.attempt(|p| {
            // "You gain 1 life for each of its colors" (Breathe Your Last),
            // "put a +1/+1 counter on ~ for each of that spell's colors"
            // (Ramos): a count of one object's colors, as domain's is, and
            // the verb's own amount ([per-its-colors]). A clause with no
            // amount to scale is left unread: a `Repeat` walks its count
            // before its clause, so "its" would have nothing to refer to
            // (Might of the Nephilim).
            p.words("for each of")?;
            let of = alt!(p;
                |p| p.word("its").map(|_| antecedent()),
                |p| { let o = objects(p)?; p.tok(&Tok::Possessive)?; Some(o) },
            )?;
            p.word("colors")?;
            per_count(e.clone(), Amount::NumberOfColors(Box::new(Palette::ColorsOf(Box::new(of))))).ok()
        }) {
            e = counted;
        } else if let Some(among) = p.attempt(|p| {
            p.words("for each color among")?;
            objects(p)
        }) {
            e = Effect::ForEachColor {
                among: Palette::ColorsOf(Box::new(among)),
                then: vec![e],
            };
        } else if let Some(times) = matches!(e, Effect::Copy { .. })
            .then(|| {
                // "Copy target triggered ability you control twice", "copy
                // that spell X times": the copy made that many times.
                p.attempt(|p| {
                    alt!(p;
                        |p| p.word("twice").map(|_| Amount::N(2)),
                        |p| { let n = amount(p)?; p.word("times")?; Some(n) },
                    )
                })
            })
            .flatten()
        {
            e = Effect::Repeat {
                times,
                then: vec![e],
            };
        } else if let Some(times) = p.attempt(|p| {
            // "copy it for each time you've cast your commander from the
            // command zone this game": the effect once per cast.
            p.words("for each")?;
            each_time(p)
        }) {
            // "copy it for each time you've cast your commander": "it" was
            // said before the commander was named. "Create a 2/2 green Wolf
            // creature token for each time it was kicked" is one creation.
            e = per_count(e, times.clone()).unwrap_or_else(|e| {
                let mut e = *e;
                e.walk(&mut BeforeEach);
                Effect::Repeat {
                    times,
                    then: vec![e],
                }
            });
        } else if p
            .attempt(|p| {
                // "Put a -1/-1 counter on this creature for each 1 damage
                // prevented this way" (Phyrexian Hydra): once per point, as
                // when it leads ([prevented-each-point]).
                p.words("for each")?;
                (number(p)? == 1).then_some(())?;
                p.words("damage prevented this way")
            })
            .is_some()
        {
            e = repeat(Amount::DamagePrevented, vec![e]);
        } else if let Some(times) = p.attempt(|p| {
            // "add {R} for each 1 life your opponents have lost this turn"
            // (Neheb, the Eternal): once per point ([for-each-life-point]).
            p.words("for each")?;
            super::amounts::one_life_this_turn(p)
        }) {
            e = repeat(times, vec![e]);
        } else if let Some(each) = p.attempt(|p| {
            p.words("for each")?;
            // "you lose 1 life for each of the exiled cards" (Spoils of the
            // Vault): "of" before a reference, as the leading form takes it.
            alt!(p;
                |p| { p.word("of")?; pronoun(p) },
                objects,
            )
        }) {
            // "it gets +1/+0 … for each other attacking creature": every
            // reference back in the clause was said before the loop's noun,
            // so none of them is the object a pass counts.
            // "You gain 1 life for each creature you control": one event of
            // that many ([for-each-is-the-amount]).
            e = per_count(e, Amount::CountOf(Box::new(each.clone()))).unwrap_or_else(|e| {
                let mut e = *e;
                e.walk(&mut BeforeEach);
                Effect::ForEach {
                    order: ClauseOrder::Trailing,
                    each,
                    then: vec![e],
                }
            });
        } else if let Some(x) = p.attempt(|p| {
            p.attempt(|p| p.tok(&Tok::Comma));
            p.words("where x is")?;
            measure(p)
        }) {
            // "becomes an X/X Elemental creature …, where X is …. It's
            // still a land." (Destiny Spinner): what it keeps, said after
            // the definition of X ([still-a-land]).
            if let Effect::Becomes { types, keeps, .. } = &mut e {
                if *keeps == Keeps::implied_by(types) {
                    if let Some(k) = p.attempt(super::effects::still) {
                        *keeps = k;
                    }
                }
            }
            e = Effect::Where { then: vec![e], x };
        } else if let Some(mut cond) = p.attempt(|p| {
            p.word("if")?;
            condition(p)
        }) {
            after_clause(&e, &mut cond);
            e = Effect::If {
                order: ClauseOrder::Trailing,
                cond,
                then: vec![e],
            };
        } else if let Some(of) = p.attempt(|p| {
            // "exile it instead of putting it into its owner's graveyard".
            p.words("instead of putting")?;
            alt!(p;
                put_rest,
                // "exile it instead of putting it anywhere else": anywhere
                // but exile.
                |p| {
                    if !matches!(e, Effect::Exile(_)) { return None; }
                    let what = pronoun(p)?;
                    p.words("anywhere else")?;
                    Some(Effect::Move { what, from: None, to: Zone::AnywhereOtherThan(Box::new(Zone::Exile)), tapped: false, transformed: false, under: None, order: None })
                },
            )
        }) {
            e = Effect::InsteadOf {
                then: Box::new(e),
                of: Box::new(of),
            };
        } else if let Some(to) = p.attempt(|p| {
            // "put it on top of its owner's library instead of into that
            // player's graveyard": the same object, its verb said once.
            if !matches!(e, Effect::Move { .. }) {
                return None;
            }
            p.words("instead of into")?;
            zone(p)
        }) {
            let Effect::Move { what, .. } = &e else {
                unreachable!("checked above")
            };
            let of = Effect::Move { what: what.clone(), from: None, to, tapped: false, transformed: false, under: None, order: None };
            e = Effect::InsteadOf {
                then: Box::new(e),
                of: Box::new(of),
            };
        } else if let Some(s) = p.attempt(|p| {
            alt!(p;
                |p| { p.words("at the beginning of")?; step(p) },
                // "destroy that creature at end of combat": as the end of
                // combat step begins (CR 511.2).
                |p| p.words("at end of combat").map(|_| Step::EndOfCombat(Whose::The)),
            )
        }) {
            e = Effect::Delayed {
                step: s,
                then: vec![e],
            };
        } else if let Some(event) = p.attempt(|p| {
            // "Exile those tokens when ~ leaves the battlefield" (Mysterio,
            // Master of Illusion): a delayed trigger said after its effect
            // ([trailing-when-leaves]). Only a leaving of the battlefield,
            // and only at the sentence's end. Not when the effect says "its
            // owner's" or "its controller's": the resolver walks the event
            // first, so its object would take a pronoun said before it
            // (Portcullis's "under its owner's control" became the
            // artifact's owner).
            let s = format!("{e:?}");
            if s.contains("OwnerOf(Objects { quant: Unresolved") || s.contains("ControllerOf(Objects { quant: Unresolved") {
                return None;
            }
            p.word("when")?;
            let ev = event(p)?;
            matches!(ev, Event::Leaves { from: Zone::Battlefield, .. }).then_some(())?;
            matches!(p.peek(), Some(Tok::Period) | None).then_some(ev)
        }) {
            e = Effect::DelayedWhen {
                event,
                then: vec![e],
            };
        } else {
            return e;
        }
    }
}

/// What a player does to stop an "unless": "pays {1}", or a cost said as
/// its own verb, "sacrifices a nonland permanent or discards a card".
pub(super) fn unless_costs(p: &mut P) -> Option<Vec<Cost>> {
    // "sacrifice it unless you pay its mana cost [reduced by {2}]" (Pendrell
    // Flux, Flash): the mana cost of the object it names.
    if let Some(c) = p.attempt(|p| {
        p.verb("pay")?;
        p.words("its mana cost")?;
        Some(vec![super::effects::mana_cost_less(p, antecedent())])
    }) {
        return Some(c);
    }
    // "tap this creature unless you pay 1 life" (Carnophage): the life is
    // the cost ([unless-pay-life]). Not "N life for each …", a payment per
    // object this arm doesn't hold.
    if let Some(c) = p.attempt(|p| {
        p.verb("pay")?;
        let n = amount(p)?;
        p.word("life")?;
        if p.at("for") {
            return None;
        }
        Some(vec![Cost::PayLife(n)])
    }) {
        return Some(c);
    }
    if let Some(c) = p.attempt(|p| {
        p.verb("pay")?;
        let c = costs(p)?;
        Some(per_costs(p, c))
    }) {
        return Some(c);
    }
    let one = |p: &mut P| {
        alt!(p;
            |p| { p.verb("sacrifice")?; objects(p).map(Cost::Sacrifice) },
            |p| { p.verb("discard")?; objects(p).map(Cost::Discard) },
            // "sacrifice it unless you tap an untapped permanent you
            // control" (Command Bridge) ([unless-tap]): the cost "tap an
            // untapped …" says as an activated ability's cost.
            |p| {
                p.verb("tap")?;
                let x = objects(p)?;
                let untapped = |g: &Vec<Adj>| g.contains(&Adj::State(State::Untapped));
                (!x.filter.alts.is_empty() && x.filter.alts.iter().all(untapped)).then_some(Cost::TapUntapped(x))
            },
            // "sacrifice it unless you return an untapped Plains you control
            // to its owner's hand" (Karoo).
            |p| {
                p.verb("return")?;
                let x = objects(p)?;
                p.word("to")?;
                if owners_hand(p)? != Zone::OwnersHand { return None; }
                Some(Cost::ReturnToHand(x))
            },
        )
    };
    let mut v = vec![one(p)?];
    while let Some(c) = p.attempt(|p| {
        p.word("or")?;
        one(p)
    }) {
        v.push(c);
    }
    Some(vec![if v.len() == 1 {
        v.remove(0)
    } else {
        Cost::OneOf(v)
    }])
}

/// "Destroy target artifact, target creature, target enchantment, and
/// target land": one verb, a list of objects, so one effect per object.
fn object_list(p: &mut P) -> Option<Vec<Objects>> {
    let mut v = vec![objects(p)?];
    while let Some(o) = p.attempt(|p| {
        p.tok(&Tok::Comma)?;
        p.attempt(|p| p.word("and"));
        objects(p)
    }) {
        v.push(o);
    }
    if v.len() > 2 {
        return Some(v);
    }
    // "Destroy target artifact and target enchantment", "untap it and all
    // Samurai you control": two, where the clause ends after the second.
    let second = p.attempt(|p| {
        p.word("and")?;
        let o = objects(p)?;
        matches!(p.peek(), Some(Tok::Period | Tok::Comma) | None).then_some(o)
    })?;
    (v.len() == 1).then(|| vec![v.remove(0), second])
}

pub(super) fn clause(p: &mut P) -> Option<Vec<Effect>> {
    let v = alt!(p;
        // "you gain life and draw cards equal to its power", "You draw cards
        // and lose life equal to the number of counters removed this way":
        // one amount said once for both.
        |p| {
            let who = subject_player(p);
            type Make = fn(Player, Amount) -> Effect;
            let part = |p: &mut P| -> Option<Make> {
                alt!(p;
                    |p| { p.verb("gain")?; p.word("life")?; Some((|who, n| Effect::GainLife { who, n }) as Make) },
                    |p| { p.verb("lose")?; p.word("life")?; Some((|who, n| Effect::LoseLife { who, n }) as Make) },
                    |p| { p.verb("draw")?; p.word("cards")?; Some((|who, n| Effect::Draw { who, n }) as Make) },
                )
            };
            let a = part(p)?;
            p.word("and")?;
            let b = part(p)?;
            p.words("equal to")?;
            let n = measure(p)?;
            Some(vec![a(who.clone(), n.clone()), b(who, n)])
        },
        |p| {
            p.word("destroy")?;
            let v = object_list(p)?;
            let no_regen = cant_be_regenerated(p, &v);
            Some(v.into_iter().map(|what| Effect::Destroy { what, no_regen }).collect())
        },
        |p| { p.word("exile")?; object_list(p).map(|v| v.into_iter().map(Effect::Exile).collect()) },
        // "Counter all spells your opponents control and all abilities your
        // opponents control" (Glen Elendra's Answer): a counter each, as
        // "destroy" and "exile" say two ([counter-both]). An "unless" ends
        // no clause `object_list` takes, so it stays the one `Counter`'s.
        |p| {
            p.word("counter")?;
            object_list(p).map(|v| v.into_iter().map(|what| Effect::Counter { what, unless: None }).collect())
        },
        // "Return target creature and target land to their owners' hands"
        // (Churning Eddy), "Return this card and target land card from your
        // graveyard to the battlefield tapped" (Sandman): one verb, one
        // destination, a move each ([return-both]).
        |p| {
            p.word("return")?;
            let mut v = vec![objects(p)?];
            while let Some(o) = p.attempt(|p| {
                p.tok(&Tok::Comma)?;
                if p.peek_word() == Some("and") { return None; }
                objects(p)
            }) {
                v.push(o);
            }
            if v.len() == 1 { p.word("and")?; } else { p.words(", and")?; }
            v.push(objects(p)?);
            // "this card and target land card from your graveyard", "up to
            // one target instant card and up to one target sorcery card from
            // your graveyard": the zone said last is where each card before
            // it is too, as in "Return this card from your graveyard". A
            // permanent said bare is on the battlefield, so it keeps none.
            if let Some(z @ Post::In(_)) = v.last().and_then(|b| b.filter.posts.last()).cloned() {
                let n = v.len() - 1;
                for a in &mut v[..n] {
                    let card = a.quant == Quant::SelfRef || a.filter.kind == Some(Noun::Card);
                    if card && !a.filter.posts.iter().any(|q| matches!(q, Post::In(_))) {
                        a.filter.posts.push(z.clone());
                    }
                }
            }
            let from = p.attempt(|p| { p.word("from")?; super::zones::zone(p) });
            p.word("to")?;
            let to = super::zones::destination(p)?;
            // "… to the battlefield. They are 5/5 Elemental creatures"
            // (Relive the Past): the next sentence's "they" is every object
            // of the list, and a reference binds one, so the list stays
            // unread rather than make one card the 5/5.
            let they = |w: &str| w == "they" || w == "those";
            if matches!(p.peek(), Some(Tok::Period)) && matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if they(w)) {
                return None;
            }
            Some(v.into_iter().map(|what| to.clone().moving(what, from.clone(), None)).collect())
        },
        // "create a Food token and a Treasure token": two tokens, one verb.
        // "create a Clue token, a Food token, and a Treasure token" (Fae
        // Offering): three or more, the list's last joined by ", and"
        // ([token-list]).
        |p| {
            p.word("create")?;
            let mut v = vec![token(p)?];
            while let Some(t) = p.attempt(|p| {
                p.tok(&Tok::Comma)?;
                if p.peek_word() == Some("and") { return None; }
                token(p)
            }) {
                v.push(t);
            }
            if v.len() == 1 { p.word("and")?; } else { p.words(", and")?; }
            v.push(token(p)?);
            if !matches!(p.peek(), Some(Tok::Period | Tok::Comma) | None) { return None; }
            let who = p.implied.clone().unwrap_or(Player::You);
            Some(v.into_iter().map(|(n, token)| Effect::Create { who: who.clone(), n, token }).collect())
        },
        // "put a +1/+1 counter on target creature you control and a plan
        // counter on this enchantment" (Landfall lines): one verb, two puts
        // ([put-and-put]).
        |p| {
            let put = |p: &mut P| -> Option<Effect> {
                let n = super::amounts::amount_a(p)?;
                let kind = super::mana::counter_kind(p)?;
                p.one_of(&["counters", "counter"])?;
                p.word("on")?;
                let on = objects(p)?;
                Some(Effect::PutCounters { n, kind, on })
            };
            p.word("put")?;
            let a = put(p)?;
            p.word("and")?;
            let b = put(p)?;
            if !matches!(p.peek(), Some(Tok::Period | Tok::Comma) | None) { return None; }
            Some(vec![a, b])
        },
        // "Tap and goad the chosen creatures" (Fell Beast's Shriek), "Untap
        // and goad that creature" (Besmirch): both verbs act on the object
        // ([tap-and-act]).
        |p| {
            let tap = p.one_of(&["tap", "untap"])? == "tap";
            p.word("and")?;
            let name = effects::keyword_action_verb(p)?;
            let what = objects(p)?;
            let first = if tap { Effect::Tap(what.clone()) } else { Effect::Untap(what.clone()) };
            Some(vec![first, Effect::ActionOn { who: Player::You, name, what }])
        },
        |p| { p.word("tap")?; object_list(p).map(|v| v.into_iter().map(Effect::Tap).collect()) },
        |p| { p.word("untap")?; object_list(p).map(|v| v.into_iter().map(Effect::Untap).collect()) },
        // "Whenever you attack this turn, …": a delayed trigger for the turn.
        |p| {
            p.word("whenever")?;
            let event = event(p)?;
            // "… this combat," (Stensian Sanguinist) lasts the combat.
            let dur = if p.one_of(&["this turn", "this combat"])? == "this turn" { Duration::ThisTurn } else { Duration::ThisCombat };
            p.tok(&Tok::Comma)?;
            let event = intervening(p, event);
            let then = delayed_body(p)?;
            Some(vec![Effect::During { dur, then: vec![Effect::DelayedWhenever { event, then }] }])
        },
        // "Until end of turn, whenever a player taps an Island for mana, …".
        |p| {
            p.word("whenever")?;
            let event = event(p)?;
            p.tok(&Tok::Comma)?;
            let event = intervening(p, event);
            let then = delayed_body(p)?;
            Some(vec![Effect::DelayedWhenever { event, then }])
        },
        // "For each odd result, create …": once per die that came up odd.
        |p| {
            p.words("for each")?;
            let parity = alt!(p;
                |p| p.word("odd").map(|_| Parity::Odd),
                |p| p.word("even").map(|_| Parity::Even),
            )?;
            p.words("result ,")?;
            Some(vec![repeat(Amount::RolledResults(parity), clauses(p)?)])
        },
        // "For each evidence vote, investigate." (CR 701.38): once per vote.
        |p| {
            p.words("for each")?;
            let w = super::conditions::vote_option(p, "vote")?;
            p.words("vote ,")?;
            Some(vec![repeat(Amount::Votes(w), clauses(p)?)])
        },
        // "For each five counters removed this way, take an extra turn after
        // this one" (Sage of Hours): once per whole group of five, as "for
        // every seven cards" counts ([for-each-n]).
        |p| {
            p.words("for each")?;
            let n = number(p).filter(|n| *n >= 2)?;
            let of = objects(p)?;
            (of.quant == Quant::Plural).then_some(())?;
            p.tok(&Tok::Comma)?;
            Some(vec![repeat(Amount::Every { n, of: Box::new(of) }, clauses(p)?)])
        },
        // "For each 1 damage prevented this way, create …": once per point.
        |p| {
            p.words("for each")?;
            (number(p)? == 1).then_some(())?;
            p.words("damage prevented this way ,")?;
            Some(vec![repeat(Amount::DamagePrevented, clauses(p)?)])
        },
        // "creatures you control have base power and toughness X/X and gain
        // all creature types": one subject, two effects. A base size is what
        // "becomes X/X" sets (CR 613.4b), so it is a `Becomes`.
        |p| {
            let what = objects(p)?;
            p.verb("have")?;
            p.words("base power and toughness")?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            // "this creature has base power and toughness 4/2 until end of
            // turn and gains first strike until end of turn" (Battlegate
            // Mimic): one duration said for each half ([twice-said-duration]).
            let first = p.attempt(duration);
            let also = first.is_none() && p.attempt(|p| { p.word("and")?; p.verb("gain")?; p.words("all creature types") }).is_some();
            // "has base power and toughness 10/10 and gains trample,
            // annihilator 2, and haste": the keywords of the same effect,
            // as "becomes a 4/4 … and gains flying" (Flayer of Loyalties).
            let gains = if also { vec![] } else {
                p.attempt(|p| { p.word("and")?; p.verb("gain")?; super::keyword_list(p) }).unwrap_or_default()
            };
            let dur = match first {
                None => p.attempt(duration).unwrap_or(Duration::Permanent),
                Some(d) if gains.is_empty() => d,
                Some(d) => {
                    if p.attempt(duration)? != d { return None; }
                    d
                }
            };
            let mut v = vec![Effect::Becomes { what: what.clone(), pt: Some(pt), types: vec![], gains, keeps: Keeps::implied_by(&[]), dur: dur.clone() }];
            if also {
                v.push(Effect::AlsoIs { what, types: TypeSet::EveryCreatureType, dur });
            } else if dur != Duration::Permanent && p.ahead("and can't") {
                // "… 3/3 until end of turn and can't be blocked this turn"
                // (Riverfall Mimic): a rule with its own duration, as after
                // a bonus.
                p.word("and")?;
                let (rule, dur) = super::effects::restriction_lasting(p)?;
                v.push(Effect::Restrict { what, rule, dur });
            }
            Some(v)
        },
        // "That creature can't be blocked this turn and has base power and
        // toughness 1/1 until end of turn" (Atomic Microsizer): a rule with
        // its own duration, then a base size, one subject, the reverse of
        // Riverfall Mimic's order ([restrict-then-base-pt]).
        |p| {
            let what = objects(p)?;
            let (rule, rule_dur) = super::effects::restriction_lasting(p)?;
            p.word("and")?;
            p.verb("have")?;
            p.words("base power and toughness")?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(vec![
                Effect::Restrict { what: what.clone(), rule, dur: rule_dur },
                Effect::Becomes { what, pt: Some(pt), types: vec![], gains: vec![], keeps: Keeps::implied_by(&[]), dur },
            ])
        },
        // "Until end of turn, this creature has base power 4 and gains
        // trample" (Turtle-Duck): the base power alone, then keywords for
        // the same subject, as Moon Girl's base size and "they gain"
        // ([has-base-power]).
        |p| {
            let what = objects(p)?;
            p.verb("have")?;
            p.words("base power")?;
            let Tok::Num(n) = p.peek()? else { return None };
            let n = *n;
            p.bump();
            p.word("and")?;
            p.verb("gain")?;
            let gains = super::keyword_list(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(vec![
                Effect::BaseBecomes { what: what.clone(), power: Some(Amount::N(n)), toughness: None, dur: dur.clone() },
                Effect::Modify { what, pt: None, gains, dur },
            ])
        },
        // "another target creature gets +2/+2 and loses all abilities until
        // end of turn" (Invasion of Muraganda), "get -2/-2 and lose flying
        // until end of turn": one subject, one trailing duration for both.
        |p| {
            let what = objects(p)?;
            p.attempt(|p| p.word("each"));
            p.verb("get")?;
            let pt = pt_signed(p)?;
            p.word("and")?;
            p.verb("lose")?;
            let lost = super::statics::lost(p)?;
            let dur = duration(p)?;
            Some(vec![
                Effect::Modify { what: what.clone(), pt: Some(pt), gains: vec![], dur: dur.clone() },
                Effect::Loses { what, lost, dur },
            ])
        },
        // "Up to two target creatures each get +2/+0 and gain all creature
        // types until end of turn" (Blades of Velis Vel): a bonus and every
        // creature type, one subject, one duration ([all-creature-types]).
        |p| {
            let what = objects(p)?;
            p.attempt(|p| p.word("each"));
            p.verb("get")?;
            let pt = pt_signed(p)?;
            p.word("and")?;
            p.verb("gain")?;
            p.words("all creature types")?;
            // "Until end of turn, creatures you control get +2/+0 and gain
            // all creature types" (Volatile Claws): the duration said first.
            let dur = match p.attempt(duration) {
                Some(d) => d,
                None if p.during => Duration::Permanent,
                None => return None,
            };
            Some(vec![
                Effect::Modify { what: what.clone(), pt: Some(pt), gains: vec![], dur: dur.clone() },
                Effect::AlsoIs { what, types: TypeSet::EveryCreatureType, dur },
            ])
        },
        // "This creature gets +1/+1 and becomes the color of your choice
        // until end of turn" (Wild Mongrel), "gets +3/+3 and becomes a Bear
        // Berserker until end of turn" (Ursine Champion): a bonus (layer 7c)
        // and new types or a colour (layers 4 and 5), one subject, one
        // duration ([gets-and-becomes]).
        |p| {
            let what = objects(p)?;
            p.verb("get")?;
            let pt = pt_signed(p)?;
            p.word("and")?;
            p.verb("become")?;
            p.attempt(|p| p.one_of(&["a", "an"]));
            let types = becomes_types(p);
            if types.is_empty() { return None; }
            let kept = p.attempt(keeps);
            let dur = match p.attempt(duration) {
                Some(d) => d,
                None if p.during => Duration::Permanent,
                None => return None,
            };
            let keeps = kept.unwrap_or_else(|| Keeps::implied_by(&types));
            Some(vec![
                Effect::Modify { what: what.clone(), pt: Some(pt), gains: vec![], dur: dur.clone() },
                Effect::Becomes { what, pt: None, types, gains: vec![], keeps, dur },
            ])
        },
        // "This land becomes a 2/2 creature with all creature types until end
        // of turn. It's still a land.": the new types, and all creature types
        // on top of them.
        // "becomes a 4/3 creature with vigilance and all creature types"
        // (Faceless Haven): its keywords first ([all-creature-types]).
        |p| {
            if !p.ahead("all creature types") { return None; }
            let what = objects(p)?;
            p.verb("become")?;
            p.one_of(&["a", "an"])?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            let types = group(p)?;
            p.word("with")?;
            let gains = p.attempt(|p| {
                let k = super::keyword_list(p)?;
                p.attempt(|p| p.tok(&Tok::Comma));
                p.word("and")?;
                Some(k)
            }).unwrap_or_default();
            p.words("all creature types")?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            let keeps = still(p).unwrap_or_else(|| Keeps::implied_by(&types));
            Some(vec![
                Effect::Becomes { what: what.clone(), pt: Some(pt), types, gains, keeps, dur: dur.clone() },
                Effect::AlsoIs { what, types: TypeSet::EveryCreatureType, dur },
            ])
        },
        // "Until end of turn, creatures target player controls lose all
        // abilities and have base power and toughness 0/2" (Sudden Spoiling):
        // the abilities lost and the base size set, one subject, one
        // duration (layers 6 and 7b, CR 613.1f, 613.4b).
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            p.words("all abilities and")?;
            p.verb("have")?;
            p.words("base power and toughness")?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(vec![
                Effect::Loses { what: what.clone(), lost: vec![Lost::All { other: false, of: Characteristic::Abilities }], dur: dur.clone() },
                Effect::Becomes { what, pt: Some(pt), types: vec![], gains: vec![], keeps: Keeps::implied_by(&[]), dur },
            ])
        },
        // "She loses all abilities and gains haste" (Hellcat, Undying
        // Vigilante): the abilities lost, then the keywords gained, in the
        // order written so what it gains it keeps (CR 608.2c, 613.7b), one subject,
        // one duration ([loses-and-gains]).
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            p.words("all abilities and")?;
            p.verb("gain")?;
            let gains = super::keyword_list(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(vec![
                Effect::Loses { what: what.clone(), lost: vec![Lost::All { other: false, of: Characteristic::Abilities }], dur: dur.clone() },
                Effect::Modify { what, pt: None, gains, dur },
            ])
        },
        // "this creature loses defender and gains flying" (Gargoyle
        // Sentinel), "gains flying and loses trample" (Canopy Dragon): a
        // named keyword lost and keywords gained, in the order written
        // (CR 608.2c, 613.7b), one subject, one duration
        // ([loses-and-gains]).
        |p| {
            let what = objects(p)?;
            let lose_first = p.peek_word().is_some_and(|w| w == "loses" || w == "lose");
            let (lost, gains) = if lose_first {
                p.verb("lose")?;
                let l = super::keyword_list(p)?;
                p.word("and")?;
                p.verb("gain")?;
                (l, super::keyword_list(p)?)
            } else {
                p.verb("gain")?;
                let g = super::keyword_list(p)?;
                p.word("and")?;
                p.verb("lose")?;
                (super::keyword_list(p)?, g)
            };
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            let lose = Effect::LoseKeywords { what: what.clone(), keywords: lost, dur: dur.clone() };
            let gain = Effect::Modify { what, pt: None, gains, dur };
            Some(if lose_first { vec![lose, gain] } else { vec![gain, lose] })
        },
        // "instead that card is revealed and put on the bottom of that
        // player's library" (Wheel of Sun and Moon): the passive of "reveal
        // that card and put it …", done by this ability's controller as any
        // instruction without a subject is ([passive-reveal-put]).
        |p| {
            let what = objects(p)?;
            if !matches!(what.quant, Quant::Unresolved(_)) { return None; }
            p.words("is revealed and put")?;
            let to = put_to(p)?;
            Some(vec![
                Effect::Reveal { who: Player::You, what: what.clone() },
                to.moving(what, None, None),
            ])
        },
        // "This artifact becomes a 9/9 Phyrexian Construct artifact
        // creature, loses all abilities, and gains indestructible and toxic
        // 9" (Monument to Perfection), "becomes an enchantment and loses all
        // abilities" (Soul Sculptor): the new characteristics, the abilities
        // lost, then the keywords gained, in that order, so what it gains
        // it keeps (CR 608.2c, the order written; 613.7b, 613.7: timestamps;
        // [becomes-loses-gains]). One subject, one duration.
        |p| {
            let what = objects(p)?;
            let mut becomes = effects::becomes(p, what.clone())?;
            let Effect::Becomes { gains: g0, dur: d0, .. } = &becomes else { return None };
            if !g0.is_empty() || *d0 != Duration::Permanent { return None; }
            let gains = alt!(p;
                |p| {
                    p.one_of(&[","])?;
                    p.verb("lose")?;
                    p.words("all abilities")?;
                    p.one_of(&[", and"])?;
                    p.verb("gain")?;
                    super::keyword_list(p)
                },
                |p| {
                    p.word("and")?;
                    p.verb("lose")?;
                    p.words("all abilities")?;
                    Some(vec![])
                },
            )?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            if let Effect::Becomes { dur: d, .. } = &mut becomes { *d = dur.clone(); }
            let mut v = vec![
                becomes,
                Effect::Loses { what: what.clone(), lost: vec![Lost::All { other: false, of: Characteristic::Abilities }], dur: dur.clone() },
            ];
            if !gains.is_empty() {
                v.push(Effect::Modify { what, pt: None, gains, dur });
            }
            Some(v)
        },
        // "Until end of turn, target creature loses all abilities and
        // becomes a blue Frog with base power and toughness 1/1" (Turn to
        // Frog, [loses-and-becomes]): the abilities lost and the new
        // characteristics, one subject, one duration (layers 4, 5, 6 and
        // 7b, CR 613.1d-f, 613.4b). Only a sized becomes.
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            p.words("all abilities and")?;
            let becomes = effects::becomes(p, what.clone())?;
            let Effect::Becomes { pt: Some(_), dur, .. } = &becomes else { return None };
            let dur = dur.clone();
            Some(vec![Effect::Loses { what, lost: vec![Lost::All { other: false, of: Characteristic::Abilities }], dur }, becomes])
        },
        // "each creature target opponent controls loses all abilities,
        // becomes a Coward in addition to its other types, and has base
        // power and toughness 1/1" (Curious Colossus): Turn to Frog's
        // effect with the size said last ([loses-and-becomes]).
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            p.words("all abilities ,")?;
            let mut becomes = effects::becomes(p, what.clone())?;
            let Effect::Becomes { pt: None, types, gains, dur, .. } = &becomes else { return None };
            if types.is_empty() || !gains.is_empty() || *dur != Duration::Permanent { return None; }
            p.words(", and")?;
            p.verb("have")?;
            p.words("base power and toughness")?;
            let size = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            if let Effect::Becomes { pt, dur: d, .. } = &mut becomes {
                *pt = Some(size);
                *d = dur.clone();
            }
            Some(vec![Effect::Loses { what, lost: vec![Lost::All { other: false, of: Characteristic::Abilities }], dur }, becomes])
        },
        // "It's a Skeleton in addition to its other types and has no
        // abilities" (Xu-Ifit): what it is, then every ability lost, as
        // Bronzehide Lion's "It's an Aura … and it loses all other
        // abilities" ([has-no-abilities]).
        |p| {
            let is = effect(p)?;
            let Effect::IsNow { what, .. } = &is else { return None };
            let what = what.clone();
            p.words("and has no abilities")?;
            Some(vec![is, Effect::Loses { what, lost: vec![Lost::All { other: false, of: Characteristic::Abilities }], dur: Duration::Permanent }])
        },
        // "For as long as that land has a blight counter on it, it loses
        // all land types and abilities and has "{T}: Add {C}."" (Ultima):
        // what it loses and each quoted ability it has, one subject.
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            if p.peek_word() != Some("all") { return None; }
            let lost = lost(p)?;
            p.word("and")?;
            p.verb("have")?;
            let mut granted = vec![quoted(p)?];
            while let Some(a) = p.attempt(|p| { p.word("and")?; quoted(p) }) {
                granted.push(a);
            }
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            let mut v = vec![Effect::Loses { what: what.clone(), lost, dur: dur.clone() }];
            v.extend(granted.into_iter().map(|a| Effect::GrantAbility { what: what.clone(), ability: Box::new(a), dur: dur.clone() }));
            Some(v)
        },
        // "Until end of turn, this land becomes a 3/2 red Goblin creature
        // with "Whenever this creature attacks, …". It's still a land.": the
        // new types and keywords, and each quoted ability granted for as
        // long (Hanweir Battlements' kin, the Mutavault-style lands).
        |p| {
            if !p.ahead("\"") { return None; }
            let what = objects(p)?;
            // "they become 3/3 blue Bird creatures": a bare plural pronoun,
            // not read here. "the chosen permanents become Treasure
            // artifacts with "…"" (Kitesail Larcenist) says its noun.
            if p.peek_word() != Some("becomes") && what.quant == Quant::Unresolved(Hint::Antecedent) && what.filter == Filter::default() { return None; }
            p.verb("become")?;
            p.attempt(|p| p.one_of(&["a", "an"]));
            let pt = p.attempt(|p| match p.peek()? { Tok::Pt(pt) if !pt.signed => { let pt = *pt; p.bump(); Some(pt) } _ => None });
            let types = becomes_types(p);
            if types.is_empty() && pt.is_none() { return None; }
            // "… becomes a Human Faerie Detective and gains "Whenever …""
            // (Kellan, Planar Trailblazer), "… becomes a Bear creature in
            // addition to its other types and gains "…"" (Beorn's
            // Hospitality): the same grant as "with", said as a second verb
            // of the one subject ([becomes-and-gains]).
            let kept = p.attempt(keeps);
            alt!(p; |p| p.word("with"), |p| { p.word("and")?; p.verb("gain") })?;
            let (gains, abilities) = keywords_then_quoted(p)?;
            // "becomes a Treasure artifact with "…" and loses all other card
            // types and abilities" (Vraska, Betrayal's Sting): what it loses,
            // one subject and duration with the rest ([becomes-with-loses]).
            let lost = if abilities.is_empty() {
                None
            } else {
                p.attempt(|p| {
                    p.word("and")?;
                    p.verb("lose")?;
                    if p.peek_word() != Some("all") { return None; }
                    lost(p)
                })
            };
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            let keeps = match kept {
                Some(k) => k,
                None => p.attempt(still).unwrap_or_else(|| Keeps::implied_by(&types)),
            };
            let mut v = vec![Effect::Becomes { what: what.clone(), pt, types, gains, keeps, dur: dur.clone() }];
            v.extend(abilities.into_iter().map(|a| Effect::GrantAbility { what: what.clone(), ability: Box::new(a), dur: dur.clone() }));
            if let Some(lost) = lost {
                v.push(Effect::Loses { what, lost, dur });
            }
            Some(v)
        },
        // "gets +2/+2 and gains trample and "Whenever …"", "gains haste,
        // "When …," and "At …"": one "gains" for keywords and abilities, the
        // keywords first.
        |p| {
            if !p.ahead("\"") { return None; }
            let what = objects(p)?;
            p.attempt(|p| p.word("each"));
            let pt = p.attempt(|p| {
                p.verb("get")?;
                let pt = pt_signed(p)?;
                p.word("and")?;
                Some(pt)
            });
            p.verb("gain")?;
            let (gains, abilities) = keywords_then_quoted(p)?;
            if pt.is_none() && gains.is_empty() && abilities.len() < 2 { return None; }
            let dur = match p.attempt(duration) {
                Some(d) => d,
                None if pt.is_some() && !p.during => return None,
                None => Duration::Permanent,
            };
            let mut v = Vec::new();
            if pt.is_some() || !gains.is_empty() {
                v.push(Effect::Modify { what: what.clone(), pt, gains, dur: dur.clone() });
            }
            v.extend(abilities.into_iter().map(|a| Effect::GrantAbility { what: what.clone(), ability: Box::new(a), dur: dur.clone() }));
            Some(v)
        },
        // "gains lifelink until end of turn and can't be blocked this turn",
        // "gets +3/+3 until end of turn and must be blocked this turn if
        // able": one subject, a bonus and a rule, each with its duration.
        |p| {
            if !p.ahead("and can't") && !p.ahead("and must") { return None; }
            let e = effect(p)?;
            let what = match &e {
                Effect::Modify { what, .. } if what.quant != Quant::Next => what.clone(),
                // "creatures your opponents control lose hexproof and shroud
                // and can't have hexproof or shroud" (Arcane Lighthouse).
                Effect::LoseKeywords { what, .. } => what.clone(),
                _ => return None,
            };
            p.word("and")?;
            // "must be blocked this turn if able": the duration inside.
            if p.attempt(|p| p.words("must be blocked this turn if able")).is_some() {
                return Some(vec![e, Effect::Restrict { what, rule: Restriction::MustBeBlocked, dur: Duration::ThisTurn }]);
            }
            let (rule, dur) = super::effects::restriction_lasting(p)?;
            Some(vec![e, Effect::Restrict { what, rule, dur }])
        },
        // "~ deals 1 damage to target player or planeswalker and 1 damage to
        // target creature …": one source, its verb said once.
        |p| {
            // The second "and N damage to" says this is the pair; most damage
            // clauses have one recipient list.
            let has_second = p.t[p.i..].windows(3).any(|w| {
                matches!(w, [Tok::Word(a), Tok::Num(_), Tok::Word(d)] if a == "and" && d == "damage")
            }) || p.ahead("and x damage");
            if !has_second { return None; }
            let source = objects(p)?;
            p.verb("deal")?;
            let one = |p: &mut P| {
                let n = amount(p)?;
                p.words("damage to")?;
                Some((n, recipients(p)?))
            };
            let (n1, to1) = one(p)?;
            p.word("and")?;
            let (n2, to2) = one(p)?;
            let to1 = super::effects::damage_to_itself(Some(&source), to1)?;
            let to2 = super::effects::damage_to_itself(Some(&source), to2)?;
            Some(vec![
                Effect::Damage { source: Some(source.clone()), n: n1, to: to1, unpreventable: false, excess_to: None },
                Effect::Damage { source: Some(source), n: n2, to: to2, unpreventable: false, excess_to: None },
            ])
        },
        // "creatures your opponents control attack each combat if able and
        // attack a player other than you if able": one subject, two rules.
        |p| {
            let what = objects(p)?;
            let mut rules = vec![restriction(p)?];
            while let Some(r) = p.attempt(|p| { p.word("and")?; restriction(p) }) {
                rules.push(r);
            }
            if rules.len() < 2 { return None; }
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(rules.into_iter().map(|rule| Effect::Restrict { what: what.clone(), rule, dur: dur.clone() }).collect())
        },
        // "If any of that mana is spent on a creature spell, it gains haste":
        // what the mana does to the spell it pays for, as it is spent (CR
        // 106.6).
        |p| {
            p.word("if")?;
            let of = alt!(p;
                |p| p.words("any of that mana is spent on").map(|_| SpentOf::Any),
                |p| p.words("you spend this mana to cast").map(|_| SpentOf::All),
                |p| p.one_of(&["that mana is spent on", "that mana is spent to cast"]).map(|_| SpentOf::All),
            )?;
            let on = objects(p)?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::OnSpend { of, on, then: clauses(p)? }])
        },
        // "If a player does, tap this creature" (Desecration Demon): if any
        // of the group took the option. "If a player does, creatures that
        // player controls can't attack you" (Orzhov Advokist) is each such
        // player, which one branch can't say ([any-player-may]).
        |p| {
            p.words("if a player does")?;
            // "If a player does either, destroy this enchantment" (Worms
            // of the Earth): the option was one of two instructions, and
            // taking either is taking it ([any-player-may]).
            p.attempt(|p| p.word("either"));
            p.tok(&Tok::Comma)?;
            let then = clauses(p)?;
            (!says_that_player(&then)).then(|| vec![Effect::IfYouDo(then)])
        },
        |p| {
            p.one_of(&["if you do", "if they do", "if that player does", "if the player does"])?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::IfYouDo(clauses(p)?)])
        },
        // "If the first player does" (Oath of Druids): the player who chose
        // ([first-player-chose]).
        |p| {
            if !p.after_player_chose_target_player() {
                return None;
            }
            p.words("if the first player does ,")?;
            Some(vec![Effect::IfYouDo(clauses(p)?)])
        },
        // "When you do, if …, …": the "if" right after the trigger condition
        // is an intervening "if" (CR 603.4), for a reflexive trigger too.
        |p| {
            p.words("when you do , if")?;
            let cond = condition(p)?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::WhenYouDoIf { cond, then: clauses(p)? }])
        },
        |p| {
            p.words("when you do")?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::WhenYouDo(reflexive_body(p)?)])
        },
        // "You may pay {1}{G} any number of times. When you pay this cost one
        // or more times, …" (the Adversaries): "when you do", said right
        // after a sentence that ends in a repeated payment
        // ([paid-one-or-more-times]).
        |p| {
            let after_times = p.i >= 2
                && matches!(p.t.get(p.i - 1), Some(Tok::Period))
                && matches!(p.t.get(p.i - 2), Some(Tok::Word(w)) if w == "times");
            if !after_times {
                return None;
            }
            p.words("when you pay this cost one or more times")?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::WhenYouDo(reflexive_body(p)?)])
        },
        // "When you next cast an instant or sorcery spell this turn, copy
        // that spell": once, the next time, this turn (CR 603.7b).
        |p| {
            p.words("when you next")?;
            let v = player_verb(p, &Player::You)?;
            let what = objects(p)?;
            let dur = duration(p)?;
            p.tok(&Tok::Comma)?;
            let then = delayed_body(p)?;
            Some(vec![Effect::DelayedNext { event: v(what), dur, then }])
        },
        // "When you next attack this turn, untap each creature you control"
        // (All-Out Assault): the next time you declare attackers, as
        // "Whenever you attack" is ([next-attack]).
        |p| {
            p.words("when you next attack")?;
            let dur = duration(p)?;
            p.tok(&Tok::Comma)?;
            let then = delayed_body(p)?;
            Some(vec![Effect::DelayedNext { event: Event::YouAttack, dur, then }])
        },
        // "When a creature card is exiled this way, …": reflexive (CR 603.12).
        |p| {
            let start = p.i;
            p.word("when")?;
            let event = event(p)?;
            p.words("this way ,")?;
            // "When you cast a spell this way, …" (The Ruinous Powers): the
            // cast comes later, under the permission the ability gave, so it
            // is a delayed trigger on a spell cast this way, bound in its own
            // event ([delayed-binds-event]); a reflexive trigger is only on
            // what the ability's own words already did (CR 603.12).
            if let Event::Casts { who, mut what } = event {
                what.filter.posts.push(Post::Marked(Marked::Cast));
                return Some(vec![Effect::DelayedWhen { event: Event::Casts { who, what }, then: delayed_body(p)? }]);
            }
            // Lagrella's "exile … until ~ leaves the battlefield. When an
            // exiled card enters under your control this way, …": the cards
            // come back when the exile ends, after this ability is done, so
            // it is a delayed trigger on each card exiled this way that
            // returns, bound in its own event ([enters-this-way-delayed]).
            if let Event::Enters { what, under, state } = &event {
                if until_leaves_before(&p.t[..start]) {
                    let mut what = what.clone();
                    what.filter.posts.retain(|q| !matches!(q, Post::In(Zone::Exile)));
                    what.filter.posts.insert(0, Post::Marked(Marked::Exiled));
                    let event = Event::Enters { what, under: under.clone(), state: *state };
                    return Some(vec![Effect::DelayedWhen { event, then: delayed_body(p)? }]);
                }
            }
            Some(vec![Effect::WhenThisWay { event, then: clauses(p)? }])
        },
        // "When that creature dies this turn, …": a delayed trigger that
        // lasts the turn.
        |p| {
            p.word("when")?;
            let event = event(p)?;
            p.words("this turn ,")?;
            let event = intervening(p, event);
            let then = delayed_body(p)?;
            Some(vec![Effect::During { dur: Duration::ThisTurn, then: vec![Effect::DelayedWhen { event, then }] }])
        },
        |p| {
            p.word("when")?;
            let event = event(p)?;
            p.tok(&Tok::Comma)?;
            let event = intervening(p, event);
            let then = delayed_body(p)?;
            Some(vec![match event {
                // "when each opponent casts their first spell of the game":
                // a delayed trigger triggers once (CR 603.7b), and this one
                // triggers for each opponent (Chancellor of the Annex's
                // ruling), so it is one per opponent.
                Event::Casts { who: Player::EachOpponent, what } => Effect::ForEach {
                    order: ClauseOrder::Leading,
                    each: Objects { quant: Quant::Plural, filter: Filter { kind: Some(Noun::Opponent), ..Filter::default() } },
                    then: vec![Effect::DelayedWhen { event: Event::Casts { who: Player::That, what }, then }],
                },
                event => Effect::DelayedWhen { event, then },
            }])
        },
        |p| {
            p.words("for each card type ,")?;
            Some(vec![Effect::ForEachCardType(clauses(p)?)])
        },
        // "For each kind of counter on target permanent or player, give
        // that permanent or player another counter of that kind" (Powerful
        // Broker) ([for-each-counter-kind]).
        |p| {
            p.words("for each kind of counter on")?;
            let on = objects(p)?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::ForEachCounterKind { on, then: clauses(p)? }])
        },
        |p| {
            p.one_of(&["if you don't", "if they don't", "if that player doesn't", "if the player doesn't", "if no one does", "if no player does"])?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::IfYouDont(clauses(p)?)])
        },
        // "Otherwise" is the other branch of the "if" before it: "Put it
        // onto the battlefield if it's a land card. Otherwise, put it into
        // your hand." No option was offered, so it is no "if you don't".
        |p| {
            p.word("otherwise")?;
            p.tok(&Tok::Comma)?;
            Some(vec![Effect::Otherwise(clauses(p)?)])
        },
        // "If you control six or more lands, create … instead" replaces the
        // effect before it; "instead" may lead or trail.
        |p| {
            p.word("if")?;
            let cond = condition(p)?;
            p.tok(&Tok::Comma)?;
            let lead = p.attempt(|p| p.word("instead")).is_some();
            // "If this spell was cast from a graveyard, also put a +1/+1
            // counter on each other creature you control" (Moment of Glory):
            // "also" before an imperative says only that an effect came
            // before, as [also-deals]'s does ([also-imperative]). Not after
            // a leading "instead", which replaces what came before.
            if !lead && p.peek_word() == Some("also") {
                p.bump();
            }
            let then = clauses(p)?;
            let trail = p.attempt(|p| p.word("instead")).is_some();
            Some(vec![match (lead, trail) {
                (false, false) => Effect::If { order: ClauseOrder::Leading, cond, then },
                (true, true) => return None,
                _ => Effect::Instead { cond, then },
            }])
        },
        // "At the beginning of each combat this turn, untap …" (Full
        // Throttle): a delayed trigger with a stated duration, so it
        // triggers at each such step of the turn (CR 603.7b)
        // ([each-step-this-turn]).
        |p| {
            p.words("at the beginning of")?;
            let step = step(p)?;
            if !matches!(step, Step::Combat(Whose::EachTurns) | Step::Upkeep(Whose::EachTurns) | Step::EndStep(Whose::EachTurns)) { return None; }
            p.words("this turn")?;
            p.tok(&Tok::Comma)?;
            let then = delayed_body(p)?;
            Some(vec![Effect::During { dur: Duration::ThisTurn, then: vec![Effect::Delayed { step, then }] }])
        },
        |p| { p.words("at the beginning of")?; let step = step(p)?; p.tok(&Tok::Comma)?; let then = delayed_body(p)?; Some(vec![Effect::Delayed { step, then }]) },
        // [as-you-untap]: only the untap step, and only the active player
        // untapping their own permanents.
        |p| {
            p.word("during")?;
            let Step::Untap(whose) = step(p)? else { return None };
            p.words(", as you untap your permanents ,")?;
            Some(vec![Effect::AsYouUntap { whose, then: clauses(p)? }])
        },
        // "at end of combat, exile it" (Fortune, Loyal Steed): CR 511.2.
        |p| { p.words("at end of combat")?; p.tok(&Tok::Comma)?; let then = delayed_body(p)?; Some(vec![Effect::Delayed { step: Step::EndOfCombat(Whose::The), then }]) },
        |p| {
            let dur = duration(p)?;
            p.tok(&Tok::Comma)?;
            let outer = std::mem::replace(&mut p.during, true);
            let then = p.attempt(clauses);
            p.during = outer;
            let mut then = then?;
            // "Until end of turn, you may play that card" (Ire Shaman): the
            // permission lasts that long, as "you may play that card until
            // end of turn" says, rather than a lasting one given then.
            if let [Effect::May { then: inner, .. }] = &mut then[..] {
                if let [Effect::Cast { dur: d @ Duration::Permanent, .. }] = &mut inner[..] {
                    *d = dur;
                    return Some(then);
                }
            }
            // "Until end of turn, target creature … gains "…"" (Simic
            // Basilisk), "Until end of turn, target land becomes a 3/3":
            // one effect that lasts takes the duration as its own, the same
            // as when it trails ([lead-permission-duration]).
            // "Until end of turn, you may have this artifact become an X/X
            // …, where X is the result" (Ebony Fly): a lone "may" or "where"
            // around that one effect leaves it the one that lasts.
            fn lone(e: &mut Effect) -> &mut Effect {
                if !matches!(e, Effect::May { then, .. } | Effect::Where { then, .. } if then.len() == 1) {
                    return e;
                }
                match e {
                    Effect::May { then, .. } | Effect::Where { then, .. } => lone(&mut then[0]),
                    e => e,
                }
            }
            if let [e] = &mut then[..] {
                if let Some(d @ Duration::Permanent) = lone(e).dur_mut() {
                    *d = dur;
                    return Some(then);
                }
            }
            // "For as long as …, it loses all land types and abilities and
            // has "…"" (Ultima): what it loses and what it has, said as one
            // clause, each lasting that long.
            if let [Effect::Loses { what, dur: Duration::Permanent, .. }, rest @ ..] = &then[..] {
                let what = what.clone();
                if !rest.is_empty()
                    && rest.iter().all(|e| matches!(e, Effect::GrantAbility { what: w, dur: Duration::Permanent, .. } if *w == what))
                {
                    for e in &mut then {
                        if let Some(d) = e.dur_mut() {
                            *d = dur.clone();
                        }
                    }
                    return Some(then);
                }
            }
            Some(vec![Effect::During { dur, then }])
        },
        // "For each opponent, create …", "For each of those cards, pay 4 life
        // or …": the clauses once per object.
        |p| {
            p.words("for each")?;
            let each = alt!(p;
                |p| { p.word("of")?; pronoun(p) },
                // "Look at the top five cards of your library. For each
                // card, put that card into your graveyard unless you pay 2
                // life" (Moonlight Bargain): a card named by its noun alone
                // has no zone to be every card in, so it is one of the
                // cards just named ([each-of-those]).
                |p| {
                    p.word("card")?;
                    (p.peek() == Some(&Tok::Comma)).then(|| Objects {
                        quant: Quant::Unresolved(Hint::Antecedent),
                        filter: Filter { kind: Some(Noun::Card), ..Filter::default() },
                    })
                },
                objects,
            )?;
            p.tok(&Tok::Comma)?;
            let mut then = clauses(p)?;
            if search_by_names(&each, &mut then) {
                return Some(then);
            }
            // "For each land you control, create a Treasure token": one
            // creation of that many, as when the count trails
            // ([for-each-is-the-amount]). A clause that names anything back
            // ("its controller creates", "attacking that player") may name
            // the pass's object, so it keeps the loop.
            // "For each card exiled this way, that player loses 1 life and
            // you gain 1 life" (Suffer the Past): each clause that has an
            // amount is one event of that many, and what has none ("add
            // {C}", Spoils of Evil) loops alone, in the order said.
            let players = matches!(each.filter.kind, Some(Noun::Player | Noun::Opponent));
            if then.iter().all(|e| !names_pass(e, players)) {
                // The objects are said once, so a target in them is chosen
                // once: the first clause holds it and the rest `That`
                // ([target-opponent-choice]).
                let again = crate::ast::targeted_again(&each);
                let mut out: Vec<Effect> = Vec::new();
                let mut folded = false;
                for e in then.iter().cloned() {
                    let each = if out.is_empty() { each.clone() } else { again.clone() };
                    match per_count(e, Amount::CountOf(Box::new(each.clone()))) {
                        Ok(e) => {
                            folded = true;
                            out.push(e);
                        }
                        Err(e) => match out.last_mut() {
                            Some(Effect::ForEach { then, .. }) => then.push(*e),
                            _ => out.push(Effect::ForEach { order: ClauseOrder::Leading, each, then: vec![*e] }),
                        },
                    }
                }
                if folded {
                    return Some(out);
                }
            }
            Some(vec![Effect::ForEach { order: ClauseOrder::Leading, each, then }])
        },
        // "the owner of each card exiled with this Saga puts that card on
        // the bottom of their library" (Trial of a Time Lord), "The
        // controller of each of those artifacts gains life equal to its
        // mana value" (Seeds of Innocence): each object's own owner or
        // controller in turn, the loop "for each …, its owner" says
        // ([owner-of-each]).
        |p| {
            p.word("the")?;
            let owner = p.one_of(&["owner", "controller"])? == "owner";
            p.words("of each")?;
            let each = alt!(p;
                |p| { p.word("of")?; pronoun(p) },
                objects,
            )?;
            let its = Box::new(Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: Filter::default() });
            let who = if owner { Player::OwnerOf(its) } else { Player::ControllerOf(its) };
            let then = clause_as_all(p, Some(who.clone()))?;
            (then.first().and_then(subject_of) == Some(who))
                .then(|| vec![Effect::ForEach { order: ClauseOrder::Leading, each, then }])
        },
        |p| {
            p.words("for each color among")?;
            let among = objects(p)?;
            p.tok(&Tok::Comma)?;
            let then = clauses(p)?;
            Some(vec![Effect::ForEachColor { among: Palette::ColorsOf(Box::new(among)), then }])
        },
        // "choose target opponent and up to one target creature they
        // control" (Cloak and Dagger, Entwined): a target player and a
        // target object, chosen together as the ability is put on the stack
        // (CR 601.2c), the object's "they" that player ([choose-player-and-target]).
        |p| {
            p.words("choose target opponent and")?;
            let outer = p.implied.replace(Player::That);
            let what = objects(p);
            p.implied = outer;
            let what = what.filter(|o| matches!(o.quant, Quant::Target { .. }))?;
            Some(vec![
                Effect::Choose(Choice::TargetOpponent),
                Effect::Choose(Choice::Objects(what)),
            ])
        },
        // "You and permanents you control gain hexproof until end of turn":
        // one verb said of a player and of objects, so two effects.
        |p| {
            p.words("you and")?;
            let what = objects(p)?;
            p.word("gain")?;
            let keywords = keyword_list(p)?;
            let dur = duration(p)?;
            Some(vec![
                Effect::PlayerGains { who: Player::You, keywords: keywords.clone(), dur: dur.clone() },
                Effect::Modify { what, pt: None, gains: keywords, dur },
            ])
        },
        |p| {
            // A paragraph opens with "Then" ("Coven — Then if …") only where
            // it continues a spell's instructions ([then-paragraph]);
            // anywhere else the word would be dropped with nothing to say it.
            let opens = p.i == 0 || p.t.get(p.i - 1) == Some(&Tok::Dash);
            if opens && !p.continues { return None; }
            p.word("then")?;
            clause(p)
        },
        // "This creature loses this ability and becomes an Aura enchantment
        // with enchant creature" (the Licids): one subject, two effects of
        // one duration ([pay-to-end-effect]).
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            p.words("this ability and")?;
            let becomes = effects::becomes(p, what.clone())?;
            let Effect::Becomes { dur, .. } = &becomes else { return None };
            Some(vec![Effect::LoseThisAbility { what, dur: dur.clone() }, becomes])
        },
        // "it loses "…" and gains "…"": one subject, two verbs.
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            let lost = quoted(p)?;
            p.word("and")?;
            p.verb("gain")?;
            let gained = quoted(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(vec![
                Effect::LoseAbility { what: what.clone(), ability: Box::new(lost), dur: dur.clone() },
                Effect::GrantAbility { what, ability: Box::new(gained), dur },
            ])
        },
        may_cast_either,
        |p| {
            // "any opponent may sacrifice a creature of their choice"
            // (Desecration Demon): each of them in turn order may, not
            // just one ([any-player-may]).
            let who = p.attempt(any_player_may).unwrap_or_else(|| subject_player(p));
            p.word("may")?;
            // "Its controller may draw up to two cards": the verb after "may"
            // has the same subject, not an unstated "you".
            // "Target opponent may draw a card": the one target, then that
            // player again ([may-subject], [continued-subject]).
            let outer = p.implied.replace(continued_player(who.clone()));
            let e = p.attempt(|p| {
                let mut then = match p.attempt(look_at_and_play).or_else(|| p.attempt(put_either)) {
                    Some(both) => both,
                    None => {
                        let e = effect(p)?;
                        let e = suffixed(p, e);
                        // "You may reveal an artifact card … or choose a face-up
                        // artifact card …": one option of two, each said in full.
                        let e = match p.attempt(|p| { p.word("or")?; let e = effect(p)?; Some(suffixed(p, e)) }) {
                            Some(other) => Effect::Or(vec![e, other]),
                            None => e,
                        };
                        vec![e]
                    }
                };
                // "That player may search their library …, put it onto the
                // battlefield, then shuffle": the steps after the first are
                // the same optional action, by the same player.
                while let Some((joiner, e)) = p.attempt(|p| {
                    // "You may put up to one land card from among them onto
                    // the battlefield tapped and up to one Elf card from
                    // among them into your hand" (Bounty of Skemfar): a
                    // second object with the verb said once is moved under
                    // the same option ([may-elided-put]).
                    let moved = matches!(then.last(), Some(Effect::Move { .. }));
                    let joiner = p.one_of(&[", then", ", and then", ", and", "and then", "and", ","])?;
                    if joiner == "and" && moved && !p.peek_word().is_some_and(|w| w == "pay" || IMPERATIVE.contains(&w)) {
                        let e = effect(p)?;
                        if !matches!(&e, Effect::Move { what, .. } if what.quant != Quant::Unresolved(Hint::Rest)) { return None; }
                        return Some((joiner, suffixed(p, e)));
                    }
                    // "you may exile it and collect evidence 4. If you do"
                    // (Lamplight Phoenix), "you may draw a card and
                    // proliferate" (Tidus): a keyword action is one of the
                    // option's steps too ([may-keyword-action]).
                    // "You may sacrifice this enchantment and pay {2}{G}{G}.
                    // If you do" (Preferred Selection): paying is a step of the
                    // same option ([may-keyword-action]).
                    let at = p.i;
                    let action = super::mana::keyword_action_phrase(p).is_some();
                    p.i = at;
                    if !action && !p.peek_word().is_some_and(|w| w == "pay" || IMPERATIVE.contains(&w)) { return None; }
                    let e = effect(p)?;
                    // "each other player may search their library for a land
                    // card and put that card onto the battlefield" (Hired
                    // Giant): a `Move` has no player of its own, so the
                    // player who may is the one who puts it
                    // ([continued-subject]).
                    let e = match (e, p.implied.clone()) {
                        (m @ Effect::Move { .. }, Some(by)) if by != Player::You => {
                            Effect::Performed { by, effect: Box::new(m) }
                        }
                        (e, _) => e,
                    };
                    // "You may reveal up to two creature and/or land cards
                    // from among them, then put the rest on the bottom"
                    // (Zimone's Experiment): the rest goes whether or not
                    // the option was taken ([rest-outside-may]).
                    if matches!(&e, Effect::Move { what, .. } if what.quant == Quant::Unresolved(Hint::Rest)) { return None; }
                    Some((joiner, suffixed(p, e)))
                }) {
                    if joiner == "and" {
                        if let Some(a) = then.last_mut() { play_and_cast_from(a, &e); }
                    }
                    let mut e = [e];
                    searched_both(&then, &mut e);
                    let [e] = e;
                    then.push(e);
                }
                Some(then)
            });
            p.implied = outer;
            let then = e?;
            // "you may draw a card unless that player pays {1}": the payer
            // decides first, and the option is offered only if they don't
            // (Rhystic Study's ruling; CR 608.2d), so the "unless" holds the
            // "may", not the other way round.
            if let [Effect::Unless { effect, who: payer, cost }] = &then[..] {
                if *payer != who {
                    return Some(vec![Effect::Unless {
                        effect: Box::new(Effect::May { who, then: vec![(**effect).clone()] }),
                        who: payer.clone(),
                        cost: cost.clone(),
                    }]);
                }
            }
            // "Its controller may draw up to two cards at the beginning of
            // the next turn's upkeep": the spell makes the delayed trigger
            // whatever anyone chooses, and the choice is made as it resolves
            // (Arcane Denial's ruling; CR 603.7a, 608.2d).
            if let [Effect::Delayed { step, then: inner }] = &then[..] {
                return Some(vec![Effect::Delayed {
                    step: step.clone(),
                    then: vec![Effect::May { who, then: inner.clone() }],
                }]);
            }
            // "You may cast it without paying its mana cost if that spell's
            // mana value is 8 or less. If you don't, …": the option exists
            // only if the condition holds, so the "if" holds the "may", and
            // "If you don't" and "Otherwise" after it answer the choice and
            // the condition, not a choice that was always offered.
            if let [Effect::If { order, cond, then: inner }] = &then[..] {
                return Some(vec![Effect::If {
                    order: *order,
                    cond: cond.clone(),
                    then: vec![Effect::May { who, then: inner.clone() }],
                }]);
            }
            Some(vec![Effect::May { who, then }])
        },
        |p| {
            let e = effect(p)?;
            // "Add {B}{B}{B}{B}{B} instead if there are seven or more cards in your graveyard."
            if let Some(cond) = p.attempt(|p| { p.words("instead if")?; condition(p) }) {
                return Some(vec![Effect::Instead { cond, then: vec![e] }]);
            }
            let e = suffixed(p, e);
            // "Destroy target blocking creature at end of combat" (Silent
            // Assassin): the target is the ability's, chosen as it is put on
            // the stack (CR 601.2c, 602.2b), and the delayed trigger acts on
            // what was chosen ([target-before-delayed]).
            if let Some(v) = target_before_delayed(&e) {
                return Some(v);
            }
            if let Some(v) = target_before_copy(&e) {
                return Some(v);
            }
            // "Destroy that creature if it has mana value 4 or less instead if
            // a permanent left the battlefield …": the conditioned effect,
            // replacing the one before it.
            if let Some(cond) = p.attempt(|p| { p.words("instead if")?; condition(p) }) {
                return Some(vec![Effect::Instead { cond, then: vec![e] }]);
            }
            // "pay 4 life or put the card on top of your library": a choice of
            // two verbs, each said in full.
            // "you and defending player each discard a card or sacrifice a
            // permanent" (Eumidian Wastewaker) is a choice each of them makes,
            // which an `Or` of one group's verbs can't say; the bare verb
            // after "or" would be yours alone.
            let group = subject_of(&e).is_some_and(|w| w != Player::You);
            let mut v = vec![e];
            while let Some(e) = p.attempt(|p| {
                // "Tap all untapped permanents …, or untap all tapped
                // permanents …" (Turnabout): the comma before "or" ends the
                // first option said in full.
                p.attempt(|p| p.tok(&Tok::Comma));
                p.word("or")?;
                if group { return None; }
                if !p.peek_word().is_some_and(|w| w == "pay" || IMPERATIVE.contains(&w)) { return None; }
                let e = effect(p)?;
                Some(suffixed(p, e))
            }) {
                v.push(e);
            }
            Some(vec![if v.len() == 1 { v.remove(0) } else { Effect::Or(v) }])
        },
    );
    let mut v = v?;
    continue_target(&mut v);
    // "This Saga deals X damage to any target and X damage to any other
    // target, where X is …", "creatures you control have base power and
    // toughness X/X, where X is …": a clause read as several effects at
    // once defines X for all of them ([where-x-binds]). A single effect
    // read here took no suffix of its own.
    if let Some(x) = p.attempt(|p| {
        p.attempt(|p| p.tok(&Tok::Comma));
        p.words("where x is")?;
        measure(p)
    }) {
        return Some(vec![Effect::Where { then: v, x }]);
    }
    Some(v)
}

/// "Destroy target blocking creature at end of combat", "Up to two other
/// target planeswalkers you control phase out at the beginning of the next
/// end step", "Target player draws a card at the beginning of the next
/// turn's upkeep": a target said in a clause that a trailing step delays
/// is the ability's own, chosen as it is put on the stack (CR 601.2c,
/// 602.2b), so the tree chooses it first and the delayed trigger acts on
/// it by reference ([target-before-delayed]).
pub(super) fn target_before_delayed(e: &Effect) -> Option<Vec<Effect>> {
    let Effect::Delayed { step, then } = e else {
        return None;
    };
    let [inner] = &then[..] else { return None };
    let mut inner = inner.clone();
    let choice = if let Some(x) = crate::ast::delayed_target_mut(&mut inner) {
        let t = x.clone();
        x.quant = Quant::Unresolved(Hint::Antecedent);
        x.filter = Filter::default();
        Choice::Objects(t)
    } else if let Effect::Draw {
        who: who @ Player::Target,
        ..
    } = &mut inner
    {
        *who = Player::That;
        Choice::TargetPlayer
    } else {
        return None;
    };
    Some(vec![
        Effect::Choose(choice),
        Effect::Delayed {
            step: step.clone(),
            then: vec![inner],
        },
    ])
}

/// "Each other creature becomes a copy of target nonlegendary creature
/// until end of turn" (Mirrorweave): "other" is other than the target, said
/// after it, so the target is chosen first, as it is when the spell is cast
/// (CR 601.2c), and the copy names it back; `OtherThanCopied` then makes
/// "each other creature" every creature but it, as Naga Fleshcrafter's
/// "that creature" has it ([target-before-copy]). A spell is no creature,
/// so a bare "other" there excluded nothing.
pub(super) fn target_before_copy(e: &Effect) -> Option<Vec<Effect>> {
    let Effect::BecomesCopy {
        what,
        of,
        dur,
        except,
    } = e
    else {
        return None;
    };
    let other = what.quant == Quant::Each
        && what
            .filter
            .alts
            .iter()
            .any(|g| g.contains(&Adj::State(State::Other)));
    if !other || !matches!(of.quant, Quant::Target { .. }) {
        return None;
    }
    Some(vec![
        Effect::Choose(Choice::Objects(of.clone())),
        Effect::BecomesCopy {
            what: what.clone(),
            of: Objects {
                quant: Quant::Unresolved(Hint::Antecedent),
                filter: Filter::default(),
            },
            dur: dur.clone(),
            except: except.clone(),
        },
    ])
}

/// A delayed trigger's effect: its clauses, and the sentences after them.
/// "Whenever you attack this turn, create two tokens …. Sacrifice them at
/// the beginning of the next end step.": the tokens exist only once it has
/// triggered, so the sentences that follow are its (CR 603.7). Not a
/// sentence that is a trigger of its own (Phantasmal Mount's second "When
/// …"), and not one that names a new target: the spell's targets are chosen
/// as it is cast (CR 601.2c), so Time to Feed's "Target creature you control
/// fights that creature" happens as the spell resolves, not when the
/// creature dies.
/// Whether the sentence just before ends an exile "until … leaves the
/// battlefield", whose cards return only when that exile ends.
fn until_leaves_before(before: &[Tok]) -> bool {
    let end = before.len().saturating_sub(1);
    let start = before[..end]
        .iter()
        .rposition(|t| matches!(t, Tok::Period))
        .map_or(0, |i| i + 1);
    let w = |t: &Tok, s: &str| matches!(t, Tok::Word(x) if x == s);
    let s = &before[start..end];
    s.iter().any(|t| w(t, "until"))
        && s.ends_with(&[
            Tok::Word("leaves".into()),
            Tok::Word("the".into()),
            Tok::Word("battlefield".into()),
        ])
}

fn delayed_body(p: &mut P) -> Option<Vec<Effect>> {
    let mut then = clauses(p)?;
    while let Some(more) = p.attempt(|p| {
        p.end_sentence()?;
        let own_trigger = p.at("when") || p.at("whenever") || p.at("at");
        if own_trigger || p.ahead("target") {
            return None;
        }
        clauses(p)
    }) {
        then.extend(more);
    }
    Some(then)
}

/// Verbs that start a clause with no subject of their own.
pub(super) const IMPERATIVE: &[&str] = &[
    "put",
    "return",
    "shuffle",
    "draw",
    "discard",
    "exile",
    "reveal",
    "sacrifice",
    "create",
    "attach",
    "tap",
    "untap",
    "mill",
    "cast",
    "play",
    "search",
    "scry",
    "surveil",
    "transform",
    "convert",
    "remove",
];

/// Verbs in the third person that, with no subject before them, continue
/// the last clause's subject: "Each player discards their hand, then draws …".
pub(super) const THIRD_PERSON: &[&str] = &[
    "draws",
    "discards",
    "gains",
    "loses",
    "mills",
    "searches",
    "shuffles",
    "reveals",
    "sacrifices",
    "creates",
    "puts",
    "pays",
    "adds",
    "exiles",
    // "Target opponent looks at the top four cards of your library and
    // separates them into a face-down pile and a face-up pile" (Fortune's
    // Favor) ([face-down-pile]).
    "separates",
];

/// The player an effect's verb is said of, where it has one.
pub(super) fn subject_of(e: &Effect) -> Option<Player> {
    Some(match e {
        Effect::Draw { who, .. }
        | Effect::Discard { who, .. }
        | Effect::DiscardHand(who)
        | Effect::GainLife { who, .. }
        | Effect::LoseLife { who, .. }
        | Effect::Search { who, .. }
        | Effect::Shuffle(who)
        | Effect::ShuffleInto { who, .. }
        | Effect::ShuffleZones { who, .. }
        | Effect::Mill { who, .. }
        | Effect::Reveal { who, .. }
        | Effect::RevealTop { who, .. }
        | Effect::LookAtTop { who, .. }
        | Effect::SeparatePiles { who, .. }
        | Effect::Sacrifice { who, .. }
        | Effect::Create { who, .. }
        | Effect::Pay { who, .. }
        | Effect::May { who, .. }
        | Effect::RevealHand(who)
        | Effect::UntilFound { who, .. }
        | Effect::DigUntilTotal { who, .. }
        | Effect::Performed { by: who, .. } => who.clone(),
        _ => return None,
    })
}

/// The object an effect's verb is said of, to change it.
fn object_subject_mut(e: &mut Effect) -> Option<&mut Objects> {
    match e {
        Effect::Modify { what, .. }
        | Effect::GrantAbility { what, .. }
        | Effect::LoseAbility { what, .. }
        | Effect::LoseThisAbility { what, .. }
        | Effect::LoseKeywords { what, .. }
        | Effect::Loses { what, .. }
        | Effect::Restrict { what, .. }
        | Effect::Becomes { what, .. }
        | Effect::AlsoIs { what, .. } => Some(what),
        Effect::Damage { source, .. } => source.as_mut(),
        _ => None,
    }
}

/// A player subject continued by a later verb: a target, or the owner or
/// controller of a target ("The owner of target permanent shuffles it into
/// their library, then draws two cards"), is that player, chosen once.
pub(super) fn continued_player(w: Player) -> Player {
    match &w {
        // A plural target ("two target players each search …, then
        // shuffle", Scheming Symmetry; "any number of target players each
        // mill a card and lose 1 life", Tinybones Joins Up) is chosen once
        // too: saying it again would choose the players again.
        Player::Target
        | Player::TargetOpponent
        | Player::NTarget { .. }
        | Player::AnyNumberOfTarget
        | Player::AnyNumberOfTargetOpponents => Player::That,
        Player::OwnerOf(o) | Player::ControllerOf(o) if matches!(o.quant, Quant::Target { .. }) => {
            Player::That
        }
        _ => w,
    }
}

/// "Target player draws two cards and loses 2 life", "target creature
/// loses all abilities and has base power and toughness 1/1": a target
/// said once and continued by a second verb is the one target, chosen
/// once, so every clause after the first refers back to it
/// ([continued-subject]): the player is `That`, the object `Antecedent`.
pub(super) fn continue_target(es: &mut [Effect]) {
    let Some((first, rest)) = es.split_first_mut() else {
        return;
    };
    if let Some(s) = subject_of(first).filter(|s| continued_player(s.clone()) == Player::That) {
        for e in rest.iter_mut() {
            if let Some(who) = subject_mut(e).filter(|w| **w == s) {
                *who = Player::That;
            }
        }
    }
    let Some(o) = object_subject_mut(first).cloned() else {
        return;
    };
    // "each creature target player controls loses all abilities and
    // becomes a blue Frog" (Polymorphist's Jest): the group is said once,
    // so the target player its posts name is chosen once too.
    // "each creature target opponent controls loses all abilities, becomes
    // …" (Curious Colossus): a target opponent is chosen once the same way.
    if o.filter.posts.iter().any(|p| {
        matches!(
            p,
            Post::Controller(Player::Target | Player::TargetOpponent)
                | Post::Owner(Player::Target | Player::TargetOpponent)
        )
    }) {
        for e in rest.iter_mut() {
            if let Some(w) = object_subject_mut(e).filter(|w| **w == o) {
                for p in &mut w.filter.posts {
                    if let Post::Controller(who) | Post::Owner(who) = p {
                        if matches!(who, Player::Target | Player::TargetOpponent) {
                            *who = Player::That;
                        }
                    }
                }
            }
        }
        return;
    }
    if !matches!(
        o.quant,
        Quant::Target { .. }
            | Quant::OtherTarget { .. }
            | Quant::AnyNumberOfTarget
            | Quant::AnyNumberOfOtherTarget
    ) {
        return;
    }
    for e in rest.iter_mut() {
        if let Some(w) = object_subject_mut(e) {
            if *w == o {
                w.quant = Quant::Unresolved(Hint::Antecedent);
            }
        }
    }
}

/// `subject_of`, to change it.
pub(super) fn subject_mut(e: &mut Effect) -> Option<&mut Player> {
    Some(match e {
        Effect::Draw { who, .. }
        | Effect::Discard { who, .. }
        | Effect::DiscardHand(who)
        | Effect::GainLife { who, .. }
        | Effect::LoseLife { who, .. }
        | Effect::Search { who, .. }
        | Effect::Shuffle(who)
        | Effect::ShuffleInto { who, .. }
        | Effect::ShuffleZones { who, .. }
        | Effect::Mill { who, .. }
        | Effect::Reveal { who, .. }
        | Effect::RevealTop { who, .. }
        | Effect::LookAtTop { who, .. }
        | Effect::SeparatePiles { who, .. }
        | Effect::Sacrifice { who, .. }
        | Effect::Create { who, .. }
        | Effect::Pay { who, .. }
        | Effect::May { who, .. }
        | Effect::RevealHand(who)
        | Effect::UntilFound { who, .. }
        | Effect::DigUntilTotal { who, .. }
        | Effect::Performed { by: who, .. } => who,
        _ => return None,
    })
}

/// The object an effect's verb is said of, where it has one.
fn object_subject_of(e: &Effect) -> Option<Objects> {
    match e {
        Effect::Modify { what, .. } | Effect::GrantAbility { what, .. } => Some(what.clone()),
        Effect::Damage { source, .. } => source.clone(),
        _ => None,
    }
}

/// "Simultaneously untap all tapped creatures and tap all untapped
/// creatures", "that player simultaneously sacrifices the artifact and
/// returns the artifact card to the battlefield": the clauses at once
/// ([simultaneously]).
fn simultaneously(p: &mut P) -> Option<Vec<Effect>> {
    let who = p.attempt(player);
    p.word("simultaneously")?;
    let implied = who.or_else(|| p.implied.clone());
    let then = clause_as_all(p, implied)?;
    (then.len() > 1).then(|| vec![Effect::Simultaneously(then)])
}

/// Joined clauses whose subject, if they have none, is `who`.
fn clause_as_all(p: &mut P, who: Option<Player>) -> Option<Vec<Effect>> {
    let outer = std::mem::replace(&mut p.implied, who);
    let c = p.attempt(clauses);
    p.implied = outer;
    c
}

/// A clause whose subject, if it has none, is `who`.
pub(super) fn clause_as(p: &mut P, who: Option<Player>) -> Option<Vec<Effect>> {
    let outer = std::mem::replace(&mut p.implied, who);
    let c = p.attempt(clause);
    p.implied = outer;
    c
}

/// "You may play those cards for as long as they remain exiled, and you may
/// spend mana as though it were mana of any color to cast them": the spend
/// permission is for casting what the play permission before it lets you
/// cast, so it lasts as long (Opposition Agent's ruling: the ability "is
/// trying to exile the card and give permission to play it"). The text says
/// the duration once, with the play permission.
fn spend_with_play(v: &mut [Effect]) {
    fn play_dur(e: &Effect) -> Option<&Duration> {
        match e {
            Effect::Cast { dur, .. } => Some(dur),
            Effect::May { then, .. } => match &then[..] {
                [e] => play_dur(e),
                _ => None,
            },
            _ => None,
        }
    }
    fn spend_dur(e: &mut Effect) -> Option<&mut Duration> {
        match e {
            Effect::SpendAsAnyColor { dur, .. } | Effect::SpendAsAnyType { dur, .. } => Some(dur),
            Effect::May { then, .. } => match &mut then[..] {
                [e] => spend_dur(e),
                _ => None,
            },
            _ => None,
        }
    }
    let mut play: Option<Duration> = None;
    for e in v.iter_mut() {
        if let Some(d) = play_dur(e) {
            play = Some(d.clone());
        } else if let (Some(d), Some(p)) = (spend_dur(e), &play) {
            *d = p.clone();
        }
    }
}

/// "Until end of turn, you may play lands and cast spells from your
/// graveyard", "You may play lands and cast spells from among the exiled
/// cards for as long as they remain exiled": the zone and the duration said
/// once after the last verb hold of the lands too, as the static's
/// `PlayFrom` already reads them. A land is played from that zone (`In`);
/// the spell keeps `CastFrom` ([spell-cast-from]).
fn play_and_cast_from(a: &mut Effect, b: &Effect) {
    let (
        Effect::Cast {
            what: first,
            dur: dur_a,
            ..
        },
        Effect::Cast {
            what: last,
            dur: dur_b,
            ..
        },
    ) = (a, b)
    else {
        return;
    };
    let zone_of = |q: &Post| match q {
        Post::In(z) | Post::CastFrom(z) => Some(Post::In(z.clone())),
        p if p.is_pool() => None,
        Post::FromAmong(_) => Some(q.clone()),
        _ => None,
    };
    if first.filter.posts.iter().any(|q| zone_of(q).is_some()) || first.quant != Quant::Plural {
        return;
    }
    let Some(zone) = last.filter.posts.iter().find_map(zone_of) else {
        return;
    };
    first.filter.posts.push(zone);
    if *dur_a == Duration::Permanent {
        *dur_a = dur_b.clone();
    }
}

/// "You may look at and play those cards for as long as they remain
/// exiled" (Outrageous Robbery): two permissions over the same cards for
/// the same duration, to look at them and to play them ([look-at-and-play]).
fn look_at_and_play(p: &mut P) -> Option<Vec<Effect>> {
    let who = p.implied.clone().unwrap_or(Player::You);
    p.words("look at and play")?;
    let what = objects(p)?;
    let dur = duration(p)?;
    Some(vec![
        Effect::LookAt {
            who,
            what: what.clone(),
            dur: dur.clone(),
        },
        Effect::Cast {
            verb: CastVerb::Play,
            what,
            payment: Payment::ManaCost,
            dur,
        },
    ])
}

pub(super) fn clauses(p: &mut P) -> Option<Vec<Effect>> {
    if let Some(v) = p.attempt(simultaneously) {
        return Some(v);
    }
    // "they reveal cards … until …, put that card onto the battlefield, then
    // shuffle" (Reweave): the singular "they" agrees with a bare verb as a
    // plural subject does, so the bare verbs after it are still theirs
    // ([they-continues]).
    let mut they_subject = p.peek_word() == Some("they");
    let mut v = clause(p)?;
    while let Some((joiner, more, they_next)) = p.attempt(|p| {
        // `It gains "At the beginning of your end step, …." Then put the
        // rest …` (Aethermage's Touch): the quoted ability's period ended
        // the sentence, so the "Then" starts the next one.
        if p.after_quoted_period() {
            return None;
        }
        let joiner = p.one_of(&[
            ", and then",
            ", then",
            ", and",
            "and then",
            "and",
            "then",
            ",",
        ])?;
        // "Return all non-Aura enchantment cards from your graveyard to the
        // battlefield, then do the same for Aura cards" (Estrid, the
        // Masked): the move said again of another kind of card, after the
        // first ([do-the-same-for]).
        if joiner == ", then" {
            if let Some(e) = p.attempt(|p| {
                p.words("do the same for")?;
                let f = filter(p)?;
                do_the_same_for(v.last()?, f)
            }) {
                return Some((joiner, vec![e], false));
            }
        }
        // "any number of target players each mill a card and lose 1 life":
        // after a plural subject the verb agrees in the plural, so a bare
        // verb continues it as the third person does after a singular one.
        let plural = matches!(
            v.last().and_then(subject_of),
            Some(
                Player::AnyNumberOfTarget
                    | Player::AnyNumberOfTargetOpponents
                    | Player::NTarget { .. }
                    | Player::EachOf(_)
            )
        ) || they_subject && v.iter().rev().find_map(subject_of) == Some(Player::That);
        let agrees = |w: &str| {
            THIRD_PERSON.contains(&w)
                || plural
                    && THIRD_PERSON.iter().any(|t| {
                        t.strip_suffix('s')
                            .is_some_and(|b| b == w || b.strip_suffix('e') == Some(w))
                    })
        };
        // "each opponent exiles a card from their hand and may play that
        // card" (Lightstall Inquisitor): a modal agrees with any subject,
        // so "may" continues it as a third-person verb does.
        let continues = p.peek_word().is_some_and(|w| agrees(w) || w == "may");
        // A continued target is the one chosen ([continued-subject]).
        let who = if continues {
            // After a "they", a clause with no player of its own ("put that
            // card onto the battlefield") leaves them the subject.
            if they_subject {
                v.iter().rev().find_map(subject_of)
            } else {
                v.last().and_then(subject_of)
            }
            .map(continued_player)
        } else {
            p.implied.clone()
        };
        let deals = p.peek_word() == Some("deals");
        let they = p.peek_word() == Some("they");
        let mover = who.clone().filter(|w| continues && *w != Player::You);
        // "They put that card onto the battlefield and the rest on the
        // bottom of their library" (Wild Magic Surge, Proteus Staff): the
        // verb said once for both objects is said by the same player, so a
        // second object with no verb of its own is moved by them too
        // ([continued-subject]).
        let elided = matches!(
            p.peek_word(),
            Some("the" | "that" | "those" | "it" | "them" | "all" | "each")
        );
        let mover = mover.or_else(|| match v.last() {
            Some(Effect::Performed { by, effect })
                if elided && matches!(**effect, Effect::Move { .. }) =>
            {
                Some(by.clone())
            }
            _ => None,
        });
        let mut c = clause_as(p, who)?;
        // "they reveal cards …, put that card onto the battlefield, then
        // shuffle" (Reweave): a `Move` has no player of its own, so the
        // continued player who puts the card is said by `Performed`, as
        // "that player … puts it" is; bare, the card was yours to put
        // ([continued-subject]).
        if let (Some(by), [Effect::Move { .. }]) = (mover, &c[..]) {
            let m = c.pop()?;
            c.push(Effect::Performed {
                by,
                effect: Box::new(m),
            });
        }
        // "that creature's controller may play that card and they may spend
        // mana as though it were mana of any color" (Curse of Hospitality):
        // "they" after a player named by an object's controller or owner is
        // that player, not one named before it ([they-continues]).
        if they && matches!(c.first(), Some(Effect::May { .. })) {
            if let Some(prev @ (Player::ControllerOf(_) | Player::OwnerOf(_))) = v
                .last()
                .and_then(subject_of)
                .filter(|w| continued_player(w.clone()) != Player::That)
            {
                if let Some(w) = c
                    .first_mut()
                    .and_then(subject_mut)
                    .filter(|w| **w == Player::That)
                {
                    *w = prev;
                }
            }
        }
        // "This creature gets +2/+0 until end of turn and deals 1 damage to
        // you": the damage is the earlier subject's.
        if let (
            true,
            Some(Effect::Damage {
                source: source @ None,
                ..
            }),
        ) = (deals, c.first_mut())
        {
            *source = v.last().and_then(object_subject_of).map(|mut o| {
                if matches!(o.quant, Quant::Target { .. }) {
                    o.quant = Quant::Unresolved(Hint::Antecedent);
                }
                o
            });
        }
        Some((joiner, c, if continues { they_subject } else { they }))
    }) {
        they_subject = they_next;
        let mut more = more;
        listed(&v, &mut more);
        // "exile it at end of combat, then return it to the battlefield
        // transformed" (Conqueror's Galleon): what follows "then" happens
        // when the delayed trigger does ([delayed-owns-later-sentences]).
        if matches!(joiner, ", then" | ", and then" | "and then" | "then") {
            if let Some(Effect::Delayed { then, .. }) = v.last_mut() {
                then.extend(more);
                continue;
            }
        }
        if joiner == "and" {
            if let (Some(a), Some(b)) = (v.last_mut(), more.first()) {
                play_and_cast_from(a, b);
            }
        }
        v.extend(more);
    }
    spend_with_play(&mut v);
    // "it deals X damage to each opponent and you gain X life, where X is
    // …": the trailing definition binds X in every clause of the sentence.
    if v.len() > 1 && matches!(v.last(), Some(Effect::Where { .. })) {
        if let Some(Effect::Where { then, x }) = v.pop() {
            v.extend(then);
            return Some(vec![Effect::Where { then: v, x }]);
        }
    }
    Some(v)
}

/// What a reflexive trigger does: "When you do, choose one — • …" (Hylda
/// of the Icy Crown) is a modal triggered ability, its modes chosen as the
/// reflexive trigger is put on the stack (CR 603.12, 700.2); otherwise its
/// clauses.
fn reflexive_body(p: &mut P) -> Option<Vec<Effect>> {
    match p.attempt(modal) {
        Some(m) => {
            // The last mode's period ends the sentence the trigger is in,
            // which its caller reads.
            if p.i > 0 && matches!(p.t.get(p.i - 1), Some(Tok::Period)) {
                p.i -= 1;
            }
            Some(vec![m])
        }
        None => clauses(p),
    }
}

pub(super) fn modal(p: &mut P) -> Option<Effect> {
    p.word("choose")?;
    let choose = alt!(p;
        |p| p.words("one or both").map(|_| Choose::OneOrBoth),
        |p| p.words("one or more").map(|_| Choose::OneOrMore),
        |p| p.words("any number").map(|_| Choose::AnyNumber),
        |p| { p.words("up to")?; number(p).map(Choose::UpTo) },
        |p| p.words("up to that many").map(|_| Choose::UpToAmount(Amount::ThatMany)),
        |p| p.word("one").map(|_| Choose::One),
        |p| number(p).map(Choose::N),
    )?;
    let choose = match p.attempt(|p| {
        p.one_of(&["that hasn't been chosen", "that haven't been chosen"])?;
        Some(match p.attempt(|p| p.words("this turn")) {
            Some(_) => Since::ThisTurn,
            None => Since::Ever,
        })
    }) {
        Some(since) => Choose::NotChosen(Box::new(choose), since),
        None => choose,
    };
    // "Choose three. You may choose the same mode more than once." (Eldrazi
    // Confluence), "Choose one or both. Each mode must target a different
    // player.": the modes follow the second sentence.
    let rule = p.attempt(|p| {
        p.tok(&Tok::Period)?;
        let rule = alt!(p;
            |p| p.words("you may choose the same mode more than once").map(|_| Choose::Repeatable(Box::new(choose.clone()))),
            |p| p.words("each mode must target a different player").map(|_| Choose::DifferentPlayers(Box::new(choose.clone()))),
        )?;
        p.tok(&Tok::Period)?;
        Some(rule)
    });
    if let Some(choose) = rule {
        let modes = modes(p)?;
        return (!modes.is_empty()).then_some(Effect::Modal { choose, modes });
    }
    // "Choose one. If you control a commander as you cast this spell, you
    // may choose both instead." The modes follow the second sentence.
    let choose = match p.attempt(|p| {
        p.tok(&Tok::Period)?;
        p.word("if")?;
        let cond = condition(p)?;
        p.tok(&Tok::Comma)?;
        let may = p.attempt(|p| p.words("you may")).is_some();
        p.word("choose")?;
        let to = alt!(p;
            |p| p.word("both").map(|_| Choose::N(2)),
            |p| number(p).map(Choose::N),
        )?;
        p.words("instead .")?;
        Some((cond, to, may))
    }) {
        Some((cond, to, may)) => Choose::Upgrade {
            base: Box::new(choose),
            cond: Box::new(cond),
            to: Box::new(to),
            may,
        },
        None => {
            p.tok(&Tok::Dash)?;
            choose
        }
    };
    let modes = modes(p)?;
    (!modes.is_empty()).then_some(Effect::Modal { choose, modes })
}

/// The bulleted modes of a modal spell or ability.
fn modes(p: &mut P) -> Option<Vec<Vec<Effect>>> {
    let mut modes = Vec::new();
    while p.attempt(|p| p.tok(&Tok::Bullet)).is_some() {
        // "• Sell Contraband — Create a Treasure token.": a flavour label.
        let label = p.attempt(|p| {
            let mut label = Vec::new();
            while let Some(w) = p.peek_word() {
                label.push(w.to_string());
                p.bump();
            }
            p.tok(&Tok::Dash)?;
            (!label.is_empty() && label.len() <= 6).then(|| label.join(" "))
        });
        let mut mode = Vec::new();
        while !matches!(p.peek(), None | Some(Tok::Bullet)) {
            mode.extend(sentence(p)?);
        }
        modes.push(match label {
            Some(label) => vec![Effect::Labelled { label, then: mode }],
            None => mode,
        });
    }
    Some(modes)
}

/// "any time you could activate a mana ability", "… cast an instant".
fn any_time_window(p: &mut P) -> Option<AnyTimeWindow> {
    p.words("any time you could")?;
    alt!(p;
        |p| p.words("activate a mana ability").map(|_| AnyTimeWindow::ManaAbility),
        |p| p.words("cast an instant").map(|_| AnyTimeWindow::Instant),
    )
}

pub(super) fn sentence(p: &mut P) -> Option<Vec<Effect>> {
    alt!(p;
        |p| modal(p).map(|m| vec![m]),
        // "At the beginning of combat on your turn, you may choose two."
        // (Shadrix Silverquill): choosing none is allowed.
        |p| { p.words("you may")?; modal(p).map(|m| vec![Effect::May { who: Player::You, then: vec![m] }]) },
        // "Repeat the following process X times. …": the process is every
        // sentence after it.
        |p| {
            p.words("repeat the following process")?;
            let times = amount(p)?;
            p.words("times .")?;
            Some(vec![Effect::Repeat { times, then: effects(p)? }])
        },
        // "Starting with you, each player chooses …": the sentence's players in
        // turn order from you.
        |p| {
            p.words("starting with you ,")?;
            let then = clauses(p)?;
            p.end_sentence()?;
            Some(vec![Effect::StartingWith { first: Player::You, then }])
        },
        // "Until end of turn, any time you could activate a mana ability, you
        // may pay 1 life. If you do, add {C}.", or the window after the cost.
        |p| {
            let dur = duration(p)?;
            p.tok(&Tok::Comma)?;
            let lead = p.attempt(|p| { let w = any_time_window(p)?; p.tok(&Tok::Comma)?; Some(w) });
            p.words("you may")?;
            let cost = costs(p)?;
            let window = match lead {
                Some(w) => w,
                None => any_time_window(p)?,
            };
            p.end_sentence()?;
            p.words("if you do ,")?;
            let then = clauses(p)?;
            p.end_sentence()?;
            Some(vec![Effect::AnyTime { who: Player::You, window, cost, then, dur }])
        },
        // "You may repeat this process any number of times" (Ad Nauseam):
        // after each pass you may go again, which is any number of times
        // ([may-repeat]).
        |p| {
            p.words("you may repeat this process any number of times")?;
            p.end_sentence()?;
            Some(vec![Effect::May { who: Player::You, then: vec![Effect::RepeatProcess] }])
        },
        // "Repeat this process until no one puts a card onto the battlefield"
        // (Hypergenesis, Eureka): again if a card was put onto the battlefield
        // this way, the same as "If a nonland permanent is sacrificed this
        // way, repeat this process" ([until-no-one]).
        |p| {
            p.words("repeat this process until no one puts")?;
            let what = objects(p)?;
            p.words("onto the battlefield")?;
            p.end_sentence()?;
            Some(vec![Effect::If {
                order: ClauseOrder::Leading,
                cond: Condition::DoneThisWay { what, how: Marked::PutOntoBattlefield },
                then: vec![Effect::RepeatProcess],
            }])
        },
        |p| {
            p.words("repeat this process until")?;
            let until = event(p)?;
            // "whichever comes first" is what "until A or B" means anyway.
            p.attempt(|p| p.words(", whichever comes first"));
            p.end_sentence()?;
            Some(vec![Effect::RepeatUntil(Box::new(until))])
        },
        |p| {
            let mut e = clauses(p)?;
            p.end_sentence()?;
            // "Create a 1/1 colorless Eldrazi Scion creature token. It has
            // "Sacrifice this token: Add {C}."": what the token has as it is
            // created, said as a sentence of its own.
            // "If you do, create three 1/1 … Scion creature tokens. They have
            // "…"": the plural, and a token made in a branch.
            // "Create Ragavan, a legendary 2/1 red Monkey creature token.
            // Ragavan enters tapped and attacking" (Kari Zev): the token
            // is created tapped and attacking (CR 508.4), as "a token
            // that's tapped and attacking" is ([enters-tapped-and-attacking]).
            if let Some(c) = last_created(&mut e) {
                let name = match c {
                    Effect::CreateNamed { name, .. } => Some(name.clone()),
                    _ => None,
                };
                let before = p.i;
                if let Some(r) = p.attempt(|p| {
                    alt!(p;
                        |p| p.one_of(&["the token", "the tokens", "it", "they"]).map(|_| ()),
                        |p| p.words(name.as_deref()?),
                    )?;
                    p.one_of(&["enters", "enter"])?;
                    p.words("tapped and attacking")?;
                    let r = p.attempt(super::effects::recipient);
                    p.end_sentence()?;
                    Some(r.unwrap_or(Recipient::ControllerChooses))
                }) {
                    match c {
                        Effect::Create { token, .. } | Effect::CreateNamed { token, .. } => {
                            token.tapped = true;
                            token.attacking = Some(r);
                        }
                        Effect::CreateCopy { tapped, attacking, .. } => {
                            *tapped = true;
                            *attacking = Some(r);
                        }
                        // "It enters tapped and attacking" after a meld
                        // ([meld-attacking]): the attacked one is chosen.
                        Effect::Meld {
                            tapped_and_attacking,
                            ..
                        } if r == Recipient::ControllerChooses => *tapped_and_attacking = true,
                        Effect::Meld { .. } => p.i = before,
                        _ => unreachable!("last_created"),
                    }
                }
            }
            // "put … onto the battlefield under your control. It enters
            // tapped and attacking that player" (Shark Shredder): the card
            // is put onto the battlefield tapped and attacking, as "onto the
            // battlefield tapped and attacking" says in one clause
            // ([enters-tapped-and-attacking]).
            if let Some(m) = last_put(&mut e) {
                if let Some(at) = p.attempt(|p| {
                    p.one_of(&["it", "they"])?;
                    p.one_of(&["enters", "enter"])?;
                    p.words("tapped and attacking")?;
                    let at = super::effects::attacked(p);
                    p.end_sentence()?;
                    Some(at)
                }) {
                    let mut moved = std::mem::replace(m, Effect::RepeatProcess);
                    if let Effect::Move { tapped, .. } = &mut moved {
                        *tapped = true;
                    }
                    *m = Effect::EntersAttacking { effect: Box::new(moved), at };
                }
            }
            // "It has "…"", "The token has enchant creature and "Whenever …""
            // (Scriv, the Obligator), "… token named Spark Elemental. It has
            // trample, haste, and "…"", "a … token with flying. It has "…""
            // (Triskelion): more of what the token is created with
            // ([token-has-quoted]).
            if let Some(token) = last_token(&mut e) {
                if let Some((k, a)) = p.attempt(|p| {
                    p.one_of(&[
                        "the token has",
                        "the tokens have",
                        "that token has",
                        "those tokens have",
                        "it has",
                        "they have",
                    ])?;
                    let ka = super::effects::token_has_list(p)?;
                    p.end_sentence()?;
                    Some(ka)
                }) {
                    token.keywords.extend(k);
                    token.abilities.extend(a);
                }
            }
            Some(e)
        },
    )
}

pub fn effects(p: &mut P) -> Option<Vec<Effect>> {
    let mut v: Vec<Effect> = Vec::new();
    loop {
        // "Round down each time.": the halves before it took their
        // rounding from it (`P::rounds_later`).
        if !v.is_empty()
            && p.halved_before()
            && p.attempt(|p| {
                p.word("round")?;
                p.one_of(&["up", "down"])?;
                p.words("each time")?;
                p.end_sentence()
            })
            .is_some()
        {
            continue;
        }
        // "Destroy the creature with the least power. … If two or more
        // creatures are tied for least power, you choose one of them."
        // (Porphyry Nodes): the effect's controller makes its choices (CR
        // 608.2d), so the sentence says what the one object already does
        // ([tied-you-choose]).
        if let Some((_, least, stat)) = picked_by_extreme(&v) {
            if p.attempt(|p| {
                p.words("if two or more")?;
                filter(p)?;
                p.words("are tied for")?;
                p.attempt(|p| p.word("the"));
                p.word(if least { "least" } else { "greatest" })?;
                (super::stat(p)? == stat).then_some(())?;
                p.tok(&Tok::Comma)?;
                p.words("you choose one of them")?;
                p.end_sentence()
            })
            .is_some()
            {
                continue;
            }
        }
        // "You may pay {G} to end this effect." (the Licids): the duration
        // of the lasting effects before it, which end when you take that
        // special action (CR 116.2c) ([pay-to-end-effect]). Refused where
        // nothing before it lasts.
        if let Some(cost) = p.attempt(|p| {
            p.words("you may pay")?;
            let c = super::costs(p)?;
            p.words("to end this effect")?;
            p.end_sentence()?;
            Some(c)
        }) {
            let mut lasting = false;
            for e in v.iter_mut() {
                if let Some(d @ Duration::Permanent) = e.dur_mut() {
                    *d = Duration::UntilPaidToEnd {
                        who: Player::You,
                        cost: cost.clone(),
                    };
                    lasting = true;
                }
            }
            if !lasting {
                return None;
            }
            continue;
        }
        // [same-way]: "Players sacrifice creatures and discard cards the
        // same way" (Balance) is the choice and the sacrifice before it
        // again for each kind it names, spelled out.
        if let Some(again) = p.attempt(|p| same_way(p, &v)) {
            v.extend(again);
            continue;
        }
        // [repeat-process-for]: "Then repeat this process for an enchantment
        // and a planeswalker" (Invoke Despair) is the instructions before
        // said again for each object it names, spelled out.
        if let Some(again) = p.attempt(|p| repeat_process_for(p, &v)) {
            v.extend(again);
            continue;
        }
        let s = match v.last().and_then(controllers_of_each) {
            Some(each) => p.attempt(|p| those_players(p, each)),
            None => None,
        };
        let they = p.peek_word() == Some("they");
        let Some(mut s) = s.or_else(|| p.attempt(sentence)) else {
            break;
        };
        // "its controller looks at the top card of that opponent's library
        // and exiles it face down. They may play that card" (Gonti, Night
        // Minister): "they" is the player the sentence before ended on
        // ([they-continues]).
        if they && matches!(s.first(), Some(Effect::May { .. })) {
            if let Some(prev @ (Player::ControllerOf(_) | Player::OwnerOf(_))) = v
                .last()
                .and_then(subject_of)
                .filter(|w| continued_player(w.clone()) != Player::That)
            {
                if let Some(w) = s
                    .first_mut()
                    .and_then(subject_mut)
                    .filter(|w| **w == Player::That)
                {
                    *w = prev;
                }
            }
        }
        // "You may cast the exiled card without paying its mana cost if it's
        // an instant spell …. If you don't, put that card into your hand"
        // (Discover the Impossible): the card goes to hand whether the "if"
        // failed or the option was declined, so this is the cast (or put)
        // the option offered not done ([didnt-put]), not an `IfYouDont`.
        if let ([Effect::IfYouDont(then)], Some(Effect::If { then: opt, .. })) =
            (&mut s[..], v.last())
        {
            if let [Effect::May { who, then: offered }] = &opt[..] {
                let not_done = match &offered[..] {
                    [Effect::Cast { what, .. }] => Some(Event::Casts {
                        who: who.clone(),
                        what: what.clone(),
                    }),
                    [Effect::Move {
                        what,
                        from: None,
                        to,
                        ..
                    }] => Some(Event::Puts {
                        who: who.clone(),
                        what: what.clone(),
                        to: to.clone(),
                    }),
                    _ => None,
                };
                if let Some(ev) = not_done {
                    let then = std::mem::take(then);
                    s = vec![Effect::If {
                        order: ClauseOrder::Leading,
                        cond: Condition::Not(Box::new(Condition::ThisWay(Box::new(ev)))),
                        then,
                    }];
                }
            }
        }
        // "When you do, put two +1/+1 counters … on target attacking
        // creature. It becomes an Angel …": "it" is what the reflexive
        // trigger targeted, so the sentence is that trigger's too.
        // "that creature's controller sacrifices it at end of combat. If
        // the player does, they create a 0/2 … Wall" (Basalt Golem): the
        // "do" is the delayed trigger's, so the branch is asked only once
        // that trigger resolves ([delayed-if-you-do]).
        if let Some(Effect::Delayed { then, .. }) = v.last_mut() {
            if matches!(s.first(), Some(Effect::IfYouDo(_) | Effect::IfYouDont(_))) {
                then.extend(s);
                continue;
            }
        }
        // "Prevent the next 3 damage that would be dealt to any target this
        // turn. You gain life equal to the damage prevented this way"
        // (Candles' Glow): the gain happens right after each time the
        // shield prevents damage (CR 615.5), never at resolution, so the
        // sentence is the shield's own ([prevention-rest]).
        if reads_prevented(&s) {
            if let Some(then) = v.last_mut().and_then(shield_rest) {
                then.extend(s);
                continue;
            }
        }
        // "For each blocking creature, flip a coin. If you win the flip,
        // prevent all combat damage that would be dealt by that creature"
        // (Fighting Chance): one flip per creature, and each flip decides
        // for its own creature ([flip-each]).
        if let Some(Effect::ForEach { then, .. }) = v.last_mut() {
            if then[..] == [Effect::FlipCoin]
                && matches!(
                    &s[..],
                    [Effect::If {
                        cond: Condition::WonFlip(_),
                        ..
                    }]
                )
            {
                then.extend(s);
                continue;
            }
        }
        // "For each nonland card exiled this way, put a number of time
        // counters on that card equal to its mana value. If it doesn't have
        // suspend, it gains suspend" (The Parting of the Ways): "it" is the
        // pass's card, so each card is asked ([suspend-each]).
        if let Some(Effect::ForEach { then, .. }) = v.last_mut() {
            if let [Effect::If {
                cond: Condition::Is { filter, .. },
                ..
            }] = &s[..]
            {
                if filter.posts == [Post::WithoutKeyword("suspend".into())] {
                    then.extend(s);
                    continue;
                }
            }
        }
        // "If damage is prevented this way, this creature deals that much
        // damage to target player" (Vengeful Archon, Deflecting Palm): the
        // damage is dealt right after each prevention, as part of the same
        // prevention effect (the cards' rulings, CR 615.5), so the sentence
        // is the shield's rest, and "that much" is the damage prevented.
        if let Some(rest) = prevented_that_much(&s) {
            if let Some(then) = v.last_mut().and_then(shield_rest) {
                then.extend(rest);
                continue;
            }
        }
        // "the next time target creature would deal combat damage to one or
        // more players this combat, prevent that damage. If damage is
        // prevented this way, create that many … Mite … tokens" (Ria Ivor):
        // the tokens come each time the shield prevents (CR 615.5); as the
        // shield's sibling the If would be asked at resolution, before any
        // damage was prevented ([prevention-rest]). Only an If that counts
        // "that many": "… deals 2 damage" stays the spell's ([shield-rest]).
        if let [Effect::If {
            order: ClauseOrder::Leading,
            cond: Condition::DamagePreventedThisWay,
            then: counted,
        }] = &s[..]
        {
            if reads_that_many(counted) {
                if let Some(then) = v.last_mut().and_then(shield_rest) {
                    then.extend(s);
                    continue;
                }
            }
        }
        // "For each opponent, tap up to one untapped creature you control.
        // When you do, gain control of target creature that player controls
        // …" (Nihiloor): "that player" is the pass's, and each tap triggers
        // on its own (the ruling), so the "When you do" is each pass's
        // ([pass-reflexive]).
        if matches!(&s[..], [Effect::WhenYouDo(then)] if says_that_player(then)) {
            if let Some(Effect::ForEach {
                each, then: body, ..
            }) = v.last_mut()
            {
                if matches!(each.filter.kind, Some(Noun::Player | Noun::Opponent)) {
                    body.extend(s);
                    continue;
                }
            }
        }
        // "Then if this enchantment has no time counters on it, exile it.
        // When you do, take an extra turn after this one" (Regenerations
        // Restored): "you do" is the exile, which happens only if the
        // condition held, so the reflexive trigger is the "if"'s too
        // ([reflexive-in-if]).
        if matches!(
            s.first(),
            Some(Effect::WhenYouDo(_) | Effect::WhenYouDoIf { .. })
        ) {
            if let Some(Effect::If { then, .. }) = v.last_mut() {
                then.extend(s);
                continue;
            }
        }
        let reflexive = matches!(
            v.last(),
            Some(Effect::WhenYouDo(_) | Effect::WhenYouDoIf { .. })
        );
        if let Some(
            Effect::WhenYouDo(then)
            | Effect::WhenYouDoIf { then, .. }
            | Effect::WhenThisWay { then, .. },
        ) = v.last_mut()
        {
            // "When you do, this creature deals damage equal to … to any
            // target. If the sacrificed creature was a Giant, this creature
            // deals twice that much damage instead" (Surtland Flinger): what
            // it replaces happens only as the reflexive trigger resolves.
            let replaces = reflexive && matches!(s.first(), Some(Effect::Instead { .. }));
            // "When you do, ~ deals damage equal to that creature's power to
            // another target creature. If excess damage was dealt this way,
            // amass Goblins X" (Bolg of the North): the damage is dealt only
            // as the reflexive trigger resolves ([excess-damage]).
            let excess = reflexive
                && matches!(
                    s.first(),
                    Some(Effect::If {
                        cond: Condition::ExcessDamageDealt(_),
                        ..
                    })
                );
            if replaces || excess || s.first().is_some_and(continues_target) {
                then.extend(s);
                continue;
            }
            // "When you do, ~ deals X damage to any target, where X is that
            // creature's power. If the sacrificed creature was a Hamster,
            // draw X cards" (Minsc & Boo): X is defined only as the
            // reflexive trigger resolves (CR 603.12), so a later sentence
            // that says X is in that trigger's scope too ([x-in-reflexive]).
            if crate::ast::effects_say_x(&s) && !s.iter().any(|e| matches!(e, Effect::Where { .. }))
            {
                if let Some(Effect::Where { then: inner, .. }) = then.last_mut() {
                    inner.extend(s);
                    continue;
                }
            }
        }
        // "Look at the top X cards of your library, where X is your devotion
        // to blue. … If X is greater than or equal to …": X keeps the value
        // defined for it (CR 107.3i), so every sentence from the definition
        // to one that says X again is in its scope.
        // Tivash: "you may pay X life, where X is the amount of life you
        // gained this turn. If you do, create an X/X black Demon": the X of
        // a "may"'s only clause is the ability's, so the definition goes
        // around the "may" before the sentence after joins it.
        if crate::ast::effects_say_x(&s) && !v.iter().any(|e| matches!(e, Effect::Where { .. })) {
            if let Some(k) = v.iter().rposition(|e| {
                matches!(e, Effect::May { then, .. } if matches!(&then[..], [Effect::Where { .. }]))
            }) {
                if let Effect::May { who, then } = v[k].clone() {
                    if let [Effect::Where { then: inner, x }] = &then[..] {
                        v[k] = Effect::Where {
                            then: vec![Effect::May { who, then: inner.clone() }],
                            x: x.clone(),
                        };
                    }
                }
            }
        }
        if let Some(k) = v.iter().rposition(|e| matches!(e, Effect::Where { .. })) {
            if crate::ast::effects_say_x(&s) && !s.iter().any(|e| matches!(e, Effect::Where { .. }))
            {
                let tail: Vec<Effect> = v.drain(k + 1..).collect();
                if let Some(Effect::Where { then, .. }) = v.last_mut() {
                    then.extend(tail);
                    then.extend(s);
                }
                continue;
            }
        }
        listed(&v, &mut s);
        // "Tyvar gains indestructible until end of turn. Tap it.": the only
        // object the sentence before names is the card itself, so "it" is.
        if let (Some(prev), Some(first)) = (v.last(), s.first_mut()) {
            if let (Some(me), Some(it)) = (prev.sole_object(), first.sole_object_mut()) {
                if me.quant == Quant::SelfRef && *it == antecedent() {
                    *it = me.clone();
                }
            }
        }
        // "You may put a creature card from your hand onto the battlefield.
        // That creature gains haste.": the creature is there only if the
        // option was taken, so the sentence about it is the option's too.
        // "If it's a creature card, create …. If it's a land card, put that
        // card onto the battlefield.": cases of one object, side by side.
        let cases = matches!(
            (v.last(), s.first()),
            (Some(Effect::If { cond: a, .. }), Some(Effect::If { cond: b, .. }))
                if tested(a).is_some() && tested(a) == tested(b)
        ) || matches!(
            // "If you win the flip, … If you lose the flip, …" (Frenetic Sliver).
            (v.last(), s.first()),
            (
                Some(Effect::If {
                    cond: Condition::WonFlip(_),
                    ..
                }),
                Some(Effect::If {
                    cond: Condition::WonFlip(_),
                    ..
                })
            )
        );
        // "If you do, each opponent may sacrifice a permanent …. For each
        // opponent who doesn't, …": the players who declined were offered
        // the choice only in that branch, so the sentence about them is its.
        if let Some(Effect::IfYouDo(then) | Effect::If { then, .. } | Effect::Otherwise(then)) =
            v.last_mut()
        {
            let declined = |e: &Effect| matches!(e, Effect::ForEach { each, .. } if each.filter.posts.contains(&Post::WhoDoesnt));
            if matches!(then.last(), Some(Effect::May { .. })) && s.first().is_some_and(declined) {
                then.extend(s);
                continue;
            }
        }
        // "If you have 5 or less life, tap all attacking creatures. Those
        // creatures don't untap …" (Clinging Mists): "those creatures" are
        // the ones the branch tapped, so with no branch there are none
        // ([those-in-branch]).
        if let Some(Effect::If { then, .. }) = v.last_mut() {
            let all = then
                .last()
                .and_then(Effect::sole_object)
                .is_some_and(|o| o.quant == Quant::All);
            if all && s.first().is_some_and(refers_back) {
                then.extend(s);
                continue;
            }
        }
        // "If evidence was collected, exile a card from an opponent's
        // graveyard. Then search its owner's graveyard, hand, and library …
        // That player shuffles" (Deadly Cover-Up, Deicide): the player is
        // the one whose zones the branch searched, named only in it.
        if matches!(s.first(), Some(Effect::Shuffle(Player::That))) {
            if let Some(branch) = v.last_mut().and_then(branch_with_new_object) {
                if branch.iter().any(searches_whose) {
                    branch.extend(s);
                    continue;
                }
            }
        }
        // "You may copy it. If you do, those spells gain wither. You may
        // choose new targets for the copy.": "if you do" is the branch the
        // may before it took, so the copy exists in it too.
        let n = v.len();
        let inherits = n >= 2
            && matches!(v[n - 1], Effect::IfYouDo(_))
            && branch_with_new_object(&mut v[n - 2]).is_some()
            && s.first().is_some_and(refers_back);
        if inherits {
            if let Some(Effect::IfYouDo(then)) = v.last_mut() {
                then.extend(s);
                continue;
            }
        }
        // "you may pay {R}. If you do, return this card from your graveyard
        // to the battlefield. It gains haste until end of turn." (Bloodfeather
        // Phoenix): the permanent is a new object (CR 400.7) that is there
        // only if the option was taken, so what the next sentence says of it
        // is the option's too.
        if let Some(
            Effect::IfYouDo(then)
            | Effect::IfYouDont(then)
            | Effect::May { then, .. }
            | Effect::WhenYouDo(then),
        ) = v.last_mut()
        {
            let of_itself = s.first().is_some_and(|e| {
                refers_back(e) || e.sole_object().is_some_and(|o| o.quant == Quant::SelfRef)
            });
            if of_itself && then.iter().any(returns_itself) {
                then.extend(s);
                continue;
            }
        }
        // "copy it if you control an artifact, then copy it if you control an
        // enchantment. You may choose new targets for the copies.": copies
        // made in two branches are both the sentence's, so it is neither's.
        let copies_before = v[..n.saturating_sub(1)].iter().any(makes_copy);
        let both = copies_before && v.last().is_some_and(makes_copy);
        // "When you do, target opponent exiles the top five cards of their
        // library. You may cast up to two spells from among the exiled
        // cards" (Doom Reigns Supreme): a reflexive trigger is an option's
        // branch too, and what it exiles exists only once it resolves.
        let option = matches!(
            v.last(),
            Some(Effect::IfYouDo(_) | Effect::WhenYouDo(_) | Effect::WhenYouDoIf { .. })
        );
        // "For each creature you control, you may search … for a creature
        // card with the same name as that creature. Put those cards onto the
        // battlefield, then shuffle" (Doubling Chant): the "may" was each
        // pass's, said inside the loop, and the sentence after it never was
        // ([search-by-names]); you shuffle whether or not you searched.
        // "You may reveal up to two creature cards … from among them.
        // Put the revealed cards into your hand, then shuffle."
        // (Knight-Errant of Eos): the revealed cards are whatever was
        // revealed, none if the option was declined, and the shuffle
        // after them is no option ([rest-outside-may]).
        let marked_after_may =
            matches!(v.last(), Some(Effect::May { .. })) && s.first().is_some_and(moves_marked);
        let by_names = matches!(v.last(), Some(Effect::May { then, .. })
            if matches!(&then[..], [Effect::Search { what, .. }] if matches!(what.quant, Quant::OneNamedAsEach(_))));
        if let Some(branch) = v
            .last_mut()
            .and_then(branch_with_new_object)
            .filter(|_| !cases && !both && !by_names)
        {
            // "Otherwise, …" is the other branch of the "if" before it, so
            // it goes where that "if" went (Thunderous Debut).
            let otherwise = matches!(branch.last(), Some(Effect::If { .. }))
                && matches!(s.first(), Some(Effect::Otherwise(_)));
            // "You may reveal a creature card … from among them. You may put
            // it onto the battlefield if it's your turn. If you don't put it
            // onto the battlefield, put it into your hand" (Whiskervale
            // Forerunner): the card exists only if it was revealed, so the
            // "if" is the reveal's; never the put's own branch ([didnt-put]).
            // Not "If you don't put a card into your hand this way" (Courier
            // of Comestibles), which holds when the option was declined.
            let didnt_put = matches!(
                s.first(),
                Some(Effect::If { cond: Condition::Not(c), .. })
                    if matches!(&**c, Condition::ThisWay(e) if matches!(&**e, Event::Puts { what, .. } if what.quant == Quant::Unresolved(Hint::Antecedent)))
            ) && branch.iter().any(|e| {
                brings_in(e)
                    && !matches!(
                        e,
                        Effect::Move {
                            to: Zone::Battlefield,
                            ..
                        } | Effect::EntersWith { .. }
                            | Effect::EntersAttacking { .. }
                            | Effect::EntersAttached { .. }
                    )
            });
            // "If X is 2, you may choose a player. They return a creature
            // they control to its owner's hand" (Multiple Choice): the
            // player exists only in the branch that chose one.
            let chose_player = branch
                .iter()
                .any(|e| matches!(e, Effect::Choose(Choice::Player(_) | Choice::Opponent(_))))
                && matches!(
                    s.first(),
                    Some(Effect::Performed {
                        by: Player::That,
                        ..
                    })
                );
            if otherwise
                || didnt_put
                || chose_player
                || (!marked_after_may && s.first().is_some_and(refers_back))
                || (option && s.first().is_some_and(casts_from_among_them))
            {
                branch.extend(s);
                continue;
            }
        }
        v.extend(s);
    }
    permission_rules(&mut v);
    no_regen_after(&mut v);
    if !unpreventable_after(&mut v) {
        return None;
    }
    if !excess_after(&mut v) {
        return None;
    }
    new_targets_after(&mut v);
    enters_with_after(&mut v);
    source_of_ability(&mut v);
    // "… If you do, draw a card and repeat this process.": the process is
    // every instruction of the ability, said from the first.
    if v.iter().any(repeats) {
        v = vec![Effect::Process(v)];
    }
    (!v.is_empty()).then_some(v)
}

/// "Copy target instant or sorcery spell. You may choose new targets for
/// the copy.", "copy it for each time you've cast your commander from the
/// command zone this game. You may choose new targets for the copies.": the
/// choice is made as each copy is put onto the stack (CR 707.10c), so it
/// belongs to the copy effect, inside whatever loop or delayed trigger
/// holds it, and not to a "may" said after the copies exist
/// ([copy-new-targets]).
fn new_targets_after(v: &mut Vec<Effect>) {
    for e in v.iter_mut() {
        if let Effect::DelayedNext { then, .. }
        | Effect::DelayedWhen { then, .. }
        | Effect::DelayedWhenever { then, .. }
        | Effect::During { then, .. }
        | Effect::IfYouDont(then)
        | Effect::If { then, .. }
        | Effect::Where { then, .. }
        | Effect::ForEach { then, .. }
        | Effect::May { then, .. }
        | Effect::IfYouDo(then)
        | Effect::WhenYouDo(then) = e
        {
            new_targets_after(then);
        }
        if let Effect::Modal { modes, .. } = e {
            modes.iter_mut().for_each(new_targets_after);
        }
    }
    let mut i = 1;
    while i < v.len() {
        let about_copy = matches!(&v[i], Effect::May { who: Player::You, then }
            if matches!(then.as_slice(), [Effect::ChooseNewTargets(o)]
                if o.quant == Quant::Unresolved(Hint::Antecedent)
                    && o.filter == Filter { kind: Some(Noun::Copy), ..Filter::default() }));
        // "copy target spell, then return it to its owner's hand. You may
        // choose new targets for the copy" (Narset's Reversal): past a move
        // of the original, the copy said before it.
        let at =
            if i >= 2 && v[i - 1].moves_the_original() && v[i - 2].trailing_copy() == Some(false) {
                i - 1
            } else {
                i
            };
        if about_copy && v[at - 1].trailing_copy() == Some(false) {
            // "copy it if you control an artifact, then copy it if you
            // control an enchantment. You may choose new targets for the
            // copies": each copy said before.
            for e in v[..at].iter_mut().rev() {
                match e.trailing_copy_mut() {
                    Some(flag) if !*flag => *flag = true,
                    _ => break,
                }
            }
            v.remove(i);
            continue;
        }
        i += 1;
    }
}

/// "Destroy target creature if it's white. A creature destroyed this way
/// can't be regenerated.", "Destroy up to X target nonblack creatures, where
/// X is …. They can't be regenerated.", "destroy target Knight and it can't
/// be regenerated": the destroy said inside an "if", a "where" or a branch
/// is the one the sentence stops regeneration of, as when it stands alone
/// ([no-regen-after]). A pronoun takes the destroy said last; "destroyed
/// this way" every destroy of the effect before.
fn no_regen_after(v: &mut Vec<Effect>) {
    fn branch(e: &mut Effect) -> Option<&mut Vec<Effect>> {
        match e {
            Effect::If { then, .. }
            | Effect::Instead { then, .. }
            | Effect::Where { then, .. }
            | Effect::May { then, .. }
            | Effect::IfYouDo(then)
            | Effect::IfYouDont(then)
            | Effect::Otherwise(then) => Some(then),
            _ => None,
        }
    }
    // The destroys `e` ends with (a pronoun) or holds anywhere (marked).
    fn set(e: &mut Effect, all: bool) -> bool {
        if let Effect::Destroy { no_regen, .. } = e {
            *no_regen = true;
            return true;
        }
        let Some(then) = branch(e) else { return false };
        if all {
            let mut any = false;
            for t in then.iter_mut() {
                any |= set(t, true);
            }
            any
        } else {
            then.last_mut().is_some_and(|t| set(t, false))
        }
    }
    for e in v.iter_mut() {
        if let Some(then) = branch(e) {
            no_regen_after(then);
        }
    }
    let mut i = 1;
    while i < v.len() {
        if let Effect::Restrict {
            what,
            rule: Restriction::CantBeRegenerated,
            dur: Duration::Permanent,
        } = &v[i]
        {
            let marked = what.filter.posts.contains(&Post::Marked(Marked::Destroyed));
            let pronoun = *what == antecedent();
            if (marked || pronoun) && set(&mut v[i - 1], marked) {
                v.remove(i);
                continue;
            }
        }
        i += 1;
    }
}

/// "~ deals 5 damage to target white or blue creature. The damage can't be
/// prevented." (Combust), "instead ~ deals 5 damage to that permanent or
/// player and the damage can't be prevented" (Arrow Storm): the damage
/// said just before, also inside the branch that ends with it, can't be
/// prevented (CR 615.12, [damage-cant-be-prevented]). False where a
/// sentence finds no damage to take it, so the line is refused rather than
/// read as a lasting rule.
/// "~ deals 4 damage to target creature. Excess damage is dealt to that
/// creature's controller instead." (Flame Spill): the second sentence is
/// read as a bare `RedirectDamage` and modifies the damage event right
/// before it (CR 120.4a), so it folds into that Damage's `excess_to`. A
/// bare redirect anywhere else at the top of a line says no damage, and
/// the line is refused ([excess-dealt-instead]).
fn excess_after(v: &mut Vec<Effect>) -> bool {
    // "If the creature you control has trample, excess damage is dealt to
    // that creature's controller instead." (Ram Through): a condition on
    // the excess, which a field of the damage can't hold; left unread.
    fn in_branch(es: &[Effect]) -> bool {
        es.iter().any(|e| match e {
            Effect::If { then, .. }
            | Effect::May { then, .. }
            | Effect::IfYouDo(then)
            | Effect::IfYouDont(then)
            | Effect::Otherwise(then) => {
                then.iter().any(|e| matches!(e, Effect::RedirectDamage(_))) || in_branch(then)
            }
            _ => false,
        })
    }
    if in_branch(v) {
        return false;
    }
    let mut i = 0;
    while i < v.len() {
        if let Effect::RedirectDamage(to) = &v[i] {
            // Only a damage said bare: after "where X is …" (Gandalf's
            // Sanction) the renderer would say the excess before the "where".
            fn excess_of(e: &mut Effect) -> Option<&mut Option<Vec<Recipient>>> {
                match e {
                    Effect::Damage {
                        excess_to: excess @ None,
                        ..
                    } => Some(excess),
                    _ => None,
                }
            }
            let to = to.clone();
            let Some(excess) = i
                .checked_sub(1)
                .and_then(|j| v.get_mut(j))
                .and_then(excess_of)
            else {
                return false;
            };
            *excess = Some(to);
            v.remove(i);
            continue;
        }
        i += 1;
    }
    true
}

fn unpreventable_after(v: &mut Vec<Effect>) -> bool {
    fn branch(e: &mut Effect) -> Option<&mut Vec<Effect>> {
        match e {
            Effect::If { then, .. }
            | Effect::Instead { then, .. }
            | Effect::Where { then, .. }
            | Effect::May { then, .. }
            | Effect::IfYouDo(then)
            | Effect::IfYouDont(then)
            | Effect::Otherwise(then) => Some(then),
            _ => None,
        }
    }
    fn set(e: &mut Effect) -> bool {
        if let Effect::Damage { unpreventable, .. } = e {
            *unpreventable = true;
            return true;
        }
        branch(e).and_then(|then| then.last_mut()).is_some_and(set)
    }
    for e in v.iter_mut() {
        if let Some(then) = branch(e) {
            if !unpreventable_after(then) {
                return false;
            }
        }
    }
    let mut i = 0;
    while i < v.len() {
        if v[i] == Effect::DamageCantBePrevented(Duration::Permanent) {
            if i == 0 || !set(&mut v[i - 1]) {
                return false;
            }
            v.remove(i);
            continue;
        }
        i += 1;
    }
    struct Left(bool);
    impl Visitor for Left {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn effect(&mut self, e: &mut Effect) {
            self.0 |= *e == Effect::DamageCantBePrevented(Duration::Permanent);
        }
    }
    let mut left = Left(false);
    for e in v.iter_mut() {
        e.walk(&mut left);
    }
    !left.0
}

/// "any player", "any opponent", "any other player" before "may": the
/// group of players each offered the option ([any-player-may]).
fn any_player_may(p: &mut P) -> Option<Player> {
    p.word("any")?;
    let who = alt!(p;
        |p| p.word("player").map(|_| Player::Each),
        |p| p.word("opponent").map(|_| Player::EachOpponent),
        |p| p.words("other player").map(|_| Player::EachOtherPlayer),
    )?;
    (p.peek_word() == Some("may")).then_some(who)
}

/// Whether effects name "that player" anywhere.
fn says_that_player(es: &[Effect]) -> bool {
    struct T(bool);
    impl Visitor for T {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn player(&mut self, p: &mut Player) {
            self.0 |= *p == Player::That;
        }
    }
    let mut t = T(false);
    for e in es {
        e.clone().walk(&mut t);
    }
    t.0
}

/// Whether effects count "the damage prevented this way" outside a delayed
/// trigger: "At the beginning of the next end step, put a +0/+1 counter on
/// that permanent for each 1 damage prevented this way" (Sacred Boon) is
/// set up at resolution and counts later, so it is not the shield's own.
fn reads_prevented(es: &[Effect]) -> bool {
    #[derive(Default)]
    struct D {
        reads: bool,
        delayed: bool,
    }
    impl Visitor for D {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn amount(&mut self, a: &mut Amount) {
            self.reads |= *a == Amount::DamagePrevented;
        }
        // "If it's a creature, put a +0/+1 counter on it for each 1
        // damage prevented this way at the beginning of the next end
        // step" (Scars of the Veteran): a delayed trigger anywhere in the
        // sentence.
        fn effect(&mut self, e: &mut Effect) {
            self.delayed |= matches!(e, Effect::Delayed { .. });
        }
    }
    let mut d = D::default();
    for e in es {
        e.clone().walk(&mut d);
    }
    d.reads && !d.delayed
}

/// Whether effects count "that many" anywhere.
fn reads_that_many(es: &[Effect]) -> bool {
    struct T(bool);
    impl Visitor for T {
        fn enter(&mut self, _: &mut Objects) -> bool {
            true
        }
        fn amount(&mut self, a: &mut Amount) {
            self.0 |= *a == Amount::ThatMany;
        }
    }
    let mut t = T(false);
    for e in es {
        e.clone().walk(&mut t);
    }
    t.0
}

/// "If damage is prevented this way, ~ deals that much damage to …": the
/// damage, with "that much" the damage prevented ([shield-rest]). Only a
/// lone damage, so nothing else in the sentence moves into the shield.
fn prevented_that_much(s: &[Effect]) -> Option<Vec<Effect>> {
    let [Effect::If {
        order: ClauseOrder::Leading,
        cond: Condition::DamagePreventedThisWay,
        then,
    }] = s
    else {
        return None;
    };
    let lone = |es: &[Effect]| match es {
        [Effect::Damage {
            source,
            n: Amount::ThatMany,
            to,
            unpreventable,
            excess_to,
        }] => Some(vec![Effect::Damage {
            source: source.clone(),
            n: Amount::DamagePrevented,
            to: to.clone(),
            unpreventable: *unpreventable,
            excess_to: excess_to.clone(),
        }]),
        _ => None,
    };
    // "If damage is prevented this way, you may have ~ deal that much
    // damage to target creature" (Channel Harm): the option is the rest's
    // too, asked each time damage is prevented (the card's ruling).
    if let [Effect::May { who, then }] = &then[..] {
        return Some(vec![Effect::May {
            who: who.clone(),
            then: lone(then)?,
        }]);
    }
    lone(then)
}

/// The additional effects of a prevention shield (CR 615.5): a spell's
/// `Prevent`, or a `NextTime` that prevents the damage, also under the
/// binder of "a source of your choice".
fn shield_rest(e: &mut Effect) -> Option<&mut Vec<Effect>> {
    match e {
        Effect::Prevent { then, .. } => Some(then),
        Effect::NextTime { then, .. } if then.first() == Some(&Effect::PreventThatDamage) => {
            Some(then)
        }
        Effect::With { then, .. } => then.last_mut().and_then(shield_rest),
        // "Prevent the next X damage …, where X is your devotion to white"
        // (Acolyte's Reward): the shield inside the X's definition.
        Effect::Where { then, .. } => then.last_mut().and_then(shield_rest),
        _ => None,
    }
}

/// Whether an effect says "repeat this process", in any branch.
fn repeats(e: &Effect) -> bool {
    match e {
        Effect::RepeatProcess | Effect::RepeatUntil(_) => true,
        Effect::If { then, .. }
        | Effect::Instead { then, .. }
        | Effect::May { then, .. }
        | Effect::IfYouDo(then)
        | Effect::IfYouDont(then)
        | Effect::Otherwise(then) => then.iter().any(repeats),
        _ => false,
    }
}

/// The objects of a "For each …, its controller …" loop, whose controllers
/// a later "those players" names.
fn controllers_of_each(e: &Effect) -> Option<Objects> {
    let Effect::ForEach { each, then, .. } = e else {
        return None;
    };
    let its = Objects {
        quant: Quant::Unresolved(Hint::Antecedent),
        filter: Filter::default(),
    };
    (then.first().and_then(subject_of) == Some(Player::ControllerOf(Box::new(its))))
        .then(|| each.clone())
}

/// "Those players put the exiled cards onto the battlefield, then shuffle"
/// after the loop: every controller the loop named, at once (the cards
/// enter at the same time, and a player who exiled none still shuffles:
/// Indomitable Creativity's rulings).
fn those_players(p: &mut P, each: Objects) -> Option<Vec<Effect>> {
    p.words("those players")?;
    p.word("put")?;
    let first = put_rest(p)?;
    p.words(", then shuffle")?;
    p.end_sentence()?;
    let who = Player::Those(Box::new(Player::ControllerOf(Box::new(each))));
    Some(vec![
        Effect::Performed {
            by: who.clone(),
            effect: Box::new(first),
        },
        Effect::Shuffle(who),
    ])
}

/// The effects of a `may`, `if you do`, `if you don't`, `if` or `otherwise`
/// that bring in an object that exists only if that branch was taken; where
/// it brings in none itself, a branch it ends with ("If they don't, you may copy that
/// spell": the copy exists only if you chose to).
fn branch_with_new_object(e: &mut Effect) -> Option<&mut Vec<Effect>> {
    let (then, option) = match e {
        Effect::May { then, .. } | Effect::IfYouDo(then) | Effect::IfYouDont(then) => (then, true),
        // "When you do, choose up to one target creature card exiled this
        // way. Create a token that's a copy of that card" (Espers to
        // Magicite): the reflexive trigger's target exists only in it.
        Effect::WhenYouDo(then) | Effect::WhenYouDoIf { then, .. } => (then, true),
        Effect::If { then, .. } | Effect::Otherwise(then) => (then, false),
        // "return it to the battlefield … at the beginning of the next end
        // step. That creature is a black Zombie …" (Grave Betrayal): the
        // returned permanent exists only once the delayed trigger resolves
        // ([delayed-owns-later-sentences]).
        // A coin flipped then (Fickle Efreet) is won or lost only then.
        // Only a permanent put onto the battlefield: Elemental Appeal's "Exile
        // it at the beginning of the next end step. If this spell was kicked,
        // that creature gets +7/+0" is said of the token now.
        Effect::Delayed { then, .. } => {
            fn enters(e: &Effect) -> bool {
                match e {
                    Effect::Move {
                        to: Zone::Battlefield,
                        ..
                    } => true,
                    Effect::EntersWith { effect, .. }
                    | Effect::EntersAttacking { effect, .. }
                    | Effect::EntersAttached { effect, .. } => enters(effect),
                    _ => false,
                }
            }
            if then.iter().any(|e| matches!(e, Effect::FlipCoin)) {
                return Some(then);
            }
            if !then.iter().any(enters) {
                return None;
            }
            (then, false)
        }
        _ => return None,
    };
    if then.iter().any(brings_in) || (option && then.iter().any(acts_on_target)) {
        return Some(then);
    }
    then.last_mut().and_then(branch_with_new_object)
}

/// Whether an effect searches the zones of an object's owner or
/// controller: "search its owner's graveyard, hand, and library".
fn searches_whose(e: &Effect) -> bool {
    matches!(e, Effect::Search { zones, .. } if zones.iter().any(|z| matches!(
        z,
        Zone::Hand(w) | Zone::Graveyard(w) | Zone::Library(w)
            if matches!(w, Player::OwnerOf(_) | Player::ControllerOf(_))
    )))
}

/// Whether an effect puts the card itself onto the battlefield from
/// another zone: "return this card from your graveyard to the battlefield".
fn returns_itself(e: &Effect) -> bool {
    match e {
        Effect::Move {
            what,
            to: Zone::Battlefield,
            ..
        } => what.quant == Quant::SelfRef,
        Effect::EntersWith { effect, .. }
        | Effect::EntersAttacking { effect, .. }
        | Effect::EntersAttached { effect, .. } => returns_itself(effect),
        _ => false,
    }
}

/// Whether an effect moves "the revealed cards", "the exiled card": an
/// earlier clause's objects named by what was done to them.
fn moves_marked(e: &Effect) -> bool {
    matches!(e, Effect::Move { what, .. }
        if what.quant == Quant::Unresolved(Hint::Antecedent)
            && what.filter.posts.iter().any(|p| matches!(p, Post::Marked(_))))
}

/// Whether an effect copies a spell or card, in any branch.
fn makes_copy(e: &Effect) -> bool {
    match e {
        Effect::Copy { .. } => true,
        Effect::If { then, .. }
        | Effect::May { then, .. }
        | Effect::IfYouDo(then)
        | Effect::IfYouDont(then)
        | Effect::Otherwise(then) => then.iter().any(makes_copy),
        _ => false,
    }
}

/// Whether an effect picks out a new object: one moved, exiled, made,
/// copied, found, chosen or revealed, not one an earlier clause named. A
/// card put onto the battlefield or exiled is a new object whatever named
/// it (CR 400.7), so "you may exile it. You may play that card from exile
/// this turn" plays a card that is there only if you exiled it.
fn brings_in(e: &Effect) -> bool {
    let new = |x: &Objects| {
        !matches!(
            x.quant,
            Quant::Unresolved(Hint::Antecedent) | Quant::SelfRef
        )
    };
    match e {
        Effect::Move {
            what,
            to: Zone::Battlefield,
            ..
        } => what.quant != Quant::SelfRef,
        Effect::Exile(what) => what.quant != Quant::SelfRef,
        // "If you do, exile the top card of your library face down. You may
        // look at that card …" (Intet): a card exiled is a new object.
        Effect::ExileFaceDown(what) => what.quant != Quant::SelfRef,
        Effect::Move { what, .. }
        | Effect::Search { what, .. }
        | Effect::Reveal { what, .. }
        | Effect::Choose(Choice::Objects(what)) => new(what),
        // "If X is 2, you may choose a player. They return a creature they
        // control to its owner's hand." (Multiple Choice): the player is
        // chosen only in the branch.
        Effect::Choose(Choice::Player(_) | Choice::Opponent(_)) => true,
        Effect::Choose(Choice::Targets(v)) => v.iter().any(new),
        Effect::Create { .. }
        | Effect::CreateCopy { .. }
        | Effect::CreateNamed { .. }
        | Effect::CreateAttached { .. }
        | Effect::Copy { .. } => true,
        // "If you do, reveal cards from the top of your library until you
        // reveal a creature card. Put that card into your hand" (Foster).
        Effect::UntilFound { .. } => true,
        // "return target Pirate creature card … with a finality counter on it".
        Effect::EntersWith { effect, .. }
        | Effect::EntersAttacking { effect, .. }
        | Effect::EntersAttached { effect, .. } => brings_in(effect),
        Effect::Or(v) => v.iter().all(brings_in),
        // "target opponent exiles the top five cards of their library"
        // (Doom Reigns Supreme): what another player does brings in what
        // it would if you did it.
        Effect::Performed { effect, .. } => brings_in(effect),
        // "If you do, exile the top X cards of your library, where X is ….
        // You may play those cards this turn" (Rotisserie Elemental): a
        // definition of X said after the clause holds what it brings in.
        Effect::Where { then, .. } => then.iter().any(brings_in),
        _ => false,
    }
}

/// Whether an effect acts on a target it names. "If you do, tap up to
/// eight target permanents. Those permanents don't untap …" (Lorthos): the
/// targets are acted on only if the option was taken, so what is said of
/// them after is the option's too. Not after a plain "if": "If you win the
/// flip, target Orc creature gets +2/+0 …. If you lose the flip, it gets
/// -0/-2" (Orcish Captain) are two cases side by side.
fn acts_on_target(e: &Effect) -> bool {
    let target = |o: &Objects| matches!(o.quant, Quant::Target { .. });
    match e {
        // "When you do, you may cast target instant or sorcery card … If
        // that spell would be put into a graveyard, …" (Halo Forager).
        Effect::Cast { what, .. } => target(what),
        _ => e.sole_object().is_some_and(|o| target(&o)),
    }
}

/// Whether an effect is first said of a bare "it", "them" or "that
/// creature", or a definite "the token", "that card": an object an earlier
/// clause named. "If the token isn't a creature, …" says it in the "if".
fn refers_back(e: &Effect) -> bool {
    let it = |x: &Objects| {
        matches!(
            x.quant,
            Quant::Unresolved(Hint::Antecedent) | Quant::Unresolved(Hint::Listed)
        )
    };
    match e {
        // "If it's a land card, you may put it onto the battlefield. If you
        // don't put the card onto the battlefield, put it into your hand":
        // asked whatever the branch before did, so never inside it.
        Effect::If {
            cond: Condition::Not(c),
            ..
        } if matches!(**c, Condition::ThisWay(_)) => false,
        Effect::If { cond, .. } if tested(cond).is_some() => true,
        // "flip a coin at end of combat. If you lose the flip, …" (Fickle
        // Efreet): the flip the delayed trigger makes.
        Effect::If {
            cond: Condition::WonFlip(_),
            ..
        } => true,
        // "Return those cards to the battlefield … at the beginning of the
        // next end step. If a land enters this way, it enters tapped"
        // (Silver Surfer): what the return put onto the battlefield.
        Effect::If {
            cond: Condition::ThisWay(ev),
            ..
        } if matches!(**ev, Event::Enters { .. }) => true,
        Effect::Cast { what, .. } => it(what),
        // "If evidence was collected, exile a card from an opponent's
        // graveyard. Then search its owner's graveyard, hand, and library
        // for any number of cards with that name" (Deadly Cover-Up): the
        // zones are the exiled card's owner's.
        Effect::Search { zones, .. } => zones.iter().any(|z| {
            matches!(z, Zone::Hand(w) | Zone::Graveyard(w) | Zone::Library(w)
                if matches!(w, Player::OwnerOf(x) | Player::ControllerOf(x) if it(x)))
        }),
        // "You may look at that card for as long as it remains exiled" (Intet).
        Effect::LookAt { what, .. } => it(what),
        // "Put that card onto the battlefield tapped and attacking" (Fireflux
        // Squad), "return it … with a +1/+1 counter on it": said of the
        // moved card.
        Effect::EntersWith { effect, .. }
        | Effect::EntersAttacking { effect, .. }
        | Effect::EntersAttached { effect, .. } => refers_back(effect),
        Effect::May { then, .. } => then.first().is_some_and(refers_back),
        Effect::Modify { what, .. }
        | Effect::GrantAbility { what, .. }
        | Effect::Becomes { what, .. }
        | Effect::Move { what, .. }
        | Effect::Sacrifice { what, .. }
        | Effect::Destroy { what, .. }
        | Effect::Exile(what)
        // "If you do, look at that player's hand and choose a card from it.
        // The player discards that card." (Leshrac's Sigil): the chosen card.
        | Effect::Discard { what, .. }
        | Effect::Tap(what)
        | Effect::Untap(what)
        // "If you do, put it onto the battlefield under your control. It's a
        // Warlock in addition to its other types." (Lorcan).
        | Effect::IsNow { what, .. }
        | Effect::AlsoIs { what, .. }
        | Effect::GainControl { what, .. }
        | Effect::Restrict { what, .. }
        | Effect::EntersWithCounters { what, .. } => it(what),
        Effect::PutCounters { on, .. } => it(on),
        // "You may choose new targets for the copy".
        Effect::ChooseNewTargets(what) => it(what),
        // "Create a token that's a copy of that card".
        Effect::CreateCopy { of, .. } => it(of),
        // "For each of those cards, pay 4 life or …" (Sylvan Library).
        // "Put a +1/+1 counter on that token for each permanent you own …"
        // (Iroh, Tea Master): said first of the token, the count after,
        // which marks the clause's references `BeforeEach`.
        Effect::ForEach {
            order: ClauseOrder::Trailing,
            each,
            then,
        } => {
            it(each)
                || then.first().is_some_and(|e| {
                    let mut e = e.clone();
                    e.walk(&mut UnBeforeEach);
                    refers_back(&e)
                })
        }
        Effect::ForEach { each, .. } => it(each),
        // "When you do, you may cast target instant or sorcery card … If
        // that spell would be put into a graveyard, exile it instead" (Halo
        // Forager): a replacement of what happens to the object the branch
        // brought in is set up only in that branch.
        Effect::Replacement { event, .. } => match &**event {
            Event::PutInto { what, .. } | Event::Leaves { what, .. } => it(what),
            _ => false,
        },
        // "When you do, exile the top two cards of your library. Until the
        // end of your next turn, you may play those cards" (Anep).
        Effect::Delayed { then, .. } | Effect::During { then, .. } | Effect::If { then, .. } => {
            then.first().is_some_and(refers_back)
        }
        _ => false,
    }
}

/// "If you do, exile the top card of your library. Until the end of your
/// next turn, you may play one of those cards" (Flameskull), "If you do,
/// exile the top four cards of your library. You may cast any number of
/// spells from among them" (Glorious Purpose): a cast picked from what the
/// option's branch brought in, so the option's too. Not after a plain "if"
/// or no branch: Locke's "If a land card was milled this way, create a
/// Treasure token. Until end of turn, you may cast a spell from among those
/// cards" casts whatever was milled.
/// "Put the rest …" stays outside ([branch-owns-new-object]).
fn casts_from_among_them(e: &Effect) -> bool {
    fn back(x: &Objects) -> bool {
        matches!(
            x.quant,
            Quant::Unresolved(Hint::Antecedent | Hint::Listed | Hint::Pool)
        ) || x.filter.posts.iter().any(|p| match p {
            Post::FromAmong(o) => back(o),
            _ => false,
        })
    }
    match e {
        Effect::Cast { what, .. } => back(what),
        Effect::May { then, .. } | Effect::During { then, .. } => {
            then.first().is_some_and(casts_from_among_them)
        }
        _ => false,
    }
}

/// The earlier object an "if it's …" or "if it isn't …" tests.
fn tested(c: &Condition) -> Option<&Objects> {
    match c {
        Condition::Is { what, .. } if what.quant == Quant::Unresolved(Hint::Antecedent) => {
            Some(what)
        }
        Condition::Not(c) => tested(c),
        _ => None,
    }
}

/// Whether an effect is said of a bare "it", so continues the last one's
/// target.
fn continues_target(e: &Effect) -> bool {
    let it = |x: &Objects| {
        x.quant == Quant::Unresolved(Hint::Antecedent) && x.filter == Filter::default()
    };
    match e {
        Effect::Becomes { what, .. }
        | Effect::Modify { what, .. }
        | Effect::GrantAbility { what, .. } => it(what),
        _ => false,
    }
}

/// "Until the end of your next turn, you may play those cards. If you cast
/// a spell this way, mana of any type can be spent to cast it": the "if"
/// after a lasting permission to cast is part of it (`PermissionRules`).
/// A cast made as the ability resolves ("You may cast that card without
/// paying its mana cost. If you cast a creature spell this way, …") has
/// happened by the "if", which stays one.
fn permission_rules(v: &mut Vec<Effect>) {
    fn lasting(e: &Effect, during: bool) -> bool {
        match e {
            Effect::Cast { dur, .. } => during || *dur != Duration::Permanent,
            Effect::May { then, .. } => then.iter().any(|e| lasting(e, during)),
            Effect::During { then, .. } => then.iter().any(|e| lasting(e, true)),
            _ => false,
        }
    }
    let mut i = 1;
    while i < v.len() {
        let rule = matches!(
            &v[i],
            Effect::If { cond: Condition::ThisWay(e), .. }
                if matches!(&**e, Event::Casts { who: Player::You, .. })
        );
        if rule && lasting(&v[i - 1], false) {
            let Effect::If {
                cond: Condition::ThisWay(e),
                then,
                ..
            } = v.remove(i)
            else {
                unreachable!("matched above");
            };
            let Event::Casts { what, .. } = *e else {
                unreachable!("matched above");
            };
            let permission = Box::new(v[i - 1].clone());
            v[i - 1] = Effect::PermissionRules {
                permission,
                spell: what,
                rules: then,
            };
        } else {
            i += 1;
        }
    }
}

/// Aberrant Return: "Put one, two, or three target creature cards from
/// graveyards onto the battlefield under your control. Each of them enters
/// with an additional -1/-1 counter on it": the counters are a replacement
/// on the move's entering (CR 614.1c), as "return it to the battlefield
/// with a -1/-1 counter on it" is (`EntersWith`), not counters put on after
/// it entered. Only where the sentence after says it of the moved objects
/// and nothing else; "If a Hero enters this way, it enters with …" adds the
/// counters to some of them only, and stays as said.
fn enters_with_after(v: &mut Vec<Effect>) {
    let mut i = 1;
    while i < v.len() {
        let moved = matches!(
            &v[i - 1],
            Effect::Move {
                to: Zone::Battlefield,
                ..
            }
        );
        let counters = matches!(
            &v[i],
            Effect::EntersWithCounters { what, .. } if *what == antecedent()
        );
        if moved && counters {
            let Effect::EntersWithCounters { n, kind, .. } = v.remove(i) else {
                unreachable!("matched above");
            };
            let effect = Box::new(v[i - 1].clone());
            v[i - 1] = Effect::EntersWith { effect, n, kind };
        } else {
            i += 1;
        }
    }
}

/// Ouphe Vandals: "Counter target activated ability from an artifact source
/// and destroy that artifact if it's on the battlefield". "That artifact"
/// is the ability's source (CR 113.7), named by the ability's "from an
/// artifact source", and "it" is that artifact: the ruling has the ability
/// target the ability on the stack, not the artifact. Both read as bare
/// references back, whose nearest object is the ability.
fn source_of_ability(v: &mut [Effect]) {
    let source = |e: &Effect| -> Option<Vec<Adj>> {
        let (Effect::Counter { what, .. } | Effect::Copy { what, .. }) = e else {
            return None;
        };
        what.filter.posts.iter().find_map(|q| match q {
            Post::FromSource(g) => Some(g.clone()),
            _ => None,
        })
    };
    let Some(k) = v.iter().position(|e| source(e).is_some()) else {
        return;
    };
    let types = source(&v[k]).expect("found above");
    let ability = Objects {
        quant: Quant::Unresolved(Hint::Antecedent),
        filter: Filter {
            kind: Some(Noun::Ability),
            ..Filter::default()
        },
    };
    let of = |filter: Filter| Objects {
        quant: Quant::SourceOf(Box::new(ability.clone())),
        filter,
    };
    for e in v[k + 1..].iter_mut() {
        let Effect::If { cond, then, .. } = e else {
            continue;
        };
        let [Effect::Destroy { what, .. }] = &mut then[..] else {
            continue;
        };
        let named = what.quant == Quant::Unresolved(Hint::Antecedent)
            && what.filter
                == Filter {
                    alts: vec![types.clone()],
                    ..Filter::default()
                };
        if !named {
            continue;
        }
        *what = of(what.filter.clone());
        if let Condition::In { what: it, .. } = cond {
            if *it == antecedent() {
                *it = of(Filter::default());
            }
        }
    }
}

/// The last effect, in the branch it ends with, when it creates a token
/// not yet said to attack.
fn last_created(e: &mut [Effect]) -> Option<&mut Effect> {
    match e.last_mut()? {
        c @ (Effect::Create { .. } | Effect::CreateNamed { .. } | Effect::CreateCopy { .. }) => {
            let fresh = match &*c {
                Effect::Create { token, .. } | Effect::CreateNamed { token, .. } => {
                    token.attacking.is_none()
                }
                Effect::CreateCopy { attacking, .. } => attacking.is_none(),
                _ => false,
            };
            fresh.then_some(c)
        }
        c @ Effect::Meld {
            tapped_and_attacking: false,
            ..
        } => Some(c),
        Effect::May { then, .. } | Effect::IfYouDo(then) | Effect::If { then, .. } => {
            last_created(then)
        }
        _ => None,
    }
}

/// The last effect when it puts a card onto the battlefield untapped and
/// says nothing of attacking, inside an option or a branch as
/// `last_created` looks.
fn last_put(e: &mut [Effect]) -> Option<&mut Effect> {
    match e.last_mut()? {
        m @ Effect::Move {
            to: Zone::Battlefield,
            tapped: false,
            ..
        } => Some(m),
        Effect::May { then, .. } | Effect::IfYouDo(then) | Effect::If { then, .. } => {
            last_put(then)
        }
        _ => None,
    }
}

/// "then do the same for Aura cards" after "Put all non-Aura permanent
/// cards revealed this way onto the battlefield": the same move of all the
/// cards the new words describe, from where the first came from. Only a
/// move of all cards, and only cards as the new kind ([do-the-same-for]).
fn do_the_same_for(e: &Effect, f: Filter) -> Option<Effect> {
    let Effect::Move { what, .. } = e else {
        return None;
    };
    if what.quant != Quant::All
        || !matches!(what.filter.kind, Some(Noun::Card | Noun::PermanentCard))
        || f.kind != Some(Noun::Card)
        || !f.posts.is_empty()
        || f.or.is_some()
    {
        return None;
    }
    let mut again = e.clone();
    if let Effect::Move { what, .. } = &mut again {
        what.filter.alts = f.alts;
        what.filter.kind = f.kind;
    }
    Some(again)
}

/// "You may put a creature card and/or a land card from among them into
/// your hand" (Kiora, Master of the Depths): up to one of each kind, each
/// moved by the verb said once, so one move per object, as "destroy target
/// artifact and target enchantment" is one destroy per object; the zone
/// said after the last object holds of each ([put-one-of-each]).
fn put_either(p: &mut P) -> Option<Vec<Effect>> {
    p.word("put")?;
    let mut firsts = vec![objects(p)?];
    while let Some(o) = p.attempt(|p| {
        p.tok(&Tok::Comma)?;
        if p.at("and/or") {
            return None;
        }
        objects(p)
    }) {
        firsts.push(o);
    }
    if firsts.len() > 1 {
        p.tok(&Tok::Comma)?;
    }
    p.word("and/or")?;
    let last = put_rest(p)?;
    let Effect::Move { what, .. } = &last else {
        return None;
    };
    let one = |o: &Objects| {
        o.quant == Quant::One && o.filter.kind == Some(Noun::Card) && o.filter.or.is_none()
    };
    if !one(what) || !firsts.iter().all(|o| one(o) && o.filter.posts.is_empty()) {
        return None;
    }
    let posts = what.filter.posts.clone();
    let moves: Vec<Effect> = firsts
        .into_iter()
        .chain(std::iter::once(what.clone()))
        .map(|mut o| {
            o.quant = Quant::UpTo(Amount::N(1));
            o.filter.posts.clone_from(&posts);
            let mut e = last.clone();
            if let Effect::Move { what, .. } = &mut e {
                *what = o;
            }
            e
        })
        .collect();
    Some(moves)
}

/// "You may cast up to one target instant card and/or up to one target
/// sorcery card from your graveyard each with mana value X or less without
/// paying their mana costs" (Finale of Promise): two targets, each cast or
/// not on its own ("you cast the target instant card and/or the target
/// sorcery card in either order", its ruling), so two options, and the
/// zone and mana value said once after the second hold of both
/// ([cast-either-target]).
fn may_cast_either(p: &mut P) -> Option<Vec<Effect>> {
    p.words("you may cast")?;
    let up_to_one = |o: &Objects| {
        matches!(
            o.quant,
            Quant::Target {
                n: Amount::N(1),
                up_to: true
            }
        )
    };
    let mut a = objects(p)?;
    if !up_to_one(&a) || !a.filter.posts.is_empty() {
        return None;
    }
    p.word("and/or")?;
    let b = objects(p)?;
    if !up_to_one(&b) {
        return None;
    }
    p.words("without paying their mana costs")?;
    a.filter.posts = b.filter.posts.clone();
    let cast = |what| Effect::May {
        who: Player::You,
        then: vec![Effect::Cast {
            verb: CastVerb::Cast,
            what,
            payment: Payment::Free,
            dur: Duration::Permanent,
        }],
    };
    Some(vec![cast(a), cast(b)])
}

/// The token the last effect creates, in the branch it ends with.
fn last_token(e: &mut [Effect]) -> Option<&mut Token> {
    match e.last_mut()? {
        Effect::Create { token, .. }
        | Effect::CreateNamed { token, .. }
        | Effect::CreateAttached { token, .. } => Some(token),
        Effect::May { then, .. }
        | Effect::IfYouDo(then)
        | Effect::If { then, .. }
        | Effect::With { then, .. } => last_token(then),
        _ => None,
    }
}

/// "Exile up to one target artifact you control and up to one target
/// creature you control. Then return them", Rohgahh's "tap ~ and all
/// creatures named Kobolds of Kher Keep, then an opponent gains control of
/// them": after a verb said once for two or more objects, the references
/// back that open the next clause are all of them ([listed-objects]).
/// "Search your library for a Forest card and a Plains card, put them onto
/// the battlefield tapped" (Krosan Verge), "… reveal them, put them into
/// your hand": "them" is both cards searched for, through any reveal or
/// move of them since ([search-and-or]). Whether it marked one.
fn searched_both(before: &[Effect], after: &mut [Effect]) -> bool {
    let of_them = |e: &Effect| {
        matches!(e, Effect::Reveal { what, .. } | Effect::Move { what, .. }
            if what.quant == Quant::Unresolved(Hint::Listed))
    };
    if !matches!(
        before.iter().rev().find(|e| !of_them(e)),
        Some(Effect::Search { and, .. }) if !and.is_empty()
    ) {
        return false;
    }
    let Some(first) = after.first_mut() else {
        return false;
    };
    let said = format!("{first:?}");
    first.walk(&mut Them { done: false });
    let marked = format!("{first:?}") != said;
    // "… for an Island card, a Swamp card, and a Mountain card. Reveal those
    // cards, put them into your hand" (Gem of Becoming): the sentence after
    // the search is joined before this pass marks its first clause, so a
    // "them" that follows clauses all of the listed cards is those cards
    // too ([search-list]).
    if marked {
        for k in 1..after.len() {
            if !after[..k].iter().all(of_them) {
                break;
            }
            after[k].walk(&mut Them { done: false });
        }
    }
    marked
}

struct Them {
    done: bool,
}

impl Visitor for Them {
    fn enter(&mut self, o: &mut Objects) -> bool {
        if self.done {
            return false;
        }
        match o.quant {
            Quant::Unresolved(Hint::Antecedent) => o.quant = Quant::Unresolved(Hint::Listed),
            // "one of those cards".
            _ => {
                self.done = true;
                for p in &mut o.filter.posts {
                    if let Post::FromAmong(x) = p {
                        if x.quant == Quant::Unresolved(Hint::Antecedent) {
                            x.quant = Quant::Unresolved(Hint::Listed);
                        }
                    }
                }
            }
        }
        false
    }
}

fn listed(before: &[Effect], after: &mut [Effect]) {
    let verb = |e: &Effect| match e {
        Effect::Destroy { .. } => Some(0),
        Effect::Exile(_) => Some(1),
        Effect::Tap(_) => Some(2),
        Effect::Untap(_) => Some(3),
        _ => None,
    };
    // "When this creature dies, exile it. If you do, exile the top card of
    // your library. Until the end of your next turn, you may play one of
    // those cards" (Flameskull): the card the option exiled and the one its
    // branch exiled.
    let branched = match before {
        [.., a, Effect::IfYouDo(then)] => {
            verb(a).is_some() && then.len() == 1 && verb(&then[0]) == verb(a)
        }
        _ => false,
    };
    if searched_both(before, after) {
        return;
    }
    let Some(last) = before.last().and_then(verb) else {
        if branched {
            if let Some(first) = after.first_mut() {
                first.walk(&mut Them { done: false });
            }
        }
        return;
    };
    if before
        .iter()
        .rev()
        .take_while(|e| verb(e) == Some(last))
        .count()
        < 2
    {
        return;
    }
    let Some(first) = after.first_mut() else {
        return;
    };
    first.walk(&mut Them { done: false });
}

/// "When the creature an opponent controls dies this turn, if you control
/// your commander, you become the monarch": the "if" right after a delayed
/// trigger's condition is an intervening "if" (CR 603.4), as a printed
/// trigger's is.
fn intervening(p: &mut P, event: Event) -> Event {
    match p.attempt(|p| {
        p.word("if")?;
        let cond = condition(p)?;
        p.tok(&Tok::Comma)?;
        Some(cond)
    }) {
        Some(cond) => Event::InterveningIf {
            event: Box::new(event),
            cond: Box::new(cond),
        },
        None => event,
    }
}

/// "unless it's colorless or it's only the color its controller chose":
/// what each object must not be, as a post of the objects.
fn unless_each(p: &mut P) -> Option<Post> {
    p.word("unless")?;
    let mut v = vec![];
    loop {
        p.word("it's")?;
        let q = alt!(p;
            |p| {
                p.words("only the color its controller chose")?;
                Some(Post::OnlyColorChosenBy(Player::ControllerOf(Box::new(Objects {
                    quant: Quant::Itself,
                    filter: Filter::default(),
                }))))
            },
            |p| {
                let a = p.peek_word().and_then(color_word)?;
                p.bump();
                Some(Post::ThatIs(Filter { alts: vec![vec![Adj::Color(a)]], ..Filter::default() }))
            },
        )?;
        v.push(q);
        if p.attempt(|p| p.word("or")).is_none() {
            break;
        }
    }
    // A lone "unless it's colorless" is still read as a condition.
    if v.len() < 2 || !matches!(p.peek(), Some(Tok::Period) | None) {
        return None;
    }
    Some(Post::Not(Box::new(Post::Either(v))))
}

/// Undoes `BeforeEach`, to ask of a trailing "for each"'s clause what
/// `refers_back` asks of any other.
struct UnBeforeEach;

impl Visitor for UnBeforeEach {
    fn enter(&mut self, o: &mut Objects) -> bool {
        if o.quant == Quant::Unresolved(Hint::BeforeEach) {
            o.quant = Quant::Unresolved(Hint::Antecedent);
        }
        true
    }
}

/// "For each creature you control, you may search your library for a
/// creature card with the same name as that creature" (Doubling Chant): one
/// search, for a card named as each of them, not a search per creature
/// (Clarion Ultimatum's ruling: "You make just one search"). The loop's body
/// becomes that search alone, its `what` `Quant::OneNamedAsEach(each)`
/// ([search-by-names]).
fn search_by_names(each: &Objects, then: &mut [Effect]) -> bool {
    let search = match then {
        [Effect::May { then: inner, .. }] => match &mut inner[..] {
            [s @ Effect::Search { .. }] => s,
            _ => return false,
        },
        [s @ Effect::Search { .. }] => s,
        _ => return false,
    };
    let Effect::Search { what, and, .. } = search else {
        return false;
    };
    let named =
        |p: &Post| matches!(p, Post::SameNameAs(x) if matches!(x.quant, Quant::Unresolved(_)));
    if !and.is_empty()
        || what.quant != Quant::One
        || what.filter.posts.iter().filter(|p| named(p)).count() != 1
    {
        return false;
    }
    what.filter.posts.retain(|p| !named(p));
    what.quant = Quant::OneNamedAsEach(Box::new(each.clone()));
    true
}

/// [same-way]: after "Each player chooses a number of lands they control
/// equal to the number of lands controlled by the player who controls the
/// fewest, then sacrifices the rest", "Players sacrifice creatures and
/// discard cards the same way" (Balance, Restore Balance) or "Each player
/// discards cards the same way" (Balancing Act): the same choice of each
/// kind named, by the fewest any player has of that kind, then the
/// sacrifice or discard of the rest.
fn repeat_process_for(p: &mut P, v: &[Effect]) -> Option<Vec<Effect>> {
    let process = v.to_vec();
    if process.is_empty() || process.iter().any(|e| matches!(e, Effect::Process(_))) {
        return None;
    }
    p.attempt(|p| p.word("then"));
    p.words("repeat this process for")?;
    let mut again = vec![];
    loop {
        let o = objects(p)?;
        if o.quant != Quant::One || !o.filter.posts.is_empty() || o.filter.kind.is_some() {
            return None;
        }
        again.extend(crate::ast::process_for(&process, &o.filter.alts)?);
        if p.attempt(|p| p.word("and")).is_none() {
            break;
        }
    }
    p.end_sentence()?;
    Some(again)
}

fn same_way(p: &mut P, v: &[Effect]) -> Option<Vec<Effect>> {
    let [.., Effect::Performed { by, effect: chose }, Effect::Sacrifice { who, what: rest }] = v
    else {
        return None;
    };
    let Effect::Choose(Choice::Objects(chosen)) = &**chose else {
        return None;
    };
    if !matches!(chosen.quant, Quant::N(Amount::FewestOfAnyPlayer(_))) {
        return None;
    }
    p.one_of(&["players", "each player"])?;
    let mut kinds = vec![];
    loop {
        let sacrifice = matches!(
            p.one_of(&["sacrifice", "sacrifices", "discard", "discards"])?,
            "sacrifice" | "sacrifices"
        );
        let filter = match (sacrifice, p.one_of(&["creatures", "cards"])?) {
            (true, "creatures") => Filter {
                alts: vec![vec![Adj::Type("creature".into())]],
                posts: vec![Post::Controller(Player::That)],
                ..Filter::default()
            },
            (false, "cards") => Filter {
                kind: Some(Noun::Card),
                posts: vec![Post::In(Zone::Hand(Player::That))],
                ..Filter::default()
            },
            _ => return None,
        };
        kinds.push((sacrifice, filter));
        if p.attempt(|p| p.word("and")).is_none() {
            break;
        }
    }
    p.words("the same way")?;
    p.end_sentence()?;
    Some(
        kinds
            .into_iter()
            .flat_map(|(sacrifice, filter)| {
                let fewest = Objects {
                    quant: Quant::Plural,
                    filter: filter.clone(),
                };
                let these = Objects {
                    quant: Quant::N(Amount::FewestOfAnyPlayer(Box::new(fewest))),
                    filter,
                };
                let (who, what) = (who.clone(), rest.clone());
                [
                    Effect::Performed {
                        by: by.clone(),
                        effect: Box::new(Effect::Choose(Choice::Objects(these))),
                    },
                    if sacrifice {
                        Effect::Sacrifice { who, what }
                    } else {
                        Effect::Discard { who, what }
                    },
                ]
            })
            .collect(),
    )
}
