//! Players, and the objects a rule names: quantifier, filter, posts.

use super::*;

/// A player phrase depends on nothing but where it starts, and almost every
/// effect rule asks for a subject first, so each start is read once, as
/// `objects_no_player` is.
pub(super) fn player(p: &mut P) -> Option<Player> {
    let start = p.i;
    // A comparison's value reads objects differently, so it bypasses both.
    if p.in_value {
        return player_read(p);
    }
    if let Some((pl, end, furthest)) = p.player_memo[start].clone() {
        p.furthest = p.furthest.max(furthest);
        if pl.is_some() {
            p.i = end;
        }
        return pl;
    }
    let before = std::mem::replace(&mut p.furthest, start);
    let pl = player_read(p);
    let furthest = p.furthest;
    p.furthest = before.max(furthest);
    p.player_memo[start] = Some((pl.clone(), p.i, furthest));
    pl
}

/// "you or planeswalkers you control": what an attack went to, any of them.
pub(super) fn attacked_list(p: &mut P) -> Option<Vec<Recipient>> {
    let mut v = vec![super::effects::recipient(p)?];
    while let Some(r) = p.attempt(|p| {
        p.one_of(&["or", "and/or"])?;
        super::effects::recipient(p)
    }) {
        v.push(r);
    }
    Some(v)
}

fn player_read(p: &mut P) -> Option<Player> {
    alt!(p;
        // "Then that player or that permanent's controller may pay {R}{R}"
        // (Chain Lightning): after "any target", whichever of the two the
        // target was ([that-player-or-controller]).
        that_player_or_controller,
        // "target player who was dealt combat damage by ~ this turn", "each
        // opponent who attacked you … this turn": those the post holds of.
        |p| {
            let who = alt!(p;
                |p| p.words("target player").map(|_| Player::Target),
                |p| p.words("target opponent").map(|_| Player::TargetOpponent),
                |p| p.words("each player").map(|_| Player::Each),
                |p| p.words("each opponent").map(|_| Player::EachOpponent),
            )?;
            if p.peek_word() != Some("who") { return None; }
            let q = post(p).filter(|q| matches!(q, Post::WasDealtDamageThisTurn { .. } | Post::AttackedThisTurn(_) | Post::ControlsMoreThan { .. } | Post::ControlsFewerThan { .. }))?;
            Some(Player::Who { who: Box::new(who), posts: vec![q] })
        },
        // "Whenever this creature attacks the player with the most life or
        // tied for most life" (Preacher of the Schism): a player whose life
        // total no other player's exceeds ([most-life]).
        most_life,
        |p| {
            let mut v = vec![alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?];
            p.word("and")?;
            v.push(alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?);
            p.word("each")?;
            Some(Player::EachOf(v))
        },
        |p| p.words("target player").map(|_| Player::Target),
        |p| p.words("target opponent").map(|_| Player::TargetOpponent),
        |p| p.words("up to one target player").map(|_| Player::UpToOneTarget),
        |p| p.words("any number of target players").map(|_| Player::AnyNumberOfTarget),
        // "Two target players each draw a card", "up to two target players
        // each manifest …": "each" says every one of them does it.
        |p| {
            let up_to = p.attempt(|p| p.words("up to")).is_some();
            let n = super::amounts::number(p).filter(|n| *n > 1)?;
            p.words("target players each")?;
            Some(Player::NTarget { n, up_to })
        },
        // "Choose two target players. Each of them searches …" (Scheming
        // Symmetry): the same players, each doing it
        // ([choose-target-players-each]).
        |p| {
            p.word("choose")?;
            let n = super::amounts::number(p).filter(|n| *n > 1)?;
            p.words("target players")?;
            p.tok(&Tok::Period)?;
            p.words("each of them")?;
            Some(Player::NTarget { n, up_to: false })
        },
        |p| p.words("any number of target opponents").map(|_| Player::AnyNumberOfTargetOpponents),
        |p| p.words("each other player").map(|_| Player::EachOtherPlayer),
        // "each of that player's opponents" ([opponents-of]); "each of your
        // opponents" is `EachOpponent`.
        |p| {
            p.words("each of")?;
            let who = whose(p).filter(|w| *w != Player::You)?;
            p.word("opponents")?;
            Some(Player::EachOpponentOf(Box::new(who)))
        },
        |p| p.words("each player who can't").map(|_| Player::Who { who: Box::new(Player::Each), posts: vec![Post::WhoCant] }),
        |p| p.words("each opponent who can't").map(|_| Player::Who { who: Box::new(Player::EachOpponent), posts: vec![Post::WhoCant] }),
        // "Each player who doesn't loses 3 life" (The Death of Gwen Stacy):
        // the "may" before left undone ([who-doesnt]). Only before the
        // subject's own verb: "each opponent who doesn't control an Elf" is
        // a condition of its own.
        |p| {
            let who = alt!(p;
                |p| p.words("each player who doesn't").map(|_| Player::Each),
                |p| p.words("each opponent who doesn't").map(|_| Player::EachOpponent),
            )?;
            let verb = p.peek_word().is_some_and(|w| w.ends_with('s') && !matches!(w, "has" | "is" | "was"));
            verb.then(|| Player::Who { who: Box::new(who), posts: vec![Post::WhoDoesnt] })
        },
        |p| {
            p.words("each opponent attacking")?;
            let attacked = player_simple(p)?;
            Some(Player::Attacking { who: Box::new(Player::EachOpponent), attacked: Box::new(attacked) })
        },
        // "each player who searched a library this way".
        |p| {
            let who = alt!(p;
                |p| p.words("each player").map(|_| Player::Each),
                |p| p.words("each opponent").map(|_| Player::EachOpponent),
            )?;
            p.word("who")?;
            // "each opponent who didn't discard a nonland card this way"
            // (Kroxa): the players the event left out ([who-did-this-way]).
            let didnt = p.attempt(|p| p.word("didn't")).is_some();
            let did = did(p, Player::That)?;
            p.words("this way")?;
            let post = Post::DidThisWay(Box::new(did));
            let post = if didnt { Post::Not(Box::new(post)) } else { post };
            Some(Player::Who { who: Box::new(who), posts: vec![post] })
        },
        |p| p.words("each player").map(|_| Player::Each),
        |p| p.words("each opponent").map(|_| Player::EachOpponent),
        // "Each of your opponents discards a card" (Everything Pizza)
        // ([each-of-your-opponents]).
        |p| p.words("each of your opponents").map(|_| Player::EachOpponent),
        |p| p.words("your opponents").map(|_| Player::EachOpponent),
        |p| p.words("all opponents").map(|_| Player::EachOpponent),
        // "Players can't gain life this turn": a rule about each of them.
        |p| p.word("players").map(|_| Player::Each),
        |p| p.one_of(&["an opponent", "one of your opponents"]).map(|_| Player::AnOpponent),
        |p| p.words("a player").map(|_| Player::APlayer),
        |p| p.words("that attacking player").map(|_| Player::AttackingPlayer),
        |p| p.words("that player").map(|_| Player::That),
        |p| p.words("those players").map(|_| Player::That),
        first_player_chose,
        // "then the player shuffles" (Rootwater Thief): the player named
        // before, as "that player" ([that-player]); "the player who …" and
        // "the player with …" describe one instead.
        |p| {
            p.words("the player")?;
            (!matches!(p.peek_word(), Some("who" | "with" | "of" | "to" | "that"))).then_some(Player::That)
        },
        that_opponent,
        |p| p.words("the chosen player").map(|_| Player::Chosen),
        |p| p.words("defending player").map(|_| Player::DefendingPlayer),
        // "enchanted player mills X cards" (Fraying Sanity), "Enchanted
        // player can't gain life" (Grievous Wound): the player a Curse is
        // attached to ([enchanted-player]).
        |p| p.words("enchanted player").map(|_| Player::Enchanted),
        |p| p.words("the active player").map(|_| Player::Active),
        |p| p.words("its controller").map(|_| Player::ControllerOf(Box::new(antecedent()))),
        |p| p.words("their controller").map(|_| Player::ControllerOf(Box::new(antecedent()))),
        |p| p.words("its owner").map(|_| Player::OwnerOf(Box::new(antecedent()))),
        |p| p.words("their owner").map(|_| Player::OwnerOf(Box::new(antecedent()))),
        |p| p.words("their owners").map(|_| Player::OwnerOf(Box::new(antecedent()))),
        |p| p.word("they").map(|_| Player::That),
        |p| p.word("you").map(|_| Player::You),
        |p| { p.words("the owner of")?; objects_no_player(p).map(|o| Player::OwnerOf(Box::new(o))) },
        |p| { p.words("the controller of")?; objects_no_player(p).map(|o| Player::ControllerOf(Box::new(o))) },
        |p| {
            let o = objects_no_player(p)?;
            p.tok(&Tok::Possessive)?;
            alt!(p;
                |p| p.word("controller").map(|_| Player::ControllerOf(Box::new(o.clone()))),
                |p| p.word("owner").map(|_| Player::OwnerOf(Box::new(o.clone()))),
            )
        },
    )
}

/// A player followed by `'s`, or "your" and "their".
pub(super) fn whose(p: &mut P) -> Option<Player> {
    alt!(p;
        // "in your opponents' graveyards": each opponent's, as "all
        // opponents' graveyards" reads ([your-opponents-zones]).
        |p| { p.words("your opponents")?; p.tok(&Tok::Possessive)?; Some(Player::EachOpponent) },
        |p| p.word("your").map(|_| Player::You),
        |p| p.word("their").map(|_| Player::That),
        // "its controller's graveyard": the player controlling it, who for a
        // stolen permanent or a spell is not its owner.
        |p| { p.words("its controller")?; p.tok(&Tok::Possessive)?; Some(Player::ControllerOf(Box::new(antecedent()))) },
        |p| { p.words("its owner")?; p.tok(&Tok::Possessive)?; Some(Player::OwnerOf(Box::new(antecedent()))) },
        // A bare "its graveyard", "its library": an object's hand, library
        // or graveyard is only ever its owner's (CR 400.3).
        |p| p.word("its").map(|_| Player::OwnerOf(Box::new(antecedent()))),
        |p| { p.words("their owner")?; p.tok(&Tok::Possessive)?; Some(Player::OwnerOf(Box::new(antecedent()))) },
        |p| { let pl = player(p)?; p.tok(&Tok::Possessive)?; Some(pl) },
    )
}

/// "your" and "their" alone. `whose` also reads "target player's", which
/// starts with an object, so an object rule must not call it.
pub(super) fn whose_pronoun(p: &mut P) -> Option<Player> {
    alt!(p;
        |p| p.word("your").map(|_| Player::You),
        |p| p.word("their").map(|_| Player::That),
    )
}

// ---------------------------------------------------------------- objects

pub(super) fn color_word(w: &str) -> Option<Color> {
    Some(match w {
        "white" => Color::White,
        "blue" => Color::Blue,
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "colorless" => Color::Colorless,
        "multicolored" => Color::Multicolored,
        "monocolored" => Color::Monocolored,
        _ => return None,
    })
}

pub(super) fn state_word(w: &str) -> Option<State> {
    Some(match w {
        "tapped" => State::Tapped,
        "untapped" => State::Untapped,
        "attacking" => State::Attacking,
        "blocking" => State::Blocking,
        "blocked" => State::Blocked,
        "unblocked" => State::Unblocked,
        "nontoken" => State::Nontoken,
        "nonattacking" => State::Nonattacking,
        "nonblocking" => State::Nonblocking,
        "face-down" => State::FaceDown,
        "face-up" => State::FaceUp,
        "other" => State::Other,
        "modified" => State::Modified,
        "historic" => State::Historic,
        "enchanted" => State::Enchanted,
        "equipped" => State::Equipped,
        "double-faced" => State::DoubleFaced,
        "transformed" => State::Transformed,
        "suspended" => State::Suspended,
        "kicked" => State::Kicked,
        "monstrous" => State::Designated(Designation::Monstrous),
        "renowned" => State::Designated(Designation::Renowned),
        _ => return None,
    })
}

/// "monstrous", "renowned" (CR 701.37b, 702.112b).
pub(super) fn designation(p: &mut P) -> Option<Designation> {
    alt!(p;
        |p| p.word("monstrous").map(|_| Designation::Monstrous),
        |p| p.word("renowned").map(|_| Designation::Renowned),
    )
}

/// A type or subtype named by a word that may be plural.
pub(super) fn type_word(w: &str) -> Option<Adj> {
    let v = vocab();
    for s in singulars(w) {
        if v.card_types.contains(&s) || s == "tribal" {
            return Some(Adj::Type(s));
        }
        if v.subtypes.contains(&s) {
            return Some(Adj::Subtype(s));
        }
    }
    None
}

/// "creatures attacking you": a type word, then "attacking" and a player,
/// the reduced "that are attacking you" ([attacking-player]), not the state
/// word "attacking" said after the type.
fn attacking_a_player_after_type(p: &P) -> bool {
    p.i > 0
        && matches!(&p.t[p.i - 1], Tok::Word(t) if type_word(t).is_some())
        && ["you", "an", "that"]
            .iter()
            .any(|w| p.next_words_are(&["attacking", w]))
}

/// "creature blocking it", "creature blocking this creature": after a type
/// word, "blocking" with an object after it is the post
/// [blocking-object], not the state word ("blocking creatures").
fn blocking_an_object_after_type(p: &P) -> bool {
    p.i > 0
        && matches!(&p.t[p.i - 1], Tok::Word(t) if type_word(t).is_some())
        && block_side(p).is_some()
}

/// "blocking it", "blocked by this creature", "blocking or blocked by
/// target creature": the side of the block and how many words say it, when
/// an object follows that names one creature ("it", "this", "target",
/// the card's name), never "blocked by a Wall" ([blocking-object]).
fn block_side(p: &P) -> Option<(BlockHow, usize)> {
    const SIDES: [(&[&str], BlockHow); 3] = [
        (&["blocking", "or", "blocked", "by"], BlockHow::Either),
        (&["blocked", "by"], BlockHow::BlockedBy),
        (&["blocking"], BlockHow::Blocks),
    ];
    SIDES.iter().find_map(|(ws, how)| {
        let said = ws
            .iter()
            .enumerate()
            .all(|(k, w)| matches!(p.t.get(p.i + k), Some(Tok::Word(x)) if x == w));
        let one = match p.t.get(p.i + ws.len()) {
            Some(Tok::SelfRef) => true,
            Some(Tok::Word(x)) => ["it", "this", "target"].contains(&x.as_str()),
            _ => false,
        };
        (said && one).then_some((*how, ws.len()))
    })
}

pub(super) fn descriptor(p: &mut P) -> Option<Adj> {
    if p.words("attacking or blocking").is_some() {
        return Some(Adj::State(State::AttackingOrBlocking));
    }
    // [attacking-alone]: only as what the object is, after "that's",
    // "it's" or "is".
    let being = matches!(p.i.checked_sub(1).and_then(|j| p.t.get(j)), Some(Tok::Word(b)) if b == "that's" || b == "it's" || b == "is");
    if being && p.words("attacking alone").is_some() {
        return Some(Adj::State(State::AttackingAlone));
    }
    if attacking_a_player_after_type(p) || blocking_an_object_after_type(p) {
        return None;
    }
    let w = p.peek_word()?;
    // "a permanent spell": an artifact, battle, creature, enchantment, or
    // planeswalker spell (CR 110.4b), still a spell.
    if w == "permanent"
        && matches!(p.t.get(p.i + 1), Some(Tok::Word(n)) if n == "spell" || n == "spells")
    {
        p.bump();
        return Some(Adj::Permanent);
    }
    // "target creature other than this creature": "other than" opens a post
    // of the objects, never the state word "other" ([other-than-after-type]).
    if w == "other" && matches!(p.t.get(p.i + 1), Some(Tok::Word(n)) if n == "than") {
        return None;
    }
    let next_is_type = || matches!(p.t.get(p.i + 1), Some(Tok::Word(n)) if type_word(n).is_some());
    // "Urza's Mine": a subtype the lexer split at its apostrophe.
    if p.t.get(p.i + 1) == Some(&Tok::Possessive) {
        let s = format!("{w}'s");
        if vocab().subtypes.contains(&s) {
            p.bump();
            p.bump();
            return Some(Adj::Subtype(s));
        }
    }
    let adj = if w == "commander" && next_is_type() {
        Adj::State(State::Commander)
    } else if matches!(
        w,
        "activated"
            | "triggered"
            | "loyalty"
            | "exhaust"
            | "cycling"
            | "mana"
            | "equip"
            | "ninjutsu"
            | "power-up"
    ) {
        // Only before "ability": "activated" alone is no kind of object, and
        // "loyalty" is a counter's kind before "counter".
        // "activated or triggered ability": each kind before the noun.
        let listed = w == "activated"
            && matches!(p.t.get(p.i + 1), Some(Tok::Word(c)) if c == "or" || c == "and")
            && matches!(p.t.get(p.i + 2), Some(Tok::Word(t)) if t == "triggered");
        if !listed
            && !matches!(p.t.get(p.i + 1), Some(Tok::Word(n)) if n == "ability" || n == "abilities")
        {
            return None;
        }
        Adj::Ability(match w {
            "activated" => AbilityKind::Activated,
            "triggered" => AbilityKind::Triggered,
            "exhaust" => AbilityKind::Exhaust,
            "cycling" => AbilityKind::Cycling,
            "mana" => AbilityKind::Mana,
            "equip" => AbilityKind::Equip,
            "ninjutsu" => AbilityKind::Ninjutsu,
            "power-up" => AbilityKind::PowerUp,
            _ => AbilityKind::Loyalty,
        })
    } else if let Some(c) = color_word(w) {
        Adj::Color(c)
    } else if let Some(s) = state_word(w) {
        // "target enchanted permanent", "that's enchanted or equipped": a
        // state only after a quantifier or a verb of being; a bare
        // "enchanted creature" or "enchanted player" is the one this Aura
        // enchants (`Quant::Enchanted`, `Player::Enchanted`).
        if matches!(s, State::Enchanted | State::Equipped) {
            let at = |k: usize| p.i.checked_sub(k).and_then(|j| p.t.get(j));
            let quant = |t: Option<&Tok>| {
                matches!(t, Some(Tok::Word(b)) if matches!(b.as_str(),
                "target" | "all" | "each" | "a" | "an" | "another" | "more" | "any"
                    | "that's" | "are" | "is" | "it's" | "was" | "were" | "or"))
            };
            // "target attacking equipped creature" (Item Shopkeep): after
            // another state that follows the quantifier ([state-after-state]).
            let after_state =
                matches!(at(1), Some(Tok::Word(b)) if state_word(b).is_some()) && quant(at(2));
            let after_quant = quant(at(1)) || after_state;
            let player =
                matches!(p.t.get(p.i + 1), Some(Tok::Word(n)) if n == "player" || n == "players");
            if !after_quant || player {
                return None;
            }
        }
        // "creatures tapped this way": what an earlier verb did, a post.
        let this_way = matches!(p.t.get(p.i + 1), Some(Tok::Word(a)) if a == "this")
            && matches!(p.t.get(p.i + 2), Some(Tok::Word(b)) if b == "way");
        if this_way {
            return None;
        }
        Adj::State(s)
    // Scryfall's catalog has "Token" for token type lines; in rules text
    // "token" is the noun `kind` reads.
    } else if vocab().supertypes.contains(w) && w != "token" {
        Adj::Supertype(w.to_string())
    } else if let Some(t) = type_word(w) {
        t
    } else {
        let rest = w.strip_prefix("non")?.trim_start_matches('-');
        if let Some(c) = color_word(rest) {
            Adj::NonColor(c)
        } else if type_word(rest).is_some() || vocab().supertypes.contains(rest) {
            // "four or more nonlands": the type, singular, as every other
            // adjective holds it.
            match type_word(rest) {
                Some(Adj::Type(t) | Adj::Subtype(t)) => Adj::Non(t),
                _ => Adj::Non(rest.to_string()),
            }
        } else {
            return None;
        }
    };
    p.bump();
    Some(adj)
}

