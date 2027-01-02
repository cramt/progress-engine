//! What a player with priority may do (CR 117.1), and how each can be
//! paid: the actions offered, the mana abilities and the payments.

use super::*;

impl Game {
    pub(super) fn actions(&self, p: PlayerId) -> Vec<Action> {
        let mut actions = vec![Action::Pass];
        let player = self.player(p);
        // CR 117.1a: a noninstant spell, and a land, only in your main
        // phase with the stack empty.
        let sorcery_speed = p == self.active && self.step.is_main() && self.stack.is_empty();
        // One land a turn, more for each static that lets its controller
        // play an additional one (CR 305.2, 305.2a).
        if sorcery_speed && player.lands_played < 1 + self.extra_lands(p) {
            actions.extend(
                player
                    .hand
                    .iter()
                    .copied()
                    .chain(self.may_play_lands(p))
                    .filter(|c| self.card(*c).is_some_and(|t| is_land(&t.type_line)))
                    .map(Action::PlayLand),
            );
            // CR 712.9: a modal double-faced card played by its land face.
            actions.extend(
                player
                    .hand
                    .iter()
                    .filter(|c| {
                        self.two_faces(**c).is_some_and(|two| {
                            two.layout == TwoFaced::Modal && is_land(&two.back.text.type_line)
                        })
                    })
                    .map(|c| Action::PlayBack(*c)),
            );
        }
        // CR 702.29a: cycling any time its owner has priority, but of a
        // card whose name is banned (CR 602.5).
        let cycles: Vec<CardId> = player
            .hand
            .iter()
            .filter(|c| {
                self.known(**c)
                    .and_then(|k| k.runs.as_ref().ok())
                    .is_some_and(|r| r.cycling.is_some())
            })
            .copied()
            .collect();
        if !cycles.is_empty() {
            let banned = self.banned_names(&self.characteristics());
            actions.extend(
                cycles
                    .into_iter()
                    .filter(|c| self.face_name(*c).is_some_and(|n| !banned.contains(n)))
                    .map(Action::Cycle),
            );
        }
        // CR 113.6m, 602.5, 602.5d: an ability that functions only in its
        // owner's hand, discarding the card, at its timing, but of a card
        // whose name is banned (CR 602.5), and only when every target slot
        // can be filled (CR 602.2b, 601.2c).
        let banned = self.banned_names(&self.characteristics());
        for c in &player.hand {
            let Some(runs) = self.known(*c).and_then(|k| k.runs.as_ref().ok()) else {
                continue;
            };
            if runs.hand_abilities.is_empty() {
                continue;
            }
            if self.face_name(*c).is_none_or(|n| banned.contains(n)) {
                continue;
            }
            for (n, def) in &runs.hand_abilities {
                if def.limits.sorcery_speed && !sorcery_speed {
                    continue;
                }
                let source = self.source_chars(*c, None);
                if def.program.targets.iter().all(|t| {
                    !self
                        .legal_targets(t, p, source.as_ref(), None, TargetX::Unannounced)
                        .is_empty()
                }) {
                    actions.push(Action::ActivateFromHand(*c, *n));
                }
            }
        }
        // CR 702.128a, 702.129a, 602.5d: embalm and eternalize from the
        // graveyard as a sorcery, but of a card whose name is banned (CR
        // 602.5).
        if sorcery_speed {
            let banned = self.banned_names(&self.characteristics());
            actions.extend(
                player
                    .graveyard
                    .iter()
                    .filter(|c| {
                        self.known(**c)
                            .and_then(|k| k.runs.as_ref().ok())
                            .is_some_and(|r| r.graveyard_copy.is_some())
                            && self.face_name(**c).is_some_and(|n| !banned.contains(n))
                    })
                    .map(|c| Action::CopyFromGraveyard(*c)),
            );
        }
        // CR 113.6m, 602.5, 602.5d: an ability that functions only in its
        // owner's graveyard, at its timing, but of a card whose name is
        // banned (CR 602.5). With no limit it may be activated any time
        // its owner has priority (CR 602.2, 117.1b).
        let upkeep = p == self.active && self.step == Step::Upkeep;
        let banned = self.banned_names(&self.characteristics());
        for c in &player.graveyard {
            let Some(runs) = self.known(*c).and_then(|k| k.runs.as_ref().ok()) else {
                continue;
            };
            if runs.graveyard_abilities.is_empty()
                || self.face_name(*c).is_none_or(|n| banned.contains(n))
            {
                continue;
            }
            for (n, def) in &runs.graveyard_abilities {
                let limits = &def.limits;
                if limits.sorcery_speed && !sorcery_speed || limits.your_upkeep && !upkeep {
                    continue;
                }
                // CR 602.2b, 601.2c: a target slot nothing can fill.
                let source = self.source_chars(*c, None);
                if !def.program.targets.iter().all(|t| {
                    !self
                        .legal_targets(t, p, source.as_ref(), None, TargetX::Unannounced)
                        .is_empty()
                }) {
                    continue;
                }
                actions.push(Action::ActivateFromGraveyard(*c, *n));
            }
        }
        let from_command = self
            .command
            .iter()
            .filter(|c| self.owner(**c) == p && self.cards[c.0 as usize].commander);
        let castable = |c: CardId, known: &Known| {
            let known = self.evaluated(c, known);
            // CR 305.9; a card with no mana cost can't be paid for, and
            // alternative costs aren't modelled (CR 118.6).
            if is_land(&known.text.type_line) || matches!(known.cost, Ok(None)) {
                return false;
            }
            // CR 601.2c: a spell with a target slot nothing can fill can't
            // be cast; CR 601.2h: nor one whose additional cost can't be
            // paid.
            let (targetable, payable) = match &known.runs {
                Ok(runs) => (
                    self.spell_targetable(runs, p, known.printed.as_ref()),
                    runs.additional.as_ref().is_none_or(|more| {
                        self.additional_payable(p, c, &Default::default(), more)
                    }),
                ),
                _ => (true, true),
            };
            (sorcery_speed || self.instant_speed(known)) && targetable && payable
        };
        for c in player.hand.iter().chain(from_command) {
            // A hidden card can't be cast: nothing says what it is.
            let Some(known) = self.known(*c) else {
                continue;
            };
            if castable(*c, known) {
                actions.push(Action::Cast(*c));
            }
            // CR 712.8b: a modal double-faced card cast by its back face,
            // only that face evaluated (CR 712.8c); CR 716.3: an
            // adventurer card as an Adventure, only its alternative
            // characteristics (CR 716.3a).
            if self
                .two_faces(*c)
                .is_some_and(|two| two.layout.casts_back() && castable(*c, &two.back))
            {
                actions.push(Action::CastBack(*c));
            }
        }
        // CR 702.62a, 116.2f: suspend, when the card could begin to be
        // cast from hand, whatever its mana cost (Lotus Bloom has none).
        for c in player.hand.iter() {
            let Some(known) = self.known(*c) else {
                continue;
            };
            if let Ok(runs) = &known.runs {
                if runs.suspend.is_some() && (sorcery_speed || self.instant_speed(known)) {
                    actions.push(Action::Suspend(*c));
                }
            }
        }
        // CR 702.170a, 116.2k: plot, in its owner's main phase with the
        // stack empty, whatever the card's type.
        if sorcery_speed {
            for c in player.hand.iter() {
                let Some(known) = self.known(*c) else {
                    continue;
                };
                if known.runs.as_ref().is_ok_and(|r| r.plot.is_some()) {
                    actions.push(Action::Plot(*c));
                }
            }
        }
        // CR 601.3: a card a permanent's permission lets its controller
        // cast from their graveyard, once a turn for each permanent and
        // permission, as its type allows (CR 117.1a).
        let graveyards_closed = self.graveyards_cant_be_cast_from();
        for (id, n, spells) in self.graveyard_permissions(p) {
            if graveyards_closed {
                break;
            }
            for c in player.graveyard.iter() {
                // A hidden card can't be cast: nothing says what it is.
                let Some(known) = self.known(*c) else {
                    continue;
                };
                // One whose characteristics the layers can't read is
                // offered, and its cast refuses it by name.
                let fits = known.printed.as_ref().is_none_or(|ch| spells.matches(ch));
                if fits && castable(*c, known) {
                    actions.push(Action::CastPermitted(*c, id, n));
                }
            }
        }
        // CR 702.138a, 613.1f: a card a permanent of theirs grants escape,
        // cast from their graveyard for its mana cost and the grant's other
        // costs, as its type allows (CR 117.1a), as often as they can pay.
        for (id, n, grant) in self.escape_grants(p) {
            if graveyards_closed {
                break;
            }
            for c in player.graveyard.iter() {
                // A hidden card can't be cast: nothing says what it is.
                let Some(known) = self.known(*c) else {
                    continue;
                };
                // One whose characteristics the layers can't read is
                // offered, and its cast refuses it by name.
                let fits = known
                    .printed
                    .as_ref()
                    .is_none_or(|ch| grant.cards.matches(ch));
                // One whose additional cost clashes with the grant's is
                // offered, and its cast refuses it by name.
                let payable = match known.runs.as_ref().map(|r| &r.additional) {
                    Ok(Some(more)) => {
                        grant.other.and(&more.other).is_none()
                            || self.additional_payable(p, *c, &grant.other, more)
                    }
                    _ => self.other_payable(p, *c, &grant.other),
                };
                if fits && payable && castable(*c, known) {
                    actions.push(Action::CastEscape(*c, id, n));
                }
            }
        }
        // CR 116.2g: the companion, in its owner's main phase with the
        // stack empty, once a game.
        if let (true, Some(c)) = (sorcery_speed, player.companion) {
            actions.push(Action::Companion(c));
        }
        // CR 702.170d: a plotted card cast on a later turn, in its owner's
        // main phase with the stack empty, whatever its type; its targets
        // still have to be choosable (CR 601.2c).
        if sorcery_speed {
            for (c, became) in self.plotted() {
                let Some(known) = self.known(c) else {
                    continue;
                };
                let targetable = match &known.runs {
                    Ok(runs) => self.spell_targetable(runs, p, known.printed.as_ref()),
                    _ => true,
                };
                if self.owner(c) == p
                    && became < self.turn
                    && !is_land(&known.text.type_line)
                    && targetable
                {
                    actions.push(Action::CastPlotted(c));
                }
            }
        }
        // CR 601.3, 113.6f: a card its own ability lets its owner cast
        // from their graveyard, as its type allows (CR 117.1a).
        for c in player.graveyard.iter() {
            let Some(known) = self.known(*c) else {
                continue;
            };
            let Ok(runs) = &known.runs else { continue };
            if !graveyards_closed
                && runs
                    .from_graveyard
                    .values()
                    .any(|g| self.permits_from_graveyard(p, g))
                && castable(*c, known)
            {
                actions.push(Action::Cast(*c));
            }
        }
        // CR 601.3: a card exiled with an effect allowing it to be
        // played, cast as its type allows (CR 117.1a).
        for c in self.may_play(p) {
            if self.known(c).is_some_and(|k| castable(c, k)) {
                actions.push(Action::Cast(c));
            }
        }
        // CR 716.3d: an adventurer card cast from exile, though not as an
        // Adventure.
        for c in self.adventuring(p) {
            if self.known(c).is_some_and(|k| castable(c, k)) {
                actions.push(Action::Cast(c));
            }
        }
        // CR 723.3c: a prepared permanent's copy of its prepare spell.
        for c in self.prepared(p) {
            if self.known(c).is_some_and(|k| castable(c, k)) {
                actions.push(Action::Cast(c));
            }
        }
        // CR 118.9, 601.2b: a card cast for an alternative cost, from the
        // zone that cost allows, with the timing its type has (CR
        // 117.1a), sneak's (CR 702.190a), or its type's while another
        // player is active (CR 102.1); one whose other costs can't be
        // paid isn't (CR 601.2h).
        let zones = [
            (lower::CastFrom::Hand, &player.hand),
            (lower::CastFrom::Graveyard, &player.graveyard),
        ];
        for (from, cards) in zones {
            for c in cards.iter() {
                let Some(known) = self.known(*c) else {
                    continue;
                };
                let Ok(runs) = &known.runs else { continue };
                if is_land(&known.text.type_line) || Game::spell_refusal(runs).is_err() {
                    continue;
                }
                let as_its_type = sorcery_speed || self.instant_speed(known);
                let targetable = self.spell_targetable(runs, p, known.printed.as_ref());
                let instant_or_sorcery = runs.lowered.chars.is(CardType::Instant)
                    || runs.lowered.chars.is(CardType::Sorcery);
                for (n, alt) in &runs.alternatives {
                    // CR 702.190a: sneak's, "any time you could cast an
                    // instant during your declare blockers step".
                    let timing = match alt.when {
                        lower::CastWhen::AsItsType => as_its_type,
                        lower::CastWhen::YourDeclareBlockers => {
                            p == self.active && self.step == Step::DeclareBlockers
                        }
                        lower::CastWhen::NotYourTurn => as_its_type && p != self.active,
                    };
                    // An alternative its additional cost clashes with is
                    // dormant.
                    let payable = match &runs.additional {
                        Some(more) => self.additional_payable(p, *c, &alt.other, more),
                        None => self.other_payable(p, *c, &alt.other),
                    };
                    // CR 101.2: Kunoros's "Players can't cast spells from
                    // graveyards".
                    let closed = from == lower::CastFrom::Graveyard && graveyards_closed;
                    // CR 118.9, 601.2b: Snuff Out's "If you control a
                    // Swamp", as the spell is proposed.
                    let allowed = alt.only_if.as_ref().is_none_or(|c| self.controls(p, c))
                        && (!alt.discarded_this_turn || self.discarded_this_turn(*c));
                    if alt.from == from
                        && !closed
                        && allowed
                        && timing
                        && (instant_or_sorcery || !alt.instant_or_sorcery)
                        // CR 702.96b: overloaded, it requires no targets.
                        && (targetable || runs.overload.as_ref().is_some_and(|(k, _)| k == n))
                        && payable
                    {
                        actions.push(Action::CastAlternative(*c, *n));
                    }
                }
            }
        }
        // CR 702.37c, 708.4: a face-down spell is a creature spell, cast
        // at sorcery speed; a hidden card may be one with morph.
        if sorcery_speed {
            actions.extend(
                player
                    .hand
                    .iter()
                    .filter(|c| match self.known(**c) {
                        None => true,
                        Some(k) => k.morph.is_some(),
                    })
                    .map(|c| Action::CastFaceDown(*c)),
            );
        }
        // CR 702.37e, 116.2b: any time its controller has priority, if it
        // would have a morph cost face up.
        if self.permanents.values().any(|perm| perm.face_down) {
            let all = self.characteristics();
            actions.extend(
                self.permanents
                    .iter()
                    .filter(|(id, perm)| {
                        perm.face_down
                            && all.get(*id).is_some_and(|c| c.controller == p)
                            && self.face_up_cost(perm.card).is_some()
                    })
                    .map(|(id, _)| Action::TurnFaceUp(*id)),
            );
        }
        actions.extend(self.mana_activations(p).into_iter().map(Action::Mana));
        actions.extend(self.activations(p).into_iter().map(Action::Activate));
        // CR 101.2: "can't cast spells" beats every permission to, and
        // suspending a card asks that it could be cast (CR 116.2f).
        if self.cant_cast_now(p) {
            actions.retain(|a| {
                !matches!(
                    a,
                    Action::Suspend(_)
                        | Action::Cast(_)
                        | Action::CastBack(_)
                        | Action::CastAlternative(..)
                        | Action::CastFaceDown(_)
                        | Action::CastPlotted(_)
                        | Action::CastPermitted(..)
                        | Action::CastEscape(..)
                )
            });
        }
        actions
    }

