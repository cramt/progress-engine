//! Doing it: playing a land (CR 305.1), casting a spell (CR 601.2) and
//! activating an ability (CR 602.2), costs paid.

use super::*;

impl Game {
    pub(super) fn act(
        &mut self,
        p: PlayerId,
        passes: usize,
        action: Action,
    ) -> Result<(), Rejected> {
        match action {
            Action::Pass => {
                let passes = passes + 1;
                if passes < self.in_game() {
                    let next = self.next_in_game(p);
                    self.give_priority(next, passes);
                } else if self.stack.is_empty() {
                    // CR 117.4, 500.2.
                    self.end_step();
                } else {
                    // CR 405.5, 608.1.
                    self.resolve_top();
                }
            }
            Action::PlayLand(card) => self.play_land(p, card, Side::Front)?,
            Action::PlayBack(card) => self.play_land(p, card, Side::Back)?,
            Action::Cast(card) => self.cast(p, card, Via::ManaCost, Side::Front)?,
            Action::CastBack(card) => self.cast(p, card, Via::ManaCost, Side::Back)?,
            Action::CastAlternative(card, n) => {
                self.cast(p, card, Via::Alternative(n), Side::Front)?
            }
            // CR 702.37c: turned face down, put on the stack, and {3} paid
            // rather than its mana cost, with the cost changes that apply
            // to a face-down spell (CR 708.4, 601.2f).
            Action::CastFaceDown(card) => {
                self.before_cast = Some(Box::new(self.clone()));
                self.players[p.0 as usize].hand.keep(|c| *c != card);
                self.push_spell(StackObject::Spell {
                    card,
                    controller: p,
                    targets: Vec::new(),
                    via: Via::FaceDown,
                    kicked: false,
                    gift: None,
                    any_type: false,
                    from_graveyard: false,
                    mode: Modes::default(),
                    x: None,
                });
                let owed = self.total_cost(p, card, ManaCost::default().plus_generic(3));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Spell {
                        from_command: false,
                        convoking: false,
                    },
                };
            }
            Action::Suspend(card) => {
                let owed = self
                    .runs_of(card)
                    .suspend
                    .as_ref()
                    .expect("only a card with suspend is offered")
                    .cost
                    .clone();
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Suspend,
                };
            }
            Action::Plot(card) => {
                let owed = self
                    .runs_of(card)
                    .plot
                    .clone()
                    .expect("only a card with plot is offered");
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Plot,
                };
            }
            Action::CastPlotted(card) => self.cast(p, card, Via::Plotted, Side::Front)?,
            Action::CastPermitted(card, id, n) => {
                // CR 202.3e: X is 0 in the graveyard, where the permission
                // reads the card, and the number chosen on the stack, which
                // the permission would bound (CR 601.2e).
                if self.known(card).is_some_and(|k| k.x > 0) {
                    return Err(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a card").to_string(),
                        refusal: Unrunnable::new(
                            "a permitted spell with {X}",
                            "casts a spell with {X} by a permission that limits its mana value, which bounds the X chosen (CR 202.3e, 601.2e)",
                        ),
                    });
                }
                self.cast(p, card, Via::ManaCost, Side::Front)?;
                // Used as it is cast; a cast taken back restores it with
                // the rest (`before_cast`).
                self.used.insert((id, n));
            }
            Action::CastEscape(card, id, n) => {
                let by = self.permanents[&id].card;
                self.cast(p, card, Via::Escape(by, n), Side::Front)?
            }
            Action::Companion(card) => {
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed: ManaCost {
                        generic: 3,
                        shards: Vec::new(),
                    },
                    paying: Paying::Companion,
                };
            }
            // CR 702.37e: show the morph cost, pay it, then turn it face up.
            Action::TurnFaceUp(id) => {
                let card = self.permanents[&id].card;
                let owed = self
                    .face_up_cost(card)
                    .expect("only one with a morph cost is offered");
                self.before_cast = Some(Box::new(self.clone()));
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::FaceUp(id),
                };
            }
            Action::Mana(a) => {
                self.activate(p, a);
                // CR 117.3c.
                self.give_priority(p, 0);
            }
            // CR 702.29a, 602.2: discarding it is part of the cost, paid
            // as the ability goes on the stack.
            Action::Cycle(card) => {
                let Some((n, def)) = self.runs_of(card).cycling.clone() else {
                    unreachable!("only a card with cycling is offered")
                };
                self.before_cast = Some(Box::new(self.clone()));
                self.discard_as(p, &[card], true);
                self.abilities += 1;
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: None,
                    ability: ActivatedOf::Printed(Printed::Face(Side::Front), n),
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                if def.cost.x > 0 {
                    self.waiting = Waiting::CyclingX {
                        player: p,
                        card,
                        symbols: def.cost.x,
                        owed: def.cost.mana,
                    };
                } else {
                    self.cycled(p, card, None);
                    self.pay_ability(p, card, None, def.cost.mana);
                }
            }
            // CR 702.128a, 702.129a, 602.2a–b: on the stack, then its cost
            // paid, the card exiled from its owner's graveyard first.
            Action::CopyFromGraveyard(card) => {
                let Some((n, def)) = self.runs_of(card).graveyard_copy.clone() else {
                    unreachable!("only a card with embalm or eternalize is offered")
                };
                self.before_cast = Some(Box::new(self.clone()));
                self.abilities += 1;
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: None,
                    ability: ActivatedOf::Printed(Printed::Face(Side::Front), n),
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                let left = self.players[p.0 as usize].graveyard.take_card(card);
                self.left_graveyard(p, left);
                self.put_in_exile(card);
                self.pay_ability(p, card, None, def.cost.mana);
            }
            // CR 602.2a–b, 601.2c, 601.2h: on the stack from the graveyard, then its
            // targets chosen and its cost paid; its card stays there
            // unless the cost exiles it (`pay_own_costs`).
            Action::ActivateFromGraveyard(card, n) => {
                let Some(def) = self.runs_of(card).graveyard_abilities.get(&n).cloned() else {
                    unreachable!("only an ability from a graveyard that runs is offered")
                };
                self.before_cast = Some(Box::new(self.clone()));
                self.abilities += 1;
                // One whose effect moves its card does nothing once the
                // card is a new object (CR 400.7), so which one it was
                // activated from is kept.
                if def.limits.elsewhere
                    == Some(lower::Elsewhere::Graveyard(lower::GraveyardCard::Effect))
                {
                    let stamp = *self
                        .graveyard_stamps
                        .get(&card)
                        .expect("every card in a graveyard has a timestamp");
                    self.graveyard_activated.insert(self.abilities, stamp);
                }
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: None,
                    ability: ActivatedOf::Printed(Printed::Face(Side::Front), n),
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                self.ability_targets(p, card, None, def.program.targets, None, def.cost.mana);
            }
            // CR 602.2b, 601.2c, 601.2h: on the stack from the hand, then
            // its targets chosen and its cost paid, the card discarded
            // with it (`pay_own_costs`).
            Action::ActivateFromHand(card, n) => {
                let Some(def) = self.runs_of(card).hand_abilities.get(&n).cloned() else {
                    unreachable!("only an ability from a hand that runs is offered")
                };
                self.before_cast = Some(Box::new(self.clone()));
                self.abilities += 1;
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: None,
                    ability: ActivatedOf::Printed(Printed::Face(Side::Front), n),
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                self.ability_targets(p, card, None, def.program.targets, None, def.cost.mana);
            }
            Action::Activate(a) => {
                let card = self.permanents[&a.source].card;
                let (Some(of), Some(def)) = (self.activated_of(&a), self.activation_def(&a)) else {
                    unreachable!("only an ability that runs is offered")
                };
                let mut cost = def.cost.clone();
                // CR 702.193a, 702.193b: power-up costs its permanent's mana cost
                // less the turn it entered.
                let entered = self.permanents[&a.source].since == self.turn;
                if let (true, true, Some(Ok(Some(printed))), Some(mana)) = (
                    def.limits.power_up,
                    entered,
                    self.known(card).map(|k| k.cost.as_ref()),
                    cost.mana.as_ref(),
                ) {
                    cost.mana = Some(mana.reduced_by(printed));
                }
                // CR 601.2f, 118.7a: its own reduction off the generic
                // mana. What it counts can't change before the total
                // cost is determined: no X is announced (`lower`
                // refuses one), and its targets don't count.
                if let (Some(change), Some(mana)) = (&def.limits.cost_less, cost.mana.as_mut()) {
                    let less = match change {
                        lower::AbilityCostLess::Each { each, of } => {
                            each * self
                                .characteristics()
                                .values()
                                .filter(|c| c.controller == p && of.matches_card(c))
                                .count() as u32
                        }
                        lower::AbilityCostLess::CountersOnItself { each, of } => {
                            each * self.counters_on(a.source, of)
                        }
                    };
                    mana.generic = mana.generic.saturating_sub(less);
                }
                let slots = def.program.targets.clone();
                let limits = def.limits.clone();
                let modal = def.modes.is_some();
                // Only a printed one has either limit (`granted_activated`).
                if let (true, Some((_, n))) = (limits.once_per_turn, of.printed()) {
                    self.used.insert((a.source, n));
                }
                if let (true, Some((_, n))) = (limits.only_once, of.printed()) {
                    self.activated_once.insert((a.source, n));
                }
                self.before_cast = Some(Box::new(self.clone()));
                if cost.loyalty.is_some() {
                    self.loyal.insert(a.source);
                }
                // CR 602.2a: on the stack first, then its targets chosen
                // and its costs paid (CR 602.2b, 601.2c, 601.2h).
                self.abilities += 1;
                self.stack.push_back(StackObject::Ability {
                    source: card,
                    object: Some(a.source),
                    ability: of,
                    controller: p,
                    targets: Vec::new(),
                    x: None,
                    mode: None,
                    seq: self.abilities,
                });
                // CR 602.2b, 601.2b: a modal one's mode is announced
                // first, and its targets are that mode's.
                if modal {
                    self.waiting = Waiting::AbilityMode {
                        player: p,
                        card,
                        object: a.source,
                        cost,
                    };
                } else {
                    self.ability_announced(p, card, a.source, cost, slots);
                }
            }
        }
        Ok(())
    }

    /// The activated ability on top of the stack, its mode announced if
    /// it has one, announces its X if its cost has one, then its targets
    /// are chosen (CR 602.2b, 601.2b–c).
    pub(super) fn ability_announced(
        &mut self,
        p: PlayerId,
        card: CardId,
        object: ObjectId,
        cost: lower::ActivationCost,
        slots: Vec<TargetSpec>,
    ) {
        // CR 606.6: "−X" removes at most what is on it.
        let at_most = (cost.loyalty == Some(lower::LoyaltyCost::RemoveX))
            .then(|| self.counters_on(object, &Counter::loyalty()));
        if cost.x > 0 || at_most.is_some() {
            self.waiting = Waiting::AnnounceX {
                player: p,
                card,
                object,
                symbols: cost.x,
                at_most,
                slots,
                cards: cost.cards,
                owed: cost.mana,
            };
        } else {
            self.ability_targets(p, card, Some(object), slots, cost.cards, cost.mana);
        }
    }

    /// CR 602.2b, 601.2b, 700.2a: the modes of the modal activated ability
    /// on top of the stack, being activated from `object`, its controller
    /// can announce: those whose every target slot has a legal choice.
    pub(super) fn choosable_ability_modes(&self, p: PlayerId, object: ObjectId) -> Vec<u8> {
        let Some(StackObject::Ability {
            source, ability, ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        let Some(def) = self.activated_def(*source, *ability) else {
            unreachable!("only an ability that runs is activated")
        };
        let Some(modes) = &def.modes else {
            unreachable!("only a modal ability announces a mode")
        };
        let chars = self.characteristics();
        let source = chars.get(&object);
        modes
            .iter()
            .filter(|(_, program)| {
                program.targets.iter().all(|t| {
                    !self
                        .legal_targets(t, p, source, Some(object), TargetX::Unannounced)
                        .is_empty()
                })
            })
            .map(|(k, _)| *k)
            .collect()
    }

    /// An activated ability's targets chosen, if it has any (CR 602.2b,
    /// 601.2c), then its cost paid: of the permanent `object`, or of
    /// `card` in a graveyard with none.
    pub(super) fn ability_targets(
        &mut self,
        p: PlayerId,
        card: CardId,
        object: Option<ObjectId>,
        slots: Vec<TargetSpec>,
        cards: Option<lower::CardsPaid>,
        owed: Option<ManaCost>,
    ) {
        if slots.is_empty() {
            self.pay_ability(p, card, cards, owed);
        } else {
            self.waiting = Waiting::Targets {
                player: p,
                card,
                slots,
                choosing: Choosing::Ability {
                    object,
                    cards,
                    owed,
                },
            };
        }
    }

    /// "When you cycle this card": its triggers from the graveyard it went
    /// to, put on the stack the next time a player would get priority (CR
    /// 603.3), each carrying the X announced for an {X} in the cycling
    /// cost, which "an X/X Shark" reads (CR 107.3e).
    pub(super) fn cycled(&mut self, p: PlayerId, card: CardId, x: Option<u32>) {
        let cycled: Vec<u16> = self
            .runs_of(card)
            .triggered
            .iter()
            .filter(|(_, t)| t.event.parts().contains(&&TriggerEvent::CyclesItself))
            .map(|(n, _)| *n)
            .collect();
        for k in cycled {
            let t = Pending {
                source: card,
                object: None,
                ability: TriggerOf::Printed(Printed::Face(Side::Front), k),
                controller: p,
                triggering: None,
                amount: x,
                player: None,
                ordered: false,
                exiled: None,
            };
            if self.keeps_once_each_turn(&t) {
                self.pending.push_back(t);
            }
        }
    }

    /// An activated ability's cards paid, if its cost names any (CR
    /// 602.2b, 601.2h), then its mana.
    pub(super) fn pay_ability(
        &mut self,
        p: PlayerId,
        card: CardId,
        cards: Option<lower::CardsPaid>,
        owed: Option<ManaCost>,
    ) {
        self.pay_own_costs(p);
        match cards {
            Some(cards) => {
                self.waiting = Waiting::PayCards {
                    player: p,
                    source: card,
                    cards,
                    then: AfterCards::AbilityMana(owed),
                }
            }
            None => self.pay_mana_for_ability(p, card, owed),
        }
    }

    /// The parts of the activated ability on top of the stack's cost that
    /// its permanent and its activator pay without a choice: tapping,
    /// life, counters, the permanent itself, the hand. Paid only once its
    /// targets are chosen (CR 602.2b, 601.2c, 601.2h), so a permanent that
    /// sacrifices itself can be its own ability's target. Cycling's discard
    /// was paid as it went on the stack (`Action::Cycle`).
    pub(super) fn pay_own_costs(&mut self, p: PlayerId) {
        let Some(StackObject::Ability {
            source,
            object,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        let (source, object, ability) = (*source, *object, *ability);
        let cost = match self.activated_def(source, ability) {
            Some(def) => def.cost.clone(),
            // Cycling's and embalm's costs were paid as each went on the
            // stack, and one from a graveyard or a hand costs mana alone
            // (`lower::activated`), but for exiling its card from the
            // graveyard (CR 113.6m, 406.2) or discarding it from the hand
            // (CR 701.9a).
            None => match self.card_ability_elsewhere(source, ability) {
                true => {
                    let elsewhere = ability.printed().and_then(|(side, n)| {
                        let runs = self.face_runs(source, side);
                        runs.graveyard_abilities
                            .get(&n)
                            .or_else(|| runs.hand_abilities.get(&n))
                            .and_then(|def| def.limits.elsewhere)
                    });
                    if elsewhere == Some(lower::Elsewhere::Hand) {
                        assert!(
                            self.player(p).hand.contains(&source),
                            "an ability discarding its card is offered only from its activator's hand"
                        );
                        self.discard_as(p, &[source], false);
                    }
                    let exiled = elsewhere
                        == Some(lower::Elsewhere::Graveyard(
                            lower::GraveyardCard::ExiledAsCost,
                        ));
                    if exiled {
                        assert!(
                            self.player(p).graveyard.contains(&source),
                            "an ability exiling its card is offered only from its activator's graveyard"
                        );
                        let left = self.players[p.0 as usize].graveyard.take_card(source);
                        self.left_graveyard(p, left);
                        self.put_in_exile(source);
                    }
                    return;
                }
                false => unreachable!("only an ability that runs is activated"),
            },
        };
        let Some(object) = object else {
            unreachable!("only a permanent's abilities are activated")
        };
        let removed: Vec<(Counter, u32)> = match &cost.remove_counters {
            None => vec![],
            Some((lower::CountersRemoved::Of(kind), n)) => vec![(kind.clone(), *n)],
            // "Remove a counter": the kind is the payer's to pick (CR
            // 601.2h), which only one kind on it, or as many counters on
            // it as the cost takes, leaves nothing to.
            Some((lower::CountersRemoved::Any, n)) => {
                let on: Vec<(Counter, u32)> = self.battlefield.objects[&object]
                    .counters
                    .iter()
                    .filter(|(_, k)| **k > 0)
                    .map(|(c, k)| (c.clone(), *k))
                    .collect();
                let total: u32 = on.iter().map(|(_, k)| k).sum();
                match &on[..] {
                    [] => {
                        unreachable!("a counter cost is offered only with the counters to pay it")
                    }
                    [(one, _)] => vec![(one.clone(), *n)],
                    _ if total == *n => on.clone(),
                    _ => {
                        let card = self.permanents[&object].card;
                        self.halted = Some(Rejected::Refused {
                            card: self.face_name(card).unwrap_or("a permanent").to_string(),
                            refusal: Unrunnable::new(
                                "a counter of any kind removed from several",
                                "removes a counter of its controller's choice as a cost, from a \
                                 permanent with counters of more than one kind",
                            ),
                        });
                        return;
                    }
                }
            }
        };
        if cost.tap {
            self.tap(object);
        }
        // CR 119.4.
        self.lose_life(p, cost.life);
        for (kind, n) in removed {
            self.battlefield.remove_counters(object, &kind, n);
        }
        // CR 606.4.
        match cost.loyalty {
            Some(lower::LoyaltyCost::Put(n)) => self.put_loyalty_cost(p, object, n),
            Some(lower::LoyaltyCost::Remove(n)) => {
                self.battlefield
                    .remove_counters(object, &Counter::loyalty(), n)
            }
            Some(lower::LoyaltyCost::RemoveX) => {
                let Some(StackObject::Ability { x: Some(x), .. }) = self.stack.back() else {
                    unreachable!("a −X cost is paid once its X is announced")
                };
                let x = *x;
                self.battlefield
                    .remove_counters(object, &Counter::loyalty(), x)
            }
            None => {}
        }
        if cost.sacrifice {
            // CR 701.21a.
            self.sacrifice(object);
        }
        if cost.return_itself {
            self.leave_battlefield(object, Zone::Hand);
        }
        if cost.exile_itself {
            self.leave_battlefield(object, Zone::Exile);
        }
        if cost.discard_hand {
            let hand: Vec<CardId> = self.player(p).hand.iter().copied().collect();
            self.discard(p, &hand);
        }
    }

    /// An activated ability's mana cost paid, if it has one (CR 602.2b,
    /// 601.2g–h), or the ability is activated and its activator gets
    /// priority (CR 117.3c).
    pub(super) fn pay_mana_for_ability(
        &mut self,
        p: PlayerId,
        card: CardId,
        owed: Option<ManaCost>,
    ) {
        match owed {
            Some(owed) => {
                self.waiting = Waiting::Paying {
                    player: p,
                    spell: card,
                    owed,
                    paying: Paying::Ability,
                }
            }
            None => self.tap_for_ability(p, card),
        }
    }

    /// The permanents an activated ability's cost taps, once its mana is
    /// paid, so a creature tapped for that mana can't be one of them (CR
    /// 601.2g–h, 602.2b, 118.3).
    pub(super) fn tap_for_ability(&mut self, p: PlayerId, card: CardId) {
        match self.ability_taps() {
            Some((need, filter)) if self.tap_short(p, card, need, &filter) => {}
            Some((need, filter)) => {
                self.waiting = Waiting::TapForCost {
                    player: p,
                    spell: card,
                    need,
                    filter,
                    then: AfterTap::Ability,
                }
            }
            None => self.sacrifice_for_ability(p, card),
        }
    }

    /// A spell's blight, once its mana is paid and what it taps tapped,
    /// then the rest of its costs (CR 601.2h). A creature that left as its
    /// mana was made can leave the blight unpayable, which would undo the
    /// cast (CR 734.1), so the game is refused by name there.
    pub(super) fn sacrifice_or_rest(&mut self, player: PlayerId, spell: CardId) {
        // CR 601.2h, 701.4a: a behold is paid now too, and what it would
        // reveal or choose may have left as the mana was made.
        if let Some(f) = self.behold_paid(spell) {
            if !self.beholdable(player, &f).0 {
                let card = self.face_name(spell).unwrap_or("a spell").to_string();
                self.halted.get_or_insert(Rejected::Refused {
                    card,
                    refusal: Unrunnable::new(
                        "a behold with nothing of its quality once mana is made",
                        "a spell's caster chose to behold but has nothing of its quality the game \
                         sees once its mana is made, and the game doesn't undo a cast",
                    ),
                });
                return;
            }
        }
        let Some(n) = self.blight_paid(spell) else {
            return self.sacrifice_or_cards(player, spell);
        };
        if self.blightable(player).is_empty() {
            let card = self.face_name(spell).unwrap_or("a spell").to_string();
            self.halted.get_or_insert(Rejected::Refused {
                card,
                refusal: Unrunnable::new(
                    "a blight with no creature once mana is made",
                    "a spell's caster chose to blight but controls no creature once its mana is \
                     made, and the game doesn't undo a cast",
                ),
            });
            return;
        }
        self.waiting = Waiting::BlightCost { player, spell, n };
    }

    /// Whether `card`'s choice of modes is changed by its own optional
    /// cost, so that paying it and choosing both are one (CR 702.194a,
    /// 118.8b).
    pub(super) fn upgraded_by_optional(&self, card: CardId) -> bool {
        let runs = self.runs_of(card);
        match (runs.upgraded_by, &runs.optional) {
            (Some(by), Some(cost)) => by.answered_by(cost),
            _ => false,
        }
    }

    /// What `spell`'s optional behold reveals or chooses, if it is being
    /// cast paying it (CR 118.8b, 701.4a).
    pub(super) fn behold_paid(&self, spell: CardId) -> Option<Filter> {
        let paid = self
            .stack
            .iter()
            .any(|o| matches!(o, StackObject::Spell { card, kicked: true, .. } if *card == spell));
        // A spell cast face down, with no runs to read, paid none.
        if !paid {
            return None;
        }
        match &self.runs_of(spell).optional {
            Some(lower::OptionalCost::Behold(f)) => Some(f.clone()),
            _ => None,
        }
    }

    /// How many -1/-1 counters `spell`'s optional blight puts, if it is
    /// being cast paying it (CR 118.8b, 701.68a).
    pub(super) fn blight_paid(&self, spell: CardId) -> Option<u32> {
        let paid = self
            .stack
            .iter()
            .any(|o| matches!(o, StackObject::Spell { card, kicked: true, .. } if *card == spell));
        // A spell cast face down, with no runs to read, paid none.
        if !paid {
            return None;
        }
        match self.runs_of(spell).optional {
            Some(lower::OptionalCost::Blight(n)) => Some(n),
            _ => None,
        }
    }

    /// A spell's sacrifices, once its mana is paid, what it taps tapped
    /// and its blight put, then its cards and returns (CR 601.2h).
    pub(super) fn sacrifice_or_cards(&mut self, player: PlayerId, spell: CardId) {
        match self.other_costs(spell).sacrifice {
            Some((count, filter)) => {
                self.waiting = Waiting::Sacrifice {
                    player,
                    spell,
                    count,
                    filter,
                    then: AfterSacrifice::SpellRest,
                }
            }
            None => self.cards_or_return(player, spell),
        }
    }

    /// Whether `p` has fewer untapped permanents than a cost of `spell`'s
    /// taps, refused by name if so: CR 601.2h's unpayable cost would undo
    /// the cast (CR 734.1), which the engine doesn't do. `payments_toward`
    /// keeps the mana from tapping them, so only a change between the
    /// offer and the payment reaches this.
    pub(super) fn tap_short(
        &mut self,
        p: PlayerId,
        spell: CardId,
        need: lower::Tapping,
        filter: &Filter,
    ) -> bool {
        if self.enough_to_tap(&self.tappable(p, filter), need) {
            return false;
        }
        let card = self.face_name(spell).unwrap_or("a spell").to_string();
        self.halted.get_or_insert(Rejected::Refused {
            card,
            refusal: Unrunnable::new(
                "a cost tapping more permanents than are untapped",
                "a cost taps more untapped permanents than its payer has once its mana is \
                 made, and the game doesn't undo a cast or an activation",
            ),
        });
        true
    }

    /// Whether tapping some of `legal` pays what `need` says (CR 701.26a):
    /// that many of them, or as much total power (CR 702.122a). A
    /// creature whose power the layers can't read could be the one that
    /// pays it, and is refused by name if it is tapped (`Answer::Tap`).
    pub(super) fn enough_to_tap(&self, legal: &[ObjectId], need: lower::Tapping) -> bool {
        match need {
            lower::Tapping::Exactly(n) => legal.len() >= n as usize,
            lower::Tapping::TotalPower(n) => {
                let chars = self.characteristics();
                let mut total = 0i64;
                for o in legal {
                    match chars.get(o).and_then(|c| c.pt) {
                        None => return true,
                        Some(pt) => total += i64::from(pt.power.max(0)),
                    }
                }
                total >= i64::from(n)
            }
        }
    }

    /// The untapped permanents `p` controls that `filter` matches, read
    /// without a source: those a cost could tap (CR 118.3, 701.26a).
    pub(super) fn tappable(&self, p: PlayerId, filter: &Filter) -> Vec<ObjectId> {
        self.sacrificable(p, filter)
            .into_iter()
            .filter(|o| !self.permanents[o].tapped)
            .collect()
    }

    /// The permanents an activated ability's cost sacrifices, last, so a
    /// creature tapped for its mana can be one of them (CR 601.2g–h,
    /// 602.2b).
    pub(super) fn sacrifice_for_ability(&mut self, p: PlayerId, card: CardId) {
        match self.ability_sacrifice() {
            Some((count, filter)) => {
                self.waiting = Waiting::Sacrifice {
                    player: p,
                    spell: card,
                    count,
                    filter,
                    then: AfterSacrifice::Ability,
                }
            }
            None => self.return_for_ability(p, card),
        }
    }

    /// The permanents an activated ability's cost returns to their
    /// owner's hand, after its sacrifices: one cost can't do both
    /// (`lower::activation_cost`).
    pub(super) fn return_for_ability(&mut self, p: PlayerId, card: CardId) {
        match self.ability_return() {
            Some((count, filter)) => {
                self.waiting = Waiting::ReturnToHand {
                    player: p,
                    spell: card,
                    returned: lower::Returned::Permanents(count, filter),
                    then: AfterReturn::Ability,
                }
            }
            None => self.ability_activated(p),
        }
    }

    /// CR 602.2b, 601.2i: the ability is activated, and its activator gets
    /// priority again (CR 117.3c).
    pub(super) fn ability_activated(&mut self, p: PlayerId) {
        self.before_cast = None;
        self.became_targets();
        // CR 601.2i: abilities that trigger on its activation trigger now.
        // An ability `activated_def` has no def of (cycling, embalm, one
        // from a graveyard) is neither kind: exhaust from a graveyard is
        // refused (`Game::reads`).
        let def = match self.stack.back() {
            Some(StackObject::Ability {
                source, ability, ..
            }) => self.activated_def(*source, *ability),
            _ => None,
        };
        let kind = def.and_then(|def| match (&def.cost.loyalty, &def.limits) {
            (Some(_), _) => Some(lower::ActivatedKind::Loyalty),
            // CR 702.177a: exhaust's "Activate only once", which
            // power-up's shares (CR 702.193a).
            (None, l) if l.only_once && !l.power_up => Some(lower::ActivatedKind::Exhaust),
            (None, _) => None,
        });
        if let Some(kind) = kind {
            self.trigger_on(Event::Activated(p, kind));
        }
        self.give_priority(p, 0);
    }

    /// CR 305.1: a land played by `side`, which is up as it enters (CR
    /// 712.9).
    pub(super) fn play_land(
        &mut self,
        p: PlayerId,
        card: CardId,
        side: Side,
    ) -> Result<(), Rejected> {
        let known = self.face(card, side);
        known.runs.as_ref().map_err(|r| Rejected::Refused {
            card: known.text.name.clone(),
            refusal: r.clone(),
        })?;
        self.turn_up(card, side);
        if self.may_play.remove(&card).is_some() {
            self.exile.keep(|c| *c != card);
        }
        let player = &mut self.players[p.0 as usize];
        player.hand.keep(|c| *c != card);
        player.lands_played += 1;
        // CR 117.3c.
        self.enter(card, p, false, Then::Priority(p));
        Ok(())
    }

    /// One side of a known card: a two-faced card's face, a card with one
    /// face's only one.
    pub(super) fn face(&self, card: CardId, side: Side) -> &Known {
        match &self.cards[card.0 as usize].face {
            Face::Two(two, _) => two.face(side),
            face => face.up().expect("only a known card is offered"),
        }
    }

    /// The text an ability of the card is printed on: one of its faces,
    /// or copiable values a copy effect gave its permanent.
    pub(super) fn printed(&self, card: CardId, printed: Printed) -> &Known {
        match printed {
            Printed::Face(side) => self.face(card, side),
            Printed::Copy(k) => &self.copies[k.0 as usize],
        }
    }

    /// What this engine can't cast yet for its mana cost, beyond the
    /// card's abilities.
    pub(super) fn cast_refusal(entry: &Known, runs: &Runnable) -> Result<ManaCost, Unrunnable> {
        Game::spell_refusal(runs)?;
        entry
            .cost
            .clone()?
            .ok_or_else(|| Unrunnable::new("no mana cost", "it has no mana cost to pay (CR 118.6)"))
    }

    /// What this engine can't cast yet however it is cast, beyond the
    /// card's abilities.
    pub(super) fn spell_refusal(runs: &Runnable) -> Result<(), Unrunnable> {
        let chars = &runs.lowered.chars;
        // CR 310.9a: any other battle's protector is chosen by rules no
        // battle the engine runs needs yet.
        if chars.is(CardType::Battle) && !is_siege(chars) {
            return Err(Unrunnable::new(
                "Battle",
                "a battle that isn't a Siege chooses its protector",
            ));
        }
        // CR 303.4a: an Aura spell targets what its enchant ability says.
        if chars.subtypes.contains(&Subtype::Other("Aura".into())) && runs.enchant.is_none() {
            return Err(Unrunnable::new(
                "Aura",
                "an Aura spell targets what its enchant ability says",
            ));
        }
        Ok(())
    }

    /// CR 601.2a–f: move the card to the stack, announce its mode, kicker
    /// and X, choose its targets, then determine its total cost and wait
    /// for it to be paid; a mandatory additional cost is paid with the
    /// rest (`other_costs`).
    /// A two-faced card is cast by `side`, only that face evaluated and
    /// put on the stack (CR 712.8b–c).
    pub(super) fn cast(
        &mut self,
        p: PlayerId,
        card: CardId,
        via: Via,
        side: Side,
    ) -> Result<(), Rejected> {
        let entry = self.face(card, side);
        let refused = |refusal| Rejected::Refused {
            card: entry.text.name.clone(),
            refusal,
        };
        // An instruction that casts a spell of a player who can't (CR
        // 101.2) would leave it where it is, which the engine doesn't do
        // for every such instruction yet.
        if self.cant_cast.contains(&p) {
            return Err(refused(Unrunnable::new(
                "a spell cast by a player who can't cast spells",
                "an instruction casts a spell of a player who can't cast spells this turn",
            )));
        }
        let runs = entry.runs.as_ref().map_err(|r| refused(r.clone()))?;
        // CR 107.1b: a total power read of a creature with no power the
        // layers give (an animated land without one) is no number.
        let powerless = runs
            .own_cost_changes
            .values()
            .any(|change| match &change.by {
                lower::OwnCostBy::TotalPower(f) => self
                    .characteristics()
                    .values()
                    .any(|c| c.controller == p && f.matches_card(c) && c.pt.is_none()),
                lower::OwnCostBy::N(_)
                | lower::OwnCostBy::Each(_)
                | lower::OwnCostBy::InYourGraveyard { .. } => false,
            });
        if powerless {
            return Err(refused(Unrunnable::new(
                "power",
                "its cost reads the total power of creatures one of which has no power",
            )));
        }
        let cost = match via {
            Via::ManaCost => Game::cast_refusal(entry, runs).map_err(refused)?,
            Via::Alternative(n) => {
                Game::spell_refusal(runs).map_err(refused)?;
                runs.alternatives[&n].mana.clone()
            }
            // CR 702.138a: the card's mana cost, which the grant's other
            // costs are paid with; one with none can't be paid (CR 118.6).
            Via::Escape(by, n) => {
                let cost = Game::cast_refusal(entry, runs).map_err(refused)?;
                let grant = &self.runs_of(by).grants_escape[&n];
                if let Some(more) = &runs.additional {
                    if grant.other.and(&more.other).is_none() {
                        return Err(refused(Unrunnable::new(
                            "an escape cost beside an additional cost of its kind",
                            "is cast for an escape cost that moves the same kind of thing \
                             as its additional cost, which the game can't pay together yet",
                        )));
                    }
                }
                cost
            }
            // CR 702.62d, 702.170d, 118.9: an alternative cost of none.
            Via::Suspend | Via::Plotted | Via::WithoutPaying => {
                Game::spell_refusal(runs).map_err(refused)?;
                ManaCost::default()
            }
            Via::FaceDown => unreachable!("cast face down by its own action"),
        };
        let from_command = via == Via::ManaCost && self.command.contains(&card);
        let creature = runs.lowered.chars.is(CardType::Creature);
        // CR 702.74a: cast for its evoke cost.
        let evoked =
            matches!(via, Via::Alternative(n) if runs.alternatives[&n].mark == lower::Mark::Evoked);
        let warped =
            matches!(via, Via::Alternative(n) if runs.alternatives[&n].mark == lower::Mark::Warped);
        // CR 702.35a: from the exile madness put it in.
        let madness = matches!(via, Via::Alternative(n)
            if runs.alternatives[&n].from == lower::CastFrom::Madness);
        // CR 118.14: a permission's "mana of any type can be spent" holds
        // for a cast that permission allows, and the card is in exile.
        let any_type = self.exile.contains(&card)
            && self
                .may_play
                .get(&card)
                .is_some_and(|m| m.player == p && m.any_type);
        if any_type && cost.shards.iter().any(|s| matches!(s, Shard::Phyrexian(_))) {
            return Err(refused(Unrunnable::new(
                "mana of any type for a Phyrexian symbol",
                "the game can't pay a Phyrexian symbol with mana of any type yet",
            )));
        }
        let any_color = runs
            .lowered
            .chars
            .types
            .iter()
            .any(|t| self.you_have(p, ForYou::SpendAsAnyColorToCast(*t)));
        if any_color && cost.shards.iter().any(|s| matches!(s, Shard::Phyrexian(_))) {
            return Err(refused(Unrunnable::new(
                "mana of any color for a Phyrexian symbol",
                "the game can't pay a Phyrexian symbol with mana spent as though it were any \
                 color yet",
            )));
        }
        let before = self.clone();
        self.bought_back.remove(&card);
        self.paid_instead.remove(&card);
        self.harmonized.remove(&card);
        self.turn_up(card, side);
        // CR 601.2a: from wherever it is.
        self.command.keep(|c| *c != card);
        if self.adventuring.remove(&card).is_some()
            || via == Via::Suspend
            || madness
            || self.plotted.remove(&card).is_some()
            || self.may_play.remove(&card).is_some()
            // CR 723.3c: its permanent unprepared by the cast, here as it
            // begins rather than as it becomes cast (CR 601.2i), which
            // nothing between reads; `before` undoes it for a cast taken
            // back.
            || self.prepared.remove(&card).is_some()
        {
            self.exile.keep(|c| *c != card);
        }
        if via == Via::Suspend && creature {
            self.hasty.insert(card);
        }
        if evoked {
            self.evoked.insert(card);
        }
        // CR 702.185c: `before` undoes it for a cast taken back.
        if warped {
            self.warped_this_turn = true;
        }
        let from_graveyard = self.players.iter().any(|q| q.graveyard.contains(&card));
        self.players[p.0 as usize].hand.keep(|c| *c != card);
        // CR 601.2a: cast from a graveyard, its owner's (CR 404.1), it
        // leaves it as the cast begins.
        let owner = self.owner(card);
        let left = self.players[owner.0 as usize].graveyard.take_card(card);
        self.left_graveyard(owner, left);
        self.push_spell(StackObject::Spell {
            card,
            controller: p,
            targets: Vec::new(),
            via,
            kicked: false,
            gift: None,
            any_type,
            from_graveyard,
            mode: Modes::default(),
            x: None,
        });
        // CR 903.8: commander tax is on a cast from the command zone.
        let owed = if from_command {
            cost.plus_generic(COMMANDER_TAX * self.commander_casts(card))
        } else {
            cost
        };
        self.before_cast = Some(Box::new(before));
        // CR 601.2b: the mode is announced first.
        if matches!(self.runs_of(card).spell, Some(SpellText::Modes(_))) {
            self.waiting = Waiting::Mode {
                player: p,
                card,
                base: owed,
                from_command,
            };
            return Ok(());
        }
        self.harmonize_or_gift(p, card, owed, from_command);
        Ok(())
    }

    /// CR 601.2b, 702.180b: cast for its harmonize cost, the creature it
    /// taps is chosen as that cost is, then its other costs announced.
    pub(super) fn harmonize_or_gift(
        &mut self,
        p: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    ) {
        let harmonize = match self.stack.back() {
            Some(StackObject::Spell {
                card: c,
                via: Via::Alternative(n),
                ..
            }) if *c == card => self.runs_of(card).alternatives[n].harmonize,
            _ => false,
        };
        if harmonize {
            self.waiting = Waiting::Harmonize {
                player: p,
                card,
                base,
                from_command,
            };
            return;
        }
        self.gift_or_kicker(p, card, base, from_command);
    }

    /// CR 702.180a: the untapped creatures `p` controls, any of which a
    /// harmonize cost may tap.
    pub(super) fn harmonizers(&self, p: PlayerId) -> Vec<ObjectId> {
        self.characteristics()
            .iter()
            .filter(|(o, c)| {
                c.controller == p && c.is(CardType::Creature) && !self.permanents[*o].tapped
            })
            .map(|(o, _)| *o)
            .collect()
    }

    /// CR 601.2b: an optional additional cost is announced, then the
    /// value of an X, then the targets chosen.
    pub(super) fn gift_or_kicker(
        &mut self,
        p: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    ) {
        if self.runs_of(card).gift {
            self.waiting = Waiting::Gift {
                player: p,
                card,
                base,
                from_command,
            };
            return;
        }
        self.kicker_or_targets(p, card, base, from_command);
    }

    /// CR 702.174a: the opponents a gift may be promised to, those still
    /// in the game (CR 800.4a).
    pub(super) fn gift_opponents(&self, p: PlayerId) -> Vec<PlayerId> {
        (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| *q != p && !self.player(*q).left)
            .collect()
    }

    pub(super) fn kicker_or_targets(
        &mut self,
        p: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    ) {
        match self.runs_of(card).optional {
            Some(lower::OptionalCost::Kicker(..)) => {
                self.waiting = Waiting::Kicker {
                    player: p,
                    card,
                    base,
                    from_command,
                };
                return;
            }
            Some(lower::OptionalCost::Teamwork(power)) => {
                self.waiting = Waiting::Teamwork {
                    player: p,
                    card,
                    power,
                    base,
                    from_command,
                };
                return;
            }
            Some(lower::OptionalCost::Blight(_) | lower::OptionalCost::Behold(_)) => {
                self.waiting = Waiting::PayOptional {
                    player: p,
                    card,
                    base,
                    from_command,
                };
                return;
            }
            None => {}
        }
        self.buyback_or_x(p, card, base, from_command);
    }

    /// CR 601.2b, 702.27a: whether its buyback is paid is announced with
    /// its other additional costs, before its X.
    pub(super) fn buyback_or_x(
        &mut self,
        p: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    ) {
        if self.runs_of(card).buyback.is_some() {
            self.waiting = Waiting::Buyback {
                player: p,
                card,
                base,
                from_command,
            };
            return;
        }
        self.instead_or_x(p, card, base, from_command);
    }

    /// CR 601.2b: whether an additional cost is paid with the mana it
    /// offers instead is announced with the other costs, before its X.
    pub(super) fn instead_or_x(
        &mut self,
        p: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    ) {
        let offers = self
            .runs_of(card)
            .additional
            .as_ref()
            .is_some_and(|a| a.instead.is_some());
        if offers {
            self.waiting = Waiting::Instead {
                player: p,
                card,
                base,
                from_command,
            };
            return;
        }
        self.x_or_targets(p, card, base, from_command);
    }

    /// Whether `p` can pay a spell's costs beyond mana, `base` and its
    /// additional cost `more` together (CR 601.2h), or `base` alone where
    /// `more` may be paid with mana instead (CR 601.2b), which is paid as
    /// the rest of its mana is.
    pub(super) fn additional_payable(
        &self,
        p: PlayerId,
        c: CardId,
        base: &lower::OtherCosts,
        more: &lower::Additional,
    ) -> bool {
        base.and(&more.other)
            .is_some_and(|total| self.other_payable(p, c, &total))
            || (more.instead.is_some() && self.other_payable(p, c, base))
    }

    /// CR 601.2b, 107.3a: the X of a spell cast for a mana cost with {X}
    /// in it is announced, then its targets chosen, and so is the X of an
    /// alternative cost that moves X cards, which adds no mana. Cast any
    /// other way, the engine sets no X, and what reads one refuses.
    pub(super) fn x_or_targets(
        &mut self,
        p: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    ) {
        let symbols = self.known(card).expect("a card cast is known").x;
        // CR 107.3a: escape's cost is the card's mana cost, its {X} too
        // (CR 702.138a).
        let (for_mana_cost, alternative_x) = match self.stack.back() {
            Some(StackObject::Spell { card: c, via, .. }) if *c == card => match via {
                Via::ManaCost | Via::Escape(..) => (true, false),
                // Flash of Insight's flashback, "{1}{U}, Exile X blue
                // cards from your graveyard": its mana has no {X}
                // (`ManaCost::from_symbols` refuses one).
                Via::Alternative(n) => (
                    false,
                    self.runs_of(card).alternatives[n]
                        .other
                        .cards
                        .as_ref()
                        .is_some_and(|c| c.count == lower::CardCount::X),
                ),
                _ => (false, false),
            },
            _ => (false, false),
        };
        if alternative_x {
            self.waiting = Waiting::SpellX {
                player: p,
                card,
                base,
                from_command,
                symbols: 0,
            };
            return;
        }
        if symbols > 0 && for_mana_cost {
            self.waiting = Waiting::SpellX {
                player: p,
                card,
                base,
                from_command,
                symbols,
            };
            return;
        }
        self.choose_targets(p, card, base, from_command);
    }

    /// CR 601.2c, 700.2a: whether `p` can cast the spell for its targets:
    /// every slot has a legal choice, of some mode of a modal one; a mode
    /// the engine refuses counts, to be refused as it is chosen.
    pub(super) fn spell_targetable(
        &self,
        runs: &Runnable,
        p: PlayerId,
        source: Option<&Chars>,
    ) -> bool {
        let has_targets = |program: &Program| {
            program.targets.iter().all(|t| {
                !self
                    .legal_targets(t, p, source, None, TargetX::Unannounced)
                    .is_empty()
            })
        };
        match &runs.spell {
            None => true,
            Some(SpellText::One(program)) => has_targets(program),
            Some(SpellText::Modes(modes)) => modes
                .iter()
                .any(|(_, m)| m.as_ref().map_or(true, has_targets)),
        }
    }

    /// CR 700.2a: the choices of modes of a modal spell `p` casts that can
    /// be chosen, those whose every target slot has a legal choice; one the
    /// engine can't run is listed, to be refused as it is chosen.
    pub(super) fn choosable_modes(&self, p: PlayerId, card: CardId) -> Vec<Modes> {
        let Some(SpellText::Modes(modes)) = &self.runs_of(card).spell else {
            return Vec::new();
        };
        let source = self.spell_chars(card);
        let runs = self.runs_of(card);
        // CR 702.194a: both modes are chosen only by paying teamwork, so
        // only while its creatures can be tapped; CR 701.68b: or by
        // paying a blight, only while its caster controls a creature.
        let both_payable = match (runs.upgraded_by, &runs.optional) {
            (Some(by), Some(cost @ lower::OptionalCost::Teamwork(power)))
                if by.answered_by(cost) =>
            {
                self.enough_to_tap(
                    &self.tappable(p, &lower::teamwork_taps()),
                    lower::Tapping::TotalPower(*power),
                )
            }
            (Some(by), Some(cost @ lower::OptionalCost::Blight(_))) if by.answered_by(cost) => {
                !self.blightable(p).is_empty()
            }
            (Some(by), Some(cost @ lower::OptionalCost::Behold(f))) if by.answered_by(cost) => {
                let (known, unsure) = self.beholdable(p, f);
                known || unsure
            }
            _ => true,
        };
        modes
            .iter()
            .filter(|(k, _)| both_payable || k.iter().count() == 1)
            .filter(|(_, m)| {
                m.as_ref().map_or(true, |program| {
                    program.targets.iter().all(|t| {
                        !self
                            .legal_targets(t, p, source.as_ref(), None, TargetX::Unannounced)
                            .is_empty()
                    })
                })
            })
            .map(|(k, _)| *k)
            .collect()
    }

    /// CR 603.3c, 700.2b: the modes of modal triggered ability `t` its
    /// controller can choose as it goes on the stack, those whose every
    /// target slot has a legal choice.
    pub(super) fn choosable_trigger_modes(&self, t: &Pending) -> Vec<u8> {
        let TriggerOf::Printed(side, n) = t.ability else {
            return Vec::new();
        };
        let Some(modes) = &self.face_runs(t.source, side).triggered[&n].modes else {
            return Vec::new();
        };
        let source = self.source_chars(t.source, t.object);
        modes
            .iter()
            .filter(|(_, program)| {
                program.targets.iter().all(|s| {
                    !self
                        .legal_targets(
                            s,
                            t.controller,
                            source.as_ref(),
                            t.object,
                            TargetX::Set(None),
                        )
                        .is_empty()
                })
            })
            .map(|(k, _)| *k)
            .collect()
    }

    /// CR 601.2c–f: the spell on top of the stack, whose cost before cost
    /// changes is `base`, has its targets chosen, then its total cost paid.
    pub(super) fn choose_targets(
        &mut self,
        p: PlayerId,
        card: CardId,
        base: ManaCost,
        from_command: bool,
    ) {
        let slots = self.spell_targets(card);
        self.waiting = match slots.filter(|s| !s.is_empty()) {
            // CR 601.2c: targets are chosen before the cost is determined
            // and paid.
            Some(slots) => Waiting::Targets {
                player: p,
                card,
                slots,
                choosing: Choosing::Spell { base, from_command },
            },
            None => Waiting::Paying {
                player: p,
                spell: card,
                owed: self.total_cost(p, card, base),
                paying: Paying::Spell {
                    from_command,
                    convoking: false,
                },
            },
        };
    }

    /// The target slots of `card` cast as a spell: its instructions', or
    /// an Aura's one, what it can enchant (CR 303.4a).
    pub(super) fn spell_targets(&self, card: CardId) -> Option<Vec<TargetSpec>> {
        let runs = self.runs_of(card);
        let (mode, via) = self
            .stack
            .iter()
            .rev()
            .find_map(|o| match o {
                StackObject::Spell {
                    card: c, mode, via, ..
                } if *c == card => Some((*mode, *via)),
                _ => None,
            })
            .expect("a spell being cast is on the stack");
        match &runs.enchant {
            Some(f) => Some(vec![TargetSpec::Permanent(f.clone())]),
            None => runs.spell_program(mode, via).map(|p| p.targets.clone()),
        }
    }

    /// CR 601.2f: the spell's cost with every cost change on the
    /// battlefield that applies to it, increases added and reductions
    /// taken from the generic component, never below {0} (CR 118.7a).
    pub(super) fn total_cost(&self, p: PlayerId, card: CardId, cost: ManaCost) -> ManaCost {
        let Some(spell) = self.spell_chars(card) else {
            return cost;
        };
        let spell = &spell;
        let (mut more, mut less) = (0, 0);
        let all = self.characteristics();
        for (id, chars) in all.clone() {
            let Some(runs) = self
                .known(self.permanents[&id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &chars.abilities {
                let Ability::Unread(n) = a else { continue };
                let Some(change) = runs.cost_changes.get(n) else {
                    continue;
                };
                let caster = match change.cast_by {
                    lower::CastBy::Anyone => true,
                    lower::CastBy::You => p == chars.controller,
                    lower::CastBy::Opponents => p != chars.controller,
                };
                let now = !change.your_turn || chars.controller == self.active;
                if caster && now && self.changes(change, card, spell) {
                    let times = match &change.per {
                        None => 1,
                        Some(f) => self.count(f, id, &chars, &all),
                    };
                    if change.less {
                        less += change.generic * times;
                    } else {
                        more += change.generic * times;
                    }
                }
            }
        }
        // CR 113.6d: its own, on the stack, but a face-down spell's, which
        // has no text (CR 708.2).
        let face_down = self.stack.iter().any(
            |o| matches!(o, StackObject::Spell { card: c, via: Via::FaceDown, .. } if *c == card),
        );
        let own = self
            .known(card)
            .and_then(|k| k.runs.as_ref().ok())
            .filter(|_| !face_down);
        // CR 702.180a, 118.7a: harmonize's creature's power off its
        // generic mana; CR 107.1b: a negative power reduces nothing.
        if let Some(o) = self.harmonized.get(&card) {
            let power = all
                .get(o)
                .and_then(|c| c.pt)
                .expect("a harmonize creature's power is read as it is chosen (CR 601.2b–f)")
                .power;
            less += power.max(0) as u32;
        }
        for change in own.iter().flat_map(|r| r.own_cost_changes.values()) {
            if change
                .when
                .as_ref()
                .is_none_or(|w| self.own_cost_holds(w, p, card, &all))
            {
                less += match &change.by {
                    lower::OwnCostBy::N(n) => *n,
                    // CR 107.1b: a negative power counts, and a negative
                    // total is no reduction. One with no power is refused
                    // as the spell is cast (`cast`).
                    lower::OwnCostBy::TotalPower(f) => all
                        .values()
                        .filter(|c| c.controller == p && f.matches_card(c))
                        .filter_map(|c| c.pt.map(|pt| pt.power))
                        .sum::<i32>()
                        .max(0) as u32,
                    lower::OwnCostBy::Each(f) => all
                        .values()
                        .filter(|c| c.controller == p && f.matches_card(c))
                        .count() as u32,
                    // CR 404.2: the caster's graveyard is face up, but a
                    // card in it the engine doesn't know, or whose
                    // characteristics it can't read, is no count: the
                    // cast is refused for `step`.
                    lower::OwnCostBy::InYourGraveyard { each, of } => {
                        let printed: Option<Vec<&Chars>> = self.players[p.0 as usize]
                            .graveyard
                            .iter()
                            .map(|c| self.known(*c).and_then(|k| k.printed.as_ref()))
                            .collect();
                        match printed {
                            Some(printed) => {
                                each * printed.into_iter().filter(|ch| of.matches(ch)).count()
                                    as u32
                            }
                            None => {
                                self.unknowable.borrow_mut().get_or_insert_with(|| {
                                    Rejected::Refused {
                                        card: self.face_name(card).unwrap_or("a spell").to_string(),
                                        refusal: Unrunnable::new(
                                            "a spell's own cost for each card in a graveyard",
                                            "reads the cards in a graveyard by what they are, \
                                             and one of them is hidden or unread",
                                        ),
                                    }
                                });
                                // zero: the cast is refused, so this total is never paid.
                                0
                            }
                        }
                    }
                };
            }
        }
        let total = ManaCost {
            generic: (cost.generic + more).saturating_sub(less),
            shards: cost.shards,
        };
        self.floored(card, total, &all)
    }

    /// CR 601.2f: once the total cost is determined, a floor that directly
    /// affects it (Trinisphere's) raises a mana component of fewer mana to
    /// it, the mana added generic; the highest floor is the one that
    /// matters. A {2/W} symbol is one mana or two, as it is paid, so a
    /// floor over a cost with one is refused by name.
    fn floored(&self, card: CardId, total: ManaCost, all: &BTreeMap<ObjectId, Chars>) -> ManaCost {
        let mut floor = 0;
        for (id, chars) in all {
            let perm = &self.permanents[id];
            let Some(runs) = self.known(perm.card).and_then(|k| k.runs.as_ref().ok()) else {
                continue;
            };
            for a in &chars.abilities {
                let Ability::Unread(n) = a else { continue };
                if let Some(f) = runs.cost_floors.get(n) {
                    if !(f.while_untapped && perm.tapped) {
                        floor = floor.max(f.n);
                    }
                }
            }
        }
        if floor == 0 {
            return total;
        }
        if total.shards.iter().any(|s| matches!(s, Shard::TwoOr(_))) {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: self.face_name(card).unwrap_or("a spell").to_string(),
                    refusal: Unrunnable::new(
                        "CostFloor over {2/C}",
                        "has a {2/C} symbol, one mana or two as it is paid, under a floor on its total cost",
                    ),
                });
            return total;
        }
        let mana = total.generic + total.shards.len() as u32;
        ManaCost {
            generic: total.generic + floor.saturating_sub(mana),
            shards: total.shards,
        }
    }

    /// Whether a spell's own cost change's condition holds for its caster
    /// `p` as its total cost is determined (CR 601.2f), the spell `card`.
    pub(super) fn own_cost_holds(
        &self,
        when: &lower::OwnCostIf,
        p: PlayerId,
        card: CardId,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> bool {
        match when {
            lower::OwnCostIf::OpponentControlsNone(f) => (0..self.players.len())
                .map(|q| PlayerId(q as u8))
                .filter(|q| *q != p && !self.player(*q).left)
                .any(|q| !all.values().any(|c| c.controller == q && f.matches_card(c))),
            lower::OwnCostIf::YouControl(f) => {
                all.values().any(|c| c.controller == p && f.matches_card(c))
            }
            // Of no permanent: the spell is on the stack.
            lower::OwnCostIf::ThisTurn(t) => self.happened_this_turn(t, p, None),
            // CR 601.2c: the targets chosen, which come before the total
            // cost; none yet is no reduction yet.
            lower::OwnCostIf::Targets(f) => {
                let chosen = self.stack.iter().rev().find_map(|o| match o {
                    StackObject::Spell {
                        card: c, targets, ..
                    } if *c == card => Some(targets),
                    _ => None,
                });
                let matching = self.legal_targets(
                    &TargetSpec::Permanent(f.clone()),
                    p,
                    self.spell_chars(card).as_ref(),
                    None,
                    TargetX::Unannounced,
                );
                chosen.is_some_and(|ts| ts.iter().any(|t| matching.contains(t)))
            }
        }
    }

    /// Whether a cost change's spells include this one: its card's
    /// characteristics, and its flash for "spells with flash" (CR 702.8a).
    pub(super) fn changes(&self, change: &lower::CostChange, card: CardId, spell: &Chars) -> bool {
        change.spells.matches(spell)
            && (!change.with_flash
                || self
                    .known(card)
                    .is_some_and(|k| k.runs.as_ref().is_ok_and(|r| r.flash)))
    }

    /// CR 101.2: a spell that says it can't be countered, as Abrupt
    /// Decay's "This spell can't be countered." (CR 113.6g), or that a
    /// static on the battlefield says can't be, as Cunning Nightbonder's
    /// "spells with flash you cast … can't be countered".
    pub(super) fn uncounterable(&self, card: CardId, caster: PlayerId) -> bool {
        if self.spent_uncounterable.contains(&card) {
            return true;
        }
        // CR 708.2: a face-down spell has no text of its own to say it.
        let face_down = self.stack.iter().any(
            |o| matches!(o, StackObject::Spell { card: c, via: Via::FaceDown, .. } if *c == card),
        );
        if !face_down
            && self
                .known(card)
                .and_then(|k| k.runs.as_ref().ok())
                .is_some_and(|r| r.uncounterable)
        {
            return true;
        }
        let Some(spell) = self.spell_chars(card) else {
            return false;
        };
        self.characteristics().into_iter().any(|(id, chars)| {
            let Some(runs) = self
                .known(self.permanents[&id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                return false;
            };
            chars.abilities.iter().any(|a| {
                let Ability::Unread(n) = a else { return false };
                runs.cost_changes.get(n).is_some_and(|change| {
                    change.uncounterable
                        && match change.cast_by {
                            lower::CastBy::Anyone => true,
                            lower::CastBy::You => caster == chars.controller,
                            lower::CastBy::Opponents => caster != chars.controller,
                        }
                        && (!change.your_turn || chars.controller == self.active)
                        && self.changes(change, card, &spell)
                })
            })
        })
    }

    /// What a spell on the stack, or a card about to be one, is to what
    /// looks at spells: a face-down spell's characteristics (CR 708.4), or
    /// its card's printed ones; `None` for a hidden card.
    pub(super) fn spell_chars(&self, card: CardId) -> Option<Chars> {
        let face_down = self.stack.iter().find_map(|o| match o {
            StackObject::Spell {
                card: c,
                controller,
                via: Via::FaceDown,
                ..
            } if *c == card => Some(*controller),
            _ => None,
        });
        match face_down {
            Some(controller) => Some(face_down_chars(controller)),
            None => {
                let known = self.known(card)?;
                let mut chars = known.printed.clone()?;
                // CR 202.3e: on the stack, its X is the number chosen.
                let x = self.stack.iter().find_map(|o| match o {
                    StackObject::Spell { card: c, x, .. } if *c == card => *x,
                    _ => None,
                });
                if let Some(x) = x {
                    chars.mana_value = chars.mana_value.saturating_add(x.saturating_mul(known.x));
                }
                Some(chars)
            }
        }
    }

    /// The cards its cost exiles from the hand, once any permanents it
    /// sacrifices are gone (CR 601.2h), then those it returns.
    pub(super) fn cards_or_return(&mut self, player: PlayerId, spell: CardId) {
        let Some(cards) = self.other_costs(spell).cards else {
            return self.return_or_cast(player, spell);
        };
        let count = match cards.count {
            lower::CardCount::N(n) => n,
            lower::CardCount::X => match self.spell_x(spell) {
                Some(x) => x,
                // Cast for other than its mana cost, the engine sets no
                // X (`x_or_targets`), so it can't say how many. CR 107.3b
                // would make it 0 cast without paying its mana cost.
                None => {
                    self.unknowable
                        .borrow_mut()
                        .get_or_insert_with(|| Rejected::Refused {
                            card: self.face_name(spell).unwrap_or("a spell").to_string(),
                            refusal: Unrunnable::new(
                                "a cost of X cards with no X announced",
                                "a spell's cost moves X cards, and it was cast other than for its \
                                 mana cost, which announces no X here",
                            ),
                        });
                    return;
                }
            },
        };
        // CR 601.2h: unpayable costs can't be paid, and the cast would be
        // undone (CR 734.1), which the engine doesn't do here; the X was
        // announced before mana abilities could change the graveyard
        // (CR 601.2b, 601.2g), so it couldn't be refused then.
        let (legal, unsure) = self.payable_cards(player, &cards);
        if legal.len() + unsure < count as usize {
            self.unknowable
                .borrow_mut()
                .get_or_insert_with(|| Rejected::Refused {
                    card: self.face_name(spell).unwrap_or("a spell").to_string(),
                    refusal: Unrunnable::new(
                        "a cost of more cards than there are",
                        "a spell's cost moves more cards than its caster has where it takes \
                         them from, and the game doesn't undo a cast",
                    ),
                });
            return;
        }
        self.waiting = Waiting::PayCards {
            player,
            source: spell,
            cards: cards.counted(count),
            then: AfterCards::SpellRest,
        }
    }

    /// The X announced for the spell `spell` on the stack (CR 601.2b).
    pub(super) fn spell_x(&self, spell: CardId) -> Option<u32> {
        self.stack.iter().find_map(|o| match o {
            StackObject::Spell { card, x, .. } if *card == spell => *x,
            _ => None,
        })
    }

    /// The permanents its cost returns to hand, once any it sacrifices are
    /// gone, then the spell becomes cast.
    pub(super) fn return_or_cast(&mut self, player: PlayerId, spell: CardId) {
        match self.other_costs(spell).returned {
            // CR 601.2h: a permanent sacrificed for its mana can leave too
            // few to return, which would undo the cast (CR 734.1).
            Some(returned)
                if {
                    let (count, legal) = self.returnable(player, &returned);
                    legal.len() < count as usize
                } =>
            {
                let card = self.face_name(spell).unwrap_or("a spell").to_string();
                self.halted.get_or_insert(Rejected::Refused {
                    card,
                    refusal: Unrunnable::new(
                        "a cost returning more permanents than are left once mana is made",
                        "a spell's cost returns more permanents than its caster controls once its \
                         mana is made, and the game doesn't undo a cast",
                    ),
                });
            }
            Some(returned) => {
                self.waiting = Waiting::ReturnToHand {
                    player,
                    spell,
                    returned,
                    then: AfterReturn::Spell,
                }
            }
            None => self.cast_done(player, spell),
        }
    }

    /// How many permanents a cost returns to hand, and those of `p`'s it
    /// may return.
    pub(super) fn returnable(
        &self,
        p: PlayerId,
        returned: &lower::Returned,
    ) -> (u32, Vec<ObjectId>) {
        match returned {
            lower::Returned::Permanents(count, filter) => (*count, self.sacrificable(p, filter)),
            // CR 509.1h: an attacking creature no creature was declared
            // blocking is unblocked once blockers are declared, which is
            // only so from the declare blockers step on, and stays so
            // until it is removed from combat or the combat ends.
            lower::Returned::UnblockedCreature => {
                let declared = matches!(
                    self.step,
                    Step::DeclareBlockers
                        | Step::FirstStrikeDamage
                        | Step::CombatDamage
                        | Step::EndOfCombat
                );
                let legal = match &self.combat {
                    Some(combat) if declared => {
                        let all = self.characteristics();
                        combat
                            .attackers
                            .keys()
                            .filter(|o| {
                                !combat.blocked.contains(*o)
                                    && all.get(*o).is_some_and(|c| {
                                        c.controller == p && c.is(CardType::Creature)
                                    })
                            })
                            .copied()
                            .collect()
                    }
                    _ => Vec::new(),
                };
                (1, legal)
            }
        }
    }

    /// The total power `spell`'s teamwork taps, if it is being cast using
    /// teamwork (CR 702.194a–b).
    pub(super) fn teamwork_paid(&self, spell: CardId) -> Option<u32> {
        let kicked = self
            .stack
            .iter()
            .any(|o| matches!(o, StackObject::Spell { card, kicked: true, .. } if *card == spell));
        // A spell cast face down, with no runs to read, paid none.
        if !kicked {
            return None;
        }
        match self.runs_of(spell).optional {
            Some(lower::OptionalCost::Teamwork(power)) => Some(power),
            _ => None,
        }
    }

    /// What the rest of a spell's cost taps once its mana is paid (CR
    /// 601.2h): its other costs' permanents or its teamwork's creatures,
    /// `Err` if it has both, which the game can't pay together yet.
    pub(super) fn spell_taps(&self, spell: CardId) -> Result<Option<(lower::Tapping, Filter)>, ()> {
        match (self.other_costs(spell).tapped, self.teamwork_paid(spell)) {
            (Some(_), Some(_)) => Err(()),
            (Some((count, filter)), None) => Ok(Some((lower::Tapping::Exactly(count), filter))),
            // CR 702.194a.
            (None, Some(power)) => Ok(Some((
                lower::Tapping::TotalPower(power),
                lower::teamwork_taps(),
            ))),
            (None, None) => Ok(None),
        }
    }

    /// What the spell on the stack costs beyond mana: its alternative
    /// cost's, if it was cast for one, and its additional cost, unless it
    /// was cast face down (CR 601.2f, 118.9d, 702.37c).
    pub(super) fn other_costs(&self, spell: CardId) -> lower::OtherCosts {
        self.other_costs_bought(spell, self.bought_back.contains(&spell))
            .expect("a buyback clashing with another cost is refused")
    }

    /// `other_costs` with its buyback paid or not: `None` if the buyback
    /// moves the same kind of thing as the rest, which the game can't pay
    /// together (an escape a permanent grants, which `runnable`'s check of
    /// the card's own costs never sees).
    pub(super) fn other_costs_bought(
        &self,
        spell: CardId,
        bought_back: bool,
    ) -> Option<lower::OtherCosts> {
        let via = self.stack.iter().find_map(|o| match o {
            StackObject::Spell { card, via, .. } if *card == spell => Some(*via),
            _ => None,
        });
        // A face-down spell may be a hidden card, with no runs to read.
        let via = match via {
            None | Some(Via::FaceDown) => return Some(lower::OtherCosts::default()),
            Some(v) => v,
        };
        let runs = self.runs_of(spell);
        let base = match via {
            Via::Alternative(n) => runs.alternatives[&n].other.clone(),
            Via::Escape(by, n) => self.runs_of(by).grants_escape[&n].other.clone(),
            _ => lower::OtherCosts::default(),
        };
        let base = match &runs.additional {
            // CR 601.2b: paid with the mana it offers instead.
            Some(_) if self.paid_instead.contains(&spell) => base,
            Some(more) => base
                .and(&more.other)
                .expect("an alternative its additional cost clashes with is dormant"),
            None => base,
        };
        // CR 601.2f, 702.33a: kicked, its kicker's cost beyond mana too.
        let kicked = self
            .stack
            .iter()
            .any(|o| matches!(o, StackObject::Spell { card, kicked: true, .. } if *card == spell));
        let base = match &runs.optional {
            Some(lower::OptionalCost::Kicker(_, kick)) if kicked => base.and(kick)?,
            _ => base,
        };
        // CR 601.2f, 702.27a.
        match &runs.buyback {
            Some((_, bought)) if bought_back => base.and(bought),
            _ => Some(base),
        }
    }

    /// Whether `p` can pay a spell's costs beyond mana (CR 601.2h): its
    /// life, and as many permanents and cards as they move, a hidden card
    /// in the hand maybe one, the card cast `c` not (CR 601.2a).
    pub(super) fn other_payable(&self, p: PlayerId, c: CardId, other: &lower::OtherCosts) -> bool {
        self.player(p).life >= other.life as i32
            && other
                .tapped
                .as_ref()
                .is_none_or(|(k, f)| self.tappable(p, f).len() >= *k as usize)
            && other
                .sacrifice
                .as_ref()
                .is_none_or(|(k, f)| self.sacrificable(p, f).len() >= *k as usize)
            && other.returned.as_ref().is_none_or(|r| {
                let (k, legal) = self.returnable(p, r);
                legal.len() >= k as usize
            })
            && other.beheld.as_ref().is_none_or(|f| {
                let (known, unsure) = self.beholdable(p, f);
                known || unsure
            })
            && other.cards.as_ref().is_none_or(|k| {
                let (legal, unsure) = self.payable_cards(p, k);
                let legal = legal.iter().filter(|x| **x != c).count();
                // An X of 0 moves none (CR 107.3a); a greater one is
                // checked as the cards are paid (`cards_or_return`).
                let least = match k.count {
                    lower::CardCount::N(n) => n,
                    lower::CardCount::X => 0,
                };
                legal + unsure >= least as usize
            })
    }

    /// Whether `p` can behold what `f` matches: a permanent of theirs or
    /// a card in their hand (CR 701.4a), which the spell beholding it has
    /// left for the stack (CR 601.2a); and whether a hidden card in their
    /// hand may be one.
    pub(super) fn beholdable(&self, p: PlayerId, f: &Filter) -> (bool, bool) {
        let permanent = self
            .characteristics()
            .values()
            .any(|ch| ch.controller == p && f.matches_card(ch));
        let hand = &self.player(p).hand;
        let card = hand.iter().any(|x| {
            self.known(*x)
                .and_then(|k| k.printed.as_ref())
                .is_some_and(|ch| f.matches_card(ch))
        });
        let unsure = hand.iter().any(|x| self.known(*x).is_none());
        (permanent || card, unsure)
    }

    /// The permanents `player` could sacrifice for the spell on the stack
    /// that is `spell`, or the ability of it being activated, its mana
    /// being paid, and how many its cost sacrifices (Fireblast's two
    /// Mountains, Siege-Gang Commander's Goblin), if it sacrifices any.
    pub fn sacrificed_for(&self, player: PlayerId, spell: CardId) -> Option<(u32, Vec<ObjectId>)> {
        let Waiting::Paying { paying, .. } = &self.waiting else {
            return None;
        };
        let (count, filter) = self.sacrifice_owed(spell, *paying)?;
        Some((count, self.sacrificable(player, &filter)))
    }

    /// CR 601.2i: the spell becomes cast, what waits for a spell cast
    /// triggers, and its caster had priority, so gets it again.
    pub(super) fn cast_done(&mut self, player: PlayerId, spell: CardId) {
        self.before_cast = None;
        match self.spell_chars(spell) {
            Some(chars) => self.cast_this_turn.push_back((player, chars)),
            None => {
                self.unknowable
                    .borrow_mut()
                    .get_or_insert_with(|| Rejected::Refused {
                        card: self.face_name(spell).unwrap_or("a spell").to_string(),
                        refusal: Unrunnable::new(
                            "a spell cast whose characteristics aren't read",
                            "a spell was cast whose characteristics the game can't read, and the spells \
                             cast this turn are recorded by them",
                        ),
                    });
            }
        }
        self.became_targets();
        self.trigger_on(Event::Cast {
            card: spell,
            controller: player,
        });
        // CR 608.2g: cast as an instruction resolved, no player gets
        // priority, and its spell or ability goes on resolving.
        if let Some(at) = self.cast_then.take() {
            return self.follow(*at);
        }
        // CR 608.2g, 117.3b: cast as an ability resolved, which is then
        // done, the active player getting priority.
        if let Some(source) = self.cast_resolving.take() {
            self.last_resolved = Some(source);
            return self.give_priority(self.active, 0);
        }
        self.give_priority(player, 0);
    }

    /// A spell leaves the stack for its owner's graveyard, or exile if it
    /// was cast for flashback (CR 702.34a), or, `resolved` with its
    /// controller, as an Adventure: exiled, and that player may cast it
    /// from there (CR 716.3d).
    /// CR 608.2m, 608.2n: a spell whose own instruction exiled it goes on
    /// resolving, and is in exile at the end of it rather than put into
    /// its owner's graveyard, its card's characteristics again (CR
    /// 709.4, 712.6a). Neither buyback's return nor an adventure's exile
    /// applies, since it has already left the stack.
    pub(super) fn off_the_stack_exiled(&mut self, card: CardId) {
        self.turn_to_card(card);
        self.hasty.remove(&card);
        self.evoked.remove(&card);
        self.sneaking.remove(&card);
        self.kicked.remove(&card);
        self.divided.remove(&card);
        self.bought_back.remove(&card);
        self.paid_instead.remove(&card);
        self.harmonized.remove(&card);
        self.put_in_exile(card);
    }

    /// The spell of `c` removed from the stack by `by`'s counter, unless it
    /// can't be countered (CR 701.6a, 101.2): how it was cast, for where
    /// its card goes next.
    pub(super) fn counter_spell(&mut self, c: CardId, by: CardId) -> Option<Via> {
        let k = self.stack.iter().position(|x| {
            matches!(x, StackObject::Spell { card, controller, .. }
                if *card == c && !self.uncounterable(c, *controller))
        })?;
        let StackObject::Spell { via, .. } = self.stack.remove(k) else {
            unreachable!("found a spell")
        };
        self.countered.push_back((c, by));
        Some(via)
    }

    pub(super) fn off_the_stack(&mut self, card: CardId, via: Via, resolved: Option<PlayerId>) {
        self.off_the_stack_to(card, via, resolved, None)
    }

    /// As `off_the_stack`, a countered card put `instead` where the
    /// counter's own words say rather than its owner's graveyard (CR
    /// 614.1a).
    pub(super) fn off_the_stack_to(
        &mut self,
        card: CardId,
        via: Via,
        resolved: Option<PlayerId>,
        instead: Option<lower::Countered>,
    ) {
        let adventure = self.side_up(card) == Side::Back
            && self
                .two_faces(card)
                .is_some_and(|t| t.layout == TwoFaced::Adventure);
        // CR 709.4, 712.6a, 716.4: its card's characteristics, in any
        // other zone.
        self.turn_to_card(card);
        if let (true, Some(controller)) = (adventure, resolved) {
            self.put_in_exile(card);
            self.adventuring.insert(card, controller);
            return;
        }
        self.hasty.remove(&card);
        self.evoked.remove(&card);
        self.sneaking.remove(&card);
        self.kicked.remove(&card);
        self.divided.remove(&card);
        self.harmonized.remove(&card);
        // CR 702.27a: as it resolves, not as it is countered or doesn't
        // resolve (CR 608.2b).
        let bought = self.bought_back.remove(&card).is_some();
        let exiled = match via {
            Via::Alternative(n) => self.runs_of(card).alternatives[&n].exiled,
            // CR 708.9: revealed as it leaves the stack. CR 702.138a:
            // escape, unlike flashback, says nothing of where it goes.
            Via::ManaCost
            | Via::FaceDown
            | Via::Suspend
            | Via::Plotted
            | Via::WithoutPaying
            | Via::Escape(..) => false,
        };
        // CR 702.34a: flashback's exile applies wherever else it would
        // go, its hand too. A counter's library or hand is a
        // self-replacement, applied first (CR 614.15), and flashback's
        // then applies to that event: the card ends in exile.
        let owner = self.owner(card);
        if exiled || instead == Some(lower::Countered::Exile) {
            self.put_in_exile(card);
        } else if bought && resolved.is_some() || instead == Some(lower::Countered::OwnersHand) {
            self.players[owner.0 as usize].hand.push_back(card);
        } else if instead == Some(lower::Countered::LibraryTop) {
            // The top, which a draw takes first (CR 121.1).
            self.players[owner.0 as usize].library.push_front(card);
        } else {
            self.put_into_graveyard(owner, card, Left::Elsewhere);
        }
    }

    /// Pay a mana ability's cost and resolve it at once (CR 605.3b).
    pub(super) fn activate(&mut self, p: PlayerId, a: ManaActivation) {
        let chars = self.characteristics();
        // The types it was offered are asked again as it is activated, so
        // that one the engine can't read refuses this answer by name
        // (`could_produce`).
        if let Some(m::Adds::CouldProduce { filter, .. }) =
            self.mana_def(a.source, a.ability).map(|d| &d.adds)
        {
            let unread = std::cell::RefCell::default();
            self.could_produce(
                filter,
                a.source,
                &chars[&a.source],
                &chars,
                &[(a.source, a.ability)],
                &unread,
            );
            if let Some(r) = unread.into_inner() {
                self.halted.get_or_insert(r);
            }
        }
        let perm = &self.permanents[&a.source];
        let spend_only = self
            .mana_def(a.source, a.ability)
            .and_then(|d| d.spend_only.clone());
        let (tap, life, damage, counter, once, removes) = match a.ability {
            Ability::Intrinsic(_) => (true, 0, 0, None, None, None),
            Ability::Granted { from, n } => {
                let def = self
                    .granted_mana(from, n)
                    .expect("a listed granted ability runs");
                (
                    def.tap,
                    def.life,
                    def.damage_to_you,
                    def.counter.clone(),
                    None,
                    def.remove_counter
                        .clone()
                        .map(|c| (c, def.sacrificed_when_none)),
                )
            }
            Ability::Unread(n) => {
                let runs = self.known(perm.card).and_then(|k| k.runs.as_ref().ok());
                let def = &runs.expect("a listed ability runs").mana[&n];
                let once = def.once_per_turn.then_some(n);
                let removes = def
                    .remove_counter
                    .clone()
                    .map(|c| (c, def.sacrificed_when_none));
                (
                    def.tap,
                    def.life,
                    def.damage_to_you,
                    def.counter.clone(),
                    once,
                    removes,
                )
            }
            _ => unreachable!("only mana abilities are listed"),
        };
        if let Some((c, _)) = &removes {
            self.battlefield.remove_counters(a.source, c, 1);
        }
        if let Some(n) = once {
            self.used.insert((a.source, n));
        }
        // CR 602.2b: a counter put on it is part of the cost.
        if let Some(c) = counter {
            self.put_counters(p, a.source, c, 1);
        }
        if tap {
            self.tap(a.source);
        }
        // Not tapped for mana, which only its source's {T} is (CR
        // 106.12): Wild Growth adds nothing for them.
        for o in a.taps.ids() {
            self.tap(*o);
        }
        // CR 119.4.
        self.lose_life(p, life);
        // CR 106.6: the mana a restricted ability makes is held apart;
        // the mana the triggered mana abilities its tapping triggers add
        // (CR 605.1b) is theirs, and pays for anything.
        let held = match spend_only {
            None => None,
            Some(only) => {
                let extra = if a.taps_source {
                    self.tapped_for_mana(a.source, &chars)
                } else {
                    ManaPool::default()
                };
                let chosen = match only.of_chosen() {
                    false => None,
                    true => match self.battlefield.objects[&a.source].chosen_type.clone() {
                        Some(t) => Some(t),
                        None => {
                            let card = self.permanents[&a.source].card;
                            self.halted = Some(Rejected::Refused {
                                card: self.face_name(card).unwrap_or("a permanent").to_string(),
                                refusal: Unrunnable::new(
                                    "SpendOnly of no chosen type",
                                    "makes mana spent only on the chosen type, and no type was \
                                     chosen",
                                ),
                            });
                            None
                        }
                    },
                };
                Some((SpendKey { only, chosen }, a.adds.minus(&extra), extra))
            }
        };
        let player = &mut self.players[p.0 as usize];
        player.spend(&a.pays);
        match held {
            None => player.pool.add_all(&a.adds),
            Some((key, made, extra)) => {
                player.held.entry(key).or_default().add_all(&made);
                player.pool.add_all(&extra);
            }
        }
        // CR 106.12a: as it resolves, if it made mana of its own; what
        // Wild Growth adds on top is another ability's (CR 605.1b). A
        // permanent the cost sacrificed (CR 602.2b, 601.2h) is still on
        // the battlefield here, and is read as it last was there.
        if tap
            && !a
                .adds
                .minus(&self.tapped_for_mana(a.source, &chars))
                .is_empty()
        {
            self.trigger_on(Event::TappedForMana(a.source));
        }
        // CR 120.3a, 120.3f: its damage to its controller is life lost,
        // and gained back if it has lifelink; CR 615.6: none, prevented,
        // by what prevents other damage to them (`deal`).
        let source = chars[&a.source].clone();
        let from = self.object_dealt_from(Some(a.source));
        self.deal(Some(&source), from, p, &[(Target::Player(p), damage)]);
        if let Some(o) = a.sacrifices {
            self.sacrifice(o);
        }
        // "If there are no mining counters on this land, sacrifice it."
        if let Some((c, true)) = removes {
            if self.counters_on(a.source, &c) == 0 {
                self.sacrifice(a.source);
            }
        }
    }
}