pub(super) fn kind(p: &mut P) -> Option<Noun> {
    alt!(p;
        // "for each spell and ability countered this way" (Glen Elendra's
        // Answer): each object of either kind, as the plural says it.
        |p| p.one_of(&["spells or abilities", "spell or ability", "spells and abilities", "spell and ability"]).map(|_| Noun::SpellOrAbility),
        |p| p.one_of(&["permanent cards", "permanent card"]).map(|_| Noun::PermanentCard),
        |p| p.one_of(&["permanents", "permanent"]).map(|_| Noun::Permanent),
        |p| p.one_of(&["spells", "spell"]).map(|_| Noun::Spell),
        |p| p.one_of(&["cards", "card"]).map(|_| Noun::Card),
        |p| p.one_of(&["tokens", "token"]).map(|_| Noun::Token),
        |p| p.one_of(&["players", "player"]).map(|_| Noun::Player),
        |p| {
            p.one_of(&["opponents", "opponent"])?;
            // "the number of opponents you have", "for each opponent you
            // have": your opponents, said with "you have" at the end of the
            // count ([opponents-you-have]).
            // Looked at before it is read, so "opponents you have more life
            // than" doesn't move where the line broke.
            if p.next_words_are(&["you", "have"]) {
                let at = p.i;
                p.i += 2;
                let ends = p.end_of_clause();
                p.i = at;
                if ends {
                    p.words("you have")?;
                }
            }
            Some(Noun::Opponent)
        },
        |p| p.one_of(&["abilities", "ability"]).map(|_| Noun::Ability),
        |p| p.one_of(&["sources", "source"]).map(|_| Noun::Source),
        |p| p.one_of(&["commanders", "commander"]).map(|_| Noun::Commander),
        |p| p.one_of(&["copies", "copy"]).map(|_| Noun::Copy),
        |p| p.one_of(&["counters", "counter"]).map(|_| Noun::Counter(None)),
        |p| p.one_of(&["piles", "pile"]).map(|_| Noun::Pile),
        |p| p.one_of(&["mana symbols", "mana symbol"]).map(|_| Noun::ManaSymbol),
        |p| {
            let k = counter_kind(p).filter(|k| !matches!(k, CounterKind::Named(w) if matches!(w.as_str(), "and" | "or" | "then" | "that" | "target" | "a" | "an" | "the")))?;
            p.one_of(&["counters", "counter"])?;
            Some(Noun::Counter(Some(k)))
        },
    )
}

pub(super) fn group(p: &mut P) -> Option<Vec<Adj>> {
    let mut v = Vec::new();
    while let Some(a) = p.attempt(descriptor) {
        v.push(a);
    }
    (!v.is_empty()).then_some(v)
}

pub(super) fn is_typed(a: &Adj) -> bool {
    matches!(a, Adj::Type(_) | Adj::Subtype(_))
}

