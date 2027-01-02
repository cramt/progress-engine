//! The turn and the zones: steps and priority (CR 500.1, 117.3), the
//! state-based actions (CR 704.3), and cards moving between zones (CR 400.1).

use super::*;

/// Every kind of step, for what is read of each before the plan is walked.
const STEPS: [Step; 13] = [
    Step::Untap,
    Step::Upkeep,
    Step::Draw,
    Step::PrecombatMain,
    Step::BeginningOfCombat,
    Step::DeclareAttackers,
    Step::DeclareBlockers,
    Step::FirstStrikeDamage,
    Step::CombatDamage,
    Step::EndOfCombat,
    Step::PostcombatMain,
    Step::End,
    Step::Cleanup,
];

/// The next player after `p` in turn order who is still in the game
/// (CR 800.4k).
fn next_in_game(players: &[Player], p: PlayerId) -> PlayerId {
    let n = players.len();
    (1..=n)
        .map(|i| PlayerId(((p.0 as usize + i) % n) as u8))
        .find(|q| !players[q.0 as usize].left)
        .unwrap_or(p)
}

impl Game {
    /// A permanent becomes a copy where it is (CR 707.4), its layer 1
    /// values the copy's from now on (CR 613.2a). Copiable values the
    /// engine can't run, which an exception's line could make of a copy
    /// that runs, are no copy it makes.
    pub(super) fn become_copy(
        &mut self,
        id: ObjectId,
        copied: &Arc<Known>,
        except: &[lower::Except],
        this: Option<&str>,
    ) {
        let card = self.permanents[&id].card;
        // A copy the engine can't make is refused, never left uncopied.
        if let Err(refusal) = self.make_copy(card, copied, except, this) {
            self.halted = Some(Rejected::Refused {
                card: copied.text.name.clone(),
                refusal,
            });
            return;
        }
        let Ok(runs) = &self.known(card).expect("a copy is known").runs else {
            unreachable!("a copy made runs")
        };
        let mut chars = runs.lowered.chars.clone();
        chars.controller = self.battlefield.objects[&id].printed.controller;
        let statics = runs.lowered.statics.clone();
        self.battlefield.become_copy(id, chars, statics);
    }

    /// What the engine runs of the text an ability is printed on.
    pub(super) fn face_runs(&self, card: CardId, printed: Printed) -> &Runnable {
        self.printed(card, printed)
            .runs
            .as_ref()
            .expect("only a card that runs has abilities")
    }

