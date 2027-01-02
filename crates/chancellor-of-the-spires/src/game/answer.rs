//! Taking one answer: `Game::step` checks an `Answer` against the
//! decision it answers and runs the game on from it.

use super::*;

impl Game {
    /// Answer the decision and run on to the next one. An answer that isn't
    /// legal leaves the game as it was, as does one that runs into what
    /// the game can't know (`halted`), refused.
    pub fn step(&mut self, answer: Answer) -> Result<Decision, Rejected> {
        if let Some(refused) = self
            .uncounted_graveyard()
            .or_else(|| self.refused_in_graveyard())
        {
            return Err(refused);
        }
        self.unknowable.take();
        let before = self.clone();
        self.milled_now.clear();
        let next = self.answer(answer);
        if let Some(halted) = self
            .halted
            .take()
            .or_else(|| self.unknowable.take())
            .or_else(|| self.quoted_text_changed())
        {
            *self = before;
            return Err(halted);
        }
        self.presume();
        next
    }

    /// A permanent given a quoted ability until end of turn whose text has
    /// changed since (CR 707.2): the ability is carried by its place in
    /// the text it was given against, which every reader of the
    /// permanent's abilities would read against the new text, so the
    /// answer that changed it is refused, and anything read in it undone.
    fn quoted_text_changed(&self) -> Option<Rejected> {
        let (o, _) = self.quoted_on.iter().find(|(o, p)| {
            self.permanents
                .get(*o)
                .is_some_and(|q| self.printed_up(q.card) != **p)
        })?;
        let card = self.permanents[o].card;
        Some(Rejected::Refused {
            card: self.face_name(card).unwrap_or("a permanent").to_string(),
            refusal: Unrunnable::new(
                "a quoted ability granted to a permanent whose text changed",
                "would read the quoted ability it was granted until end of turn against text it no longer has (CR 707.2, 613.1f)",
            ),
        })
    }