pub(super) fn filter(p: &mut P) -> Option<Filter> {
    let mut groups = Vec::new();
    // "an artifact, enchantment, or token": a list of types whose last
    // alternative is a kind of object instead.
    let mut or_kind = None;
    // "four or more chorus counters on ~" (Malcolm): a word that is also a
    // subtype (Chorus is a sorcery's) names the counter's kind before
    // "counters", not a type of it.
    let start = p.i;
    let counter_kind_next = |p: &P| {
        p.i == start + 1
            && matches!(p.t.get(p.i), Some(Tok::Word(w)) if w == "counters" || w == "counter")
    };
    if let Some(g) = p
        .attempt(group)
        .filter(|_| !counter_kind_next(p))
        .or_else(|| {
            p.i = start;
            None
        })
    {
        groups.push(g);
        // A comma list of types ends in "or" or "and"; without one the comma
        // ends the object: "a Mountain, creatures you control have haste".
        let before_commas = p.i;
        let mut commas = Vec::new();
        while let Some(g) = p.attempt(|p| {
            p.tok(&Tok::Comma)?;
            group(p)
        }) {
            commas.push(g);
        }
        let last = p.attempt(|p| {
            if !commas.is_empty() {
                p.tok(&Tok::Comma)?;
            }
            // "an Island or a Mountain": an article after "or" still joins
            // one filter; after "and" it would start a second object.
            let conj = p.one_of(&["and/or", "or", "and"])?;
            if conj == "or" {
                p.attempt(|p| p.one_of(&["a", "an"]));
            }
            group(p)
        });
        let kind_last = || {
            let commas = !commas.is_empty();
            move |p: &mut P| {
                if commas {
                    p.tok(&Tok::Comma)?;
                }
                p.one_of(&["or", "and/or"])?;
                p.attempt(|p| p.one_of(&["a", "an"]));
                kind(p).filter(|k| !matches!(k, Noun::Counter(_)))
            }
        };
        let last = match last {
            None => match p.attempt(kind_last()) {
                Some(k) => {
                    or_kind = Some(k);
                    groups.extend(std::mem::take(&mut commas));
                    None
                }
                None => None,
            },
            l => l,
        };
        match last {
            Some(l) => {
                groups.extend(commas);
                groups.push(l);
            }
            None if or_kind.is_some() => {}
            // "noncreature, nonland permanent": words before any type are an and.
            // A lone state never starts such a run: "is untapped, creatures
            // you control have …" ends the condition at the comma.
            None if !groups[0].iter().any(is_typed)
                && !groups[0]
                    .iter()
                    .all(|a| matches!(a, Adj::State(State::Tapped | State::Untapped))) =>
            {
                for c in commas {
                    groups[0].extend(c);
                }
            }
            None => p.i = before_commas,
        }
    }
    // "a white or blue instant or sorcery spell" (Mindsparker), "target
    // black or green creature or planeswalker" (Essence Burn): colours,
    // then a second "or" between bare types, is each colour with each type
    // ([colours-by-types]). The type after "or" is read here and crossed
    // with every alternative at the end, once the colours share the first.
    let colours = |g: &[Adj]| !g.is_empty() && g.iter().all(|a| matches!(a, Adj::Color(_)));
    let crossed = match groups.split_last() {
        Some((last, init))
            if !init.is_empty()
                && init.iter().all(|g| colours(g))
                && matches!(last.split_last(), Some((Adj::Type(_), cs)) if colours(cs)) =>
        {
            p.attempt(|p| {
                p.word("or")?;
                let g = group(p)?;
                matches!(g.as_slice(), [Adj::Type(_)]).then_some(g)
            })
        }
        _ => None,
    };
    // A counter takes no type words: "enchantment and counter" is two clauses.
    let kind = match or_kind {
        Some(_) => None,
        None => {
            p.attempt(|p| kind(p).filter(|k| groups.is_empty() || !matches!(k, Noun::Counter(_))))
        }
    };
    if groups.is_empty() && kind.is_none() {
        return None;
    }
    // "a Faerie or Wizard permanent spell": "permanent" said last is of
    // every alternative, as the noun is.
    if groups.len() > 1 && groups.last().and_then(|g| g.last()) == Some(&Adj::Permanent) {
        for g in groups.iter_mut() {
            if g.last() != Some(&Adj::Permanent) {
                g.push(Adj::Permanent);
            }
        }
    }
    // "red instant or sorcery": the first group's words before its type
    // belong to every later group that is a bare type. A first group with no
    // type of its own ("noncreature or Dragon spell") is an alternative whole.
    if groups.len() > 1
        && groups[0].iter().any(is_typed)
        && groups[1..].iter().all(|g| g.iter().all(is_typed))
    {
        let mut lead: Vec<Adj> = groups[0]
            .iter()
            .take_while(|a| !is_typed(a))
            .cloned()
            .collect();
        // "Adventure instant or sorcery spell": subtypes before the first
        // card type are attributive, so each later bare card type takes them
        // ([subtypes-before-type]).
        if let Some((Adj::Type(_), init)) = groups[0].split_last() {
            if init.len() > lead.len()
                && init[lead.len()..]
                    .iter()
                    .all(|a| matches!(a, Adj::Subtype(_)))
                && groups[1..]
                    .iter()
                    .all(|g| matches!(g.as_slice(), [Adj::Type(_)]))
            {
                lead = init.to_vec();
            }
        }
        // "enchanted creature or enchantment creature" lists a noun phrase
        // of its own, which takes nothing from the one before; "equipped
        // creature and Equipment" lists an Equipment, which is attached to
        // a creature, not equipped (CR 301.5) ([lead-words]).
        let takes = |g: &[Adj]| {
            let equipment = g == [Adj::Subtype("equipment".into())];
            let types = g.iter().filter(|a| matches!(a, Adj::Type(_))).count();
            types < 2 && !(equipment && lead.contains(&Adj::State(State::Equipped)))
        };
        for g in groups.iter_mut().skip(1) {
            if takes(g) {
                g.splice(0..0, lead.iter().cloned());
            }
        }
    }
    // "other activated and triggered abilities": the words before the first
    // kind of ability belong to each.
    let ability = |g: &[Adj]| matches!(g.last(), Some(Adj::Ability(_)));
    if groups.len() > 1
        && groups.iter().all(|g| ability(g))
        && groups[1..].iter().all(|g| g.len() == 1)
    {
        let lead: Vec<Adj> = groups[0][..groups[0].len() - 1].to_vec();
        for g in groups.iter_mut().skip(1) {
            g.splice(0..0, lead.iter().cloned());
        }
    }
    // "artifact, enchantment, or creature": each alternative names its own
    // kind, unlike "blue or black creature", which shares the last one's.
    let own_kinds = groups.len() > 1 && groups.iter().all(|g| g.iter().any(is_typed));
    // "white or black creature": the last group's type belongs to every group.
    // Not to a group that only excludes card types: "noncreature or Dragon
    // spell" is any noncreature spell or any Dragon spell (Firespitter Whelp).
    let excludes_types = |g: &[Adj]| {
        g.iter()
            .all(|a| matches!(a, Adj::Non(t) if matches!(type_word(t), Some(Adj::Type(_)))))
    };
    // "Other snow and Zombie creatures you control" (Narfi): a leading
    // "other" is of the whole list, never one alternative's ([or-type-own]).
    if groups.len() > 1 && groups[0].first() == Some(&Adj::State(State::Other)) {
        for g in groups.iter_mut().skip(1) {
            if !g.contains(&Adj::State(State::Other)) {
                g.insert(0, Adj::State(State::Other));
            }
        }
    }
    // "black or artifact creature", "red or artifact source": a last group
    // that opens on a type has that type in place of "black", so it is the
    // alternative's own and only the types after it are shared
    // ([or-type-own]).
    if let Some(last) = groups.last() {
        let other = last
            .iter()
            .take_while(|a| **a == Adj::State(State::Other))
            .count();
        let own = other + usize::from(last.get(other).is_some_and(is_typed));
        let shared: Vec<Adj> = last
            .iter()
            .skip(own)
            .filter(|a| is_typed(a))
            .cloned()
            .collect();
        // "blue or black noncreature permanent" (Display of Dominance): after
        // a colour, the type it excludes is a word of the noun phrase too,
        // shared by an alternative that is a colour alone
        // ([colour-or-colour-non]).
        let excluded: Vec<Adj> = if matches!(last.first(), Some(Adj::Color(_))) {
            last.iter()
                .skip_while(|a| matches!(a, Adj::Color(_)))
                .take_while(|a| matches!(a, Adj::Non(_)))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let n = groups.len();
        for g in groups.iter_mut().take(n - 1) {
            if !g.iter().any(is_typed) && !excludes_types(g) {
                if colours(g.as_slice()) {
                    g.extend(excluded.iter().cloned());
                }
                g.extend(shared.iter().cloned());
            }
        }
    }
    // "Beast, Camel, Horse, Elephant, and Wolf creature": a card type after
    // a list of subtypes holds of each, as "white or black creature" does.
    // Words before the first subtype ("Other Ninja and Rogue creatures")
    // were spread over the list above, so a subtype list starts after them.
    let untyped = |g: &[Adj]| g.iter().take_while(|a| !is_typed(a)).count();
    let subtypes = |g: &[Adj]| g[untyped(g)..].iter().all(|a| matches!(a, Adj::Subtype(_)));
    if let Some((last, rest)) = groups.split_last_mut() {
        let lead = untyped(last)
            + last[untyped(last)..]
                .iter()
                .take_while(|a| matches!(a, Adj::Subtype(_)))
                .count();
        let trailing: Vec<Adj> = last[lead..].to_vec();
        // "a basic, Sphere, or Locus land card" (Monument to Perfection): a
        // group of no type took the card type from the rule above, and the
        // subtypes beside it still take it here.
        let listed = |g: &Vec<Adj>| g.len() > untyped(g) && subtypes(g);
        if !rest.is_empty()
            && lead > untyped(last)
            && !trailing.is_empty()
            && trailing.iter().all(|a| matches!(a, Adj::Type(_)))
            && rest.iter().any(listed)
            && rest.iter().all(|g| listed(g) || g.ends_with(&trailing))
        {
            for g in rest.iter_mut().filter(|g| listed(g)) {
                g.extend(trailing.iter().cloned());
            }
        }
    }
    let mut posts = Vec::new();
    let counter = matches!(kind, Some(Noun::Counter(_)));
    if kind == Some(Noun::ManaSymbol) {
        // A mana symbol is where a mana cost holds it and nowhere else
        // ([mana-symbols-in]).
        let of = in_mana_cost(p)?;
        posts.push(Post::InManaCostOf(Box::new(of)));
    } else {
        while let Some(more) = p.attempt(|p| posts_one(p, counter)) {
            posts.extend(more);
        }
    }
    // "Target creature you cast this turn" (Cycle of Life): only a spell is
    // still to be cast; anything else was cast already
    // ([cast-this-turn-permanent]).
    if kind != Some(Noun::Spell) {
        for q in &mut posts {
            if let Post::WillCastThisTurn(w) = q {
                *q = Post::CastThisTurn(w.clone());
            }
        }
    }
    // "spell or nonland permanent": two kinds of object, so two filters. Both
    // must name their kind, or "creature or planeswalker" would split here
    // instead of reading as one filter's alternatives above.
    let bare_kind = groups.is_empty();
    // "an instant card or a card with flash": an article said again starts
    // a noun phrase of its own, so what trails it is its alone.
    let mut article_again = false;
    let mut listed_and_or = false;
    let or = match (&kind, or_kind) {
        // Its posts follow the kind word but hold of both: "creature or
        // token you control".
        (_, Some(k)) => Some(Box::new(Filter {
            kind: Some(k),
            posts: posts.clone(),
            ..Filter::default()
        })),
        (Some(_), None) => p
            .attempt(|p| {
                // A list of kinds: "instant spell, sorcery spell, activated
                // ability, or triggered ability"; the comma needs a kind after it.
                let comma = p.attempt(|p| p.tok(&Tok::Comma)).is_some();
                let or = p.attempt(|p| p.word("or")).is_some();
                // "up to two basic land cards and/or Gate cards" (Circuitous
                // Route): plural kinds, so each object found may be either,
                // as with "or" ([kinds-and-or]). "a creature card and/or a
                // land card" is one of each, never this.
                let and_or = !or
                    && !comma
                    && p.attempt(|p| {
                        p.word("and/or")?;
                        (!p.at("a") && !p.at("an")).then_some(())
                    })
                    .is_some();
                let or = or || and_or;
                if !or && !comma {
                    return None;
                }
                // "a token or a land": after a bare kind, the second may be types;
                // "an instant card or a card with flash": after "or", a second
                // kind may take its own article.
                let again = (bare_kind || or) && p.attempt(|p| p.one_of(&["a", "an"])).is_some();
                // "a colorless spell you control or another colorless
                // permanent you control" (Echoes of Eternity): "another" is
                // the second kind's alone.
                let another = or && !again && p.attempt(|p| p.word("another")).is_some();
                let mut f = filter(p)?;
                if another {
                    if f.posts.is_empty() || f.or.is_some() {
                        return None;
                    }
                    f.posts.insert(0, Post::OtherThanSelf);
                }
                // A comma with no "or" yet must be in a list that ends in one,
                // or "an enchantment spell, counter it" would read as a list.
                if comma && !or && f.or.is_none() {
                    return None;
                }
                if matches!(f.kind, Some(Noun::Counter(_))) {
                    return None;
                }
                (f.kind.is_some() || bare_kind && !f.alts.is_empty() && !comma).then_some((
                    Box::new(f),
                    again,
                    and_or,
                ))
            })
            .map(|(f, again, and_or)| {
                article_again = again;
                listed_and_or = and_or;
                f
            }),
        // "up to three other target creatures from the battlefield and/or
        // creature cards from graveyards" (Angel of Serenity): a permanent
        // said with "from the battlefield" and a card said with its own
        // graveyard, one target slot either may fill.
        (None, None) if posts.last() == Some(&Post::In(Zone::Battlefield)) => p.attempt(|p| {
            p.one_of(&["or", "and/or"])?;
            let f = filter(p)?;
            (f.kind == Some(Noun::Card)
                && f.or.is_none()
                && matches!(f.posts.last(), Some(Post::In(Zone::AGraveyard))))
            .then(|| Box::new(f))
        }),
        (None, None) => None,
    };
    let mut or = or;
    if own_kinds && or.is_none() && kind.is_none() {
        keyword_on_last_kind(&mut groups, &mut posts, &mut or);
    }
    if kind.is_some() {
        share_with_kinds(&groups, kind == Some(Noun::Card), &mut posts, &mut or);
        // "artifact tokens and/or creature tokens you control with
        // different names" (Battle for Bretagard), "other spells and/or
        // abilities" (Boltbender): what is said before and after a plural
        // "and/or" list is of the whole list ([kinds-and-or]).
        if listed_and_or {
            if let Some(second) = or.as_deref_mut() {
                if posts.is_empty() && second.or.is_none() {
                    posts.clone_from(&second.posts);
                    // "with different names" limits the whole chosen set,
                    // not each kind's share of it (Battle for Bretagard's
                    // ruling): one post, on the head, which is the set's.
                    second.posts.retain(|p| *p != Post::DifferentNames);
                }
                if groups.len() == 1
                    && groups[0] == [Adj::State(State::Other)]
                    && second.alts.is_empty()
                {
                    second.alts.clone_from(&groups);
                }
            }
            // "artifact tokens and/or creature tokens", "basic land cards
            // and/or Town cards": the same noun twice is one set of either
            // group, the alts of one filter as "X spells and Y spells" is
            // ([spells-and-spells]), so what follows is said of the set.
            let shared = |ps: &[Post]| {
                ps.iter()
                    .filter(|q| **q != Post::DifferentNames)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let same_noun = or.as_deref().is_some_and(|s| {
                s.kind == kind
                    && s.or.is_none()
                    && !s.alts.is_empty()
                    && shared(&s.posts) == shared(&posts)
            });
            if same_noun && !groups.is_empty() {
                groups.extend(or.take().expect("checked").alts);
            }
        } else if !article_again && posts.is_empty() {
            share_trailing(kind.as_ref(), &mut posts, &or);
        }
    }
    if let Some(extra) = crossed {
        groups = groups
            .into_iter()
            .flat_map(|g| {
                let mut other = g.clone();
                other.pop();
                other.extend(extra.iter().cloned());
                [g, other]
            })
            .collect();
    }
    Some(Filter {
        alts: groups,
        kind,
        posts,
        or,
    })
}

/// "a black or red permanent, spell, or card": colors said before a list
/// of kinds hold of each kind; "a creature card or a planeswalker card from
/// your graveyard": a zone said after a list of cards holds of each too.
/// Each kind's filter gets them, so no kind reads as any color or as
/// anywhere. A zone after a list of other kinds is the last one's: "target
/// spell, nonland permanent, or card in a graveyard".
fn share_with_kinds(
    groups: &[Vec<Adj>],
    card: bool,
    posts: &mut Vec<Post>,
    or: &mut Option<Box<Filter>>,
) {
    let Some(first_or) = or.as_deref_mut() else {
        return;
    };
    let colors = !groups.is_empty()
        && groups.iter().all(|g| {
            g.iter()
                .all(|a| matches!(a, Adj::Color(_) | Adj::NonColor(_)))
        });
    // The chain's last filter holds the posts said after the whole list.
    let mut last = &*first_or;
    let is_card = |f: &Filter| matches!(f.kind, Some(Noun::Card | Noun::PermanentCard));
    let mut all_cards = card && is_card(last);
    while let Some(next) = last.or.as_deref() {
        last = next;
        all_cards &= is_card(last);
    }
    // Only to kinds said with nothing after them: "a card revealed this way
    // or a card in their graveyard" names a card in hand first.
    // "a Plains card or a creature card … from among the cards milled this
    // way": where the cards are picked from is a zone too. A permanent card
    // is a card: "a Plains card or nonland permanent card with mana value 3
    // or less from among them" (There's Coffee in that Nebula).
    let zone = match last.posts.last() {
        Some(q @ (Post::In(_) | Post::FromAmong(_))) if all_cards && posts.is_empty() => {
            Some(q.clone())
        }
        _ => None,
    };
    if let Some(z) = &zone {
        posts.push(z.clone());
    }
    let mut next = Some(first_or);
    while let Some(f) = next {
        let is_last = f.or.is_none();
        if colors && f.alts.is_empty() {
            f.alts = groups.to_vec();
        }
        if let (Some(z), false) = (&zone, is_last) {
            if f.posts.is_empty() {
                f.posts.push(z.clone());
            }
        }
        next = f.or.as_deref_mut();
    }
}

/// "target artifact, enchantment, or creature with flying", "Walls and/or
/// creatures with flying": a keyword said after a list of kinds is the last
/// kind's. Atraxa's Fall lists "battle" before "creature with flying", which
/// would be pointless if flying held of the battle too, and a Wall with
/// flying is already a creature with flying. The last kind becomes its own
/// filter in the `or` chain; any other post still holds of every kind.
fn keyword_on_last_kind(
    groups: &mut Vec<Vec<Adj>>,
    posts: &mut Vec<Post>,
    or: &mut Option<Box<Filter>>,
) {
    let keyword = |q: &Post| matches!(q, Post::WithKeyword(_) | Post::WithoutKeyword(_));
    if !posts.iter().any(keyword) {
        return;
    }
    let last = groups.pop().expect("own_kinds has two groups");
    let shared: Vec<Post> = posts.iter().filter(|q| !keyword(q)).cloned().collect();
    *or = Some(Box::new(Filter {
        alts: vec![last],
        kind: None,
        posts: std::mem::replace(posts, shared),
        or: None,
    }));
}

/// "target spell or nonland permanent an opponent controls", "target spell
/// or permanent with mana value 1 or greater": with one article for the
/// list, what trails it holds of each kind it can. A spell has a controller
/// (CR 601.2a) as a permanent does (CR 110.2); a card elsewhere has none
/// (CR 108.4), and a zone is shared only among cards (`share_with_kinds`).
fn share_trailing(kind: Option<&Noun>, posts: &mut Vec<Post>, or: &Option<Box<Filter>>) {
    let Some(mut last) = or.as_deref() else {
        return;
    };
    while let Some(next) = last.or.as_deref() {
        last = next;
    }
    let holds = |q: &Post| match q {
        Post::In(_) | Post::NotIn(_) => false,
        Post::Controller(_) | Post::NotControlledBy(_) => {
            matches!(kind, Some(Noun::Spell | Noun::Permanent))
        }
        Post::With(_) | Post::ThatIs(_) => true,
        _ => false,
    };
    if !last.posts.is_empty() && last.posts.iter().all(holds) {
        posts.extend(last.posts.iter().cloned());
    }
}

pub(super) fn compare(p: &mut P) -> Option<Compare> {
    // "the same mana value as the revealed card": equal to its mana value.
    if let Some(c) = p.attempt(|p| {
        p.words("the same")?;
        let stat = stat(p)?;
        p.word("as")?;
        let x = objects(p)?;
        Some(Compare {
            stat,
            op: Op::Eq,
            value: stat_of(stat, x),
        })
    }) {
        return Some(c);
    }
    let stat = stat(p)?;
    let (op, value) = comparison(p)?;
    Some(Compare { stat, op, value })
}

/// What a number is compared with: "3 or less", "greater than its base power".
pub(super) fn comparison(p: &mut P) -> Option<(Op, Amount)> {
    alt!(p;
        // "4, 5, or 6", "2 or 3": one of the values.
        |p| {
            let mut v = vec![number(p).map(Amount::N)?];
            while let Some(n) = p.attempt(|p| { p.tok(&Tok::Comma)?; number(p).map(Amount::N) }) { v.push(n); }
            if v.len() > 1 { p.tok(&Tok::Comma)?; }
            p.word("or")?;
            v.push(number(p).map(Amount::N)?);
            // "3 or less", "3 or greater" are a bound, read below.
            Some((Op::Eq, Amount::AnyOf(v)))
        },
        // "if its power is exactly 20" (Amalia Benavides Aguirre): "is 20"
        // ([exactly]).
        |p| {
            p.word("exactly")?;
            let value = amount(p)?;
            Some((Op::Eq, value))
        },
        |p| {
            let value = amount(p)?;
            let op = alt!(p;
                |p| p.words("or less").map(|_| Op::Le),
                |p| p.words("or greater").map(|_| Op::Ge),
                |p| p.words("or more").map(|_| Op::Ge),
            ).unwrap_or(Op::Eq);
            Some((op, value))
        },
        |p| {
            let op = alt!(p;
                |p| p.words("less than or equal to").map(|_| Op::Le),
                |p| p.words("greater than or equal to").map(|_| Op::Ge),
                |p| p.words("less than").map(|_| Op::Lt),
                |p| p.words("greater than").map(|_| Op::Gt),
                |p| p.words("equal to").map(|_| Op::Eq),
            )?;
            let outer = std::mem::replace(&mut p.in_value, true);
            let value = p.attempt(measure);
            p.in_value = outer;
            Some((op, value?))
        },
    )
}

pub(super) fn post(p: &mut P) -> Option<Post> {
    alt!(p;
        |p| p.words("at random").map(|_| Post::AtRandom),
        |p| {
            p.word("from")?;
            p.one_of(&["a", "an"])?;
            let g = group(p)?;
            p.word("source")?;
            Some(Post::FromSource(g))
        },
        // "abilities from black sources" (Mercenary Informer): the same of
        // several, with no article ([cant-be-target-of]).
        |p| {
            p.word("from")?;
            let g = group(p)?;
            if g.is_empty() { return None; }
            p.word("sources")?;
            Some(Post::FromSource(g))
        },
        // "each Aura you controlled that was attached to it": control then,
        // said only of what was attached.
        |p| { p.words("you controlled that died this turn")?; Some(Post::DiedUnderControlThisTurn(Player::You)) },
        |p| { p.words("you controlled")?; if !matches!(p.peek_word(), Some("that")) { return None; } Some(Post::ControlledThen(Player::You)) },
        // "creatures they controlled that were exiled this way" (Oversimplify):
        // each player in turn, as "they control" is.
        |p| { p.words("they controlled")?; if !matches!(p.peek_word(), Some("that")) { return None; } Some(Post::ControlledThen(Player::That)) },
        |p| p.words("you control").map(|_| Post::Controller(Player::You)),
        |p| p.words("you don't control").map(|_| Post::NotControlledBy(Player::You)),
        |p| p.words("you own").map(|_| Post::Owner(Player::You)),
        // Not "your opponents own": in Two-Headed Giant a teammate owns cards
        // too (CR 810.1).
        |p| p.words("you don't own").map(|_| Post::NotOwnedBy(Player::You)),
        // "creatures you control but don't own", "spells you cast but don't
        // own": the owner said after the controller or caster is you.
        |p| p.words("but don't own").map(|_| Post::NotOwnedBy(Player::You)),
        // "a creature you own but don't control" (Coveted Falcon): the
        // controller said after the owner is you.
        |p| p.words("but don't control").map(|_| Post::NotControlledBy(Player::You)),
        // "other nonland permanents you own and control" (Yorion): the
        // controller said after the owner is you too.
        |p| {
            let w = |s: &str| Tok::Word(s.into());
            if p.i < 2 || p.t[p.i - 2..p.i] != [w("you"), w("own")] { return None; }
            p.words("and control").map(|_| Post::Controller(Player::You))
        },
        // "a spell they don't own" (Gonti, Night Minister).
        |p| { let pl = player_simple(p)?; if pl == Player::You { return None; } p.one_of(&["doesn't own", "don't own"])?; Some(Post::NotOwnedBy(pl)) },
        |p| { let pl = player_simple(p)?; p.one_of(&["controls", "control"])?; Some(Post::Controller(pl)) },
        // "enters with an additional +1/+1 counter on it for each Angel you
        // already control" (Giada, Font of Hope): the ones on the
        // battlefield as it enters, which "you control" is ([already-control]).
        |p| { p.words("you already control")?; Some(Post::Controller(Player::You)) },
        // "of that player's choice that one of your opponents controls"
        // (Bladegriff Prototype), "permanents you own that your opponents
        // control" (Zedruu): the relative "that" after another clause.
        |p| {
            let prev = p.t.get(p.i.checked_sub(1)?)?;
            if !matches!(prev, Tok::Word(w) if w == "choice" || w == "own") { return None; }
            p.word("that")?;
            let pl = player_simple(p)?;
            p.one_of(&["controls", "control"])?;
            Some(Post::Controller(pl))
        },
        |p| { let pl = player_simple(p)?; p.one_of(&["doesn't control", "don't control"])?; Some(Post::NotControlledBy(pl)) },
        |p| { p.words("with total")?; compare(p).map(Post::Total) },
        |p| { p.word("with")?; compare(p).map(itself).map(Post::With) },
        |p| {
            p.word("with")?;
            p.one_of(&["a", "one or more"])?;
            let k = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            p.one_of(&["on it", "on them"])?;
            Some(Post::WithCounter(Some(k)))
        },
        // "each nonland permanent without a fate counter on it" (Oblivion
        // Stone).
        |p| {
            p.word("without")?;
            p.one_of(&["a", "an"])?;
            let k = counter_kind(p)?;
            p.word("counter")?;
            p.one_of(&["on it", "on them"])?;
            Some(Post::Not(Box::new(Post::WithCounter(Some(k)))))
        },
        // "with +1/+1 counters on them": the plural, with no article.
        |p| {
            p.word("with")?;
            let k = counter_kind(p)?;
            p.word("counters")?;
            p.words("on them")?;
            Some(Post::WithCounter(Some(k)))
        },
        // "target creature with no counters on it" (Heartless Act): none of
        // any kind.
        |p| {
            p.words("with no counters")?;
            p.one_of(&["on it", "on them"])?;
            Some(Post::Not(Box::new(Post::WithCounter(None))))
        },
        // "creatures with no +1/+1 counters on them" (Hindervines): none of
        // that kind, as "without a fate counter on it" reads.
        |p| {
            p.words("with no")?;
            let k = counter_kind(p)?;
            p.word("counters")?;
            p.one_of(&["on it", "on them"])?;
            Some(Post::Not(Box::new(Post::WithCounter(Some(k)))))
        },
        // "with a counter on it", "with counters on them": of any kind.
        |p| {
            p.word("with")?;
            p.one_of(&["a counter", "one or more counters", "counters"])?;
            p.one_of(&["on it", "on them"])?;
            Some(Post::WithCounter(None))
        },
        // "Enchant creature with another Aura attached to it" (Daybreak
        // Coronet): some object of that kind is attached to it
        // ([with-attached]).
        |p| {
            p.word("with")?;
            let mut o = objects(p)?;
            (o.filter.posts.last() == Some(&Post::AttachedToIt)).then_some(())?;
            o.filter.posts.pop();
            Some(Post::WithAttached(Box::new(o)))
        },
        // "creatures with flying or reach" (Signal Pest): either keyword
        // ([with-keyword-or]).
        |p| {
            p.word("with")?;
            let a = keyword_name(p)?;
            p.word("or")?;
            let b = keyword_name(p)?;
            Some(Post::Either(vec![Post::WithKeyword(a), Post::WithKeyword(b)]))
        },
        |p| { p.word("with")?; let k = keyword_name(p)?; Some(Post::WithKeyword(k)) },
        |p| { p.word("without")?; let k = keyword_name(p)?; Some(Post::WithoutKeyword(k)) },
        // "Spells your opponents cast from graveyards or from exile" (Aven
        // Interrupter): either zone, each said with its "from".
        |p| {
            if p.in_value { return None; }
            p.word("from")?;
            let a = zone(p)?;
            p.words("or from")?;
            let b = zone(p)?;
            Some(Post::In(Zone::AnyOf(vec![a, b])))
        },
        // "from your hand or graveyard": either of one player's zones.
        |p| {
            if p.one_of(&["in", "from"])? == "from" && p.in_value { return None; }
            one_players_zones(p).map(Post::In)
        },
        // "in graveyards and libraries": any zone of either kind.
        |p| {
            if p.one_of(&["in", "from"])? == "from" && p.in_value { return None; }
            let a = zone(p)?;
            p.one_of(&["and", "or"])?;
            let b = zone(p)?;
            let any = |z: &Zone| matches!(z, Zone::AGraveyard | Zone::ALibrary);
            (any(&a) && any(&b)).then(|| Post::In(Zone::AnyOf(vec![a, b])))
        },
        |p| {
            if p.one_of(&["in", "from"])? == "from" && p.in_value { return None; }
            zone(p).map(Post::In)
        },
        // Not "that's blocking it" (Arc Spitter): an object after it is
        // [blocking-object]'s.
        |p| {
            p.one_of(&["that's blocking", "that are blocking"])?;
            let object = ["it", "this", "target"].iter().any(|w| p.next_words_are(&[w])) || p.peek() == Some(&Tok::SelfRef);
            (!object).then_some(Post::Blocking)
        },
        // "~" in a granted ability is the granter (Dire Flail's "sacrifice an
        // artifact other than ~" spares the Equipment), not the ability's own
        // source, so it stays the object it names.
        |p| {
            p.words("other than")?;
            let o = self_noun(p)?;
            Some(match o.quant {
                Quant::Granter => Post::OtherThanObject(Box::new(o)),
                _ => Post::OtherThanSelf,
            })
        },
        |p| {
            p.words("who chose")?;
            let w = p.peek_word()?.to_string();
            p.bump();
            matches!(p.peek(), Some(Tok::Comma)).then_some(Post::ChoseWord(w))
        },
        // "all cards exiled with this Vehicle except this card" (Mechtitan
        // Core): the same exclusion ([except-self]).
        |p| { p.word("except")?; self_noun(p).map(|_| Post::OtherThanSelf) },
        |p| p.words("of the chosen type").map(|_| Post::OfChosenType),
        // "creatures of the creature type of your choice" ([type-of-choice]).
        |p| p.words("of the creature type of your choice").map(|_| Post::OfTypeOfChoice { set: TypeChoice::Creature, who: Player::You }),
        |p| { p.words("of the")?; let n = first_or_second(p)?; p.words("chosen type").map(|_| Post::OfNthChosenType(n)) },
        |p| p.words("of the chosen kind").map(|_| Post::OfChosenKind),
        |p| p.words("of that type").map(|_| Post::OfThatType),
        |p| p.words("of the chosen color").map(|_| Post::OfChosenColor),
        |p| {
            p.word("with")?;
            let s = stat(p)?;
            p.word("of")?;
            p.one_of(&["the chosen quality", "that quality"])?;
            Some(Post::OfChosenParity(s))
        },
        // "spells with even mana values", "a creature with an odd mana
        // value" (Void Winnower).
        |p| {
            p.word("with")?;
            p.attempt(|p| p.one_of(&["an", "a"]));
            let parity = alt!(p; |p| p.word("odd").map(|_| Parity::Odd), |p| p.word("even").map(|_| Parity::Even))?;
            let stat = alt!(p;
                |p| p.one_of(&["mana values", "mana value"]).map(|_| Stat::ManaValue),
                |p| p.word("power").map(|_| Stat::Power),
                |p| p.word("toughness").map(|_| Stat::Toughness),
            )?;
            Some(Post::Parity { stat, parity })
        },
        |p| p.words("of that color").map(|_| Post::OfThatColor),
        |p| p.words("attached to it").map(|_| Post::AttachedToIt),
        |p| { p.one_of(&["that was attached to it", "that were attached to it"])?; Some(Post::WasAttachedToIt) },
        |p| {
            p.one_of(&["that's attached to", "that are attached to"])?;
            objects(p).map(|o| Post::AttachedTo(Box::new(o)))
        },
        // "for each Equipment attached to ~" (Kemba), "Equipment attached to
        // that creature": the same post with its relative clause left out
        // ([attached-to-object]).
        // Not "a copy of that Aura attached to that creature" (Three Dog):
        // there the copy enters attached, which no filter says. Not
        // "Curses attached to them": a Curse is attached to a player.
        |p| {
            let head = match p.t.get(p.i.wrapping_sub(1)) {
                Some(Tok::Word(w)) => w.clone(),
                _ => String::new(),
            };
            if head.starts_with("curse") || p.said_before(&["copy", "of"]) || p.said_before(&["copies", "of"]) {
                return None;
            }
            p.words("attached to")?;
            let o = objects(p)?;
            // "attached to this creature other than ~" (Animal Friend): the
            // "other than" is the Auras', which the inner object would take.
            if o.filter.posts.iter().any(|q| matches!(q, Post::OtherThanObject(_))) {
                return None;
            }
            Some(Post::AttachedTo(Box::new(o)))
        },
        // "all permanents except for lands and tokens", "all creatures except
        // creatures chosen this way": none of those ([except-for]).
        |p| {
            p.word("except")?;
            p.attempt(|p| p.word("for"));
            let f = filter(p)?;
            // "except for lands and tokens": a list the filter stopped
            // short of; "lands … except mana abilities": the abilities'
            // exception, not the lands'.
            if p.peek_word() == Some("and") || f.kind == Some(Noun::Ability) { return None; }
            (!f.alts.is_empty() || f.kind.is_some()).then_some(Post::Except(f))
        },
        // "an ability that isn't a mana ability", "a creature that isn't a
        // Dragon": not of that kind.
        |p| {
            p.one_of(&["that isn't a", "that isn't an"])?;
            let f = filter(p)?;
            if f.posts.is_empty() && f.or.is_none() && !f.alts.is_empty() {
                Some(Post::Not(Box::new(Post::ThatIs(f))))
            } else {
                None
            }
        },
        // "creatures that aren't enchanted": not in that state.
        |p| {
            p.one_of(&["that aren't", "that isn't", "that's not"])?;
            let s = p.peek_word().and_then(state_word).filter(|s| matches!(s, State::Enchanted | State::Equipped | State::Tapped | State::Untapped | State::Historic))?;
            p.bump();
            let f = Filter { alts: vec![vec![Adj::State(s)]], ..Filter::default() };
            Some(Post::Not(Box::new(Post::ThatIs(f))))
        },
        |p| {
            // "that shares at least one creature type with it" says the same.
            p.one_of(&["that shares a", "that share a", "that shares at least one", "that share at least one"])?;
            // "a card type": any one of them.
            let card_type = p.peek_word().filter(|w| *w == "card" || vocab().card_types.contains(*w))?.to_string();
            p.bump();
            p.word("type")?;
            let with = p.attempt(|p| { p.word("with")?; objects(p) }).map(Box::new);
            Some(Post::SharesType { card_type, with })
        },
        |p| {
            p.one_of(&["that shares a color", "that share a color"])?;
            let with = p.attempt(|p| { p.word("with")?; objects(p) }).map(Box::new);
            Some(Post::SharesColor(with))
        },
        |p| p.words("with a basic land type").map(|_| Post::WithBasicLandType),
        |p| p.words("with a single target").map(|_| Post::WithSingleTarget),
        |p| p.words("with one or more targets").map(|_| Post::WithOneOrMoreTargets),
        // "with no abilities", "with abilities": any ability at all, so
        // "with no activated abilities" is the kind arm's, never this one
        // ([with-no-abilities]).
        |p| p.words("with no abilities").map(|_| Post::Not(Box::new(Post::WithAbilities))),
        |p| p.words("with abilities").map(|_| Post::WithAbilities),
        |p| p.words("of their choice").map(|_| Post::ChosenBy(Player::That)),
        |p| p.words("of your choice").map(|_| Post::ChosenBy(Player::You)),
        // "of an opponent's choice".
        |p| {
            p.word("of")?;
            let who = player_simple(p)?;
            p.tok(&Tok::Possessive)?;
            p.word("choice")?;
            Some(Post::ChosenBy(who))
        },
        // "creatures you control with base power 0" (Primo).
        |p| {
            p.words("with base")?;
            let stat = alt!(p;
                |p| p.word("power").map(|_| Stat::Power),
                |p| p.word("toughness").map(|_| Stat::Toughness),
            )?;
            if p.at("and") || p.at("or") { return None; }
            let (op, value) = comparison(p)?;
            Some(Post::Base(Compare { stat, op, value }))
        },
        |p| {
            p.words("with base power and toughness")?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            Some(Post::BasePt(pt))
        },
        |p| { p.words("with power or toughness")?; let (op, value) = comparison(p)?; Some(Post::PowerOrToughness { op, value }) },
        |p| p.words("that died this turn").map(|_| Post::DiedThisTurn),
        |p| { p.words("that died under")?; let who = whose_pronoun(p)?; p.words("control this turn")?; Some(Post::DiedUnderControlThisTurn(who)) },
        // "target creature that crewed it this turn", "… that saddled it
        // this turn".
        |p| {
            p.word("that")?;
            let saddle = p.one_of(&["crewed", "saddled"])? == "saddled";
            let what = objects(p)?;
            p.words("this turn")?;
            Some(Post::CrewedThisTurn { what: Box::new(what), saddle })
        },
        // "that were put there from your library this turn" (Kagha), "from
        // anywhere other than the battlefield" (Banon), "that was put there
        // this turn" (Abyssal Harvester): put into the zone it is in this
        // turn, from that zone if it is said ([put-there-this-turn]). Only
        // a zone a card can come from: "from among …" is no origin.
        |p| {
            p.one_of(&["that was", "that were"])?;
            p.words("put there")?;
            let from = p.attempt(|p| { p.word("from")?; zone(p) });
            p.words("this turn")?;
            Some(Post::PutThereThisTurn { from })
        },
        // "target land card in a graveyard that was milled this turn" (Tato
        // Farmer), "cards in your graveyard that were milled this turn"
        // (Raul, Trouble Shooter) ([milled-this-turn]).
        |p| {
            p.one_of(&["that was", "that were"])?;
            p.words("milled this turn")?;
            Some(Post::MilledThisTurn)
        },
        // [in-pile]: "all permanents in the pile of their choice".
        |p| {
            p.word("in")?;
            let pile = objects(p)?;
            (pile.filter.kind == Some(Noun::Pile)).then(|| Post::InPile(Box::new(pile)))
        },
        // "a nonland card from it": the hand just revealed, said by pronoun.
        |p| {
            p.word("from")?;
            p.word("it")?;
            Some(Post::From(Box::new(antecedent())))
        },
        |p| p.words("you've cast this turn").map(|_| Post::CastThisTurn(Player::You)),
        |p| p.words("you cast this turn").map(|_| Post::WillCastThisTurn(Player::You)),
        // "If they do, spells they cast this turn cost {2} more to cast"
        // (Academy Loremaster): the player an earlier clause named.
        |p| p.one_of(&["they cast this turn", "that player casts this turn"]).map(|_| Post::WillCastThisTurn(Player::That)),
        // "with a cycling ability", "that has a cycling ability".
        |p| {
            alt!(p;
                |p| p.one_of(&["with a", "with an"]).map(|_| ()),
                |p| p.word("with").map(|_| ()),
                |p| p.one_of(&["that has a", "that have a", "that has an", "that have an"]).map(|_| ()),
            )?;
            let kind = match descriptor(p)? { Adj::Ability(k) => k, _ => return None };
            p.one_of(&["ability", "abilities"])?;
            // "that isn't a mana ability" says which ability, never the
            // object that has it ([with-non-mana-ability]).
            if p.attempt(|p| p.one_of(&["that isn't a mana ability", "that aren't mana abilities"])).is_some() {
                return Some(Post::WithNonManaAbilityOf(kind));
            }
            Some(Post::WithAbilityOf(kind))
        },
        // "a permanent spell with a mana cost that contains {X}".
        |p| {
            p.words("with a mana cost that contains")?;
            p.tok(&Tok::Sym("X".into()))?;
            Some(Post::XInManaCost)
        },
        // "with {X} in its mana cost", "without {X} in their mana costs".
        |p| {
            let without = p.one_of(&["with", "without"])? == "without";
            p.tok(&Tok::Sym("X".into()))?;
            p.word("in")?;
            p.one_of(&["its", "their"])?;
            p.word("mana")?;
            p.one_of(&["costs", "cost"])?;
            Some(if without { Post::NoXInManaCost } else { Post::XInManaCost })
        },
        |p| {
            p.words("with mana cost")?;
            let mut v = vec![mana(p)?];
            while let Some(m) = p.attempt(|p| { p.word("or")?; mana(p) }) { v.push(m); }
            Some(Post::ManaCost(v))
        },
        |p| { p.one_of(&["that's attacking", "that are attacking"])?; let pl = player_simple(p).or_else(|| p.word("you").map(|_| Player::You))?; Some(Post::AttackingPlayer(pl)) },
        // "that's attacking alone" is the state ([attacking-alone]), read by
        // `that's <filter>` below.
        |p| {
            p.one_of(&["that's attacking", "that are attacking"])?;
            (p.peek_word() != Some("alone")).then_some(Post::Attacking)
        },
        // "Creatures attacking you get -1/-0" (Boarded Window): the same
        // post with the relative clause reduced ([attacking-player]).
        |p| {
            if !attacking_a_player_after_type(p) {
                return None;
            }
            p.word("attacking")?;
            let pl = player_simple(p).or_else(|| p.word("you").map(|_| Player::You))?; Some(Post::AttackingPlayer(pl)) },
        // "each creature blocking it" (Rabid Elephant), "target creature
        // blocking this creature" (Knight of Dusk), "a creature … that's
        // blocking it" (Arc Spitter) ([blocking-object]).
        |p| {
            if !blocking_an_object_after_type(p) {
                return None;
            }
            let (how, n) = block_side(p)?;
            for _ in 0..n {
                p.bump();
            }
            objects(p).map(|o| Post::BlockWith { other: Box::new(o), how })
        },
        |p| {
            p.one_of(&["that's blocking", "that are blocking"])?;
            if !["it", "this", "target"].iter().any(|w| p.next_words_are(&[w])) && p.peek() != Some(&Tok::SelfRef) {
                return None;
            }
            objects(p).map(|o| Post::BlockWith { other: Box::new(o), how: BlockHow::Blocks })
        },
        |p| p.words("on the battlefield").map(|_| Post::In(Zone::Battlefield)),
        |p| { p.word("on")?; let o = pronoun(p)?; Some(Post::On(Box::new(o))) },
        // "the number of +1/+1 counters on lands you control" (Toph, the
        // Blind Bandit): counters on a whole group; only a counter noun
        // takes it (the caller's filter) ([counters-on-group]).
        |p| {
            p.word("on")?;
            let o = objects(p)?;
            matches!(o.quant, Quant::Plural).then(|| Post::On(Box::new(o)))
        },
        // "the number of counters among creatures you control" (Maester
        // Seymour), "four or more lore counters among Sagas you control"
        // (Tom Bombadil): the same sum, said with "among". Only a plural
        // group: "distribute … counters among one or two target creatures"
        // is a distribution's targets ([counters-on-group]).
        |p| {
            p.word("among")?;
            let o = objects(p)?;
            matches!(o.quant, Quant::Plural).then(|| Post::On(Box::new(o)))
        },
        |p| { p.words("put onto the battlefield with")?; objects(p).map(|o| Post::PutOntoBattlefieldWith(Box::new(o))) },
        |p| {
            p.one_of(&["from among them", "from among those cards", "among them"])?;
            (!p.in_value).then(Post::pool)
        },
        // "cards exiled with it": "it" is the object whose ability exiled
        // them, which on a card's own text is the card (CR 607.2a).
        |p| { p.words("exiled with it")?; Some(Post::ExiledWith(Box::new(self_ref()))) },
        // "the exiled cards used to craft it" (CR 702.167c).
        |p| {
            p.words("used to craft")?;
            let o = alt!(p; |p| p.word("it").map(|_| self_ref()), self_noun)?;
            Some(Post::UsedToCraft(Box::new(o)))
        },
        // "each creature that convoked it" (CR 702.51c, [convoked]).
        |p| {
            p.words("that convoked")?;
            let o = alt!(p; |p| p.word("it").map(|_| self_ref()), self_noun)?;
            Some(Post::Convoked(Box::new(o)))
        },
        // "for each creature it devoured" (CR 702.82b, [devoured]).
        |p| p.words("it devoured").map(|_| Post::Devoured(Box::new(self_ref()))),
        |p| { p.words("exiled with")?; self_noun(p).map(|o| Post::ExiledWith(Box::new(o))) },
        |p| { p.words("exiled with")?; objects(p).map(|o| Post::ExiledWith(Box::new(o))) },
        |p| p.words("you cast").map(|_| Post::Cast(Player::You)),
        |p| p.words("drawn this turn").map(|_| Post::DrawnThisTurn),
        // "named ~" is the name, so neither `SelfRef` nor, in a quote,
        // `Granter`: the string is the same either way.
        |p| { p.word("named")?; p.tok(&Tok::SelfRef)?; Some(Post::Named(PrintedName(p.name.to_string()))) },
        // "target nonland permanent not named ~" (Detention Sphere): any
        // object without that name, this card's copies too ([named-self]).
        |p| { p.words("not named")?; p.tok(&Tok::SelfRef)?; Some(Post::Not(Box::new(Post::Named(PrintedName(p.name.to_string()))))) },
        // "a creature named Hanweir Garrison": another card, by its name.
        |p| { p.word("named")?; super::effects::named_card(p).map(Post::NamedCard) },
        // "that targets you or a creature you control": a player among what
        // it may target (Siren Stormtamer).
        |p| {
            p.one_of(&["that target", "that targets"])?;
            p.word("you")?;
            let r = match p.attempt(|p| { p.word("or")?; objects(p) }) {
                Some(o) => Recipient::Or(vec![Recipient::Player(Player::You), Recipient::Objects(o)]),
                None => Recipient::Player(Player::You),
            };
            Some(Post::TargetsRecipient(Box::new(r)))
        },
        // "that targets only a single creature you control", "that targets
        // only this creature": one object, every target ([targets-only]).
        |p| {
            p.one_of(&["that target only", "that targets only"])?;
            let o = alt!(p;
                |p| { p.words("a single")?; filter(p).map(|filter| Objects { quant: Quant::One, filter }) },
                |p| objects(p).filter(|o| matches!(o.quant, Quant::SelfRef | Quant::Unresolved(_))),
            )?;
            Some(Post::TargetsOnly(Box::new(o)))
        },
        |p| { p.one_of(&["that target", "that targets"])?; objects(p).map(|o| Post::Targets(Box::new(o))) },
        // "a spell that's exactly two colors", "that isn't exactly two colors".
        |p| {
            let not = p.one_of(&["that's exactly", "that are exactly", "that isn't exactly", "that aren't exactly"])?.contains("n't");
            let n = number(p)?;
            p.one_of(&["colors", "color"])?;
            Some(if not { Post::Not(Box::new(Post::ExactlyColors(n))) } else { Post::ExactlyColors(n) })
        },
        // "a spell that's both red and white" (Battlegate Mimic): each of
        // the colors, one alternative of two adjectives ([both-colors]).
        |p| {
            p.words("that's both")?;
            fn one(p: &mut P) -> Option<Adj> {
                let Tok::Word(w) = p.peek()? else { return None };
                let c = color_word(w)?;
                p.bump();
                Some(Adj::Color(c))
            }
            let a = one(p)?;
            p.word("and")?;
            let b = one(p)?;
            Some(Post::ThatIs(Filter { alts: vec![vec![a, b]], ..Filter::default() }))
        },
        |p| { p.word("that's")?; filter(p).map(Post::ThatIs) },
        |p| { let how = marked_this_way(p)?; p.words("this way")?; Some(Post::Marked(how)) },
        // "the number of creatures you controlled that were destroyed this
        // way" (Kaya's Wrath).
        |p| { p.one_of(&["that was", "that were"])?; let how = marked_this_way(p)?; p.words("this way")?; Some(Post::Marked(how)) },
        |p| { p.one_of(&["that wasn't", "that weren't"])?; let how = marked_this_way(p)?; p.words("this way")?; Some(Post::Not(Box::new(Post::Marked(how)))) },
        // "Then put all cards revealed this way that weren't put onto the
        // battlefield into your graveyard" (Genesis Wave): put there by the
        // "you may put" before, "this way" left out ([not-marked-this-way]).
        // Only where the sentence goes on to say where they go: "that
        // weren't put onto the battlefield this turn" is another clause.
        |p| {
            p.one_of(&["that wasn't", "that weren't"])?;
            p.words("put onto the battlefield")?;
            if p.attempt(|p| p.words("this way")).is_none() {
                let next = matches!(p.peek(), Some(Tok::Comma | Tok::Period))
                    || matches!(p.peek_word(), Some("into" | "on"));
                next.then_some(())?;
            }
            Some(Post::Not(Box::new(Post::Marked(Marked::PutOntoBattlefield))))
        },
        // "Put the exiled cards not cast this way on the bottom" (Collected
        // Conjuring): "that weren't", shortened ([not-marked-this-way]).
        |p| { p.word("not")?; let how = marked_this_way(p)?; p.words("this way")?; Some(Post::Not(Box::new(Post::Marked(how)))) },
        |p| p.one_of(&["who doesn't", "who don't"]).map(|_| Post::WhoDoesnt),
        // "For each opponent who does," and never "who does <verb>".
        |p| { p.one_of(&["who does", "who do"])?; matches!(p.peek(), Some(Tok::Comma | Tok::Period)).then_some(Post::WhoDoes) },
        |p| p.words("who can't").map(|_| Post::WhoCant),
        |p| { p.one_of(&["that aren't", "that isn't"])?; p.one_of(&["on", "in"])?; zone(p).map(Post::NotIn) },
        // "card not on the battlefield".
        |p| { p.word("not")?; p.one_of(&["on", "in"])?; zone(p).map(Post::NotIn) },
        |p| { p.one_of(&["that aren't", "that isn't"])?; post(p).map(|q| Post::Not(Box::new(q))) },
        |p| {
            p.words("that entered")?;
            p.attempt(|p| p.words("the battlefield"));
            p.words("under your control this turn")?;
            Some(Post::EnteredUnderThisTurn(Player::You))
        },
        // "nontoken creatures you had enter the battlefield under your
        // control this turn": the same creatures.
        |p| {
            p.words("you had enter the battlefield under your control this turn")?;
            Some(Post::EnteredUnderThisTurn(Player::You))
        },
        |p| p.one_of(&["that entered this turn", "that entered the battlefield this turn"]).map(|_| Post::EnteredThisTurn),
        |p| {
            if p.in_value { return None; }
            p.words("from among")?;
            let mut o = objects(p)?;
            // "from among the nonland permanents they control": who controls
            // them says which they are, so "the" points back to nothing.
            if o.quant == Quant::Unresolved(Hint::Antecedent) && o.filter.posts.iter().any(|q| matches!(q, Post::Controller(_))) {
                o.quant = Quant::All;
            }
            Some(Post::FromAmong(Box::new(o)))
        },
        // "with the greatest mana value among creatures and planeswalkers
        // they control": greatest within those.
        |p| {
            p.words("with the greatest")?;
            let stat = stat(p)?;
            p.word("among")?;
            let among = objects(p)?;
            Some(Post::GreatestAmong { stat, among: Box::new(among) })
        },
        |p| {
            p.words("with the greatest")?;
            let stat = stat(p)?;
            let or_tied = p.attempt(|p| {
                p.words("or tied for the greatest")?;
                // The tie is on the same number the greatest named.
                (super::stat(p)? == stat).then_some(())
            }).is_some();
            Some(Post::Greatest { stat, or_tied })
        },
        // "the creature with the least power" (Porphyry Nodes), "a creature
        // with the least power among creatures they control" (Witch-king).
        |p| {
            p.words("with the least")?;
            let stat = stat(p)?;
            match p.attempt(|p| { p.word("among")?; objects(p) }) {
                Some(among) => Some(Post::LeastAmong { stat, among: Box::new(among) }),
                None => Some(Post::Least(stat)),
            }
        },
        |p| {
            p.one_of(&["that had a counter put on them this way", "that had a counter put on it this way"])?;
            let on = antecedent();
            Some(Post::DidThisWay(Box::new(Event::CountersPut { by: None, counters: Event::counters(Quant::One, None), on })))
        },
        |p| { p.word("who")?; let e = did(p, Player::That)?; p.words("this way")?; Some(Post::DidThisWay(Box::new(e))) },
        |p| { p.word("who")?; p.one_of(&["control", "controls"])?; objects(p).map(|o| Post::WhoControls(Box::new(o))) },
        |p| { p.words("with the same name as")?; let o = pronoun(p)?; Some(Post::SameNameAs(Box::new(o))) },
        // "a nonland card with a different name than that spell" (Tibalt's
        // Trickery) ([different-name-than]).
        |p| {
            p.words("with a different name than")?;
            let o = alt!(p; pronoun, objects)?;
            Some(Post::DifferentNameThan(Box::new(o)))
        },
        // "destroy all permanents with that spell's mana value" (Celestial
        // Kirin): that value, as "with mana value equal to that spell's
        // mana value" says it ([with-its-stat]).
        |p| {
            p.word("with")?;
            if !p.at("that") { return None; }
            let o = pronoun(p)?;
            if o.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
            p.tok(&Tok::Possessive)?;
            let s = stat(p)?;
            if s != Stat::ManaValue { return None; }
            Some(Post::With(Compare { stat: s, op: Op::Eq, value: stat_of(s, o) }))
        },
        // "spells with the same name as a card exiled with ~" (Godsend),
        // "… as a card in their graveyard" (Dragonlord Kolaghan): a name
        // any one such object has ([same-name-as-a]). A target is never
        // chosen inside a filter.
        |p| {
            p.words("with the same name as")?;
            if !p.at("a") && !p.at("an") { return None; }
            let o = objects(p)?;
            (o.quant == Quant::One).then(|| Post::SameNameAs(Box::new(o)))
        },
        |p| p.one_of(&["with the same name as one another", "with the same name"]).map(|_| Post::SameName),
        |p| p.words("dealt damage this way").map(|_| Post::DealtDamageThisWay),
        // "target creature that dealt damage this turn", "creatures that
        // dealt damage to you this turn": the damage it dealt.
        |p| {
            p.words("that dealt damage")?;
            let to = p.attempt(|p| { p.word("to")?; player(p) });
            p.words("this turn")?;
            Some(Post::DealtDamageThisTurn(to))
        },
        // "a creature dealt damage by this creature this turn", "target
        // creature that was dealt damage this turn": the damage dealt to it.
        |p| {
            p.attempt(|p| { p.one_of(&["that", "who"])?; p.one_of(&["was", "were"]) });
            p.word("dealt")?;
            let combat = p.attempt(|p| p.word("combat")).is_some();
            p.word("damage")?;
            let by = p.attempt(|p| { p.word("by")?; objects(p) }).map(Box::new);
            p.words("this turn")?;
            Some(Post::WasDealtDamageThisTurn { by, combat })
        },
        // "each nonland permanent … whose controller was dealt combat damage
        // by this creature this turn": what is said of its controller.
        |p| {
            p.words("whose controller")?;
            p.attempt(|p| p.word("was"));
            let of = post(p)?;
            Some(Post::ControllerIs(Box::new(of)))
        },
        |p| p.words("that were cast this turn").map(|_| Post::WasCastThisTurn),
        // "for each other spell cast this turn" (Thrasta): the same, its
        // relative pronoun and verb left out ([cast-this-turn-by-anyone]).
        |p| p.words("cast this turn").map(|_| Post::WasCastThisTurn),
        |p| {
            p.words("that attacked")?;
            let this_combat = p.one_of(&["this combat", "this turn"])? == "this combat";
            Some(Post::Attacked { this_combat })
        },
        // "all untapped creatures that didn't attack this turn" (Season of
        // the Witch): never declared as an attacker then ([didnt-attack]).
        |p| {
            p.words("that didn't attack")?;
            let this_combat = p.one_of(&["this combat", "this turn"])? == "this combat";
            Some(Post::Not(Box::new(Post::Attacked { this_combat })))
        },
        |p| p.words("who lost life this turn").map(|_| Post::LostLifeThisTurn),
        // "target player who controls more creatures than they do" (Oath of
        // Druids): "they" is the player choosing, said before
        // ([controls-more-than]).
        |p| {
            p.word("who")?;
            p.one_of(&["controls", "control"])?;
            // "who controls fewer creatures than you" (Voice of Many): the
            // mirror.
            let more = p.one_of(&["more", "fewer"])? == "more";
            let what = filter(p)?;
            p.word("than")?;
            let than = alt!(p;
                |p| p.word("you").map(|_| Player::You),
                |p| p.word("they").map(|_| Player::That),
            )?;
            p.attempt(|p| p.word("do"));
            Some(if more { Post::ControlsMoreThan { what, than } } else { Post::ControlsFewerThan { what, than } })
        },
        // "target player who has more cards in hand than they do" (Oath of
        // Scholars), as [controls-more-than] reads "controls more".
        |p| {
            p.words("who has more")?;
            let what = super::conditions::holding(p)?;
            p.word("than")?;
            let than = alt!(p;
                |p| p.word("you").map(|_| Player::You),
                |p| p.word("they").map(|_| Player::That),
            )?;
            p.attempt(|p| p.word("do"));
            Some(Post::HasMoreThan { what, than })
        },
        // "target player who controls more creatures than they do and is
        // their opponent" (Oath of Druids): "their" is the player choosing.
        |p| {
            if !p.next_words_are(&["and", "is", "their", "opponent"]) {
                return None;
            }
            p.words("and is their opponent").map(|_| Post::OpponentOf(Player::That))
        },
        // "who attacked you or a planeswalker you control this turn".
        |p| {
            p.words("who attacked")?;
            let v = attacked_list(p)?;
            p.words("this turn")?;
            Some(Post::AttackedThisTurn(v))
        },
        // "the number of opponents you attacked this turn" (Battlefront):
        // only after a noun for players ([opponents-you-attacked]).
        |p| {
            let head = match p.t.get(p.i.wrapping_sub(1)) {
                Some(Tok::Word(w)) => w.clone(),
                _ => String::new(),
            };
            if !matches!(head.as_str(), "opponents" | "opponent" | "players" | "player") {
                return None;
            }
            p.words("you attacked this turn")?;
            Some(Post::WereAttackedBy(Player::You))
        },
        |p| { p.words("that could produce")?; mana(p).map(Post::CouldProduce) },
        // "that is snow or could produce {C}": either predicate.
        |p| {
            p.words("that is")?;
            let f = filter(p)?;
            p.words("or could produce")?;
            let m = mana(p)?;
            Some(Post::Either(vec![Post::ThatIs(f), Post::CouldProduce(m)]))
        },
        |p| {
            p.word("with")?;
            let n = number(p)?;
            p.words("or more card types among them")?;
            Some(Post::CardTypesAmongAtLeast(n))
        },
        |p| {
            p.word("with")?;
            let n = number(p)?;
            p.words("or more")?;
            let color = color_word(p.peek_word()?)?;
            p.bump();
            p.words("mana symbols among their mana costs")?;
            Some(Post::Total(Compare { stat: Stat::ManaSymbols(color), op: Op::Ge, value: Amount::N(n) }))
        },
        // "a creature card put into a graveyard this way"
        // ([put-into-this-way]): graveyards only.
        |p| {
            p.attempt(|p| p.one_of(&["that was", "that were"]));
            p.words("put into")?;
            let to = zone(p)?;
            if !matches!(to, Zone::AGraveyard | Zone::Graveyard(_)) { return None; }
            p.words("this way")?;
            Some(Post::PutIntoThisWay(to))
        },
        // "cards exiled from their hand this way".
        |p| {
            let how = marked(p)?;
            p.word("from")?;
            let from = zone(p)?;
            p.words("this way")?;
            Some(Post::MarkedFrom { how, from })
        },
        |p| p.words("with that name").map(|_| Post::WithThatName),
        // "[with mana value 2 or less]": the words cleave removes.
        |p| {
            p.tok(&Tok::Other('['))?;
            let mut v = vec![post(p)?];
            while let Some(q) = p.attempt(post) { v.push(q); }
            p.tok(&Tok::Other(']'))?;
            Some(Post::Cleave(v))
        },
        |p| { p.words("other than")?; p.one_of(&["a", "an"])?; filter(p).map(Post::OtherThan) },
        // "target creature you control other than that creature" (Pawpatch
        // Recruit, [other-than-it]): one object a reference names, bound as
        // any reference is. Not "other than the chosen creature" yet: Loki,
        // Lord of Misrule's "becomes a copy of that creature" after it binds
        // each creature to itself.
        |p| {
            p.words("other than")?;
            let o = objects(p)?;
            (matches!(o.quant, Quant::Unresolved(_))
                && o.filter.or.is_none()
                && !o.filter.posts.contains(&Post::Marked(Marked::Chosen)))
            .then(|| Post::OtherThanObject(Box::new(o)))
        },
        // "you've cycled or discarded this turn".
        |p| {
            p.word("you've")?;
            let verb = |p: &mut P| alt!(p;
                |p| p.word("cycled").map(|_| PastVerb::Cycled),
                |p| p.word("discarded").map(|_| PastVerb::Discarded),
                |p| p.word("sacrificed").map(|_| PastVerb::Sacrificed),
            );
            let mut verbs = vec![verb(p)?];
            while let Some(v) = p.attempt(|p| { p.word("or")?; verb(p) }) { verbs.push(v); }
            p.words("this turn")?;
            Some(Post::DoneThisTurn { who: Player::You, verbs })
        },
        // "for each permanent sacrificed this turn" (The Balrog, Durin's
        // Bane): sacrificed by any player ([sacrificed-this-turn]).
        |p| {
            p.words("sacrificed this turn")?;
            Some(Post::DoneThisTurn { who: Player::APlayer, verbs: vec![PastVerb::Sacrificed] })
        },
        |p| p.one_of(&["they've cast this turn", "that player has cast this turn"]).map(|_| Post::CastThisTurn(Player::That)),
        // "that player or that planeswalker's controller controls".
        |p| {
            let a = player_simple(p)?;
            p.word("or")?;
            let b = player(p)?;
            p.one_of(&["controls", "control"])?;
            Some(Post::Controller(Player::OneOf(vec![a, b])))
        },
        |p| p.one_of(&["that are one or more colors", "that's one or more colors"]).map(|_| Post::OneOrMoreColors),
        |p| p.words("with the chosen name").map(|_| Post::WithChosenName),
        |p| p.words("of each permanent type").map(|_| Post::OfEachPermanentType),
        // "each card they find": found by the search a condition named.
        |p| {
            let by = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?;
            p.one_of(&["find", "finds"])?;
            Some(Post::MarkedBy { how: Marked::Found, by })
        },
        // "with lesser mana value", "with equal or lesser mana value": than
        // the object the ability is about.
        |p| {
            p.word("with")?;
            let op = alt!(p;
                |p| p.words("equal or lesser").map(|_| Op::Le),
                |p| p.word("lesser").map(|_| Op::Lt),
                |p| p.words("equal or greater").map(|_| Op::Ge),
                |p| p.word("greater").map(|_| Op::Gt),
            )?;
            let stat = stat(p)?;
            Some(Post::With(Compare { stat, op, value: stat_of(stat, antecedent()) }))
        },
        |p| p.words("with different names").map(|_| Post::DifferentNames),
        // "two target creatures controlled by different players"
        // ([different-controllers]).
        |p| p.words("controlled by different players").map(|_| Post::DifferentControllers),
        // "with a name originally printed in the Antiquities expansion"
        // (CR 206.3) ([originally-printed-in]).
        |p| {
            p.words("with a name originally printed in the")?;
            let set = alt!(p;
                |p| p.words("arabian nights").map(|_| OriginalSet::ArabianNights),
                |p| p.word("antiquities").map(|_| OriginalSet::Antiquities),
                |p| p.word("homelands").map(|_| OriginalSet::Homelands),
            )?;
            p.word("expansion")?;
            Some(Post::NameOriginallyPrintedIn(set))
        },
        // "three or more creatures with different powers".
        |p| {
            p.words("with different")?;
            alt!(p;
                |p| p.word("powers").map(|_| Stat::Power),
                |p| p.word("toughnesses").map(|_| Stat::Toughness),
                |p| p.words("mana values").map(|_| Stat::ManaValue),
            ).map(Post::DifferentValues)
        },
        |p| { let pl = player_simple(p)?; p.one_of(&["owns", "own"])?; Some(Post::Owner(pl)) },
        |p| {
            let by = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?;
            let how = marked(p)?;
            p.words("this way")?;
            Some(Post::MarkedBy { how, by })
        },
        // "creatures you control each with power greater than its base power":
        // "each" says the post holds of every one, as it would anyway.
        |p| { p.words("each with")?; compare(p).map(itself).map(Post::With) },
        |p| { let pl = player_simple(p)?; p.one_of(&["casts", "cast"])?; Some(Post::Cast(pl)) },
    )
}

/// "other than this creature", "exiled with this artifact": the card by its
/// own noun. That noun names one object already, so it takes no posts: what
/// trails it qualifies the objects the phrase is said of. "Creatures you
/// control other than this creature with total power 10 or greater" bounds
/// the tapped creatures' power, and Ichorid's "a black creature card other
/// than this card from your graveyard" is a card in your graveyard.
fn self_noun(p: &mut P) -> Option<Objects> {
    alt!(p;
        |p| p.card_name(),
        |p| {
            p.word("this")?;
            let alts: Vec<Vec<Adj>> = p.attempt(group).into_iter().collect();
            let kind = p.attempt(|p| kind(p).filter(|k| !matches!(k, Noun::Counter(_))));
            this_noun(&Filter { alts, kind, ..Filter::default() })
        },
    )
}

/// What "this" and the filter after it name: the card itself, whatever the
/// noun ("this creature", "this Aura", "this spell", "this card"), since
/// "this [descriptor]" is that object even where it no longer has that
/// quality (CR 700.7) and Oracle's noun is shorthand for "this card"
/// ([self-reference]). A zone after it stays ("this card from your
/// graveyard"). "This ability" is the ability, which is no card (CR
/// 113.1). `None` where the words are not one descriptor.
fn this_noun(f: &Filter) -> Option<Objects> {
    let descriptor = |a: &Adj| matches!(a, Adj::Type(w) | Adj::Subtype(w) | Adj::Supertype(w) if is_self_descriptor(w));
    let object_noun = |k: &Option<Noun>| {
        matches!(
            k,
            None | Some(Noun::Card | Noun::Spell | Noun::Token | Noun::Permanent)
        )
    };
    if f.or.is_some() {
        return None;
    }
    match (f.alts.as_slice(), &f.kind) {
        ([], Some(Noun::Ability)) if f.posts.is_empty() => Some(Objects {
            quant: Quant::ThisAbility,
            filter: Filter::default(),
        }),
        ([], Some(_)) if object_noun(&f.kind) => Some(self_ref_in(f.posts.clone())),
        ([g], k) if !g.is_empty() && g.iter().all(descriptor) && object_noun(k) => {
            Some(self_ref_in(f.posts.clone()))
        }
        _ => None,
    }
}

/// Rod of Absorption: "any number of spells from among cards exiled with
/// this artifact with total mana value X or less": a total bounds the
/// objects chosen, not the set they are chosen from, whose total nobody
/// picks (its ruling: "you cast as many spells with total mana value X or
/// less from among the exiled cards as you would like").
fn total_of_the_chosen(q: Post) -> Vec<Post> {
    match q {
        Post::FromAmong(mut o) if matches!(o.filter.posts.last(), Some(Post::Total(_))) => {
            let total = o.filter.posts.pop().expect("matched a last post");
            vec![Post::FromAmong(o), total]
        }
        // Kotose: "target card other than a basic land card from an
        // opponent's graveyard": where the card is is the target's, as
        // after "other than this card" ([after-self-noun]).
        Post::OtherThan(mut f) if matches!(f.posts.last(), Some(Post::In(_) | Post::From(_))) => {
            let zone = f.posts.pop().expect("matched a last post");
            vec![Post::OtherThan(f), zone]
        }
        q => vec![q],
    }
}

/// Posts that come as more than one: "that each have a different mana value
/// X or less" says the values differ and bounds each.
fn posts_one(p: &mut P, counter: bool) -> Option<Vec<Post>> {
    alt!(p;
        // "creatures other than ~ and the chosen creature get -2/-2" (Zenos
        // yae Galvus): other than each, so two posts ([other-than-self-and]).
        // Only the card and one object referred back to.
        |p| {
            p.words("other than")?;
            let me = self_noun(p)?;
            if me.quant == Quant::Granter { return None; }
            p.word("and")?;
            let o = objects(p)?;
            (matches!(o.quant, Quant::Unresolved(_)) && o.filter.or.is_none()).then_some(())?;
            Some(vec![Post::OtherThanSelf, Post::OtherThanObject(Box::new(o))])
        },
        // "an ability of an artifact, creature, or land that isn't a mana
        // ability" (Immolation Shaman): the ability's source, and what is
        // said of an ability after it is the ability's ([ability-of]).
        |p| {
            if !matches!(p.t.get(p.i.checked_sub(1)?), Some(Tok::Word(w)) if w == "ability") { return None; }
            // "If an ability of an artifact … is countered this way, that
            // permanent loses all abilities" (Tishana's Tidebinder): "that
            // permanent" is the ability's source, which no reference back
            // reaches inside this post yet.
            if matches!(p.t.get(p.i.checked_sub(3)?), Some(Tok::Word(w)) if w == "if") { return None; }
            p.word("of")?;
            let mut source = objects(p)?;
            let not_mana = Post::Not(Box::new(Post::ThatIs(Filter {
                alts: vec![vec![Adj::Ability(AbilityKind::Mana)]],
                kind: Some(Noun::Ability),
                ..Filter::default()
            })));
            let mut v = Vec::new();
            if source.filter.posts.last() == Some(&not_mana) {
                source.filter.posts.pop();
                v.push(not_mana);
            }
            v.insert(0, Post::AbilityOf(Box::new(source)));
            Some(v)
        },
        // "for each experience counter you have": a player's counters (CR
        // 122.1). Only after a counter: "cards you have" is no such thing.
        |p| {
            if !counter {
                return None;
            }
            let who = player(p)?;
            // "its controller has" (Phyresis Outbreak) names a player
            // through an object each pass of a loop picks: not read here.
            if matches!(who, Player::ControllerOf(_) | Player::OwnerOf(_)) {
                return None;
            }
            p.one_of(&["have", "has"])?;
            Some(vec![Post::OnPlayer(who)])
        },
        // "Each creature that's enchanted by an Aura you control" (Eriette).
        |p| {
            p.attempt(|p| p.one_of(&["that's", "that are"]));
            p.words("enchanted by")?;
            let by = objects(p)?;
            Some(vec![Post::EnchantedBy(Box::new(by))])
        },
        |p| {
            p.words("that each have a different")?;
            let stat = stat(p)?;
            let mut v = vec![Post::DifferentValues(stat)];
            if let Some((op, value)) = p.attempt(comparison) {
                v.push(Post::With(Compare { stat, op, value }));
            }
            Some(v)
        },
        // "a card with the same name as that spell in your graveyard": a
        // reference back names its object already, so the zone after it is
        // the card's ([same-name-zone]).
        |p| {
            p.words("with the same name as")?;
            let mut o = pronoun(p)?;
            if o.quant != Quant::Unresolved(Hint::Antecedent) || !matches!(o.filter.posts.last(), Some(Post::In(_))) {
                return None;
            }
            let zone = o.filter.posts.pop()?;
            Some(vec![Post::SameNameAs(Box::new(o)), zone])
        },
        // "target card that's an instant or sorcery from your graveyard": the
        // posts after the types are the card's, not the types'.
        |p| {
            p.word("that's")?;
            p.one_of(&["a", "an"])?;
            let mut f = filter(p)?;
            let posts = std::mem::take(&mut f.posts);
            let mut v = vec![Post::ThatIs(f)];
            v.extend(posts);
            Some(v)
        },
        // "cards that are black or red from all graveyards", "permanents
        // that are Spirits and/or enchantments": a filter's alternatives, the
        // posts after them the objects'. "That are tapped and attacking" is
        // both states at once, which alternatives cannot say, so it is left
        // to the token rule that reads it.
        |p| {
            p.words("that are")?;
            let mut f = filter(p)?;
            let states = f.alts.len() > 1 && f.alts.iter().all(|g| g.iter().all(|a| matches!(a, Adj::State(_))));
            if states { return None; }
            let posts = std::mem::take(&mut f.posts);
            let mut v = vec![Post::ThatIs(f)];
            v.extend(posts);
            Some(v)
        },
        // Only a counter is "on" something; elsewhere "on" starts a destination.
        |p| post(p).filter(|q| counter || !matches!(q, Post::On(_))).map(total_of_the_chosen),
    )
}

/// What a player did, said after "who" with the player understood: "drew a
/// card", "searches a library".
pub(super) fn did(p: &mut P, who: Player) -> Option<Event> {
    alt!(p;
        |p| { p.one_of(&["drew", "draws", "draw"])?; p.words("a card")?; Some(Event::Draws(who.clone())) },
        |p| {
            p.one_of(&["searched", "searches", "search"])?;
            let zone = alt!(p;
                |p| p.words("a library").map(|_| Zone::ALibrary),
                |p| { let w = whose(p)?; p.word("library")?; Some(Zone::Library(w)) },
            )?;
            Some(Event::Searches { who: who.clone(), zone })
        },
        // "each player who discarded a card this way" (Borderland
        // Explorer) ([who-did-this-way]).
        |p| { p.one_of(&["discarded", "discard"])?; let what = objects(p)?; Some(Event::Discards { who: who.clone(), what }) },
        // "the number of opponents who investigated this way" (Wernog,
        // Rider's Chaplain): a keyword action in the past, the "may" before
        // taken ([who-did-this-way]).
        |p| {
            let past = p.peek_word()?;
            let action = past.strip_suffix('d').filter(|a| a.ends_with('e') && vocab().keyword_actions.contains(*a))?.to_string();
            p.bump();
            Some(Event::Performs { who: who.clone(), action })
        },
    )
}

/// "That opponent may put …" (Metamorphose), "the top card of that
/// opponent's library" (Gonti, Night Minister): the opponent an earlier
/// clause named, said by what it is ([that-player]). Not after "for each
/// opponent," in the sentence: a target there is one per opponent (Omega,
/// Heartless Evolution), which a later reference back would bind once.
fn that_opponent(p: &mut P) -> Option<Player> {
    let w = |s: &str| Tok::Word(s.into());
    let said: Vec<&Tok> = p.t[..p.i.min(p.t.len())]
        .iter()
        .rev()
        .take_while(|t| **t != Tok::Period)
        .collect();
    if said
        .windows(3)
        .any(|x| *x[0] == Tok::Comma && *x[1] == w("opponent") && *x[2] == w("each"))
    {
        return None;
    }
    p.words("that opponent").map(|_| Player::That)
}

/// Players that can stand before "controls" without eating an object noun.
pub(super) fn player_simple(p: &mut P) -> Option<Player> {
    alt!(p;
        |p| p.words("target player").map(|_| Player::Target),
        |p| p.words("target opponent").map(|_| Player::TargetOpponent),
        |p| p.one_of(&["an opponent", "one of your opponents"]).map(|_| Player::AnOpponent),
        |p| p.words("your opponents").map(|_| Player::EachOpponent),
        |p| p.words("that attacking player").map(|_| Player::AttackingPlayer),
        |p| p.words("that player").map(|_| Player::That),
        first_player_chose,
        that_opponent,
        |p| p.words("defending player").map(|_| Player::DefendingPlayer),
        |p| p.words("enchanted player").map(|_| Player::Enchanted),
        |p| p.words("the chosen player").map(|_| Player::Chosen),
        |p| p.words("a player").map(|_| Player::APlayer),
        |p| p.words("its controller").map(|_| Player::ControllerOf(Box::new(antecedent()))),
        |p| p.word("they").map(|_| Player::That),
    )
}

pub(super) fn quant(p: &mut P) -> Option<Quant> {
    alt!(p;
        |p| { p.words("one or two target")?; Some(Quant::Target { n: Amount::Between(1, 2), up_to: false }) },
        |p| { p.words("one , two , or three target")?; Some(Quant::Target { n: Amount::Between(1, 3), up_to: false }) },
        |p| { p.words("up to")?; let n = amount(p)?; p.word("target")?; Some(Quant::Target { n, up_to: true }) },
        |p| { p.words("up to")?; amount(p).map(Quant::UpTo) },
        |p| p.words("another target").map(|_| Quant::OtherTarget { n: Amount::N(1), up_to: false, than: OtherThan::Source }),
        |p| p.words("a second target").map(|_| Quant::OtherTarget { n: Amount::N(1), up_to: false, than: OtherThan::EarlierTargets }),
        |p| p.words("any number of other target").map(|_| Quant::AnyNumberOfOtherTarget),
        |p| p.words("any number of target").map(|_| Quant::AnyNumberOfTarget),
        |p| p.words("a prime number of").map(|_| Quant::PrimeNumber),
        |p| { let n = amount(p)?; p.word("target")?; Some(Quant::Target { n, up_to: false }) },
        |p| { let n = amount(p)?; p.words("or more")?; Some(Quant::AtLeast(n)) },
        |p| { p.words("at least")?; amount(p).map(Quant::AtLeast) },
        |p| { let n = amount(p)?; p.words("or fewer").map(|_| Quant::AtMost(n)) },
        |p| p.word("target").map(|_| Quant::Target { n: Amount::N(1), up_to: false }),
        |p| p.words("the next").map(|_| Quant::Next),
        |p| p.word("additional").map(|_| Quant::Additional),
        // "each other creature": the "other" is the filter's own word.
        |p| p.word("each").map(|_| Quant::Each),
        |p| p.words("all the").map(|_| Quant::All),
        |p| p.word("all").map(|_| Quant::All),
        |p| p.word("another").map(|_| Quant::Another),
        |p| p.words("any number of").map(|_| Quant::AnyNumber),
        |p| p.one_of(&["a", "an"]).map(|_| Quant::One),
        // "a copy of any creature on the battlefield": one, of the chooser's
        // pick, as "a" would be.
        |p| p.word("any").map(|_| Quant::One),
        |p| amount(p).map(Quant::N),
    )
}

pub(super) fn pronoun(p: &mut P) -> Option<Objects> {
    alt!(p;
        |p| p.card_name(),
        // "the creature it haunts" (Orzhov Pontiff), "the creature this
        // card haunts" (Seize the Soul): the object its haunt ability
        // targeted (CR 702.55b) ([haunted]). Before "the creature", which
        // would read the reference and leave "it haunts".
        |p| {
            p.words("the creature")?;
            p.one_of(&["it haunts", "this card haunts"])?;
            Some(Objects { quant: Quant::Haunted, filter: Filter::default() })
        },
        // "this creature" names the card by its own type, so a list after
        // it is a second object, read by `self_and_more`.
        // A filter that read a list ("this creature or another …") is
        // neither: `this_noun` takes one descriptor.
        |p| {
            p.word("this")?;
            let f = filter(p)?;
            match with_others(Quant::SelfRef, f) {
                Objects { quant: Quant::WithOthers(me), filter } => {
                    this_noun(&me.filter)?;
                    Some(Objects { quant: Quant::WithOthers(Box::new(self_ref())), filter })
                }
                o => this_noun(&o.filter),
            }
        },
        |p| p.one_of(&["each of them", "it", "them", "they"]).map(|_| antecedent()),
        // "put X counters on him", "he deals damage": Oracle text gives a
        // gendered pronoun only to a character card naming itself.
        |p| p.one_of(&["him", "her", "he", "she"]).map(|_| self_ref()),
        // "the rest of the exiled cards".
        |p| {
            p.words("the rest of")?;
            let among = pronoun(p)?;
            // "Put the rest of the cards on the bottom" (Winota), "the rest
            // of those cards": what the earlier choice left of the cards
            // looked at, which `Rest` says ([the-other]); a reference back
            // would be the card just chosen.
            let bare = Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: Filter { kind: Some(Noun::Card), ..Filter::default() } };
            if among == bare {
                return Some(Objects { quant: Quant::Unresolved(Hint::Rest), filter: Filter::default() });
            }
            Some(Objects { quant: Quant::Unresolved(Hint::Rest), filter: Filter { posts: vec![Post::FromAmong(Box::new(among))], ..Filter::default() } })
        },
        // "the top half of their library, rounded up".
        |p| {
            p.words("the top half of")?;
            let w = whose(p)?;
            p.word("library")?;
            p.tok(&Tok::Comma)?;
            p.word("rounded")?;
            let round_up = p.one_of(&["up", "down"])? == "up";
            let library = Objects { quant: Quant::Plural, filter: Filter { kind: Some(Noun::Card), posts: vec![Post::In(Zone::Library(w.clone()))], ..Filter::default() } };
            let n = Amount::Half { of: Box::new(Amount::CountOf(Box::new(library))), round_up };
            Some(Objects { quant: Quant::N(n), filter: Filter { kind: Some(Noun::Card), posts: vec![Post::In(Zone::TopOfLibrary(w))], ..Filter::default() } })
        },
        // "half the cards in their hand, rounded up", "half the nonland
        // permanents they control of their choice, rounded down" (Lord
        // Xander, the Collector): that many of the set, half its count
        // rounded as said ([half-the-objects]).
        |p| {
            p.words("half the")?;
            let f = filter(p)?;
            if f.kind.is_none() && f.alts.is_empty() { return None; }
            // Or "Round down each time." after the sentence (Pox Plague).
            let round_up = super::amounts::rounded(p)?;
            let mut counted = f.clone();
            counted.posts.retain(|q| !matches!(q, Post::ChosenBy(_)));
            let n = Amount::Half { of: Box::new(Amount::CountOf(Box::new(Objects { quant: Quant::Plural, filter: counted }))), round_up };
            Some(Objects { quant: Quant::N(n), filter: f })
        },
        // "If a spell cast this way would be put into your graveyard, exile
        // it instead. If X is 10 or more, copy each of those spells twice"
        // (Finale of Promise): every spell the ability cast, as "each spell
        // cast this way" says it ([those-spells-cast]). "This way" said
        // first is what makes them the cast ones.
        |p| {
            let cast_this_way = p.t[..p.i].windows(3).any(|w| {
                matches!(w, [Tok::Word(a), Tok::Word(b), Tok::Word(c)] if a == "cast" && b == "this" && c == "way")
            });
            p.words("each of those spells")?;
            cast_this_way.then(|| Objects {
                quant: Quant::Each,
                filter: Filter { kind: Some(Noun::Spell), posts: vec![Post::Marked(Marked::Cast)], ..Filter::default() },
            })
        },
        // "each of those creatures": the earlier noun, each one.
        |p| { p.words("each of")?; let o = pronoun(p)?; (o.quant == Quant::Unresolved(Hint::Antecedent)).then_some(o) },
        |p| p.words("the rest").map(|_| Objects { quant: Quant::Unresolved(Hint::Rest), filter: Filter::default() }),
        // "An opponent chooses one of those cards. … You may cast the other
        // cards" (Emergent Ultimatum): what the choice left, as "the rest of
        // the cards" ([the-other]).
        |p| p.one_of(&["the other cards", "the other", "the others"]).map(|_| Objects { quant: Quant::Unresolved(Hint::Rest), filter: Filter::default() }),
        // "twice that many of each of those kinds of counters": the counters
        // an event named, kind by kind.
        |p| p.words("each of those kinds of counters").map(|_| Objects {
            quant: Quant::Unresolved(Hint::Antecedent),
            filter: Filter { kind: Some(Noun::Counter(None)), ..Filter::default() },
        }),
        // "Put both cards onto the battlefield": the two just named.
        |p| { p.word("both")?; let f = filter(p)?; Some(Objects { quant: Quant::Unresolved(Hint::Both), filter: f }) },
        |p| {
            p.words("up to")?;
            let n = amount(p)?;
            p.words("of them")?;
            Some(Objects { quant: Quant::UpTo(n), filter: Filter { posts: vec![Post::pool()], ..Filter::default() } })
        },
        // "You may cast up to three of the copies" (Baron Helmut Zemo):
        // some of the objects said before, picked from among them.
        |p| {
            p.words("up to")?;
            let n = amount(p)?;
            p.word("of")?;
            let among = pronoun(p)?;
            if among.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
            Some(Objects { quant: Quant::UpTo(n), filter: Filter { posts: vec![Post::FromAmong(Box::new(among))], ..Filter::default() } })
        },
        |p| {
            let n = amount_a(p)?;
            let of_them = p.attempt(|p| p.words("of them")).is_some();
            // A bare number names the cards just found: "put one onto the
            // battlefield" is one of them ([one-of-them]).
            // "Target opponent chooses one." (Intuition): the bare number
            // ends the choice, and is one of the cards just revealed.
            let chooses = p.i >= 2
                && matches!(&p.t[p.i - 2], Tok::Word(w) if w == "chooses" || w == "choose")
                && matches!(p.peek(), Some(Tok::Period));
            // "look at the top four cards of your library, exile one face
            // down" (Clone Shell): one of them, exiled face down. Only in
            // the look's own sentence: Vivien, Champion of the Wilds' "…
            // of your library. Exile one face down and put the rest …. For
            // as long as it remains exiled, you may cast it" would read,
            // since the resolver's `as_rest` makes that "it" the rest.
            let face_down = p.at("face")
                && matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if w == "down")
                && p.i >= 3
                && matches!(p.t[p.i - 3], Tok::Comma);
            if !of_them && !chooses && !face_down && !matches!(p.peek_word(), Some("onto" | "into" | "on")) { return None; }
            Some(Objects { quant: Quant::N(n), filter: Filter { posts: vec![Post::pool()], ..Filter::default() } })
        },
        // Spinerock Tyrant: "you may copy it. If you do, those spells gain
        // wither": the spell copied and its copy (a copy of a spell is a
        // spell, CR 707.10), where "that spell" would be one of them.
        |p| {
            // A copy made in an earlier sentence: "copy each of those
            // spells twice" (Finale of Promise) is the verb of this one,
            // and its spells are the ones cast before.
            let sentence = p.t[..p.i].iter().rposition(|t| matches!(t, Tok::Period)).unwrap_or(0);
            let copied = p.t[..sentence].iter().any(|t| matches!(t, Tok::Word(w) if w == "copy"));
            p.words("those spells")?;
            copied.then(|| Objects {
                quant: Quant::Unresolved(Hint::OriginalAndCopies),
                filter: Filter { kind: Some(Noun::Spell), ..Filter::default() },
            })
        },
        // Duplicant's "the last creature card exiled with it": only of cards
        // exiled with an object, where the order they were exiled in is kept.
        |p| {
            // Looked ahead, so "the last chosen color" moves no break point.
            if !p.at("the") || !matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if w == "last") || !p.ahead("exiled with") { return None; }
            p.words("the last")?;
            let f = filter(p)?;
            f.posts.iter().any(|q| matches!(q, Post::ExiledWith(_))).then_some(Objects { quant: Quant::Last, filter: f })
        },
        |p| {
            let start = p.i;
            p.one_of(&["that", "those", "the"])?;
            // "the exiled card", "the token", "those creatures".
            let mut marked = p.attempt(marked);
            let mut f = filter(p)?;
            // "the card you exiled" (Flesh): the card exiled this way, by
            // the instruction before ([card-you-exiled]).
            if marked.is_none() && f.kind == Some(Noun::Card) && exiled_earlier(&p.t[..start]) && p.attempt(|p| p.words("you exiled")).is_some() {
                marked = Some(Marked::Exiled);
            }
            match marked {
                // Isochron Scepter's "{2}, {T}: You may copy the exiled card":
                // nothing in this ability exiled it, so it is the card its
                // linked ability exiled with this object (CR 607.2a). An
                // instant's paragraphs are one spell, so there it is what
                // another of them exiled.
                // "the exiled cards used to craft it": the cards the craft
                // ability exiled (CR 702.167c), linked as Isochron Scepter's.
                Some(Marked::Exiled) if f.posts.iter().any(|q| matches!(q, Post::UsedToCraft(_))) => {
                    f.posts.insert(0, Post::Marked(Marked::Exiled));
                    return Some(Objects { quant: Quant::Unresolved(Hint::Linked), filter: f });
                }
                Some(Marked::Exiled) if !p.spell && !exiled_earlier(&p.t[..start]) => {
                    f.posts.insert(0, Post::ExiledWith(Box::new(self_ref())));
                    return Some(Objects { quant: Quant::Unresolved(Hint::Linked), filter: f });
                }
                // Dance of Many's "When this enchantment leaves the
                // battlefield, exile the token": a token its linked ability
                // created (CR 607.1), where this one created none.
                None if f.kind == Some(Noun::Token)
                    && f.alts.is_empty()
                    && f.posts.is_empty()
                    && !p.spell
                    && !created_earlier(&p.t[..start]) =>
                {
                    f.posts.insert(0, Post::CreatedWith(Box::new(self_ref())));
                    return Some(Objects { quant: Quant::Unresolved(Hint::Linked), filter: f });
                }
                // Chaos Wand's "exiles cards … until they exile an instant or
                // sorcery card. … Then put the exiled cards that weren't cast
                // this way on the bottom": every card exiled, not the one
                // found ([dig-pile]).
                Some(m @ (Marked::Exiled | Marked::Revealed))
                    if plural_noun(&p.t[start..p.i])
                        && p.t[..start].iter().any(|t| matches!(t, Tok::Word(w) if w == "until")) =>
                {
                    f.posts.insert(0, Post::Marked(m));
                    return Some(Objects { quant: Quant::Unresolved(Hint::Pile), filter: f });
                }
                // Dreams of Steel and Oil's "You choose an artifact or
                // creature card from it, then choose an artifact or creature
                // card from their graveyard. Exile the chosen cards": every
                // card chosen, not the last ([marked-pool]).
                Some(Marked::Chosen) if plural_noun(&p.t[start..p.i]) => {
                    f.posts.insert(0, Post::Marked(Marked::Chosen));
                    return Some(Objects { quant: Quant::Unresolved(Hint::Pile), filter: f });
                }
                Some(m) => f.posts.insert(0, Post::Marked(m)),
                // Balustrade Spy's "reveals cards … until they reveal a land
                // card, then puts those cards into their graveyard": every
                // card revealed, not the land alone ([listed-objects]).
                None if matches!(&p.t[start], Tok::Word(w) if w == "those")
                    && f == Filter { kind: Some(Noun::Card), ..Filter::default() }
                    && revealed_until_in_sentence(&p.t[..start]) =>
                {
                    f.posts.push(Post::Marked(Marked::Revealed));
                    return Some(Objects { quant: Quant::All, filter: f });
                }
                // Arm the Cathars' "target creature gets +3/+3, up to one
                // other target creature gets +2/+2, and up to one other
                // target creature gets +1/+1. Those creatures gain
                // vigilance": a plural "those" after two or more targets of
                // the same ability (or mode) is every one of them, not the
                // last ([listed-objects]).
                None if matches!(&p.t[start], Tok::Word(w) if w == "those")
                    && f.posts.is_empty()
                    && f.or.is_none()
                    && plural_type_noun(&p.t[start + 1..p.i])
                    && targets_in_mode(&p.t[..start]) >= 2 =>
                {
                    return Some(Objects { quant: Quant::Unresolved(Hint::Listed), filter: f });
                }
                // Toluz, Clever Conductor's "put the cards exiled with it
                // into their owner's hand": every card its linked ability
                // ever exiled (CR 607.2a), not one firing's cards, so the
                // set is described, not pointed back at ([exiled-with-it]).
                // Spellweaver Helix's "one of the cards exiled with this
                // artifact" is one of them, the "of" arm's to read.
                None if matches!(&p.t[start], Tok::Word(w) if w == "the")
                    && !matches!(start.checked_sub(1).map(|i| &p.t[i]), Some(Tok::Word(w)) if w == "of")
                    && plural_noun(&p.t[start..p.i])
                    && f.posts.iter().any(|q| matches!(q, Post::ExiledWith(w) if w.quant == Quant::SelfRef)) =>
                {
                    return Some(Objects { quant: Quant::All, filter: f });
                }
                None => {}
            }
            Some(Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: f })
        },
        |p| { p.word("enchanted")?; let f = filter(p)?; Some(with_others(Quant::Enchanted, f)) },
        // "equipped creature and at least one other creature" (Glimmer
        // Lens): the equipped creature and at least one more beside it
        // ([self-and-another]).
        |p| {
            p.word("equipped")?;
            let me = Objects { quant: Quant::Equipped, filter: filter(p)? };
            p.word("and")?;
            let (n, filter) = at_least_other(p)?;
            Some(Objects { quant: Quant::SelfAndAtLeast { me: Box::new(me), n }, filter })
        },
        |p| { p.word("equipped")?; let f = filter(p)?; Some(with_others(Quant::Equipped, f)) },
        |p| {
            p.word("the")?;
            let top = p.one_of(&["top", "bottom"])? == "top";
            let n = p.attempt(amount).unwrap_or(Amount::N(1));
            p.one_of(&["cards", "card"])?;
            // "Exile the bottom card of target player's graveyard" (Phyrexian
            // Furnace), "Put the bottom card of your library into your
            // graveyard" (Grenzo): either end of either ordered pile.
            let of = p.attempt(|p| {
                p.word("of")?;
                let w = whose(p)?;
                Some(match (p.one_of(&["library", "graveyard"])? == "library", top) {
                    (true, true) => Zone::TopOfLibrary(w),
                    (true, false) => Zone::BottomOfLibrary(w),
                    (false, true) => Zone::TopOfGraveyard(w),
                    (false, false) => Zone::BottomOfGraveyard(w),
                })
            });
            // "Shuffle your library, then exile the top card": of the library
            // just named, as "put it on top" is.
            let zone = match of {
                Some(z) => z,
                None if top => Zone::OwnersLibraryTop,
                None => return None,
            };
            Some(Objects {
                quant: Quant::N(n),
                filter: Filter { kind: Some(Noun::Card), posts: vec![Post::In(zone)], ..Filter::default() },
            })
        },
    )
}