    /// The chapter numbers of the chapter abilities Saga `id` has, as the
    /// layers have it now (CR 715.2a, 715.2d): none for a permanent that
    /// is no Saga or has lost them.
    pub(super) fn chapters_of(&self, id: ObjectId, chars: &Chars) -> Vec<u32> {
        if !chars.subtypes.contains(&Subtype::Other("Saga".into())) {
            return Vec::new();
        }
        let runs = self.runs_of(self.permanents[&id].card);
        runs.triggered
            .iter()
            .filter(|(n, _)| chars.abilities.contains(&Ability::Unread(**n)))
            .filter_map(|(_, t)| match &t.event {
                TriggerEvent::Chapters(ns) => Some(ns.iter().copied()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// Whether a chapter ability of permanent `id` has triggered and not
    /// yet left the stack (CR 715.4): waiting to be put on it, or on it.
    fn chapter_waiting(&self, id: ObjectId) -> bool {
        let chapter = |source: CardId, ability: TriggerOf| {
            ability.printed().is_some_and(|(printed, n)| {
                self.printed(source, printed).runs.as_ref().is_ok_and(|r| {
                    r.triggered
                        .get(&n)
                        .is_some_and(|t| matches!(t.event, TriggerEvent::Chapters(_)))
                })
            })
        };
        self.pending
            .iter()
            .any(|p| p.object == Some(id) && chapter(p.source, p.ability))
            || self.stack.iter().any(|s| {
                matches!(s, StackObject::Trigger { object: Some(o), source, ability, .. }
                    if *o == id && chapter(*source, *ability))
            })
    }

    pub(super) fn runs_of(&self, card: CardId) -> &Runnable {
        match self.known(card) {
            Some(k) => k.runs.as_ref().expect("only a card that runs enters"),
            None => unreachable!("only a known card enters"),
        }
    }

    /// The permanent becomes untapped, unless it has a stun counter, one
    /// of which is removed instead (CR 122.1d). Only a tapped permanent
    /// can be untapped (CR 701.26b), so an untapped one keeps its
    /// counters.
    pub(super) fn untap(&mut self, o: ObjectId) {
        let Some(perm) = self.permanents.get_mut(&o) else {
            return;
        };
        if !perm.tapped {
            return;
        }
        let stunned = self
            .battlefield
            .objects
            .get(&o)
            .is_some_and(|ob| ob.counters.contains_key(&Counter::Stun));
        if stunned {
            let card = perm.card;
            self.battlefield.remove_counters(o, &Counter::Stun, 1);
            let controller = self.characteristics()[&o].controller;
            self.unstunned.push_back((controller, card));
        } else {
            perm.tapped = false;
        }
    }

    /// The card is put onto the battlefield, a new object (CR 400.7).
    pub(super) fn place(&mut self, card: CardId, controller: PlayerId, tapped: bool, then: Then) {
        // CR 614.12a: the name is chosen before it enters.
        if self.chooses(card, controller, &Enters::ChooseName) {
            self.waiting = Waiting::ChooseNameEntering {
                player: controller,
                card,
                tapped,
                then,
            };
            return;
        }
        // CR 614.12a: the color is chosen before it enters.
        if let Some(colors) = self.chooses_color(card, controller) {
            self.waiting = Waiting::ChooseColorEntering {
                player: controller,
                card,
                colors,
                tapped,
                then,
            };
            return;
        }
        // CR 614.12a: the type is chosen before it enters.
        if self.chooses(card, controller, &Enters::ChooseCreatureType) {
            self.waiting = Waiting::ChooseCreatureType {
                player: controller,
                card,
                tapped,
                then,
            };
            return;
        }
        self.arrive(card, controller, tapped);
        self.proceed(then);
    }

    /// The card arrives on the battlefield, and what waits for that
    /// triggers.
    pub(super) fn arrive(&mut self, card: CardId, controller: PlayerId, tapped: bool) {
        self.arrive_attached(card, controller, tapped, None);
    }

    /// As `arrive`, with the creature type or name chosen as it entered,
    /// there before anything sees it enter.
    pub(super) fn arrive_chosen(
        &mut self,
        card: CardId,
        controller: PlayerId,
        tapped: bool,
        chosen: Chosen,
    ) {
        self.arrive_with(card, controller, tapped, None, Some(chosen), None);
    }

    /// As `arrive`, attached to `to` as it enters, as an Aura spell
    /// resolves (CR 608.3c).
    pub(super) fn arrive_attached(
        &mut self,
        card: CardId,
        controller: PlayerId,
        tapped: bool,
        to: Option<ObjectId>,
    ) {
        self.arrive_with(card, controller, tapped, to, None, None);
    }

    pub(super) fn arrive_with(
        &mut self,
        card: CardId,
        controller: PlayerId,
        tapped: bool,
        to: Option<ObjectId>,
        chosen: Option<Chosen>,
        extra: Option<(Counter, u32)>,
    ) {
        let (chosen, named, color) = match chosen {
            None => (None, None, None),
            Some(Chosen::Type(t)) => (Some(t), None, None),
            Some(Chosen::Name(n)) => (None, Some(n), None),
            Some(Chosen::Color(c)) => (None, None, Some(c)),
        };
        // A way in that skipped the choice would leave "the chosen color"
        // naming no color (CR 614.12a).
        if color.is_none() && self.chooses_color(card, controller).is_some() {
            self.halted = Some(Rejected::Refused {
                card: self.face_name(card).unwrap_or("a card").to_string(),
                refusal: Unrunnable::new(
                    "a color chosen as it enters, by this way in",
                    "puts a permanent onto the battlefield that chooses a color as it enters \
                     by a way the game can't ask that choice in yet (CR 614.12a)",
                ),
            });
            return;
        }
        // A way in that skipped the choice would leave "the chosen name"
        // naming nothing it should (CR 614.12a).
        if named.is_none() && self.chooses(card, controller, &Enters::ChooseName) {
            self.halted = Some(Rejected::Refused {
                card: self.face_name(card).unwrap_or("a card").to_string(),
                refusal: Unrunnable::new(
                    "a card name chosen as it enters, by this way in",
                    "puts a permanent onto the battlefield that chooses a card name as it \
                     enters by a way the game can't ask that choice in yet (CR 614.12a)",
                ),
            });
            return;
        }
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let statics = runs.lowered.statics.clone();
        let protector = match self.protector(card, &chars) {
            Ok(p) => p,
            Err(refusal) => {
                self.halted = Some(Rejected::Refused {
                    card: self.face_name(card).unwrap_or("a battle").to_string(),
                    refusal,
                });
                return;
            }
        };
        let loyalty = match self.printed_loyalty(card, &chars) {
            Ok(n) => n,
            Err(refusal) => {
                self.halted = Some(Rejected::Refused {
                    card: self.face_name(card).unwrap_or("a planeswalker").to_string(),
                    refusal,
                });
                return;
            }
        };
        let token = self.cards[card.0 as usize].made == Made::Token;
        let saga = chars.subtypes.contains(&Subtype::Other("Saga".into()));
        // CR 702.190b: sneak's permanent enters tapped and attacking.
        let sneaked = match self.entering_sneaked {
            Some((c, q)) if c == card => {
                self.entering_sneaked = None;
                Some(q)
            }
            _ => None,
        };
        let tapped = tapped || sneaked.is_some() || self.tapped_by_others(&chars, &statics, token);
        // CR 603.6d, 614.12: counted as part of its entering, before it
        // is on the battlefield.
        let over: Vec<(Counter, u32)> = self
            .runs_of(card)
            .enters
            .values()
            .filter_map(|e| match e {
                Enters::WithCountersOver {
                    counter,
                    over,
                    greatest_power,
                } => Some((
                    counter.clone(),
                    self.count_entering(
                        &chars,
                        &statics,
                        token,
                        chosen.as_ref(),
                        over,
                        *greatest_power,
                    ),
                )),
                _ => None,
            })
            .collect();
        let controlled_by = chars.controller;
        let id = if token {
            self.battlefield.create_token(chars, statics)
        } else {
            self.battlefield.enter(chars, statics)
        };
        self.permanents.insert(
            id,
            Permanent {
                card,
                tapped,
                since: self.turn,
                controlled_by,
                entered: self.turn,
                damage: 0,
                deathtouched: false,
                saddled: false,
                face_down: false,
                protector: protector.map(|(p, _)| p),
                named,
            },
        );
        // CR 702.190b, 506.3c: attacking the player the returned creature
        // attacked, unless they have left the game; CR 506.3a: a
        // noncreature permanent enters, never attacking
        // (`enter_attacking`).
        if let Some(q) = sneaked {
            if !self.player(q).has_left() {
                self.enter_attacking(id, controller, q);
            }
        }
        // CR 614.1c, 122.6: with its counters as it enters, before what
        // waits for it to enter looks.
        let entering_x = self.entering_x.take().filter(|(c, _)| *c == card);
        // CR 702.185a, 603.7a: warp's delayed trigger, its controller the
        // one the spell enters under (CR 603.7d), for this object alone
        // (CR 400.7). Another card entering first leaves it waiting.
        if self.entering_warped == Some(card) {
            self.entering_warped = None;
            self.delayed.push_back(Delayed {
                source: card,
                controller,
                waits: Waits::Step {
                    step: TurnStep::End,
                    created: self.turn,
                    next: true,
                },
                program: Program {
                    targets: Vec::new(),
                    effects: vec![Effect::ExileWarped],
                },
                objects: OrdMap::new(),
                found: OrdMap::new(),
                exiled: OrdMap::new(),
                object: Some(id),
                fired: false,
            });
        }
        // CR 107.3j: entering as a copy, its X abilities are the copied
        // ones', which define no X, so it is 0 whatever its spell's was.
        let copy = self.cards[card.0 as usize].copy.is_some();
        let entering_x = entering_x.map(|(c, x)| (c, if copy { Some(0) } else { x }));
        // Leaving the battlefield takes it out again (`leave_battlefield`).
        if let Some((_, x)) = entering_x {
            self.spell_x.insert(card, x);
            // CR 601.2h: what was spent on the spell it was, entering as
            // a copy too, since that is no copiable value (CR 707.2). A
            // permanent spell is on the stack until it enters, and was
            // put there by `push_spell`, which recorded it.
            let spent = *self
                .mana_spent
                .get(&card)
                .expect("a permanent spell was put on the stack, which records its mana");
            self.spell_mana.insert(card, spent);
        }
        let mut no_x = false;
        let counters: Vec<(Counter, u32)> = self
            .runs_of(card)
            .enters
            .values()
            .filter_map(|e| match e {
                Enters::WithCounters(c, n) => Some((c.clone(), *n)),
                Enters::WithCountersIf { counter, n, cond } => {
                    let holds = match cond {
                        EntersIf::Kicked => self.kicked.contains(&card),
                        EntersIf::ThisTurn(t) => self.happened_this_turn(t, controller, Some(id)),
                    };
                    holds.then(|| (counter.clone(), *n))
                }
                Enters::WithCountersX(c) => match entering_x {
                    Some((_, Some(x))) => Some((c.clone(), x)),
                    Some((_, None)) => {
                        no_x = true;
                        None
                    }
                    // zero: no spell became it, and its X off the stack is 0 (CR 107.3g).
                    None => Some((c.clone(), 0)),
                },
                Enters::WithCountersSpent { counter, colors } => {
                    let n = match self.spell_mana.get(&card) {
                        Some(was) if *colors => was.mana.colors(),
                        Some(was) => was.mana.total(),
                        // zero: no spell became it, so no mana was spent to cast it (CR 601.2h).
                        None => 0,
                    };
                    Some((counter.clone(), n))
                }
                Enters::WithCountersPerCard {
                    counter,
                    named,
                    filter,
                } => {
                    let yard = &self.players[controller.0 as usize].graveyard;
                    // A hidden card there may be one it counts: the game
                    // refuses, and no counters are put on it.
                    if self.unread(
                        yard.iter().copied(),
                        self.face_name(card).unwrap_or("a permanent"),
                        "EntersWithCounters for each card in a graveyard",
                    ) {
                        return None;
                    }
                    // A card whose type line the engine couldn't read, or
                    // with an ability it can't, which may define what it is
                    // there (CR 604.3: changeling), may be one it counts.
                    let mut known = Vec::new();
                    for c in yard {
                        match self.known(*c) {
                            Some(k) if k.runs.is_ok() => match &k.printed {
                                Some(ch) => known.push((&k.text.name, ch)),
                                None => return self.unreadable_in_graveyard(card),
                            },
                            _ => return self.unreadable_in_graveyard(card),
                        }
                    }
                    let n = known
                        .into_iter()
                        .filter(|(name, ch)| {
                            named.as_ref().is_none_or(|n| *name == n) && filter.matches(ch)
                        })
                        .count() as u32;
                    Some((counter.clone(), n))
                }
                _ => None,
            })
            .chain(over)
            .chain(extra)
            // CR 715.3a: "This Saga enters with a lore counter on it."
            .chain(saga.then(|| (Counter::lore(), 1)))
            .chain(protector.map(|(_, defense)| (Counter::named("defense"), defense)))
            .chain(loyalty.map(|n| (Counter::loyalty(), n)))
            .collect();
        if no_x {
            self.halted.get_or_insert(Rejected::Refused {
                card: self.face_name(card).unwrap_or("a permanent").to_string(),
                refusal: Unrunnable::new(
                    "EntersWithCounters X of a spell with no X",
                    "enters with X counters from a spell cast a way the game announces no X \
                     for (without paying its mana cost, CR 107.3b, or for an alternative \
                     cost), whose X it doesn't record (CR 107.3m)",
                ),
            });
        }
        if let Some(to) = to {
            self.battlefield.attach(id, to);
        }
        if let Some(o) = self.battlefield.objects.get_mut(&id) {
            o.chosen_type = chosen;
            o.chosen_color = color;
        }
        // Once it is what it entered as, the type it was chosen to be
        // and what it is attached to, which an ability waiting for
        // counters put on it reads.
        self.put_counters_entering(id, counters);
        if self
            .runs_of(card)
            .enters
            .values()
            .any(|e| *e == Enters::Prepared)
        {
            self.prepare(id);
        }
        match self.entering.as_mut() {
            Some(batch) => batch.push(id),
            None => self.trigger_on(Event::Entered(id)),
        }
    }

    /// How many copies of a prepare spell named `name` the game has made
    /// in exile (CR 723.3c), cast or not.
    pub fn prepare_copies_made(&self, name: &str) -> usize {
        self.cards
            .iter()
            .filter(|e| e.made == Made::CardCopy)
            .filter(|e| e.face.up().is_some_and(|k| k.text.name == name))
            .count()
    }

    /// `id` becomes prepared (CR 723.3a): its controller creates a copy
    /// of it in exile with only its prepare spell's characteristics,
    /// which they own and may cast (CR 723.3c, 112.2a). A permanent with
    /// no prepare spell, or prepared already, doesn't (CR 723.3a).
    pub(super) fn prepare(&mut self, id: ObjectId) {
        if self.prepared.values().any(|o| *o == id) {
            return;
        }
        let perm = self
            .permanents
            .get(&id)
            .expect("a permanent being prepared");
        let card = perm.card;
        // CR 708.2: a face-down permanent has no prepare spell.
        if perm.face_down {
            return;
        }
        let entry = &self.cards[card.0 as usize];
        let refuse = |why: &str| Rejected::Refused {
            card: self.face_name(card).unwrap_or("a permanent").to_string(),
            refusal: Unrunnable::new(why.to_string(), format!("the game can't prepare {why} yet")),
        };
        let two = match (&entry.face, entry.made, entry.copy) {
            (Face::Two(two, _), _, None) if two.layout == TwoFaced::Prepare => two,
            // A card's own faces are all it is: one with none is no
            // preparation card.
            (_, Made::Card, None) => return,
            // Values a copy effect gave it, or a token, may carry a
            // prepare spell (CR 723.2b), which the engine's copiable
            // values don't keep.
            _ => {
                self.halted = Some(refuse("a copy that may have a prepare spell"));
                return;
            }
        };
        // A copy of a card resolving as a permanent spell would enter as
        // one, which no object here does.
        let spell = two.back.printed.as_ref();
        if !spell.is_some_and(|ch| ch.is(CardType::Instant) || ch.is(CardType::Sorcery)) {
            self.halted = Some(refuse("a prepare spell that isn't an instant or sorcery"));
            return;
        }
        let face = Face::One(Arc::clone(&two.back));
        let controller = self.characteristics()[&id].controller;
        self.cards.push_back(CardEntry {
            owner: controller,
            commander: false,
            made: Made::CardCopy,
            face,
            copy: None,
        });
        let copy = CardId(self.cards.len() as u32 - 1);
        self.put_in_exile(copy);
        self.prepared.insert(copy, id);
    }

    /// A permanent entering with counters for each card in a graveyard of
    /// some kind, where a card there may be of it or not: refused, and no
    /// counters put on it.
    pub(super) fn unreadable_in_graveyard<T>(&self, card: CardId) -> Option<T> {
        self.unknowable
            .borrow_mut()
            .get_or_insert_with(|| Rejected::Refused {
                card: self.face_name(card).unwrap_or("a permanent").to_string(),
                refusal: Unrunnable::new(
                    "EntersWithCounters for each card in a graveyard",
                    "counts the cards in a graveyard by what they are, and one of them has an \
                     ability or a type line the engine can't read",
                ),
            });
        None
    }

    /// The loyalty counters a planeswalker enters with, its printed
    /// loyalty (CR 306.5b), or `None` for any other permanent. One printed
    /// "X", or a token copy whose text carries none, is refused by name.
    pub(super) fn printed_loyalty(
        &self,
        card: CardId,
        chars: &Chars,
    ) -> Result<Option<u32>, Unrunnable> {
        if !chars.is(CardType::Planeswalker) {
            return Ok(None);
        }
        self.known(card)
            .and_then(|k| k.text.loyalty)
            .map(Some)
            .ok_or_else(|| {
                Unrunnable::new("Planeswalker", "a planeswalker with no printed loyalty")
            })
    }

    /// A battle's protector and the defense counters it enters with, or
    /// `None` for any other permanent. A Siege's controller chooses its
    /// protector among their opponents (CR 310.12a); with one opponent
    /// that is no choice, and with several the engine has no decision for
    /// it yet. It enters with its printed defense in defense counters (CR
    /// 310.4b).
    pub(super) fn protector(
        &self,
        card: CardId,
        chars: &Chars,
    ) -> Result<Option<(PlayerId, u32)>, Unrunnable> {
        if !chars.is(CardType::Battle) {
            return Ok(None);
        }
        if !is_siege(chars) {
            return Err(Unrunnable::new(
                "Battle",
                "a battle that isn't a Siege chooses its protector",
            ));
        }
        let defense = self
            .card(card)
            .and_then(|t| t.defense)
            .ok_or_else(|| Unrunnable::new("Battle", "a battle with no printed defense"))?;
        let opponents: Vec<PlayerId> = (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| *q != chars.controller && !self.player(*q).left)
            .collect();
        match opponents.as_slice() {
            [q] => Ok(Some((*q, defense))),
            _ => Err(Unrunnable::new(
                "Siege",
                "a Siege's protector is chosen among several opponents, or none",
            )),
        }
    }

    /// CR 508.4: put onto the battlefield attacking `q`, it is attacking
    /// but never attacked, so nothing waiting for attackers declared
    /// sees it. It isn't attacking outside combat, nor when it is a
    /// noncreature or its controller isn't the attacking player (CR
    /// 506.3a–b); entering after blockers are declared, it is unblocked
    /// (CR 506.3d).
    pub(super) fn enter_attacking(&mut self, id: ObjectId, controller: PlayerId, q: PlayerId) {
        let creature = self
            .characteristics()
            .get(&id)
            .is_some_and(|c| c.is(CardType::Creature));
        if controller != self.active || !creature {
            return;
        }
        if let Some(combat) = self.combat.as_mut() {
            combat.attackers.insert(id, q);
            self.battlefield.attacking.insert(id);
        }
    }

    /// CR 603.6a: the permanents one instruction put onto the battlefield
    /// all entered at once, so each one's enters triggers see the others.
    pub(super) fn entered(&mut self) {
        for CountersEntered {
            object,
            by,
            counters,
        } in std::mem::take(&mut self.entering_counters)
        {
            if self.permanents.contains_key(&object) {
                self.trigger_on(Event::CountersPut {
                    object,
                    by,
                    counters,
                });
            }
        }
        for id in self.entering.take().unwrap_or_default() {
            if self.permanents.contains_key(&id) {
                self.trigger_on(Event::Entered(id));
            }
        }
    }

    /// A face-down spell becomes a face-down permanent: a 2/2 with no
    /// abilities, so nothing of its own applies as it enters (CR 708.3),
    /// what waits for a creature to enter triggering.
    pub(super) fn arrive_face_down(&mut self, card: CardId, controller: PlayerId) {
        // CR 708.3: its own statics have no effect, but another
        // permanent's replacement sees the 2/2 creature it is (CR 708.2a).
        let tapped = self.tapped_by_others(&face_down_chars(controller), &[], false);
        let id = self
            .battlefield
            .enter(face_down_chars(controller), Vec::new());
        // CR 708.4, 702.37c: cast face down, it was a spell all the same.
        let spent = *self
            .mana_spent
            .get(&card)
            .expect("a face-down spell was put on the stack by `push_spell`");
        self.spell_mana.insert(card, spent);
        self.permanents.insert(
            id,
            Permanent {
                card,
                tapped,
                since: self.turn,
                controlled_by: controller,
                entered: self.turn,
                damage: 0,
                deathtouched: false,
                saddled: false,
                face_down: true,
                protector: None,
                named: None,
            },
        );
        self.trigger_on(Event::Entered(id));
    }

    /// A face-down permanent turns face up: its card's characteristics and
    /// abilities, the same object, and abilities relating to it entering
    /// neither trigger nor apply (CR 708.8, 702.37e). What waits for it to
    /// be turned face up triggers.
    pub(super) fn turn_face_up(&mut self, id: ObjectId) {
        let Some(perm) = self.permanents.get_mut(&id) else {
            return;
        };
        perm.face_down = false;
        let card = perm.card;
        let controller = self.battlefield.objects[&id].printed.controller;
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let statics = runs.lowered.statics.clone();
        self.battlefield.turn_over(id, chars, statics);
        self.trigger_on(Event::TurnedFaceUp(id));
    }

    /// A permanent transforms, turned over to its other face, the same
    /// object with a new timestamp (CR 701.27a, 712.15, 613.7g); one that
    /// isn't a transforming double-faced card, or would transform into
    /// an instant or sorcery face, doesn't (CR 701.27d–e). What waits for
    /// it to transform triggers (CR 701.27f).
    pub(super) fn transform(&mut self, id: ObjectId) {
        let card = self.permanents[&id].card;
        let Some(two) = self
            .two_faces(card)
            .filter(|t| t.layout == TwoFaced::Transforming)
        else {
            return;
        };
        let to = match self.side_up(card) {
            Side::Front => Side::Back,
            Side::Back => Side::Front,
        };
        let face = &two.face(to).text.type_line;
        if type_words(face).any(|w| w == "Instant" || w == "Sorcery") {
            return;
        }
        // A face the engine can't run (`Face::of`) would be up with
        // nothing of it run.
        if let Err(why) = &two.face(to).runs {
            self.halted.get_or_insert(Rejected::Refused {
                card: two.front.text.name.clone(),
                refusal: Unrunnable::new(
                    format!("its back face: {}", why.node),
                    format!("it transforms into a face the engine can't run: {why}"),
                ),
            });
            return;
        }
        self.turn_up(card, to);
        let controller = self.battlefield.objects[&id].printed.controller;
        let runs = self.runs_of(card);
        let mut chars = runs.lowered.chars.clone();
        chars.controller = controller;
        let statics = runs.lowered.statics.clone();
        self.battlefield.turn_over(id, chars, statics);
        self.transformed += 1;
        self.trigger_on(Event::Transformed(id));
    }

    /// Exactly `count` distinct cards of `p`'s hand.
    pub(super) fn chosen_from_hand(&self, p: PlayerId, count: usize, cards: &[CardId]) -> bool {
        let hand = &self.player(p).hand;
        let distinct: BTreeSet<CardId> = cards.iter().copied().collect();
        distinct.len() == count && cards.len() == count && cards.iter().all(|c| hand.contains(c))
    }

    /// A discarded card goes to a public zone, the graveyard (CR 400.2),
    /// so it is one whose name is known.
    pub(super) fn can_discard(&self, p: PlayerId, count: usize, cards: &[CardId]) -> bool {
        self.chosen_from_hand(p, count, cards) && cards.iter().all(|c| self.known(*c).is_some())
    }

    /// CR 701.9a: from the hand to the graveyard, but a card with
    /// madness to exile instead, its trigger waiting (CR 702.35a).
    pub(super) fn discard(&mut self, p: PlayerId, cards: &[CardId]) {
        self.discard_as(p, cards, false)
    }

    /// CR 701.9a: each card discarded is an event of its own (CR 603.2c);
    /// a cycling cost's discard is one that "cycles" also names (CR
    /// 702.29a, 702.29d).
    pub(super) fn discard_as(&mut self, p: PlayerId, cards: &[CardId], cycled: bool) {
        let player = &mut self.players[p.0 as usize];
        player.hand.keep(|c| !cards.contains(c));
        for c in cards {
            // A card the engine refuses may still have madness, which
            // would replace this discard.
            if let Some(k) = self.known(*c) {
                if let (Err(why), true) = (&k.runs, says_madness(&k.text.rules_text())) {
                    self.halted = Some(Rejected::Refused {
                        card: k.text.name.clone(),
                        refusal: why.clone(),
                    });
                    return;
                }
            }
            match self.madness_trigger(*c) {
                Some(n) => {
                    self.put_in_exile(*c);
                    self.madness.insert(*c);
                    let t = Pending {
                        source: *c,
                        object: None,
                        ability: TriggerOf::Printed(Printed::Face(Side::Front), n),
                        controller: p,
                        triggering: None,
                        amount: None,
                        player: None,
                        ordered: false,
                        exiled: None,
                    };
                    if self.keeps_once_each_turn(&t) {
                        self.pending.push_back(t);
                    }
                }
                None => {
                    self.put_into_graveyard(p, *c, Left::Elsewhere);
                    let stamp = *self
                        .graveyard_stamps
                        .get(c)
                        .expect("every card in a graveyard has a timestamp");
                    self.discarded_to_graveyard.insert(*c, stamp);
                }
            }
            self.trigger_on(Event::Discarded {
                player: p,
                card: *c,
                cycled,
            });
        }
    }

    /// The index of a card's madness trigger, if it has madness.
    pub(super) fn madness_trigger(&self, c: CardId) -> Option<u16> {
        let runs = self.known(c)?.runs.as_ref().ok()?;
        runs.triggered
            .iter()
            .find(|(_, t)| t.event == TriggerEvent::ExiledByMadness)
            .map(|(n, _)| *n)
    }

    /// CR 121.1, 121.4: a card drawn, which what waits for it triggers
    /// on; from an empty library, none is.
    pub(super) fn draw(&mut self, p: PlayerId) {
        let player = &mut self.players[p.0 as usize];
        match player.library.pop_front() {
            Some(c) => {
                player.hand.push_back(c);
                player.drawn.push_back(c);
                self.trigger_on(Event::Drew(p));
            }
            None => player.drew_from_empty = true,
        }
    }

    pub(super) fn in_game(&self) -> usize {
        self.players.iter().filter(|p| !p.left).count()
    }

    /// The next player after `p` in turn order who is still in the game.
    pub(super) fn next_in_game(&self, p: PlayerId) -> PlayerId {
        next_in_game(&self.players, p)
    }

    pub(super) fn begin_turn(&mut self, p: PlayerId) {
        self.turn += 1;
        self.battlefield.active = Some(p);
        self.bottomed = 0;
        self.left_this_turn.clear();
        self.died_this_turn.clear();
        self.arrived_this_turn.clear();
        self.counters_this_turn.clear();
        self.attacked_this_turn = OrdSet::new();
        self.cast_this_turn.clear();
        self.warped_this_turn = false;
        self.unstunned.clear();
        self.returned = 0;
        self.transformed = 0;
        self.milled.clear();
        self.shuffled = 0;
        self.created = 0;
        self.loyalty_put = OrdMap::new();
        self.discarded = 0;
        self.discarded_to_graveyard = OrdMap::new();
        self.used = OrdSet::new();
        self.triggered_once = OrdSet::new();
        self.resolved_this_turn = OrdMap::new();
        self.loyal = OrdSet::new();
        self.active = p;
        let player = &mut self.players[p.0 as usize];
        player.last_turn = player.turn_began;
        player.turn_began = Some(self.turn);
        for player in &mut self.players {
            player.lands_played = 0;
            player.lost_life = false;
            player.gained_life = 0;
            player.card_left_graveyard = false;
            player.drawn = Vector::new();
        }
        self.turns.begin_turn();
        if let Some(first) = self.next_step() {
            self.run_from(first);
        }
    }

    /// The turn's next step, past those left out as each would begin;
    /// `None` once the turn's are done.
    fn next_step(&mut self) -> Option<Step> {
        // Nothing changes while the plan is walked, so why each kind of
        // step would be left out is read once.
        let left_out: Vec<(Step, plan::LeftOut)> = STEPS
            .iter()
            .filter_map(|s| self.left_out(*s).map(|why| (*s, why)))
            .collect();
        let active = self.active;
        let why = |s: Step| left_out.iter().find(|(t, _)| *t == s).map(|(_, w)| *w);
        loop {
            match self.turns.next_step(active, why) {
                Ok(next) => return next,
                Err(s) => {
                    self.halted.get_or_insert(Rejected::Refused {
                        card: format!("a skip of {s:?}"),
                        refusal: Unrunnable::new(
                            "two skips of one step",
                            "two skip effects apply to the same step, and which one applies is its \
                             player's choice (CR 616.1e)",
                        ),
                    });
                }
            }
        }
    }

    /// Why `s` is left out as it would begin, if it is: CR 103.8a, in a
    /// two-player game the starting player skips their first draw step (in
    /// other multiplayer games no one does, CR 103.8c); CR 614.10, a skip
    /// a permanent of the active player's says; the combat steps
    /// `skips` leaves out by rule.
    fn left_out(&self, s: Step) -> Option<plan::LeftOut> {
        if s == Step::Draw && self.turn == 1 && self.players.len() == 2 {
            return Some(plan::LeftOut::ByRule);
        }
        if s == Step::Draw && self.you_have(self.active, ForYou::SkipDrawStep) {
            return Some(plan::LeftOut::BySkip);
        }
        self.skips(s).then_some(plan::LeftOut::ByRule)
    }

    /// Begin `step` and run the turn-based actions and the steps no one
    /// gets priority in, until a player has to decide.
    pub(super) fn run_from(&mut self, mut step: Step) {
        loop {
            self.step = step;
            match step {
                // CR 502.3, and no one gets priority (CR 502.4). Phasing and
                // day/night (CR 502.1–502.2) aren't modelled.
                Step::Untap => {
                    let active = self.active;
                    let chars = self.characteristics();
                    // CR 701.43a–b: the exerting ends in this untap step.
                    let exerted: BTreeSet<ObjectId> = self
                        .exerted
                        .iter()
                        .filter(|(_, by)| *by == active)
                        .map(|(o, _)| *o)
                        .collect();
                    self.exerted.keep(|(_, by)| *by != active);
                    // Tangle's "doesn't untap during its controller's next
                    // untap step": whoever controls it now, the effect
                    // ending with this step (Spore Cloud's rulings).
                    let skipped: BTreeSet<ObjectId> = self
                        .untap_skipped
                        .iter()
                        .copied()
                        .filter(|o| chars.get(o).is_some_and(|c| c.controller == active))
                        .collect();
                    self.untap_skipped.retain(|o| !skipped.contains(o));
                    for (id, c) in chars {
                        if c.controller == active
                            && !self.stays_tapped(id, &c)
                            && !exerted.contains(&id)
                            && !skipped.contains(&id)
                        {
                            self.untap(id);
                        }
                    }
                }
                Step::Draw => {
                    // CR 504.1, then what waits for the step triggers (CR
                    // 504.2).
                    self.draw(self.active);
                    self.trigger_on(Event::Begins(TurnStep::Draw));
                    return self.give_priority(self.active, 0);
                }
                // CR 503.1a, 513.1a.
                Step::Upkeep | Step::End => {
                    let s = if step == Step::Upkeep {
                        TurnStep::Upkeep
                    } else {
                        TurnStep::End
                    };
                    self.trigger_on(Event::Begins(s));
                    return self.give_priority(self.active, 0);
                }
                // CR 508.1: declaring no attackers is no choice when no
                // creature can attack.
                Step::DeclareAttackers => {
                    let p = self.active;
                    if self.can_attack(p).is_empty() {
                        self.combat = Some(Combat::default());
                        return self.give_priority(p, 0);
                    }
                    self.waiting = Waiting::Attackers { player: p };
                    return;
                }
                Step::DeclareBlockers => {
                    let attacked: BTreeSet<PlayerId> = self
                        .combat
                        .as_ref()
                        .map(|c| c.attackers.values().copied().collect())
                        .unwrap_or_default();
                    let n = self.players.len();
                    let rest = (1..n)
                        .map(|k| PlayerId(((self.active.0 as usize + k) % n) as u8))
                        .filter(|q| attacked.contains(q))
                        .collect();
                    return self.declare_blockers(rest);
                }
                Step::FirstStrikeDamage => return self.combat_damage(true),
                Step::CombatDamage => return self.combat_damage(false),
                Step::Cleanup => {
                    let player = self.player(self.active);
                    let count = player.hand.len().saturating_sub(HAND_SIZE);
                    if count > 0 && !player.left {
                        self.waiting = Waiting::Discard {
                            player: self.active,
                            count,
                            random: false,
                            then: None,
                        };
                        return;
                    }
                    // CR 514.2.
                    let ended = std::mem::take(&mut self.until_end_of_turn);
                    self.quoted_on.clear();
                    self.extra_lands_this_turn.clear();
                    // "Until the end of your next turn": through a turn
                    // of theirs after the one it was given in. "This
                    // turn": through this one (CR 514.2).
                    let (active, turn) = (self.active, self.turn);
                    self.may_play = self
                        .may_play
                        .iter()
                        .filter(|(_, m)| {
                            m.until != lower::ExiledFor::ThisTurn
                                && !(m.until == lower::ExiledFor::EndOfYourNextTurn
                                    && m.player == active
                                    && m.given < turn)
                        })
                        .map(|(c, v)| (*c, *v))
                        .collect();
                    self.battlefield.end(&ended);
                    // CR 702.171b.
                    let saddled: Vec<ObjectId> = self
                        .permanents
                        .iter()
                        .filter(|(_, p)| p.saddled)
                        .map(|(o, _)| *o)
                        .collect();
                    for o in saddled {
                        if let Some(perm) = self.permanents.get_mut(&o) {
                            perm.saddled = false;
                        }
                    }
                    self.damage_multipliers.clear();
                    self.unpreventable = false;
                    self.no_life_gain = false;
                    self.cant_cast.clear();
                    self.shields.clear();
                    self.next_shields.clear();
                    self.exile_if_dies.clear();
                    self.combat_damage_prevented = false;
                    self.exile_if_creature_dies.clear();
                    self.cant_be_blocked.clear();
                    self.cant_block.clear();
                    let ids: Vec<ObjectId> = self.permanents.keys().copied().collect();
                    for id in ids {
                        if let Some(perm) = self.permanents.get_mut(&id) {
                            perm.damage = 0;
                            perm.deathtouched = false;
                        }
                    }
                    // CR 514.3a: no one gets priority unless state-based
                    // actions were performed or abilities triggered
                    // (madness's, of a card discarded to hand size).
                    if self.state_based_actions() != Checked::Nothing
                        || !self.pending.is_empty()
                        || self.speed_pending.is_some()
                    {
                        return self.give_priority(self.active, 0);
                    }
                }
                // CR 507.1: what waits for the beginning of combat.
                Step::BeginningOfCombat => {
                    self.trigger_on(Event::Begins(TurnStep::BeginningOfCombat));
                    return self.give_priority(self.active, 0);
                }
                // CR 505.1a: the turn's first main phase, its only
                // precombat one.
                Step::PrecombatMain => {
                    // CR 505.4, 715.3c: a lore counter on each Saga the
                    // active player controls with a chapter ability, a
                    // turn-based action.
                    let now = self.characteristics();
                    let sagas: Vec<ObjectId> = now
                        .iter()
                        .filter(|(id, c)| {
                            c.controller == self.active && !self.chapters_of(**id, c).is_empty()
                        })
                        .map(|(id, _)| *id)
                        .collect();
                    for id in sagas {
                        self.put_counters(self.active, id, Counter::lore(), 1);
                    }
                    self.trigger_on(Event::Begins(TurnStep::FirstMain));
                    return self.give_priority(self.active, 0);
                }
                // CR 505.1a: every main phase after the first is a
                // postcombat one; CR 505.1b: "second main phase" counts
                // them.
                Step::PostcombatMain => {
                    self.trigger_on(Event::Begins(TurnStep::PostcombatMain));
                    if self.turns.mains() == 2 {
                        self.trigger_on(Event::Begins(TurnStep::SecondMain));
                    }
                    return self.give_priority(self.active, 0);
                }
                _ => return self.give_priority(self.active, 0),
            }
            match self.after(step) {
                Some(next) => step = next,
                None => return,
            }
        }
    }

    /// End the step with priority: all players passed with the stack empty.
    pub(super) fn end_step(&mut self) {
        // A cleanup step with priority in it is followed by another
        // (CR 514.3a).
        let next = match self.step {
            Step::Cleanup => {
                self.empty_pools(Step::Cleanup);
                Some(Step::Cleanup)
            }
            step => self.after(step),
        };
        if let Some(next) = next {
            self.run_from(next);
        }
    }

    /// Empty the pools as `step` ends (CR 500.5) and say which step is
    /// next, beginning the next turn after cleanup and returning `None`.
    pub(super) fn after(&mut self, step: Step) -> Option<Step> {
        self.empty_pools(step);
        // CR 511.3.
        if step == Step::EndOfCombat {
            self.combat = None;
            self.battlefield.attacking.clear();
            self.battlefield.blocking.clear();
        }
        match self.next_step() {
            Some(next) => Some(next),
            None => {
                let players = &self.players;
                let next = self
                    .turns
                    .next_turn(|p| next_in_game(players, p), |p| players[p.0 as usize].left);
                self.begin_turn(next);
                None
            }
        }
    }

    /// CR 508.8: with no attackers, the declare blockers and combat damage
    /// steps are skipped; CR 510.4: the first-strike damage step happens
    /// only for a creature with first or double strike in combat; CR
    /// 614.10: a draw step a permanent of the active player's skips.
    pub(super) fn skips(&self, s: Step) -> bool {
        let fighting: Vec<ObjectId> = self
            .combat
            .as_ref()
            .map(|c| {
                c.attackers
                    .keys()
                    .chain(c.blockers.keys())
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        let live: Vec<&ObjectId> = fighting
            .iter()
            .filter(|id| self.permanents.contains_key(*id))
            .collect();
        match s {
            Step::DeclareBlockers | Step::CombatDamage => fighting.is_empty(),
            Step::FirstStrikeDamage => {
                let chars = self.characteristics();
                !live.iter().any(|id| {
                    chars[*id].has(Keyword::FirstStrike) || chars[*id].has(Keyword::DoubleStrike)
                })
            }
            // CR 614.10: decided as the step would begin, so a permanent
            // gone in the upkeep skips nothing.
            Step::Draw => self.you_have(self.active, ForYou::SkipDrawStep),
            _ => false,
        }
    }

    /// CR 500.5: as `ending` ends, effects lasting until then expire, then
    /// each pool empties of all but what an effect still keeps, what
    /// `Player::spend` left of it.
    pub(super) fn empty_pools(&mut self, ending: Step) {
        for p in &mut self.players {
            // CR 500.5a: "until end of combat" ends with the combat phase.
            if ending == Step::EndOfCombat {
                p.kept_mana = ManaPool::default();
            }
            p.kept_mana = p.kept_mana.common(&p.pool);
            p.pool = p.kept_mana;
            p.held.clear();
        }
    }

    /// Give `p` priority, after state-based actions (CR 704.3). If they have
    /// left, the next player in turn order gets it (CR 800.4a, 800.4j).
    pub(super) fn give_priority(&mut self, p: PlayerId, passes: usize) {
        match self.state_based_actions() {
            Checked::GameOver => return,
            Checked::Commander(card) => {
                self.waiting = Waiting::ReturnCommander {
                    owner: self.owner(card),
                    card,
                    then: p,
                    passes,
                };
                return;
            }
            Checked::Legend(player, among) => {
                self.waiting = Waiting::LegendRule {
                    player,
                    among,
                    then: p,
                    passes,
                };
                return;
            }
            Checked::Nothing | Checked::Performed => {}
        }
        // CR 603.3: then triggered abilities go on the stack, and with one
        // put there the passes start again.
        let passes = match self.put_triggers(p) {
            Put::Waiting => return,
            Put::Some => 0,
            Put::Nothing => passes,
        };
        let p = if self.player(p).left {
            self.next_in_game(p)
        } else {
            p
        };
        self.waiting = Waiting::Priority { player: p, passes };
    }

    /// CR 702.131b: a player controlling a permanent with ascend and ten
    /// or more permanents gets the city's blessing. Checked whenever
    /// state-based actions are, so before any player has priority (CR
    /// 117.5): ten held only partway through one resolution, and gone
    /// before it ends, is missed. No game is known to need it.
    pub(super) fn ascend(&mut self) {
        let now = self.characteristics();
        for q in 0..self.players.len() {
            let q = PlayerId(q as u8);
            if self.player(q).citys_blessing {
                continue;
            }
            let theirs: Vec<(&ObjectId, &Chars)> =
                now.iter().filter(|(_, c)| c.controller == q).collect();
            // Read from the permanent as it is now: one face down, or
            // that lost its abilities, has no ascend (CR 708.2, 613.1f).
            let ascends = theirs.iter().any(|(id, c)| {
                self.permanents
                    .get(*id)
                    .and_then(|perm| self.known(perm.card))
                    .and_then(|k| k.runs.as_ref().ok())
                    .and_then(|r| r.ascend)
                    .is_some_and(|n| c.abilities.contains(&Ability::Unread(n)))
            });
            if ascends && theirs.len() >= 10 {
                self.players[q.0 as usize].citys_blessing = true;
            }
        }
    }

    /// CR 704.5aa, 702.179a: a player with no speed controlling a
    /// permanent with start your engines! gets speed 1. Read from the
    /// permanent as it is now, as ascend is. Whether any player's changed.
    fn start_engines(&mut self) -> bool {
        let now = self.characteristics();
        let starting: Vec<PlayerId> = (0..self.players.len())
            .map(|q| PlayerId(q as u8))
            .filter(|q| {
                self.player(*q).speed.is_none()
                    && now.iter().any(|(id, c)| {
                        c.controller == *q
                            && self
                                .permanents
                                .get(id)
                                .and_then(|perm| self.known(perm.card))
                                .and_then(|k| k.runs.as_ref().ok())
                                .and_then(|r| r.start_your_engines)
                                .is_some_and(|n| c.abilities.contains(&Ability::Unread(n)))
                    })
            })
            .collect();
        for q in &starting {
            self.players[q.0 as usize].speed = Some(1);
        }
        !starting.is_empty()
    }

    /// A player's speed (CR 702.179b), `None` while they have none.
    pub fn speed(&self, p: PlayerId) -> Option<u8> {
        self.player(p).speed
    }

    /// Whether `p` has the city's blessing (CR 702.131c).
    pub fn citys_blessing(&self, p: PlayerId) -> bool {
        self.player(p).citys_blessing
    }

    /// Perform state-based actions until none apply (CR 704.3). A player
    /// who loses leaves the game, and the game ends when one player or none
    /// is left. A commander's owner choosing where it goes stops the check
    /// with a decision (CR 903.9a).
    /// A permanent whose controller the layers now give differs from the
    /// last check's came under that control now: sick again (CR 302.6)
    /// and out of combat (CR 506.4), however the control changed.
    fn control_changed(&mut self, now: &BTreeMap<ObjectId, Chars>) {
        let changed: Vec<(ObjectId, PlayerId)> = self
            .permanents
            .iter()
            .filter_map(|(id, perm)| {
                let c = now.get(id)?.controller;
                (c != perm.controlled_by).then_some((*id, c))
            })
            .collect();
        for (id, c) in changed {
            let turn = self.turn;
            let perm = self.permanents.get_mut(&id).expect("listed above");
            perm.controlled_by = c;
            perm.since = turn;
            self.remove_from_combat(id);
            // "For as long as you control ~" has ended (CR 611.2b), and
            // Lightning, Security Sergeant's ruling: it doesn't begin
            // again if control comes back.
            self.may_play = self
                .may_play
                .iter()
                .filter(|(_, m)| m.source != Some(id))
                .map(|(c, m)| (*c, *m))
                .collect();
        }
    }

    pub(super) fn state_based_actions(&mut self) -> Checked {
        let mut checked = Checked::Nothing;
        // CR 310.12b: a Siege's last defense counter removed triggers its
        // "exile it, then you may cast it transformed", and it stays on
        // the battlefield until that leaves the stack (CR 704.5v). The
        // engine can't cast a card transformed yet.
        let now = self.characteristics();
        self.control_changed(&now);
        if let Some(id) = self.permanents.keys().find(|id| {
            now.get(*id)
                .is_some_and(|c| c.is(CardType::Battle) && is_siege(c))
                && self.counters_on(**id, &Counter::named("defense")) == 0
        }) {
            let card = self.permanents[id].card;
            self.halted = Some(Rejected::Refused {
                card: self.face_name(card).unwrap_or("a Siege").to_string(),
                refusal: Unrunnable::new(
                    "Siege",
                    "its last defense counter removed, it is exiled and cast transformed",
                ),
            });
            return checked;
        }
        self.ascend();
        loop {
            // CR 704.5d, 111.7: a token in a zone other than the
            // battlefield ceases to exist; CR 704.5e: a copy of a card,
            // but a prepared permanent's copy in exile (CR 723.3c).
            let cards = self.cards.clone();
            let prepared = self.prepared.clone();
            let gone = |c: &CardId| match cards[c.0 as usize].made {
                Made::Card => false,
                Made::Token => true,
                Made::CardCopy => !prepared.contains_key(c),
            };
            let elsewhere = self.players.iter().any(|p| {
                p.hand
                    .iter()
                    .chain(&p.graveyard)
                    .chain(&p.library)
                    .any(gone)
            }) || self.exile.iter().any(gone);
            if elsewhere {
                for p in &mut self.players {
                    p.hand.keep(|c| !gone(c));
                    let _ = p
                        .graveyard
                        .take(gone)
                        .unannounced("a token or a copy of a card, which is no card");
                    p.library.keep(|c| !gone(c));
                }
                self.exile.keep(|c| !gone(c));
                checked = Checked::Performed;
            }
            let losers: Vec<PlayerId> = (0..self.players.len())
                .map(|p| PlayerId(p as u8))
                .filter(|p| {
                    let player = self.player(*p);
                    // CR 704.5a, 704.5b, 704.5c, 704.6c.
                    !player.left
                        && (player.life <= 0
                            || player.drew_from_empty
                            || player.poison >= 10
                            || self
                                .commander_damage
                                .iter()
                                .any(|((q, _), n)| q == p && *n >= COMMANDER_DAMAGE))
                })
                .collect();
            // CR 704.5f: toughness 0 or less puts a creature into its
            // owner's graveyard, which isn't destruction, as an illegal
            // Aura's is (CR 704.5m); lethal damage and deathtouch destroy
            // it (CR 704.5g, 704.5h), which indestructible and umbra
            // armor stop (`destroy`).
            let chars = self.characteristics();
            // CR 704.5i: a planeswalker with loyalty 0 goes there too.
            // CR 715.4, 704.5s: a Saga with as many lore counters as its
            // final chapter number is sacrificed, unless a chapter ability
            // of its has triggered and not yet left the stack, which what
            // waits for a sacrifice sees (CR 701.21a).
            let sagas: Vec<ObjectId> = chars
                .iter()
                .filter(|(id, c)| {
                    self.chapters_of(**id, c)
                        .into_iter()
                        .max()
                        .is_some_and(|last| {
                            self.counters_on(**id, &Counter::lore()) >= last
                                && !self.chapter_waiting(**id)
                        })
                })
                .map(|(id, _)| *id)
                .collect();
            let dying: Vec<ObjectId> = chars
                .iter()
                .filter(|(id, c)| {
                    c.pt.is_some_and(|p| p.toughness <= 0)
                        || c.is(CardType::Planeswalker)
                            && self.counters_on(**id, &Counter::loyalty()) == 0
                })
                .map(|(id, _)| *id)
                .chain(self.illegal_auras())
                .collect();
            let destroyed: Vec<ObjectId> = chars
                .iter()
                .filter(|(id, c)| {
                    let perm = &self.permanents[*id];
                    c.is(CardType::Creature)
                        && !c.has(Keyword::Indestructible)
                        && c.pt.is_some_and(|p| {
                            p.toughness > 0
                                && (perm.damage >= p.toughness as u32 || perm.deathtouched)
                                && perm.damage > 0
                        })
                })
                .map(|(id, _)| *id)
                .collect();
            let loose = self.illegal_equipment();
            if !loose.is_empty() {
                for id in loose {
                    self.battlefield.detach(id);
                }
                checked = Checked::Performed;
            }
            // CR 704.5q: +1/+1 and -1/-1 counters on one permanent are
            // removed in pairs, which undying and persist read. All at once
            // with the deaths (CR 704.3), so one dying now leaves with both,
            // as a dies trigger looks back on it (CR 603.10a); one a
            // replacement keeps here has them paired on the next check.
            let paired: Vec<(ObjectId, u32)> = self
                .battlefield
                .objects
                .iter()
                .filter(|(id, _)| {
                    !dying.contains(id) && !sagas.contains(id) && !destroyed.contains(id)
                })
                .filter_map(|(id, o)| {
                    let plus = o.counters.get(&Counter::PlusOne).copied()?;
                    let minus = o.counters.get(&Counter::MinusOne).copied()?;
                    Some((*id, plus.min(minus))).filter(|(_, n)| *n > 0)
                })
                .collect();
            if !paired.is_empty() {
                for (id, n) in paired {
                    self.battlefield.remove_counters(id, &Counter::PlusOne, n);
                    self.battlefield.remove_counters(id, &Counter::MinusOne, n);
                }
                checked = Checked::Performed;
            }
            if self.start_engines() {
                checked = Checked::Performed;
            }
            if losers.is_empty() && dying.is_empty() && sagas.is_empty() && destroyed.is_empty() {
                if let Some(legends) = self.legends() {
                    return legends;
                }
                // CR 903.9a: one that has left the graveyard or exile it
                // was put into since is no longer offered.
                let players = &self.players;
                let exile = &self.exile;
                self.commanders_moved
                    .keep(|c| exile.contains(c) || players.iter().any(|p| p.graveyard.contains(c)));
                return match self.commanders_moved.front() {
                    Some(c) => Checked::Commander(*c),
                    None => checked,
                };
            }
            checked = Checked::Performed;
            // A Saga creature both destroyed and sacrificed in one check
            // (CR 704.3, 704.5s) leaves once, and whether a regeneration
            // shield or what waits for a sacrifice sees it the rules
            // don't say.
            if let Some(id) = sagas.iter().find(|id| destroyed.contains(id)) {
                let card = self.permanents[id].card;
                self.halted = Some(Rejected::Refused {
                    card: self.face_name(card).unwrap_or("a Saga").to_string(),
                    refusal: Unrunnable::new(
                        "a Saga destroyed and sacrificed at once",
                        "a Saga creature is destroyed by a state-based action as it is \
                         sacrificed for its last chapter, in the same check",
                    ),
                });
                return checked;
            }
            // CR 704.3: all at once.
            let began = self.begin_together();
            // Destroyed first, while an Aura put into a graveyard beside
            // them is still there to replace a destruction (CR 704.3).
            self.destroy(&destroyed);
            // A destruction the game refused changed nothing, so checking
            // again would find it again; the step returns the refusal.
            if self.halted.is_some() {
                self.end_together(began);
                return checked;
            }
            // A Saga also dying for another reason is sacrificed all the
            // same, so it goes first.
            for id in sagas {
                self.sacrifice(id);
            }
            for id in dying {
                self.put_in_graveyard(id);
            }
            self.end_together(began);
            for p in losers {
                self.leave(p);
            }
            let remaining: Vec<PlayerId> = (0..self.players.len())
                .map(|p| PlayerId(p as u8))
                .filter(|p| !self.player(*p).left)
                .collect();
            match remaining.as_slice() {
                [] => {
                    self.waiting = Waiting::Over(Outcome::Draw);
                    return Checked::GameOver;
                }
                [winner] => {
                    self.waiting = Waiting::Over(Outcome::Won(*winner));
                    return Checked::GameOver;
                }
                _ => {}
            }
        }
    }

    /// CR 704.5m, 303.4c–d: Auras attached to nothing, to an object gone
    /// from the battlefield, to themselves, or to one their enchant ability
    /// or protection (CR 702.16c) says they can't enchant.
    pub(super) fn illegal_auras(&self) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                c.subtypes.contains(&Subtype::Other("Aura".into())) && {
                    let enchant = self
                        .known(self.permanents[*id].card)
                        .and_then(|k| k.runs.as_ref().ok())
                        .and_then(|r| r.enchant.as_ref());
                    let on = self.battlefield.objects[*id].attached_to;
                    match (enchant, on.and_then(|o| all.get(&o).map(|oc| (o, oc)))) {
                        (Some(f), Some((o, oc))) if o != **id => {
                            oc.protected_from(c)
                                || !f.0.iter().all(|pred| match pred {
                                    Pred::YouControl => oc.controller == c.controller,
                                    Pred::OpponentsControl => oc.controller != c.controller,
                                    // CR 111.6, 109.3: from the battlefield.
                                    Pred::Nontoken => !self.battlefield.objects[&o].token,
                                    other => Filter(vec![other.clone()]).matches_card(oc),
                                })
                        }
                        _ => true,
                    }
                }
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// CR 704.5n, 301.5c: Equipment attached to an object gone from the
    /// battlefield, to itself, to a permanent that isn't a creature, or to
    /// one with protection from it (CR 702.16c), which become unattached
    /// and stay where they are.
    pub(super) fn illegal_equipment(&self) -> Vec<ObjectId> {
        let all = self.characteristics();
        all.iter()
            .filter(|(id, c)| {
                c.subtypes.contains(&Subtype::Other("Equipment".into()))
                    && self.battlefield.objects[*id].attached_to.is_some_and(|o| {
                        match all.get(&o) {
                            Some(oc) => {
                                o == **id || !oc.is(CardType::Creature) || oc.protected_from(c)
                            }
                            None => true,
                        }
                    })
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// CR 704.5j: the first player controlling two or more legendary
    /// permanents with the same name, and those permanents.
    pub(super) fn legends(&self) -> Option<Checked> {
        let mut named: BTreeMap<(PlayerId, &str), Vec<ObjectId>> = BTreeMap::new();
        for (id, c) in self.characteristics() {
            if c.supertypes.contains(&Supertype::Legendary) {
                let Some(text) = self.card(self.permanents[&id].card) else {
                    continue;
                };
                let name = text.name.as_str();
                named.entry((c.controller, name)).or_default().push(id);
            }
        }
        named
            .into_iter()
            .find(|(_, ids)| ids.len() > 1)
            .map(|((p, _), ids)| Checked::Legend(p, ids))
    }

    /// A player loses life, paid or dealt as damage (CR 119.3, 119.4,
    /// 120.3a), and has lost life this turn.
    pub(super) fn lose_life(&mut self, q: PlayerId, n: u32) {
        if n > 0 {
            let player = &mut self.players[q.0 as usize];
            player.life -= n as i32;
            player.lost_life = true;
            match self.lost_together.as_mut() {
                Some(lost) => *lost.entry(q).or_insert(0) += n,
                None => self.trigger_on(Event::LostLife {
                    player: q,
                    amount: n,
                }),
            }
        }
    }

    /// An untapped permanent becomes tapped (CR 701.26a), which what waits
    /// for that triggers on.
    pub(super) fn tap(&mut self, id: ObjectId) {
        if let Some(perm) = self.permanents.get_mut(&id) {
            if !perm.tapped {
                perm.tapped = true;
                self.trigger_on(Event::BecameTapped(id));
            }
        }
    }

    /// Destroy permanents at once (CR 701.8a): one with indestructible
    /// isn't (CR 702.12b), and for one with an Aura with umbra armor on it
    /// that Aura is destroyed instead and the permanent's damage removed
    /// (CR 702.89a), the Aura's own destruction among the rest, so the
    /// Aura saves it even when both were to be destroyed. Two such Auras
    /// are two replacement effects its controller chooses between (CR
    /// 616.1), which the game can't ask yet, so it refuses.
    pub(super) fn destroy(&mut self, ids: &[ObjectId]) {
        let chars = self.characteristics();
        let aura = Subtype::Other("Aura".into());
        let armor = |id: ObjectId| -> Vec<ObjectId> {
            self.battlefield
                .objects
                .iter()
                .filter(|(a, o)| {
                    o.attached_to == Some(id)
                        && chars.get(a).is_some_and(|c| {
                            c.subtypes.contains(&aura) && c.has(Keyword::UmbraArmor)
                        })
                })
                .map(|(a, _)| *a)
                .collect()
        };
        let mut pending: Vec<ObjectId> = ids.to_vec();
        let mut seen = BTreeSet::new();
        let mut saved = Vec::new();
        let mut graveyard = Vec::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(c) = chars.get(&id) else { continue };
            if c.has(Keyword::Indestructible) {
                continue;
            }
            match armor(id).as_slice() {
                [] => graveyard.push(id),
                [armor] => {
                    saved.push(id);
                    pending.push(*armor);
                }
                _ => {
                    let card = self.permanents[&id].card;
                    self.halted.get_or_insert(Rejected::Refused {
                        card: self.face_name(card).unwrap_or("a permanent").to_string(),
                        refusal: Unrunnable::new(
                            "two umbra armors on one permanent",
                            "would be destroyed with two Auras with umbra armor on it, whose \
                             controller chooses which replaces it (CR 616.1), and the game \
                             can't ask yet",
                        ),
                    });
                    return;
                }
            }
        }
        for id in saved {
            if let Some(perm) = self.permanents.get_mut(&id) {
                perm.damage = 0;
                perm.deathtouched = false;
            }
        }
        let began = self.begin_together();
        for id in graveyard {
            self.put_in_graveyard(id);
        }
        self.end_together(began);
    }

    /// Begin an event in which permanents leave the battlefield at once,
    /// unless one has begun, and say whether it did.
    pub(super) fn begin_together(&mut self) -> bool {
        if self.together.is_some() {
            return false;
        }
        self.together = Some(Vec::new());
        self.died_together.clear();
        true
    }

    pub(super) fn end_together(&mut self, began: bool) {
        if began {
            self.together = None;
            self.died_together.clear();
        }
    }

    /// A permanent is put into its owner's graveyard.
    pub(super) fn put_in_graveyard(&mut self, id: ObjectId) {
        self.leave_battlefield(id, Zone::Graveyard);
    }

    /// Its controller sacrifices a permanent: it is put into its owner's
    /// graveyard (CR 701.21a), sacrificed even if a replacement sends it
    /// elsewhere, which what waits for a sacrifice triggers on.
    pub(super) fn sacrifice(&mut self, id: ObjectId) {
        self.leave_battlefield_as(id, Zone::Graveyard, true);
    }

    /// A permanent leaves the battlefield for a zone of its owner's, kept
    /// as it last existed (CR 608.2h); a creature put into a graveyard
    /// dies (CR 700.4), which what waits for that triggers, looking back
    /// at the battlefield as it was (CR 603.10a).
    pub(super) fn leave_battlefield(&mut self, id: ObjectId, to: Zone) {
        self.leave_battlefield_as(id, to, false);
    }

    /// `leave_battlefield`, and if `sacrificed`, what waits for a sacrifice
    /// sees it before anything it exiled "until" returns, which wasn't on
    /// the battlefield to see it (CR 603.10a).
    fn leave_battlefield_as(&mut self, id: ObjectId, to: Zone, sacrificed: bool) {
        let Some(chars) = self.characteristics().remove(&id) else {
            return;
        };
        // CR 614.1a, 700.4: "if it would die, exile it instead", and
        // Pillar of Flame's "if a creature dealt damage this way would
        // die" only while it is a creature (CR 700.4).
        let to = if to == Zone::Graveyard
            && (self.exile_if_dies.contains(&id)
                || (chars.is(CardType::Creature) && self.exile_if_creature_dies.contains(&id)))
        {
            Zone::Exile
        } else {
            to
        };
        let Some(perm) = self.permanents.remove(&id) else {
            return;
        };
        self.hasty.remove(&perm.card);
        self.evoked.remove(&perm.card);
        let kicked = self.kicked.remove(&perm.card).is_some();
        let spell_x = self.spell_x.remove(&perm.card);
        let spell_mana = self.spell_mana.remove(&perm.card);
        let object = self.battlefield.objects.get(&id).cloned();
        let token = object.as_ref().is_some_and(|o| o.token);
        let attached_to = object.as_ref().and_then(|o| o.attached_to);
        self.last_known.insert(
            id,
            LastKnown {
                chars: chars.clone(),
                counters: object.map(|o| o.counters).unwrap_or_default(),
                card: perm.card,
                printed: self.printed_up(perm.card),
                token,
                kicked,
                spell_x,
                spell_mana,
                attached_to,
            },
        );
        self.left_this_turn.push_back(chars.clone());
        if to == Zone::Graveyard {
            self.died_this_turn.push_back(chars.clone());
        }
        self.battlefield.leave(id);
        // CR 723.3c: its copy stays in exile only while it is on the
        // battlefield prepared; gone, the copy ceases to exist (CR 704.5e).
        let copies: Vec<CardId> = self
            .prepared
            .iter()
            .filter(|(_, o)| **o == id)
            .map(|(c, _)| *c)
            .collect();
        for c in copies {
            self.prepared.remove(&c);
        }
        // CR 712.6a: its front face in any other zone, and no copy: the
        // copy effect applied to the object, which is gone (CR 400.7).
        self.turn_to_card(perm.card);
        self.cards[perm.card.0 as usize].copy = None;
        let owner = self.owner(perm.card);
        match to {
            Zone::Graveyard => self.put_into_graveyard(owner, perm.card, Left::Elsewhere),
            Zone::Hand => {
                self.players[owner.0 as usize].hand.push_back(perm.card);
                self.returned += 1;
            }
            Zone::Exile => self.put_in_exile(perm.card),
            Zone::Library(End::Bottom) => {
                self.players[owner.0 as usize].library.push_back(perm.card)
            }
            Zone::Library(End::Top) => self.players[owner.0 as usize].library.push_front(perm.card),
        }
        if to == Zone::Graveyard {
            if let Some(stamp) = self.graveyard_stamps.get(&perm.card) {
                self.died_as.insert(id, *stamp);
            }
            // CR 702.93a, 702.79a: undying and persist trigger on any
            // permanent put into a graveyard from the battlefield (CR
            // 700.4); the engine's return of the card is tested only on a
            // creature, so a noncreature's still refuses.
            let returns = |t: &lower::Triggered| {
                t.programs().flat_map(|p| &p.effects).any(|e| {
                    matches!(
                        e,
                        Effect::ReturnDied {
                            counter: Some(_),
                            ..
                        }
                    )
                })
            };
            // Its text read only for a noncreature: a face-down permanent,
            // whose card may be one no one has seen, is a creature (CR
            // 708.2a).
            let undying = (!chars.is(CardType::Creature))
                .then(|| self.printed(perm.card, self.last_known[&id].printed))
                .filter(|printed| {
                    printed.runs.as_ref().is_ok_and(|r| {
                        r.triggered.iter().any(|(n, t)| {
                            chars.abilities.contains(&Ability::Unread(*n)) && returns(t)
                        })
                    })
                })
                .map(|printed| printed.text.name.clone());
            if let Some(card) = undying {
                self.halted = Some(Rejected::Refused {
                    card,
                    refusal: Unrunnable::new(
                        "undying or persist of a noncreature",
                        "a noncreature permanent with undying or persist was put into a \
                         graveyard, and the engine doesn't return a noncreature with them yet",
                    ),
                });
            }
        }
        // CR 700.4: any permanent put into a graveyard from the battlefield
        // dies, a Food as much as a creature; what a trigger waits for is
        // its filter's to say.
        if let Some(t) = self.together.as_mut() {
            t.push(id);
        }
        if to == Zone::Graveyard {
            if self.together.is_some() {
                self.died_together.push(id);
            }
            self.trigger_on(Event::Died(id));
        }
        if sacrificed {
            self.trigger_on(Event::Sacrificed(id));
        }
        self.trigger_on(Event::Left(id));
        self.return_exiled_until(id);
    }

    /// CR 610.3, 610.3c: what `id` exiled "until" it leaves the
    /// battlefield returns under its owner's control as it leaves. A
    /// token stays in exile (CR 111.8: "If such a token would change
    /// zones, it remains in its current zone instead"). A card whose
    /// entering asks a choice (a copy, life paid, a discard, a creature
    /// type, what an Aura enchants: CR 614.12, 303.4f) is refused, since
    /// a permanent leaving can't stop to ask it.
    pub(super) fn return_exiled_until(&mut self, id: ObjectId) {
        let back: Vec<CardId> = self
            .exiled_until
            .iter()
            .filter(|(_, (o, _))| *o == id)
            .map(|(c, _)| *c)
            .collect();
        for c in back {
            let Some((_, from)) = self.exiled_until.remove(&c) else {
                unreachable!("listed above")
            };
            if !self.exile.contains(&c) || self.cards[c.0 as usize].made != Made::Card {
                continue;
            }
            let owner = self.owner(c);
            // Brain Maggot's: back to its owner's hand, hidden there as
            // it was if no one named it.
            if from == ExiledFrom::Hand {
                self.exile.keep(|x| *x != c);
                self.exiled_with.remove(&c);
                self.players[owner.0 as usize].hand.push_back(c);
                continue;
            }
            let Some(k) = self.known(c).filter(|k| k.runs.is_ok()) else {
                self.halted = Some(Rejected::Refused {
                    card: "a hidden card".into(),
                    refusal: Unrunnable::new(
                        "ExileUntilLeaves of a card that doesn't run",
                        "a card exiled until a permanent leaves returns, and the game \
                         can't run it",
                    ),
                });
                return;
            };
            let name = k.text.name.clone();
            let aura = self
                .runs_of(c)
                .lowered
                .chars
                .subtypes
                .contains(&Subtype::Other("Aura".into()));
            let how = self.entering(c, owner);
            let tapped = how.tapped;
            if aura
                || how.chooses()
                || self.chooses_as_enters(c, owner)
                || self.as_copy(c, owner).is_some()
            {
                self.halted = Some(Rejected::Refused {
                    card: name,
                    refusal: Unrunnable::new(
                        "ExileUntilLeaves returning a card that chooses as it enters",
                        "a card exiled until a permanent leaves returns as it leaves, and \
                         how it enters asks a choice the game can't stop for there",
                    ),
                });
                return;
            }
            self.exile.keep(|x| *x != c);
            self.exiled_with.remove(&c);
            self.arrive(c, owner, tapped);
        }
    }

    /// Earthbend's "return it to the battlefield tapped under your
    /// control" (CR 701.66a): the card its land became in the graveyard or
    /// exile, if it is still that object there (CR 603.6c, 400.7), enters
    /// tapped under `controller`'s control. A token has ceased to exist
    /// (CR 111.7), and a card a lock keeps in its graveyard stays (CR
    /// 101.2). One whose entering asks a choice is refused by name.
    pub(super) fn return_what_left(
        &mut self,
        went: Went,
        controller: PlayerId,
    ) -> Result<(), Rejected> {
        let c = went.card;
        let owner = self.owner(c);
        let still = match went.to {
            WentTo::Graveyard => {
                self.player(owner).graveyard.contains(&c)
                    && self.graveyard_stamps.get(&c) == Some(&went.stamp)
            }
            WentTo::Exile => {
                self.exile.contains(&c) && self.exile_stamps.get(&c) == Some(&went.stamp)
            }
        };
        // A token ceased to exist there as state-based actions were
        // checked before the trigger was put on the stack (CR 704.5d).
        if !still {
            return Ok(());
        }
        if went.to == WentTo::Graveyard && self.cant_enter_from_graveyard(c)? {
            return Ok(());
        }
        // CR 712.11, 712.11b: a modal double-faced card would enter with
        // its front face up, and one that is an instant or sorcery stays.
        if !is_permanent(&self.runs_of(c).lowered.chars) {
            return Ok(());
        }
        let how = self.entering(c, controller);
        if how.chooses()
            || self.chooses_as_enters(c, controller)
            || self.as_copy(c, controller).is_some()
        {
            return Err(Rejected::Refused {
                // A permanent that was on the battlefield face up is known.
                card: self.face_name(c).unwrap_or("a card").to_string(),
                refusal: Unrunnable::new(
                    "earthbend returning a card that chooses as it enters",
                    "an earthbent land returns, and how it enters asks a choice the game \
                     can't carry through a delayed trigger yet",
                ),
            });
        }
        match went.to {
            WentTo::Graveyard => {
                let left = self.players[owner.0 as usize].graveyard.take_card(c);
                self.left_graveyard(owner, left);
            }
            WentTo::Exile => {
                self.exile.keep(|x| *x != c);
                self.exiled_with.remove(&c);
            }
        }
        self.arrive(c, controller, true);
        Ok(())
    }

    /// CR 800.4a: everything the player owns leaves the game. Nothing
    /// changes control yet, so that is everything they control too.
    pub(super) fn leave(&mut self, p: PlayerId) {
        let cards = self.cards.clone();
        let owned = |c: &CardId| cards[c.0 as usize].owner == p;
        let player = &mut self.players[p.0 as usize];
        player.left = true;
        player.drew_from_empty = false;
        player.library.clear();
        player.hand.clear();
        let _ = player
            .graveyard
            .take_all()
            .unannounced("its owner leaves the game, their graveyard with them");
        player.pool = ManaPool::default();
        player.held.clear();
        player.kept_mana = ManaPool::default();
        self.command.keep(|c| !owned(c));
        self.exile.keep(|c| !owned(c));
        self.commanders_moved.keep(|c| !owned(c));
        // CR 800.4a: their spells and abilities on the stack cease to exist.
        self.stack.keep(|o| match o {
            StackObject::Spell { card, .. } => !owned(card),
            StackObject::Ability { controller, .. }
            | StackObject::Trigger { controller, .. }
            | StackObject::Speed { controller, .. } => *controller != p,
        });
        self.pending.keep(|t| t.controller != p);
        if self.speed_pending == Some(p) {
            self.speed_pending = None;
        }
        let gone: Vec<ObjectId> = self
            .permanents
            .iter()
            .filter(|(_, perm)| owned(&perm.card))
            .map(|(id, _)| *id)
            .collect();
        let all = self.characteristics();
        for id in &gone {
            if let Some(chars) = all.get(id) {
                self.left_this_turn.push_back(chars.clone());
            }
            if let Some(perm) = self.permanents.remove(id) {
                self.cards[perm.card.0 as usize].copy = None;
            }
            self.battlefield.leave(*id);
        }
        // CR 610.3: what they exiled "until" they leave returns once they
        // have all left, one card after another rather than at once (CR
        // 610.3d), which no game so far tells apart.
        for id in gone {
            self.return_exiled_until(id);
        }
    }
}
