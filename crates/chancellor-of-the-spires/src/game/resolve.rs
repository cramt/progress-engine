//! Resolving the top of the stack (CR 608.2): following a spell's or an
//! ability's lowered effects in order, with the amounts, objects and
//! damage they read.

use super::*;

impl Game {
    /// The top of the stack resolves (CR 608), and the active player gets
    /// priority (CR 117.3b).
    pub(super) fn resolve_top(&mut self) {
        let then = Then::Priority(self.active);
        self.entering_x = None;
        self.entering_warped = None;
        self.entering_sneaked = None;
        match self.stack.pop_back() {
            // CR 702.37c: it enters with the face-down spell's
            // characteristics.
            Some(StackObject::Spell {
                card,
                controller,
                via: Via::FaceDown,
                ..
            }) => {
                self.arrive_face_down(card, controller);
                self.proceed(then);
            }
            Some(StackObject::Spell {
                card,
                controller,
                targets,
                via,
                kicked,
                gift,
                from_graveyard,
                mode,
                x,
                ..
            }) => {
                let permanent = self
                    .known(card)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|r| is_permanent(&r.lowered.chars));
                // Only kicker's is kept: a permanent's ability reads
                // whether it was kicked (CR 702.33d), and none reads
                // teamwork. A spell cast face down, with no runs to read,
                // paid neither.
                if permanent
                    && kicked
                    && matches!(
                        self.runs_of(card).optional,
                        Some(lower::OptionalCost::Kicker(..))
                    )
                {
                    self.kicked.insert(card);
                }
                if permanent {
                    self.entering_x = Some((card, x));
                    // CR 702.185a: the permanent this spell becomes.
                    let warped = matches!(via, Via::Alternative(n)
                        if self.runs_of(card).alternatives[&n].mark == lower::Mark::Warped);
                    self.entering_warped = warped.then_some(card);
                    self.entering_sneaked = self.sneaking.remove(&card).map(|q| (card, q));
                }
                let enchant = self.runs_of(card).enchant.clone();
                if let (true, Some(filter), [to]) = (permanent, enchant, targets.as_slice()) {
                    // CR 608.3b: an Aura whose target is illegal doesn't
                    // resolve; CR 608.3c: one whose target is legal enters
                    // attached to it.
                    let source = self.source_chars(card, None);
                    let spec = TargetSpec::Permanent(filter);
                    match to {
                        Target::Object(o)
                            if self
                                .legal_targets(
                                    &spec,
                                    controller,
                                    source.as_ref(),
                                    None,
                                    TargetX::Set(x),
                                )
                                .contains(to) =>
                        {
                            let tapped = self.entering(card, controller).tapped;
                            self.arrive_attached(card, controller, tapped, Some(*o));
                            self.proceed(then);
                        }
                        _ => {
                            self.fizzled.push_back(card);
                            self.off_the_stack(card, via, None);
                            self.give_priority(self.active, 0);
                        }
                    }
                } else if permanent {
                    // CR 608.3a.
                    self.enter(card, controller, false, then);
                } else {
                    self.begin_resolving(
                        Instructions::Spell {
                            card,
                            via,
                            kicked,
                            gift,
                            from_graveyard,
                            mode,
                            x,
                        },
                        controller,
                        (None, None, None, None),
                        targets,
                        None,
                    );
                }
            }
            Some(StackObject::Ability {
                source,
                object,
                ability,
                controller,
                targets,
                x,
                mode,
                seq,
            }) => {
                // CR 400.7: the card it was activated from left its
                // graveyard since, so "this card" is no object there,
                // however it came back, and its one instruction, moving
                // the card (`lower::activated_with`), does nothing.
                if let Some(t) = self.graveyard_activated.remove(&seq) {
                    if self.graveyard_stamps.get(&source) != Some(&t)
                        || !self.player(self.owner(source)).graveyard.contains(&source)
                    {
                        self.last_resolved = Some(source);
                        return self.give_priority(self.active, 0);
                    }
                }
                let paid = self.cost_object.get(&seq).copied();
                self.begin_resolving(
                    Instructions::Activated(source, ability, x, mode),
                    controller,
                    (object, None, None, None),
                    targets,
                    paid,
                )
            }
            Some(StackObject::Trigger {
                source,
                object,
                ability,
                controller,
                targets,
                triggering,
                amount,
                player,
                exiled,
                ..
            }) => {
                // CR 603.4, 400.7: the card it triggered from left exile
                // since, so it isn't exiled, however it came back.
                if exiled.is_some_and(|t| self.exile_stamps.get(&source) != Some(&t)) {
                    self.last_resolved = Some(source);
                    return self.give_priority(self.active, 0);
                }
                let player = player.and_then(|e| self.event_player(e));
                self.begin_resolving(
                    Instructions::Triggered(source, ability),
                    controller,
                    (object, triggering, amount, player),
                    targets,
                    None,
                )
            }
            // CR 702.179d: its speed increases by 1. CR 603.4 checks
            // "if your speed is less than 4" again as it resolves, which
            // can't fail yet: it triggers once each turn, and no effect
            // the game runs increases speed (CR 702.179c's are refused as
            // they are read).
            Some(StackObject::Speed { controller, .. }) => {
                let player = &mut self.players[controller.0 as usize];
                let s = player
                    .speed
                    .expect("a player whose speed triggered has one");
                player.speed = Some(s + 1);
                // No card's spell or ability resolved.
                self.last_resolved = None;
                self.give_priority(self.active, 0)
            }
            None => self.proceed(then),
        }
    }

    /// CR 608.2b: each target is checked again as the spell or ability
    /// resolves; one with targets, all of them illegal now, doesn't
    /// resolve, and otherwise an illegal one is left alone.
    pub(super) fn begin_resolving(
        &mut self,
        what: Instructions,
        controller: PlayerId,
        (object, triggering, amount, player): (
            Option<ObjectId>,
            Option<ObjectId>,
            Option<u32>,
            Option<PlayerId>,
        ),
        targets: Vec<Target>,
        cost_object: Option<CostObject>,
    ) {
        let slots = self.program(what).targets.clone();
        let source = self.source_chars(what.card(), object);
        let checked: Vec<Option<Target>> = match what {
            // Ward's slot is no target, so nothing checks it.
            Instructions::Triggered(_, TriggerOf::Ward(_)) => {
                targets.iter().copied().map(Some).collect()
            }
            _ => targets
                .iter()
                .zip(&slots)
                .map(|(t, s)| {
                    self.legal_targets(s, controller, source.as_ref(), object, what.x())
                        .contains(t)
                        .then_some(*t)
                })
                .collect(),
        };
        let at = Resuming {
            what,
            controller,
            object,
            targets: checked,
            triggering,
            amount,
            player,
            next: vec![0],
            found: match what {
                Instructions::Triggered(_, TriggerOf::Reflexive(k)) => {
                    self.reflexive[k as usize].1.clone()
                }
                // CR 603.7c, 400.7: a card in exile as it was created is
                // that card only if it is in exile with the same timestamp,
                // and one that wasn't there then can only be a new object
                // there now.
                Instructions::Triggered(_, TriggerOf::Delayed(k)) => {
                    let d = &self.delayed[k as usize];
                    d.found
                        .iter()
                        .map(|(s, cards)| {
                            let still = |c: &CardId| {
                                d.exiled.get(c).is_some_and(|t| {
                                    self.exile.contains(c) && self.exile_stamps.get(c) == Some(t)
                                })
                            };
                            (*s, cards.iter().copied().filter(still).collect::<Vec<_>>())
                        })
                        .collect()
                }
                _ => OrdMap::new(),
            },
            objects: match what {
                Instructions::Triggered(_, TriggerOf::Delayed(k)) => {
                    self.delayed[k as usize].objects.clone()
                }
                _ => OrdMap::new(),
            },
            held: OrdMap::new(),
            name: None,
            paid: cost_object.map(|o| {
                Box::new(Paid {
                    x: None,
                    energy: None,
                    flip: None,
                    cost_object: Some(o),
                })
            }),
            exiles_itself: false,
        };
        // CR 115.6: a slot of "up to one" left empty is no target, so
        // one with no target chosen in any slot isn't targeted.
        let chosen = targets.iter().any(|t| *t != Target::Nothing);
        if chosen
            && targets
                .iter()
                .zip(&at.targets)
                .all(|(t, c)| *t == Target::Nothing || c.is_none())
        {
            return self.done(&at);
        }
        // CR 603.4: an intervening "if" checked again as it resolves, from
        // its source as it is now or last existed.
        if let Some((card, (side, n))) = match what {
            Instructions::Triggered(card, t) => t.printed().map(|p| (card, p)),
            _ => None,
        } {
            if let Some(c) = self.face_runs(card, side).triggered[&n].condition.clone() {
                let all = self.characteristics();
                // CR 113.6b: read of the card in exile, where it functions.
                let holds = if c == lower::Intervening::Exiled {
                    self.exile.contains(&card)
                } else if c == lower::Intervening::InGraveyard {
                    // CR 113.6b: of the card in its owner's graveyard.
                    self.players[self.owner(card).0 as usize]
                        .graveyard
                        .contains(&card)
                } else if let lower::Intervening::YouCast(of) = c {
                    // CR 109.5: the ability's controller, who controlled
                    // its source as it triggered.
                    self.you_cast(
                        of,
                        object.unwrap_or(ObjectId(u32::MAX)),
                        at.triggering,
                        controller,
                    )
                } else if let lower::Intervening::LifeGained(cmp, n) = c {
                    // CR 109.5: "you" is the ability's controller, whoever
                    // controls its source now.
                    cmp.holds(self.player(controller).gained_life, n)
                } else {
                    source.as_ref().is_some_and(|sc| {
                        self.intervening(
                            &c,
                            object.unwrap_or(ObjectId(u32::MAX)),
                            sc,
                            at.triggering,
                            at.player,
                            at.amount,
                            &all,
                        )
                    })
                };
                if !holds {
                    return self.done(&at);
                }
            }
        }
        // Resolving now: one removed for its targets or its intervening
        // "if" above did nothing and didn't resolve (CR 608.2b, 603.4).
        if let (Some(key), Some(o)) = (resolution_key(what), object) {
            *self.resolved_this_turn.entry((o, key)).or_insert(0) += 1;
        }
        self.follow(at)
    }

    /// The instructions a spell or ability on the stack follows.
    pub(super) fn program(&self, what: Instructions) -> &Program {
        static NONE: Program = Program {
            targets: Vec::new(),
            effects: Vec::new(),
        };
        match what {
            Instructions::Spell {
                card: c, mode, via, ..
            } => self.runs_of(c).spell_program(mode, via).unwrap_or(&NONE),
            Instructions::Triggered(c, TriggerOf::Printed(side, n)) => {
                &self.face_runs(c, side).triggered[&n].program
            }
            Instructions::Triggered(c, TriggerOf::Moded(side, n, k)) => {
                self.face_runs(c, side).triggered[&n]
                    .mode(k)
                    .expect("a mode put on the stack is one of its modes")
            }
            Instructions::Triggered(_, TriggerOf::Granted(by, side, n)) => {
                &self.face_runs(by, side).granted_triggered[&n].program
            }
            Instructions::Triggered(_, TriggerOf::Delayed(k)) => &self.delayed[k as usize].program,
            Instructions::Triggered(_, TriggerOf::Ward(k)) => &self.wards[k as usize].0,
            Instructions::Triggered(_, TriggerOf::Reflexive(k)) => &self.reflexive[k as usize].0,
            Instructions::Triggered(c, TriggerOf::Suspend(last)) => {
                match &self.runs_of(c).suspend {
                    Some(s) if last => &s.last,
                    Some(s) => &s.upkeep,
                    None => &NONE,
                }
            }
            Instructions::Activated(c, of, _, mode) => {
                match (self.activated_def(c, of), of.printed()) {
                    (Some(def), _) => match mode {
                        Some(k) => def.mode(k).expect("a mode announced is one of its modes"),
                        None if def.modes.is_some() => {
                            unreachable!("a modal ability's mode is announced as it is activated")
                        }
                        None => &def.program,
                    },
                    (None, Some((side, n))) => {
                        let runs = self.face_runs(c, side);
                        match (&runs.cycling, &runs.graveyard_copy) {
                            _ if runs.graveyard_abilities.contains_key(&n) => {
                                &runs.graveyard_abilities[&n].program
                            }
                            _ if runs.hand_abilities.contains_key(&n) => {
                                &runs.hand_abilities[&n].program
                            }
                            (Some((k, def)), _) | (_, Some((k, def))) if *k == n => &def.program,
                            _ => &NONE,
                        }
                    }
                    (None, None) => unreachable!("a granted ability is activated only if it runs"),
                }
            }
        }
    }

    /// The spell or ability is done: a spell goes to its owner's graveyard
    /// (CR 608.2n), and the active player gets priority (CR 117.3b).
    pub(super) fn done(&mut self, at: &Resuming) {
        // CR 608.2b: one whose targets are all illegal doesn't resolve;
        // CR 115.6: an "up to one" slot left empty is no target, so it
        // takes none of them.
        let fizzled = at.targets.iter().any(Option::is_none)
            && at
                .targets
                .iter()
                .all(|t| matches!(t, None | Some(Target::Nothing)));
        self.last_resolved = Some(at.what.card());
        if fizzled {
            self.fizzled.push_back(at.what.card());
        }
        let resolved = !fizzled;
        if let Instructions::Spell { card, via, .. } = at.what {
            if at.exiles_itself {
                self.off_the_stack_exiled(card);
            } else {
                self.off_the_stack(card, via, resolved.then_some(at.controller));
            }
        }
        self.give_priority(self.active, 0);
    }

    /// Follow a resolving spell's or ability's instructions in order from
    /// `at.next` (CR 608.2c), stopping at one that asks for a choice.
    pub(super) fn follow(&mut self, mut at: Resuming) {
        let program = self.program(at.what).effects.clone();
        let p = at.controller;
        loop {
            // The list the cursor is in: the program's, or a "may"'s
            // inside it.
            let (k, outer) = at.next.split_last().expect("a cursor");
            let mut list: &[Effect] = &program;
            for j in outer {
                list = list[*j]
                    .inner()
                    .expect("a cursor enters only what holds instructions");
            }
            let Some(e) = list.get(*k).cloned() else {
                // The end of a "may" goes on after it; of the program,
                // the spell or ability is done.
                if at.next.len() == 1 {
                    self.damaged_this_way = None;
                    break;
                }
                at.next.pop();
                *at.next.last_mut().expect("a cursor") += 1;
                continue;
            };
            let here = at.clone();
            *at.next.last_mut().expect("a cursor") += 1;
            let resume = at.clone();
            // Read only by the instruction right after the damage.
            if !matches!(e, Effect::ExileIfDealtDamageDiesThisTurn) {
                self.damaged_this_way = None;
            }
            // CR 608.2b: an instruction naming an illegal target does
            // nothing to it.
            let defending = at
                .object
                .and_then(|o| self.combat.as_ref()?.attackers.get(&o).copied());
            let who = |w: Who| match w {
                Who::You => Some(p),
                Who::Target(s) => match at.targets[s] {
                    Some(Target::Player(q)) => Some(q),
                    _ => None,
                },
                Who::Defending => defending,
                Who::ControllerOf(o) => self.now_or_last(&at, o).map(|c| c.controller),
                Who::OwnerOfSource => Some(self.owner(at.what.card())),
                Who::EventPlayer => at.player,
                // CR 702.174e: one who left the game draws nothing (CR
                // 800.4a).
                Who::Gifted => match at.what {
                    Instructions::Spell { gift, .. } => gift.filter(|q| !self.player(*q).left),
                    _ => None,
                },
                // The one opponent left (CR 806.1, 800.4a). Only
                // `GainControl` is lowered with it, and it refuses by name
                // among several before reading it here.
                Who::AnOpponent => match self.opponents_in_game(p).as_slice() {
                    [q] => Some(*q),
                    _ => None,
                },
                Who::SpellController(s) => match at.targets[s] {
                    Some(Target::Spell(c)) => self.stack.iter().find_map(|o| match o {
                        StackObject::Spell {
                            card, controller, ..
                        } if *card == c => Some(*controller),
                        _ => None,
                    }),
                    _ => None,
                },
            };
            match e {
                // CR 702.62a: "if this card is suspended"; the last
                // counter removed triggers its other ability.
                Effect::RemoveTimeCounter => {
                    let card = at.what.card();
                    if let Some(k) = self.suspended.get(&card).copied() {
                        if k <= 1 {
                            self.suspended.remove(&card);
                            self.pending.push_back(Pending {
                                source: card,
                                object: None,
                                ability: TriggerOf::Suspend(true),
                                controller: p,
                                triggering: None,
                                amount: None,
                                player: None,
                                ordered: false,
                                exiled: None,
                            });
                        } else {
                            self.suspended.insert(card, k - 1);
                        }
                    }
                }
                // CR 608.2g: a spell cast while another resolves, which
                // this engine doesn't do yet.
                Effect::CastWithoutPaying(_) => {
                    self.halted = Some(Rejected::Refused {
                        card: self
                            .face_name(at.what.card())
                            .unwrap_or("a spell")
                            .to_string(),
                        refusal: Unrunnable::new(
                            "CastWithoutPaying",
                            "casts a card while its instruction resolves (CR 608.2g)",
                        ),
                    });
                    return;
                }
                // CR 702.40a: a copy for each spell cast before it this
                // turn; with none, nothing.
                Effect::Storm => match at.amount {
                    Some(0) => {}
                    copies => {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a spell")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "Storm",
                                match copies {
                                    Some(_) => "copies the spell for each spell cast before it this turn (CR 707.10)",
                                    None => "copies the spell for each spell cast before it this turn, which weren't counted",
                                },
                            ),
                        });
                        return;
                    }
                },
                // CR 707.10: a copy of a spell on the stack, which this
                // engine doesn't make yet.
                Effect::CopySelf => {
                    self.halted = Some(Rejected::Refused {
                        card: self
                            .face_name(at.what.card())
                            .unwrap_or("a spell")
                            .to_string(),
                        refusal: Unrunnable::new(
                            "CopySelf",
                            "copies the spell as it resolves (CR 707.10)",
                        ),
                    });
                    return;
                }
                // CR 702.35a, 608.2g: cast by its madness cost, from
                // exile, as the trigger resolves; the ability is done.
                Effect::CastMadness => {
                    let card = at.what.card();
                    // CR 601.2c: one with no legal target can't be cast,
                    // and goes to the graveyard.
                    let targetable = self.known(card).is_some_and(|k| {
                        k.runs
                            .as_ref()
                            .is_ok_and(|r| self.spell_targetable(r, p, k.printed.as_ref()))
                    });
                    // CR 601.2h, 118.9d: nor one whose total cost beyond
                    // mana, its additional cost added, can't be paid.
                    let payable = self
                        .known(card)
                        .and_then(|k| k.runs.as_ref().ok())
                        .is_some_and(|r| {
                            r.alternatives
                                .values()
                                .filter(|a| a.from == lower::CastFrom::Madness)
                                .all(|a| match &r.additional {
                                    // One its additional cost clashes with
                                    // is dormant.
                                    Some(more) => self.additional_payable(p, card, &a.other, more),
                                    None => self.other_payable(p, card, &a.other),
                                })
                        });
                    // CR 101.2: nor by a player who can't cast spells
                    // now, Grand Abolisher's opponent in its turn.
                    let may_cast = !self.cant_cast_now(p);
                    if self.madness.contains(&card)
                        && self.exile.contains(&card)
                        && targetable
                        && payable
                        && may_cast
                    {
                        let Some((n, _)) = self
                            .runs_of(card)
                            .alternatives
                            .iter()
                            .find(|(_, a)| a.from == lower::CastFrom::Madness)
                        else {
                            unreachable!("only a card with madness has its trigger")
                        };
                        let n = *n;
                        // Left in `madness`, which only a live trigger
                        // reads, so a cast taken back (`Payment::Cancel`)
                        // finds the card madness's still.
                        match self.cast(p, card, Via::Alternative(n), Side::Front) {
                            Ok(()) => self.cast_resolving = Some(card),
                            Err(r) => self.halted = Some(r),
                        }
                        return;
                    }
                }
                // CR 702.35a: not cast, the card still in exile goes to its
                // owner's graveyard.
                Effect::MadnessToGraveyard => {
                    let card = at.what.card();
                    if self.madness.remove(&card).is_some() && self.exile.contains(&card) {
                        self.exile.keep(|c| *c != card);
                        let owner = self.owner(card);
                        self.put_into_graveyard(owner, card, Left::Elsewhere);
                    }
                }
                // CR 608.2g: a card of the hand cast as it resolves, asked
                // with an empty hand too, so a line casting one there is
                // the hand's divergence.
                Effect::CastFromHand { max } => {
                    let max = self.amount(&at, max);
                    self.waiting = Waiting::CastFromHand {
                        player: p,
                        max,
                        resume,
                    };
                    return;
                }
                // CR 702.62a, 702.62d: "if it's exiled", cast from exile
                // without paying its mana cost; the ability is done.
                Effect::CastSuspended => {
                    let card = at.what.card();
                    if self.exile.contains(&card)
                        && self.cast(p, card, Via::Suspend, Side::Front).is_ok()
                    {
                        return;
                    }
                }
                Effect::Search {
                    who: w,
                    filter,
                    into,
                    goes,
                    reveals,
                    up_to,
                } => {
                    let Some(q) = who(w) else { continue };
                    let left = match &up_to {
                        None => 0,
                        Some(n) => match self.amount(&at, n.clone()) {
                            // Up to none: the search finds nothing.
                            0 => {
                                at.found.insert(into, Vec::new());
                                continue;
                            }
                            n => n - 1,
                        },
                    };
                    let mut resume = resume;
                    resume.found.insert(into, Vec::new());
                    self.waiting = Waiting::Search {
                        player: q,
                        filter,
                        goes,
                        reveals,
                        into,
                        left,
                        resume,
                    };
                    return;
                }
                // CR 110.2a: under the control of the player putting them
                // there. Bound as it starts, then one card at a time, as
                // Replenish's are: they leave together, announced before
                // the first enters (CR 603.2c, 603.10a).
                Effect::FromGraveyardToBattlefield { from, tapped, into } => {
                    const NODE: &str = "FromGraveyardToBattlefield";
                    if !at.found.contains_key(&into) {
                        let named: Vec<CardId> = match from {
                            // An empty "up to" slot is no card (CR 115.6).
                            lower::GraveyardCards::Targets(slots) => slots
                                .iter()
                                .filter_map(|s| match at.targets[*s] {
                                    Some(Target::Card(c)) => Some(c),
                                    _ => None,
                                })
                                .collect(),
                            // Those of them still in a graveyard, each
                            // another object once it has left (CR 400.7).
                            lower::GraveyardCards::Found(slot) => {
                                self.still_found(&at, Cards::Bound(slot), lower::FoundIn::Graveyard)
                            }
                        };
                        let mut cards = Vec::new();
                        for c in named {
                            // A target that has left its graveyard is
                            // illegal and isn't moved (CR 608.2b); a card
                            // found there was left out above.
                            if !self.player(self.owner(c)).graveyard.contains(&c) {
                                continue;
                            }
                            // CR 101.2: a card a lock says can't enter
                            // stays there, whatever else its entering would
                            // ask; the rest of the instructions are still
                            // followed.
                            match self.cant_enter_from_graveyard(c) {
                                Ok(false) => {}
                                Ok(true) => continue,
                                Err(r) => {
                                    self.halted = Some(r);
                                    return;
                                }
                            }
                            if let Some(r) = self.refuse_from_graveyard(c, p, NODE) {
                                self.halted = Some(r);
                                return;
                            }
                            cards.push(c);
                        }
                        // CR 614.1c: a card counting its controller's
                        // graveyard as it enters counts it as it was before
                        // any of these left it, which the game, putting
                        // them there one at a time, can't once another of
                        // them leaves that graveyard, or a discard as one
                        // enters fills it. Its own leaving is refused
                        // above. A card entering as a copy may become one
                        // that counts (CR 707.5).
                        let counting = cards.iter().copied().find(|c| {
                            self.runs_of(*c).enters.values().any(|e| {
                                matches!(e, Enters::WithCountersPerCard { .. } | Enters::AsCopy(_))
                            })
                        });
                        if let Some(c) = counting {
                            if cards.iter().any(|x| {
                                *x != c
                                    && (self.owner(*x) == p
                                        || self
                                            .runs_of(*x)
                                            .enters
                                            .values()
                                            .any(|e| matches!(e, Enters::DiscardOrGraveyard(_))))
                            }) {
                                self.halted = Some(Rejected::Refused {
                                    card: self
                                        .card(c)
                                        .expect("a target card is known")
                                        .name
                                        .clone(),
                                    refusal: Unrunnable::new(
                                        format!("{NODE} of a card counting a graveyard"),
                                        "it enters with counters for each card in a graveyard, \
                                         counted before the cards put there with it left, which \
                                         the game counts only after some have",
                                    ),
                                });
                                return;
                            }
                        }
                        self.left_graveyard_together(&cards);
                        at.found.insert(into, cards);
                        self.entering.get_or_insert_with(Vec::new);
                    }
                    let Some(c) = at.found[&into].first().copied() else {
                        self.entered();
                        continue;
                    };
                    let mut again = here.clone();
                    again.found = at.found.clone();
                    again
                        .found
                        .get_mut(&into)
                        .expect("bound above")
                        .retain(|x| *x != c);
                    let owner = self.owner(c);
                    let _ = self.players[owner.0 as usize]
                        .graveyard
                        .take_card(c)
                        .announced_before();
                    self.enter(c, p, tapped, Then::Resume(Box::new(again)));
                    return;
                }
                // Bound as it starts, then one card at a time, each
                // entering under the control of the player following the
                // instruction (CR 110.2a), what waits for them to enter
                // triggering once all have (CR 603.6a). They are put there
                // together, so what keeps a card in its graveyard (CR
                // 101.2) is read once, before any has entered.
                Effect::AllFromGraveyardToBattlefield {
                    whose,
                    named,
                    filter,
                    tapped,
                    into,
                } => {
                    const NODE: &str = "AllFromGraveyardToBattlefield";
                    if !at.found.contains_key(&into) {
                        let card = self
                            .face_name(at.what.card())
                            .unwrap_or("an instruction")
                            .to_string();
                        let graveyards: Vec<CardId> = self.counted_graveyards(&at, whose).collect();
                        if self.unread(graveyards.iter().copied(), &card, NODE) {
                            return;
                        }
                        let mut cards = Vec::new();
                        for c in graveyards {
                            let k = self.known(c).expect("a hidden card is refused above");
                            if !named.as_ref().is_none_or(|n| k.text.has_name(n)) {
                                continue;
                            }
                            let name = k.text.name.clone();
                            let refused = |r| Rejected::Refused {
                                card: name.clone(),
                                refusal: r,
                            };
                            match k.found_by(&filter, true) {
                                Ok(true) => {}
                                Ok(false) => continue,
                                Err(r) => {
                                    self.halted = Some(refused(r));
                                    return;
                                }
                            }
                            match self.cant_enter_from_graveyard(c) {
                                Ok(false) => {}
                                Ok(true) => continue,
                                Err(r) => {
                                    self.halted = Some(r);
                                    return;
                                }
                            }
                            if let Some(r) = self.refuse_from_graveyard(c, p, NODE) {
                                self.halted = Some(r);
                                return;
                            }
                            // CR 614.1c: a card counting a graveyard as it
                            // enters counts it as it was before any of
                            // these left it, which the game, putting them
                            // there one at a time, can't.
                            if self
                                .runs_of(c)
                                .enters
                                .values()
                                .any(|e| matches!(e, Enters::WithCountersPerCard { .. }))
                            {
                                self.halted = Some(refused(Unrunnable::new(
                                    format!("{NODE} of a card counting a graveyard"),
                                    "it enters with counters for each card in a graveyard, \
                                     counted before the cards put there with it left, which \
                                     the game counts only after some have",
                                )));
                                return;
                            }
                            cards.push(c);
                        }
                        // They leave together, announced before the
                        // first enters (CR 603.2c, 603.10a).
                        self.left_graveyard_together(&cards);
                        at.found.insert(into, cards);
                        self.entering.get_or_insert_with(Vec::new);
                    }
                    // What is still bound is still in its graveyard: no
                    // one has priority between one card entering and the
                    // next, and each is unbound as it enters.
                    let Some(c) = at.found[&into].first().copied() else {
                        self.entered();
                        continue;
                    };
                    let mut again = here.clone();
                    again.found = at.found.clone();
                    again
                        .found
                        .get_mut(&into)
                        .expect("bound above")
                        .retain(|x| *x != c);
                    let owner = self.owner(c);
                    let _ = self.players[owner.0 as usize]
                        .graveyard
                        .take_card(c)
                        .announced_before();
                    self.enter(c, p, tapped, Then::Resume(Box::new(again)));
                    return;
                }
                // One card at a time, each entering as it would alone;
                // what has moved is no longer in the library.
                Effect::ToBattlefield {
                    cards,
                    tapped,
                    who: w,
                    counters,
                } => {
                    let Some(q) = who(w) else { continue };
                    if let Some(c) = self.still_in_library(&at, cards).first().copied() {
                        // CR 303.4f: an Aura found ("a Rebel permanent
                        // card") is attached as it enters, to what its
                        // controller chooses, which isn't asked here.
                        if self
                            .runs_of(c)
                            .lowered
                            .chars
                            .subtypes
                            .contains(&Subtype::Other("Aura".into()))
                        {
                            self.halted = Some(Rejected::Refused {
                                card: self.card(c).expect("a card found is known").name.clone(),
                                refusal: Unrunnable::new(
                                    "ToBattlefield of an Aura",
                                    "an Aura put onto the battlefield from a library is \
                                     attached as it enters, which the game can't ask yet",
                                ),
                            });
                            return;
                        }
                        let owner = self.owner(c);
                        // CR 122.6: entering with counters, put on as it
                        // arrives. A choice as it enters would be asked
                        // without them, so one is refused.
                        if let Some(extra) = counters {
                            let how = self.entering(c, q);
                            let copies = self.as_copy(c, q).is_some_and(|(_, of)| !of.is_empty());
                            // CR 119.4: life it can't pay is no choice.
                            let pays = how
                                .pays
                                .is_some_and(|life| self.player(q).life >= life as i32);
                            if copies
                                || self.chooses_as_enters(c, q)
                                || pays
                                || how.discard.is_some()
                                || how.reveals.is_some()
                            {
                                self.halted = Some(Rejected::Refused {
                                    card: self.card(c).expect("a card found is known").name.clone(),
                                    refusal: Unrunnable::new(
                                        "ToBattlefield with counters of a card choosing as it enters",
                                        "puts a card onto the battlefield with counters that asks \
                                         a choice as it enters, which the game can't ask with them yet",
                                    ),
                                });
                                return;
                            }
                            self.players[owner.0 as usize].library.keep(|x| *x != c);
                            self.entering.get_or_insert_with(Vec::new);
                            // An unaffordable life payment enters it tapped
                            // (CR 119.4), as `enter_as_itself` does.
                            let tapped = tapped || how.tapped || how.pays.is_some();
                            self.arrive_with(c, q, tapped, None, None, Some(extra));
                            self.proceed(Then::Resume(Box::new(here)));
                            return;
                        }
                        self.players[owner.0 as usize].library.keep(|x| *x != c);
                        self.entering.get_or_insert_with(Vec::new);
                        self.enter(c, q, tapped, Then::Resume(Box::new(here)));
                        return;
                    }
                    self.entered();
                }
                // CR 400.7j: the card an exile before put there, if it
                // still is, one at a time as `ToBattlefield`, under the
                // control the instruction says (CR 110.2a). A token stays
                // in exile (CR 111.8).
                Effect::ExiledToBattlefield {
                    cards,
                    tapped,
                    transformed,
                    under,
                } => {
                    // CR 712.11a: put onto the battlefield transformed, a
                    // card that isn't double-faced stays where it is, as
                    // one does whose back is an instant or sorcery (CR
                    // 712.11b). A modal double-faced card or a hidden one
                    // may be neither, and is refused below.
                    let turns_up = |c: &CardId| {
                        !transformed
                            || match &self.cards[c.0 as usize].face {
                                Face::Hidden => true,
                                Face::One(_) => false,
                                Face::Two(t, _) => match t.layout {
                                    TwoFaced::Transforming => {
                                        !type_words(&t.face(Side::Back).text.type_line)
                                            .any(|w| w == "Instant" || w == "Sorcery")
                                    }
                                    TwoFaced::Modal => true,
                                    TwoFaced::Adventure | TwoFaced::Prepare | TwoFaced::Split => {
                                        false
                                    }
                                },
                            }
                    };
                    let back = at
                        .found
                        .get(&cards)
                        .into_iter()
                        .flatten()
                        .copied()
                        .find(|c| {
                            self.exile.contains(c)
                                && self.cards[c.0 as usize].made == Made::Card
                                && turns_up(c)
                        });
                    if let Some(c) = back {
                        // The face that enters: a back the engine can't
                        // run is refused before it would.
                        let face = match self.two_faces(c) {
                            Some(two) if transformed && two.layout == TwoFaced::Transforming => {
                                Some(Arc::clone(two.face(Side::Back)))
                            }
                            Some(two) if transformed => {
                                self.halted = Some(Rejected::Refused {
                                    card: two.front.text.name.clone(),
                                    refusal: Unrunnable::new(
                                        "a modal double-faced card put onto the battlefield transformed",
                                        "puts a modal double-faced card onto the battlefield \
                                         transformed, which the game can't turn up yet",
                                    ),
                                });
                                return;
                            }
                            _ => self.known_arc(c).cloned(),
                        };
                        let enters = match face.as_deref().map(|k| &k.runs) {
                            Some(Ok(runs)) => runs,
                            Some(Err(why)) if transformed => {
                                self.halted = Some(Rejected::Refused {
                                    card: self.face_name(c).unwrap_or("a card").to_string(),
                                    refusal: Unrunnable::new(
                                        format!("its back face: {}", why.node),
                                        format!(
                                            "it enters transformed, its back face up, which \
                                             the engine can't run: {why}"
                                        ),
                                    ),
                                });
                                return;
                            }
                            // A face-down permanent's card, which no one
                            // may have seen.
                            _ => {
                                self.halted = Some(Rejected::Refused {
                                    card: "a hidden card".into(),
                                    refusal: Unrunnable::new(
                                        "ExiledToBattlefield of a card that doesn't run",
                                        "returns a card from exile that the game can't run",
                                    ),
                                });
                                return;
                            }
                        };
                        // CR 303.4f: an Aura is attached as it enters, to
                        // what its owner chooses, which isn't asked here.
                        if enters
                            .lowered
                            .chars
                            .subtypes
                            .contains(&Subtype::Other("Aura".into()))
                        {
                            self.halted = Some(Rejected::Refused {
                                card: self.face_name(c).unwrap_or("a card").to_string(),
                                refusal: Unrunnable::new(
                                    "ExiledToBattlefield of an Aura",
                                    "an Aura returned from exile is attached as it enters, \
                                     which the game can't ask yet",
                                ),
                            });
                            return;
                        }
                        let controller = match under {
                            lower::Under::Owner => self.owner(c),
                            lower::Under::You => at.controller,
                        };
                        self.exile.keep(|x| *x != c);
                        self.exiled_with.remove(&c);
                        if transformed {
                            self.turn_up(c, Side::Back);
                        }
                        self.entering.get_or_insert_with(Vec::new);
                        self.enter(c, controller, tapped, Then::Resume(Box::new(here)));
                        return;
                    }
                    self.entered();
                }
                // CR 110.2a: under the control of the player who put it,
                // its owner, whose hand it was in.
                Effect::HandsToBattlefield { cards, tapped } => {
                    if let Some(c) = self
                        .still_found(&at, cards, lower::FoundIn::Hand)
                        .first()
                        .copied()
                    {
                        let owner = self.owner(c);
                        self.players[owner.0 as usize].hand.keep(|x| *x != c);
                        self.entering.get_or_insert_with(Vec::new);
                        self.enter(c, owner, tapped, Then::Resume(Box::new(here)));
                        return;
                    }
                    self.entered();
                }
                // CR 701.24a, 701.24d: the graveyard's cards put into the library
                // and the library shuffled, the cards new objects there
                // (CR 400.7).
                Effect::ShuffleGraveyardIntoLibrary(w) => {
                    let Some(q) = who(w) else { continue };
                    // CR 903.9b: its owner may put a commander there into
                    // the command zone instead, a choice the engine doesn't
                    // offer.
                    if self.players[q.0 as usize]
                        .graveyard
                        .iter()
                        .any(|c| self.cards[c.0 as usize].commander)
                    {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a commander put into a library",
                                    "puts a commander into a library, which its owner may replace",
                                ),
                            });
                        continue;
                    }
                    let left = self.players[q.0 as usize].graveyard.take_all();
                    let gone = self.left_graveyard(q, left);
                    for c in &gone {
                        self.graveyard_stamps.remove(c);
                    }
                    let mut library = std::mem::take(&mut self.players[q.0 as usize].library);
                    library.append(gone.into_iter().collect());
                    self.rng.shuffle(&mut library);
                    self.players[q.0 as usize].library = library;
                    self.shuffled += 1;
                }
                // CR 701.24a, 701.24c: shuffled even if none of the cards
                // is still there; CR 608.2b: one gone is left alone.
                Effect::ShuffleTargetsIntoLibrary { who: w, slots } => {
                    let Some(q) = who(w) else { continue };
                    let cards: Vec<CardId> = slots
                        .iter()
                        .filter_map(|s| match at.targets[*s] {
                            Some(Target::Card(c)) => Some(c),
                            // An empty "up to" slot, or a target illegal
                            // now, is no card to move (CR 608.2b).
                            _ => None,
                        })
                        .filter(|c| self.player(q).graveyard.contains(c))
                        .collect();
                    // CR 903.9b: its owner may put a commander there into
                    // the command zone instead, a choice the engine doesn't
                    // offer.
                    if cards.iter().any(|c| self.cards[c.0 as usize].commander) {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a commander put into a library",
                                    "puts a commander into a library, which its owner may replace",
                                ),
                            });
                        continue;
                    }
                    let left = self.players[q.0 as usize]
                        .graveyard
                        .take(|c| cards.contains(c));
                    let cards = self.left_graveyard(q, left);
                    for c in &cards {
                        self.graveyard_stamps.remove(c);
                    }
                    let mut library = std::mem::take(&mut self.players[q.0 as usize].library);
                    library.append(cards.into_iter().collect());
                    self.rng.shuffle(&mut library);
                    self.players[q.0 as usize].library = library;
                    self.shuffled += 1;
                }
                // CR 701.24a.
                Effect::Shuffle(w) => {
                    let Some(q) = who(w) else { continue };
                    let mut library = std::mem::take(&mut self.players[q.0 as usize].library);
                    self.rng.shuffle(&mut library);
                    self.players[q.0 as usize].library = library;
                    self.shuffled += 1;
                }
                Effect::Draw { who: w, n } => {
                    if let Some(q) = who(w) {
                        for _ in 0..self.amount(&at, n) {
                            self.draw(q);
                        }
                    }
                }
                // CR 500.7: added one at a time, each taken before those
                // added earlier.
                Effect::ExtraTurns { who: w, n } => {
                    if let Some(q) = who(w) {
                        for _ in 0..n {
                            self.turns.add_turn(q);
                        }
                    }
                }
                // CR 500.8; an added main phase is a postcombat one (CR
                // 505.1a). "After this main phase" outside one adds none:
                // Relentless Assault's ruling (2025-09-19), "only if it
                // resolves during a main phase", and Seize the Day's.
                Effect::AdditionalPhases { after, .. }
                    if after == lower::AfterPhase::ThisMainPhase
                        && !self.turns.phase().is_main() => {}
                Effect::AdditionalPhases { phases, .. } => {
                    let kinds: Vec<plan::PhaseKind> = phases
                        .iter()
                        .map(|p| match p {
                            lower::AddedPhase::Combat => plan::PhaseKind::Combat,
                            lower::AddedPhase::Main => plan::PhaseKind::PostcombatMain,
                        })
                        .collect();
                    self.turns.add_phases(&kinds);
                }
                // CR 614.10a: each skip is spent on one occurrence.
                Effect::Skip { who: w, what, n } => {
                    if let Some(q) = who(w) {
                        for _ in 0..n {
                            self.turns.owe_skip(q, what);
                        }
                    }
                }
                // CR 121.2c: the active player's draws, then each other
                // player's in turn order, of those still in the game.
                Effect::EachDraws { n } => {
                    let count = self.players.len();
                    let drawing: Vec<PlayerId> = (0..count)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % count) as u8))
                        .filter(|q| !self.player(*q).left)
                        .collect();
                    for q in drawing {
                        for _ in 0..n {
                            self.draw(q);
                        }
                    }
                }
                // CR 701.17a, 701.17b: from the top, as many as there are.
                // A card the engine doesn't know stays hidden in the
                // graveyard until a line names it.
                // The cards milled are bound where an instruction after
                // reads them, in their graveyard. One a replacement put in
                // another public zone would still be found there (CR
                // 701.17c), which no reader looks in yet: every
                // replacement of a card put into a graveyard is refused.
                Effect::Mill { who: w, n, into } => {
                    let Some(q) = who(w) else { continue };
                    let n = self.amount(&at, n) as usize;
                    let milled = self.mill(q, n);
                    if let Some(into) = into {
                        at.found.insert(into, milled);
                    }
                }
                Effect::EachOpponentMills(n) => {
                    let milling = self.opponents_in_game(p);
                    if milling.len() > 1 {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an ability")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "each of several opponents milling",
                                "each of several opponents mills, which a log prints a line \
                                 apiece for and the replay doesn't read as one instruction's yet",
                            ),
                        });
                        return;
                    }
                    for q in milling {
                        self.mill(q, n as usize);
                    }
                }
                Effect::Discard {
                    who: w,
                    n,
                    into,
                    random,
                } => {
                    let Some(q) = who(w) else { continue };
                    let count = (n as usize).min(self.player(q).hand.len());
                    if count > 0 {
                        self.waiting = Waiting::Discard {
                            player: q,
                            count,
                            random,
                            then: Some((resume, into)),
                        };
                        return;
                    }
                }
                Effect::EachDiscards {
                    whose,
                    n,
                    into,
                    random,
                } => {
                    // CR 101.4: in APNAP order; one with an empty hand has
                    // nothing to choose (CR 101.3).
                    let players = self.players.len();
                    let choosers: Vec<(PlayerId, usize)> = (0..players)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % players) as u8))
                        .filter(|q| match whose {
                            lower::Discarding::Opponents => *q != p,
                            lower::Discarding::Each => true,
                        })
                        .filter(|q| !self.player(*q).left)
                        .map(|q| (q, (n as usize).min(self.player(q).hand.len())))
                        .filter(|(_, count)| *count > 0)
                        .collect();
                    if !choosers.is_empty() {
                        self.waiting = Waiting::EachDiscards {
                            choosers,
                            random,
                            chosen: Vec::new(),
                            into,
                            resume,
                        };
                        return;
                    }
                    at.found.insert(into, Vec::new());
                }
                // CR 701.9a: only a card still in that hand is discarded.
                // Lowered only under `IfChosen`, so the slot holds the
                // card chosen.
                Effect::DiscardFound { who: w, card } => {
                    let Some(q) = who(w) else { continue };
                    let chosen = at
                        .found
                        .get(&card)
                        .expect("a card chosen from a hand, bound under IfChosen");
                    let cards: Vec<CardId> = chosen
                        .iter()
                        .copied()
                        .filter(|c| self.player(q).hand.contains(c))
                        .collect();
                    self.discard(q, &cards);
                }
                Effect::ExileGraveyard { who: w, into } => {
                    let Some(q) = who(w) else { continue };
                    let left = self.players[q.0 as usize].graveyard.take_all();
                    let cards = self.left_graveyard(q, left);
                    at.found.insert(into, cards.clone());
                    let linked = (!matches!(at.what, Instructions::Spell { .. }))
                        .then_some(at.object)
                        .flatten();
                    for c in cards {
                        self.put_in_exile(c);
                        // CR 607.2a: linked to the permanent whose ability
                        // exiled it.
                        if let Some(source) = linked {
                            self.exiled_with.insert(c, source);
                        }
                    }
                }
                Effect::ExileGraveyards { whose, into } => {
                    let exiled: Vec<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left)
                        .collect();
                    let mut cards: Vec<CardId> = Vec::new();
                    for q in exiled {
                        let left = self.players[q.0 as usize].graveyard.take_all();
                        cards.extend(self.left_graveyard(q, left));
                    }
                    at.found.insert(into, cards.to_vec());
                    let linked = (!matches!(at.what, Instructions::Spell { .. }))
                        .then_some(at.object)
                        .flatten();
                    for c in cards {
                        self.put_in_exile(c);
                        // CR 607.2a: linked to the permanent whose ability
                        // exiled it.
                        if let Some(source) = linked {
                            self.exiled_with.insert(c, source);
                        }
                    }
                }
                Effect::ExileFromHand(whose) => {
                    // CR 101.4: in APNAP order; one with no card in hand
                    // has nothing to choose (CR 101.3).
                    let n = self.players.len();
                    let choosers: Vec<PlayerId> = (0..n)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % n) as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left && !self.player(*q).hand.is_empty())
                        .collect();
                    if !choosers.is_empty() {
                        self.waiting = Waiting::ExileFromHand {
                            choosers,
                            chosen: Vec::new(),
                            resume,
                        };
                        return;
                    }
                }
                // CR 701.68a, 608.2d: its controller chooses as it
                // resolves; with no creature, nothing is done (CR 609.3).
                Effect::Blight(n) => {
                    if !self.blightable(p).is_empty() {
                        self.waiting = Waiting::Blight {
                            player: p,
                            spell: at.what.card(),
                            n,
                            resume,
                        };
                        return;
                    }
                }
                // CR 608.2d, 609.3: with nothing tapped to untap, no choice.
                Effect::UntapUpTo { n, on } => {
                    if n > 0 && !self.untappable(&at, &on).is_empty() {
                        self.waiting = Waiting::UntapUpTo {
                            player: p,
                            n,
                            on,
                            resume,
                        };
                        return;
                    }
                }
                Effect::RevealChoose {
                    who: w,
                    filter,
                    may,
                    then,
                } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::ChooseFromHand {
                        chooser: p,
                        whose: q,
                        filter,
                        may,
                        then,
                        resume,
                    };
                    return;
                }
                // CR 119.3.
                Effect::LoseLife { who: w, n } => {
                    let n = self.amount(&at, n);
                    if let Some(q) = who(w) {
                        self.lose_life(q, n);
                    }
                }
                Effect::EachLosesLife { whose, n } => {
                    let n = self.amount(&at, n);
                    let losing: Vec<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left)
                        .collect();
                    for q in losing {
                        self.lose_life(q, n);
                    }
                }
                Effect::GainLife { who: w, n } => {
                    let n = self.amount(&at, n);
                    if let Some(q) = who(w) {
                        self.gain_life(q, n);
                    }
                }
                Effect::EachGainsLife { whose, n } => {
                    let n = self.amount(&at, n);
                    let gaining: Vec<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left)
                        .collect();
                    for q in gaining {
                        self.gain_life(q, n);
                    }
                }
                Effect::GetEnergy { who: w, n } => {
                    let n = self.amount(&at, n);
                    if let Some(q) = who(w) {
                        let p = &mut self.players[q.0 as usize];
                        p.energy += n;
                        p.energy_gotten += n;
                    }
                }
                // CR 119.5: the difference gained or lost, so what
                // replaces a gain applies (CR 614.1a).
                Effect::LifeTotalBecomes { who: w, n } => {
                    if let Some(q) = who(w) {
                        let now = i64::from(self.player(q).life);
                        let to = i64::from(n);
                        if to > now {
                            self.gain_life(q, (to - now) as u32);
                        } else {
                            self.lose_life(q, (now - to) as u32);
                        }
                    }
                }
                // CR 119.5, 608.2h: each counted once, first, then each
                // the difference gained or lost.
                Effect::EachLifeTotalBecomes(n) => {
                    let totals: Vec<(PlayerId, u32)> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| !self.player(*q).left)
                        .map(|q| {
                            let them = Resuming {
                                player: Some(q),
                                ..at.clone()
                            };
                            (q, self.amount(&them, n.clone()))
                        })
                        .collect();
                    for (q, to) in totals {
                        let now = i64::from(self.player(q).life);
                        let to = i64::from(to);
                        if to > now {
                            self.gain_life(q, (to - now) as u32);
                        } else {
                            self.lose_life(q, (now - to) as u32);
                        }
                    }
                }
                // CR 702.12b.
                Effect::Destroy(on) => {
                    let os = self.objects_on(&at, &on);
                    self.destroy(&os);
                }
                Effect::Exile { on, into } => {
                    let mut exiled = Vec::new();
                    // A card in a graveyard, which isn't an object the
                    // battlefield knows.
                    if let lower::On::One(Obj::Target(s)) = on {
                        if let Some(Target::Card(c)) = at.targets[s] {
                            for q in 0..self.players.len() {
                                let left = self.players[q].graveyard.take_card(c);
                                self.left_graveyard(PlayerId(q as u8), left);
                            }
                            self.put_in_exile(c);
                            exiled.push(c);
                        }
                    }
                    for o in self.objects_on(&at, &on) {
                        if let Some(perm) = self.permanents.get(&o) {
                            let card = perm.card;
                            self.leave_battlefield(o, Zone::Exile);
                            exiled.push(card);
                        }
                    }
                    // CR 400.7j: the cards it moved to exile, which other
                    // parts of the effect can find there.
                    if let Some(into) = into {
                        at.found.insert(
                            into,
                            exiled
                                .iter()
                                .copied()
                                .filter(|c| self.exile.contains(c))
                                .collect(),
                        );
                    }
                    // CR 607.2a: what an ability of a permanent's exiles
                    // is linked to that permanent, for an ability of its
                    // that reads "exiled with".
                    if let (Some(source), false) =
                        (at.object, matches!(at.what, Instructions::Spell { .. }))
                    {
                        for c in exiled {
                            if self.exile.contains(&c) {
                                self.exiled_with.insert(c, source);
                            }
                        }
                    }
                }
                // CR 610.3a–b: once its source has left, the event it
                // waits for has happened, and nothing moves.
                Effect::ExileUntilLeaves(on) => {
                    let Some(source) = at.object else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a spell")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "ExileUntilLeaves with no source",
                                "exiles until its source leaves the battlefield, and the \
                                 instruction has no source there",
                            ),
                        });
                        return;
                    };
                    if !self.permanents.contains_key(&source) {
                        continue;
                    }
                    for o in self.objects_on(&at, &on) {
                        if let Some(perm) = self.permanents.get(&o) {
                            let card = perm.card;
                            self.leave_battlefield(o, Zone::Exile);
                            if self.exile.contains(&card) {
                                self.exiled_with.insert(card, source);
                                self.exiled_until
                                    .insert(card, (source, ExiledFrom::Battlefield));
                            }
                        }
                    }
                }
                // CR 701.3a–b: an Equipment moves onto a creature it could
                // equip, never itself or as a creature (CR 301.5c), nor
                // onto one with protection from it (CR 702.16d); onto
                // anything else it doesn't move. Anything else that isn't
                // an Aura or a Fortification doesn't move either.
                Effect::Attach { what, to } => {
                    // CR 301.5c: an Equipment can't equip more than one
                    // creature; which of several tokens made it goes on is
                    // its controller's choice, which the game doesn't ask.
                    if let Obj::Made(s) = to {
                        if at.objects.get(&s).is_some_and(|made| made.len() > 1) {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "Attach to one of several tokens made",
                                    "attaches to the token it made where it made several",
                                ),
                            });
                            return;
                        }
                    }
                    let (Some(what), Some(to)) = (self.named(&at, what), self.named(&at, to))
                    else {
                        continue;
                    };
                    let all = self.characteristics();
                    let (Some(w), Some(t)) = (all.get(&what), all.get(&to)) else {
                        continue;
                    };
                    // CR 701.3b: onto what it is already on, the effect does
                    // nothing.
                    if self.battlefield.objects[&what].attached_to == Some(to) {
                        continue;
                    }
                    // CR 301.6: a Fortification moves onto a land it could
                    // fortify, by rules the game doesn't follow: not "doesn't
                    // move". Onto anything else it doesn't (CR 301.5b), unless
                    // it is an Equipment too. An Aura attaching itself is
                    // refused as its card is read (`lower::card`), and an
                    // Equipment an effect made an Aura enchants nothing it
                    // is on, so is put into its graveyard (CR 704.5m).
                    if w.subtypes.contains(&Subtype::Other("Fortification".into()))
                        && t.is(CardType::Land)
                    {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "Attach of a Fortification",
                                "attaches a Fortification to a land, which the game doesn't \
                                 follow",
                            ),
                        });
                        return;
                    }
                    let equips = w.subtypes.contains(&Subtype::Other("Equipment".into()))
                        && !w.is(CardType::Creature)
                        && t.is(CardType::Creature)
                        && !t.protected_from(w);
                    if equips && what != to {
                        self.battlefield.attach(what, to);
                    }
                }
                Effect::BecomesSaddled(ref on) => {
                    for o in self.objects_on(&at, on) {
                        if let Some(perm) = self.permanents.get_mut(&o) {
                            perm.saddled = true;
                        }
                    }
                }
                Effect::Tap(ref on) | Effect::Untap(ref on) => {
                    let tapped = matches!(e, Effect::Tap(_));
                    for o in self.objects_on(&at, on) {
                        if tapped {
                            self.tap(o);
                        } else {
                            self.untap(o);
                        }
                    }
                }
                Effect::ChooseFromGraveyard { filter, into } => {
                    let graveyard: Vec<CardId> = self.player(p).graveyard.iter().copied().collect();
                    // A card the game can't read the characteristics of may
                    // be one the filter matches, so what there is to
                    // choose from isn't known.
                    if graveyard
                        .iter()
                        .any(|c| self.known(*c).and_then(|k| k.printed.as_ref()).is_none())
                    {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a card chosen from a graveyard holding a hidden card",
                                "chooses a card of some kind from a graveyard holding a card \
                                 the game can't read, hidden or with a type line it can't read",
                            ),
                        });
                        return;
                    }
                    let cards: Vec<CardId> = graveyard
                        .into_iter()
                        .filter(|c| {
                            self.known(*c)
                                .and_then(|k| k.printed.as_ref())
                                .is_some_and(|ch| filter.matches(ch))
                        })
                        .collect();
                    // CR 608.2d: with one or none, there is nothing to
                    // choose.
                    if cards.len() <= 1 {
                        at.found.insert(into, cards);
                    } else {
                        self.waiting = Waiting::ChooseAmong {
                            player: p,
                            cards,
                            n: 1,
                            into,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::ChosenFromGraveyardToHand(slot) => {
                    // zero: a slot nothing was bound to holds no card.
                    for c in at.found.get(&slot).cloned().unwrap_or_default() {
                        let owner = self.owner(c);
                        if !self.players[owner.0 as usize].graveyard.contains(&c) {
                            continue;
                        }
                        // CR 903.9b: its owner may put it into the command
                        // zone instead, which isn't asked.
                        if self.cards[c.0 as usize].commander {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a commander put into a hand",
                                    "puts a commander into its owner's hand, which its owner may replace",
                                ),
                            });
                            return;
                        }
                        let left = self.players[owner.0 as usize].graveyard.take_card(c);
                        self.left_graveyard(owner, left);
                        self.players[owner.0 as usize].hand.push_back(c);
                        self.returned += 1;
                    }
                }
                // CR 608.2b: a target that has left the graveyard is
                // illegal, and the card isn't moved. A commander may go to
                // the command zone instead (CR 903.9b), a choice the engine
                // doesn't ask: refused, as from the battlefield.
                Effect::FromGraveyardToHand(slots) => {
                    // An empty "up to" slot, or a target that has left,
                    // is no card to move (CR 608.2b).
                    let cards: Vec<CardId> = slots
                        .iter()
                        .filter_map(|s| match at.targets[*s] {
                            Some(Target::Card(c)) => Some(c),
                            _ => None,
                        })
                        .filter(|c| self.player(self.owner(*c)).graveyard.contains(c))
                        .collect();
                    if cards.iter().any(|c| self.cards[c.0 as usize].commander) {
                        self.unknowable.borrow_mut().get_or_insert_with(|| {
                            Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a commander put into a hand",
                                    "puts a commander into its owner's hand, which its owner may replace",
                                ),
                            }
                        });
                        continue;
                    }
                    // All from one graveyard, the hand's owner's (lowered
                    // so): one event.
                    let mut by_owner: BTreeMap<PlayerId, Vec<CardId>> = BTreeMap::new();
                    for c in cards {
                        by_owner.entry(self.owner(c)).or_default().push(c);
                    }
                    for (owner, cards) in by_owner {
                        let left = self.players[owner.0 as usize]
                            .graveyard
                            .take(|c| cards.contains(c));
                        for c in self.left_graveyard(owner, left) {
                            self.players[owner.0 as usize].hand.push_back(c);
                            self.returned += 1;
                        }
                    }
                }
                // CR 608.2b: an empty "up to" slot is no card to move, and
                // a target that has left the graveyard isn't taken from
                // it. A commander may go to the command zone instead (CR
                // 903.9b), which isn't asked: refused, as from the
                // battlefield.
                Effect::FromGraveyardToLibrary(slot, end) => {
                    let Some(Target::Card(c)) = at.targets[slot] else {
                        continue;
                    };
                    let owner = self.owner(c);
                    if self.cards[c.0 as usize].commander {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a commander put into a library",
                                    "puts a commander into a library, which its owner may replace",
                                ),
                            });
                        continue;
                    }
                    let left = self.players[owner.0 as usize].graveyard.take(|x| *x == c);
                    for c in self.left_graveyard(owner, left) {
                        self.put_in_library(&[c], end == lower::End::Top);
                    }
                }
                // CR 400.7: a source that has left the battlefield is
                // no longer the permanent that would have become prepared.
                Effect::BecomesPrepared => {
                    let Some(o) = at.object else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a card")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "BecomesPrepared of no permanent",
                                "says its source becomes prepared where it has no permanent \
                                 as its source",
                            ),
                        });
                        return;
                    };
                    if self.permanents.contains_key(&o) {
                        self.prepare(o);
                    }
                }
                Effect::SelfFromGraveyardToHand => {
                    let card = at.what.card();
                    let owner = self.owner(card);
                    if self.players[owner.0 as usize].graveyard.contains(&card) {
                        let left = self.players[owner.0 as usize].graveyard.take_card(card);
                        self.left_graveyard(owner, left);
                        self.players[owner.0 as usize].hand.push_back(card);
                    }
                }
                // No longer in its graveyard: it has entered, and the arm
                // runs again as the instructions resume, or it left.
                Effect::SelfFromGraveyardToBattlefield { tapped } => {
                    let card = at.what.card();
                    if !self.player(self.owner(card)).graveyard.contains(&card) {
                        self.entered();
                        continue;
                    }
                    // CR 101.2: a lock saying it can't enter leaves it there.
                    match self.cant_enter_from_graveyard(card) {
                        Ok(false) => {}
                        Ok(true) => {
                            self.entered();
                            continue;
                        }
                        Err(r) => {
                            self.halted = Some(r);
                            return;
                        }
                    }
                    if let Some(r) =
                        self.refuse_from_graveyard(card, p, "SelfFromGraveyardToBattlefield")
                    {
                        self.halted = Some(r);
                        return;
                    }
                    let owner = self.owner(card);
                    let left = self.players[owner.0 as usize].graveyard.take_card(card);
                    self.left_graveyard(owner, left);
                    self.entering.get_or_insert_with(Vec::new);
                    self.enter(card, p, tapped, Then::Resume(Box::new(here)));
                    return;
                }
                // CR 508.4, 508.4d, 802.2: its owner puts it onto the
                // battlefield attacking a defending player, each of the
                // attacking player's opponents still in the game, and it
                // is unblocked. Which of several it attacks is its
                // owner's choice, which the game doesn't ask yet.
                Effect::SelfFromExileAttacking => {
                    let card = at.what.card();
                    if !self.exile.contains(&card) {
                        continue;
                    }
                    let owner = self.owner(card);
                    let defending: BTreeSet<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| *q != self.active && !self.player(*q).left)
                        .collect();
                    let how = self.entering(card, owner);
                    let tapped = how.tapped;
                    let chooses = defending.len() > 1
                        || how.chooses()
                        || self.chooses_as_enters(card, owner)
                        || self.as_copy(card, owner).is_some();
                    if chooses {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .card(card)
                                .expect("a card in exile is known")
                                .name
                                .clone(),
                            refusal: Unrunnable::new(
                                "SelfFromExileAttacking with a choice as it enters",
                                "puts a card from exile onto the battlefield attacking, and \
                                 which defending player it attacks or how it enters is a \
                                 choice the game can't stop for there",
                            ),
                        });
                        return;
                    }
                    self.exile.keep(|c| *c != card);
                    self.exiled_with.remove(&card);
                    self.entering.get_or_insert_with(Vec::new);
                    self.arrive(card, owner, tapped);
                    // A refused arrival entered nothing.
                    if self.halted.is_some() {
                        self.entered();
                        return;
                    }
                    if let Some(q) = defending.first() {
                        let id = *self
                            .entering
                            .as_ref()
                            .and_then(|b| b.last())
                            .expect("it just entered");
                        self.enter_attacking(id, owner, *q);
                    }
                    self.entered();
                }
                // CR 400.7e: the trigger finds the card its source became
                // in the graveyard, and none it became later. It enters
                // under its owner's control (CR 702.93a) with the counter
                // on it as it enters (CR 122.6), and what it is now applying
                // as it enters too, before anything looks at it entering
                // (CR 611.2e).
                Effect::ReturnDied { counter, ops } => {
                    let card = at.what.card();
                    let owner = self.owner(card);
                    let still = self.died_card_still(&at);
                    // CR 101.2: a card a lock says can't enter stays.
                    let locked = match still.then(|| self.cant_enter_from_graveyard(card)) {
                        Some(Err(r)) => {
                            self.halted = Some(r);
                            return;
                        }
                        Some(Ok(locked)) => locked,
                        None => false,
                    };
                    if still && !locked {
                        let how = self.entering(card, owner);
                        let tapped = how.tapped;
                        let copies = self
                            .as_copy(card, owner)
                            .is_some_and(|(_, of)| !of.is_empty());
                        let refuse = |node: &str, why: &str| Rejected::Refused {
                            card: self
                                .card(card)
                                .expect("a card in a graveyard is known")
                                .name
                                .clone(),
                            refusal: Unrunnable::new(node.to_string(), why.to_string()),
                        };
                        if copies || how.chooses() || self.chooses_as_enters(card, owner) {
                            self.halted = Some(refuse(
                                "ReturnDied of a card with a choice as it enters",
                                "returns a card that has a choice to make as it enters, which \
                                 the game can't carry what it returns with through yet",
                            ));
                            return;
                        }
                        // CR 205.1a: a subtype of no set the engine knows may
                        // be of a card type the return sets it to lose, and an
                        // Aura's is a choice of what it enchants (CR 303.4f).
                        if self
                            .runs_of(card)
                            .lowered
                            .chars
                            .subtypes
                            .iter()
                            .any(|s| matches!(s, Subtype::Other(_)))
                        {
                            self.halted = Some(refuse(
                                "ReturnDied of a card with a subtype of no set",
                                "returns a card with a subtype the game knows no set of, which \
                                 may be an Aura's or go with a card type it loses",
                            ));
                            return;
                        }
                        let left = self.players[owner.0 as usize].graveyard.take_card(card);
                        self.left_graveyard(owner, left);
                        let outer = self.entering.is_some();
                        let before = self.entering.get_or_insert_with(Vec::new).len();
                        self.arrive_with(card, owner, tapped, None, None, counter.map(|c| (c, 1)));
                        let arrived = self.entering.as_ref().and_then(|b| b.get(before)).copied();
                        if let (Some(id), false) = (arrived, ops.is_empty()) {
                            self.battlefield.resolve([id], ops);
                        }
                        if !outer {
                            self.entered();
                        }
                    }
                }
                // A commander may go to the command zone instead (CR
                // 903.9b), a choice the engine doesn't ask: refused, as
                // for a library.
                Effect::ToOwnersHand(on) => {
                    for o in self.objects_on(&at, &on) {
                        let Some(perm) = self.permanents.get(&o) else {
                            continue;
                        };
                        if self.cards[perm.card.0 as usize].commander {
                            self.unknowable.borrow_mut().get_or_insert_with(|| {
                                Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a commander put into a hand",
                                        "puts a commander into its owner's hand, which its owner may replace",
                                    ),
                                }
                            });
                            continue;
                        }
                        self.leave_battlefield(o, Zone::Hand);
                    }
                }
                // CR 400.3: its owner's library, whoever controls it. A
                // commander may go to the command zone instead (CR
                // 903.9b), a choice the engine doesn't ask: refused.
                Effect::ToOwnersLibrary(on, end) => {
                    for o in self.objects_on(&at, &on) {
                        let Some(perm) = self.permanents.get(&o) else {
                            continue;
                        };
                        if self.cards[perm.card.0 as usize].commander {
                            self.unknowable.borrow_mut().get_or_insert_with(|| {
                                Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a commander put into a library",
                                        "puts a commander into a library, which its owner may replace",
                                    ),
                                }
                            });
                            continue;
                        }
                        self.leave_battlefield(o, Zone::Library(end));
                    }
                }
                // CR 608.2d, 400.3: the permanent's owner chooses the end
                // of their library as it resolves; one no longer there is
                // an illegal target, left alone (CR 608.2b).
                Effect::ToOwnersLibraryOwnersChoice(on) => {
                    if let Some((o, perm)) = self
                        .objects_on(&at, &on)
                        .into_iter()
                        .find_map(|o| self.permanents.get(&o).map(|p| (o, p.card)))
                    {
                        if self.cards[perm.0 as usize].commander {
                            self.unknowable.borrow_mut().get_or_insert_with(|| {
                                Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a commander put into a library",
                                        "puts a commander into a library, which its owner may replace",
                                    ),
                                }
                            });
                        } else {
                            self.waiting = Waiting::TopOrBottom {
                                player: self.owner(perm),
                                spell: at.what.card(),
                                object: o,
                                resume,
                            };
                            return;
                        }
                    }
                }
                // CR 701.21a: only a permanent its controller controls.
                // One instruction's sacrifices are one event (CR 603.2c):
                // "sacrifice them" of the tokens one instruction made.
                Effect::Sacrifice(on) => {
                    let chars = self.characteristics();
                    let began = self.begin_together();
                    for o in self.objects_on(&at, &on) {
                        if chars[&o].controller == p {
                            self.sacrifice(o);
                        }
                    }
                    self.end_together(began);
                }
                // CR 701.21a: the player sacrifices their own.
                Effect::SacrificeChosen {
                    who: w,
                    n,
                    filter,
                    into,
                } => {
                    let Some(q) = who(w) else {
                        // CR 508.5: the player it attacked, even once
                        // removed from combat, which the engine doesn't
                        // remember.
                        self.unknowable.borrow_mut().get_or_insert_with(|| {
                            Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a sacrifice by no player",
                                "names a player to sacrifice the engine can't find: a target gone, \
                                 or the defending player of a creature no longer attacking",
                            ),
                        }
                        });
                        continue;
                    };
                    let Some(filter) = self.sacrificed_by(&at, &filter) else {
                        continue;
                    };
                    // Asked even when every one of them goes, as many
                    // as they can (CR 101.3), so who chose is the player's.
                    let legal = self.sacrificable(q, &filter);
                    let count = self.amount(&at, n).min(legal.len() as u32);
                    if count == 0 {
                        // None sacrificed is none to name (CR 609.3).
                        if let Some(s) = into {
                            at.objects.insert(s, Vec::new());
                        }
                        continue;
                    }
                    self.waiting = Waiting::Sacrifice {
                        player: q,
                        spell: at.what.card(),
                        count,
                        filter,
                        then: match into {
                            Some(s) => AfterSacrifice::Binding(resume, s),
                            None => AfterSacrifice::Resolving(resume),
                        },
                    };
                    return;
                }
                // CR 101.4: each chooses in APNAP order, then all
                // sacrifice at once. One player with a choice to make is
                // that player's sacrifice alone; several, choices the
                // engine doesn't hold apart from the sacrifice yet.
                Effect::EachSacrifices { whose, n, filter } => {
                    let seats = self.players.len();
                    let choosers: Vec<(PlayerId, u32)> = (0..seats)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % seats) as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left)
                        .map(|q| {
                            let legal = self.sacrificable(q, &filter).len() as u32;
                            (q, self.amount(&at, n.clone()).min(legal))
                        })
                        .filter(|(_, count)| *count > 0)
                        .collect();
                    match choosers.as_slice() {
                        [] => continue,
                        [(q, count)] => {
                            self.waiting = Waiting::Sacrifice {
                                player: *q,
                                spell: at.what.card(),
                                count: *count,
                                filter,
                                then: AfterSacrifice::Each(resume),
                            };
                            return;
                        }
                        _ => {
                            self.unknowable
                                .borrow_mut()
                                .get_or_insert_with(|| Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a sacrifice by several players at once",
                                        "has more than one player choose what to sacrifice, \
                                         which the game can't hold apart from the sacrifice yet",
                                    ),
                                });
                            continue;
                        }
                    }
                }
                // CR 608.2d: its controller chooses as it resolves, as
                // many as they control (CR 609.3).
                Effect::ReturnChosen { n, filter } => {
                    let legal = self.sacrificable(p, &filter);
                    let count = self.amount(&at, n).min(legal.len() as u32);
                    if count == 0 {
                        continue;
                    }
                    self.waiting = Waiting::ReturnToHand {
                        player: p,
                        spell: at.what.card(),
                        returned: lower::Returned::Permanents(count, filter),
                        then: AfterReturn::Resolving(Box::new(resume)),
                    };
                    return;
                }
                // CR 701.71a: a Jace planeswalker token of its
                // controller's, made with 0 loyalty if there is none, gets
                // the counters.
                Effect::EmpowerJace { n, token } => {
                    let n = self.amount(&at, n);
                    let jaces = |game: &Self| -> Vec<ObjectId> {
                        game.characteristics()
                            .iter()
                            .filter(|(id, c)| {
                                c.controller == p
                                    && c.is(CardType::Planeswalker)
                                    && c.subtypes.contains(&Subtype::Other("Jace".into()))
                                    && game.battlefield.objects[*id].token
                            })
                            .map(|(id, _)| *id)
                            .collect()
                    };
                    if jaces(self).is_empty() {
                        let name = self
                            .face_name(at.what.card())
                            .unwrap_or("an instruction")
                            .to_string();
                        if self.refuse_doubled_token(p, &name) {
                            return;
                        }
                        self.entering.get_or_insert_with(Vec::new);
                        self.cards.push_back(CardEntry {
                            owner: p,
                            commander: false,
                            made: Made::Token,
                            face: Face::of((*token).clone()),
                            copy: None,
                        });
                        let card = CardId(self.cards.len() as u32 - 1);
                        self.arrive_with(card, p, false, None, None, None);
                        self.created += 1;
                        self.entered();
                        if self.halted.is_some() {
                            return;
                        }
                    }
                    let jace = match jaces(self).as_slice() {
                        [one] => *one,
                        // CR 609.3: none to choose, none gets the counters.
                        [] => continue,
                        // The player's choice among several, which the
                        // engine doesn't ask yet.
                        _ => {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("a spell")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "empower Jace choosing among Jace tokens",
                                    "the game can't choose which of several Jace planeswalker \
                                     tokens empower Jace puts its counters on yet (CR 701.71a)",
                                ),
                            });
                            return;
                        }
                    };
                    self.put_counters(at.controller, jace, Counter::loyalty(), n);
                }
                // CR 701.14b: one gone, no longer a creature or an illegal
                // target (no object then), and neither fights. Each power
                // is read before either deals damage, all of it dealt at
                // once, a negative power as 0 (CR 107.1b).
                Effect::Fight { a, b } => {
                    let (Some(x), Some(y)) = (self.object(&at, a), self.object(&at, b)) else {
                        continue;
                    };
                    let all = self.characteristics();
                    let (cx, cy) = (all[&x].clone(), all[&y].clone());
                    if !cx.is(CardType::Creature) || !cy.is(CardType::Creature) {
                        continue;
                    }
                    // CR 701.14c: a creature fighting itself deals twice
                    // its power to itself, one event of damage, which two
                    // dealings would trigger on twice.
                    if x == y {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a creature fighting itself",
                                "the game can't deal a creature's fight with itself as one \
                                 event of damage yet (CR 701.14c)",
                            ),
                        });
                        return;
                    }
                    let power = |c: &Chars| c.pt.map(|pt| pt.power.max(0) as u32);
                    let (Some(px), Some(py)) = (power(&cx), power(&cy)) else {
                        self.refuse_reading(&at, "power");
                        continue;
                    };
                    let by_x = self.deal(
                        Some(&cx),
                        self.object_dealt_from(Some(x)),
                        cx.controller,
                        &[(Target::Object(y), px)],
                    );
                    let by_y = self.deal(
                        Some(&cy),
                        self.object_dealt_from(Some(y)),
                        cy.controller,
                        &[(Target::Object(x), py)],
                    );
                    self.damaged_this_way = Some(
                        by_x.objects
                            .keys()
                            .chain(by_y.objects.keys())
                            .copied()
                            .collect(),
                    );
                    self.damage_triggers(by_x, Some(x), false, cx.controller);
                    self.damage_triggers(by_y, Some(y), false, cy.controller);
                }
                Effect::Amass { of, n, token } => {
                    let n = self.amount(&at, n);
                    let army = Subtype::Creature("Army".into());
                    let armies = |game: &Self| -> Vec<ObjectId> {
                        game.characteristics()
                            .iter()
                            .filter(|(_, c)| {
                                c.controller == p
                                    && c.is(CardType::Creature)
                                    && c.subtypes.contains(&army)
                            })
                            .map(|(id, _)| *id)
                            .collect()
                    };
                    if armies(self).is_empty() {
                        let name = self
                            .face_name(at.what.card())
                            .unwrap_or("an instruction")
                            .to_string();
                        if self.refuse_doubled_token(p, &name) {
                            return;
                        }
                        self.entering.get_or_insert_with(Vec::new);
                        self.cards.push_back(CardEntry {
                            owner: p,
                            commander: false,
                            made: Made::Token,
                            face: Face::of((*token).clone()),
                            copy: None,
                        });
                        let card = CardId(self.cards.len() as u32 - 1);
                        self.arrive_with(card, p, false, None, None, None);
                        self.created += 1;
                        self.entered();
                        if self.halted.is_some() {
                            return;
                        }
                    }
                    let chosen = match armies(self).as_slice() {
                        [one] => *one,
                        // CR 609.3: none to choose, none gets the counters.
                        [] => continue,
                        // The player's choice among several, which the
                        // engine doesn't ask yet.
                        _ => {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("a spell")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "amass choosing among Army creatures",
                                    "the game can't choose which of several Army creatures \
                                     amass puts its counters on yet (CR 701.47a)",
                                ),
                            });
                            return;
                        }
                    };
                    self.put_counters(at.controller, chosen, Counter::PlusOne, n);
                    // "If it isn't a [subtype], it becomes a [subtype] in
                    // addition to its other types", from now on.
                    if !self.characteristics()[&chosen].subtypes.contains(&of) {
                        self.battlefield.resolve(
                            vec![chosen],
                            vec![model::Op::AddSubtypes(BTreeSet::from([of]))],
                        );
                    }
                }
                // CR 111.2: its creator owns and controls it.
                Effect::Create {
                    who: w,
                    n,
                    token,
                    size,
                    counters,
                    tapped,
                    attacking,
                    into,
                } => {
                    // CR 608.2b: a target player who is no longer a legal
                    // target creates nothing.
                    let Some(p) = who(w) else {
                        continue;
                    };
                    self.entering.get_or_insert_with(Vec::new);
                    // CR 614.1a, 614.5: twice as many for each replacement
                    // doubling the tokens `p` creates.
                    let n = match self.amount(&at, n).checked_shl(self.token_doublings(p)) {
                        Some(n) => n,
                        None => {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "tokens doubled past counting",
                                    "doubles the tokens it creates more times than the game counts",
                                ),
                            });
                            return;
                        }
                    };
                    let mut made = Vec::new();
                    let mut token = token;
                    if let Some(size) = size {
                        let k = i32::try_from(self.amount(&at, size))
                            .expect("a token's size within i32");
                        token.pt = Some(model::pt(k, k));
                    }
                    // CR 122.6: on it as it enters, before anything sees it.
                    let counters = counters.map(|c| (Counter::PlusOne, self.amount(&at, c)));
                    let opponents = || {
                        (0..self.players.len())
                            .map(|q| PlayerId(q as u8))
                            .filter(|q| *q != p && !self.player(*q).left)
                    };
                    let defenders: Vec<Option<PlayerId>> = match attacking {
                        Attacks::No => vec![None],
                        Attacks::EachOpponent => opponents().map(Some).collect(),
                        // CR 508.4: what each attacks is its controller's
                        // choice, and with one defending player, no
                        // planeswalker of theirs and no battle there is
                        // none. Made by another than the attacking player
                        // (CR 506.3b) or outside combat, it enters
                        // attacking nothing (`enter_attacking`); none made,
                        // nothing is chosen (CR 609.3).
                        Attacks::Chosen
                            if n == 0
                                || p != self.active
                                || (self.combat.is_none()
                                    && self.step != Step::BeginningOfCombat) =>
                        {
                            vec![None]
                        }
                        // CR 506.2: the combat phase has an attacking and
                        // a defending player from its first step, but the
                        // engine's combat begins as attackers are declared.
                        Attacks::Chosen if self.combat.is_none() => {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a token created attacking in the beginning of combat step",
                                    "creates a token attacking before attackers are declared",
                                ),
                            });
                            return;
                        }
                        Attacks::Chosen => {
                            let defending: Vec<PlayerId> = opponents().collect();
                            let battle = self
                                .permanents
                                .values()
                                .any(|perm| perm.protector.is_some_and(|q| defending.contains(&q)));
                            let planeswalker = self.characteristics().values().any(|c| {
                                c.is(CardType::Planeswalker) && defending.contains(&c.controller)
                            });
                            if defending.len() > 1 || battle || planeswalker {
                                self.halted = Some(Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a token created attacking with a choice of what it \
                                         attacks",
                                        "creates a token attacking, and what it attacks is a \
                                         choice the game can't stop for there (CR 508.4)",
                                    ),
                                });
                                return;
                            }
                            // With no defending player left, nothing.
                            match defending.first() {
                                Some(q) => vec![Some(*q)],
                                None => vec![None],
                            }
                        }
                    };
                    for defender in defenders {
                        for _ in 0..n {
                            self.cards.push_back(CardEntry {
                                owner: p,
                                commander: false,
                                made: Made::Token,
                                face: Face::of((*token).clone()),
                                copy: None,
                            });
                            let card = CardId(self.cards.len() as u32 - 1);
                            let before = self.entering.as_ref().map(Vec::len);
                            self.arrive_with(card, p, tapped, None, None, counters.clone());
                            if self.halted.is_some() {
                                return;
                            }
                            self.created += 1;
                            // One that didn't enter is no object made, and
                            // "it" names nothing of it.
                            let entered = self.entering.as_ref().map(Vec::len) > before;
                            if let Some(id) = self
                                .entering
                                .as_ref()
                                .and_then(|b| b.last())
                                .copied()
                                .filter(|_| entered)
                            {
                                made.push(id);
                                if let Some(q) = defender {
                                    self.enter_attacking(id, p, q);
                                }
                            } else if defender.is_some() {
                                unreachable!("a token made attacking entered");
                            }
                        }
                    }
                    self.entered();
                    if let Some(into) = into {
                        at.objects.insert(into, made);
                    }
                }
                Effect::CreateCopyOfCard(except) => {
                    self.create_copy_of_card(&at, &except);
                    if self.halted.is_some() {
                        return;
                    }
                }
                // CR 111.1, 707.2: each token has the copiable values of
                // the object as it is now; one gone is no copy (CR 111.12).
                Effect::CreateCopy {
                    n,
                    of,
                    tapped,
                    into,
                } => {
                    let n = self.amount(&at, n);
                    let Some(of) = self.object(&at, of).filter(|_| n > 0) else {
                        continue;
                    };
                    let name = self
                        .face_name(at.what.card())
                        .unwrap_or("an instruction")
                        .to_string();
                    if self.refuse_doubled_token(p, &name) {
                        return;
                    }
                    let card = self.permanents[&of].card;
                    // CR 707.2, 708.2a: a face-down permanent's copiable
                    // values are the face-down 2/2's, which no token here
                    // is made of.
                    let Some(copied) = self.copiable(of) else {
                        self.halted = Some(Rejected::Refused {
                            card: self.face_name(at.what.card()).unwrap_or("a spell").to_string(),
                            refusal: Unrunnable::new(
                                "a token copy of a face-down permanent",
                                "the game can't make a token of a face-down permanent's values (CR 708.2a)",
                            ),
                        });
                        return;
                    };
                    // CR 707.8a: a token copy of a double-faced permanent
                    // has both faces, which a token here can't; CR 723.2b:
                    // nor a preparation card's prepare spell.
                    let entry = &self.cards[card.0 as usize];
                    if entry.copy.is_none() {
                        let refusal = match &entry.face {
                            Face::Two(two, _) if two.layout == TwoFaced::Prepare => {
                                Some(Unrunnable::new(
                                    "a token copy of a preparation card",
                                    "the game can't make a token with a prepare spell (CR 723.2b)",
                                ))
                            }
                            Face::Two(..) => Some(Unrunnable::new(
                                "a token copy of a double-faced permanent",
                                "the game can't make a token copy of a double-faced permanent (CR 707.8a)",
                            )),
                            _ => None,
                        };
                        if let Some(refusal) = refusal {
                            self.halted = Some(Rejected::Refused {
                                card: copied.text.name.clone(),
                                refusal,
                            });
                            return;
                        }
                    }
                    self.entering.get_or_insert_with(Vec::new);
                    let mut made = Vec::new();
                    for _ in 0..n {
                        self.cards.push_back(CardEntry {
                            owner: p,
                            commander: false,
                            made: Made::Token,
                            face: Face::One(Arc::clone(&copied)),
                            copy: None,
                        });
                        let card = CardId(self.cards.len() as u32 - 1);
                        self.arrive(card, p, tapped);
                        // A refused arrival entered nothing.
                        if self.halted.is_some() {
                            self.entered();
                            return;
                        }
                        self.created += 1;
                        made.push(
                            *self
                                .entering
                                .as_ref()
                                .and_then(|b| b.last())
                                .expect("it just entered"),
                        );
                    }
                    self.entered();
                    at.objects.insert(into, made);
                }
                // CR 701.6a: a countered spell goes to its owner's
                // graveyard; an ability only leaves the stack.
                // CR 701.6a, 614.1a: Memory Lapse's card put elsewhere
                // than the graveyard it would go to.
                Effect::CounterInstead { slot, to } => {
                    if let Some(Target::Spell(c)) = at.targets[slot] {
                        // CR 903.9b: a commander put into a hand or library
                        // its owner may put into the command zone instead,
                        // a choice the game doesn't ask.
                        let into_hand_or_library = matches!(
                            to,
                            lower::Countered::LibraryTop | lower::Countered::OwnersHand
                        );
                        if into_hand_or_library && self.cards[c.0 as usize].commander {
                            self.unknowable
                                .borrow_mut()
                                .get_or_insert_with(|| Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a commander countered into a hand or library",
                                        "puts a countered commander into its owner's hand or \
                                         library, which its owner may replace",
                                    ),
                                });
                            continue;
                        }
                        if let Some(via) = self.counter_spell(c, at.what.card()) {
                            self.off_the_stack_to(c, via, None, Some(to));
                        }
                    }
                }
                Effect::Counter(slot) => match at.targets[slot] {
                    Some(Target::Spell(c)) => {
                        if let Some(via) = self.counter_spell(c, at.what.card()) {
                            self.off_the_stack(c, via, None);
                        }
                    }
                    Some(Target::Ability(n)) => {
                        let on_stack = self.stack.iter().position(|x| {
                            matches!(x, StackObject::Ability { seq, .. }
                                | StackObject::Trigger { seq, .. }
                                | StackObject::Speed { seq, .. } if *seq == n)
                        });
                        if let Some(k) = on_stack {
                            self.stack.remove(k);
                        }
                    }
                    _ => {}
                },
                // CR 601.2d, 120.3: each target dealt its share at once, a
                // target illegal now none (CR 608.2b).
                Effect::DamageDivided { slots, .. } => {
                    let shares = match at.what {
                        Instructions::Spell { card, .. } => self.divided.get(&card).cloned(),
                        _ => None,
                    };
                    let Some(shares) = shares else {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "damage divided with no division announced",
                                    "divides damage as it wasn't cast, or inside another \
                                     instruction, where the game announces no division",
                                ),
                            });
                        continue;
                    };
                    let hits: Vec<(Target, u32)> = slots
                        .iter()
                        .zip(shares)
                        .filter_map(|(s, k)| match at.targets[*s] {
                            Some(t @ (Target::Object(_) | Target::Player(_))) => Some((t, k)),
                            // zero: a target illegal now, or none chosen, is dealt none (CR 608.2b).
                            None | Some(Target::Nothing) => None,
                            // Its slots are permanents' or any target's (`lower`, CR
                            // 115.4), never these.
                            Some(t @ (Target::Spell(_) | Target::Ability(_) | Target::Card(_))) => {
                                unreachable!(
                                    "damage divided among permanents and players, not {t:?}"
                                )
                            }
                        })
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damage_triggers(hit, by, false, at.controller);
                }
                Effect::Damage {
                    to: DamageTo::Each(f),
                    n,
                } => {
                    let n = self.amount(&at, n);
                    let hits: Vec<(Target, u32)> = self
                        .objects_on(&at, &lower::On::Each(f))
                        .into_iter()
                        .map(|o| (Target::Object(o), n))
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damaged_this_way = Some(hit.objects.keys().copied().collect());
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // Volcanic Salvo's "to each of up to two target creatures
                // and/or planeswalkers": each legal target dealt it at once
                // (CR 608.2f), an illegal one none (CR 608.2b) and an
                // empty slot none (CR 115.6).
                Effect::Damage {
                    to: DamageTo::Targets(slots),
                    n,
                } => {
                    let n = self.amount(&at, n);
                    let hits: Vec<(Target, u32)> = slots
                        .iter()
                        .filter_map(|s| match at.targets[*s] {
                            Some(t @ Target::Object(_)) => Some((t, n)),
                            // zero: a target illegal now, or none chosen, is dealt none (CR 608.2b).
                            None | Some(Target::Nothing) => None,
                            // Its slots are permanents' (`lower`'s `several_targets`).
                            Some(
                                t @ (Target::Player(_)
                                | Target::Spell(_)
                                | Target::Ability(_)
                                | Target::Card(_)),
                            ) => unreachable!("damage to target permanents, not {t:?}"),
                        })
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damaged_this_way = Some(hit.objects.keys().copied().collect());
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // Earthquake's "to each creature without flying and each
                // player": all dealt by one instruction at once (CR 120.2b,
                // 608.2f).
                Effect::Damage {
                    to:
                        DamageTo::EachAnd {
                            permanents,
                            players,
                        },
                    n,
                } => {
                    let n = self.amount(&at, n);
                    let mut hits: Vec<(Target, u32)> = self
                        .objects_on(&at, &lower::On::Each(permanents))
                        .into_iter()
                        .map(|o| (Target::Object(o), n))
                        .collect();
                    hits.extend(
                        (0..self.players.len())
                            .map(|q| PlayerId(q as u8))
                            .filter(|q| !self.player(*q).left)
                            // CR 102.2, 806.1: every other player, as the engine
                            // plays no teams.
                            .filter(|q| players == lower::Players::Every || *q != at.controller)
                            .map(|q| (Target::Player(q), n)),
                    );
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damaged_this_way = Some(hit.objects.keys().copied().collect());
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // "Deals damage to each player equal to twice the number
                // of nonbasic lands that player controls": each counted
                // for themselves, all dealt by one instruction at once
                // (CR 120.2b, 120.3a).
                Effect::Damage {
                    to: to @ (DamageTo::EachPlayer | DamageTo::EachOpponent),
                    n,
                } => {
                    let hits: Vec<(Target, u32)> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| !self.player(*q).left)
                        // CR 102.2, 806.1: its controller's opponents, every
                        // other player, as the engine plays no teams.
                        .filter(|q| to == DamageTo::EachPlayer || *q != at.controller)
                        .map(|q| {
                            let them = Resuming {
                                player: Some(q),
                                ..at.clone()
                            };
                            (Target::Player(q), self.amount(&them, n.clone()))
                        })
                        .collect();
                    let source = self.source_of(&at);
                    let hit =
                        self.deal(source.as_ref(), self.dealt_from(&at), at.controller, &hits);
                    let by = at.object.filter(|o| self.permanents.contains_key(o));
                    self.damaged_this_way = Some(hit.objects.keys().copied().collect());
                    self.damage_triggers(hit, by, false, at.controller);
                }
                // CR 120.2b, 608.2h: dealt by the object it names, as it is
                // now or last existed, and controlled by its controller then.
                // A target illegal now deals nothing (CR 608.2b).
                Effect::DamageFrom { from, to, n } => {
                    if let lower::Obj::Target(s) = from {
                        if matches!(at.targets[s], None | Some(Target::Nothing)) {
                            continue;
                        }
                    }
                    let Some(source) = self.now_or_last(&at, from) else {
                        self.refuse_reading(&at, "damage source");
                        continue;
                    };
                    let to = self.dealt_to(&at, p, to);
                    let n = self.amount(&at, n);
                    if let Some(to) = to {
                        let dealer = self.object_dealt_from(self.named(&at, from));
                        let hit = self.deal(Some(&source), dealer, source.controller, &[(to, n)]);
                        let by = self
                            .named(&at, from)
                            .filter(|o| self.permanents.contains_key(o));
                        self.damage_triggers(hit, by, false, source.controller);
                    }
                }
                Effect::Damage { to, n } => {
                    // An illegal target is dealt none (CR 608.2b).
                    self.damaged_this_way = Some(Vec::new());
                    let to = match to {
                        DamageTo::Each(_)
                        | DamageTo::EachPlayer
                        | DamageTo::EachOpponent
                        | DamageTo::EachAnd { .. }
                        | DamageTo::Targets(_) => {
                            unreachable!("dealt above")
                        }
                        to => self.dealt_to(&at, p, to),
                    };
                    let n = self.amount(&at, n);
                    if let Some(to) = to {
                        let source = self.source_of(&at);
                        let hit = self.deal(
                            source.as_ref(),
                            self.dealt_from(&at),
                            at.controller,
                            &[(to, n)],
                        );
                        let by = at.object.filter(|o| self.permanents.contains_key(o));
                        self.damaged_this_way = Some(hit.objects.keys().copied().collect());
                        self.damage_triggers(hit, by, false, at.controller);
                    }
                }
                // CR 106.3.
                Effect::AddMana(mana) => self.players[p.0 as usize].pool.add_all(&mana),
                // CR 500.5: kept as each step of this combat ends. With no
                // combat there is no "until end of combat" the engine
                // knows the end of.
                Effect::AddManaTimes { each, n } => {
                    let k = self.amount(&at, n);
                    for _ in 0..k {
                        self.players[p.0 as usize].pool.add_all(&each);
                    }
                }
                Effect::KeepManaUntilEndOfCombat { each, n } => {
                    if self.combat.is_none() {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "mana kept until end of combat outside combat",
                                "keeps mana until end of combat while there is no combat",
                            ),
                        });
                        return;
                    }
                    let k = self.amount(&at, n);
                    for _ in 0..k {
                        self.players[p.0 as usize].kept_mana.add_all(&each);
                    }
                }
                Effect::AddManaOf(options) => {
                    self.waiting = Waiting::ChooseMana {
                        player: p,
                        options,
                        resume,
                    };
                    return;
                }
                // CR 603.7a.
                Effect::Delayed {
                    step,
                    next,
                    effects,
                    entered,
                } => self.delayed.push_back(Delayed {
                    source: at.what.card(),
                    controller: p,
                    waits: Waits::Step {
                        step,
                        created: self.turn,
                        next,
                    },
                    program: Program {
                        targets: Vec::new(),
                        effects,
                    },
                    // CR 603.7c, 400.7: the permanent each card became,
                    // if it still is one, as this resolves.
                    objects: {
                        let mut objects = at.objects.clone();
                        for (cards, into) in entered {
                            let became: Vec<ObjectId> = self
                                .permanents
                                .iter()
                                .filter(|(_, perm)| {
                                    at.found.get(&cards).is_some_and(|f| f.contains(&perm.card))
                                })
                                .map(|(o, _)| *o)
                                .collect();
                            objects.insert(into, became);
                        }
                        objects
                    },
                    found: at.found.clone(),
                    exiled: at
                        .found
                        .values()
                        .flatten()
                        .filter(|c| self.exile.contains(c))
                        // Every card is stamped as it goes there (`put_in_exile`).
                        .map(|c| (*c, self.exile_stamps[c]))
                        .collect(),
                    object: at.object,
                    fired: false,
                }),
                // CR 701.66a, 603.7a: one for the land, which a legal target
                // still is (CR 608.2b).
                Effect::WhenDiesOrExiled { on, effects } => {
                    for object in self.objects_on(&at, &on) {
                        self.delayed.push_back(Delayed {
                            source: at.what.card(),
                            controller: p,
                            waits: Waits::DiesOrExiled { object, went: None },
                            program: Program {
                                targets: Vec::new(),
                                effects: effects.clone(),
                            },
                            objects: OrdMap::new(),
                            found: OrdMap::new(),
                            exiled: OrdMap::new(),
                            object: at.object,
                            fired: false,
                        });
                    }
                }
                // CR 603.7a, 608.2b: one for the object, if it is still
                // the one named (a target gone makes none).
                Effect::WhenDiesThisTurn { of, effects } => {
                    if let Some(object) = self.object(&at, of) {
                        self.delayed.push_back(Delayed {
                            source: at.what.card(),
                            controller: p,
                            waits: Waits::DiesThisTurn {
                                object,
                                created: self.turn,
                            },
                            program: Program {
                                targets: Vec::new(),
                                effects,
                            },
                            objects: OrdMap::new(),
                            found: OrdMap::new(),
                            exiled: OrdMap::new(),
                            object: at.object,
                            fired: false,
                        });
                    }
                }
                Effect::ReturnWhatLeftTapped => {
                    let Instructions::Triggered(_, TriggerOf::Delayed(k)) = at.what else {
                        unreachable!("only a delayed trigger's instructions hold it")
                    };
                    let Waits::DiesOrExiled {
                        went: Some(went), ..
                    } = self.delayed[k as usize].waits
                    else {
                        unreachable!("it triggered on its object going there")
                    };
                    if let Err(r) = self.return_what_left(went, p) {
                        self.halted = Some(r);
                        return;
                    }
                }
                // CR 603.12: it triggers on the discard, reveal, sacrifice or
                // blight just made, and
                // waits for the next time a player would receive priority
                // (CR 603.3). Its source and controller are the spell's or
                // ability's as it resolved (CR 603.7d–e).
                Effect::Reflexive(program) => {
                    self.reflexive.push_back((program, at.found.clone()));
                    self.pending.push_back(Pending {
                        source: at.what.card(),
                        object: at.object,
                        ability: TriggerOf::Reflexive(self.reflexive.len() as u32 - 1),
                        controller: p,
                        triggering: None,
                        amount: None,
                        player: None,
                        ordered: false,
                        exiled: None,
                    });
                }
                Effect::MultiplyDamageThisTurn { by } => self.damage_multipliers.push((p, by)),
                Effect::DamageCantBePreventedThisTurn => self.unpreventable = true,
                Effect::PlayersCantGainLifeThisTurn => self.no_life_gain = true,
                // CR 608.2b: a target player who is an illegal target is
                // spared. CR 508.5: the defending player is the one the
                // source attacks, or attacked before it left combat; a
                // source that attacked no one names none the engine knows.
                Effect::CantCastThisTurn(w) => match match w {
                    Who::Defending => at.object.and_then(|o| self.defending(o)),
                    w => who(w),
                } {
                    Some(q) => {
                        self.cant_cast.insert(q);
                    }
                    None if w == Who::Defending => {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a defending player of a source not attacking",
                                "names the defending player of a source that attacked no \
                                 one this combat (CR 508.5)",
                            ),
                        });
                        return;
                    }
                    None => {}
                },
                // CR 702.185a–b: the permanent it was created for, if that
                // is still on the battlefield, which it otherwise leaves
                // alone (CR 603.7c, 400.7); its owner may cast the card
                // once this turn has ended.
                Effect::ExileWarped => {
                    if let Some(perm) = at.object.and_then(|o| self.permanents.get(&o)) {
                        let card = perm.card;
                        self.leave_battlefield(at.object.expect("read above"), Zone::Exile);
                        if self.exile.contains(&card) {
                            self.may_play.insert(
                                card,
                                MayPlay {
                                    player: self.owner(card),
                                    given: self.turn,
                                    lands: false,
                                    until: lower::ExiledFor::AsLongAs,
                                    any_type: false,
                                    warped: true,
                                    source: None,
                                },
                            );
                        }
                    }
                }
                // CR 608.2b: a target gone is left alone; the object, as it
                // is now, is the one the effect watches (CR 400.7).
                Effect::ExileIfDiesThisTurn(of) => {
                    if let Some(of) = self.object(&at, of) {
                        self.exile_if_dies.push(of);
                    }
                }
                Effect::PreventAllCombatDamageThisTurn => self.combat_damage_prevented = true,
                // CR 400.7: each object as it is now.
                Effect::DoesntUntapNext(on) => {
                    let objects = self.objects_on(&at, &on);
                    self.untap_skipped.extend(objects);
                }
                // Each object the damage just before was dealt to, which
                // the lowering puts right after it, whatever it is now: a
                // planeswalker that is a creature by the time it would
                // die is exiled too (CR 613.1d).
                Effect::ExileIfDealtDamageDiesThisTurn => {
                    let Some(damaged) = self.damaged_this_way.take() else {
                        unreachable!("lowered right after an instruction dealing damage")
                    };
                    self.exile_if_creature_dies.extend(damaged);
                }
                // CR 400.7: the object as it is now, none if it has left
                // (a target gone, CR 608.2b), as `ExileIfDiesThisTurn`.
                Effect::CantBeBlockedThisTurn(of) => {
                    if let Some(of) = self.object(&at, of) {
                        self.cant_be_blocked.push(of);
                    }
                }
                Effect::CantBlockThisTurn(of) => {
                    if let Some(of) = self.object(&at, of) {
                        self.cant_block.push(of);
                    }
                }
                // CR 702.39a: "this combat", so with the combat.
                Effect::MustBlock { blocker, attacker } => {
                    if let (Some(b), Some(a)) =
                        (self.object(&at, blocker), self.object(&at, attacker))
                    {
                        if let Some(combat) = self.combat.as_mut() {
                            combat.must_block.push_back((b, a));
                        }
                    }
                }
                Effect::PreventCombatDamage { of, to, by } => {
                    if let Some(of) = self.object(&at, of) {
                        self.shields.push(Shield {
                            of,
                            to,
                            by,
                            combat_only: true,
                        });
                    }
                }
                // CR 615.3, 514.2: a shield until the turn ends, on the object
                // as it is now (CR 400.7).
                Effect::PreventDamageTo(of) => {
                    if let Some(of) = self.object(&at, of) {
                        self.shields.push(Shield {
                            of,
                            to: true,
                            by: false,
                            combat_only: false,
                        });
                    }
                }
                Effect::Scry(n) => {
                    let cards: Vec<CardId> = self
                        .player(p)
                        .library
                        .iter()
                        .take(n as usize)
                        .copied()
                        .collect();
                    if !cards.is_empty() {
                        self.waiting = Waiting::Scry {
                            player: p,
                            cards,
                            resume,
                        };
                        return;
                    }
                    // CR 701.22b, 701.22d: scry 0 is no event; scry 1
                    // from an empty library is one, nothing moved.
                    if n > 0 {
                        self.trigger_on(Event::Looked(p, lower::Looked::Scried));
                    }
                }
                // An empty library has nothing to look at, and nothing to
                // ask.
                Effect::Surveil(n) => {
                    let cards: Vec<CardId> = self
                        .player(p)
                        .library
                        .iter()
                        .take(n as usize)
                        .copied()
                        .collect();
                    if !cards.is_empty() {
                        self.waiting = Waiting::Surveil {
                            player: p,
                            cards,
                            resume,
                        };
                        return;
                    }
                    // CR 701.25c, 701.25d, as scry's.
                    if n > 0 {
                        self.trigger_on(Event::Looked(p, lower::Looked::Surveilled));
                    }
                }
                Effect::RemoveAllCounters { on, counter } => {
                    for o in self.objects_on(&at, &on) {
                        let n = self.counters_on(o, &counter);
                        self.battlefield.remove_counters(o, &counter, n);
                    }
                }
                // CR 609.3: as many as it has, if fewer.
                Effect::RemoveCounters { on, counter, n } => {
                    for o in self.objects_on(&at, &on) {
                        self.battlefield.remove_counters(o, &counter, n);
                    }
                }
                Effect::PutCounters { on, counter, n } => {
                    let n = self.amount(&at, n);
                    for o in self.objects_on(&at, &on) {
                        self.put_counters(at.controller, o, counter.clone(), n);
                    }
                }
                Effect::PutCountersEach { on, counters } => {
                    for o in self.objects_on(&at, &on) {
                        self.put_counters_at_once(at.controller, o, counters.clone());
                    }
                }
                Effect::Endure { on, n, .. } => {
                    // CR 701.63b: endure 0 does nothing.
                    if self.amount(&at, n) == 0 {
                        continue;
                    }
                    let Some(controller) = self.now_or_last(&at, on).map(|c| c.controller) else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "endure by no permanent",
                                "tells a permanent to endure that it can't find, on the \
                                 battlefield or as it last existed, so who would choose is unknown",
                            ),
                        });
                        return;
                    };
                    // CR 701.63a, 608.2h: a permanent gone can take no counters, so
                    // its controller as it last existed makes the token.
                    if self.object(&at, on).is_none() {
                        at = here;
                        at.next.push(0);
                        continue;
                    }
                    self.waiting = Waiting::May {
                        player: controller,
                        at: here,
                    };
                    return;
                }
                Effect::UntilEndOfTurn { on, ops, per } => {
                    let ops = match per {
                        None => ops,
                        Some(per) => {
                            let n = match per {
                                lower::Per::Each(f) => {
                                    let all = self.characteristics();
                                    at.object
                                        .filter(|o| all.contains_key(o))
                                        .map_or(0, |o| self.count(&f, o, &all[&o], &all))
                                }
                                lower::Per::Amount(a) => self.amount(&at, a),
                            } as i32;
                            ops.into_iter()
                                .map(|op| match op {
                                    model::Op::ModifyPt(d) => {
                                        model::Op::ModifyPt(model::pt(d.power * n, d.toughness * n))
                                    }
                                    other => other,
                                })
                                .collect()
                        }
                    };
                    // CR 611.2c: the set it affects fixed as it resolves.
                    let set = self.objects_on(&at, &on);
                    if self.sets_unknown_subtypes(&at, &set, &ops) {
                        continue;
                    }
                    if !set.is_empty() {
                        let t = self.battlefield.resolve(set, ops);
                        self.until_end_of_turn.push(t);
                    }
                }
                Effect::GrantsItself { mut ops, quoted } => {
                    // CR 611.2c: its source as it resolves, or nothing if
                    // that permanent has left.
                    let Some(o) = at.object.filter(|o| self.permanents.contains_key(o)) else {
                        continue;
                    };
                    let card = self.permanents[&o].card;
                    let has = self.characteristics().remove(&o).map(|c| c.abilities);
                    for q in &quoted {
                        // The runs `trigger_on` reads the object's abilities
                        // from.
                        let carried = self
                            .known(card)
                            .and_then(|k| k.runs.as_ref().ok())
                            .and_then(|r| r.lowered.quoted.iter().find(|(had, _)| had == q));
                        let Some(&(_, n)) = carried else {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an ability")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a quoted ability its card doesn't carry",
                                    "grants itself an ability its card's text doesn't quote",
                                ),
                            });
                            return;
                        };
                        // CR 113.2c: a second instance functions on its
                        // own, which one ability in a set can't.
                        if has
                            .as_ref()
                            .is_some_and(|a| a.contains(&model::Ability::Unread(n)))
                        {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an ability")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "a second instance of a granted triggered ability",
                                    "grants a triggered ability to a permanent that has it already (CR 113.2c)",
                                ),
                            });
                            return;
                        }
                        ops.push(model::Op::Grant(model::Ability::Unread(n)));
                    }
                    if self.sets_unknown_subtypes(&at, &[o], &ops) {
                        continue;
                    }
                    self.quoted_on.insert(o, self.printed_up(card));
                    let t = self.battlefield.resolve([o], ops);
                    self.until_end_of_turn.push(t);
                }
                // CR 611.2a, 611.2c: until the game ends.
                Effect::Indefinitely { on, ops } => {
                    let set = self.objects_on(&at, &on);
                    if self.sets_unknown_subtypes(&at, &set, &ops) {
                        continue;
                    }
                    if !set.is_empty() {
                        self.battlefield.resolve(set, ops);
                    }
                }
                Effect::GainControl { who: w, of } => {
                    if w == Who::AnOpponent && self.opponents_in_game(p).len() > 1 {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an ability")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "an opponent chosen among several",
                                "an opponent gains control, and which of several opponents \
                                 is a choice the engine doesn't ask yet",
                            ),
                        });
                        return;
                    }
                    let Some(q) = who(w) else { continue };
                    for o in self.objects_on(&at, &lower::On::One(of)) {
                        self.battlefield
                            .resolve([o], vec![model::Op::SetController(q)]);
                        // CR 302.6: sick again under its new controller.
                        if let Some(perm) = self.permanents.get_mut(&o) {
                            perm.since = self.turn;
                        }
                        self.remove_from_combat(o);
                    }
                }
                Effect::May(w, then) => {
                    let Some(q) = who(w) else { continue };
                    // CR 608.2d: a "may" priced by a sacrifice is offered
                    // only to a player who can pay all of it; one who
                    // can't, can't choose to.
                    // The lowering makes the payer the one asked.
                    if let Some(Effect::SacrificeChosen { n, filter, .. }) = then.first() {
                        let Some(filter) = self.sacrificed_by(&at, filter) else {
                            continue;
                        };
                        let count = self.amount(&at, n.clone());
                        if (self.sacrificable(q, &filter).len() as u32) < count {
                            continue;
                        }
                    }
                    // CR 608.2d: "you may remove a +1/+1 counter from it.
                    // If you do" is no option with fewer counters there,
                    // or it gone.
                    if let Some(Effect::RemoveCounters { on, counter, n }) = then.first() {
                        let from = self.objects_on(&at, on);
                        if from.is_empty()
                            || from.iter().any(|o| self.counters_on(*o, counter) < *n)
                        {
                            continue;
                        }
                    }
                    // CR 701.68b: one who can't put the counters on a
                    // creature they control can't choose to blight.
                    if matches!(then.first(), Some(Effect::Blight(_)))
                        && self.blightable(q).is_empty()
                    {
                        continue;
                    }
                    // CR 608.2d: "you may discard two cards" is no option
                    // with fewer than two in hand.
                    if let Some(Effect::Discard { who: d, n, .. }) = then.first() {
                        if who(*d).is_none_or(|d| self.player(d).hand.len() < *n as usize) {
                            continue;
                        }
                    }
                    // CR 609.3: "you may exile it. If you do" can't be done
                    // with it gone, so isn't offered.
                    if then.contains(&Effect::ExileDied) && !self.died_card_still(&at) {
                        continue;
                    }
                    // CR 701.59b: one unable to collect evidence can't
                    // choose to. A card the "may" exiles before is no
                    // longer there to collect (Lamplight Phoenix's
                    // ruling: it can't pay for its own return).
                    if let Some(k) = then
                        .iter()
                        .position(|e| matches!(e, Effect::CollectEvidence(_)))
                    {
                        let Effect::CollectEvidence(n) = then[k] else {
                            unreachable!("found")
                        };
                        let except = then[..k]
                            .contains(&Effect::ExileDied)
                            .then(|| at.what.card());
                        let (known, hidden) = self.evidence(q, except);
                        let total: u32 = known.iter().map(|(_, mv)| mv).sum();
                        if total < n {
                            if hidden > 0 {
                                self.halted = Some(Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "evidence among cards no one named",
                                        "offers to collect evidence from a graveyard whose \
                                         named cards fall short and whose others' mana values \
                                         are unknown, so whether it can be chosen is unknown",
                                    ),
                                });
                                return;
                            }
                            continue;
                        }
                    }
                    self.waiting = Waiting::May {
                        player: q,
                        at: here,
                    };
                    return;
                }
                Effect::PutFromHand {
                    filter,
                    tapped,
                    mana_value,
                    attacking,
                    into,
                } => {
                    let filter = match mana_value {
                        None => filter,
                        // CR 608.2h: counted now, from the source as it
                        // last existed if it has left.
                        Some((cmp, n)) => {
                            let n = self.amount(&at, n);
                            CardFilter(
                                filter
                                    .0
                                    .into_iter()
                                    .map(|mut f| {
                                        f.0.push(Pred::ManaValue(cmp, n));
                                        f
                                    })
                                    .collect(),
                            )
                        }
                    };
                    self.waiting = Waiting::PutFromHand {
                        player: p,
                        filter,
                        tapped,
                        attacking,
                        into,
                        resume,
                    };
                    return;
                }
                Effect::RevealTop {
                    whose, ref n, into, ..
                }
                | Effect::LookAtTop { whose, ref n, into } => {
                    let n = n.clone();
                    let revealed = matches!(e, Effect::RevealTop { .. });
                    let blind = matches!(e, Effect::RevealTop { blind: true, .. });
                    let Some(q) = who(whose) else { continue };
                    let cards: Vec<CardId> = self
                        .player(q)
                        .library
                        .iter()
                        .take(self.amount(&at, n) as usize)
                        .copied()
                        .collect();
                    at.found.insert(into, cards.clone());
                    let hidden: Vec<CardId> = cards
                        .into_iter()
                        .filter(|c| self.known(*c).is_none())
                        .collect();
                    // A card revealed is seen by all (CR 701.20a), so a
                    // hidden one is named; one looked at stays hidden.
                    if revealed && !hidden.is_empty() {
                        self.waiting = Waiting::Reveal {
                            player: q,
                            cards: hidden,
                            looked: false,
                            blind,
                            resume: at,
                        };
                        return;
                    }
                }
                // The card's own text reveals from the top until a card it
                // names, as discover and cascade spell out for theirs (CR
                // 701.57a, 702.85a): whether the next is revealed turns on
                // what the one before was. A hidden card reached is named
                // first, and the instruction followed again.
                Effect::RevealUntil {
                    whose,
                    ref filter,
                    exile,
                    enters,
                    into,
                    all,
                } => {
                    let Some(q) = who(whose) else { continue };
                    let library: Vec<CardId> = self.player(q).library.iter().copied().collect();
                    let mut revealed = Vec::new();
                    let mut found = None;
                    for c in &library {
                        let Some(known) = self.known(*c) else {
                            self.waiting = Waiting::RevealUntil {
                                player: q,
                                cards: library.clone(),
                                filter: filter.clone(),
                                resume: here,
                            };
                            return;
                        };
                        revealed.push(*c);
                        // One that doesn't match stays where it is, so only
                        // the one found is asked whether it can enter.
                        let matched =
                            known
                                .found_by(filter, false)
                                .and_then(|m| match m && enters {
                                    true => known.found_by(filter, true),
                                    false => Ok(m),
                                });
                        match matched {
                            Ok(false) => {}
                            Ok(true) => {
                                found = Some(*c);
                                break;
                            }
                            Err(refusal) => {
                                self.halted = Some(Rejected::Refused {
                                    card: known.text.name.clone(),
                                    refusal,
                                });
                                return;
                            }
                        }
                    }
                    if exile {
                        // CR 607.2a, as `ExileTop`'s.
                        let linked = (!matches!(at.what, Instructions::Spell { .. }))
                            .then_some(at.object)
                            .flatten();
                        for c in &revealed {
                            self.players[q.0 as usize].library.keep(|x| x != c);
                            self.put_in_exile(*c);
                            if let Some(source) = linked {
                                self.exiled_with.insert(*c, source);
                            }
                        }
                    }
                    at.found.insert(all, revealed);
                    at.found.insert(into, found.into_iter().collect());
                }
                Effect::SeparatePiles { from, into } => {
                    let cards = self.still_in_library(&at, Cards::Bound(from));
                    let opponents: Vec<PlayerId> = (0..self.players.len())
                        .map(|q| PlayerId(q as u8))
                        .filter(|q| *q != p && !self.player(*q).left)
                        .collect();
                    // "An opponent": with several, the controller chooses
                    // which, a choice the game doesn't ask yet; with none
                    // left, no one separates them.
                    let [opponent] = opponents.as_slice() else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a spell")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "SeparatePiles without exactly one opponent",
                                "an opponent separates the piles, and the game asks only \
                                 a game with exactly one",
                            ),
                        });
                        return;
                    };
                    self.waiting = Waiting::SeparatePiles {
                        player: *opponent,
                        cards,
                        into,
                        resume: at,
                    };
                    return;
                }
                Effect::ChoosePile { from, first, into } => {
                    let all = self.still_in_library(&at, Cards::Bound(from));
                    let one = at
                        .found
                        .get(&first)
                        .cloned()
                        .expect("SeparatePiles binds the first pile before ChoosePile");
                    let (a, b): (Vec<CardId>, Vec<CardId>) =
                        all.into_iter().partition(|c| one.contains(c));
                    self.waiting = Waiting::ChoosePile {
                        player: p,
                        piles: [a, b],
                        into,
                        resume: at,
                    };
                    return;
                }
                Effect::BindEach { on, into } => {
                    let matched = self.objects_on(&at, &on);
                    at.objects.insert(into, matched);
                }
                Effect::Gather { from, into } => {
                    let cards = from
                        .iter()
                        .flat_map(|s| at.found.get(s).cloned().unwrap_or_default())
                        .collect();
                    at.found.insert(into, cards);
                }
                Effect::ChooseAmong { from, n, into }
                | Effect::ChooseAmongExiled { from, n, into } => {
                    let cards = if matches!(e, Effect::ChooseAmongExiled { .. }) {
                        at.found
                            .get(&from)
                            .into_iter()
                            .flatten()
                            .copied()
                            .filter(|c| self.exile.contains(c))
                            .collect()
                    } else {
                        self.still_in_library(&at, Cards::Bound(from))
                    };
                    if cards.len() <= n as usize {
                        at.found.insert(into, cards);
                    } else {
                        self.waiting = Waiting::ChooseAmong {
                            player: p,
                            cards,
                            n: n as usize,
                            into,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::ToHand {
                    cards,
                    who: w,
                    from,
                } => {
                    let Some(q) = who(w) else { continue };
                    // "All Elf cards from among them", found in the
                    // graveyard they were milled into (CR 701.17c): a card
                    // there the filter can't be read of may be one.
                    if let (lower::FoundIn::Graveyard, Cards::Matching { from: s, filter }) =
                        (from, &cards)
                    {
                        for c in self.still_found(&at, Cards::Bound(*s), from) {
                            let read = match self.known(c) {
                                Some(k) => k.found_by(filter, false).map(|_| ()),
                                None => Err(Unrunnable::new(
                                    "ToHand of all the milled cards a filter matches, one hidden",
                                    "puts the milled cards a filter matches into a hand, and \
                                     one milled is hidden",
                                )),
                            };
                            if let Err(refusal) = read {
                                self.halted = Some(Rejected::Refused {
                                    card: self.face_name(c).unwrap_or("a hidden card").to_string(),
                                    refusal,
                                });
                                return;
                            }
                        }
                    }
                    // A card milled is none of a commander, which CR
                    // 903.9b's choice would ask of: every way one goes
                    // into a library is refused ("a commander put into a
                    // library"), so none is milled.
                    for c in self.still_found(&at, cards, from) {
                        let owner = self.owner(c);
                        if from == lower::FoundIn::Graveyard {
                            let left = self.players[owner.0 as usize].graveyard.take_card(c);
                            self.left_graveyard(owner, left);
                            self.returned += 1;
                        }
                        self.players[owner.0 as usize].library.keep(|x| *x != c);
                        self.exile.keep(|x| *x != c);
                        self.players[q.0 as usize].hand.push_back(c);
                    }
                }
                // CR 701.20a–b: any number of the cards of their hand the
                // filter matches, none too, revealed where they are.
                Effect::RevealFromHand { filter, into } => {
                    let cards: Vec<CardId> = self.player(p).hand.iter().copied().collect();
                    self.waiting = Waiting::ChooseMatching {
                        player: p,
                        up_to: cards.len() as u32,
                        cards,
                        filter,
                        total_mana_value: None,
                        enters: false,
                        reveals: true,
                        into,
                        hands: Vec::new(),
                        hands_up_to: None,
                        must: false,
                        resume: at,
                    };
                    return;
                }
                Effect::ChooseMatching {
                    from,
                    found_in,
                    must,
                    up_to,
                    filter,
                    total_mana_value,
                    enters,
                    reveals,
                    into,
                } => {
                    let cards = self.still_found(&at, Cards::Bound(from), found_in);
                    self.waiting = Waiting::ChooseMatching {
                        player: p,
                        cards,
                        up_to,
                        filter,
                        total_mana_value,
                        enters,
                        reveals,
                        into,
                        hands: Vec::new(),
                        hands_up_to: None,
                        must,
                        resume: at,
                    };
                    return;
                }
                Effect::ExileOnePerType { from, into } => {
                    let cards = self.still_in_library(&at, Cards::Bound(from));
                    if cards
                        .iter()
                        .any(|c| self.known(*c).and_then(|k| k.printed.as_ref()).is_none())
                    {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a spell")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "ExileOnePerType of a hidden card",
                                "exiles a card of each card type from among cards the game \
                                 doesn't know the types of, hidden or with a type line it \
                                 can't read",
                            ),
                        });
                        return;
                    }
                    if cards.is_empty() {
                        at.found.insert(into, Vec::new());
                        continue;
                    }
                    self.waiting = Waiting::ExileOnePerType {
                        player: p,
                        cards,
                        into,
                        resume: at,
                    };
                    return;
                }
                Effect::PutFromHands {
                    whose,
                    filter,
                    up_to,
                    into,
                } => {
                    // CR 101.4: in APNAP order. One with no card in hand
                    // has none to choose, and choosing none is the "may"
                    // declined (CR 107.1c).
                    let n = self.players.len();
                    let choosers: Vec<PlayerId> = (0..n)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % n) as u8))
                        .filter(|q| match whose {
                            lower::Whose::Yours => *q == p,
                            lower::Whose::Opponents => *q != p,
                            lower::Whose::Each => true,
                        })
                        .filter(|q| !self.player(*q).left && !self.player(*q).hand.is_empty())
                        .collect();
                    if let Some((q, rest)) = choosers.split_first() {
                        let hand = self.player(*q).hand.len() as u32;
                        self.waiting = Waiting::ChooseMatching {
                            player: *q,
                            cards: self.player(*q).hand.iter().copied().collect(),
                            up_to: up_to.map_or(hand, |n| n.min(hand)),
                            filter,
                            total_mana_value: None,
                            enters: true,
                            reveals: false,
                            into,
                            hands: rest.to_vec(),
                            hands_up_to: up_to,
                            must: false,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::ToLibrary {
                    cards,
                    top,
                    from,
                    order: lower::Arranged::Random,
                } => {
                    let mut cards: Vector<CardId> =
                        self.still_found(&at, cards, from).into_iter().collect();
                    // Lowering puts milled cards only on top, chosen.
                    assert!(
                        from != lower::FoundIn::Graveyard,
                        "cards milled put into a library in a random order"
                    );
                    self.rng.shuffle(&mut cards);
                    let cards: Vec<CardId> = cards.into_iter().collect();
                    self.put_in_library(&cards, top);
                }
                Effect::ToLibrary {
                    cards,
                    top,
                    from,
                    order: lower::Arranged::Chosen,
                } => {
                    let cards = self.still_found(&at, cards, from);
                    // Lluwen's "put a creature or land card from among the
                    // milled cards on top of your library": it leaves the
                    // graveyard it was milled into (CR 701.17c) for its
                    // owner's library (CR 400.3). Several would be arranged
                    // (CR 401.4) while out of the graveyard, which the
                    // game doesn't hold them in.
                    if from == lower::FoundIn::Graveyard {
                        if cards.len() > 1 {
                            self.halted = Some(Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("a card")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "ToLibrary of several milled cards",
                                    "puts several milled cards into a library in an order \
                                     chosen, which the game can't ask yet",
                                ),
                            });
                            return;
                        }
                        for c in &cards {
                            let owner = self.owner(*c);
                            let left = self.players[owner.0 as usize].graveyard.take_card(*c);
                            self.left_graveyard(owner, left);
                        }
                    }
                    match cards.len() {
                        0 => {}
                        1 => self.put_in_library(&cards, top),
                        _ => {
                            self.waiting = Waiting::Arrange {
                                player: p,
                                cards,
                                top,
                                resume: at,
                            };
                            return;
                        }
                    }
                }
                // CR 406.3: exiled face up. A card the engine doesn't
                // know stays hidden to it until a line names it.
                Effect::ExileTop {
                    whose,
                    n,
                    into,
                    face_down,
                } => {
                    let Some(q) = who(whose) else { continue };
                    let n = self.amount(&at, n);
                    let cards: Vec<CardId> = self
                        .player(q)
                        .library
                        .iter()
                        .take(n as usize)
                        .copied()
                        .collect();
                    // CR 607.2a: an ability's exile is linked to its
                    // object's other abilities; a spell's to none.
                    let linked = (!matches!(at.what, Instructions::Spell { .. }))
                        .then_some(at.object)
                        .flatten();
                    for c in &cards {
                        self.players[q.0 as usize].library.keep(|x| x != c);
                        self.put_in_exile(*c);
                        if let Some(source) = linked {
                            self.exiled_with.insert(*c, source);
                        }
                        if face_down {
                            self.exiled_face_down.insert(*c);
                        }
                    }
                    at.found.insert(into, cards);
                }
                // CR 607.2a: the cards still in exile from an exile of
                // this object's, each to its owner's hand (CR 400.7).
                Effect::ExiledWithToHands => {
                    let Some(object) = at.object else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a card")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "ExiledWithToHands with no object",
                                "returns the cards exiled with an object, and the ability \
                                 resolving has none",
                            ),
                        });
                        return;
                    };
                    let cards: Vec<CardId> = self
                        .exile
                        .iter()
                        .copied()
                        .filter(|c| self.exiled_with.get(c) == Some(&object))
                        .collect();
                    for c in cards {
                        self.exile.keep(|x| *x != c);
                        self.exiled_with.remove(&c);
                        self.exiled_face_down.remove(&c);
                        let owner = self.owner(c);
                        self.players[owner.0 as usize].hand.push_back(c);
                    }
                }
                Effect::MayPlayExiled {
                    cards,
                    lands,
                    until,
                    any_type,
                } => {
                    let given = self.turn;
                    // CR 611.2b: "for as long as you control ~" with it gone
                    // or another's never starts: `may_play` offers nothing
                    // while it isn't p's, and a change of control ends it.
                    // Said with no permanent at all, a spell's, it is
                    // refused rather than read as never.
                    let source = match until {
                        lower::ExiledFor::WhileYouControlSource => match at.object {
                            Some(o) => Some(o),
                            None => {
                                self.halted = Some(Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "a permission while you control no permanent",
                                        "lets a card be played for as long as you control an \
                                         object that is no permanent, which says no duration",
                                    ),
                                });
                                return;
                            }
                        },
                        _ => None,
                    };
                    // zero: no exile ran, so no card was exiled this way.
                    for c in at.found.get(&cards).cloned().unwrap_or_default() {
                        if self.exile.contains(&c) {
                            self.may_play.insert(
                                c,
                                MayPlay {
                                    player: p,
                                    given,
                                    lands,
                                    until,
                                    any_type,
                                    warped: false,
                                    source,
                                },
                            );
                        }
                    }
                }
                Effect::ExtraLandsThisTurn(n) => {
                    *self.extra_lands_this_turn.entry(p).or_default() += n;
                }
                Effect::ToGraveyard { cards, from } => {
                    for c in self.still_found(&at, cards, from) {
                        let owner = self.owner(c);
                        let player = &mut self.players[owner.0 as usize];
                        player.library.keep(|x| *x != c);
                        player.hand.keep(|x| *x != c);
                        let left = match from {
                            lower::FoundIn::Library => Left::Library,
                            lower::FoundIn::Hand => Left::Elsewhere,
                            // Lowering gives a graveyard only cards found in
                            // a library or a hand.
                            lower::FoundIn::Exile | lower::FoundIn::Graveyard => {
                                unreachable!(
                                    "cards found in exile or a graveyard put into a graveyard"
                                )
                            }
                        };
                        self.put_into_graveyard(owner, c, left);
                    }
                }
                Effect::IfAmount { n, cmp, than, .. } => {
                    let holds = match (self.compared(&at, n), self.compared(&at, than)) {
                        (Some(n), Some(than)) => cmp.holds_signed(n, than),
                        // CR 608.2b: an amount of an illegal target can't
                        // be found, and what needs it doesn't happen.
                        _ => false,
                    };
                    if holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::IfControl { control, .. } => {
                    let all = self.characteristics();
                    let n = all
                        .iter()
                        .filter(|(o, c)| {
                            c.controller == p
                                && control.any_of.iter().any(|f| {
                                    f.matches(&Seen {
                                        id: **o,
                                        chars: c,
                                        source: ObjectId(u32::MAX),
                                        source_chars: c,
                                        source_attached_to: None,
                                        source_chosen: None,
                                        token: self.battlefield.objects[*o].token,
                                        counters: &self.battlefield.objects[*o].counters,
                                        tapped: self.permanents.get(*o).map(|p| p.tapped),
                                        attacking: self.battlefield.attacking.contains(*o),
                                        blocking: self.battlefield.blocking.contains(*o),
                                        source_defending: None,
                                    })
                                })
                        })
                        .count();
                    if control.count.holds(n as u32) {
                        at = here;
                        at.next.push(0);
                    }
                }
                // CR 118.12a: they may pay; if they don't, what follows.
                Effect::UnlessLife { who: w, life, .. } => {
                    let Some(q) = who(w) else { continue };
                    let life = self.amount(&at, life);
                    // CR 119.4: with too little life, the rest is followed.
                    if self.player(q).life < life as i32 {
                        at = here;
                        at.next.push(0);
                        continue;
                    }
                    self.waiting = Waiting::PayLifeOr {
                        player: q,
                        life,
                        pays_for: false,
                        at: here,
                    };
                    return;
                }
                // CR 118.12, 119.4: paid only by a player with that much
                // life, and what follows only if it is.
                Effect::MayPayLife { who: w, life, .. } => {
                    let Some(q) = who(w) else { continue };
                    let life = self.amount(&at, life);
                    if self.player(q).life < life as i32 {
                        continue;
                    }
                    self.waiting = Waiting::PayLifeOr {
                        player: q,
                        life,
                        pays_for: true,
                        at: here,
                    };
                    return;
                }
                Effect::ChooseDrawn { n, into } => {
                    let player = self.player(p);
                    let cards: Vec<CardId> = player
                        .hand
                        .iter()
                        .copied()
                        .filter(|c| player.drawn.contains(c))
                        .collect();
                    if cards.len() <= n as usize {
                        at.found.insert(into, cards);
                    } else {
                        self.waiting = Waiting::ChooseAmong {
                            player: p,
                            cards,
                            n: n as usize,
                            into,
                            resume: at,
                        };
                        return;
                    }
                }
                Effect::Nth { from, k, into } => {
                    let card: Vec<CardId> = at
                        .found
                        .get(&from)
                        .and_then(|v| v.get(k))
                        .copied()
                        .into_iter()
                        .collect();
                    at.found.insert(into, card);
                }
                // CR 118.12, 608.2d: paid only if it can be, and what
                // follows only if it is.
                Effect::MayPayMana { who: w, owed, .. } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::PayUnless {
                        player: q,
                        owed,
                        pays_for: true,
                        at: here,
                    };
                    return;
                }
                Effect::FlipCoin { who: w } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::FlipCoin {
                        player: q,
                        at: here,
                    };
                    return;
                }
                Effect::IfWonFlip { won, .. } => match at.paid.as_ref().and_then(|p| p.flip) {
                    Some(w) if w == won => {
                        at = here;
                        at.next.push(0);
                    }
                    Some(_) => {}
                    None => self.refuse_reading(&at, "coin flip"),
                },
                // CR 112.2, 608.3a: the spell is theirs from now on, a
                // permanent spell entering under their control.
                Effect::GainControlOfSpell(slot) => {
                    if let Some(Target::Spell(c)) = at.targets[slot] {
                        for o in self.stack.iter_mut() {
                            if let StackObject::Spell {
                                card, controller, ..
                            } = o
                            {
                                if *card == c {
                                    *controller = p;
                                }
                            }
                        }
                    }
                }
                Effect::MayChooseNewTargets(slot) => {
                    if let Some(Target::Spell(c)) = at.targets[slot] {
                        let targeted = self.stack.iter().any(|o| {
                            matches!(o, StackObject::Spell { card, targets, .. }
                                if *card == c && !targets.is_empty())
                        });
                        if targeted {
                            self.unknowable
                                .borrow_mut()
                                .get_or_insert_with(|| Rejected::Refused {
                                    card: self
                                        .face_name(at.what.card())
                                        .unwrap_or("an instruction")
                                        .to_string(),
                                    refusal: Unrunnable::new(
                                        "new targets for a spell with targets",
                                        "may choose new targets for a spell that has them",
                                    ),
                                });
                        }
                    }
                }
                Effect::PayEnergy { who: w } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::PayEnergy {
                        player: q,
                        at: here,
                    };
                    return;
                }
                Effect::MayPayX {
                    who: w,
                    symbols,
                    base,
                    ..
                } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = Waiting::MayPayX {
                        player: q,
                        symbols,
                        base,
                        at: here,
                    };
                    return;
                }
                Effect::Unless { who: w, cost, .. } => {
                    let Some(q) = who(w) else { continue };
                    self.waiting = match cost {
                        lower::UnlessCost::Mana(owed) => Waiting::PayUnless {
                            player: q,
                            owed,
                            pays_for: false,
                            at: here,
                        },
                        // CR 702.24a, 608.2h: counted as it resolves.
                        lower::UnlessCost::ManaTimes { each, times } => {
                            let n = self.amount(&at, times);
                            Waiting::PayUnless {
                                player: q,
                                owed: each.times(n),
                                pays_for: false,
                                at: here,
                            }
                        }
                        lower::UnlessCost::Discard(filter) => {
                            // With no card to discard, what follows.
                            let (legal, unsure) = self.discardable(q, &filter);
                            if legal.is_empty() && unsure == 0 {
                                at = here;
                                at.next.push(0);
                                continue;
                            }
                            Waiting::DiscardUnless {
                                player: q,
                                filter,
                                at: here,
                            }
                        }
                        lower::UnlessCost::SacrificePower { filter, power } => {
                            // Nor with too little power to sacrifice.
                            let most: u32 = self
                                .sacrificable(q, &filter)
                                .iter()
                                .map(|o| self.power(*o))
                                .sum();
                            if most < power {
                                at = here;
                                at.next.push(0);
                                continue;
                            }
                            Waiting::SacrificeUnless {
                                player: q,
                                filter,
                                power,
                                at: here,
                            }
                        }
                        // CR 118.3: a cost that can't be paid fully isn't,
                        // and what follows is (CR 118.12a).
                        lower::UnlessCost::Return(returned) => {
                            let (count, legal) = self.returnable(q, &returned);
                            if (legal.len() as u32) < count {
                                at = here;
                                at.next.push(0);
                                continue;
                            }
                            Waiting::ReturnUnless {
                                player: q,
                                returned,
                                at: here,
                            }
                        }
                    };
                    return;
                }
                Effect::ChooseName(filter) => {
                    self.waiting = Waiting::ChooseName {
                        player: p,
                        filter,
                        resume,
                    };
                    return;
                }
                Effect::ExileItself => at.exiles_itself = true,
                // CR 701.13a: off the stack, never resolving; a spell gone
                // from it is an illegal target, its slot `None` (CR
                // 608.2b). CR 607.2a: linked to the permanent whose
                // ability exiled it.
                Effect::ExileSpell(slot) => {
                    if let Some(Target::Spell(c)) = at.targets[slot] {
                        let k = self.stack.iter().position(
                            |x| matches!(x, StackObject::Spell { card, .. } if *card == c),
                        );
                        if let Some(k) = k {
                            self.stack.remove(k);
                            self.off_the_stack_exiled(c);
                            if let Some(source) = at.object {
                                self.exiled_with.insert(c, source);
                            }
                        }
                    }
                }
                // CR 608.2g: a card cast as this resolves by a player
                // other than the ability's controller, from exile, which
                // the engine doesn't do yet; none exiled with the source,
                // there is nothing to cast. With no permanent for a source,
                // which card is linked isn't known, and that is refused
                // too.
                Effect::OwnerMayCastExiledWith => {
                    let linked = at.object.is_none_or(|o| {
                        self.exile
                            .iter()
                            .any(|c| self.exiled_with.get(c) == Some(&o))
                    });
                    if linked {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an ability")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "OwnerMayCastExiledWith",
                                "lets the owner of a card exiled with it, who may not be \
                                 the ability's controller, cast that card from exile as \
                                 the ability resolves (CR 608.2g)",
                            ),
                        });
                        return;
                    }
                }
                Effect::FromOutside(filter) => {
                    self.waiting = Waiting::FromOutside {
                        player: p,
                        filter,
                        resume,
                    };
                    return;
                }
                Effect::SearchNamed { whose: w, up_to } => {
                    let Some(q) = who(w) else { continue };
                    let Some(name) = at.name.clone() else {
                        self.refuse_reading(&at, "name chosen");
                        continue;
                    };
                    // A hidden card of their graveyard may be one of the
                    // name, which everyone would see (CR 400.2).
                    let graveyard = (*self.player(q).graveyard).clone();
                    if self.unread(
                        graveyard,
                        self.face_name(at.what.card()).unwrap_or("an instruction"),
                        "a search of a graveyard for cards of a name",
                    ) {
                        continue;
                    }
                    self.waiting = Waiting::SearchNamed {
                        player: p,
                        whose: q,
                        name,
                        up_to,
                        resume,
                    };
                    return;
                }
                Effect::ProtectionFromAColor { on } => {
                    self.waiting = Waiting::ChooseColor {
                        player: p,
                        on,
                        resume,
                    };
                    return;
                }
                // CR 115.7a: another target legal for the spell, as if it
                // were chosen now by the spell's controller, never the spell
                // itself (CR 115.5); with none, the target is unchanged.
                Effect::ChangeTarget(slot) => {
                    let Some(Target::Spell(spell)) = at.targets[slot] else {
                        continue;
                    };
                    let Some((controller, now, x)) = self.stack.iter().find_map(|o| match o {
                        StackObject::Spell {
                            card,
                            controller,
                            targets,
                            x,
                            ..
                        } if *card == spell => Some((*controller, targets.clone(), *x)),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let specs = self.spell_targets(spell);
                    let (Some([spec]), [now]) = (specs.as_deref(), now.as_slice()) else {
                        self.refuse_reading(&at, "one target slot");
                        continue;
                    };
                    let simple = matches!(
                        spec,
                        TargetSpec::Player { .. }
                            | TargetSpec::Permanent(_)
                            | TargetSpec::Any
                            | TargetSpec::AnyOther
                            | TargetSpec::PlayerOrPlaneswalker
                            | TargetSpec::Spell(_)
                            | TargetSpec::SpellWithSingleTarget(_)
                            | TargetSpec::Ability { .. }
                    );
                    if !simple {
                        let card = self
                            .face_name(at.what.card())
                            .unwrap_or("an instruction")
                            .to_string();
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card,
                                refusal: Unrunnable::new(
                                    "a target changed of a kind not yet read again",
                                    "changes a target of a kind (up to one, from a graveyard, \
                                     with mana value X, one of several from one word) whose \
                                     other legal choices the engine doesn't list as it resolves",
                                ),
                            });
                        continue;
                    }
                    let chars = self.spell_chars(spell);
                    let mut options: Vec<Target> = self
                        .legal_targets(spec, controller, chars.as_ref(), None, TargetX::Set(x))
                        .into_iter()
                        .filter(|t| t != now && *t != Target::Spell(spell))
                        .collect();
                    // The spell resolving is on the stack until it is put
                    // into the graveyard as the last of it (CR 608.2n), so
                    // a target it can be, as the rulings on Misdirection
                    // say, though the engine has taken it off already.
                    if let Instructions::Spell { card: own, .. } = at.what {
                        let single =
                            matches!(at.targets.as_slice(), [Some(t)] if *t != Target::Nothing);
                        let fits =
                            |f: &CardFilter| self.spell_chars(own).is_some_and(|c| f.matches(&c));
                        let can = match spec {
                            TargetSpec::Spell(f) => fits(f),
                            TargetSpec::SpellWithSingleTarget(f) => single && fits(f),
                            _ => false,
                        };
                        if can && Target::Spell(own) != *now {
                            options.push(Target::Spell(own));
                        }
                    }
                    if options.is_empty() {
                        continue;
                    }
                    self.waiting = Waiting::ChangeTarget {
                        player: p,
                        spell,
                        options,
                        resume,
                    };
                    return;
                }
                // CR 701.59a: the "may" around it was offered only if it
                // could be done; one nested where that wasn't checked, and
                // can't be done, is refused rather than left unanswerable.
                Effect::CollectEvidence(n) => {
                    let (known, hidden) = self.evidence(p, None);
                    if known.iter().map(|(_, mv)| mv).sum::<u32>() < n {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                if hidden > 0 {
                                    "evidence among cards no one named"
                                } else {
                                    "evidence it can't collect"
                                },
                                "collects evidence where its named cards fall short, not \
                                 offered as a choice the player could decline",
                            ),
                        });
                        return;
                    }
                    self.waiting = Waiting::CollectEvidence {
                        player: p,
                        n,
                        resume,
                    };
                    return;
                }
                // CR 400.7e: the card the dying permanent became, which a
                // card that left the graveyard and came back isn't. Gone,
                // it does nothing (CR 609.3); a "may" around it isn't
                // offered then.
                Effect::ExileDied => {
                    let card = at.what.card();
                    if !self.died_card_still(&at) {
                        continue;
                    }
                    let owner = self.owner(card);
                    let left = self.players[owner.0 as usize].graveyard.take_card(card);
                    self.left_graveyard(owner, left);
                    self.put_in_exile(card);
                }
                // CR 400.7j, 110.2a: the card `ExileDied` exiled in the same
                // "may", which was offered only with it there to exile,
                // under the control of the ability's controller, the one
                // the instruction tells to put it there.
                Effect::ReturnExiledDied { tapped } => {
                    let card = at.what.card();
                    if !self.exile.contains(&card) {
                        continue;
                    }
                    let how = self.entering(card, p);
                    if how.chooses()
                        || self.chooses_as_enters(card, p)
                        || self.as_copy(card, p).is_some()
                    {
                        self.halted = Some(Rejected::Refused {
                            card: self.face_name(card).unwrap_or("a card").to_string(),
                            refusal: Unrunnable::new(
                                "ReturnExiledDied with a choice as it enters",
                                "returns a card from exile that has a choice to make as it \
                                 enters, which the game can't stop for there",
                            ),
                        });
                        return;
                    }
                    self.exile.keep(|c| *c != card);
                    self.exiled_with.remove(&card);
                    let outer = self.entering.is_some();
                    self.entering.get_or_insert_with(Vec::new);
                    self.arrive(card, p, tapped || how.tapped);
                    if !outer {
                        self.entered();
                    }
                }
                // CR 609.7a: chosen as the effect is created, as it
                // resolves. With no legal source there is nothing to
                // choose, and nothing to prevent.
                Effect::PreventNextDamageFromChosen { of } => {
                    let (sources, elsewhere) = self.damage_sources(&of);
                    if sources.is_empty() && elsewhere.is_empty() {
                        continue;
                    }
                    self.waiting = Waiting::ChooseDamageSource {
                        player: p,
                        of,
                        resume,
                    };
                    return;
                }
                // CR 701.20a: seen by all, so a hidden card of it is named;
                // CR 701.20e: looked at, seen by one, named the same.
                Effect::RevealHand(w) | Effect::LookAtHand(w) => {
                    let Some(q) = who(w) else { continue };
                    let hidden: Vec<CardId> = self
                        .player(q)
                        .hand
                        .iter()
                        .copied()
                        .filter(|c| self.known(*c).is_none())
                        .collect();
                    if !hidden.is_empty() {
                        self.waiting = Waiting::Reveal {
                            player: q,
                            cards: hidden,
                            looked: false,
                            // CR 701.20e: shown to the one who looks, and
                            // nothing after reads what they are, so a log
                            // that never prints them leaves them hidden.
                            blind: matches!(e, Effect::LookAtHand(_)),
                            resume,
                        };
                        return;
                    }
                }
                // CR 701.9a: no choice in it, the name chosen.
                Effect::DiscardNamed(w) => {
                    let Some(q) = who(w) else { continue };
                    let cards: Vec<CardId> = self
                        .player(q)
                        .hand
                        .iter()
                        .copied()
                        .filter(|c| {
                            at.name
                                .as_ref()
                                .is_some_and(|n| self.card(*c).is_some_and(|t| t.has_name(n)))
                        })
                        .collect();
                    self.discard(q, &cards);
                    self.discarded += cards.len() as u32;
                }
                Effect::IfNthResolution { n, .. } => {
                    let count = match (resolution_key(at.what), at.object) {
                        (Some(key), Some(o)) => self.resolved_this_turn.get(&(o, key)),
                        _ => None,
                    };
                    let Some(count) = count else {
                        self.halted = Some(Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("a card")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "a count of resolutions of other than a permanent's printed ability",
                                "counts the resolutions of an ability the game doesn't count",
                            ),
                        });
                        return;
                    };
                    if *count == n {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::IfThisTurn { cond, holds, .. } => {
                    // "Another" is other than the ability's source; a
                    // spell, with none, never entered.
                    let held = self.happened_this_turn(&cond, p, at.object);
                    if held == holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::Gifted { .. } => {
                    if matches!(at.what, Instructions::Spell { gift: Some(_), .. }) {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::Kicked { by, was, .. } => {
                    // CR 702.33d: each reads its own keyword's cost, so a
                    // spell cast using teamwork was not kicked.
                    let kicked = match at.what {
                        Instructions::Spell {
                            card, kicked: true, ..
                        } => self
                            .runs_of(card)
                            .optional
                            .as_ref()
                            .is_some_and(|o| by.answered_by(o)),
                        _ => false,
                    };
                    if kicked == was {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::IfCheck { check, holds, .. } => {
                    let held = match check {
                        lower::Check::YourLife(cmp, n) => cmp
                            .holds_signed(i64::from(self.players[p.0 as usize].life), i64::from(n)),
                        // A hidden card in a graveyard is still a card there.
                        lower::Check::CardsInYourGraveyard(count) => {
                            count.holds(self.player(p).graveyard.len() as u32)
                        }
                        lower::Check::YourTurn => self.active == p,
                        lower::Check::YourMainPhase => self.active == p && self.step.is_main(),
                        lower::Check::HasACardInHand(w) => {
                            who(w).is_some_and(|q| !self.player(q).hand.is_empty())
                        }
                        // As `Effect::Sacrifice` reads it.
                        lower::Check::Controls(ref on) => {
                            let chars = self.characteristics();
                            self.objects_on(&at, on)
                                .iter()
                                .any(|o| chars[o].controller == p)
                        }
                        lower::Check::OnTheBattlefield(ref on) => {
                            !self.objects_on(&at, on).is_empty()
                        }
                        lower::Check::ManaSpent(count) => match at.amount {
                            Some(n) => count.holds(n),
                            None => {
                                self.refuse_reading(&at, "mana spent to cast the spell");
                                false
                            }
                        },
                        lower::Check::CastFromGraveyard => match at.what {
                            Instructions::Spell { from_graveyard, .. } => from_graveyard,
                            _ => {
                                self.refuse_reading(&at, "zone it was cast from");
                                false
                            }
                        },
                    };
                    if held == holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::Reveal { cards, into } => {
                    let cards = at.found.get(&cards).cloned().unwrap_or_default();
                    at.found.insert(into, cards.clone());
                    let hidden: Vec<CardId> = cards
                        .into_iter()
                        .filter(|c| self.known(*c).is_none())
                        .collect();
                    // Seen by all, so a hidden one is named (CR 701.20a).
                    if let Some(&c) = hidden.first() {
                        self.waiting = Waiting::Reveal {
                            player: self.owner(c),
                            cards: hidden,
                            looked: true,
                            blind: false,
                            resume: at,
                        };
                        return;
                    }
                }
                // CR 701.27g: only if it hasn't transformed since the
                // ability was put on the stack.
                Effect::Transform => {
                    let side = match at.what {
                        Instructions::Activated(_, of, ..) => of.printed().map(|(p, _)| p),
                        Instructions::Triggered(_, t) => t.printed().map(|(p, _)| p),
                        Instructions::Spell { .. } => None,
                    };
                    if let Some(id) = at.object.filter(|id| {
                        self.permanents.get(id).is_some_and(|perm| {
                            side.is_none_or(|s| self.printed_up(perm.card) == s)
                        })
                    }) {
                        self.transform(id);
                    }
                }
                // CR 707.4: it copies the target while staying the same
                // permanent, nothing entering or leaving.
                Effect::BecomeCopy { of, except } => {
                    let me = at.object.filter(|id| self.permanents.contains_key(id));
                    let copied = self.object(&at, of).and_then(|o| self.copiable(o));
                    if let (Some(id), Some(copied)) = (me, copied) {
                        let printed = match at.what {
                            Instructions::Activated(c, of, ..) => {
                                of.printed().map(|(p, n)| (c, p, n))
                            }
                            Instructions::Triggered(c, t) => t.printed().map(|(p, n)| (c, p, n)),
                            Instructions::Spell { .. } => None,
                        };
                        let this = match printed {
                            Some((c, printed, n)) => self
                                .printed(c, printed)
                                .runs
                                .as_ref()
                                .ok()
                                .and_then(|r| r.lowered.unread_text.get(n as usize))
                                .cloned(),
                            _ => None,
                        };
                        self.become_copy(id, &copied, &except, this.as_deref());
                    }
                }
                // CR 608.2b: the target as it is now; one gone is
                // illegal, and does nothing. A "was" reads one gone as it
                // last existed (CR 608.2h).
                Effect::IfTarget {
                    target,
                    filter,
                    past,
                    ..
                } => {
                    let holds = match at.targets[target] {
                        Some(Target::Spell(c)) => self
                            .spell_chars(c)
                            .is_some_and(|ch| filter.matches_card(&ch)),
                        Some(Target::Object(o)) => self
                            .characteristics()
                            .get(&o)
                            .or(past
                                .then(|| self.last_known.get(&o).map(|l| &l.chars))
                                .flatten())
                            .is_some_and(|ch| filter.matches_card(ch)),
                        // A card from a graveyard, gone on to a public zone:
                        // its own face, what it was there (CR 608.2h).
                        Some(Target::Card(c)) => {
                            let Some(ch) = self.known(c).and_then(|k| k.printed.clone()) else {
                                self.refuse_reading(&at, "card's characteristics");
                                return;
                            };
                            filter.matches_card(&ch)
                        }
                        // zero: a target gone, or none chosen, is no object
                        // to match (CR 608.2b, 115.6)
                        None | Some(Target::Nothing) => false,
                        Some(Target::Player(_) | Target::Ability(_)) => {
                            self.refuse_reading(&at, "type of a player or ability");
                            return;
                        }
                    };
                    if holds {
                        at = here;
                        at.next.push(0);
                    }
                }
                // CR 608.2h: the object as it is if it's still on the
                // battlefield, or as it last existed there.
                Effect::IfTriggering { filter, .. } => {
                    let Some(o) = at.triggering else {
                        self.refuse_reading(&at, "type of a trigger event's object");
                        return;
                    };
                    let chars = self
                        .characteristics()
                        .get(&o)
                        .cloned()
                        .or_else(|| self.last_known.get(&o).map(|l| l.chars.clone()));
                    let Some(chars) = chars else {
                        self.refuse_reading(&at, "type of a trigger event's object");
                        return;
                    };
                    if filter.matches_card(&chars) {
                        at = here;
                        at.next.push(0);
                    }
                }
                // "Otherwise, …": the answer the "if" before it gave, not
                // asked again, since what its instructions did may have
                // changed what the card is (a Phyrexian Metamorph copying).
                Effect::IfCard {
                    otherwise: true, ..
                } => {
                    // After a run of them ("If it's a Bison card, … If
                    // it's a creature card, … Otherwise", Bison Whistle),
                    // the branch where none held: lowering put only "if"s
                    // of the one card right before it.
                    let mut asked = here.next.clone();
                    let mut none = false;
                    while *asked.last().expect("a cursor") > 0 {
                        *asked.last_mut().expect("a cursor") -= 1;
                        match at.held.get(&asked) {
                            Some(false) => none = true,
                            Some(true) => {
                                none = false;
                                break;
                            }
                            None => break,
                        }
                    }
                    if none {
                        at = here;
                        at.next.push(0);
                    }
                }
                // CR 118.12: "if you don't" of the "may" right before.
                Effect::IfDeclined { .. } => {
                    let mut may = here.next.clone();
                    *may.last_mut().expect("a cursor") -= 1;
                    // Answered no, or never asked: one who can't choose
                    // it doesn't do it (CR 608.2d, 701.68b). Lowering
                    // makes its player the controller or the ability's
                    // only target, so one is there to be asked.
                    if at.held.get(&may_answer(&may)) != Some(&true) {
                        at = here;
                        at.next.push(0);
                    }
                }
                // CR 608.2c: "if you do" of a choice, followed only if a
                // card was chosen.
                Effect::IfChosen { card, .. } => {
                    if at.found.get(&card).is_some_and(|c| !c.is_empty()) {
                        at = here;
                        at.next.push(0);
                    }
                }
                Effect::IfCard { card, filter, .. } => {
                    let refuse = |node: &str, why: &str| {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(node, why),
                            });
                    };
                    let holds = match at.found.get(&card).map(Vec::as_slice) {
                        // Nothing found, as a search may find nothing
                        // (CR 701.23b) or a library be empty, is no card
                        // that matches: Thrasios's "Otherwise, draw a card".
                        None | Some([]) => Some(false),
                        Some([c]) => match self.known(*c) {
                            Some(k) => match k.printed.as_ref() {
                                Some(ch) => Some(filter.matches(ch)),
                                None => {
                                    refuse(
                                        "an \"if\" of a card the engine can't read",
                                        "asks what a card is, and its characteristics aren't read",
                                    );
                                    None
                                }
                            },
                            // A hidden card is neither one that matches
                            // nor one that doesn't.
                            None => {
                                refuse(
                                    "an \"if\" of a hidden card",
                                    "asks what a card is, and it is hidden",
                                );
                                None
                            }
                        },
                        // "If an instant card is revealed this way" of
                        // several: whether any is, which nothing lowers.
                        Some(_) => {
                            refuse(
                                "an \"if\" of several cards",
                                "asks what a card is of several cards",
                            );
                            None
                        }
                    };
                    if let Some(h) = holds {
                        let asked = here.next.clone();
                        if h {
                            at = here;
                            at.next.push(0);
                        }
                        at.held.insert(asked, h);
                    }
                }
            }
        }
        self.done(&at)
    }

    /// The cards the instructions resolving have found so far: a search
    /// for "up to two" finds each once (CR 701.23a).
    pub(super) fn found_already(at: &Resuming) -> BTreeSet<CardId> {
        at.found.values().flatten().copied().collect()
    }

    /// The cards an instruction names that are still in a library, where
    /// the instruction found them: one moved since is a new object (CR
    /// 400.7).
    pub(super) fn still_in_library(&self, at: &Resuming, cards: Cards) -> Vec<CardId> {
        self.still_found(at, cards, lower::FoundIn::Library)
    }

    /// The cards an instruction names that are still in the zone `from`
    /// it found them in (CR 400.7).
    pub(super) fn still_found(
        &self,
        at: &Resuming,
        cards: Cards,
        from: lower::FoundIn,
    ) -> Vec<CardId> {
        let bound = |s: Slot| at.found.get(&s).cloned().unwrap_or_default();
        let named = match cards {
            Cards::Bound(s) => bound(s),
            Cards::Rest { of, from } => {
                let of = bound(of);
                bound(from)
                    .into_iter()
                    .filter(|c| !of.contains(c))
                    .collect()
            }
            Cards::Matching { from, filter } => bound(from)
                .into_iter()
                .filter(|c| {
                    self.known(*c)
                        .and_then(|k| k.printed.as_ref())
                        .is_some_and(|ch| filter.matches(ch))
                })
                .collect(),
        };
        named
            .into_iter()
            .filter(|c| {
                let owner = self.player(self.owner(*c));
                match from {
                    lower::FoundIn::Library => owner.library.contains(c),
                    lower::FoundIn::Hand => owner.hand.contains(c),
                    lower::FoundIn::Exile => self.exile.contains(c),
                    lower::FoundIn::Graveyard => owner.graveyard.contains(c),
                }
            })
            .collect()
    }

    /// Put these cards of a library or a hand on the library's top or
    /// bottom, the first topmost (CR 401.4).
    pub(super) fn put_in_library(&mut self, cards: &[CardId], top: bool) {
        for c in cards {
            let owner = self.owner(*c);
            let player = &mut self.players[owner.0 as usize];
            player.library.keep(|x| x != c);
            player.hand.keep(|x| x != c);
        }
        if top {
            for c in cards.iter().rev() {
                let owner = self.owner(*c);
                self.players[owner.0 as usize].library.push_front(*c);
            }
        } else {
            for c in cards {
                let owner = self.owner(*c);
                self.players[owner.0 as usize].library.push_back(*c);
                self.bottomed += 1;
            }
        }
    }

    /// The cards in the graveyards of the players `whose` names, relative
    /// to the instruction's controller.
    pub(super) fn counted_graveyards<'g>(
        &'g self,
        at: &Resuming,
        whose: lower::Whose,
    ) -> impl Iterator<Item = CardId> + 'g {
        let me = at.controller.0 as usize;
        self.players
            .iter()
            .enumerate()
            .filter(move |(q, _)| match whose {
                lower::Whose::Yours => *q == me,
                lower::Whose::Opponents => *q != me,
                lower::Whose::Each => true,
            })
            .flat_map(|(_, player)| player.graveyard.iter().copied())
    }

    /// How much an amount is as the instruction is followed.
    pub(super) fn amount(&self, at: &Resuming, n: lower::Amount) -> u32 {
        match n {
            lower::Amount::N(n) => n,
            lower::Amount::X => match at.what {
                Instructions::Spell { x: Some(x), .. }
                | Instructions::Activated(.., Some(x), _) => x,
                // No cost set it: X chosen as it resolves (CR 107.3f) or
                // 0 for an {X} spell cast without paying it (CR 107.3b),
                // neither of which the engine asks or knows: refused.
                _ => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "an X no cost set",
                                "reads an X that no cost it was cast for set",
                            ),
                        });
                    0
                }
            },
            lower::Amount::CountOf(f) => self.objects_on(at, &lower::On::Each(f)).len() as u32,
            // Bound only by an instruction that ran: none bound is none
            // exiled.
            lower::Amount::PerBound { each, slot } => {
                each * at.found.get(&slot).map_or(0, Vec::len) as u32 // zero: no card was exiled this way
            }
            lower::Amount::PerFound { each, slot, filter } => {
                // A card whose type line the engine can't read is neither
                // a match nor not one: refused, never counted as none.
                let unread = at
                    .found
                    .get(&slot)
                    .into_iter()
                    .flatten()
                    .any(|c| self.known(*c).and_then(|k| k.printed.as_ref()).is_none());
                if unread {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "Amount::PerFound",
                                "counts the cards an instruction bound by what they are, and \
                                 one of them is hidden or has a type line the engine can't read",
                            ),
                        });
                    return 0;
                }
                let matching = at
                    .found
                    .get(&slot)
                    .map(|cards| {
                        cards
                            .iter()
                            .filter(|c| {
                                self.known(**c)
                                    .and_then(|k| k.printed.as_ref())
                                    .is_some_and(|ch| filter.matches(ch))
                            })
                            .count()
                    })
                    .unwrap_or(0);
                each * matching as u32
            }
            lower::Amount::CardsInGraveyards {
                whose,
                named,
                filter,
            } => {
                // Every card counts whatever it is: a hidden one too.
                if named.is_none() && filter == lower::CardFilter(vec![Filter::default()]) {
                    return self.counted_graveyards(at, whose).count() as u32;
                }
                let card = self
                    .face_name(at.what.card())
                    .unwrap_or("an instruction")
                    .to_string();
                if self.unread(
                    self.counted_graveyards(at, whose),
                    &card,
                    "Amount::CardsInGraveyards",
                ) {
                    return 0;
                }
                // A card whose characteristics can't be read may or may not
                // be one the filter matches, so it is refused, never
                // counted as one that doesn't.
                let by_what = filter != lower::CardFilter(vec![Filter::default()]);
                if by_what
                    && self
                        .counted_graveyards(at, whose)
                        .any(|c| self.known(c).is_some_and(|k| k.printed.is_none()))
                {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: card.clone(),
                            refusal: Unrunnable::new(
                                "Amount::CardsInGraveyards of a card the layers can't read",
                                "counts the cards in a graveyard by what they are, and one \
                                 of them has a type line the engine can't read",
                            ),
                        });
                    return 0;
                }
                self.counted_graveyards(at, whose)
                    .filter(|c| {
                        self.known(*c).is_some_and(|k| {
                            named.as_ref().is_none_or(|n| k.text.has_name(n))
                                && k.printed.as_ref().is_some_and(|ch| filter.matches(ch))
                        })
                    })
                    .count() as u32
            }
            lower::Amount::ThatMuch => at.amount.unwrap_or(0),
            // CR 107.1b: an amount below 0 that determines an effect's
            // result is 0.
            lower::Amount::YourLife => self.player(at.controller).life().max(0) as u32,
            lower::Amount::PaidX => match at.paid.as_ref().and_then(|p| p.x) {
                Some(n) => n,
                None => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "an X no payment set",
                                "reads the X of a \"you may pay {X}\" not paid",
                            ),
                        });
                    0
                }
            },
            lower::Amount::EnergyPaid => match at.paid.as_ref().and_then(|p| p.energy) {
                Some(n) => n,
                None => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "energy no payment set",
                                "reads the energy of a \"pay any amount of {E}\" not paid",
                            ),
                        });
                    // zero: refused above; the game stops at the refusal
                    0
                }
            },
            lower::Amount::SpentOnThisSpell { colors } => {
                let Instructions::Spell { card, .. } = at.what else {
                    unreachable!("lowered only of a spell's instructions")
                };
                let spent = self
                    .mana_spent
                    .get(&card)
                    .expect("a spell was put on the stack by `push_spell`, which records it")
                    .mana;
                if colors {
                    spent.colors()
                } else {
                    spent.total()
                }
            }
            lower::Amount::SpellX => {
                let x = match at.object {
                    Some(source) => match self.permanents.get(&source) {
                        Some(p) => Some(self.spell_x.get(&p.card).copied()),
                        None => self.last_known.get(&source).map(|l| l.spell_x),
                    },
                    None => None,
                };
                match x {
                    Some(Some(Some(x))) => x,
                    // zero: no spell became it, and its X off the stack is 0 (CR 107.3g).
                    Some(None) => 0,
                    // Its permanent gone with no last known information (a
                    // player who left took it, CR 800.4a): what it was is
                    // unknown.
                    None => {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "an enters trigger's X of a permanent gone unseen",
                                    "reads the X of the spell its permanent was, which left \
                                     the game with no last known information",
                                ),
                            });
                        // zero: refused above; the game stops at the refusal
                        0
                    }
                    // A spell cast without its X announced: X is 0 if
                    // cast without paying its mana cost (CR 107.3b), but
                    // the engine records neither that nor an alternative
                    // cost's X.
                    Some(Some(None)) => {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "an enters trigger's X of a spell with no X",
                                    "reads the X of the spell it was, cast a way the game \
                                     announces no X for (CR 107.3m)",
                                ),
                            });
                        // zero: refused above; the game stops at the refusal
                        0
                    }
                }
            }
            lower::Amount::CycledX => match at.amount {
                Some(n) => n,
                // A cycling cost with no {X} sets none: its controller
                // would choose one (CR 107.3f), which the engine doesn't
                // ask.
                None => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self
                                .face_name(at.what.card())
                                .unwrap_or("an instruction")
                                .to_string(),
                            refusal: Unrunnable::new(
                                "an X no cycling cost set",
                                "reads the X of a cycling cost with no {X}",
                            ),
                        });
                    0
                }
            },
            lower::Amount::CastSpellManaSpent => match at.amount {
                Some(n) => n,
                None => {
                    self.refuse_reading(at, "the mana spent to cast the spell cast");
                    // zero: refused above; the game stops at the refusal
                    0
                }
            },
            lower::Amount::CastSpellManaValue => match at.amount {
                Some(n) => n,
                None => {
                    self.refuse_reading(at, "the mana value of the spell cast");
                    0
                }
            },
            lower::Amount::Times(k, n) => k * self.amount(at, *n),
            lower::Amount::Plus(n, k) => self.amount(at, *n) + k,
            lower::Amount::ThatPlayerControls(f) => {
                let all = self.characteristics();
                self.objects_on(at, &lower::On::Each(f))
                    .into_iter()
                    .filter(|o| at.player.is_some_and(|q| all[o].controller == q))
                    .count() as u32
            }
            lower::Amount::CountersOnItself(kind) => match at.object {
                Some(o) => self.counters_on(o, &kind),
                None => {
                    self.refuse_reading(at, "counters");
                    0
                }
            },
            lower::Amount::CountersOn(o, kind) => {
                match self.named(at, o).and_then(|id| self.counters_of(id, &kind)) {
                    Some(n) => n,
                    None => {
                        self.refuse_reading(at, "counters");
                        0
                    }
                }
            }
            lower::Amount::AllCountersOnItself => {
                match at.object.and_then(|o| self.all_counters_on(o)) {
                    Some(n) => n,
                    None => {
                        self.refuse_reading(at, "counters");
                        0
                    }
                }
            }
            // CR 107.1b: a negative power or toughness gains or loses no life. One with none, or that the engine has no
            // record of, is refused.
            lower::Amount::PowerOf(o) if self.sacrificed_none(at, o) => 0, // zero: no permanent was sacrificed, so there is no power to count
            lower::Amount::ToughnessOf(o) if self.sacrificed_none(at, o) => 0, // zero: no permanent was sacrificed, so there is no toughness to count
            lower::Amount::PowerOf(o) => match self.now_or_last(at, o).and_then(|c| c.pt) {
                Some(p) => p.power.max(0) as u32,
                None => {
                    self.refuse_reading(at, "power");
                    0
                }
            },
            lower::Amount::ToughnessOf(o) => match self.now_or_last(at, o).and_then(|c| c.pt) {
                Some(p) => p.toughness.max(0) as u32,
                None => {
                    self.refuse_reading(at, "toughness");
                    0
                }
            },
            lower::Amount::TargetCardManaValue(s) => {
                // The card's own face, never the copiable values it took
                // on entering: what it was in the graveyard (CR 608.2h,
                // 707.2).
                let printed = match at.targets.get(s).copied().flatten() {
                    Some(Target::Card(c)) => self.cards[c.0 as usize]
                        .face
                        .up()
                        .and_then(|k| k.printed.as_ref()),
                    _ => None,
                };
                match printed {
                    Some(ch) => ch.mana_value,
                    // A target gone does nothing (CR 608.2b), but an
                    // amount of it can't be read as anything.
                    None => {
                        self.unknowable
                            .borrow_mut()
                            .get_or_insert_with(|| Rejected::Refused {
                                card: self
                                    .face_name(at.what.card())
                                    .unwrap_or("an instruction")
                                    .to_string(),
                                refusal: Unrunnable::new(
                                    "the mana value of a target card gone or unknown",
                                    "reads the mana value of a target card it can't see",
                                ),
                            });
                        0
                    }
                }
            }
            lower::Amount::ManaValueOfObj(o) => match self.now_or_last(at, o) {
                Some(c) => c.mana_value,
                None => {
                    self.refuse_reading(at, "mana value");
                    0
                }
            },
            // CR 202.3e: of each card's printed mana cost, an {X} in it
            // 0, which no zone it moves to changes.
            lower::Amount::GreatestManaValueOf(s) => {
                let mut greatest = 0;
                for c in at.found.get(&s).into_iter().flatten() {
                    match self.known(*c).and_then(|k| k.printed.as_ref()) {
                        Some(ch) => greatest = greatest.max(ch.mana_value),
                        None => {
                            self.refuse_reading(at, "mana value");
                            return 0;
                        }
                    }
                }
                greatest
            }
            lower::Amount::ManaValueOf(s) => match at.found.get(&s).map(Vec::as_slice) {
                Some([c]) => self
                    .known(*c)
                    .and_then(|k| k.printed.as_ref())
                    .map_or(0, |ch| ch.mana_value),
                _ => 0,
            },
        }
    }

    /// An amount an "if" compares, signed: a negative power is compared
    /// as it is (CR 107.1b). `None` if it is of a target illegal now,
    /// which can't be found (CR 608.2b); one of an object the engine has
    /// no record of is refused.
    pub(super) fn compared(&self, at: &Resuming, n: lower::Amount) -> Option<i64> {
        // CR 115.6: an "up to one" left empty is no target, and nothing
        // is read of it, as of an illegal one.
        let illegal = |o: Obj| matches!(o, Obj::Target(s) if matches!(at.targets[s], None | Some(Target::Nothing)));
        let pt = |o: Obj, what: &str| {
            if illegal(o) {
                return None;
            }
            let pt = self.now_or_last(at, o).and_then(|c| c.pt);
            if pt.is_none() {
                self.refuse_reading(at, what);
            }
            Some(pt.map_or((0, 0), |p| (p.power, p.toughness)))
        };
        Some(match n {
            lower::Amount::PowerOf(o) => i64::from(pt(o, "power")?.0),
            lower::Amount::ToughnessOf(o) => i64::from(pt(o, "toughness")?.1),
            lower::Amount::ManaValueOfObj(o) | lower::Amount::CountersOn(o, _) if illegal(o) => {
                return None
            }
            n => i64::from(self.amount(at, n)),
        })
    }

    /// Refuse an instruction that reads `what` of an object the engine has
    /// no record of, rather than read it as 0.
    pub(super) fn refuse_reading(&self, at: &Resuming, what: &str) {
        self.unknowable
            .borrow_mut()
            .get_or_insert_with(|| Rejected::Refused {
                card: self
                    .face_name(at.what.card())
                    .unwrap_or("an instruction")
                    .to_string(),
                refusal: Unrunnable::new(
                    format!("the {what} of what has none"),
                    format!("reads the {what} of an object with none it knows"),
                ),
            });
    }

    /// The permanent an instruction names, if it is still on the
    /// battlefield: one that left is a new object, and the instruction
    /// does nothing to it (CR 400.7).
    pub(super) fn object(&self, at: &Resuming, on: Obj) -> Option<ObjectId> {
        self.named(at, on)
            .filter(|o| self.permanents.contains_key(o))
    }

    /// The tapped permanents `on` matches, which only can be untapped (CR
    /// 701.26b).
    pub(super) fn untappable(&self, at: &Resuming, on: &lower::On) -> Vec<ObjectId> {
        self.objects_on(at, on)
            .into_iter()
            .filter(|o| self.permanents.get(o).is_some_and(|p| p.tapped))
            .collect()
    }

    /// The permanents an instruction acts on: the one it names, if it is
    /// still there, or each the filter matches now, read from the
    /// ability's source; a spell's, off the battlefield, is its card with
    /// its controller (CR 608.2h).
    pub(super) fn objects_on(&self, at: &Resuming, on: &lower::On) -> Vec<ObjectId> {
        match on {
            lower::On::One(o) => self.object(at, *o).into_iter().collect(),
            // An illegal target (CR 608.2b), or none chosen (CR 115.6), is
            // no object.
            lower::On::Targets(slots) => slots
                .iter()
                .filter_map(|s| self.object(at, Obj::Target(*s)))
                .collect(),
            // CR 603.7c: those still on the battlefield, the same objects.
            lower::On::Made(s) => at
                .objects
                .get(s)
                .into_iter()
                .flatten()
                .copied()
                .filter(|o| self.permanents.contains_key(o))
                .collect(),
            lower::On::EachThatAttacked(each) => self
                .objects_on(at, each)
                .into_iter()
                .filter(|o| self.attacked_this_turn.contains(o))
                .collect(),
            lower::On::EachCounted { each, counters } => self
                .objects_on(at, each)
                .into_iter()
                .filter(|o| counters.iter().all(|c| self.has_counter(*o, c)))
                .collect(),
            lower::On::EachWithManaValue { filter, cmp, n } => {
                let n = self.amount(at, (**n).clone());
                let mut preds = filter.0.clone();
                preds.push(Pred::ManaValue(*cmp, n));
                self.objects_on(at, &lower::On::Each(Filter(preds)))
            }
            lower::On::Each(f) => {
                let all = self.characteristics();
                let here = at.object.filter(|o| all.contains_key(o));
                let mut card = self.known(at.what.card()).and_then(|k| k.printed.clone());
                if let Some(c) = &mut card {
                    c.controller = at.controller;
                }
                // A source gone whose card no one has read: what the filter
                // reads of it is unknown, refused rather than read as none.
                let Some(source_chars) = here.map(|o| &all[&o]).or(card.as_ref()) else {
                    self.refuse_reading(at, "source's characteristics");
                    return Vec::new();
                };
                // Nor is what a gone source chose kept as it last existed,
                // and what it was attached to, which `Obj::Attached` reads
                // from `LastKnown`, isn't read for a filter yet.
                if here.is_none()
                    && f.0
                        .iter()
                        .any(|p| matches!(p, Pred::AttachedTo | Pred::OfChosenType))
                {
                    self.refuse_reading(at, "attachment or chosen type of a source gone");
                    return Vec::new();
                }
                let source = here.unwrap_or(ObjectId(u32::MAX));
                all.iter()
                    .filter(|(o, c)| {
                        f.matches(&Seen {
                            id: **o,
                            chars: c,
                            source,
                            source_chars,
                            source_attached_to: here
                                .and_then(|s| self.battlefield.objects[&s].attached_to),
                            source_chosen: here
                                .and_then(|s| self.battlefield.objects[&s].chosen_type.as_ref()),
                            token: self.battlefield.objects[*o].token,
                            counters: &self.battlefield.objects[*o].counters,
                            tapped: self.permanents.get(*o).map(|p| p.tapped),
                            attacking: self.battlefield.attacking.contains(*o),
                            blocking: self.battlefield.blocking.contains(*o),
                            source_defending: self.defending(source),
                        })
                    })
                    .map(|(o, _)| *o)
                    .collect()
            }
        }
    }

    /// The object an instruction names, whether or not it is still there.
    pub(super) fn named(&self, at: &Resuming, on: Obj) -> Option<ObjectId> {
        match on {
            Obj::Itself => at.object,
            Obj::Triggering => at.triggering,
            // Lowered only for a permanent's ability, so there is a source.
            Obj::Attached => {
                let source = at
                    .object
                    .expect("Obj::Attached is lowered for a permanent's ability only");
                match self.battlefield.objects.get(&source) {
                    Some(o) => o.attached_to,
                    None => {
                        self.last_known
                            .get(&source)
                            .expect("every permanent leaving the battlefield is recorded")
                            .attached_to
                    }
                }
            }
            Obj::Sacrificed => match at.paid.as_ref().and_then(|p| p.cost_object) {
                Some(CostObject::Sacrificed(o)) => Some(o),
                _ => None,
            },
            Obj::Tapped => match at.paid.as_ref().and_then(|p| p.cost_object) {
                Some(CostObject::Tapped(o)) => Some(o),
                _ => None,
            },
            Obj::Target(s) => match at.targets[s] {
                Some(Target::Object(o)) => Some(o),
                _ => None,
            },
            Obj::Found(s) => match at.found.get(&s).map(Vec::as_slice) {
                Some([c]) => self
                    .permanents
                    .iter()
                    .find(|(_, p)| p.card == *c)
                    .map(|(o, _)| *o),
                _ => None,
            },
            Obj::SacrificedBy(s) => match at.objects.get(&s).map(Vec::as_slice) {
                Some([o]) => Some(*o),
                _ => None,
            },
            // None made is none to name; several, refused before this.
            Obj::Made(s) => match at.objects.get(&s).map(Vec::as_slice) {
                Some([o]) => Some(*o),
                _ => None,
            },
        }
    }

    /// What an object an instruction names is, or was as it last existed
    /// (CR 608.2h).
    /// The player a trigger event names, as its ability resolves. None
    /// only for a permanent neither on the battlefield nor ever left it,
    /// which no event names.
    pub(super) fn event_player(&self, e: EventPlayer) -> Option<PlayerId> {
        match e {
            EventPlayer::Is(q) => Some(q),
            EventPlayer::ControllerOf(o) => self
                .characteristics()
                .get(&o)
                .map(|c| c.controller)
                .or_else(|| self.last_known.get(&o).map(|l| l.chars.controller)),
        }
    }

    /// Whether `on` is the permanent an instruction sacrificed, and it
    /// sacrificed none.
    fn sacrificed_none(&self, at: &Resuming, on: Obj) -> bool {
        matches!(on, Obj::SacrificedBy(s) if at.objects.get(&s).is_some_and(Vec::is_empty))
    }

    pub(super) fn now_or_last(&self, at: &Resuming, on: Obj) -> Option<Chars> {
        let o = self.named(at, on)?;
        self.characteristics()
            .remove(&o)
            .or_else(|| self.last_known.get(&o).map(|l| l.chars.clone()))
    }

    /// Who deals a resolving instruction's damage: its permanent, as
    /// `source_of` reads it, or else its card, a spell.
    pub(super) fn dealt_from(&self, at: &Resuming) -> DealtFrom {
        match at.object {
            Some(o) => self.object_dealt_from(Some(o)),
            None => DealtFrom {
                object: None,
                card: Some(at.what.card()),
                combat: false,
            },
        }
    }

    /// A permanent as a source of damage, as it is or last existed.
    pub(super) fn object_dealt_from(&self, object: Option<ObjectId>) -> DealtFrom {
        let card = object.and_then(|o| {
            self.permanents
                .get(&o)
                .map(|p| p.card)
                .or_else(|| self.last_known.get(&o).map(|l| l.card))
        });
        DealtFrom {
            object,
            card,
            combat: false,
        }
    }

    /// The one player or permanent `to` names, if it still can be dealt
    /// damage: a permanent gone is dealt none (CR 400.7).
    pub(super) fn dealt_to(&self, at: &Resuming, p: PlayerId, to: DamageTo) -> Option<Target> {
        match to {
            DamageTo::Each(_)
            | DamageTo::EachPlayer
            | DamageTo::EachOpponent
            | DamageTo::EachAnd { .. }
            | DamageTo::Targets(_) => {
                unreachable!("each is dealt at once, not to one")
            }
            DamageTo::You => Some(Target::Player(p)),
            DamageTo::EventPlayer => at.player.map(Target::Player),
            DamageTo::ControllerOf(o) => self
                .now_or_last(at, o)
                .map(|c| Target::Player(c.controller)),
            DamageTo::Target(s) => at.targets[s],
            DamageTo::Itself => at
                .object
                .filter(|o| self.permanents.contains_key(o))
                .map(Target::Object),
            DamageTo::Attacked => at
                .object
                .and_then(|o| self.combat.as_ref()?.attackers.get(&o).copied())
                .map(Target::Player),
        }
    }

    /// The permanents a sacrifice may choose among, "another" read as
    /// other than the ability's source (CR 113.7). One of no permanent
    /// (a spell's, or a trigger's from a hand, a graveyard or exile, or
    /// on casting) is refused by name as the step ends, `None`.
    fn sacrificed_by(&self, at: &Resuming, filter: &Filter) -> Option<Filter> {
        if !filter.0.contains(&Pred::Other) {
            return Some(filter.clone());
        }
        match at.object {
            Some(o) => Some(filter.other_than(o)),
            None => {
                self.unknowable
                    .borrow_mut()
                    .get_or_insert_with(|| {
                        Rejected::Refused {
                    card: self
                        .face_name(at.what.card())
                        .unwrap_or("an instruction")
                        .to_string(),
                    refusal: Unrunnable::new(
                        "sacrificing another of no permanent's",
                        "sacrifices \"another\" where no permanent is the source to be other than",
                    ),
                }
                    });
                None
            }
        }
    }

    /// What the resolving spell or ability's source is now, or as it last
    /// existed (CR 113.7a).
    /// A spell is its card, controlled by the player who cast it (CR
    /// 112.2), not the printed characteristics' placeholder controller.
    pub(super) fn source_of(&self, at: &Resuming) -> Option<Chars> {
        let now = at.object.and_then(|o| {
            self.characteristics()
                .remove(&o)
                .or_else(|| self.last_known.get(&o).map(|l| l.chars.clone()))
        });
        now.or_else(|| {
            let mut printed = self.known(at.what.card())?.printed.clone()?;
            printed.controller = at.controller;
            Some(printed)
        })
    }

    /// The legal choices of a source of damage `of` matches (CR 609.7a):
    /// the permanents, then the cards of the other objects a player may
    /// choose: spells on the stack, the sources off the battlefield of
    /// abilities on the stack, and what is in the command zone. The
    /// other objects CR 609.7a names, those a target, a shield waiting
    /// or a delayed trigger refers to off the battlefield, aren't listed:
    /// a line choosing one diverges by name. One whose characteristics no one knows is among the others,
    /// as it may match.
    pub(super) fn damage_sources(&self, of: &Filter) -> (Vec<ObjectId>, Vec<CardId>) {
        let sources = self
            .characteristics()
            .into_iter()
            .filter(|(_, c)| of.matches_card(c))
            .map(|(o, _)| o)
            .collect();
        let off_battlefield = self.stack.iter().filter_map(|o| match *o {
            StackObject::Spell { card, .. } => Some((card, None)),
            StackObject::Trigger { source, object, .. }
            | StackObject::Ability { source, object, .. } => {
                // A permanent still there is among `sources`.
                (!object.is_some_and(|o| self.permanents.contains_key(&o)))
                    .then_some((source, object))
            }
            // Speed's ability has no source to deal damage (CR 702.179d).
            StackObject::Speed { .. } => None,
        });
        let commanders = self.command.iter().map(|c| (*c, None));
        let elsewhere: BTreeSet<CardId> = off_battlefield
            .chain(commanders)
            .filter(|(card, object)| {
                self.source_chars(*card, *object)
                    .is_none_or(|c| of.matches_card(&c))
            })
            .map(|(card, _)| card)
            .collect();
        (sources, elsewhere.into_iter().collect())
    }

    /// A spell's or ability's source, for what its quality is (CR
    /// 702.16b): the permanent, as it is now or last existed (CR 113.7a),
    /// or the card itself, a spell on the stack having its card's
    /// characteristics.
    pub(super) fn source_chars(&self, card: CardId, object: Option<ObjectId>) -> Option<Chars> {
        object
            .and_then(|o| {
                self.characteristics()
                    .remove(&o)
                    .or_else(|| self.last_known.get(&o).map(|l| l.chars.clone()))
            })
            .or_else(|| self.known(card).and_then(|k| k.printed.clone()))
    }

    /// `n` damage `source`, which `by` controls, would deal `to`, as the
    /// replacement effects on it make it (CR 614.1a): Quest for Pure
    /// Flame's for the turn, and the statics of the permanents on the
    /// battlefield (Twinflame Tyrant, Tomik). The affected player or
    /// controller chooses their order (CR 616.1), so every order is
    /// followed, and where two deal different damage it is refused by
    /// name, the engine not asking. The engine's prevention prevents all
    /// of it, whatever the order.
    pub(super) fn replaced_damage(
        &self,
        source: Option<&Chars>,
        from: DealtFrom,
        by: PlayerId,
        to: Target,
        n: u32,
    ) -> u32 {
        let mut changes: Vec<DamageStep> = self
            .damage_multipliers
            .iter()
            .filter(|(p, _)| *p == by)
            .map(|(_, k)| DamageStep::Times(*k))
            .collect();
        let refuse = |node: &str, detail: &str| {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: from
                        .card
                        .and_then(|c| self.face_name(c))
                        .unwrap_or("a source")
                        .to_string(),
                    refusal: Unrunnable::new(node, detail),
                });
        };
        let now = self.characteristics();
        for (src, chars) in now.iter() {
            let you = chars.controller;
            if you != by {
                continue;
            }
            let Some(runs) = self
                .known(self.permanents[src].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &chars.abilities {
                let Ability::Unread(k) = a else { continue };
                let Some(r) = runs.damage_replacements.get(k) else {
                    continue;
                };
                if r.noncombat && from.combat {
                    continue;
                }
                // CR 102.2, 806.1: every other player, as the engine
                // plays no teams.
                let to_an_opponent = match to {
                    Target::Player(q) => q != you,
                    Target::Object(o) => now.get(&o).is_some_and(|c| c.controller != you),
                    Target::Spell(_) | Target::Ability(_) | Target::Card(_) | Target::Nothing => {
                        false
                    }
                };
                if r.to_opponents && !to_an_opponent {
                    continue;
                }
                if r.creatures_only {
                    let Some(s) = source else {
                        refuse(
                            "damage replaced from a source the engine can't see",
                            "a replacement of a creature's damage applies to a source whose \
                             characteristics the engine doesn't know",
                        );
                        return n;
                    };
                    if !s.is(CardType::Creature) {
                        continue;
                    }
                }
                changes.push(match &r.change {
                    lower::DamageChange::Times(k) => DamageStep::Times(*k),
                    lower::DamageChange::Plus(lower::DamageAddend::N(k)) => {
                        DamageStep::Plus(i64::from(*k))
                    }
                    lower::DamageChange::Plus(lower::DamageAddend::CountersOnItself(c)) => {
                        DamageStep::Plus(i64::from(self.counters_on(*src, c)))
                    }
                    // CR 208.3, 107.2: a permanent that isn't a creature
                    // has no power, and 0 is used.
                    lower::DamageChange::Plus(lower::DamageAddend::PowerOfItself) => {
                        // zero: the rule's answer for a power that can't be determined.
                        DamageStep::Plus(chars.pt.map_or(0, |pt| i64::from(pt.power)))
                    }
                });
            }
        }
        let mut dealt = BTreeSet::new();
        damage_orders(n, &changes, &mut dealt);
        match dealt.iter().collect::<Vec<_>>().as_slice() {
            [one] => **one,
            _ => {
                refuse(
                    "damage replaced in an order its recipient chooses",
                    "damage is changed by several replacement effects, and the player or \
                     controller dealt it chooses their order, which changes how much (CR 616.1)",
                );
                n
            }
        }
    }

    /// Damage from one source, dealt at once (CR 120.3): a player loses
    /// that much life, a creature has it marked; lifelink gains the
    /// source's controller the total (CR 702.15b), and deathtouch makes it
    /// lethal (CR 702.2b).
    /// The permanents dealt damage, and how much, are returned for what
    /// waits for it to trigger.
    pub(super) fn deal(
        &mut self,
        source: Option<&Chars>,
        from: DealtFrom,
        controller: PlayerId,
        hits: &[(Target, u32)],
    ) -> Dealt {
        let has = |k: Keyword| source.is_some_and(|c| c.has(k));
        let now = self.characteristics();
        let mut total = 0;
        let mut dealt = Dealt::default();
        let by = source.map_or(controller, |c| c.controller);
        for (to, n) in hits {
            let n = &self.replaced_damage(source, from, by, *to, *n);
            // CR 702.16e: damage from a source with the quality is
            // prevented.
            // CR 615.12: none, while damage can't be prevented.
            let prevented = !self.unpreventable
                && match (to, source) {
                    (Target::Object(o), s) => {
                        s.is_some_and(|s| now.get(o).is_some_and(|c| c.protected_from(s)))
                            // CR 615.1, 615.6.
                            || self
                                .shields
                                .iter()
                                .any(|sh| sh.to && !sh.combat_only && sh.of == *o)
                    }
                    // CR 615.1a.
                    (Target::Player(q), _) => self.you_have(*q, ForYou::PreventAllDamage),
                    _ => false,
                };
            // CR 609.7b, 615.9: a shield on the source chosen, if it still
            // matches, used up only by damage it prevents.
            let shield = match (to, from.object, source) {
                (Target::Player(q), Some(id), Some(c)) if !self.unpreventable && *n > 0 => self
                    .next_shields
                    .iter()
                    .position(|sh| sh.to == *q && sh.source == id && sh.of.matches_card(c)),
                _ => None,
            };
            // CR 616.1e: with another prevention applying too, the player
            // dealt the damage chooses which applies first, and so whether
            // the shield is used up, which the engine doesn't ask.
            if let (true, Some(_)) = (prevented, shield) {
                self.unknowable
                    .borrow_mut()
                    .get_or_insert_with(|| Rejected::Refused {
                        card: from
                            .card
                            .and_then(|c| self.face_name(c))
                            .unwrap_or("a source")
                            .to_string(),
                        refusal: Unrunnable::new(
                            "a next-damage shield beside another prevention",
                            "its damage is prevented by a shield on it and by another \
                             prevention effect, and the player dealt it chooses which applies",
                        ),
                    });
            }
            let prevented = prevented || shield.map(|k| self.next_shields.remove(k)).is_some();
            // Only a player or a permanent is dealt damage: an "up to one
            // target" left empty (CR 115.6) or a permanent gone is dealt
            // none, so lifelink and "deals damage" don't count it.
            let there = match to {
                Target::Player(_) => true,
                Target::Object(o) => self.permanents.contains_key(o),
                Target::Spell(_) | Target::Ability(_) | Target::Card(_) | Target::Nothing => false,
            };
            if prevented && *n > 0 && there {
                self.prevented.push_back(Prevented {
                    source: from.card,
                    to: *to,
                    amount: *n,
                });
            }
            if *n == 0 || prevented || !there {
                continue;
            }
            total += n;
            match to {
                // CR 120.3a.
                Target::Player(q) => {
                    self.lose_life(*q, *n);
                    *dealt.players.entry(*q).or_insert(0) += n;
                }
                Target::Object(o) => {
                    // CR 120.3h: damage to a battle removes that many
                    // defense counters.
                    if now.get(o).is_some_and(|c| c.is(CardType::Battle)) {
                        self.battlefield
                            .remove_counters(*o, &Counter::named("defense"), *n);
                    }
                    // CR 120.3c: to a planeswalker, that many loyalty
                    // counters.
                    if now.get(o).is_some_and(|c| c.is(CardType::Planeswalker)) {
                        self.battlefield
                            .remove_counters(*o, &Counter::loyalty(), *n);
                    }
                    // CR 120.3e: marked only on a creature, so a planeswalker
                    // that becomes one later in the turn has none.
                    let creature = now.get(o).is_some_and(|c| c.is(CardType::Creature));
                    if let Some(perm) = self.permanents.get_mut(o) {
                        if creature {
                            perm.damage += n;
                            perm.deathtouched |= has(Keyword::Deathtouch);
                        }
                        *dealt.objects.entry(*o).or_insert(0) += n;
                    }
                }
                // No instruction deals damage to a spell, an ability or
                // a card.
                Target::Spell(_) | Target::Ability(_) | Target::Card(_) | Target::Nothing => {}
            }
        }
        if has(Keyword::Lifelink) {
            let controller = source.map_or(controller, |c| c.controller);
            self.gain_life(controller, total);
        }
        dealt.total = total;
        dealt
    }

    /// What waits for damage dealt at once triggers: a permanent dealt
    /// some, and the permanent `by` that dealt it to each player.
    pub(super) fn damage_triggers(
        &mut self,
        hit: Dealt,
        by: Option<ObjectId>,
        combat: bool,
        controller: PlayerId,
    ) {
        if let Some(source) = by.filter(|_| hit.total > 0) {
            self.trigger_on(Event::DealtBy {
                source,
                amount: hit.total,
                combat,
            });
        }
        // A permanent source's controller is read again as the trigger
        // resolves; a spell's, or a source gone, is the one it had.
        let source_controller = by.map_or(EventPlayer::Is(controller), EventPlayer::ControllerOf);
        for (&object, &amount) in &hit.objects {
            self.trigger_on(Event::DamagedBy {
                object,
                by: source_controller,
                amount,
            });
        }
        if !hit.objects.is_empty() {
            self.trigger_on(Event::Damaged(hit.objects));
        }
        for (player, amount) in hit.players {
            if let Some(source) = by {
                self.trigger_on(Event::DamagedPlayer {
                    source,
                    player,
                    amount,
                    combat,
                });
            }
            self.trigger_on(Event::PlayerDamaged { player, controller });
        }
    }

    /// CR 601.2, 602.2b: an X announced that leaves a target slot with
    /// no legal choice, as Repeal's at an X no nonland permanent's mana
    /// value is, makes the casting illegal, so it isn't an answer.
    pub(super) fn x_leaves_targets(
        &self,
        slots: &[TargetSpec],
        p: PlayerId,
        source: Option<&Chars>,
        object: Option<ObjectId>,
        x: u32,
    ) -> bool {
        slots.iter().all(|s| {
            !self
                .legal_targets(s, p, source, object, TargetX::Set(Some(x)))
                .is_empty()
        })
    }

    /// The X announced for the spell or ability on top of the stack whose
    /// targets are being chosen (CR 601.2b–c, 602.2b); a trigger has none.
    pub(super) fn choosing_x(&self, choosing: &Choosing) -> TargetX {
        match (choosing, self.stack.back()) {
            (Choosing::Spell { .. }, Some(StackObject::Spell { x, .. }))
            | (Choosing::Ability { .. }, Some(StackObject::Ability { x, .. })) => TargetX::Set(*x),
            _ => TargetX::Set(None),
        }
    }
}