/// Whether a noun phrase's noun is "cards" rather than "card".
fn plural_noun(np: &[Tok]) -> bool {
    np.iter()
        .find_map(|t| match t {
            Tok::Word(w) if w == "card" || w == "cards" => Some(w == "cards"),
            _ => None,
        })
        .unwrap_or(false)
}

/// Whether a noun phrase ends in a plural card type or "permanents":
/// "those creatures", not "that creature" or "those cards".
fn plural_type_noun(np: &[Tok]) -> bool {
    matches!(
        np.iter().rev().find_map(|t| match t {
            Tok::Word(w) => Some(w.as_str()),
            _ => None,
        }),
        Some("creatures" | "permanents" | "artifacts" | "lands" | "enchantments" | "planeswalkers")
    )
}

/// How many times the word "target" stands before an object in the words
/// of an ability before a phrase, counted from the start of its mode. A
/// target player is no object "those creatures" could list (Domineering
/// Will's "Target player gains control of up to three target nonattacking
/// creatures … Untap those creatures").
fn targets_in_mode(before: &[Tok]) -> usize {
    let from = before
        .iter()
        .rposition(|t| matches!(t, Tok::Bullet))
        .map_or(0, |i| i + 1);
    let s = &before[from..];
    (0..s.len())
        .filter(|&i| matches!(&s[i], Tok::Word(w) if w == "target"))
        .filter(|&i| {
            !matches!(s.get(i + 1), Some(Tok::Word(w))
                if matches!(w.as_str(), "player" | "players" | "opponent" | "opponents"))
        })
        .count()
}