    /// The morph cost turning a card face up costs, if the engine runs
    /// the card and the cost.
    pub(super) fn face_up_cost(&self, card: CardId) -> Option<ManaCost> {
        let k = self.known(card)?;
        match (&k.morph, &k.runs) {
            (Some(Morph::Mana(cost)), Ok(_)) => Some(cost.clone()),
            _ => None,
        }
    }

    /// Whether the card chosen from a hand now, to be exiled until the
    /// ability's source leaves, won't move because the source has left
    /// already (CR 610.3b).
    pub fn exile_until_source_left(&self) -> bool {
        match &self.waiting {
            Waiting::ChooseFromHand {
                then: lower::HandChoice::ExileUntilLeaves,
                resume,
                ..
            } => resume
                .object
                .is_some_and(|o| !self.permanents.contains_key(&o)),
            _ => false,
        }
    }

    /// The graveyard locks of the permanents on the battlefield now, by
    /// the abilities the layers leave them (CR 613.1f).
    pub(super) fn graveyard_locks(&self) -> Vec<lower::GraveyardLock> {
        let mut out = Vec::new();
        for (id, c) in self.characteristics().iter() {
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &c.abilities {
                let Ability::Unread(n) = a else { continue };
                if let Some(lock) = runs.graveyard_locks.get(n) {
                    out.push(lock.clone());
                }
            }
        }
        out
    }

    /// What the lockouts on the battlefield keep `p` from now (CR 101.2):
    /// Grand Abolisher's, its controller the active player and `p` their
    /// opponent, and Stony Silence's, binding everyone.
    pub(super) fn locked_out(&self, p: PlayerId, all: &BTreeMap<ObjectId, Chars>) -> Locks {
        let mut out = Locks::default();
        for (id, c) in all {
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &c.abilities {
                let Ability::Unread(n) = a else { continue };
                let Some(lockout) = runs.lockouts.get(n) else {
                    continue;
                };
                let binds = match lockout.binds {
                    lower::Locked::OpponentsDuringYourTurn => {
                        c.controller == self.active && c.controller != p
                    }
                    lower::Locked::Everyone => true,
                };
                if binds {
                    out.cant_cast |= lockout.spells;
                    out.sources.extend(lockout.sources.iter().copied());
                }
            }
        }
        out
    }

    /// Whether `p` can't cast spells now (CR 101.2): a "can't cast spells
    /// this turn" of theirs, or a lockout's (`locked_out`).
    pub(super) fn cant_cast_now(&self, p: PlayerId) -> bool {
        self.cant_cast.contains(&p) || self.locked_out(p, &self.characteristics()).cant_cast
    }

    /// Kunoros's "Players can't cast spells from graveyards" (CR 101.2).
    pub(super) fn graveyards_cant_be_cast_from(&self) -> bool {
        self.graveyard_locks()
            .contains(&lower::GraveyardLock::CantCast)
    }

    /// Why card `c` can't be put onto the battlefield from a graveyard by
    /// player `p` yet, refused under `node`'s name: an Aura (CR 303.4f), or
    /// a card entering with counters for each card in the graveyard it
    /// leaves (CR 614.1c).
    pub(super) fn refuse_from_graveyard(
        &self,
        c: CardId,
        p: PlayerId,
        node: &str,
    ) -> Option<Rejected> {
        let name = || self.card(c).expect("a card put in is known").name.clone();
        // A card the engine doesn't run can be in a graveyard, put there
        // by a search or a discard, but can't be a permanent.
        if let Err(r) = &self.known(c).expect("a card put in is known").runs {
            return Some(Rejected::Refused {
                card: name(),
                refusal: r.clone(),
            });
        }
        // CR 303.4f: an Aura put onto the battlefield is attached to what
        // its controller chooses, which isn't asked here.
        if self
            .runs_of(c)
            .lowered
            .chars
            .subtypes
            .contains(&Subtype::Other("Aura".into()))
        {
            return Some(Rejected::Refused {
                card: name(),
                refusal: Unrunnable::new(
                    format!("{node} of an Aura"),
                    "an Aura put onto the battlefield from a graveyard is attached as it \
                     enters, which the game can't ask yet",
                ),
            });
        }
        // Diregraf Colossus's count is of the zones as they were just
        // before it moved (CR 614.1c), itself among them when it leaves the
        // graveyard it counts, and that graveyard has lost it by the time
        // it is counted.
        if self.owner(c) == p
            && self
                .runs_of(c)
                .enters
                .values()
                .any(|e| matches!(e, Enters::WithCountersPerCard { .. }))
        {
            return Some(Rejected::Refused {
                card: name(),
                refusal: Unrunnable::new(
                    format!("{node} of a card counting its own graveyard"),
                    "it enters with counters for each card in the graveyard it leaves, itself \
                     among them, which the game counts only after it has left",
                ),
            });
        }
        None
    }

    /// Whether card `c`, in a graveyard, can't enter the battlefield (CR
    /// 101.2): a lock's filter matches it there. `Err` names a card a lock
    /// asks about whose characteristics aren't read.
    pub(super) fn cant_enter_from_graveyard(&self, c: CardId) -> Result<bool, Rejected> {
        let filters: Vec<lower::CardFilter> = self
            .graveyard_locks()
            .into_iter()
            .filter_map(|l| match l {
                lower::GraveyardLock::CantEnter(f) => Some(f),
                lower::GraveyardLock::CantCast => None,
            })
            .collect();
        if filters.is_empty() {
            return Ok(false);
        }
        let Some(printed) = self.known(c).and_then(|k| k.printed.as_ref()) else {
            return Err(Rejected::Refused {
                card: self.face_name(c).unwrap_or("a hidden card").to_string(),
                refusal: Unrunnable::new(
                    "a card no one can read entering past a graveyard lock",
                    "a card leaves a graveyard for the battlefield past a \"can't enter\" \
                     the engine can't check it against",
                ),
            });
        };
        Ok(filters.iter().any(|f| f.matches(printed)))
    }