    pub(super) fn answer(&mut self, answer: Answer) -> Result<Decision, Rejected> {
        match (self.waiting.clone(), &answer) {
            (Waiting::OpeningHand { player }, Answer::Begin(cards)) => {
                let distinct: BTreeSet<&CardId> = cards.iter().collect();
                if distinct.len() != cards.len()
                    || !cards
                        .iter()
                        .all(|c| self.opening(*c).is_some() && self.player(player).hand.contains(c))
                {
                    return Err(Rejected::Illegal(answer));
                }
                for c in cards {
                    match self.opening(*c).cloned() {
                        Some(Opening::Begins) => {
                            self.players[player.0 as usize].hand.keep(|x| x != c);
                            self.arrive(*c, player, false);
                        }
                        // CR 103.6b, 603.7: revealed, it stays in the hand,
                        // and the first upkeep, of turn 1, is of a later
                        // turn than this.
                        Some(Opening::Reveals(program)) => self.delayed.push_back(Delayed {
                            source: *c,
                            controller: player,
                            waits: Waits::Step {
                                step: TurnStep::Upkeep,
                                created: self.turn,
                                next: false,
                            },
                            program,
                            objects: OrdMap::new(),
                            found: OrdMap::new(),
                            exiled: OrdMap::new(),
                            object: None,
                            fired: false,
                        }),
                        None => unreachable!("checked above"),
                    }
                }
                self.opening_hand_from(player.0 as usize + 1);
            }
            // CR 103.5b: the hand exiled for the rest of the game and as
            // many drawn, then the same player declares (the card's
            // rulings: it doesn't stop a mulligan, nor a mulligan it).
            (Waiting::Mulligan { player, taking }, Answer::Powder(card))
                if self.powders(player).contains(card) =>
            {
                let hand = self.player(player).hand.clone();
                if hand.iter().any(|c| self.card(*c).is_none()) {
                    // Exiled face up, a hidden card is one everyone saw and
                    // the game didn't (CR 406.3).
                    self.halted = Some(Rejected::Refused {
                        card: self.face_name(*card).unwrap_or("a card").to_string(),
                        refusal: Unrunnable::new(
                            "AnyTimeCouldMulligan with a hidden card",
                            "exiles a hand holding a card no one has named",
                        ),
                    });
                } else {
                    self.players[player.0 as usize].hand = Vector::new();
                    for c in &hand {
                        self.put_in_exile(*c);
                    }
                    for _ in 0..hand.len() {
                        self.draw(player);
                    }
                }
                self.waiting = Waiting::Mulligan { player, taking };
            }
            (Waiting::Mulligan { player, mut taking }, Answer::Mulligan(take)) => {
                if *take {
                    taking.push(player);
                } else {
                    self.players[player.0 as usize].kept = true;
                }
                self.declare_from(player.0 as usize + 1, taking);
            }
            (
                Waiting::Bottom {
                    player,
                    count,
                    then,
                },
                Answer::Bottom(cards),
            ) if self.chosen_from_hand(player, count, cards) => {
                let p = &mut self.players[player.0 as usize];
                p.hand.keep(|c| !cards.contains(c));
                p.library.extend(cards.iter().copied());
                self.bottom_next(then);
            }
            (Waiting::Priority { player, passes }, Answer::Act(action))
                if self.actions(player).contains(action) =>
            {
                self.act(player, passes, *action)?
            }
            (
                Waiting::Paying {
                    player,
                    spell,
                    owed,
                    paying,
                },
                Answer::Pay(pay),
            ) if self
                .payments_toward(player, spell, paying, &owed)
                .contains(pay) =>
            {
                match (self.pay_life(player, *pay), paying) {
                    (Payment::Mana(a), _) => self.activate(player, a),
                    // CR 602.2b: an ability activated, its activator gets
                    // priority again (CR 117.3c).
                    (Payment::Spend(spent), Paying::Ability) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.tap_for_ability(player, spell);
                    }
                    // CR 702.37e, 116.3: turned face up without the stack, and
                    // its controller gets priority again.
                    (Payment::Spend(spent), Paying::FaceUp(id)) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.before_cast = None;
                        self.turn_face_up(id);
                        self.give_priority(player, 0);
                    }
                    // CR 702.62a, 116.3: exiled with its time counters
                    // without the stack, and its owner gets priority again.
                    (Payment::Spend(spent), Paying::Suspend) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.before_cast = None;
                        let counters = self
                            .runs_of(spell)
                            .suspend
                            .as_ref()
                            .expect("only a card with suspend is offered")
                            .counters;
                        self.players[player.0 as usize].hand.keep(|c| *c != spell);
                        self.put_in_exile(spell);
                        self.suspended.insert(spell, counters);
                        self.give_priority(player, 0);
                    }
                    // CR 702.170a–b, 116.3: exiled as a plotted card without
                    // the stack, and its owner gets priority again.
                    (Payment::Spend(spent), Paying::Plot) => {
                        self.spend_toward(player, spell, paying, spent);
                        self.before_cast = None;
                        self.players[player.0 as usize].hand.keep(|c| *c != spell);
                        self.put_in_exile(spell);
                        self.plotted.insert(spell, self.turn);
                        self.give_priority(player, 0);
                    }
                    // CR 116.2g, 116.3: into its owner's hand without the
                    // stack, no longer outside the game (CR 702.139c), and
                    // they get priority again.
                    (Payment::Spend(spent), Paying::Companion) => {
                        self.spend_toward(player, spell, paying, spent);
                        let owner = &mut self.players[player.0 as usize];
                        owner.companion = None;
                        owner.hand.push_back(spell);
                        self.before_cast = None;
                        self.give_priority(player, 0);
                    }
                    (Payment::Spend(spent), Paying::Spell { from_command, .. }) => {
                        self.mana_spent
                            .get_mut(&spell)
                            .expect("a spell is on the stack as it is paid for (CR 601.2a)")
                            .mana
                            .add_all(&spent);
                        self.spend_toward(player, spell, paying, spent);
                        if from_command {
                            *self.commander_casts.entry(spell).or_insert(0) += 1;
                        }
                        // CR 702.180b, 601.2h: harmonize's creature, tapped
                        // as the total cost is paid. No mana ability that
                        // taps it is offered (`payments_toward`).
                        if let Some(o) = self.harmonized.get(&spell).copied() {
                            if !self.harmonizers(player).contains(&o) {
                                let card = self.face_name(spell).unwrap_or("a spell").to_string();
                                self.halted.get_or_insert(Rejected::Refused {
                                    card,
                                    refusal: Unrunnable::new(
                                        "a harmonize creature tapped before its cost",
                                        "the creature chosen for a harmonize cost was tapped or \
                                         left before the cost was paid, which the game can't \
                                         reverse yet (CR 601.2h)",
                                    ),
                                });
                            } else {
                                self.tap(o);
                            }
                        }
                        // CR 601.2h: the rest of its total cost, paid with the
                        // mana in any order.
                        let tapping = self.spell_taps(spell);
                        if tapping.is_ok() {
                            self.lose_life(player, self.other_costs(spell).life);
                        }
                        match tapping {
                            Err(()) => {
                                let card = self.face_name(spell).unwrap_or("a spell").to_string();
                                self.halted.get_or_insert(Rejected::Refused {
                                    card,
                                    refusal: Unrunnable::new(
                                        "a teamwork beside another cost that taps",
                                        "the game can't pay teamwork's tapping beside another \
                                         tapping cost yet",
                                    ),
                                });
                            }
                            Ok(Some((need, filter)))
                                if self.tap_short(player, spell, need, &filter) => {}
                            Ok(Some((need, filter))) => {
                                self.waiting = Waiting::TapForCost {
                                    player,
                                    spell,
                                    need,
                                    filter,
                                    then: AfterTap::Spell,
                                }
                            }
                            Ok(None) => self.sacrifice_or_rest(player, spell),
                        }
                    }
                    (Payment::Cancel, _) => {
                        let before = self.before_cast.take().expect("a cast to cancel");
                        *self = *before;
                    }
                    // CR 702.51a, 601.2h: the creature tapped pays its
                    // symbol, and the rest is still owed.
                    (Payment::Convoke(o, pays), Paying::Spell { from_command, .. }) => {
                        let colors = self.characteristics()[&o].colors.clone();
                        let (_, left) = owed
                            .convoked(&colors)
                            .into_iter()
                            .find(|(c, _)| *c == pays)
                            .expect("offered");
                        self.tap(o);
                        self.waiting = Waiting::Paying {
                            player,
                            spell,
                            owed: left,
                            paying: Paying::Spell {
                                from_command,
                                convoking: true,
                            },
                        };
                    }
                    (Payment::Convoke(..), _) => unreachable!("convoke pays only a spell"),
                    (Payment::SpendPayingLife(..), _) => unreachable!("its life paid"),
                }
            }
            (
                Waiting::Discard {
                    player,
                    count,
                    then,
                    ..
                },
                Answer::Discard(cards),
            ) if self.can_discard(player, count, cards) => {
                self.discard(player, cards);
                match then {
                    // Bound for "discarded this way".
                    Some((mut at, into)) => {
                        at.found.insert(into, cards.clone());
                        self.follow(at)
                    }
                    // The excess is gone, so beginning cleanup again
                    // discards nothing and runs the rest of it (CR
                    // 514.2–514.3).
                    None => self.run_from(Step::Cleanup),
                }
            }
            (
                Waiting::Targets {
                    player,
                    card,
                    slots,
                    choosing,
                },
                Answer::Targets(chosen),
            ) => {
                let (controller, object) = match &choosing {
                    Choosing::Spell { .. } => (player, None),
                    Choosing::Ability { object, .. } => (player, *object),
                    Choosing::Trigger { pending, .. } => (pending.controller, pending.object),
                };
                let source = self.source_chars(card, object);
                let legal = chosen.len() == slots.len()
                    && self.coheres(&slots, chosen)
                    && slots.iter().zip(chosen).all(|(s, t)| {
                        self.legal_targets(
                            s,
                            controller,
                            source.as_ref(),
                            object,
                            self.choosing_x(&choosing),
                        )
                        .contains(t)
                    });
                if !legal {
                    return Err(Rejected::Illegal(answer));
                }
                match choosing {
                    Choosing::Ability { cards, owed, .. } => {
                        if let Some(StackObject::Ability {
                            targets, source, ..
                        }) = self.stack.back_mut()
                        {
                            *targets = chosen.clone();
                            let spell = *source;
                            self.pay_ability(player, spell, cards, owed);
                        }
                    }
                    Choosing::Spell { base, from_command } => {
                        if let Some(StackObject::Spell { targets, .. }) = self.stack.back_mut() {
                            *targets = chosen.clone();
                        }
                        let spell = match self.stack.back() {
                            Some(StackObject::Spell { card, .. }) => *card,
                            _ => unreachable!("the spell is on top"),
                        };
                        // CR 601.2f: its total cost, now its targets are
                        // chosen. It is reckoned before the division (CR
                        // 601.2d) only because no cost change here reads
                        // one, so the order can't show.
                        let owed = self.total_cost(player, spell, base);
                        // CR 601.2d: the division announced, then the
                        // cost determined and paid (CR 601.2f–h); one
                        // target takes it all, no choice.
                        let divides = self.divides(spell);
                        match divides {
                            Some((slots, n)) if self.divided_among(&slots).len() > 1 => {
                                self.waiting = Waiting::Divide {
                                    player,
                                    card: spell,
                                    slots,
                                    n,
                                    owed,
                                    from_command,
                                };
                            }
                            _ => {
                                if let Some((slots, n)) = divides {
                                    self.divide(spell, &slots, &[n]);
                                }
                                self.waiting = Waiting::Paying {
                                    player,
                                    spell,
                                    owed,
                                    paying: Paying::Spell {
                                        from_command,
                                        convoking: false,
                                    },
                                };
                            }
                        }
                    }
                    Choosing::Trigger { pending, then } => {
                        self.push_trigger(pending, chosen.clone());
                        self.give_priority(then, 0);
                    }
                }
            }
            (Waiting::Order { pending, then, .. }, Answer::Order(order)) => {
                let mut sorted = order.clone();
                sorted.sort_unstable();
                if sorted != (0..pending.len()).collect::<Vec<_>>() {
                    return Err(Rejected::Illegal(answer));
                }
                // Back in front of the others, in the order chosen, to be
                // put on the stack one by one.
                for k in order.iter().rev() {
                    self.pending.push_front(Pending {
                        ordered: true,
                        ..pending[*k]
                    });
                }
                self.give_priority(then, 0);
            }
            (
                Waiting::ChooseFromHand {
                    whose,
                    then,
                    mut resume,
                    ..
                },
                Answer::Pick(pick),
            ) => {
                let Decision::ChooseFromHand {
                    legal, unsure, may, ..
                } = self.decision()
                else {
                    unreachable!("waiting on a choice from a hand")
                };
                // A card the engine can't read, exiled: one the caller
                // knows matched, as the replay knows from the log's list
                // of the rest of the revealed hand (CR 701.20a).
                let hidden = |c: &CardId| {
                    matches!(
                        then,
                        lower::HandChoice::Exile(_) | lower::HandChoice::ExileUntilLeaves
                    ) && self.player(whose).hand.contains(c)
                        && self.known(*c).and_then(|k| k.printed.as_ref()).is_none()
                };
                match pick {
                    Some(c) if legal.contains(c) || hidden(c) => match then {
                        lower::HandChoice::Discard => self.discard(whose, &[*c]),
                        // CR 701.13a, 400.7: from the hand to exile, the
                        // card in exile the one "that card" names.
                        lower::HandChoice::Exile(into) => {
                            self.players[whose.0 as usize].hand.keep(|h| h != c);
                            self.put_in_exile(*c);
                            resume.found.insert(into, vec![*c]);
                        }
                        // CR 610.3, 610.3b: exiled until the ability's
                        // source leaves, and not at all if it has left
                        // since the ability triggered.
                        lower::HandChoice::ExileUntilLeaves => {
                            let Some(source) = resume.object else {
                                return Err(Rejected::Refused {
                                    card: self
                                        .face_name(resume.what.card())
                                        .unwrap_or("an ability")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "ExileUntilLeaves from a hand with no source",
                                        "exiles a card until its source leaves the \
                                         battlefield, and the instruction has no source there",
                                    ),
                                });
                            };
                            if self.permanents.contains_key(&source) {
                                self.players[whose.0 as usize].hand.keep(|h| h != c);
                                self.put_in_exile(*c);
                                self.exiled_with.insert(*c, source);
                                self.exiled_until.insert(*c, (source, ExiledFrom::Hand));
                            }
                        }
                        // Left where it is, for what follows to read.
                        lower::HandChoice::Chosen(into) => {
                            resume.found.insert(into, vec![*c]);
                        }
                    },
                    None if may || (legal.is_empty() && unsure == 0) => {}
                    _ => return Err(Rejected::Illegal(answer)),
                }
                self.follow(resume);
            }
            (Waiting::CastFromHand { player, resume, .. }, Answer::Pick(pick)) => {
                let Decision::CastFromHand { legal, .. } = self.decision() else {
                    unreachable!("waiting on a cast from a hand")
                };
                match pick {
                    None => {
                        self.cast_then = None;
                        self.follow(resume);
                    }
                    // CR 608.2g: cast now, by 601.2a–i, and the
                    // instruction's spell or ability goes on resolving
                    // once it is (`cast_done`). A cast taken back
                    // (`Payment::Cancel`) is back at this choice.
                    Some(c) if legal.contains(c) => {
                        self.cast_then = Some(Box::new(resume));
                        if let Err(r) = self.cast(player, *c, Via::WithoutPaying, Side::Front) {
                            self.cast_then = None;
                            self.halted = Some(r);
                        }
                    }
                    Some(_) => return Err(Rejected::Illegal(answer)),
                }
            }
            (
                Waiting::EachDiscards {
                    mut choosers,
                    random,
                    mut chosen,
                    into,
                    mut resume,
                },
                Answer::Discard(cards),
            ) if self.can_discard(choosers[0].0, choosers[0].1, cards) => {
                let (q, _) = choosers.remove(0);
                chosen.push((q, cards.clone()));
                if choosers.is_empty() {
                    // CR 101.4: all at once, once every player has chosen.
                    let mut all = Vec::new();
                    for (q, cards) in chosen {
                        self.discard(q, &cards);
                        // A madness card the engine refuses stops it here.
                        if self.halted.is_some() {
                            return Ok(self.decision());
                        }
                        all.extend(cards);
                    }
                    resume.found.insert(into, all);
                    self.follow(resume);
                } else {
                    self.waiting = Waiting::EachDiscards {
                        choosers,
                        random,
                        chosen,
                        into,
                        resume,
                    };
                }
            }
            (
                Waiting::ExileFromHand {
                    mut choosers,
                    mut chosen,
                    resume,
                },
                Answer::Pick(Some(c)),
            ) if self.player(choosers[0]).hand.contains(c) => {
                chosen.push(*c);
                choosers.remove(0);
                if choosers.is_empty() {
                    self.exile_from_hands(&resume, chosen);
                    self.follow(resume);
                } else {
                    self.waiting = Waiting::ExileFromHand {
                        choosers,
                        chosen,
                        resume,
                    };
                }
            }
            (
                Waiting::Blight {
                    player, n, resume, ..
                },
                Answer::Blight(chosen),
            ) => {
                if !self.blightable(player).contains(chosen) {
                    return Err(Rejected::Illegal(answer));
                }
                self.put_counters(player, *chosen, Counter::MinusOne, n);
                self.follow(resume);
            }
            // CR 601.2h, 701.68a: the blight its caster chose to pay.
            (Waiting::BlightCost { player, spell, n }, Answer::Blight(chosen)) => {
                if !self.blightable(player).contains(chosen) {
                    return Err(Rejected::Illegal(answer));
                }
                self.put_counters(player, *chosen, Counter::MinusOne, n);
                self.sacrifice_or_cards(player, spell);
            }
            (Waiting::TopOrBottom { object, resume, .. }, Answer::LibraryEnd(end)) => {
                self.leave_battlefield(object, Zone::Library(*end));
                self.follow(resume);
            }
            (
                Waiting::UntapUpTo {
                    n, ref on, resume, ..
                },
                Answer::Untap(chosen),
            ) => {
                let legal = self.untappable(&resume, on);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if distinct.len() != chosen.len()
                    || chosen.len() > n as usize
                    || !chosen.iter().all(|o| legal.contains(o))
                {
                    return Err(Rejected::Illegal(answer));
                }
                for o in chosen {
                    self.untap(*o);
                }
                self.follow(resume);
            }
            (Waiting::Reveal { cards, resume, .. }, Answer::Reveal(named))
                if named.len() == cards.len() =>
            {
                for (c, text) in cards.iter().zip(named.iter()) {
                    if let Some(refused) = self.breaks_presumption(*c, &known(text.clone())) {
                        return Err(refused);
                    }
                }
                for (c, text) in cards.iter().zip(named) {
                    self.cards[c.0 as usize].face = Face::of(text.clone());
                }
                self.follow(resume);
            }
            (
                Waiting::Reveal {
                    blind: true,
                    resume,
                    ..
                },
                Answer::Unsaid,
            ) => self.follow(resume),
            // The names are of the hidden cards revealed, in order from the
            // top, and the revealing stops at the first card the filter
            // matches, as the card's text says: a name after it, or too few
            // before the library is all revealed, is no reveal that happened.
            (
                Waiting::RevealUntil {
                    cards,
                    filter,
                    resume,
                    ..
                },
                Answer::Reveal(named),
            ) => {
                let mut names = named.iter();
                let mut faces = Vec::new();
                let mut short = false;
                for c in cards.iter().copied() {
                    let (name, matched) = match self.known(c) {
                        Some(k) => (k.text.name.clone(), k.found_by(&filter, false)),
                        None => {
                            let Some(text) = names.next() else {
                                short = true;
                                break;
                            };
                            let k = known(text.clone());
                            if let Some(refused) = self.breaks_presumption(c, &k) {
                                return Err(refused);
                            }
                            faces.push((c, text.clone()));
                            (k.text.name.clone(), k.found_by(&filter, false))
                        }
                    };
                    match matched {
                        Ok(false) => {}
                        Ok(true) => break,
                        Err(refusal) => {
                            return Err(Rejected::Refused {
                                card: name,
                                refusal,
                            })
                        }
                    }
                }
                if short || names.next().is_some() {
                    return Err(Rejected::Illegal(answer));
                }
                for (c, text) in faces {
                    self.cards[c.0 as usize].face = Face::of(text);
                }
                self.follow(resume);
            }
            (
                Waiting::SeparatePiles {
                    cards,
                    into,
                    mut resume,
                    ..
                },
                Answer::Piles(first),
            ) => {
                // CR 700.3a: each card in exactly one pile.
                let distinct: BTreeSet<&CardId> = first.iter().collect();
                if distinct.len() != first.len() || !first.iter().all(|c| cards.contains(c)) {
                    return Err(Rejected::Illegal(answer));
                }
                resume.found.insert(into, first.clone());
                self.follow(resume);
            }
            (
                Waiting::ChoosePile {
                    piles,
                    into,
                    mut resume,
                    ..
                },
                Answer::Pile(k),
            ) if *k < 2 => {
                resume.found.insert(into, piles[*k].clone());
                self.follow(resume);
            }
            (
                Waiting::ChooseAmong {
                    cards,
                    n,
                    into,
                    mut resume,
                    ..
                },
                Answer::Choose(chosen),
            ) => {
                let distinct: BTreeSet<&CardId> = chosen.iter().collect();
                if chosen.len() != n
                    || distinct.len() != n
                    || !chosen.iter().all(|c| cards.contains(c))
                {
                    return Err(Rejected::Illegal(answer));
                }
                resume.found.insert(into, chosen.clone());
                self.follow(resume);
            }
            (
                Waiting::ExileOnePerType {
                    cards,
                    into,
                    mut resume,
                    ..
                },
                Answer::Choose(chosen),
            ) => {
                let distinct: BTreeSet<&CardId> = chosen.iter().collect();
                if distinct.len() != chosen.len() || !chosen.iter().all(|c| cards.contains(c)) {
                    return Err(Rejected::Illegal(answer));
                }
                // CR 205.2a: each card's types, as printed, which is how
                // the engine reads a card in a library.
                let types: Vec<BTreeSet<CardType>> = chosen
                    .iter()
                    .map(|c| {
                        self.known(*c)
                            .and_then(|k| k.printed.as_ref())
                            .expect("cards revealed are known, as resolving checked")
                            .types
                            .clone()
                    })
                    .collect();
                if !one_type_each(&types, &BTreeSet::new()) {
                    return Err(Rejected::Illegal(answer));
                }
                for c in chosen {
                    let owner = self.owner(*c);
                    self.players[owner.0 as usize].library.keep(|x| x != c);
                    self.put_in_exile(*c);
                }
                resume.found.insert(into, chosen.clone());
                self.follow(resume);
            }
            (
                Waiting::ChooseMatching {
                    cards,
                    up_to,
                    filter,
                    total_mana_value,
                    enters,
                    reveals,
                    into,
                    hands,
                    hands_up_to,
                    must,
                    mut resume,
                    ..
                },
                Answer::Finds(found),
            ) => {
                if found.len() > up_to as usize {
                    return Err(Rejected::Illegal(answer));
                }
                // Each chosen once, one of the cards, its name known or
                // given now for a hidden one.
                let mut chosen: Vec<(CardId, Option<Face>)> = Vec::new();
                for f in found {
                    let (c, named) = match f {
                        Found::Card(c) if self.known(*c).is_some() => (*c, None),
                        Found::Hidden(c, text) if self.known(*c).is_none() => {
                            (*c, Some(Face::of((**text).clone())))
                        }
                        _ => return Err(Rejected::Illegal(answer)),
                    };
                    if !cards.contains(&c) || chosen.iter().any(|(d, _)| *d == c) {
                        return Err(Rejected::Illegal(answer));
                    }
                    chosen.push((c, named));
                }
                let mut total = 0;
                for (c, named) in &chosen {
                    let face = named
                        .clone()
                        .unwrap_or_else(|| self.cards[c.0 as usize].face.clone());
                    let known = Arc::clone(face.up().expect("checked known"));
                    if let Some(refused) = self.breaks_presumption(*c, &known) {
                        return Err(refused);
                    }
                    match known.found_by(&filter, enters) {
                        Ok(true) => {}
                        Ok(false) => return Err(Rejected::Illegal(answer)),
                        Err(refusal) => {
                            return Err(Rejected::Refused {
                                card: known.text.name.clone(),
                                refusal,
                            })
                        }
                    }
                    // CR 202.3: a card's mana value, from its mana cost.
                    total += known
                        .printed
                        .as_ref()
                        .expect("a card the filter matched has characteristics")
                        .mana_value;
                }
                if total_mana_value.is_some_and(|most| total > most) {
                    return Err(Rejected::Illegal(answer));
                }
                // CR 609.3: as many as it says, if as many match. Fewer
                // chosen is legal only if none left matches, which a
                // hidden card left can't tell.
                if must && chosen.len() < up_to as usize {
                    let mut hidden = false;
                    for c in cards.iter().filter(|c| chosen.iter().all(|(d, _)| d != *c)) {
                        let Some(known) = self.known(*c) else {
                            hidden = true;
                            continue;
                        };
                        match known.found_by(&filter, enters) {
                            Ok(false) => {}
                            Ok(true) => return Err(Rejected::Illegal(answer)),
                            Err(refusal) => {
                                return Err(Rejected::Refused {
                                    card: known.text.name.clone(),
                                    refusal,
                                })
                            }
                        }
                    }
                    if hidden {
                        return Err(Rejected::Refused {
                            card: self
                                .face_name(resume.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a card that must be chosen if one matches, among hidden cards",
                                "chooses fewer cards than it must where a card not chosen is \
                                 hidden, which may have matched",
                            ),
                        });
                    }
                }
                for (c, named) in &chosen {
                    if let Some(named) = named {
                        self.cards[c.0 as usize].face = named.clone();
                    }
                }
                resume
                    .found
                    .entry(into)
                    .or_default()
                    .extend(chosen.into_iter().map(|(c, _)| c));
                match hands.split_first() {
                    Some((q, rest)) => {
                        let hand = self.player(*q).hand.len() as u32;
                        self.waiting = Waiting::ChooseMatching {
                            player: *q,
                            cards: self.player(*q).hand.iter().copied().collect(),
                            up_to: hands_up_to.map_or(hand, |n| n.min(hand)),
                            filter,
                            total_mana_value,
                            enters,
                            reveals,
                            into,
                            hands: rest.to_vec(),
                            hands_up_to,
                            must,
                            resume,
                        }
                    }
                    None => self.follow(resume),
                }
            }
            (
                Waiting::Arrange {
                    cards, top, resume, ..
                },
                Answer::Arrange(order),
            ) => {
                let mut given = order.clone();
                given.sort_unstable();
                let mut looked = cards.clone();
                looked.sort_unstable();
                if given != looked {
                    return Err(Rejected::Illegal(answer));
                }
                self.put_in_library(order, top);
                self.follow(resume);
            }
            (Waiting::May { player, at }, Answer::May(yes)) => {
                let mut at = at;
                // CR 701.63a: endure's "may" is the counters, and its
                // instructions the token made unless they are put.
                if let Some(Effect::Endure { on, n, .. }) = self.instruction_at(&at).cloned() {
                    match self.object(&at, on).filter(|_| *yes) {
                        Some(o) => {
                            let n = self.amount(&at, n);
                            // CR 701.63a: the permanent's controller,
                            // the "may"'s player.
                            self.put_counters(player, o, Counter::PlusOne, n);
                            *at.next.last_mut().expect("a cursor") += 1;
                        }
                        None => at.next.push(0),
                    }
                } else {
                    at.held.insert(super::resolve::may_answer(&at.next), *yes);
                    if *yes {
                        at.next.push(0);
                    } else {
                        *at.next.last_mut().expect("a cursor") += 1;
                    }
                }
                self.follow(at);
            }
            (
                Waiting::PutFromHand {
                    player,
                    tapped,
                    attacking,
                    into,
                    mut resume,
                    ..
                },
                Answer::Pick(pick),
            ) => {
                let Decision::PutFromHand { legal, unsure, .. } = self.decision() else {
                    unreachable!("waiting on a card from a hand")
                };
                // None put is none to name (CR 609.3).
                if let Some(s) = into {
                    resume.found.insert(
                        s,
                        pick.iter().filter(|c| legal.contains(c)).copied().collect(),
                    );
                }
                match pick {
                    Some(c) if legal.contains(c) && attacking => {
                        self.put_attacking(*c, player, tapped, resume);
                    }
                    Some(c) if legal.contains(c) => {
                        self.players[player.0 as usize].hand.keep(|x| x != c);
                        self.enter(*c, player, tapped, Then::Resume(Box::new(resume)));
                    }
                    None if legal.is_empty() && unsure == 0 => self.follow(resume),
                    _ => return Err(Rejected::Illegal(answer)),
                }
            }
            (Waiting::Attackers { player }, Answer::Attack(declared)) => {
                let Decision::Attackers {
                    can,
                    defenders,
                    must,
                    ..
                } = self.decision()
                else {
                    unreachable!("declaring attackers")
                };
                let mut seen = BTreeSet::new();
                if !declared
                    .iter()
                    .all(|(a, d)| can.contains(a) && defenders.contains(d) && seen.insert(*a))
                {
                    return Err(Rejected::Illegal(answer));
                }
                let Some(owed) = self.attack_cost(declared) else {
                    return Err(Rejected::Illegal(answer));
                };
                if !must.iter().all(|m| declared.iter().any(|(a, _)| a == m)) {
                    return Err(Rejected::Illegal(answer));
                }
                if !self.exertable(declared).is_empty() {
                    self.waiting = Waiting::Exert {
                        player,
                        declared: declared.to_vec(),
                        owed,
                    };
                } else {
                    self.pay_attack(player, declared.to_vec(), Vec::new(), owed);
                }
            }
            (
                Waiting::Exert {
                    player,
                    declared,
                    owed,
                },
                Answer::Exert(exerted),
            ) => {
                let can = self.exertable(&declared);
                let mut seen = BTreeSet::new();
                if !exerted.iter().all(|e| can.contains(e) && seen.insert(*e)) {
                    return Err(Rejected::Illegal(answer));
                }
                self.pay_attack(player, declared, exerted.clone(), owed);
            }
            (
                Waiting::PayAttack {
                    player,
                    declared,
                    exerted,
                    owed,
                },
                Answer::Pay(pay),
            ) if self.payments(player, &owed).contains(pay) => match self.pay_life(player, *pay) {
                Payment::Mana(a) => self.activate(player, a),
                Payment::Spend(spent) => {
                    self.players[player.0 as usize].spend(&spent);
                    self.declare_attackers(player, &declared, &exerted);
                }
                Payment::Cancel => self.waiting = Waiting::Attackers { player },
                Payment::SpendPayingLife(..) => unreachable!("its life paid"),
                Payment::Convoke(..) => unreachable!("convoke pays only a spell"),
            },
            (Waiting::Blockers { player, rest }, Answer::Block(declared)) => {
                if !self.legal_blocks(player, declared)? {
                    return Err(Rejected::Illegal(answer));
                }
                let combat = self.combat.get_or_insert_with(Combat::default);
                let mut blocked = Vec::new();
                for (b, a) in declared {
                    combat.blockers.insert(*b, *a);
                    self.battlefield.blocking.insert(*b);
                    if combat.blocked.insert(*a).is_none() {
                        blocked.push(*a);
                    }
                }
                if !declared.is_empty() {
                    self.trigger_on(Event::Blocked {
                        blockers: declared.iter().map(|(b, _)| *b).collect(),
                        blocked,
                    });
                }
                self.declare_blockers(rest);
            }
            (
                Waiting::Assign {
                    source,
                    to,
                    left,
                    mut assigned,
                    first,
                    ..
                },
                Answer::Assign(amounts),
            ) => {
                let Decision::Assign { power, lethal, .. } = self.decision() else {
                    unreachable!("assigning damage")
                };
                let to_player = to.iter().position(|t| matches!(t, Target::Player(_)));
                let blockers_lethal = to
                    .iter()
                    .zip(amounts)
                    .zip(&lethal)
                    .all(|((t, n), l)| matches!(t, Target::Player(_)) || n >= l);
                let legal = amounts.len() == to.len()
                    && amounts.iter().sum::<u32>() == power
                    && to_player.is_none_or(|k| amounts[k] == 0 || blockers_lethal);
                if !legal {
                    return Err(Rejected::Illegal(answer));
                }
                for (t, n) in to.iter().zip(amounts) {
                    if *n > 0 {
                        assigned.push((source, *t, *n));
                    }
                }
                self.assign_from(left, assigned, first);
            }
            (
                Waiting::Scry {
                    player,
                    cards,
                    resume,
                },
                Answer::Scry { top, bottom },
            ) => {
                let mut given: Vec<CardId> = top.iter().chain(bottom).copied().collect();
                given.sort_unstable();
                let mut looked = cards.clone();
                looked.sort_unstable();
                if given != looked {
                    return Err(Rejected::Illegal(answer));
                }
                let library = &mut self.players[player.0 as usize].library;
                library.keep(|c| !cards.contains(c));
                for c in top.iter().rev() {
                    library.push_front(*c);
                }
                library.extend(bottom.iter().copied());
                // CR 701.22d: once the cards are where they go.
                self.trigger_on(Event::Looked(player, lower::Looked::Scried));
                self.follow(resume);
            }
            (
                Waiting::Surveil {
                    player,
                    cards,
                    resume,
                },
                Answer::Surveil { top, graveyard },
            ) => {
                let mut given: Vec<CardId> = top.iter().chain(graveyard).copied().collect();
                given.sort_unstable();
                let mut looked = cards.clone();
                looked.sort_unstable();
                if given != looked {
                    return Err(Rejected::Illegal(answer));
                }
                let library = &mut self.players[player.0 as usize].library;
                library.keep(|c| !cards.contains(c));
                for c in top.iter().rev() {
                    library.push_front(*c);
                }
                // CR 400.3: its owner's graveyard, though only the
                // surveilling player's library was looked at.
                for c in graveyard {
                    let owner = self.owner(*c);
                    self.put_into_graveyard(owner, *c, Left::Library);
                }
                // CR 701.25d: once the cards are where they go.
                self.trigger_on(Event::Looked(player, lower::Looked::Surveilled));
                self.follow(resume);
            }
            (
                Waiting::ReturnCommander {
                    owner,
                    card,
                    then,
                    passes,
                },
                Answer::CommandZone(to_command),
            ) => {
                self.commanders_moved.keep(|c| *c != card);
                if *to_command {
                    let left = self.players[owner.0 as usize].graveyard.take_card(card);
                    self.left_graveyard(owner, left);
                    self.exile.keep(|c| *c != card);
                    self.command.push_back(card);
                }
                self.give_priority(then, passes);
            }
            (
                Waiting::LegendRule {
                    among,
                    then,
                    passes,
                    ..
                },
                Answer::Keep(kept),
            ) if among.contains(kept) => {
                // CR 704.3: the rest go at once, one event.
                let began = self.begin_together();
                for id in among.iter().filter(|id| *id != kept) {
                    self.put_in_graveyard(*id);
                }
                self.end_together(began);
                self.give_priority(then, passes);
            }
            (
                Waiting::RevealOrEnterTapped {
                    player,
                    card,
                    filter,
                    tapped,
                    then,
                },
                Answer::Pick(pick),
            ) => {
                let reveals = match pick {
                    None => false,
                    // CR 701.20b: revealing it moves nothing.
                    Some(c) if self.in_hand_matching(player, &filter).0.contains(c) => true,
                    Some(_) => return Err(Rejected::Illegal(answer)),
                };
                self.place(card, player, tapped || !reveals, then);
            }
            (
                Waiting::DiscardToEnter {
                    player,
                    card,
                    tapped,
                    then,
                    ..
                },
                Answer::Pick(pick),
            ) => {
                let Decision::DiscardToEnter { legal, .. } = self.decision() else {
                    unreachable!("waiting on a discard to enter")
                };
                match pick {
                    Some(c) if legal.contains(c) => {
                        self.discard(player, &[*c]);
                        self.place(card, player, tapped, then);
                    }
                    None => {
                        let owner = self.owner(card);
                        // It never entered, so it is no copy (CR 707.5).
                        self.cards[card.0 as usize].copy = None;
                        self.put_into_graveyard(owner, card, Left::Elsewhere);
                        self.proceed(then);
                    }
                    _ => return Err(Rejected::Illegal(answer)),
                }
            }
            (
                Waiting::AbilityMode {
                    player,
                    card,
                    object,
                    cost,
                },
                Answer::AbilityMode(k),
            ) => {
                if !self.choosable_ability_modes(player, object).contains(k) {
                    return Err(Rejected::Illegal(answer));
                }
                let Some(StackObject::Ability {
                    source,
                    ability,
                    mode,
                    ..
                }) = self.stack.back_mut()
                else {
                    unreachable!("an ability being activated is on top of the stack")
                };
                *mode = Some(*k);
                let (source, ability) = (*source, *ability);
                let Some(def) = self.activated_def(source, ability) else {
                    unreachable!("only an ability that runs is activated")
                };
                let slots = def
                    .mode(*k)
                    .expect("an offered mode is one of its modes")
                    .targets
                    .clone();
                self.ability_announced(player, card, object, cost, slots);
            }
            (Waiting::TriggerMode { pending, then }, Answer::TriggerMode(k)) => {
                if !self.choosable_trigger_modes(&pending).contains(k) {
                    return Err(Rejected::Illegal(answer));
                }
                let TriggerOf::Printed(side, n) = pending.ability else {
                    unreachable!("only a printed trigger waits on its mode")
                };
                // Back in front of the others, to be put on the stack with
                // its mode's targets.
                self.pending.push_front(Pending {
                    ability: TriggerOf::Moded(side, n, *k),
                    ordered: true,
                    ..pending
                });
                self.give_priority(then, 0);
            }
            (
                Waiting::Mode {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Mode(mode),
            ) => {
                if !self.choosable_modes(player, card).contains(mode) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(SpellText::Modes(modes)) = &self.runs_of(card).spell {
                    if let Some((_, Err(refusal))) = modes.iter().find(|(k, _)| k == mode) {
                        return Err(Rejected::Refused {
                            card: self
                                .known(card)
                                .map(|k| k.text.name.clone())
                                .unwrap_or_default(),
                            refusal: refusal.clone(),
                        });
                    }
                }
                if let Some(StackObject::Spell { mode: m, .. }) = self.stack.back_mut() {
                    *m = *mode;
                }
                // CR 702.42a, 601.2f: every mode chosen pays entwine's cost.
                let base = match &self.runs_of(card).entwine {
                    Some((all, cost)) if all == mode => base.plus(cost),
                    _ => base,
                };
                self.harmonize_or_gift(player, card, base, from_command);
            }
            (
                Waiting::AnnounceX {
                    player,
                    card,
                    object,
                    symbols,
                    at_most,
                    slots,
                    cards,
                    owed,
                },
                Answer::X(x),
            ) => {
                let Some(more) = x.checked_mul(symbols) else {
                    return Err(Rejected::Illegal(answer));
                };
                if at_most.is_some_and(|most| *x > most) {
                    return Err(Rejected::Illegal(answer));
                }
                let source = self.source_chars(card, Some(object));
                if !self.x_leaves_targets(&slots, player, source.as_ref(), Some(object), *x) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(StackObject::Ability { x: announced, .. }) = self.stack.back_mut() {
                    *announced = Some(*x);
                }
                let owed = owed.unwrap_or_default().plus_generic(more);
                let owed = (owed != ManaCost::default()).then_some(owed);
                self.ability_targets(player, card, Some(object), slots, cards, owed);
            }
            (
                Waiting::CyclingX {
                    player,
                    card,
                    symbols,
                    owed,
                },
                Answer::X(x),
            ) => {
                let Some(more) = x.checked_mul(symbols) else {
                    return Err(Rejected::Illegal(answer));
                };
                if let Some(StackObject::Ability { x: announced, .. }) = self.stack.back_mut() {
                    *announced = Some(*x);
                }
                let owed = owed.unwrap_or_default().plus_generic(more);
                let owed = (owed != ManaCost::default()).then_some(owed);
                self.cycled(player, card, Some(*x));
                self.pay_ability(player, card, None, owed);
            }
            (
                Waiting::Gift {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Gift(to),
            ) => {
                if to.is_some_and(|q| !self.gift_opponents(player).contains(&q)) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(StackObject::Spell { gift, .. }) = self.stack.back_mut() {
                    *gift = *to;
                }
                self.kicker_or_targets(player, card, base, from_command);
            }
            (
                Waiting::Kicker {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Kick(kick),
            ) => {
                let base = if *kick {
                    if let Some(StackObject::Spell { kicked, .. }) = self.stack.back_mut() {
                        *kicked = true;
                    }
                    let unkick = |game: &mut Self| {
                        if let Some(StackObject::Spell { kicked, .. }) = game.stack.back_mut() {
                            *kicked = false;
                        }
                    };
                    // CR 601.2f: an escape a permanent grants moving what
                    // the kicker moves, which `runnable` never sees.
                    let Some(other) = self.other_costs_bought(card, false) else {
                        unkick(self);
                        return Err(Rejected::Refused {
                            card: self.card(card).expect("a card cast is known").name.clone(),
                            refusal: Unrunnable::new(
                                "a kicker beside a cost of its kind",
                                "pays a kicker that moves the same kind of thing as the rest of \
                                 its cost, which the game can't pay together yet",
                            ),
                        });
                    };
                    // CR 601.2h: a cost that can't be paid can't be chosen.
                    if !self.other_payable(player, card, &other) {
                        unkick(self);
                        return Err(Rejected::Illegal(answer));
                    }
                    match &self.runs_of(card).optional {
                        Some(lower::OptionalCost::Kicker(cost, _)) => base.plus(cost),
                        _ => unreachable!("only a kicker is asked so"),
                    }
                } else {
                    base
                };
                self.buyback_or_x(player, card, base, from_command);
            }
            (
                Waiting::Harmonize {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Harmonize(chosen),
            ) => {
                if let Some(o) = chosen {
                    if !self.harmonizers(player).contains(o) {
                        return Err(Rejected::Illegal(answer));
                    }
                    // CR 702.180a: its power is the reduction.
                    if self.characteristics()[o].pt.is_none() {
                        return Err(Rejected::Refused {
                            card: self.card(card).expect("a card cast is known").name.clone(),
                            refusal: Unrunnable::new(
                                "a harmonize creature of no power",
                                "taps a creature whose power the layers can't read for its \
                                 harmonize (CR 702.180a)",
                            ),
                        });
                    }
                    self.harmonized.insert(card, *o);
                }
                self.gift_or_kicker(player, card, base, from_command);
            }
            (
                Waiting::Teamwork {
                    player,
                    card,
                    power,
                    base,
                    from_command,
                },
                Answer::Teamwork(used),
            ) => {
                // Both modes chosen is teamwork paid, and one isn't.
                if self.upgraded_by_optional(card) {
                    let both = matches!(self.stack.back(),
                        Some(StackObject::Spell { mode, .. }) if mode.iter().count() > 1);
                    if *used != both {
                        return Err(Rejected::Illegal(answer));
                    }
                }
                if *used {
                    let legal = self.tappable(player, &lower::teamwork_taps());
                    if !self.enough_to_tap(&legal, lower::Tapping::TotalPower(power)) {
                        return Err(Rejected::Illegal(answer));
                    }
                    if let Some(StackObject::Spell { kicked, .. }) = self.stack.back_mut() {
                        *kicked = true;
                    }
                }
                self.buyback_or_x(player, card, base, from_command);
            }
            (
                Waiting::PayOptional {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::PayOptional(paid),
            ) => {
                // Both modes chosen is the cost paid, and one isn't.
                if self.upgraded_by_optional(card) {
                    let both = matches!(self.stack.back(),
                        Some(StackObject::Spell { mode, .. }) if mode.iter().count() > 1);
                    if *paid != both {
                        return Err(Rejected::Illegal(answer));
                    }
                }
                if *paid {
                    match &self.runs_of(card).optional {
                        // CR 701.68b.
                        Some(lower::OptionalCost::Blight(_)) => {
                            if self.blightable(player).is_empty() {
                                return Err(Rejected::Illegal(answer));
                            }
                        }
                        // CR 701.4a, 601.2h: with nothing of its quality
                        // the game sees, only a hidden card in the hand
                        // could pay it, which one the game can't say.
                        Some(lower::OptionalCost::Behold(f)) => match self.beholdable(player, f) {
                            (true, _) => {}
                            (false, true) => {
                                return Err(Rejected::Refused {
                                    card: self
                                        .card(card)
                                        .expect("a card cast is known")
                                        .name
                                        .clone(),
                                    refusal: Unrunnable::new(
                                        "beholding a hidden card",
                                        "beholds a card of its hand the game can't see",
                                    ),
                                });
                            }
                            (false, false) => return Err(Rejected::Illegal(answer)),
                        },
                        _ => unreachable!("only a blight or a behold is asked so"),
                    }
                    if let Some(StackObject::Spell { kicked, .. }) = self.stack.back_mut() {
                        *kicked = true;
                    }
                }
                self.buyback_or_x(player, card, base, from_command);
            }
            (
                Waiting::Divide {
                    player,
                    card,
                    slots,
                    n,
                    owed,
                    from_command,
                },
                Answer::Divide(amounts),
            ) => {
                let among = self.divided_among(&slots);
                if amounts.len() != among.len()
                    || amounts.contains(&0)
                    || amounts.iter().try_fold(0u32, |a, k| a.checked_add(*k)) != Some(n)
                {
                    return Err(Rejected::Illegal(answer));
                }
                self.divide(card, &slots, amounts);
                self.waiting = Waiting::Paying {
                    player,
                    spell: card,
                    owed,
                    paying: Paying::Spell {
                        from_command,
                        convoking: false,
                    },
                };
            }
            (
                Waiting::Buyback {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Buyback(buy),
            ) => {
                // CR 601.2f, 702.27a: Forbid's "Buyback—Discard two cards"
                // beside the "exile three other cards from your graveyard"
                // of an escape Underworld Breach grants.
                if *buy && self.other_costs_bought(card, true).is_none() {
                    return Err(Rejected::Refused {
                        card: self.card(card).expect("a card cast is known").name.clone(),
                        refusal: Unrunnable::new(
                            "a buyback beside a cost of its kind",
                            "pays a buyback that moves the same kind of thing as the rest \
                             of its cost, which the game can't pay together yet",
                        ),
                    });
                }
                let base = if *buy {
                    let (mana, _) = self.runs_of(card).buyback.clone().expect("a buyback");
                    self.bought_back.insert(card);
                    base.plus(&mana)
                } else {
                    base
                };
                self.instead_or_x(player, card, base, from_command);
            }
            // CR 601.2b, 601.2f: the mana paid instead is added to the
            // cost, which cost changes then apply to.
            (
                Waiting::Instead {
                    player,
                    card,
                    base,
                    from_command,
                },
                Answer::Instead(instead),
            ) => {
                let base = if *instead {
                    let mana = self
                        .runs_of(card)
                        .additional
                        .as_ref()
                        .and_then(|a| a.instead.clone())
                        .expect("mana it may be paid with instead");
                    self.paid_instead.insert(card);
                    base.plus(&mana)
                } else {
                    // CR 601.2h: a cost that can't be paid can't be chosen.
                    let other = self.other_costs(card);
                    if !self.other_payable(player, card, &other) {
                        return Err(Rejected::Illegal(answer));
                    }
                    // CR 701.4a: beheld with nothing the game sees of that
                    // quality, so a hidden card in the hand, which one
                    // the game can't say.
                    if let Some(f) = &other.beheld {
                        if !self.beholdable(player, f).0 {
                            return Err(Rejected::Refused {
                                card: self.card(card).expect("a card cast is known").name.clone(),
                                refusal: Unrunnable::new(
                                    "beholding a hidden card",
                                    "beholds a card of its hand the game can't see",
                                ),
                            });
                        }
                    }
                    base
                };
                self.x_or_targets(player, card, base, from_command);
            }
            // CR 107.4b: each {X} costs X generic mana.
            (
                Waiting::SpellX {
                    player,
                    card,
                    base,
                    from_command,
                    symbols,
                },
                Answer::X(x),
            ) => {
                let Some(owed) = x
                    .checked_mul(symbols)
                    .and_then(|more| base.checked_plus_generic(more))
                else {
                    return Err(Rejected::Illegal(answer));
                };
                let slots = self.spell_targets(card).unwrap_or_default(); // zero: a spell with no instructions targets nothing
                let source = self.spell_chars(card);
                if !self.x_leaves_targets(&slots, player, source.as_ref(), None, *x) {
                    return Err(Rejected::Illegal(answer));
                }
                if let Some(StackObject::Spell { x: announced, .. }) = self.stack.back_mut() {
                    *announced = Some(*x);
                }
                self.choose_targets(player, card, owed, from_command);
            }
            (
                Waiting::ChooseCreatureType {
                    player,
                    card,
                    tapped,
                    then,
                },
                Answer::CreatureType(t),
            ) if vivisurgeons_insight::vocab::vocab()
                .creature_types
                .contains(&t.to_lowercase()) =>
            {
                let chosen = Subtype::Creature(lower::capitalised(t));
                self.arrive_chosen(card, player, tapped, Chosen::Type(chosen));
                self.proceed(then);
            }
            (
                Waiting::ChooseColorEntering {
                    player,
                    card,
                    colors,
                    tapped,
                    then,
                },
                Answer::Color(c),
            ) if colors.contains(c) => {
                self.arrive_chosen(card, player, tapped, Chosen::Color(*c));
                self.proceed(then);
            }
            (
                Waiting::ChooseNameEntering {
                    player,
                    card,
                    tapped,
                    then,
                },
                Answer::Name(text),
            ) => {
                // CR 201.4: a card's name, not a token's.
                if lower::printed(text).is_err() {
                    return Err(Rejected::Illegal(answer));
                }
                // CR 201.4b, 201.4d: one face's or half's name, which the
                // answer, the whole card's text, doesn't say.
                if text.name.contains(" // ") {
                    return Err(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a card").to_string(),
                        refusal: Unrunnable::new(
                            "a card name of a card with two faces or halves",
                            "chooses the name of a card with two faces or halves, which is \
                             one face's name, as it enters (CR 201.4b, 201.4d)",
                        ),
                    });
                }
                let chosen = Chosen::Name(text.name.as_str().into());
                self.arrive_chosen(card, player, tapped, chosen);
                self.proceed(then);
            }
            (
                Waiting::EnterAsCopy {
                    player,
                    card,
                    of,
                    may,
                    tapped,
                    copy_tapped,
                    except,
                    then,
                },
                Answer::Copy(choice),
            ) => match choice {
                Some(o) if of.contains(o) => {
                    let copied = self.copiable(*o).expect("offered");
                    let name = copied.text.name.clone();
                    self.make_copy(card, &copied, &except, None)
                        .map_err(|refusal| Rejected::Refused {
                            card: name,
                            refusal,
                        })?;
                    self.enter_as_itself(card, player, tapped || copy_tapped, then);
                }
                None if may || of.is_empty() => {
                    self.enter_as_itself(card, player, tapped, then);
                }
                _ => return Err(Rejected::Illegal(answer)),
            },
            (
                Waiting::PayOrEnterTapped {
                    player,
                    card,
                    life,
                    tapped,
                    then,
                },
                Answer::PayLife(pay),
            ) => {
                if *pay {
                    // CR 119.4.
                    self.lose_life(player, life);
                }
                self.place(card, player, tapped || !pay, then);
            }
            (
                Waiting::Search {
                    player,
                    filter,
                    goes,
                    into,
                    mut resume,
                    reveals,
                    left,
                },
                Answer::Find(found),
            ) => {
                let library = &self.player(player).library;
                // What it is, if it is in the library and its name known
                // or given now for a hidden card, and no search of this
                // instruction found it already.
                let read = match found {
                    Found::Card(c) | Found::Hidden(c, _)
                        if Self::found_already(&resume).contains(c) =>
                    {
                        return Err(Rejected::Illegal(answer))
                    }
                    Found::Nothing => None,
                    Found::Card(c) if library.contains(c) => match self.known(*c) {
                        Some(_) => Some((*c, None)),
                        None => return Err(Rejected::Illegal(answer)),
                    },
                    Found::Hidden(c, text) if library.contains(c) && self.known(*c).is_none() => {
                        Some((*c, Some(Face::of((**text).clone()))))
                    }
                    _ => return Err(Rejected::Illegal(answer)),
                };
                let card = match read {
                    None => None,
                    Some((c, named)) => {
                        let face = named
                            .clone()
                            .unwrap_or_else(|| self.cards[c.0 as usize].face.clone());
                        let known = Arc::clone(face.up().expect("checked known"));
                        if let Some(refused) = self.breaks_presumption(c, &known) {
                            return Err(refused);
                        }
                        match known.found_by(&filter, goes.enters()) {
                            Ok(true) => {}
                            Ok(false) => return Err(Rejected::Illegal(answer)),
                            Err(refusal) => {
                                return Err(Rejected::Refused {
                                    card: known.text.name.clone(),
                                    refusal,
                                })
                            }
                        }
                        if let Some(named) = named {
                            self.cards[c.0 as usize].face = named;
                        }
                        Some(c)
                    }
                };
                // Found, it stays where it is until an instruction moves it.
                resume.found.entry(into).or_default().extend(card);
                // CR 701.23b: one found of up to several, the player may
                // search for the next; finding none, they've found all
                // they will.
                if card.is_some() && left > 0 {
                    self.waiting = Waiting::Search {
                        player,
                        filter,
                        goes,
                        reveals,
                        into,
                        left: left - 1,
                        resume,
                    };
                } else {
                    self.follow(resume);
                }
            }
            (
                Waiting::Sacrifice {
                    player,
                    spell,
                    count,
                    filter,
                    then,
                },
                Answer::Sacrifice(chosen),
            ) => {
                let legal = self.sacrificable(player, &filter);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if chosen.len() != count as usize
                    || distinct.len() != chosen.len()
                    || !chosen.iter().all(|o| legal.contains(o))
                {
                    return Err(Rejected::Illegal(answer));
                }
                // CR 601.2h: which it was, for an instruction that reads
                // "the sacrificed creature".
                if let (AfterSacrifice::Ability, [o]) = (&then, chosen.as_slice()) {
                    if let Some(StackObject::Ability { seq, .. }) = self.stack.back() {
                        self.cost_object.insert(*seq, CostObject::Sacrificed(*o));
                    }
                }
                let bound = chosen.clone();
                // Sacrificed together, one event (CR 603.2c).
                let began = self.begin_together();
                for o in chosen {
                    self.sacrifice(*o);
                }
                self.end_together(began);
                match then {
                    AfterSacrifice::SpellRest => self.cards_or_return(player, spell),
                    AfterSacrifice::Ability => self.return_for_ability(player, spell),
                    AfterSacrifice::Resolving(resume) | AfterSacrifice::Each(resume) => {
                        self.follow(resume)
                    }
                    AfterSacrifice::Binding(mut resume, s) => {
                        resume.objects.insert(s, bound);
                        self.follow(resume)
                    }
                }
            }
            (
                Waiting::TapForCost {
                    player,
                    spell,
                    need,
                    filter,
                    then,
                },
                Answer::Tap(chosen),
            ) => {
                let legal = self.tappable(player, &filter);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if distinct.len() != chosen.len() || !chosen.iter().all(|o| legal.contains(o)) {
                    return Err(Rejected::Illegal(answer));
                }
                match need {
                    lower::Tapping::Exactly(n) if chosen.len() != n as usize => {
                        return Err(Rejected::Illegal(answer))
                    }
                    lower::Tapping::Exactly(_) => {}
                    lower::Tapping::TotalPower(n) => {
                        let chars = self.characteristics();
                        let mut total = 0i64;
                        for o in chosen {
                            // CR 107.1b: a power below 0 is summed as it is.
                            match chars.get(o).and_then(|c| c.pt) {
                                Some(pt) => total += i64::from(pt.power),
                                None => {
                                    return Err(Rejected::Refused {
                                        card: self.face_name(spell).unwrap_or("a permanent").into(),
                                        refusal: Unrunnable::new(
                                            "a total power of a creature of no power",
                                            "taps a creature whose power the layers can't read \
                                             toward a total power (CR 702.122a)",
                                        ),
                                    })
                                }
                            }
                        }
                        if total < i64::from(n) {
                            return Err(Rejected::Illegal(answer));
                        }
                    }
                }
                // CR 601.2h: which it was, for an instruction that reads
                // "the tapped creature".
                if let (AfterTap::Ability, [o]) = (&then, chosen.as_slice()) {
                    if let Some(StackObject::Ability { seq, .. }) = self.stack.back() {
                        self.cost_object.insert(*seq, CostObject::Tapped(*o));
                    }
                }
                for o in chosen {
                    self.tap(*o);
                }
                match then {
                    AfterTap::Spell => self.sacrifice_or_rest(player, spell),
                    AfterTap::Ability => self.sacrifice_for_ability(player, spell),
                }
            }
            (
                Waiting::ReturnToHand {
                    player,
                    spell,
                    returned,
                    then,
                },
                Answer::ReturnToHand(chosen),
            ) => {
                let (count, legal) = self.returnable(player, &returned);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if chosen.len() != count as usize
                    || distinct.len() != chosen.len()
                    || !chosen.iter().all(|o| legal.contains(o))
                {
                    return Err(Rejected::Illegal(answer));
                }
                // CR 702.190b: whom sneak's returned creature attacked,
                // read before it leaves combat (CR 506.4).
                if let (lower::Returned::UnblockedCreature, AfterReturn::Spell, [o]) =
                    (&returned, &then, chosen.as_slice())
                {
                    let q = self.combat.as_ref().map(|c| c.attackers[o]);
                    if let Some(q) = q {
                        self.sneaking.insert(spell, q);
                    }
                }
                for o in chosen {
                    self.leave_battlefield(*o, Zone::Hand);
                }
                match then {
                    AfterReturn::Spell => self.cast_done(player, spell),
                    AfterReturn::Ability => self.ability_activated(player),
                    AfterReturn::Resolving(resume) => self.follow(*resume),
                }
            }
            (
                Waiting::PayCards {
                    player,
                    source,
                    cards,
                    then,
                },
                Answer::Choose(chosen),
            ) => {
                let (legal, _) = self.payable_cards(player, &cards);
                let distinct: BTreeSet<&CardId> = chosen.iter().collect();
                if chosen.len() != cards.count as usize
                    || distinct.len() != chosen.len()
                    || !chosen.iter().all(|c| legal.contains(c))
                {
                    return Err(Rejected::Illegal(answer));
                }
                match cards.how {
                    // CR 701.9a.
                    lower::PaidWith::Discard => self.discard(player, chosen),
                    lower::PaidWith::ExileFromGraveyard => {
                        let left = self.players[player.0 as usize]
                            .graveyard
                            .take(|c| chosen.contains(c));
                        self.left_graveyard(player, left);
                        for c in chosen {
                            self.put_in_exile(*c);
                        }
                    }
                    lower::PaidWith::ExileFromHand => {
                        let p = &mut self.players[player.0 as usize];
                        p.hand.keep(|c| !chosen.contains(c));
                        for c in chosen {
                            self.put_in_exile(*c);
                        }
                    }
                }
                match then {
                    AfterCards::AbilityMana(owed) => {
                        self.pay_mana_for_ability(player, source, owed)
                    }
                    AfterCards::SpellRest => {
                        // CR 107.3a: the X is the exiled card's mana value,
                        // fixed here as the card is paid rather than
                        // announced first (CR 601.2b), which allows the
                        // same casts. Only a card the engine reads is
                        // legal.
                        if cards.x_is_mana_value() {
                            let x = match chosen.as_slice() {
                                [c] => self
                                    .known(*c)
                                    .and_then(|k| k.printed.as_ref())
                                    .map(|ch| ch.mana_value),
                                _ => None,
                            }
                            .expect("one legal card, read");
                            for o in self.stack.iter_mut() {
                                if let StackObject::Spell {
                                    card, x: spell_x, ..
                                } = o
                                {
                                    if *card == source {
                                        *spell_x = Some(x);
                                    }
                                }
                            }
                        }
                        self.return_or_cast(player, source);
                    }
                }
            }
            (
                Waiting::PayLifeOr {
                    player,
                    life,
                    pays_for,
                    at,
                },
                Answer::PayLife(pay),
            ) => {
                let mut at = at;
                if *pay {
                    self.lose_life(player, life);
                }
                // Into the instructions it holds, or past them.
                if *pay == pays_for {
                    at.next.push(0);
                } else {
                    *at.next.last_mut().expect("a cursor") += 1;
                }
                self.follow(at);
            }
            (
                Waiting::PayUnless {
                    player,
                    owed,
                    pays_for,
                    at,
                },
                Answer::Pay(pay),
            ) if self.payments(player, &owed).contains(pay) => {
                let mut at = at;
                // Into the instructions it holds, or past them.
                let follow = |at: &mut Resuming, inside: bool| {
                    if inside {
                        at.next.push(0);
                    } else {
                        *at.next.last_mut().expect("a cursor") += 1;
                    }
                };
                match self.pay_life(player, *pay) {
                    Payment::Mana(a) => self.activate(player, a),
                    Payment::Spend(spent) => {
                        self.players[player.0 as usize].spend(&spent);
                        follow(&mut at, pays_for);
                        self.follow(at);
                    }
                    Payment::Cancel => {
                        follow(&mut at, !pays_for);
                        self.follow(at);
                    }
                    Payment::SpendPayingLife(..) => unreachable!("its life paid"),
                    Payment::Convoke(..) => unreachable!("convoke pays only a spell"),
                }
            }
            (Waiting::FlipCoin { at, .. }, Answer::Flip(won)) => {
                let mut at = at;
                at.paid.get_or_insert_with(Default::default).flip = Some(*won);
                *at.next.last_mut().expect("a cursor") += 1;
                self.follow(at);
            }
            (Waiting::PayEnergy { player, at }, Answer::X(n))
                if *n <= self.player(player).energy =>
            {
                let mut at = at;
                self.players[player.0 as usize].energy -= *n;
                at.paid.get_or_insert_with(Default::default).energy = Some(*n);
                *at.next.last_mut().expect("a cursor") += 1;
                self.follow(at);
            }
            (Waiting::MayPayX { at, .. }, Answer::May(false)) => {
                let mut at = at;
                *at.next.last_mut().expect("a cursor") += 1;
                self.follow(at);
            }
            (
                Waiting::MayPayX {
                    player,
                    symbols,
                    base,
                    at,
                },
                Answer::X(x),
            ) => {
                let Some(owed) = x
                    .checked_mul(symbols)
                    .and_then(|more| base.checked_plus_generic(more))
                else {
                    return Err(Rejected::Illegal(answer));
                };
                self.waiting = Waiting::PayX {
                    player,
                    owed,
                    x: *x,
                    at,
                };
            }
            (
                Waiting::PayX {
                    player,
                    owed,
                    x,
                    at,
                },
                Answer::Pay(pay),
            ) if self.payments(player, &owed).contains(pay) => {
                let mut at = at;
                match self.pay_life(player, *pay) {
                    Payment::Mana(a) => self.activate(player, a),
                    Payment::Spend(spent) => {
                        self.players[player.0 as usize].spend(&spent);
                        at.paid.get_or_insert_with(Default::default).x = Some(x);
                        at.next.push(0);
                        self.follow(at);
                    }
                    Payment::Cancel => {
                        *at.next.last_mut().expect("a cursor") += 1;
                        self.follow(at);
                    }
                    Payment::SpendPayingLife(..) => unreachable!("its life paid"),
                    Payment::Convoke(..) => unreachable!("convoke pays only a spell"),
                }
            }
            (Waiting::DiscardUnless { player, at, .. }, Answer::Pick(pick)) => {
                let Decision::DiscardUnless { legal, .. } = self.decision() else {
                    unreachable!("waiting on a discard")
                };
                let mut at = at;
                match pick {
                    Some(c) if legal.contains(c) => {
                        self.discard(player, &[*c]);
                        *at.next.last_mut().expect("a cursor") += 1;
                    }
                    None => at.next.push(0),
                    Some(_) => return Err(Rejected::Illegal(answer)),
                }
                self.follow(at);
            }
            (
                Waiting::SacrificeUnless {
                    player,
                    filter,
                    power,
                    at,
                },
                Answer::Sacrifice(chosen),
            ) => {
                let legal = self.sacrificable(player, &filter);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                let total: u32 = chosen.iter().map(|o| self.power(*o)).sum();
                if distinct.len() != chosen.len()
                    || !chosen.iter().all(|o| legal.contains(o))
                    || (!chosen.is_empty() && total < power)
                {
                    return Err(Rejected::Illegal(answer));
                }
                let mut at = at;
                if chosen.is_empty() {
                    at.next.push(0);
                } else {
                    let began = self.begin_together();
                    for o in chosen {
                        self.sacrifice(*o);
                    }
                    self.end_together(began);
                    *at.next.last_mut().expect("a cursor") += 1;
                }
                self.follow(at);
            }
            (
                Waiting::ReturnUnless {
                    player,
                    returned,
                    at,
                },
                Answer::ReturnToHand(chosen),
            ) => {
                let (count, legal) = self.returnable(player, &returned);
                let distinct: BTreeSet<&ObjectId> = chosen.iter().collect();
                if !chosen.is_empty()
                    && (chosen.len() != count as usize
                        || distinct.len() != chosen.len()
                        || !chosen.iter().all(|o| legal.contains(o)))
                {
                    return Err(Rejected::Illegal(answer));
                }
                let mut at = at;
                if chosen.is_empty() {
                    at.next.push(0);
                } else {
                    for o in chosen {
                        self.leave_battlefield(*o, Zone::Hand);
                    }
                    *at.next.last_mut().expect("a cursor") += 1;
                }
                self.follow(at);
            }
            (
                Waiting::ChooseMana {
                    player,
                    options,
                    resume,
                },
                Answer::Mana(mana),
            ) if options.contains(mana) => {
                self.players[player.0 as usize].pool.add_all(mana);
                self.follow(resume);
            }
            (
                Waiting::FromOutside {
                    player,
                    filter,
                    resume,
                },
                Answer::FromOutside(text),
            ) => {
                if let Some(text) = text {
                    // CR 903.11a: in a Commander game, not a card of a
                    // name their starting deck had or they own in the
                    // game, which a deck of hidden cards doesn't say.
                    if self.players[player.0 as usize].identity.is_some() {
                        return Err(Rejected::Refused {
                            card: text.name.clone(),
                            refusal: Unrunnable::new(
                                "a card from outside a Commander game",
                                "a card brought into a Commander game can't share a name with \
                                 one its player's starting deck had or one they own in the \
                                 game (CR 903.11a), which the engine doesn't know of every card",
                            ),
                        });
                    }
                    // CR 108.5, 309.2d: a nontraditional card, a plane's
                    // or a scheme's, stays outside the game.
                    const NONTRADITIONAL: [&str; 6] = [
                        "Plane",
                        "Phenomenon",
                        "Scheme",
                        "Vanguard",
                        "Conspiracy",
                        "Dungeon",
                    ];
                    if text
                        .type_line
                        .split(|c: char| !c.is_alphabetic())
                        .any(|w| NONTRADITIONAL.contains(&w))
                    {
                        return Err(Rejected::Refused {
                            card: text.name.clone(),
                            refusal: Unrunnable::new(
                                "a nontraditional card from outside the game",
                                "a nontraditional card isn't brought into the game from \
                                 outside it (CR 108.5)",
                            ),
                        });
                    }
                    // A card in a hand has its front's characteristics, or
                    // its halves' together (CR 712.6a, 709.4).
                    if !lower::printed(text).is_ok_and(|c| filter.matches(&c)) {
                        return Err(Rejected::Illegal(answer));
                    }
                    // Their companion is outside the game until it is put
                    // into their hand (CR 702.139c), so a wish for it
                    // brings that card.
                    let companion = self.players[player.0 as usize]
                        .companion
                        .filter(|c| self.face_name(*c) == Some(text.name.as_str()));
                    let card = match companion {
                        Some(c) => {
                            self.players[player.0 as usize].companion = None;
                            c
                        }
                        None => {
                            self.cards.push_back(CardEntry {
                                owner: player,
                                commander: false,
                                made: Made::Card,
                                face: Face::of((**text).clone()),
                                copy: None,
                            });
                            CardId(self.cards.len() as u32 - 1)
                        }
                    };
                    self.players[player.0 as usize].hand.push_back(card);
                }
                self.follow(resume);
            }
            (Waiting::ChooseName { filter, resume, .. }, Answer::Name(text)) => {
                // CR 201.4b: a split card's name is one half's, which the
                // answer, the whole card's text, doesn't say.
                if text.layout() == Some(TwoFaced::Split) {
                    return Err(Rejected::Refused {
                        card: text.name.clone(),
                        refusal: Unrunnable::new(
                            "a card name of a split card's halves together",
                            "a name chosen is one half's, not both (CR 201.4b)",
                        ),
                    });
                }
                // CR 201.4a: a card whose Oracle text has the
                // characteristics, not a token; of a split card's half,
                // that half's (CR 201.4b).
                if !lower::printed(text).is_ok_and(|c| filter.matches(&c)) {
                    return Err(Rejected::Illegal(answer));
                }
                let mut resume = resume;
                resume.name = Some(text.name.as_str().into());
                self.follow(resume);
            }
            (
                Waiting::SearchNamed {
                    whose,
                    name,
                    up_to,
                    resume,
                    ..
                },
                Answer::Finds(found),
            ) => {
                let q = self.player(whose);
                let distinct: BTreeSet<CardId> = found
                    .iter()
                    .filter_map(|f| match f {
                        Found::Card(c) | Found::Hidden(c, _) => Some(*c),
                        Found::Nothing => None,
                    })
                    .collect();
                if found.len() > up_to as usize || distinct.len() != found.len() {
                    return Err(Rejected::Illegal(answer));
                }
                // Where each was found, and its face if named now.
                enum In {
                    Graveyard,
                    Hand,
                    Library,
                }
                let mut taken: Vec<(CardId, In, Option<Face>)> = Vec::new();
                for f in found {
                    let (c, face) = match f {
                        Found::Card(c) if self.card(*c).is_some_and(|t| t.has_name(&name)) => {
                            (*c, None)
                        }
                        Found::Hidden(c, text)
                            if text.name.as_str() == &*name && self.known(*c).is_none() =>
                        {
                            let face = Face::of((**text).clone());
                            let known = Arc::clone(face.up().expect("named"));
                            if let Some(refused) = self.breaks_presumption(*c, &known) {
                                return Err(refused);
                            }
                            (*c, Some(face))
                        }
                        _ => return Err(Rejected::Illegal(answer)),
                    };
                    let zone = if q.graveyard.contains(&c) && face.is_none() {
                        In::Graveyard
                    } else if q.hand.contains(&c) {
                        In::Hand
                    } else if q.library.contains(&c) {
                        In::Library
                    } else {
                        return Err(Rejected::Illegal(answer));
                    };
                    taken.push((c, zone, face));
                }
                let linked = (!matches!(resume.what, Instructions::Spell { .. }))
                    .then_some(resume.object)
                    .flatten();
                let mut from_hand = 0;
                // Exiled together: the graveyard's cards leave as one event.
                let left = self.players[whose.0 as usize].graveyard.take(|x| {
                    taken
                        .iter()
                        .any(|(c, zone, _)| c == x && matches!(zone, In::Graveyard))
                });
                self.left_graveyard(whose, left);
                for (c, zone, face) in taken {
                    if let Some(face) = face {
                        self.cards[c.0 as usize].face = face;
                    }
                    let player = &mut self.players[whose.0 as usize];
                    match zone {
                        In::Graveyard => {}
                        In::Hand => {
                            player.hand.keep(|x| *x != c);
                            from_hand += 1;
                        }
                        In::Library => player.library.keep(|x| *x != c),
                    }
                    self.put_in_exile(c);
                    if let Some(source) = linked {
                        self.exiled_with.insert(c, source);
                    }
                }
                // CR 701.24a.
                let mut library = std::mem::take(&mut self.players[whose.0 as usize].library);
                self.rng.shuffle(&mut library);
                self.players[whose.0 as usize].library = library;
                self.shuffled += 1;
                for _ in 0..from_hand {
                    self.draw(whose);
                }
                self.follow(resume);
            }
            (
                Waiting::ChangeTarget {
                    spell,
                    options,
                    resume,
                    ..
                },
                Answer::NewTarget(t),
            ) => {
                if !options.contains(t) {
                    return Err(Rejected::Illegal(answer));
                }
                let k = self
                    .stack
                    .iter()
                    .position(|o| matches!(o, StackObject::Spell { card, .. } if *card == spell))
                    .expect("the spell whose target changes is on the stack");
                if let Some(StackObject::Spell { targets, .. }) = self.stack.get_mut(k) {
                    *targets = vec![*t];
                }
                // Its new target becomes its target (CR 115.7a), as the
                // rulings on Misdirection say: what triggers on becoming a
                // target triggers, ward too. Heroic, a trigger on casting,
                // doesn't.
                self.became_targets_of(k);
                self.follow(resume);
            }
            (Waiting::ChooseDamageSource { player, of, resume }, Answer::DamageSource(o)) => {
                if !self.damage_sources(&of).0.contains(o) {
                    return Err(Rejected::Illegal(answer));
                }
                self.next_shields.push(NextShield {
                    to: player,
                    source: *o,
                    of,
                });
                self.follow(resume);
            }
            // CR 701.59a: cards of their graveyard, each once, whose mana
            // values total `n` or more.
            (Waiting::CollectEvidence { player, n, resume }, Answer::Choose(cards)) => {
                let (known, _) = self.evidence(player, None);
                let mut total = 0u32;
                for (k, c) in cards.iter().enumerate() {
                    let Some((_, mv)) = known.iter().find(|(x, _)| x == c) else {
                        return Err(Rejected::Illegal(answer));
                    };
                    if cards[..k].contains(c) {
                        return Err(Rejected::Illegal(answer));
                    }
                    total += mv;
                }
                if total < n {
                    return Err(Rejected::Illegal(answer));
                }
                let left = self.players[player.0 as usize]
                    .graveyard
                    .take(|g| cards.contains(g));
                self.left_graveyard(player, left);
                for c in cards {
                    self.put_in_exile(*c);
                }
                self.follow(resume);
            }
            (Waiting::ChooseDamageSource { of, resume, .. }, Answer::DamageSourceElsewhere(c)) => {
                if !self.damage_sources(&of).1.contains(c) {
                    return Err(Rejected::Illegal(answer));
                }
                let card = self
                    .face_name(resume.what.card())
                    .unwrap_or("an instruction")
                    .to_string();
                return Err(Rejected::Refused {
                    card,
                    refusal: Unrunnable::new(
                        "a damage source off the battlefield",
                        "chooses a source of damage that isn't a permanent: a spell, an \
                         ability's source off the battlefield, or an object in the command zone",
                    ),
                });
            }
            (Waiting::ChooseColor { on, resume, .. }, Answer::Color(c)) => {
                // CR 611.2c: the set it affects fixed as it resolves.
                let set = self.objects_on(&resume, &on);
                if !set.is_empty() {
                    let grant = model::Op::Grant(model::Ability::Keyword(
                        model::Keyword::Protection(model::Quality::Color(*c)),
                    ));
                    let t = self.battlefield.resolve(set, vec![grant]);
                    self.until_end_of_turn.push(t);
                }
                self.follow(resume);
            }
            _ => return Err(Rejected::Illegal(answer)),
        }
        Ok(self.decision())
    }
}

/// Whether each of these cards can be given a card type it has that no
/// other is given: an artifact creature is of either (CR 205.2b), but one
/// card fills one type, so a second artifact creature with it needs the
/// other.
fn one_type_each(cards: &[BTreeSet<CardType>], taken: &BTreeSet<CardType>) -> bool {
    let Some((first, rest)) = cards.split_first() else {
        return true;
    };
    first.iter().filter(|t| !taken.contains(t)).any(|t| {
        let mut taken = taken.clone();
        taken.insert(*t);
        one_type_each(rest, &taken)
    })
}