/// Whether the words of an ability before a phrase exile something, so
/// that "the exiled card" can be what they exiled.
fn exiled_earlier(before: &[Tok]) -> bool {
    before
        .iter()
        .any(|t| matches!(t, Tok::Word(w) if w == "exile" || w == "exiles"))
}

/// Whether the sentence before a phrase reveals cards "until" something is
/// revealed.
fn revealed_until_in_sentence(before: &[Tok]) -> bool {
    let start = before
        .iter()
        .rposition(|t| matches!(t, Tok::Period))
        .map_or(0, |i| i + 1);
    let s = &before[start..];
    s.iter()
        .position(|t| matches!(t, Tok::Word(w) if w == "until"))
        .is_some_and(|u| {
            s[u..]
                .iter()
                .any(|t| matches!(t, Tok::Word(w) if w == "reveal" || w == "reveals"))
        })
}

/// Whether the words of an ability before a phrase create a token.
fn created_earlier(before: &[Tok]) -> bool {
    before
        .iter()
        .any(|t| matches!(t, Tok::Word(w) if w == "create" || w == "creates" || w == "created"))
}

/// What an earlier verb did to an object: "the exiled card".
pub(super) fn marked(p: &mut P) -> Option<Marked> {
    alt!(p;
        |p| p.word("exiled").map(|_| Marked::Exiled),
        |p| p.word("chosen").map(|_| Marked::Chosen),
        |p| p.word("revealed").map(|_| Marked::Revealed),
        |p| p.word("sacrificed").map(|_| Marked::Sacrificed),
        |p| p.word("copied").map(|_| Marked::Copied),
        |p| p.word("returned").map(|_| Marked::Returned),
        |p| p.word("destroyed").map(|_| Marked::Destroyed),
        |p| p.word("milled").map(|_| Marked::Milled),
        |p| p.word("discarded").map(|_| Marked::Discarded),
        |p| p.word("cycled").map(|_| Marked::Cycled),
    )
}