    /// The permissions `p`'s permanents give them now to cast a spell from
    /// their graveyard, each unused this turn (CR 601.3), with the spells
    /// each allows.
    pub(super) fn graveyard_permissions(
        &self,
        p: PlayerId,
    ) -> Vec<(ObjectId, u16, lower::CardFilter)> {
        let mut out = Vec::new();
        for (id, c) in self.characteristics().iter() {
            if c.controller != p {
                continue;
            }
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &c.abilities {
                let Ability::Unread(n) = a else { continue };
                let Some(g) = runs.graveyard_casts.get(n) else {
                    continue;
                };
                if (!g.yours || self.active == p) && !self.used.contains(&(*id, *n)) {
                    out.push((*id, *n, g.spells.clone()));
                }
            }
        }
        out
    }

    /// The grants of escape `p`'s permanents give the cards in their
    /// graveyard now (CR 702.138a), by the abilities the layers leave them
    /// (CR 613.1f).
    pub(super) fn escape_grants(&self, p: PlayerId) -> Vec<(ObjectId, u16, lower::GrantsEscape)> {
        let mut out = Vec::new();
        for (id, c) in self.characteristics().iter() {
            if c.controller != p {
                continue;
            }
            let Some(runs) = self
                .known(self.permanents[id].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for a in &c.abilities {
                let Ability::Unread(n) = a else { continue };
                if let Some(g) = runs.grants_escape.get(n) {
                    out.push((*id, *n, g.clone()));
                }
            }
        }
        out
    }

    /// Whether a permission to cast spells from `p`'s graveyard (CR 601.3)
    /// allows a card of this text by its printed characteristics, used
    /// this turn or not: one of a permanent `p` controls, or of a spell
    /// of theirs on the stack, which resolves before they cast again.
    pub fn permission_fits(&self, p: PlayerId, text: &CardText) -> bool {
        let Some(printed) = known(text.clone()).printed.clone() else {
            return false;
        };
        let fits = |runs: &Runnable, n: &u16| {
            runs.graveyard_casts
                .get(n)
                .is_some_and(|g| g.spells.matches(&printed))
        };
        let runs_of = |card: CardId| self.known(card).and_then(|k| k.runs.as_ref().ok());
        let on_battlefield = self.characteristics().iter().any(|(id, c)| {
            c.controller == p
                && runs_of(self.permanents[id].card).is_some_and(|runs| {
                    c.abilities
                        .iter()
                        .any(|a| matches!(a, Ability::Unread(n) if fits(runs, n)))
                })
        });
        let on_stack = self.stack.iter().any(|o| match o {
            StackObject::Spell {
                card, controller, ..
            } if *controller == p => runs_of(*card)
                .is_some_and(|runs| runs.graveyard_casts.keys().any(|n| fits(runs, n))),
            _ => false,
        });
        on_battlefield || on_stack
    }

    /// Put `n` counters of a kind on permanent `on`, on the battlefield
    /// or entering with them (CR 122.6), as the replacement effects of
    /// the permanents there modify it (CR 614.1a): Hardened Scales's
    /// "that many plus one" for each that applies. Each adds to the
    /// number, so the order its controller would apply them in changes
    /// nothing (CR 616.1). Player `by` puts them, the one whose spell or
    /// ability's instruction or cost it is, or whose turn-based action.
    pub(super) fn put_counters(&mut self, by: PlayerId, on: ObjectId, kind: Counter, n: u32) {
        self.put_counters_at_once(by, on, vec![(kind, n)]);
    }

    /// As `put_counters`, counters of several kinds put on `on` by one
    /// instruction: one event (CR 603.2c).
    pub(super) fn put_counters_at_once(
        &mut self,
        by: PlayerId,
        on: ObjectId,
        counters: Vec<(Counter, u32)>,
    ) {
        self.put_counters_as(by, on, counters, false);
    }

    /// As `put_counters`, the loyalty counters a +N loyalty ability's
    /// cost puts on its permanent (CR 606.4).
    pub(super) fn put_loyalty_cost(&mut self, by: PlayerId, on: ObjectId, n: u32) {
        self.put_counters_as(by, on, vec![(Counter::loyalty(), n)], true);
    }

    fn put_counters_as(
        &mut self,
        by: PlayerId,
        on: ObjectId,
        counters: Vec<(Counter, u32)>,
        cost: bool,
    ) {
        let mut put = Vec::new();
        for (kind, n) in counters {
            let n = n + self.more_counters(on, &kind, n, &[]);
            let before = self.counters_on(on, &kind);
            self.battlefield.put_counters(on, kind.clone(), n);
            self.lore_put(on, &kind, before);
            if !cost && kind == Counter::loyalty() {
                let added = self.counters_on(on, &kind).saturating_sub(before);
                *self.loyalty_put.entry(on).or_default() += added;
            }
            put.push((kind, before));
        }
        self.counters_put(by, on, put);
    }

    /// CR 122.6: the counters now on `on` beyond the number of each kind
    /// it had `before`, put by `by`, are the event abilities that wait for
    /// counters being put see. None put, no event.
    fn counters_put(&mut self, by: PlayerId, on: ObjectId, before: Vec<(Counter, u32)>) {
        self.counters_put_then(by, on, before, false);
    }

    /// As `counters_put`, held until every permanent the instruction puts
    /// onto the battlefield has entered when `entering` and one does.
    fn counters_put_then(
        &mut self,
        by: PlayerId,
        on: ObjectId,
        before: Vec<(Counter, u32)>,
        entering: bool,
    ) {
        let counters: Vec<(Counter, u32)> = before
            .into_iter()
            .filter_map(|(kind, before)| {
                let put = self.counters_on(on, &kind).checked_sub(before)?;
                (put > 0).then_some((kind, put))
            })
            .collect();
        if counters.is_empty() {
            return;
        }
        if entering && self.entering.is_some() {
            self.entering_counters.push_back(CountersEntered {
                object: on,
                by,
                counters,
            });
        } else {
            self.trigger_on(Event::CountersPut {
                object: on,
                by,
                counters,
            });
        }
    }

    /// CR 715.2b: lore counters put onto a permanent are what its chapter
    /// abilities wait for, read as the number on it before and after.
    fn lore_put(&mut self, on: ObjectId, kind: &Counter, before: u32) {
        let after = self.counters_on(on, kind);
        if *kind == Counter::lore() && after > before {
            self.trigger_on(Event::LoreCounters {
                object: on,
                before,
                after,
            });
        }
    }

    /// The counters permanent `on` enters with, one event of each kind
    /// however many abilities give them (CR 122.6, 614.1c). Only
    /// replacement effects that already exist apply (CR 614.4): not its
    /// own, which affects a general subset (CR 614.12, Yoshimaru's "a
    /// creature you control"), nor those of the permanents entering with
    /// it.
    pub(super) fn put_counters_entering(&mut self, on: ObjectId, counters: Vec<(Counter, u32)>) {
        let mut by_kind: Vec<(Counter, u32)> = Vec::new();
        for (c, n) in counters {
            match by_kind.iter_mut().find(|(k, _)| *k == c) {
                Some((_, m)) => *m += n,
                None => by_kind.push((c, n)),
            }
        }
        // No instruction putting several onto the battlefield at once:
        // zero: then none entered with this one
        let mut not_yet = self.entering.clone().unwrap_or_default();
        not_yet.push(on);
        let mut put = Vec::new();
        for (c, n) in by_kind {
            let n = n + self.more_counters(on, &c, n, &not_yet);
            let before = self.counters_on(on, &c);
            self.battlefield.put_counters(on, c.clone(), n);
            self.lore_put(on, &c, before);
            put.push((c, before));
        }
        // CR 122.6a: no effect here names who puts them, so its
        // controller does.
        if put.is_empty() {
            return;
        }
        match self.characteristics().get(&on).map(|c| c.controller) {
            Some(by) => self.counters_put_then(by, on, put, true),
            None => {
                self.halted.get_or_insert(Rejected::Refused {
                    card: "a permanent".to_string(),
                    refusal: Unrunnable::new(
                        "counters put on a permanent not on the battlefield",
                        "a permanent entered with counters that the battlefield doesn't hold, \
                         so who put them is unknown (CR 122.6a)",
                    ),
                });
            }
        }
    }

    /// How many more counters of `kind` the replacement effects of the
    /// permanents on the battlefield but `not_yet` put on `on`.
    fn more_counters(&self, on: ObjectId, kind: &Counter, n: u32, not_yet: &[ObjectId]) -> u32 {
        // "If one or more … would be put": none put is no event to replace.
        if n == 0 {
            return 0;
        }
        let all = self.characteristics();
        let Some(chars) = all.get(&on) else {
            // zero: nothing off the battlefield takes counters here, and
            // `Battlefield::put_counters` puts none on it.
            return 0;
        };
        let mut more = 0;
        for (src, source_chars) in all.iter().filter(|(src, _)| !not_yet.contains(src)) {
            let Some(runs) = self
                .known(self.permanents[src].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            let object = &self.battlefield.objects[src];
            for a in &source_chars.abilities {
                let Ability::Unread(k) = a else { continue };
                let Some(m) = runs.more_counters.get(k) else {
                    continue;
                };
                if m.counter == *kind
                    && m.on.matches(&Seen {
                        id: on,
                        chars,
                        source: *src,
                        source_chars,
                        source_attached_to: object.attached_to,
                        source_chosen: object.chosen_type.as_ref(),
                        token: self.battlefield.objects[&on].token,
                        counters: &self.battlefield.objects[&on].counters,
                        tapped: self.permanents.get(&on).map(|p| p.tapped),
                        attacking: self.battlefield.attacking.contains(&on),
                        blocking: self.battlefield.blocking.contains(&on),
                        source_defending: self.defending(*src),
                    })
                {
                    more += m.more;
                }
            }
        }
        more
    }

    /// How many replacement effects double the tokens created under
    /// `p`'s control: one for each such ability of a permanent `p`
    /// controls (CR 614.1a, 614.5).
    pub(super) fn token_doublings(&self, p: PlayerId) -> u32 {
        let mut k = 0;
        for (src, chars) in self.characteristics().iter() {
            if chars.controller != p {
                continue;
            }
            let Some(runs) = self
                .known(self.permanents[src].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            k += chars
                .abilities
                .iter()
                .filter(|a| matches!(a, Ability::Unread(n) if runs.doubles_tokens.contains(n)))
                .count() as u32;
        }
        k
    }

    /// Whether a token `p` would create alone, by an instruction that
    /// makes one, is doubled: refused by name, the instruction having no
    /// count to double.
    pub(super) fn refuse_doubled_token(&mut self, p: PlayerId, card: &str) -> bool {
        if self.token_doublings(p) == 0 {
            return false;
        }
        self.halted = Some(Rejected::Refused {
            card: card.to_string(),
            refusal: Unrunnable::new(
                "a token doubled as an instruction makes one",
                "creates a token by an instruction that makes one, which a replacement effect \
                 doubles",
            ),
        });
        true
    }

    /// How many more lands than one `p` may play this turn (CR 305.2a).
    pub(super) fn extra_lands(&self, p: PlayerId) -> u32 {
        // zero: no spell or ability gave `p` another land this turn.
        let this_turn = self.extra_lands_this_turn.get(&p).copied().unwrap_or(0);
        this_turn
            + self
                .characteristics()
                .iter()
                .filter(|(_, c)| c.controller == p)
                .map(|(id, c)| {
                    let Some(runs) = self
                        .known(self.permanents[id].card)
                        .and_then(|k| k.runs.as_ref().ok())
                    else {
                        return 0;
                    };
                    c.abilities
                        .iter()
                        .filter_map(|a| match a {
                            Ability::Unread(n) => runs.extra_lands.get(n).copied(),
                            _ => None,
                        })
                        .sum::<u32>()
                })
                .sum::<u32>()
    }

    /// Every activated ability other than a mana ability `p` can activate
    /// now (CR 117.1b), costs they can pay (CR 118.3, 119.4) and all.
    pub(super) fn activations(&self, p: PlayerId) -> Vec<Activation> {
        let player = self.player(p);
        let mut out = Vec::new();
        let all = self.characteristics();
        let banned = self.banned_names(&all);
        let locked = self.locked_out(p, &all).sources;
        for (id, chars) in all {
            if chars.controller != p || locked.iter().any(|t| chars.is(*t)) {
                continue;
            }
            let perm = &self.permanents[&id];
            // CR 602.5.
            if self
                .face_name(perm.card)
                .is_some_and(|name| banned.contains(name))
            {
                continue;
            }
            for ability in &chars.abilities {
                let Some(def) = self.activation_def(&Activation {
                    source: id,
                    ability: *ability,
                }) else {
                    continue;
                };
                // CR 602.5a.
                let sick = chars.is(CardType::Creature)
                    && !chars.abilities.contains(&Ability::Keyword(Keyword::Haste))
                    && !self.hasty.contains(&perm.card)
                    && player.turn_began.is_none_or(|t| perm.since >= t);
                // CR 602.5b: kept by its place on the object, which only
                // a printed ability has (`granted_activated` refuses a
                // granted one with a limit).
                let index = match ability {
                    Ability::Unread(k) => Some(*k),
                    _ => None,
                };
                let cards_short = def.cost.cards.as_ref().is_some_and(|c| {
                    let (legal, unsure) = self.payable_cards(p, c);
                    legal.len() + unsure < c.count as usize
                });
                let counters_short =
                    def.cost
                        .remove_counters
                        .as_ref()
                        .is_some_and(|(kind, n)| match kind {
                            lower::CountersRemoved::Of(kind) => self.counters_on(id, kind) < *n,
                            // A permanent the game has no record of has no
                            // counters to pay with.
                            lower::CountersRemoved::Any => {
                                self.all_counters_on(id).is_none_or(|c| c < *n)
                            }
                        });
                // CR 606.3: in a main phase of its controller's turn with
                // the stack empty, once each turn of all its loyalty
                // abilities; CR 606.6: a negative cost only with as many
                // loyalty counters on it.
                let disloyal = match def.cost.loyalty {
                    None => false,
                    Some(cost) => {
                        !(p == self.active && self.step.is_main() && self.stack.is_empty())
                            || self.loyal.contains(&id)
                            || matches!(cost, lower::LoyaltyCost::Remove(n)
                                if self.counters_on(id, &Counter::loyalty()) < n)
                    }
                };
                // CR 118.3: the source sacrificed for itself is still here,
                // and one returned to its owner's hand as a cost first
                // (Recurring Nightmare under Opalescence) isn't.
                let return_short = def
                    .cost
                    .return_others
                    .as_ref()
                    .is_some_and(|(n, f)| self.sacrificable(p, f).len() < *n as usize);
                // CR 118.3: a tapped permanent can't be tapped to pay.
                let tap_short = def.cost.tap_others.as_ref().is_some_and(|(n, f)| {
                    !self.enough_to_tap(&self.tappable(p, &f.other_than(id)), *n)
                });
                let sacrifice_short = def.cost.sacrifice_others.as_ref().is_some_and(|(n, f)| {
                    let legal = self.sacrificable(p, &f.other_than(id));
                    let legal = legal
                        .iter()
                        .filter(|o| {
                            !((def.cost.return_itself || def.cost.exile_itself) && **o == id)
                        })
                        .count();
                    legal < *n as usize
                });
                if def.cost.tap && (perm.tapped || sick)
                    || cards_short
                    || counters_short
                    || disloyal
                    || sacrifice_short
                    || return_short
                    || tap_short
                    || def.cost.life > 0 && player.life < def.cost.life as i32
                    || def.limits.once_per_turn
                        && index.is_some_and(|k| self.used.contains(&(id, k)))
                    || def.limits.only_once
                        && index.is_some_and(|k| self.activated_once.contains(&(id, k)))
                    || !def
                        .limits
                        .only_if
                        .iter()
                        .all(|c| self.only_if_holds(c, p, id, &chars))
                    || def.limits.sorcery_speed
                        && !(p == self.active && self.step.is_main() && self.stack.is_empty())
                    // CR 602.5, 503.1.
                    || def.limits.your_upkeep && !(p == self.active && self.step == Step::Upkeep)
                    // CR 602.1b, 602.5.
                    || def.limits.your_turn && p != self.active
                {
                    continue;
                }
                // CR 602.2b, 601.2c: a target slot nothing can fill, in
                // its one program or in every mode of a modal one (CR
                // 700.2a).
                let source = Some(&chars);
                let fillable = |program: &lower::Program| {
                    program.targets.iter().all(|t| {
                        !self
                            .legal_targets(t, p, source, Some(id), TargetX::Unannounced)
                            .is_empty()
                    })
                };
                let offered = match &def.modes {
                    Some(modes) => modes.iter().any(|(_, m)| fillable(m)),
                    None => fillable(&def.program),
                };
                if !offered {
                    continue;
                }
                out.push(Activation {
                    source: id,
                    ability: *ability,
                });
            }
        }
        out
    }

    /// The names whose sources' activated abilities other than mana
    /// abilities can't be activated (CR 602.5, 605.1a): each chosen as it
    /// entered by a permanent that has Pithing Needle's restriction now.
    pub(super) fn banned_names(&self, all: &BTreeMap<ObjectId, Chars>) -> BTreeSet<Box<str>> {
        let mut out = BTreeSet::new();
        for (id, chars) in all {
            let perm = &self.permanents[id];
            let Some(Ok(runs)) = self.known(perm.card).map(|k| &k.runs) else {
                continue;
            };
            let restricts = runs
                .bans_named
                .iter()
                .any(|n| chars.abilities.contains(&Ability::Unread(*n)));
            // One that became a copy where it was, entering never, chose
            // no name, and its "the chosen name" names none (CR 614.12a).
            if let (true, Some(name)) = (restricts, &perm.named) {
                out.insert(name.clone());
            }
        }
        out
    }

    /// The triggered abilities of a permanent with a mana ability whose
    /// cost sacrifices it that trigger on its own going to a graveyard
    /// from the battlefield (Terrarion's "{2}, {T}, Sacrifice this
    /// artifact: Add two mana in any combination of colors." and "When
    /// this artifact is put into a graveyard from the battlefield, draw a
    /// card."): those a log can show with the mana ability that put it
    /// there unlogged, as no mana ability goes on the stack (CR 605.3b).
    /// None for one with no such mana ability.
    pub fn sacrificed_for_mana_triggers(&self, id: ObjectId) -> Vec<TriggerOf> {
        let Some(perm) = self.permanents.get(&id) else {
            return Vec::new();
        };
        let Some(Ok(r)) = self.known(perm.card).map(|k| &k.runs) else {
            return Vec::new();
        };
        if !r
            .mana
            .values()
            .any(|m| m.sacrifice == Some(m::Sacrifice::Itself))
        {
            return Vec::new();
        }
        let printed = self.printed_up(perm.card);
        r.triggered
            .iter()
            .filter(|(_, t)| {
                t.event
                    .parts()
                    .iter()
                    .any(|e| matches!(e, TriggerEvent::Dies(f) if f.0.as_slice() == [Pred::Itself]))
            })
            .map(|(n, _)| TriggerOf::Printed(printed, *n))
            .collect()
    }

    /// Whether a permanent has a triggered ability that triggers on its
    /// becoming tapped (City of Brass) or being tapped for mana (Forbidden
    /// Orchard).
    pub fn triggers_on_tapping(&self, id: ObjectId) -> bool {
        let Some(perm) = self.permanents.get(&id) else {
            return false;
        };
        match self.known(perm.card).map(|k| &k.runs) {
            Some(Ok(r)) => r.triggered.values().any(|t| {
                t.event.parts().iter().any(|e| {
                    matches!(
                        e,
                        TriggerEvent::BecomesTapped(_) | TriggerEvent::TappedForMana(_)
                    )
                })
            }),
            _ => false,
        }
    }

    /// Whether a card, wherever it is, has a triggered ability that
    /// triggers on its becoming tapped or being tapped for mana, or on
    /// any of a filter's: `None` for a card whose text is unknown or the
    /// engine doesn't run, which can't be told either way.
    pub fn card_triggers_on_tapping(&self, card: CardId) -> Option<bool> {
        match &self.known(card)?.runs {
            Ok(r) => Some(r.triggered.values().any(|t| {
                t.event.parts().iter().any(|e| {
                    matches!(
                        e,
                        TriggerEvent::BecomesTapped(_) | TriggerEvent::TappedForMana(_)
                    )
                })
            })),
            Err(_) => None,
        }
    }

    /// Whether a mana activation does nothing to the game but tap and add
    /// or spend mana: no life paid or damage dealt (Mana Confluence, a
    /// painland), no counter put on or taken off (Wall of Roots, Gemstone
    /// Mine) and nothing sacrificed (Treasure), any of which can trigger
    /// or end a creature. One of an ability the engine can't read can't
    /// be told to.
    pub fn mana_activation_only_taps(&self, a: &ManaActivation) -> bool {
        if a.sacrifices.is_some() {
            return false;
        }
        match a.ability {
            Ability::Intrinsic(_) => true,
            Ability::Unread(_) | Ability::Granted { .. } => {
                self.mana_def(a.source, a.ability).is_some_and(|d| {
                    d.life == 0
                        && d.damage_to_you == 0
                        && d.counter.is_none()
                        && d.remove_counter.is_none()
                        && !d.sacrificed_when_none
                        && d.sacrifice.is_none()
                })
            }
            Ability::Keyword(_) | Ability::Static(_) => false,
        }
    }

    /// Whether this mana activation's ability adds mana for each permanent
    /// a filter matches and `other` is one of them (Gaea's Cradle and a
    /// creature): mana counted as it is activated (CR 608.2h, 605.3b), so
    /// `other` leaving would add less. Only that ability: an intrinsic {G}
    /// the same land has (CR 305.6) counts nothing.
    pub fn mana_counts(&self, a: &ManaActivation, other: ObjectId) -> bool {
        let Some(def) = self.mana_def(a.source, a.ability) else {
            // zero: an intrinsic mana ability adds one mana, whatever leaves.
            return false;
        };
        let all = self.characteristics();
        let (Some(chars), Some(seen)) = (all.get(&a.source), all.get(&other)) else {
            return false;
        };
        let mut one = BTreeMap::new();
        one.insert(other, seen.clone());
        match &def.adds {
            m::Adds::ForEach { filter, .. } => self.count(filter, a.source, chars, &one) > 0,
            // zero: any other mana ability adds what it adds, whatever leaves.
            _ => false,
        }
    }

    /// Whether a mana activation's ability adds mana for each permanent a
    /// filter matches (Gaea's Cradle), so that what it adds changes with
    /// the battlefield (CR 608.2h, 605.3b).
    pub fn mana_counts_any(&self, a: &ManaActivation) -> bool {
        // zero: an intrinsic land's mana ability counts nothing (CR 305.6).
        self.mana_def(a.source, a.ability)
            .is_some_and(|m| matches!(m.adds, m::Adds::ForEach { .. }))
    }

    /// The mana in `p`'s pool that may pay what they are paying now: all
    /// of it that may pay for anything, and the held mana that may pay for
    /// the spell or ability, if that is what they pay for (CR 106.6).
    pub fn spendable(&self, p: PlayerId) -> ManaPool {
        let mut out = self.player(p).pool;
        if let Waiting::Paying {
            player,
            spell,
            paying,
            ..
        } = &self.waiting
        {
            if *player == p {
                out.add_all(&self.held_toward(p, *spell, *paying));
            }
        }
        out
    }

    /// Whether the mana this activation makes may pay what its activator
    /// is paying now: any mana not made to be spent only on some things,
    /// and mana that is, only toward a spell or ability it may pay for
    /// (CR 106.6).
    pub fn mana_spends_here(&self, a: &ManaActivation) -> bool {
        let Some(only) = self
            .mana_def(a.source, a.ability)
            .and_then(|d| d.spend_only.clone())
        else {
            return true;
        };
        let Waiting::Paying { spell, paying, .. } = &self.waiting else {
            return false;
        };
        let Some(chars) = self.paying_chars(*spell, *paying) else {
            return false;
        };
        let chosen = match only.of_chosen() {
            false => None,
            true => match self
                .battlefield
                .objects
                .get(&a.source)
                .and_then(|o| o.chosen_type.clone())
            {
                Some(t) => Some(t),
                // Activated, it refuses by name.
                None => return true,
            },
        };
        SpendKey { only, chosen }.admits(&chars, *paying, self.paying_of_permanent(*paying))
    }

    /// The counter a mana ability takes off its source as its cost.
    pub fn mana_removes(&self, a: &ManaActivation) -> Option<Counter> {
        self.mana_def(a.source, a.ability)?.remove_counter.clone()
    }

    /// The counter a mana ability puts on its source as its cost.
    pub fn mana_counter(&self, a: &ManaActivation) -> Option<Counter> {
        self.mana_def(a.source, a.ability)?.counter.clone()
    }

    /// The definition of `holder`'s mana ability `ability`: its own text's,
    /// or the text of the static that grants it (`Ability::Granted`).
    /// `None` for an intrinsic one (CR 305.6), which has none.
    pub(super) fn mana_def(&self, holder: ObjectId, ability: Ability) -> Option<&m::ManaAbility> {
        match ability {
            Ability::Unread(n) => {
                let card = self.permanents.get(&holder)?.card;
                self.known(card)?.runs.as_ref().ok()?.mana.get(&n)
            }
            Ability::Granted { from, n } => self.granted_mana(from, n),
            Ability::Intrinsic(_) | Ability::Keyword(_) | Ability::Static(_) => None,
        }
    }

    /// Whether one of a card's alternative costs from a hand pays life
    /// (CR 118.9, 119.4: Snuff Out's 4), before any game.
    pub fn alternative_pays_life(text: &CardText) -> bool {
        known(text.clone()).runs.as_ref().is_ok_and(|r| {
            r.alternatives
                .values()
                .any(|a| a.from == lower::CastFrom::Hand && a.other.life > 0)
        })
    }

    /// Whether the engine offers a card's overload cost (CR 702.96a),
    /// before any game: one it can't pay or whose text it can't change is
    /// carried and never offered.
    pub fn overloads(text: &CardText) -> bool {
        known(text.clone())
            .runs
            .as_ref()
            .is_ok_and(|r| r.overload.is_some())
    }

    /// Whether the engine offers a card's own warp cost (CR 702.185a),
    /// before any game: one it can't pay is carried and never offered.
    pub fn warps(text: &CardText) -> bool {
        known(text.clone()).runs.as_ref().is_ok_and(|r| {
            r.alternatives
                .values()
                .any(|a| a.mark == lower::Mark::Warped)
        })
    }

    /// The zones a card may be cast from by its alternative costs (CR
    /// 118.9), when, and whether the cost is one a cast's line always
    /// names, evoke's, overload's or web-slinging's (CR 702.74a,
    /// 702.96a, 702.188a), before any game.
    pub fn alternatives_of(text: &CardText) -> Vec<(lower::CastFrom, lower::CastWhen, bool)> {
        match &known(text.clone()).runs {
            Ok(r) => r
                .alternatives
                .iter()
                .map(|(n, a)| {
                    let overload = r.overload.as_ref().is_some_and(|(k, _)| k == n);
                    let named = r.named_alternatives.contains(n);
                    (
                        a.from,
                        a.when,
                        a.mark != lower::Mark::Plain || overload || named,
                    )
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Whether a cast of a card from its owner's graveyard exiles cards
    /// from that graveyard as its cost (CR 601.2h), before any game: Flash
    /// of Insight's flashback "Exile X blue cards from your graveyard", or
    /// an additional cost that does beside the card's own permission.
    /// Coffin Purge's flashback, {B} alone, doesn't.
    pub fn graveyard_cast_exiles(text: &CardText) -> bool {
        let exiles = |o: &lower::OtherCosts| {
            o.cards
                .as_ref()
                .is_some_and(|c| c.how == lower::PaidWith::ExileFromGraveyard)
        };
        known(text.clone()).runs.as_ref().is_ok_and(|r| {
            r.alternatives
                .values()
                .any(|a| a.from == lower::CastFrom::Graveyard && exiles(&a.other))
                || (!r.from_graveyard.is_empty()
                    && r.additional.as_ref().is_some_and(|a| exiles(&a.other)))
        })
    }

    /// Whether the engine runs a card, before any game: the refusal if
    /// not.
    pub fn runs(text: &CardText) -> Result<(), Unrunnable> {
        known(text.clone())
            .runs
            .as_ref()
            .map(|_| ())
            .map_err(Clone::clone)
    }

    /// The abilities a card carries that nothing offers, before any game
    /// (`Game::dormant`).
    pub fn dormant_of(text: &CardText) -> Vec<String> {
        match &known(text.clone()).runs {
            Ok(r) => r.dormant.clone(),
            Err(_) => Vec::new(),
        }
    }

    /// Whether the engine offers a card's embalm or eternalize from its
    /// owner's graveyard (CR 702.128a, 702.129a), before any game.
    pub fn copies_from_graveyard(text: &CardText) -> bool {
        known(text.clone())
            .runs
            .as_ref()
            .is_ok_and(|r| r.graveyard_copy.is_some())
    }

    /// Whether the engine offers an activated ability of a card from its
    /// owner's graveyard (CR 113.6m), its only one, with no activated
    /// ability of it elsewhere but a mana ability, before any game: a line
    /// activating such a card's ability can be only that one.
    pub fn activates_only_from_graveyard(text: &CardText) -> bool {
        known(text.clone())
            .runs
            .as_ref()
            .is_ok_and(|r| r.graveyard_abilities.len() == 1 && r.activated.is_empty())
    }

    /// The Oracle text of each activated ability the engine runs that
    /// functions only in its card's owner's hand, discarding it (CR
    /// 113.6m), by its index, before any game.
    pub fn hand_ability_texts(text: &CardText) -> Vec<(u16, String)> {
        match &known(text.clone()).runs {
            Ok(r) => r
                .hand_abilities
                .keys()
                .map(|n| {
                    let line = r
                        .lowered
                        .unread_text
                        .get(*n as usize)
                        .expect("every ability lowered has its text");
                    (*n, line.clone())
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// How many cards a card's buyback discards (CR 702.27a), before any
    /// game: `None` with no buyback, or one discarding none.
    pub fn buyback_discards(text: &CardText) -> Option<u32> {
        let known = known(text.clone());
        let (_, other) = known.runs.as_ref().ok()?.buyback.as_ref()?;
        other
            .cards
            .as_ref()
            .filter(|c| c.how == lower::PaidWith::Discard)
            .map(|c| match c.count {
                lower::CardCount::N(n) => n,
                lower::CardCount::X => {
                    unreachable!("buyback's discards are a number (`lower::buyback`)")
                }
            })
    }

    /// Whether a card's additional cost exiles cards (CR 601.2h), as
    /// Skeletal Scrying's "exile X cards from your graveyard", before any
    /// game, or why the engine can't run the card.
    pub fn additional_exiles(text: &CardText) -> Result<bool, Unrunnable> {
        let known = known(text.clone());
        let runs = known.runs.as_ref().map_err(Clone::clone)?;
        Ok(runs.additional.as_ref().is_some_and(|more| {
            more.other.cards.as_ref().is_some_and(|c| {
                matches!(
                    c.how,
                    lower::PaidWith::ExileFromGraveyard | lower::PaidWith::ExileFromHand
                )
            })
        }))
    }

    /// Whether a card's own ability lets it be cast from its graveyard,
    /// before any game (CR 601.3, 113.6f), or why the engine can't run
    /// the card.
    pub fn casts_from_graveyard(text: &CardText) -> Result<bool, Unrunnable> {
        known(text.clone())
            .runs
            .as_ref()
            .map(|r| !r.from_graveyard.is_empty())
            .map_err(Clone::clone)
    }

    /// Whether `p` may begin to cast a card of theirs from their graveyard
    /// by this permission now: Gravecrawler's Zombie counted among the
    /// permanents `p` controls by what each is (CR 601.3).
    pub(super) fn permits_from_graveyard(&self, p: PlayerId, g: &lower::FromGraveyard) -> bool {
        match g {
            lower::FromGraveyard::Always => true,
            lower::FromGraveyard::WhileYouControl(c) => self.controls(p, c),
        }
    }

    /// Whether `p` controls as many permanents as `c` counts, each by what
    /// it is: a condition of a card's own, read with no permanent its
    /// source (Gravecrawler's Zombie, Snuff Out's Swamp).
    pub(super) fn controls(&self, p: PlayerId, c: &model::YouControl) -> bool {
        let n = self
            .characteristics()
            .values()
            .filter(|ch| ch.controller == p && c.any_of.iter().any(|f| f.matches_card(ch)))
            .count();
        c.count.holds(n as u32)
    }

    /// The zones a known card may be cast from by its alternative costs
    /// (CR 118.9).
    pub fn alternatives(&self, c: CardId) -> Vec<lower::CastFrom> {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(r)) => r.alternatives.values().map(|a| a.from).collect(),
            _ => Vec::new(),
        }
    }

    /// Why the engine never offers any of this card's activated abilities
    /// other than mana abilities: the first it can't run, or `None` if it
    /// runs one of them (or has none).
    pub fn activation_refusal(&self, c: CardId) -> Option<Unrunnable> {
        match &self.known(c)?.runs {
            Err(r) => Some(r.clone()),
            Ok(runs) if runs.activated.values().any(Result::is_ok) => None,
            Ok(runs) => runs.activated.values().find_map(|a| a.clone().err()),
        }
    }

    /// This card's activated abilities the engine can't run, by their
    /// index among its unread abilities, each with why.
    pub fn refused_activations(&self, c: CardId) -> Vec<(u16, Unrunnable)> {
        match self.known(c).map(|k| &k.runs) {
            Some(Ok(runs)) => runs
                .activated
                .iter()
                .filter_map(|(n, a)| Some((*n, a.clone().err()?)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// CR 117.1a, 304.1, 702.8a: an instant, or a card with flash.
    pub(super) fn instant_speed(&self, entry: &Known) -> bool {
        match &entry.runs {
            Ok(r) => r.flash || r.lowered.chars.is(CardType::Instant),
            Err(_) => type_words(&entry.text.type_line).any(|w| w == "Instant"),
        }
    }

    /// Every mana ability `p` can activate now, once for each choice of
    /// mana it gives and each way to pay its mana cost from the pool.
    pub(super) fn mana_activations(&self, p: PlayerId) -> Vec<ManaActivation> {
        let pool = self.player(p).pool;
        self.mana_options(p)
            .into_iter()
            .filter(|a| pool.contains(&a.pays))
            .collect()
    }

    /// The mana abilities `p` could activate with enough mana in their
    /// pool: every way to pay each one's mana cost from any mana, so a
    /// payment can be planned before the mana it spends is made.
    pub fn mana_options(&self, p: PlayerId) -> Vec<ManaActivation> {
        let player = self.player(p);
        let began = player.turn_began;
        let mut out = Vec::new();
        let all = self.characteristics();
        let locked = self.locked_out(p, &all).sources;
        for (id, chars) in &all {
            let id = *id;
            // CR 605.1a: a mana ability is an activated ability, which
            // Grand Abolisher's restriction reaches.
            if chars.controller != p || locked.iter().any(|t| chars.is(*t)) {
                continue;
            }
            let perm = &self.permanents[&id];
            // CR 302.6, 702.10c: a creature's {T} ability needs it
            // controlled since its controller's most recent turn began.
            let sick = chars.is(CardType::Creature)
                && !chars.abilities.contains(&Ability::Keyword(Keyword::Haste))
                && !self.hasty.contains(&perm.card)
                && began.is_none_or(|t| perm.since >= t);
            let runs = self.known(perm.card).and_then(|k| k.runs.as_ref().ok());
            for ability in &chars.abilities {
                let (tap, life, mana, options, sacrifice, tap_others) = match ability {
                    // CR 305.6.
                    Ability::Intrinsic(t) => (
                        true,
                        0,
                        None,
                        vec![ManaPool::of([Mana::of(*t)])],
                        None,
                        None,
                    ),
                    Ability::Unread(_) | Ability::Granted { .. } => {
                        let a = match ability {
                            Ability::Unread(n) => match runs.and_then(|r| r.mana.get(n)) {
                                // CR 602.5b.
                                Some(a) if a.once_per_turn && self.used.contains(&(id, *n)) => {
                                    continue
                                }
                                Some(a) => a,
                                None => continue,
                            },
                            // CR 113.10, 113.7: granted, it is the land's
                            // ability and the land its source; its text is
                            // read from the static's source.
                            // One that isn't a mana ability is a granted
                            // triggered or activated ability
                            // (`granted_triggered`, `granted_activated`).
                            Ability::Granted { from, n } => match self.granted_mana(*from, *n) {
                                Some(a) => a,
                                None => continue,
                            },
                            _ => unreachable!("matched above"),
                        };
                        // CR 602.5; CR 118.3: a counter it hasn't can't be
                        // removed.
                        if !a
                            .only_if
                            .iter()
                            .all(|c| self.only_if_holds(c, p, id, chars))
                            || a.remove_counter
                                .as_ref()
                                .is_some_and(|c| self.counters_on(id, c) == 0)
                        {
                            continue;
                        }
                        (
                            a.tap,
                            a.life,
                            a.mana.as_ref(),
                            a.options(
                                self.battlefield
                                    .objects
                                    .get(&id)
                                    .and_then(|o| o.chosen_color),
                                player.identity.as_deref(),
                                player.lands_played > 0,
                                |f| self.count(f, id, chars, &all),
                                |f| {
                                    // Refused only as it is activated (`activate`).
                                    self.could_produce(
                                        f,
                                        id,
                                        chars,
                                        &all,
                                        &[(id, *ability)],
                                        &std::cell::RefCell::default(),
                                    )
                                },
                                player.pool.plus(&player.held()),
                            ),
                            a.sacrifice.as_ref(),
                            a.tap_others.as_ref(),
                        )
                    }
                    Ability::Keyword(_) | Ability::Static(_) => continue,
                };
                // CR 118.3, 119.4.
                if tap && (perm.tapped || sick) || life > 0 && player.life < life as i32 {
                    continue;
                }
                // Each exact way any mana pays its cost.
                let ways = match mana {
                    None => vec![ManaPool::default()],
                    Some(cost) => {
                        let n = cost.generic + 2 * cost.shards.len() as u32;
                        cost.payments(&ManaPool::of(
                            Mana::ALL
                                .iter()
                                .flat_map(|m| std::iter::repeat_n(*m, n as usize)),
                        ))
                    }
                };
                // CR 701.21a: each permanent it could sacrifice.
                let sacrificed: Vec<Option<ObjectId>> = match sacrifice {
                    None => vec![None],
                    Some(m::Sacrifice::Itself) => vec![Some(id)],
                    Some(m::Sacrifice::One(f)) => {
                        self.sacrificable(p, f).into_iter().map(Some).collect()
                    }
                };
                // CR 605.1b, 605.4a: the triggered mana abilities a
                // permanent tapped for mana triggers add theirs with it.
                let extra = if tap {
                    self.tapped_for_mana(id, &all)
                } else {
                    ManaPool::default()
                };
                // CR 601.2h, 701.26a: each set of untapped permanents it
                // could tap, none if there are too few to pay it.
                let tapped: Vec<Taps> = match tap_others {
                    None => vec![Taps::default()],
                    Some(t) => {
                        let can: Vec<ObjectId> = self
                            .untapped_matching(p, id, chars, &t.filter, &all)
                            .into_iter()
                            .filter(|o| !(tap && *o == id))
                            .collect();
                        subsets(&can, t.n as usize)
                            .iter()
                            .map(|s| Taps::of(s))
                            .collect()
                    }
                };
                // CR 106.6: a doubling doubles the mana its cost left, so
                // each way of paying takes its own out; one the pool can't
                // pay yet isn't offered, since what it would double isn't
                // there to plan with.
                let doubles = self
                    .mana_def(id, *ability)
                    .is_some_and(|d| d.adds == m::Adds::EachTypeUnspent);
                let mut seen = BTreeSet::new();
                for options_adds in options {
                    for pays in &ways {
                        let mut adds = options_adds;
                        if doubles {
                            if !player.pool.contains(pays) {
                                continue;
                            }
                            adds = adds.minus(pays);
                        }
                        adds.add_all(&extra);
                        for sacrifices in &sacrificed {
                            for taps in &tapped {
                                if seen.insert((adds, *pays, *sacrifices, *taps)) {
                                    out.push(ManaActivation {
                                        source: id,
                                        ability: *ability,
                                        adds,
                                        pays: *pays,
                                        sacrifices: *sacrifices,
                                        taps_source: tap,
                                        taps: *taps,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// The types of mana the permanents `filter` matches, read from
    /// `source`, could produce now (CR 106.7): what each of their mana
    /// abilities would add if it resolved, its costs and the limits on
    /// activating it not looked at, and with its own replacement (River
    /// of Tears's "instead") applied. `asking` holds the abilities whose
    /// answer this is part of: one already asking adds nothing by being
    /// asked again, so two Reflecting Pools alone produce none (CR 106.7:
    /// "no type of mana can be defined this way"). A permanent that adds
    /// mana by an ability the engine doesn't read as a mana ability puts
    /// its refusal in `unread`, for an activation to refuse with.
    pub(super) fn could_produce(
        &self,
        filter: &Filter,
        source: ObjectId,
        source_chars: &Chars,
        all: &BTreeMap<ObjectId, Chars>,
        asking: &[(ObjectId, Ability)],
        unread: &std::cell::RefCell<Option<Rejected>>,
    ) -> BTreeSet<Mana> {
        let mut out = BTreeSet::new();
        for (o, c) in all {
            let seen = Seen {
                id: *o,
                chars: c,
                source,
                source_chars,
                source_attached_to: self.battlefield.objects[&source].attached_to,
                source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
                token: self.battlefield.objects[o].token,
                counters: &self.battlefield.objects[o].counters,
                tapped: self.permanents.get(o).map(|p| p.tapped),
                attacking: self.battlefield.attacking.contains(o),
                blocking: self.battlefield.blocking.contains(o),
                source_defending: self.defending(source),
            };
            if !filter.matches(&seen) {
                continue;
            }
            // Its triggered or other abilities that add mana count too
            // (CR 106.7: "an ability of that permanent"), and the engine
            // reads only its mana abilities' mana: what it adds is refused
            // by name, should the answer read it.
            let card = self.permanents[o].card;
            if let Some(k) = self.known(card).filter(|k| k.adds_mana_otherwise) {
                unread
                    .borrow_mut()
                    .get_or_insert_with(|| Rejected::Refused {
                        card: k.text.name.clone(),
                        refusal: Unrunnable::new(
                            "could produce mana by an ability not a mana ability",
                            "adds mana by an ability the engine doesn't read as a mana \
                         ability, and another reads the types of mana it could \
                         produce (CR 106.7)",
                        ),
                    });
            }
            let controller = self.player(c.controller);
            for ability in &c.abilities {
                if let Ability::Intrinsic(t) = ability {
                    out.insert(Mana::of(*t));
                    continue;
                }
                if asking.contains(&(*o, *ability)) {
                    continue;
                }
                let Some(a) = self.mana_def(*o, *ability) else {
                    continue;
                };
                let mut deeper = asking.to_vec();
                deeper.push((*o, *ability));
                let options = a.options(
                    self.battlefield
                        .objects
                        .get(o)
                        .and_then(|ob| ob.chosen_color),
                    controller.identity.as_deref(),
                    controller.lands_played > 0,
                    |f| self.count(f, *o, c, all),
                    |f| self.could_produce(f, *o, c, all, &deeper, unread),
                    controller.pool.plus(&controller.held()),
                );
                out.extend(
                    options
                        .iter()
                        .flat_map(|pool| Mana::ALL.into_iter().filter(|m| pool.get(*m) > 0)),
                );
            }
        }
        out
    }

    /// The `n`th mana ability `from`'s rules text grants (`Ability::Granted`).
    pub(super) fn granted_mana(&self, from: ObjectId, n: u16) -> Option<&m::ManaAbility> {
        let card = self.permanents.get(&from)?.card;
        self.known(card)?.runs.as_ref().ok()?.granted_mana.get(&n)
    }

    /// The untapped permanents `p` controls that `filter` matches, read
    /// from `source`.
    pub(super) fn untapped_matching(
        &self,
        p: PlayerId,
        source: ObjectId,
        source_chars: &Chars,
        filter: &Filter,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> Vec<ObjectId> {
        all.iter()
            .filter(|(o, c)| {
                c.controller == p
                    && !self.permanents[*o].tapped
                    && filter.matches(&Seen {
                        id: **o,
                        chars: c,
                        source,
                        source_chars,
                        source_attached_to: self.battlefield.objects[&source].attached_to,
                        source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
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

    /// The mana the triggered mana abilities on the battlefield add when
    /// `id` is tapped for mana (CR 106.12a, 605.1b), each read from its
    /// own source: Wild Growth's {G} for the land it enchants.
    pub(super) fn tapped_for_mana(
        &self,
        id: ObjectId,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> ManaPool {
        let mut extra = ManaPool::default();
        for (src, chars) in all {
            let Some(runs) = self
                .known(self.permanents[src].card)
                .and_then(|k| k.runs.as_ref().ok())
            else {
                continue;
            };
            for (n, t) in &runs.mana_triggers {
                let seen = Seen {
                    id,
                    chars: &all[&id],
                    source: *src,
                    source_chars: chars,
                    source_attached_to: self.battlefield.objects[src].attached_to,
                    source_chosen: self.battlefield.objects[src].chosen_type.as_ref(),
                    token: self.battlefield.objects[&id].token,
                    counters: &self.battlefield.objects[&id].counters,
                    tapped: self.permanents.get(&id).map(|p| p.tapped),
                    attacking: self.battlefield.attacking.contains(&id),
                    blocking: self.battlefield.blocking.contains(&id),
                    source_defending: self.defending(*src),
                };
                if chars.abilities.contains(&Ability::Unread(*n)) && t.tapped.matches(&seen) {
                    extra.add_all(&t.adds);
                }
            }
        }
        extra
    }

    /// Whether the source's controller controls as many permanents as the
    /// condition counts, read from the source.
    pub(super) fn you_control(
        &self,
        c: &model::YouControl,
        source: ObjectId,
        source_chars: &Chars,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> bool {
        let n = all
            .iter()
            .filter(|(o, ch)| {
                ch.controller == source_chars.controller
                    && c.any_of.iter().any(|f| {
                        f.matches(&Seen {
                            id: **o,
                            chars: ch,
                            source,
                            source_chars,
                            source_attached_to: self.battlefield.objects[&source].attached_to,
                            source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
                            token: self.battlefield.objects[*o].token,
                            counters: &self.battlefield.objects[*o].counters,
                            tapped: self.permanents.get(*o).map(|p| p.tapped),
                            attacking: self.battlefield.attacking.contains(*o),
                            blocking: self.battlefield.blocking.contains(*o),
                            source_defending: self.defending(source),
                        })
                    })
            })
            .count();
        c.count.holds(n as u32)
    }

    /// Whether this card in a graveyard is the object a discard put there
    /// this turn (CR 400.7, 702.187b).
    pub(super) fn discarded_this_turn(&self, card: CardId) -> bool {
        self.discarded_to_graveyard
            .get(&card)
            .is_some_and(|s| self.graveyard_stamps.get(&card) == Some(s))
    }

    /// Whether an "Activate only if" lets `p` begin to activate the
    /// ability of `source` now (CR 602.5).
    pub(super) fn only_if_holds(
        &self,
        c: &lower::OnlyIf,
        p: PlayerId,
        source: ObjectId,
        source_chars: &Chars,
    ) -> bool {
        match c {
            lower::OnlyIf::CitysBlessing => self.player(p).citys_blessing,
            lower::OnlyIf::OpponentLostLife => self.opponent_lost_life(p),
            // A hidden card in a graveyard is still a card there.
            lower::OnlyIf::CardsInYourGraveyard(count) => {
                count.holds(self.player(p).graveyard.len() as u32)
            }
            lower::OnlyIf::OpponentControlsMore(filter) => {
                let all = self.characteristics();
                let controls = |q: PlayerId| {
                    let theirs = all
                        .iter()
                        .filter(|(_, ch)| ch.controller == q)
                        .map(|(o, ch)| (*o, ch.clone()))
                        .collect();
                    self.count(filter, source, source_chars, &theirs)
                };
                let mine = controls(p);
                (0..self.players.len())
                    .map(|q| PlayerId(q as u8))
                    .filter(|q| *q != p)
                    .any(|q| controls(q) > mine)
            }
            lower::OnlyIf::YouControl(c) => {
                self.you_control(c, source, source_chars, &self.characteristics())
            }
            lower::OnlyIf::EnteredThisTurn => self.permanents[&source].entered == self.turn,
        }
    }

    /// How many permanents `filter` matches, read from `source` (CR 608.2h).
    pub(super) fn count(
        &self,
        filter: &Filter,
        source: ObjectId,
        source_chars: &Chars,
        all: &BTreeMap<ObjectId, Chars>,
    ) -> u32 {
        all.iter()
            .filter(|(o, c)| {
                filter.matches(&Seen {
                    id: **o,
                    chars: c,
                    source,
                    source_chars,
                    source_attached_to: self.battlefield.objects[&source].attached_to,
                    source_chosen: self.battlefield.objects[&source].chosen_type.as_ref(),
                    token: self.battlefield.objects[*o].token,
                    counters: &self.battlefield.objects[*o].counters,
                    tapped: self.permanents.get(*o).map(|p| p.tapped),
                    attacking: self.battlefield.attacking.contains(*o),
                    blocking: self.battlefield.blocking.contains(*o),
                    source_defending: self.defending(source),
                })
            })
            .count() as u32
    }

    /// The payments toward a spell's or ability's mana, less a mana
    /// ability that would sacrifice a permanent the rest of its cost needs:
    /// that cost could then not be paid, and the whole activation or cast
    /// would be reversed (CR 601.2h, 734.1), so it is never begun.
    pub(super) fn payments_toward(
        &self,
        p: PlayerId,
        spell: CardId,
        paying: Paying,
        owed: &ManaCost,
    ) -> Vec<Payment> {
        let held = self.held_toward(p, spell, paying);
        let mut out = self.payments_from(p, &self.payable_as(p, spell, paying, owed), held);
        if let Paying::Spell { convoking, .. } = paying {
            // CR 601.2g–h: the mana abilities come before the cost is paid,
            // and a creature tapped for convoke is paying it.
            if convoking {
                out.retain(|pay| !matches!(pay, Payment::Mana(_)));
            }
            let cancel = out.pop();
            out.extend(self.convoke_payments(p, spell, owed));
            out.extend(cancel);
        }
        if let Some((count, filter)) = self.sacrifice_owed(spell, paying) {
            let legal = self.sacrificable(p, &filter);
            if legal.len() <= count as usize {
                out.retain(|pay| {
                    !matches!(pay, Payment::Mana(m)
                        if m.sacrifices.is_some_and(|o| legal.contains(&o)))
                });
            }
        }
        // CR 702.180b, 601.2g–h: nor tap or sacrifice the creature chosen
        // for a harmonize cost.
        if let (Paying::Spell { .. }, Some(o)) = (paying, self.harmonized.get(&spell)) {
            out.retain(|pay| {
                let Payment::Mana(m) = pay else { return true };
                !((m.taps_source && m.source == *o)
                    || m.taps.ids().contains(o)
                    || m.sacrifices == Some(*o))
            });
        }
        // CR 601.2g, 118.3: mana is made before the rest is paid, so a
        // mana ability may not tap what the cost then must: Volrath's
        // Gardens's creature, its {2} paid by the Birds of Paradise.
        if let Some((need, filter)) = self.taps_owed(spell, paying) {
            let legal = self.tappable(p, &filter);
            out.retain(|pay| {
                let Payment::Mana(m) = pay else { return true };
                let left: Vec<ObjectId> = legal
                    .iter()
                    .filter(|o| !((m.taps_source && **o == m.source) || m.taps.ids().contains(o)))
                    .copied()
                    .collect();
                self.enough_to_tap(&left, need)
            });
        }
        out
    }

    /// Each untapped creature `p` controls that may be tapped for
    /// `spell`'s convoke, with each symbol of `owed` it may pay (CR
    /// 702.51a). Tapping one isn't a {T} cost, so a creature that came
    /// under its controller's control this turn may (CR 302.6). A face-down
    /// spell has no convoke (CR 708.2).
    pub(super) fn convoke_payments(
        &self,
        p: PlayerId,
        spell: CardId,
        owed: &ManaCost,
    ) -> Vec<Payment> {
        let face_down = self.stack.iter().any(
            |o| matches!(o, StackObject::Spell { card, via: Via::FaceDown, .. } if *card == spell),
        );
        if face_down || !self.runs_of(spell).convoke {
            return Vec::new();
        }
        // CR 702.180b: harmonize's creature is tapped for that cost.
        let harmonizing = self.harmonized.get(&spell);
        self.characteristics()
            .iter()
            .filter(|(o, c)| {
                c.controller == p
                    && c.is(CardType::Creature)
                    && !self.permanents[*o].tapped
                    && harmonizing != Some(*o)
            })
            .flat_map(|(o, c)| {
                owed.convoked(&c.colors)
                    .into_iter()
                    .map(|(pays, _)| Payment::Convoke(*o, pays))
            })
            .collect()
    }

    /// The permanents the rest of a spell's or ability's cost taps, once
    /// its mana is paid.
    pub(super) fn taps_owed(
        &self,
        spell: CardId,
        paying: Paying,
    ) -> Option<(lower::Tapping, Filter)> {
        match paying {
            // Both, which the payment refuses by name, hold back nothing.
            Paying::Spell { .. } => self.spell_taps(spell).ok().flatten(),
            Paying::Ability => self.ability_taps(),
            Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion => None,
        }
    }

    /// The mana that may pay what is owed: with "mana of any type can be
    /// spent", its symbols by mana of any type, and with a permanent's "you
    /// may spend mana as though it were mana of any color to cast" spells
    /// of the spell's type, its coloured symbols by mana of any type. That
    /// changes how the cost may be paid, not the cost (CR 118.14, 609.4b).
    pub(super) fn payable_as(
        &self,
        p: PlayerId,
        spell: CardId,
        paying: Paying,
        owed: &ManaCost,
    ) -> ManaCost {
        let any_type = matches!(paying, Paying::Spell { .. })
            && matches!(self.stack.back(),
                Some(StackObject::Spell { card, any_type: true, .. }) if *card == spell);
        if any_type {
            owed.spent_as_any_type()
        } else if matches!(paying, Paying::Spell { .. }) && self.spends_as_any_color(p, spell) {
            owed.spent_as_any_color()
        } else {
            owed.clone()
        }
    }

    /// Whether a permanent of `p`'s lets them spend mana as though it were
    /// mana of any color to cast `spell` (CR 609.4b). A spell whose
    /// characteristics are unknown is paid for as printed: that can only
    /// find fewer payments, never a wrong one.
    pub(super) fn spends_as_any_color(&self, p: PlayerId, spell: CardId) -> bool {
        self.spell_chars(spell).is_some_and(|c| {
            c.types
                .iter()
                .any(|t| self.you_have(p, ForYou::SpendAsAnyColorToCast(*t)))
        })
    }

    /// The permanents the rest of a spell's or ability's cost sacrifices,
    /// once its mana is paid.
    pub(super) fn sacrifice_owed(&self, spell: CardId, paying: Paying) -> Option<(u32, Filter)> {
        match paying {
            Paying::Spell { .. } => self.other_costs(spell).sacrifice,
            Paying::Ability => self.ability_sacrifice(),
            Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion => None,
        }
    }

    /// What the activated ability on top of the stack, being activated,
    /// sacrifices besides its source (CR 602.2b).
    pub(super) fn ability_sacrifice(&self) -> Option<(u32, Filter)> {
        let Some(StackObject::Ability {
            source,
            object,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        match self.activated_def(*source, *ability) {
            Some(def) => def.cost.sacrifice_others.as_ref().map(|(n, f)| {
                let Some(object) = object else {
                    unreachable!("only a permanent's ability sacrifices others")
                };
                (*n, f.other_than(*object))
            }),
            // Cycling's, embalm's, eternalize's and a graveyard ability's
            // costs are no permanents (`lower::activated`).
            None if self.card_ability_elsewhere(*source, *ability) => None,
            None => unreachable!("only an ability that runs is activated"),
        }
    }

    /// What the activated ability on top of the stack, being activated,
    /// taps besides its source (CR 602.2b).
    pub(super) fn ability_taps(&self) -> Option<(lower::Tapping, Filter)> {
        let Some(StackObject::Ability {
            source,
            object,
            ability,
            ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        match self.activated_def(*source, *ability) {
            Some(def) => def.cost.tap_others.as_ref().map(|(n, f)| {
                let Some(object) = object else {
                    unreachable!("only a permanent's ability taps others")
                };
                (*n, f.other_than(*object))
            }),
            // Cycling's, embalm's, eternalize's and a graveyard ability's
            // costs are no permanents (`lower::activated`).
            None if self.card_ability_elsewhere(*source, *ability) => None,
            None => unreachable!("only an ability that runs is activated"),
        }
    }

    /// What the activated ability on top of the stack, being activated,
    /// returns to its owner's hand (CR 602.2b).
    pub(super) fn ability_return(&self) -> Option<(u32, Filter)> {
        let Some(StackObject::Ability {
            source, ability, ..
        }) = self.stack.back()
        else {
            unreachable!("an ability being activated is on top of the stack")
        };
        match self.activated_def(*source, *ability) {
            Some(def) => def.cost.return_others.clone(),
            // Cycling's cost discards, and returns nothing (CR 702.29a);
            // embalm's and eternalize's exile the card (CR 702.128a,
            // 702.129a); one from a graveyard costs mana alone.
            None if self.card_ability_elsewhere(*source, *ability) => None,
            None => unreachable!("only an ability that runs is activated"),
        }
    }

    /// The payments of what a spell or ability doesn't pay for: a cost
    /// "unless", an X paid as an instruction resolves, an attack's. Mana
    /// made to be spent only on a spell or an ability can't pay them (CR
    /// 106.6).
    pub(super) fn payments(&self, p: PlayerId, owed: &ManaCost) -> Vec<Payment> {
        self.payments_from(p, owed, ManaPool::default())
    }

    /// The payments from `p`'s pool and `held`, the mana in it that may be
    /// spent only on some things, and may on this (CR 106.6).
    pub(super) fn payments_from(
        &self,
        p: PlayerId,
        owed: &ManaCost,
        held: ManaPool,
    ) -> Vec<Payment> {
        let mut out: Vec<Payment> = self
            .mana_activations(p)
            .into_iter()
            .map(Payment::Mana)
            .collect();
        let player = self.player(p);
        for (cost, life) in owed.life_options() {
            // CR 119.4.
            if life > 0 && player.life < life as i32 {
                continue;
            }
            let mut pool = player.pool;
            pool.add_all(&held);
            for spent in cost.payments(&pool) {
                let pay = match life {
                    0 => Payment::Spend(spent),
                    _ => Payment::SpendPayingLife(spent, life),
                };
                if !out.contains(&pay) {
                    out.push(pay);
                }
            }
        }
        out.push(Payment::Cancel);
        out
    }

    /// What a spell being cast, or the source of an ability being
    /// activated, is to the mana that may be spent only on some (CR 106.6,
    /// 113.7a); `None` for a special action's cost, which neither is, and
    /// for a hidden card.
    pub(super) fn paying_chars(&self, spell: CardId, paying: Paying) -> Option<Chars> {
        match paying {
            Paying::Spell { .. } => self.spell_chars(spell),
            Paying::Ability => match self.stack.back() {
                Some(StackObject::Ability { source, object, .. }) => {
                    self.source_chars(*source, *object)
                }
                _ => unreachable!("an ability being activated is on top of the stack"),
            },
            Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion => None,
        }
    }

    /// Whether what is being paid for is an ability activated from a
    /// permanent, which it stays if its cost sacrificed that permanent
    /// (CR 113.7a), not one activated from a hand or graveyard (CR 109.2).
    fn paying_of_permanent(&self, paying: Paying) -> bool {
        matches!(
            (paying, self.stack.back()),
            (
                Paying::Ability,
                Some(StackObject::Ability {
                    object: Some(_),
                    ..
                })
            )
        )
    }

    /// The kinds of `p`'s held mana that may pay toward this spell or
    /// ability, those with any left (CR 106.6).
    /// `None` when it is a spell or ability whose characteristics are
    /// unknown, a hidden card, which the held mana may or may not pay for.
    pub(super) fn held_kinds(
        &self,
        p: PlayerId,
        spell: CardId,
        paying: Paying,
    ) -> Option<Vec<SpendKey>> {
        let player = self.player(p);
        if player.held.is_empty() {
            return Some(Vec::new());
        }
        let chars = match (self.paying_chars(spell, paying), paying) {
            (Some(chars), _) => chars,
            // A special action's cost isn't a spell's or an ability's
            // (CR 116.2): held mana pays none.
            (None, Paying::FaceUp(_) | Paying::Suspend | Paying::Plot | Paying::Companion) => {
                return Some(Vec::new())
            }
            (None, Paying::Spell { .. } | Paying::Ability) => return None,
        };
        Some(
            player
                .held
                .iter()
                .filter(|(k, pool)| {
                    !pool.is_empty() && k.admits(&chars, paying, self.paying_of_permanent(paying))
                })
                .map(|(k, _)| k.clone())
                .collect(),
        )
    }

    /// All of `p`'s held mana that may pay toward this spell or ability.
    pub(super) fn held_toward(&self, p: PlayerId, spell: CardId, paying: Paying) -> ManaPool {
        let mut out = ManaPool::default();
        // Toward a hidden card, `spend_toward` refuses as it is spent.
        // zero: until then, no held mana is offered that may not pay.
        for k in self.held_kinds(p, spell, paying).unwrap_or_default() {
            out.add_all(&self.player(p).held[&k]);
        }
        out
    }

    /// `spent` taken from `p`'s pool toward a spell or ability: the held
    /// mana that may pay for it first, as much of each type as it can, for
    /// that mana could pay for nothing the rest couldn't. Held mana of two
    /// kinds that both may is a choice of which to keep, which the engine
    /// refuses.
    pub(super) fn spend_toward(
        &mut self,
        p: PlayerId,
        spell: CardId,
        paying: Paying,
        spent: ManaPool,
    ) {
        let Some(kinds) = self.held_kinds(p, spell, paying) else {
            self.halted = Some(Rejected::Refused {
                card: "a hidden card".into(),
                refusal: Unrunnable::new(
                    "SpendOnly toward a hidden card",
                    "is paid for while mana held for some spells is in the pool, and what the \
                     card is is unknown (CR 106.6)",
                ),
            });
            return;
        };
        if kinds.len() > 1 {
            self.halted = Some(Rejected::Refused {
                card: self.face_name(spell).unwrap_or("a spell").to_string(),
                refusal: Unrunnable::new(
                    "SpendOnly of two kinds",
                    "is paid for with mana held for two kinds of spell, a choice of which to \
                     keep (CR 106.6)",
                ),
            });
        }
        let player = &mut self.players[p.0 as usize];
        let mut left = spent;
        let mut uncounterable = false;
        for k in kinds {
            let held = player.held.get_mut(&k).expect("listed");
            let take = held.common(&left);
            // CR 106.6: Cavern of Souls's "and that spell can't be
            // countered" affects the spell its mana is spent on, only once
            // some is.
            uncounterable |= k.only.uncounterable() && !take.is_empty();
            *held = held.minus(&take);
            left = left.minus(&take);
            if held.is_empty() {
                player.held.remove(&k);
            }
        }
        player.spend(&left);
        if uncounterable {
            self.spent_uncounterable.insert(spell);
        }
    }

    /// A spell put on the stack, a new object (CR 400.7): no mana spent
    /// on it yet makes it uncounterable, whatever was spent on its card
    /// before.
    pub(super) fn push_spell(&mut self, spell: StackObject) {
        let StackObject::Spell {
            card, controller, ..
        } = &spell
        else {
            unreachable!("only spells are pushed so")
        };
        self.spent_uncounterable.remove(card);
        // CR 601.2a: the player who puts it on the stack casts it, and its
        // total cost is paid after (CR 601.2h).
        self.mana_spent.insert(
            *card,
            SpellWas {
                caster: *controller,
                mana: ManaPool::default(),
            },
        );
        self.stack.push_back(spell);
    }

    /// A payment's life paid (CR 119.4), and the mana it spends as the
    /// payment left to make.
    pub(super) fn pay_life(&mut self, p: PlayerId, pay: Payment) -> Payment {
        match pay {
            Payment::SpendPayingLife(spent, life) => {
                self.lose_life(p, life);
                Payment::Spend(spent)
            }
            other => other,
        }
    }
}

/// What `Game::locked_out` keeps a player from now: casting spells, and
/// activating the abilities of permanents of these card types.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Locks {
    pub cant_cast: bool,
    pub sources: Vec<CardType>,
}