/// The printed ability a resolution is of, its mode aside: what "this
/// ability has resolved" counts.
fn resolution_key(what: Instructions) -> Option<Resolved> {
    match what {
        Instructions::Triggered(_, t) => t.printed().map(|(side, n)| Resolved::Triggered(side, n)),
        Instructions::Activated(_, of, ..) => {
            of.printed().map(|(side, n)| Resolved::Activated(side, n))
        }
        Instructions::Spell { .. } => None,
    }
}

/// Where `Resuming::held` keeps a "may"'s answer, apart from the "if"s at
/// the same places, whose keys are a cursor's length.
pub(super) fn may_answer(place: &[usize]) -> Vec<usize> {
    place.iter().copied().chain([usize::MAX]).collect()
}

/// One replacement effect's change to damage a source would deal.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DamageStep {
    /// "double that damage".
    Times(u32),
    /// "that much damage plus …", which may be negative (Hawkeye's power).
    Plus(i64),
}

/// The damage each order of applying `steps` to `n` deals (CR 616.1,
/// 616.1f): damage that reaches 0 is no event for the rest to replace (CR
/// 120.8), and a negative sum is 0 (CR 107.1b). Equal steps are one
/// choice, so a dozen doublers are one order.
fn damage_orders(n: u32, steps: &[DamageStep], dealt: &mut BTreeSet<u32>) {
    if n == 0 || steps.is_empty() {
        dealt.insert(n);
        return;
    }
    for (i, step) in steps.iter().enumerate() {
        if steps[..i].contains(step) {
            continue;
        }
        let next = match *step {
            DamageStep::Times(k) => n.saturating_mul(k),
            DamageStep::Plus(a) => (i64::from(n) + a).clamp(0, i64::from(u32::MAX)) as u32,
        };
        let mut rest = steps.to_vec();
        rest.remove(i);
        damage_orders(next, &rest, dealt);
    }
}