/// A mark said with "this way" after the noun: "creatures tapped this way".
/// "Tapped" alone before a noun is the state ("those tapped creatures"), so
/// it marks only here.
fn marked_this_way(p: &mut P) -> Option<Marked> {
    alt!(p;
        marked,
        |p| p.word("cast").map(|_| Marked::Cast),
        |p| p.word("played").map(|_| Marked::Played),
        |p| p.word("tapped").map(|_| Marked::Tapped),
        |p| p.word("removed").map(|_| Marked::Removed),
        |p| p.word("manifested").map(|_| Marked::Manifested),
        |p| p.word("drawn").map(|_| Marked::Drawn),
        |p| p.word("countered").map(|_| Marked::Countered),
    )
}

/// "this creature and other Vampire creatures you control": one object, and
/// the others a filter names, which `filter` read as one list of groups.
pub(super) fn with_others(quant: Quant, mut f: Filter) -> Objects {
    let other = Adj::State(State::Other);
    if f.alts.len() < 2 || !f.alts[1..].iter().all(|g| g.first() == Some(&other)) {
        return Objects { quant, filter: f };
    }
    let first = f.alts.remove(0);
    for g in f.alts.iter_mut() {
        g.remove(0);
    }
    let one = Objects {
        quant,
        filter: Filter {
            alts: vec![first],
            ..Filter::default()
        },
    };
    Objects {
        quant: Quant::WithOthers(Box::new(one)),
        filter: f,
    }
}

/// An object phrase depends on nothing but where it starts, and the grammar
/// tries the same one from many alternatives, so each start is read once.
pub(super) fn objects_no_player(p: &mut P) -> Option<Objects> {
    let start = p.i;
    // A comparison's value reads differently, so it neither uses nor fills
    // the memo.
    if p.in_value {
        return objects_read(p);
    }
    if let Some((o, end, furthest)) = p.objects_memo[start].clone() {
        p.furthest = p.furthest.max(furthest);
        if o.is_some() {
            p.i = end;
        }
        return o;
    }
    let before = std::mem::replace(&mut p.furthest, start);
    let o = objects_read(p);
    let furthest = p.furthest;
    p.furthest = before.max(furthest);
    p.objects_memo[start] = Some((o.clone(), p.i, furthest));
    o
}

/// "this creature or a commander you control", "this creature and land
/// creatures you control": the card by its type, then a second object.
/// "at least two other creatures" after "this creature and" (battalion):
/// the count and what the others are ([self-and-another]). "at least two
/// Zombies" with no "other" (Enkira, Hostile Scavenger) is the same: the
/// text names the object apart from the two it counts.
fn at_least_other(p: &mut P) -> Option<(Amount, Filter)> {
    p.words("at least")?;
    let n = amount(p)?;
    p.attempt(|p| p.word("other"));
    Some((n, filter(p)?))
}

/// Where mana symbols are counted ([mana-symbols-in]): "in the mana costs
/// of permanents you control", "in the sacrificed creature's mana cost",
/// "in those cards' mana costs", "in its mana cost".
fn in_mana_cost(p: &mut P) -> Option<Objects> {
    p.word("in")?;
    alt!(p;
        |p| { p.words("the mana costs of")?; objects(p) },
        |p| {
            p.one_of(&["its", "their"])?;
            p.one_of(&["mana costs", "mana cost"])?;
            Some(antecedent())
        },
        |p| {
            let o = objects(p)?;
            p.tok(&Tok::Possessive)?;
            p.one_of(&["mana costs", "mana cost"])?;
            Some(o)
        },
    )
}

fn self_and_more(p: &mut P) -> Option<Objects> {
    // "~ and enchantment creatures you control have trample" (Yuna, Hope
    // of Spira): the card by name, as "this creature and …" ([self-and]).
    let named = p.attempt(|p| p.tok(&Tok::SelfRef)).is_some();
    if !named {
        p.word("this")?;
    }
    // "this token and at least one other creature token" (Valor's Reach
    // Tag Team): "token" is a noun, not a group word.
    let me = if named {
        self_ref()
    } else {
        match p.attempt(|p| p.word("token")) {
            Some(_) => this_noun(&Filter {
                kind: Some(Noun::Token),
                ..Filter::default()
            })?,
            None => this_noun(&Filter {
                alts: vec![group(p)?],
                ..Filter::default()
            })?,
        }
    };
    let or = p.one_of(&["or a", "or an", "and"])?;
    if named && or != "and" {
        return None;
    }
    if or == "and" {
        if let Some((n, filter)) = p.attempt(at_least_other) {
            return Some(Objects {
                quant: Quant::SelfAndAtLeast {
                    me: Box::new(me),
                    n,
                },
                filter,
            });
        }
    }
    // "this land and a creature named …" is a list of two objects, which
    // the caller reads; "this enchantment and counter that spell" is two
    // clauses.
    let filter = filter(p).filter(|f| !matches!(f.kind, Some(Noun::Counter(_))))?;
    // "this creature and other Vampire creatures" is `WithOthers`.
    if or == "and"
        && filter
            .alts
            .iter()
            .any(|g| g.first() == Some(&Adj::State(State::Other)))
    {
        return None;
    }
    Some(Objects {
        quant: if or == "and" {
            Quant::SelfAnd(Box::new(me))
        } else {
            Quant::SelfOrA(Box::new(me))
        },
        filter,
    })
}

fn objects_read(p: &mut P) -> Option<Objects> {
    alt!(p;
        self_and_more,
        // "Kithkin spells and Soldier spells you cast" (Ballyrush
        // Banneret), "Blue spells and red spells": one set, a spell of
        // either group, as "instant and sorcery spells" is; a spell of both
        // is in it once ([spells-and-spells]).
        // "Artifact cards and red creature cards in your hand have warp"
        // (Tannuk, Steadfast Second): the same with cards, the posts
        // said once after the second ([spells-and-spells]).
        |p| {
            let a = group(p)?;
            let noun = p.one_of(&["spells and", "cards and"])?;
            let b = group(p)?;
            let rest = filter(p)?;
            let kind = if noun == "spells and" { Noun::Spell } else { Noun::Card };
            (rest.kind == Some(kind) && rest.alts.is_empty() && rest.or.is_none()).then_some(())?;
            Some(Objects { quant: Quant::Plural, filter: Filter { alts: vec![a, b], ..rest } })
        },
        // "for each graveyard with seven or more cards in it": each player
        // whose graveyard holds that many ([graveyard-with], CR 404.1).
        |p| {
            p.words("graveyard with")?;
            let n = number(p)?;
            p.words("or more cards in it")?;
            let filter = Filter {
                kind: Some(Noun::Player),
                posts: vec![Post::HasAtLeast { n, what: Holding::CardsInGraveyard }],
                ..Filter::default()
            };
            Some(Objects { quant: Quant::Plural, filter })
        },
        // "~ and other Knights you control": the card by name, and the others.
        |p| {
            p.tok(&Tok::SelfRef)?;
            p.words("and other")?;
            let filter = filter(p)?;
            Some(Objects { quant: Quant::WithOthers(Box::new(self_ref())), filter })
        },
        // "~ and another legendary creature": the card by name, and one
        // other ([self-and-another]).
        |p| {
            p.tok(&Tok::SelfRef)?;
            p.words("and another")?;
            let filter = filter(p)?;
            Some(Objects { quant: Quant::SelfAndAtLeast { me: Box::new(self_ref()), n: Amount::N(1) }, filter })
        },
        // "~ and at least two other creatures" (battalion).
        |p| {
            p.tok(&Tok::SelfRef)?;
            p.word("and")?;
            let (n, filter) = at_least_other(p)?;
            Some(Objects { quant: Quant::SelfAndAtLeast { me: Box::new(self_ref()), n }, filter })
        },
        |p| {
            let first = pronoun(p)?;
            if first.quant != Quant::SelfRef { return None; }
            p.words("or another")?;
            let filter = filter(p)?;
            Some(Objects { quant: Quant::SelfOrAnother(Box::new(first)), filter })
        },
        // "the creature it targets": what an ability or spell "it" targets.
        |p| {
            p.word("the")?;
            let filter = filter(p)?;
            p.words("it targets")?;
            Some(Objects { quant: Quant::TargetOf(Box::new(antecedent())), filter })
        },
        // "the artifact with the greatest mana value": one, picked out by
        // the post, not an earlier noun.
        |p| {
            p.word("the")?;
            let filter = filter(p)?;
            filter.posts.iter().any(|q| matches!(q, Post::Greatest { .. } | Post::Least(_))).then_some(Objects { quant: Quant::One, filter })
        },
        pronoun,
        // "put a counter on each of up to two target creatures": each target.
        |p| {
            p.words("each of")?;
            let o = objects(p)?;
            // "each of up to two other target creatures" (Alharu) too.
            // "remove a lore counter from each of any number of Sagas you
            // control" (Garnet), "from each of two creatures you control"
            // (Dyadrine): as many as the player picks, each one acted on
            // ([each-of-chosen]).
            // "each of up to two Soldiers you control" (SOLDIER Military
            // Program) the same.
            matches!(o.quant, Quant::Target { .. } | Quant::OtherTarget { .. } | Quant::AnyTarget { .. } | Quant::AnyOtherTarget { .. } | Quant::AnyNumberOfTarget | Quant::AnyNumberOfOtherTarget | Quant::AnyNumber | Quant::N(_) | Quant::UpTo(_)).then_some(o)
        },
        // "two or more of those creatures": some of an earlier noun.
        |p| {
            let quant = quant(p)?;
            if !matches!(quant, Quant::AtLeast(_) | Quant::AtMost(_) | Quant::N(_)) { return None; }
            p.word("of")?;
            let among = pronoun(p)?;
            (among.quant == Quant::Unresolved(Hint::Antecedent)).then(|| Objects {
                quant,
                filter: Filter { posts: vec![Post::FromAmong(Box::new(among))], ..Filter::default() },
            })
        },
        |p| {
            let of = whose_pronoun(p)?;
            let n = ["first", "second", "third"].iter().position(|w| p.word(w).is_some())? as u32 + 1;
            let filter = filter(p)?;
            // "your first spell during each opponent's turn" (Faerie
            // Mastermind's kin), "… during each of your turns" (Rashmi).
            if let Some(turns) = p.attempt(|p| {
                p.word("during")?;
                alt!(p;
                    |p| p.words("each opponent 's turn").map(|_| Player::EachOpponent),
                    |p| p.words("each of your turns").map(|_| Player::You),
                )
            }) {
                return Some(Objects { quant: Quant::NthDuringTurns { n, of, turns }, filter });
            }
            p.words("each turn")?;
            Some(Objects { quant: Quant::NthEachTurn { n, of }, filter })
        },
        // "the first creature spell you cast each turn": the same spell.
        |p| {
            p.word("the")?;
            let n = ["first", "second", "third"].iter().position(|w| p.word(w).is_some())? as u32 + 1;
            let mut filter = filter(p)?;
            if filter.kind != Some(Noun::Spell) { return None; }
            // "the first creature spell you cast", "the first … spell with
            // flying you cast": "you cast" right after the noun or last.
            let at = match (filter.posts.first(), filter.posts.last()) {
                (Some(Post::Cast(_)), _) => 0,
                (_, Some(Post::Cast(_))) => filter.posts.len() - 1,
                _ => return None,
            };
            let Post::Cast(of) = filter.posts.remove(at) else { return None };
            // "The first non-Lemur creature spell with flying you cast
            // during each of your turns" (Momo): none in the other turns,
            // as "your first spell during each of your turns" says.
            if let Some(turns) = p.attempt(|p| {
                p.word("during")?;
                alt!(p;
                    |p| p.words("each opponent 's turn").map(|_| Player::EachOpponent),
                    |p| p.words("each of your turns").map(|_| Player::You),
                )
            }) {
                return Some(Objects { quant: Quant::NthDuringTurns { n, of, turns }, filter });
            }
            p.words("each turn")?;
            Some(Objects { quant: Quant::NthEachTurn { n, of }, filter })
        },
        |p| {
            let of = whose_pronoun(p)?;
            let n = ordinal(p)?;
            let filter = filter(p)?;
            p.words("of the game")?;
            Some(Objects { quant: Quant::NthOfGame { n, of }, filter })
        },
        // "target nonland permanent and all other permanents with the same
        // name as that permanent": one verb for the one and the rest.
        |p| {
            if !p.ahead("and all other") { return None; }
            let quant = quant(p)?;
            if !matches!(quant, Quant::Target { .. }) { return None; }
            let first = filter(p)?;
            p.words("and all other")?;
            let rest = filter(p)?;
            let mut first = first;
            // "target creature card and all other cards with the same name
            // as that card from your graveyard": the zone holds of the
            // target card too ([same-name-zone], [zone-after-cards]).
            if first.kind == Some(Noun::Card) && !first.posts.iter().any(|q| matches!(q, Post::In(_))) {
                if let Some(z) = rest.posts.iter().find(|q| matches!(q, Post::In(_))) {
                    first.posts.push(z.clone());
                }
            }
            Some(Objects { quant: Quant::WithAllOthers(Box::new(Objects { quant, filter: first })), filter: rest })
        },
        |p| {
            // "your commander": a possessive picks out the object, where a
            // possessive before a zone ("your graveyard") is read by `zone`.
            let who = whose_pronoun(p)?;
            let filter = filter(p)?;
            (filter.kind == Some(Noun::Commander)).then_some(Objects { quant: Quant::Possessive(who), filter })
        },
        |p| p.words("any target").map(|_| Objects { quant: Quant::AnyTarget { n: Amount::N(1), up_to: false }, filter: Filter::default() }),
        // "divided as you choose among one or two targets".
        |p| p.words("one or two targets").map(|_| Objects { quant: Quant::AnyTarget { n: Amount::Between(1, 2), up_to: false }, filter: Filter::default() }),
        |p| p.words("one , two , or three targets").map(|_| Objects { quant: Quant::AnyTarget { n: Amount::Between(1, 3), up_to: false }, filter: Filter::default() }),
        // "divided as you choose among any number of targets" (Magma Opus).
        |p| p.words("any number of targets").map(|_| Objects { quant: Quant::AnyTarget { n: Amount::AnyAmount, up_to: false }, filter: Filter::default() }),
        // "any other target": other than the object the sentence names
        // before it.
        |p| p.words("any other target").map(|_| Objects { quant: Quant::AnyOtherTarget { n: Amount::N(1), up_to: false, than: OtherThan::Source }, filter: Filter::default() }),
        // "a Shaman or another Wizard you control": the second alternative is
        // one other than this object, and the posts hold of both.
        |p| {
            p.one_of(&["a", "an"])?;
            let first = filter(p)?;
            if !first.posts.is_empty() || first.kind.is_some() || first.or.is_some() { return None; }
            p.words("or another")?;
            let mut second = filter(p)?;
            if second.kind.is_some() || second.or.is_some() { return None; }
            let mut alts = first.alts;
            for g in second.alts.iter_mut() {
                g.insert(0, Adj::State(State::Other));
            }
            alts.extend(second.alts);
            Some(Objects { quant: Quant::One, filter: Filter { alts, posts: second.posts, ..Filter::default() } })
        },
        // "two targets", "X targets", "up to three targets" (Pinnacle of
        // Rage, Crackle with Power, Shower of Coals): that many targets of
        // any kind (CR 115.4) ([each-of-targets]).
        |p| {
            let up_to = p.attempt(|p| p.words("up to")).is_some();
            let n = amount(p)?;
            if n == Amount::N(1) { return None; }
            // "each of up to two other targets" (Drakuseth): other than the
            // targets before it ([any-other-target]); `other_targets` sets
            // `than`.
            let other = p.attempt(|p| p.word("other")).is_some();
            p.word("targets")?;
            let quant = if other { Quant::AnyOtherTarget { n, up_to, than: OtherThan::Source } } else { Quant::AnyTarget { n, up_to } };
            Some(Objects { quant, filter: Filter::default() })
        },
        // "up to one other target creature or spell": "other" said before
        // "target" holds of every kind the filter lists.
        |p| {
            let up_to = p.attempt(|p| p.words("up to")).is_some();
            let n = amount(p)?;
            p.words("other target")?;
            let filter = filter(p)?;
            // What "other" excludes is settled once the whole ability is
            // read (`lib.rs`'s `other_targets`).
            Some(Objects { quant: Quant::OtherTarget { n, up_to, than: OtherThan::Source }, filter })
        },
        |p| {
            let quant = p.attempt(quant).unwrap_or(Quant::Plural);
            // "an exiled card": one in exile, where "the exiled card" is one
            // an earlier verb exiled.
            let exiled = p.attempt(|p| p.word("exiled")).is_some();
            let mut filter = filter(p)?;
            if exiled {
                filter.posts.insert(0, Post::In(Zone::Exile));
            }
            // "a card with the same name": one object has no "one another"
            // to share a name with, so it is the same name as the object
            // named before (Bazaar of Wonders' spell, Winnow's target).
            if matches!(quant, Quant::One | Quant::Another) {
                for q in filter.posts.iter_mut() {
                    if *q == Post::SameName {
                        *q = Post::SameNameAs(Box::new(antecedent()));
                    }
                }
            }
            Some(Objects { quant, filter })
        },
    )
}

pub fn objects(p: &mut P) -> Option<Objects> {
    objects_no_player(p)
}

/// "with power greater than its base power", "each with toughness greater
/// than its power": the possessive in the comparison a filter tests an
/// object by is that object's own.
fn itself(mut c: Compare) -> Compare {
    if let Amount::PowerOf(o)
    | Amount::ToughnessOf(o)
    | Amount::ManaValueOf(o)
    | Amount::BasePowerOf(o) = &mut c.value
    {
        if **o == antecedent() {
            o.quant = Quant::Itself;
        }
    }
    c
}

/// "that player or that permanent's controller" (Chain Lightning, Pulse of
/// the Forge): after "any target" or "target player or planeswalker",
/// whichever of the two the target was ([that-player-or-controller]).
pub(super) fn that_player_or_controller(p: &mut P) -> Option<Player> {
    p.words("that player or")?;
    let b = player(p).filter(|b| matches!(b, Player::ControllerOf(_)))?;
    Some(Player::OneOf(vec![Player::That, b]))
}

/// "first", "second": which of a `Choice::Two`'s types ([nth-chosen-type]).
pub(super) fn first_or_second(p: &mut P) -> Option<Ordinal> {
    alt!(p;
        |p| p.word("first").map(|_| Ordinal::First),
        |p| p.word("second").map(|_| Ordinal::Second),
    )
}

/// Named rewrite [first-player-chose]: "The first player may …" after
/// "that player chooses target player …" (the Oaths) is that player, the
/// one who chose, not the target.
fn first_player_chose(p: &mut P) -> Option<Player> {
    if !p.after_player_chose_target_player() {
        return None;
    }
    p.words("the first player").map(|_| Player::That)
}

/// "the player with the most life or tied for most life" (Preacher of the
/// Schism): a player whose life total no other player's exceeds
/// ([most-life]).
pub(super) fn most_life(p: &mut P) -> Option<Player> {
    p.words("the player with the most life")?;
    let or_tied = p.attempt(|p| p.words("or tied for most life")).is_some();
    Some(Player::Who {
        who: Box::new(Player::APlayer),
        posts: vec![Post::Greatest {
            stat: Stat::Life,
            or_tied,
        }],
    })
}
