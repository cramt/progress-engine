//! One effect: a verb, its subject and its objects.

use super::*;
use crate::lex::PtPart;

pub(super) fn duration(p: &mut P) -> Option<Duration> {
    alt!(p;
        |p| p.words("until end of turn").map(|_| Duration::UntilEndOfTurn),
        |p| p.words("until end of combat").map(|_| Duration::UntilEndOfCombat),
        |p| p.words("this turn").map(|_| Duration::ThisTurn),
        // "it can't be blocked this combat" (Ma Chao, Western Warrior)
        // ([this-combat-duration]).
        |p| p.words("this combat").map(|_| Duration::ThisCombat),
        |p| p.words("until your next turn").map(|_| Duration::UntilYourNextTurn),
        |p| p.words("until the end of your next turn").map(|_| Duration::UntilEndOfYourNextTurn),
        |p| p.words("until your next end step").map(|_| Duration::UntilYourNextEndStep),
        |p| p.words("until your next upkeep").map(|_| Duration::UntilYourNextUpkeep),
        |p| p.words("until ~ leaves the battlefield").map(|_| Duration::WhileSelfOnBattlefield),
        |p| p.words("for the rest of the game").map(|_| Duration::RestOfGame),
        |p| { p.words("for as long as")?; condition(p).map(|c| Duration::ForAsLongAs(Box::new(c))) },
        // "until this card is cast from exile".
        |p| {
            p.word("until")?;
            let what = objects(p)?;
            p.words("is cast from")?;
            let zone = zone(p)?;
            Some(Duration::UntilEvent(Box::new(Event::CastFrom { what, zone })))
        },
    )
}

/// The colors and types a "becomes" gives: "a 4/4 black and green Horror
/// creature" is two colors and one creature (CR 105.2).
pub(super) fn becomes_types(p: &mut P) -> Vec<Adj> {
    let mut types = Vec::new();
    // "becomes the color of your choice" ([color-of-choice]).
    if p.attempt(|p| p.words("the color of your choice")).is_some() {
        types.push(Adj::ColorFrom(Palette::ChoiceOf(Player::You)));
    }
    // "This artifact becomes the chosen color" (Puca's Eye), "This
    // creature becomes that color until end of turn" (Foraging Wickermaw):
    // the color an earlier clause chose or named ([becomes-that-color]).
    if let Some(pal) = p.attempt(|p| {
        alt!(p;
            |p| p.words("the chosen color").map(|_| Palette::Chosen),
            |p| p.words("that color").map(|_| Palette::That),
        )
    }) {
        types.push(Adj::ColorFrom(pal));
    }
    // "becomes all colors" (Scrapbasket): each of the five (CR 105.1),
    // said out as a token's "that's all colors" is ([all-colors]).
    if p.attempt(|p| p.words("all colors")).is_some() {
        return [
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ]
        .map(Adj::Color)
        .to_vec();
    }
    // "becomes the basic land type of your choice", "… the creature type of
    // your choice" ([type-of-choice]).
    if let Some(set) = p.attempt(|p| {
        p.word("the")?;
        let set = alt!(p;
            |p| p.words("basic land type").map(|_| SubtypeSet::BasicLand),
            |p| p.words("creature type").map(|_| SubtypeSet::Creature),
        )?;
        p.words("of your choice")?;
        Some(set)
    }) {
        types.push(Adj::SubtypeOfChoice {
            set,
            who: Player::You,
        });
        return types;
    }
    // "becomes that type", "becomes the second chosen type": a subtype
    // chosen before ([nth-chosen-type]).
    if let Some(n) = p.attempt(|p| {
        alt!(p;
            |p| p.one_of(&["that type", "the chosen type"]).map(|_| None),
            |p| { p.word("the")?; let n = first_or_second(p)?; p.words("chosen type").map(|_| Some(n)) },
        )
    }) {
        types.push(Adj::ChosenType(n));
        return types;
    }
    while let Some(a) = p.attempt(|p| {
        if matches!(types.last(), Some(Adj::Color(_))) && p.attempt(|p| p.word("and")).is_some() {
            return descriptor(p).filter(|a| matches!(a, Adj::Color(_)));
        }
        descriptor(p)
    }) {
        types.push(a);
    }
    types
}

/// "becomes a 2/2 blue Bird with flying until end of turn", from the verb
/// on, for a subject already read.
pub(super) fn becomes(p: &mut P, what: Objects) -> Option<Effect> {
    // "they become Warriors …": a plural pronoun, whose number a reference
    // does not carry, so the renderer would say "it".
    let they = matches!(p.t[..p.i].last(), Some(Tok::Word(w)) if w == "they");
    p.verb("become")?;
    p.attempt(|p| p.one_of(&["a", "an"]));
    let pt = p.attempt(|p| match p.peek()? {
        Tok::Pt(pt) if !pt.signed => {
            let pt = *pt;
            p.bump();
            Some(pt)
        }
        _ => None,
    });
    p.attempt(|p| p.words("base power and toughness"));
    let types = becomes_types(p);
    if types.is_empty() && pt.is_none() {
        return None;
    }
    // "becomes a Kithkin Scout with base power and toughness 2/3":
    // the size said after the types (CR 613.4b, as "a 2/3 Kithkin
    // Scout").
    let pt = match pt {
        Some(pt) => Some(pt),
        None => p.attempt(|p| {
            p.words("with base power and toughness")?;
            match p.peek()? {
                Tok::Pt(pt) if !pt.signed => {
                    let pt = *pt;
                    p.bump();
                    Some(pt)
                }
                _ => None,
            }
        }),
    };
    // "… with flying", "… and gains flying": what the same effect
    // adds, in layer 6 either way (CR 613.1f, 613.6).
    let gains = p
        .attempt(|p| {
            alt!(p; |p| p.word("with"), |p| { p.word("and")?; p.verb("gain") })?;
            keyword_list(p)
        })
        .unwrap_or_default();
    let keeps = p.attempt(keeps);
    // "… in addition to its other types and gains flying": the same
    // keywords said after what it keeps ([gains-after-keeps]).
    let gains = match (&keeps, gains.is_empty() && !they) {
        (
            Some(Keeps::OtherTypes | Keeps::OtherColorsAndTypes | Keeps::OtherCreatureTypes),
            true,
        ) => p
            .attempt(|p| {
                p.word("and")?;
                p.verb("gain")?;
                keyword_list(p)
            })
            .unwrap_or_default(),
        _ => gains,
    };
    let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
    // ". It's still a land." after the duration.
    // A subject that refers back ("They become 6/6 Elemental creatures")
    // carries no number, so the renderer would say "it" (Nissa, Vastwood
    // Seer): only a subject said here takes the plural sentence.
    let plural_said = !matches!(what.quant, Quant::Unresolved(_));
    let keeps = match keeps {
        None => p
            .attempt(still)
            .or_else(|| plural_said.then(|| p.attempt(they_are_still)).flatten())
            .unwrap_or_else(|| Keeps::implied_by(&types)),
        Some(k) => k,
    };
    Some(Effect::Becomes {
        what,
        pt,
        types,
        gains,
        keeps,
        dur,
    })
}

/// ". It's still a land.": a sentence of its own after a "becomes", saying
/// what "that's still a land" says inside it.
pub(super) fn still(p: &mut P) -> Option<Keeps> {
    // A closing quote ends the sentence before it: "with "…." It's still a
    // land."
    if p.i == 0 || p.t.get(p.i - 1) != Some(&Tok::Quote) {
        p.tok(&Tok::Period)?;
    }
    p.words("it's still")?;
    p.one_of(&["a", "an"])?;
    group(p).map(Keeps::Listed)
}

/// ". They're still lands." after "All lands you control become 1/1
/// creatures until end of turn" ([still-a-land]): the plural sentence,
/// with a plural noun.
/// What "exile" acts on: "exile it from their graveyard" (Tinybones,
/// Toluz) names where the referred card is, as "exile that card from your
/// graveyard" does, so a bare "it"/"them" takes the graveyard as an `In`
/// post ([exile-it-from]).
/// The counters a "those counters" here points back to: the kind and the
/// object of the "if there are N or more <kind> counters on <object>,"
/// condition that opens this clause's sentence ([remove-those-counters]).
/// It reads that condition again from where it began, so the answer is a
/// function of the position alone, as the memos need.
fn counted_counters(p: &mut P, said: usize) -> Option<(CounterKind, Objects)> {
    let here = p.i;
    let word = |j: usize, w: &str| matches!(p.t.get(j), Some(Tok::Word(x)) if x == w);
    let sentence = (0..here)
        .rev()
        .find(|&j| matches!(p.t[j], Tok::Period))
        .map_or(0, |j| j + 1);
    let at = (sentence..here).rev().find(|&j| word(j, "if"))?;
    p.i = at + 1;
    let got = p.attempt(|p| {
        let c = condition(p)?;
        p.tok(&Tok::Comma)?;
        Some((c, p.i))
    });
    p.i = here;
    let (c, end) = got?;
    // The condition must be the one right before this clause ("…, you
    // may remove those counters"): at most "you may" between them.
    if here.saturating_sub(said) > end + 2 {
        return None;
    }
    let Condition::AmountIs {
        n: Amount::CountOf(counted),
        ..
    } = c
    else {
        return None;
    };
    let Some(Noun::Counter(Some(kind))) = counted.filter.kind.clone() else {
        return None;
    };
    match &counted.filter.posts[..] {
        [Post::On(on)] => Some((kind, (**on).clone())),
        _ => None,
    }
}

fn exiled_pronoun(p: &mut P) -> Option<Objects> {
    let mut what = objects(p)?;
    if what == antecedent() {
        if let Some(z) = p.attempt(|p| {
            p.word("from")?;
            let z = zone(p)?;
            matches!(z, Zone::Graveyard(_)).then_some(z)
        }) {
            what.filter.posts.push(Post::In(z));
        }
    }
    Some(what)
}

fn they_are_still(p: &mut P) -> Option<Keeps> {
    p.tok(&Tok::Period)?;
    p.words("they're still")?;
    let g = group(p)?;
    matches!(p.t.get(p.i - 1), Some(Tok::Word(w)) if w.ends_with('s')).then_some(Keeps::Listed(g))
}

/// What a "becomes" keeps of the types it had: "in addition to its other
/// types", "that's still a land".
/// "pays {1} for each card in your hand", "pays {2} plus an additional {2}
/// for each card named ~ in each graveyard": one payment whose mana is
/// counted, not the effect done once for each object.
pub(super) fn per_costs(p: &mut P, mut c: Vec<Cost>) -> Vec<Cost> {
    let [Cost::Mana(m)] = c.as_slice() else {
        return c;
    };
    let m = m.clone();
    if let Some(per) = p.attempt(|p| {
        p.words("for each")?;
        objects(p)
    }) {
        return vec![Cost::ManaPer { mana: m, per }];
    }
    if let Some((mana, per)) = p.attempt(|p| {
        p.words("plus an additional")?;
        let m2 = mana(p)?;
        p.words("for each")?;
        Some((m2, objects(p)?))
    }) {
        c.push(Cost::ManaPer { mana, per });
    }
    c
}

pub(super) fn keeps(p: &mut P) -> Option<Keeps> {
    alt!(p;
        |p| p.one_of(&["in addition to its other colors and types", "in addition to their other colors and types", "in addition to his other colors and types", "in addition to her other colors and types"]).map(|_| Keeps::OtherColorsAndTypes),
        |p| p.one_of(&["in addition to its other types", "in addition to their other types", "in addition to his other types", "in addition to her other types"]).map(|_| Keeps::OtherTypes),
        |p| p.one_of(&["in addition to its other creature types", "in addition to their other creature types", "in addition to his other creature types", "in addition to her other creature types"]).map(|_| Keeps::OtherCreatureTypes),
        |p| { p.one_of(&["that's still a", "that's still an", "that are still"])?; group(p).map(Keeps::Listed) },
    )
}

pub(super) fn cards(p: &mut P) -> Option<Amount> {
    // "draw half X cards, rounded down".
    if let Some(n) = p.attempt(|p| {
        p.word("half")?;
        let of = amount(p)?;
        p.word("cards")?;
        let round_up = rounded(p)?;
        Some(Amount::Half {
            of: Box::new(of),
            round_up,
        })
    }) {
        return Some(n);
    }
    // "draw another card" (Hymn of the Faller) is "draw an additional
    // card" ([another-card]).
    if let Some(n) = p.attempt(|p| {
        p.words("another card")?;
        Some(Amount::Additional(Box::new(Amount::N(1))))
    }) {
        return Some(n);
    }
    let n = alt!(p;
        |p| { p.words("up to")?; amount(p).map(|n| Amount::UpTo(Box::new(n))) },
        amount_a,
    )?;
    // "draw two additional cards".
    let n = match p.attempt(|p| p.word("additional")) {
        Some(_) => Amount::Additional(Box::new(n)),
        None => n,
    };
    p.one_of(&["cards", "card"])?;
    // "draw that many cards plus one".
    Some(
        match p.attempt(|p| {
            p.word("plus")?;
            number(p)
        }) {
            Some(k) => Amount::Plus(Box::new(n), k),
            None => n,
        },
    )
}

/// "the top three cards of your library", or "the top card of" with no count.
pub(super) fn top_of_library(p: &mut P) -> Option<(Amount, Player)> {
    // "that many cards from the top of your library": the same cards, named
    // from the top down (`syn::top_cards`).
    if let Some(r) = p.attempt(|p| {
        let n = amount_a(p)?;
        p.one_of(&["cards", "card"])?;
        p.words("from the top of")?;
        let whose = whose(p)?;
        p.word("library")?;
        Some((n, whose))
    }) {
        return Some(r);
    }
    p.words("the top")?;
    let n = alt!(p;
        cards,
        |p| p.word("card").map(|_| Amount::N(1)),
    )?;
    p.word("of")?;
    let whose = whose(p)?;
    p.word("library")?;
    Some((n, whose))
}

/// The subject of a sentence whose verb takes a player.
pub(super) fn subject_player(p: &mut P) -> Player {
    match p.attempt(player) {
        // "Any number of target players each mill two cards": "each"
        // restates that every one of them does.
        Some(who @ (Player::AnyNumberOfTarget | Player::AnyNumberOfTargetOpponents)) => {
            p.attempt(|p| p.word("each"));
            who
        }
        Some(who) => who,
        None => p.implied.clone().unwrap_or(Player::You),
    }
}

/// The predefined tokens (CR 111.10a-x) other than Roles, by subtype.
const PREDEFINED_TOKENS: &[&str] = &[
    "treasure",
    "food",
    "gold",
    "walker",
    "shard",
    "clue",
    "blood",
    "powerstone",
    "incubator",
    "map",
    "junk",
    "lander",
    "mutagen",
    "vibranium",
    "heartwood",
];

pub(super) fn token(p: &mut P) -> Option<(Amount, Token)> {
    match token_named(p)? {
        (n, t, None) => Some((n, t)),
        _ => None,
    }
}

/// "flying and "…"", "indestructible, "…," and equip {0}": what a token is
/// created with, keywords and quoted abilities in any order. A separator
/// belongs to the list only with an item after it: "with islandwalk, where
/// X is …" ends the list at the comma.
pub(super) fn token_has_list(p: &mut P) -> Option<(Vec<Keyword>, Vec<Ability>)> {
    let mut keywords = Vec::new();
    let mut abilities = Vec::new();
    let mut first = true;
    loop {
        let item = p.attempt(|p| {
            if !first {
                p.one_of(&[", and", "and", ","])?;
            }
            match p.attempt(quoted) {
                Some(a) => Some(Err(a)),
                None => keyword(p).map(Ok),
            }
        });
        match item {
            Some(Ok(k)) => keywords.push(k),
            Some(Err(a)) => abilities.push(a),
            None if first => return None,
            None => break,
        }
        first = false;
    }
    Some((keywords, abilities))
}

/// A token, and the name "named Munitions" gives it.
pub(super) fn token_named(p: &mut P) -> Option<(Amount, Token, Option<String>)> {
    // "create half X Food tokens, rounded up": the rounding is said after
    // the tokens (CR 107.1a).
    let half = p.attempt(|p| p.word("half")).is_some();
    // "a number of Treasure tokens equal to the result".
    let n = match p.attempt(|p| p.words("a number of")) {
        Some(_) if !half => None,
        Some(_) => return None,
        None if half => Some(amount(p)?),
        None => Some(amount_a(p)?),
    };
    // "an additional Food token": one more than the event made.
    let n = match n {
        Some(n) if p.attempt(|p| p.word("additional")).is_some() => {
            Some(Amount::Additional(Box::new(n)))
        }
        n => n,
    };
    let tapped = p.attempt(|p| p.word("tapped")).is_some();
    // "a tapped and attacking 4/3 … token" (U.S.S. Stargazer): attacking
    // whom its controller chooses, as "that's tapped and attacking" with
    // no player named (CR 508.4).
    let attacking_first = tapped && p.attempt(|p| p.words("and attacking")).is_some();
    // "a legendary 0/0 green and blue Fractal creature token": the
    // supertype first, before its size and colors.
    let legendary = p.attempt(|p| p.word("legendary")).is_some();
    let pt = p.attempt(|p| match p.peek()? {
        Tok::Pt(pt) if !pt.signed => {
            let pt = *pt;
            p.bump();
            Some(pt)
        }
        _ => None,
    });
    let mut colors = Vec::new();
    while let Some(c) = p.attempt(|p| {
        p.attempt(|p| p.word("and"));
        let c = color_word(p.peek_word()?)?;
        p.bump();
        Some(c)
    }) {
        colors.push(c);
    }
    let mut types = Vec::new();
    if legendary {
        types.push("legendary".to_string());
    }
    let mut named = None;
    // "a Monster Role token": a predefined Role (CR 111.10), named by the
    // word before its subtype.
    if let Some(w) = p.attempt(|p| {
        let w = p.peek_word()?.to_string();
        p.bump();
        p.word("role")?;
        matches!(p.peek_word(), Some("token" | "tokens")).then_some(w)
    }) {
        types.push("role".to_string());
        named = Some(format!("{w} role"));
    }
    while let Some(a) = p.attempt(|p| {
        let w = p.peek_word()?;
        if w == "token" || w == "tokens" {
            return None;
        }
        let a = type_word(w).or_else(|| {
            vocab()
                .supertypes
                .contains(w)
                .then(|| Adj::Supertype(w.to_string()))
        })?;
        p.bump();
        Some(a)
    }) {
        match a {
            Adj::Type(t) | Adj::Supertype(t) => types.push(t),
            Adj::Subtype(s) => {
                // "a Treasure token": a predefined token (CR 111.10) is named
                // by its subtype; "an Equipment artifact token", "a white
                // Aura enchantment token" name none.
                if pt.is_none() && named.is_none() && PREDEFINED_TOKENS.contains(&s.as_str()) {
                    named = Some(s.clone());
                }
                types.push(s)
            }
            _ => {}
        }
    }
    if types.len() == usize::from(legendary) {
        return None;
    }
    p.one_of(&["tokens", "token"])?;
    let n = match n {
        Some(of) if half => Some(Amount::Half {
            of: Box::new(of),
            round_up: rounded(p)?,
        }),
        n => n,
    };
    if pt.is_some() {
        named = None;
    }
    // "a colorless artifact token named Munitions with …".
    let name = p.attempt(|p| {
        p.word("named")?;
        // "named Boulder that's tapped and attacking", "named Cadet, where
        // X is …": a relative clause or a definition after the name is no
        // part of it.
        card_name(p, &["with", "that's", "that", "where", "attached"])
    });
    // Overlord of the Hauntwoods: "a … land token named Everywhere that is
    // every basic land type": the five subtypes (CR 205.3i).
    if name.is_some()
        && p.attempt(|p| p.words("that is every basic land type"))
            .is_some()
    {
        types.extend(BASIC_LAND_TYPES.iter().map(|t| t.to_string()));
    }
    let (keywords, abilities) = match p.attempt(|p| p.word("with")) {
        Some(()) => token_has_list(p)?,
        None => (Vec::new(), Vec::new()),
    };
    // "a 1/2 blue Bird creature token with flying named Storm Crow": the
    // name after what the token has.
    let name = match name {
        None if !keywords.is_empty() || !abilities.is_empty() => p.attempt(|p| {
            p.word("named")?;
            card_name(p, &["that's", "that", "where", "at", "for", "until"])
        }),
        name => name,
    };
    let n = match n {
        Some(n) => n,
        None => {
            p.words("equal to")?;
            alt!(p;
                |p| p.words("the result").map(|_| Amount::DieResult),
                measure,
            )?
        }
    };
    // "a 1/1 Fish creature token that's all colors": each of the five
    // (CR 105.1), said out ([all-colors]).
    let colors = match colors.is_empty()
        && p.attempt(|p| {
            p.one_of(&["that's", "that are"])?;
            p.words("all colors")
        })
        .is_some()
    {
        true => vec![
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ],
        false => colors,
    };
    // "that's tapped and attacking that player or a planeswalker they control";
    // with none named, its controller chooses (CR 508.4).
    let (tapped, attacking) = match p.attempt(|p| {
        (!attacking_first).then_some(())?;
        p.one_of(&["that's", "that are"])?;
        let tapped = p.attempt(|p| p.words("tapped and")).is_some();
        p.word("attacking")?;
        Some((tapped, attacked(p)))
    }) {
        Some((t, r)) => (tapped || t, Some(r)),
        None if attacking_first => (true, Some(Recipient::ControllerChooses)),
        None => (tapped, None),
    };
    Some((
        n,
        Token {
            tapped,
            pt,
            colors,
            types,
            keywords,
            abilities,
            named,
            attacking,
        },
        name,
    ))
}

/// What follows "attacking" in "tapped and attacking that player": the
/// player or permanent it attacks, or its controller's choice when none is
/// named (CR 508.4).
pub(super) fn attacked(p: &mut P) -> Recipient {
    match p.attempt(recipient) {
        // "that's attacking that opponent" (Combat Calligrapher): the
        // player the trigger saw attacked, a player and not an object.
        Some(Recipient::Objects(o))
            if o.quant == Quant::Unresolved(Hint::Antecedent)
                && o.filter.kind == Some(Noun::Opponent)
                && o.filter.alts.is_empty()
                && o.filter.posts.is_empty() =>
        {
            Recipient::Player(Player::That)
        }
        Some(r) => r,
        None => Recipient::ControllerChooses,
    }
}

pub(super) fn pt_signed(p: &mut P) -> Option<Pt> {
    match p.peek()? {
        Tok::Pt(pt) if pt.signed => {
            let pt = *pt;
            p.bump();
            Some(pt)
        }
        _ => None,
    }
}

/// What follows "create" or "creates" in "create a token that's a copy of
/// …": "two tapped tokens that are copies of", "a tapped and attacking
/// token that's a copy of", attacking whom its controller chooses (CR
/// 508.4).
fn create_copy(p: &mut P) -> Option<Effect> {
    let n = amount_a(p)?;
    let tapped = p.attempt(|p| p.word("tapped")).is_some();
    let attacking = p
        .attempt(|p| {
            if tapped {
                p.words("and attacking")
            } else {
                p.word("attacking")
            }
        })
        .map(|_| Recipient::ControllerChooses);
    if n == Amount::N(1) {
        p.words("token that's a copy of")?;
    } else {
        p.words("tokens that are copies of")?;
    }
    let of = objects(p)?;
    let except = p.attempt(exceptions).unwrap_or_default();
    Some(Effect::CreateCopy {
        n,
        tapped,
        attacking,
        of,
        except,
    })
}

pub(super) fn restriction(p: &mut P) -> Option<Restriction> {
    let r = restriction_bare(p)?;
    if let Some((who, cost, per)) = p.attempt(|p| {
        p.word("unless")?;
        let who = player(p)?;
        p.verb("pay")?;
        let cost = costs(p)?;
        let per = p.attempt(|p| {
            p.words("for each")?;
            alt!(p;
                // "for each of those creatures".
                |p| { p.word("of")?; pronoun(p) },
                objects,
            )
        });
        Some((who, cost, per))
    }) {
        return Some(Restriction::UnlessPays {
            rule: Box::new(r),
            who,
            cost,
            per,
        });
    }
    Some(
        match p.attempt(|p| {
            p.word("unless")?;
            condition(p)
        }) {
            Some(c) => Restriction::Unless(Box::new(r), c),
            None => r,
        },
    )
}

/// A restriction and how long it lasts. "can't be blocked this turn except
/// by creatures with haste" (Gingerbrute) says the duration inside the
/// rule, before its "except by"; it is the same restriction for the same
/// turn as "can't be blocked except by … this turn" ([blocked-this-turn-except]).
pub(super) fn restriction_lasting(p: &mut P) -> Option<(Restriction, Duration)> {
    if let Some(r) = p.attempt(|p| {
        p.words("can't be blocked this turn except by")?;
        filter(p).map(Restriction::CantBeBlockedExceptBy)
    }) {
        return Some((r, Duration::ThisTurn));
    }
    let rule = restriction(p)?;
    let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
    Some((rule, dur))
}

/// "All creatures able to block this creature do so", "… target creature
/// this turn do so": the object they must block, the requirement, and
/// whether it lasts this turn ([all-able-block]).
pub(super) fn all_able_block(p: &mut P) -> Option<(Objects, Restriction, bool)> {
    p.word("all")?;
    let by = filter(p)?;
    p.words("able to block")?;
    let what = objects(p)?;
    let this_turn = p.attempt(|p| p.words("this turn")).is_some();
    p.words("do so")?;
    Some((what, Restriction::MustBeBlockedByAll(by), this_turn))
}

pub(super) fn restriction_bare(p: &mut P) -> Option<Restriction> {
    alt!(p;
        // "they" for a plural subject (High Alert, Rolling Stones).
        |p| { p.words("can attack as though")?; p.one_of(&["it", "they"])?; p.words("didn't have defender").map(|_| Restriction::AttacksDespiteDefender) },
        // "can be blocked as though they didn't have plainswalk" (Great
        // Wall): a landwalk keyword only (CR 702.14).
        |p| {
            p.words("can be blocked as though")?;
            p.one_of(&["it", "they"])?;
            p.words("didn't have")?;
            let k = p.peek_word()?.to_string();
            (k.ends_with("walk") && k.len() > 4).then_some(())?;
            p.bump();
            Some(Restriction::BlockedDespite(k))
        },
        |p| { p.words("can block only")?; filter(p).map(Restriction::CanBlockOnly) },
        |p| p.words("can't be blocked by more than one creature").map(|_| Restriction::CantBeBlockedByMoreThanOne),
        |p| { p.words("can't be blocked by")?; filter(p).map(Restriction::CantBeBlockedBy) },
        |p| { p.words("can block an additional")?; p.attempt(|p| p.word("creature")); p.words("each combat").map(|_| Restriction::CanBlockAdditional(Amount::N(1))) },
        |p| p.words("can block any number of creatures").map(|_| Restriction::CanBlockAnyNumber),
        // Before the arms these open with: a PEG never retries "alone"
        // ([alone]).
        // ([damage-by-toughness]).
        |p| {
            p.one_of(&[
                "assigns combat damage equal to its toughness rather than its power",
                "assign combat damage equal to their toughness rather than their power",
            ]).map(|_| Restriction::AssignsDamageByToughness)
        },
        // [assigns-no-combat-damage]
        |p| p.one_of(&["assigns no combat damage", "assign no combat damage"]).map(|_| Restriction::AssignsNoCombatDamage),
        |p| p.words("can't attack or block alone").map(|_| Restriction::CantAttackOrBlockAlone),
        |p| p.words("can't attack alone").map(|_| Restriction::CantAttackAlone),
        |p| p.words("can't block alone").map(|_| Restriction::CantBlockAlone),
        |p| p.words("can't attack or block").map(|_| Restriction::CantAttackOrBlock),
        // "can't block this creature", "can't block it": one attacker, the
        // card or what was named before.
        |p| {
            p.words("can't block")?;
            let o = objects(p)?;
            matches!(o.quant, Quant::SelfRef | Quant::Unresolved(Hint::Antecedent)).then_some(Restriction::CantBlockObject(o))
        },
        |p| { p.words("can't block")?; filter(p).map(Restriction::CantBlockAny) },
        |p| p.words("can't block").map(|_| Restriction::CantBlock),
        // "can't attack you or planeswalkers you control".
        |p| {
            p.words("can't attack")?;
            let first = recipient(p)?;
            let mut v = vec![first];
            while let Some(r) = p.attempt(|p| { p.one_of(&["or", "and/or"])?; recipient(p) }) {
                v.push(r);
            }
            (v.len() > 1).then_some(Restriction::CantAttackAnyOf(v))
        },
        |p| p.words("can't attack a player it has already attacked this turn").map(|_| Restriction::CantAttackPlayerAttackedThisTurn),
        |p| { p.words("can't attack")?; let pl = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?; Some(Restriction::CantAttackPlayer(pl)) },
        |p| {
            p.one_of(&["attacks a player other than", "attack a player other than"])?;
            let pl = alt!(p; player_simple, |p| p.word("you").map(|_| Player::You))?;
            p.words("if able")?;
            Some(Restriction::AttacksPlayerOtherThan(pl))
        },
        |p| p.words("can't attack").map(|_| Restriction::CantAttack),
        // "can't be blocked except by three or more creatures"
        // ([blocked-by-at-least]).
        |p| {
            p.words("can't be blocked except by")?;
            let n = number(p)?;
            p.words("or more creatures")?;
            (n > 1).then_some(Restriction::CantBeBlockedByFewerThan(n))
        },
        |p| { p.words("can't be blocked except by")?; filter(p).map(Restriction::CantBeBlockedExceptBy) },
        |p| p.words("can't be blocked").map(|_| Restriction::CantBeBlocked),
        |p| p.words("can't be attacked").map(|_| Restriction::CantBeAttacked),
        |p| p.words("can't be countered").map(|_| Restriction::CantBeCountered),
        |p| p.words("can't be sacrificed").map(|_| Restriction::CantBeSacrificed),
        // [cant-become-untapped]
        |p| p.words("can't become untapped").map(|_| Restriction::CantBecomeUntapped),
        // "This spell can't be copied" (Choreographed Sparks) ([cant-be-copied]).
        |p| p.words("can't be copied").map(|_| Restriction::CantBeCopied),
        |p| {
            p.words("can't be the")?;
            p.one_of(&["targets", "target"])?;
            p.word("of")?;
            // A description of which spells and abilities, not an object
            // a later "that creature" could mean (Vines of Vastwood).
            let mut by = filter(p)?;
            // "black spells or abilities from black sources" is black spells
            // or abilities from black sources (CR 702.11d's own spelling):
            // an ability has no color, so the color the filter read over
            // both is the spells' alone, and the source's is the abilities'.
            let source_of = |f: &Filter| f.posts.iter().find_map(|q| match q { Post::FromSource(g) => Some(g.clone()), _ => None });
            if by.kind == Some(Noun::SpellOrAbility) && source_of(&by).is_some_and(|g| by.alts == [g]) {
                let spells = Filter {
                    alts: by.alts.clone(),
                    kind: Some(Noun::Spell),
                    posts: by.posts.iter().filter(|q| !matches!(q, Post::FromSource(_))).cloned().collect(),
                    or: None,
                };
                let abilities = Filter { alts: vec![], kind: Some(Noun::Ability), posts: by.posts.clone(), or: None };
                by = Filter { or: Some(Box::new(abilities)), ..spells };
            }
            if let Some(or) = by.or.as_deref_mut() {
                if or.kind == Some(Noun::Ability) && source_of(or).is_some_and(|g| or.alts == [g]) {
                    or.alts.clear();
                }
            }
            // "Aura spells", "abilities your opponents control", "white
            // spells or abilities from white sources": spells, abilities or
            // both, each alternative of an `or` too ([cant-be-target-of]).
            let casts = |f: &Filter| matches!(f.kind, Some(Noun::SpellOrAbility | Noun::Spell | Noun::Ability));
            let mut f = Some(&by);
            while let Some(g) = f {
                if !casts(g) { return None; }
                f = g.or.as_deref();
            }
            Some(Restriction::CantBeTargetOf(by))
        },
        |p| p.words("can't be regenerated").map(|_| Restriction::CantBeRegenerated),
        |p| p.words("can't enter the battlefield").map(|_| Restriction::CantEnterBattlefield),
        |p| p.words("can't be turned face up").map(|_| Restriction::CantBeTurnedFaceUp),
        |p| p.words("can't have counters put on it").map(|_| Restriction::CantHaveCountersPut),
        // "can't have hexproof or shroud", "can't have or gain flying".
        |p| {
            p.words("can't have")?;
            p.attempt(|p| p.words("or gain"));
            let mut v = vec![keyword(p)?];
            while let Some(k) = p.attempt(|p| { p.tok(&Tok::Comma)?; keyword(p) }) { v.push(k); }
            if let Some(k) = p.attempt(|p| { p.attempt(|p| p.tok(&Tok::Comma)); p.word("or")?; keyword(p) }) { v.push(k); }
            Some(Restriction::CantHave(v))
        },
        |p| p.words("must be blocked if able").map(|_| Restriction::MustBeBlocked),
        |p| p.one_of(&["attacks each combat if able", "attack each combat if able"]).map(|_| Restriction::AttacksEachCombat),
        |p| p.one_of(&["attacks this turn if able", "attack this turn if able"]).map(|_| Restriction::AttacksThisTurn),
        |p| {
            p.verb("attack")?;
            let whom = objects(p)?;
            p.words("during its controller 's next turn if able")?;
            Some(Restriction::AttacksNextTurn(whom))
        },
        |p| p.one_of(&["blocks each combat if able", "block each combat if able"]).map(|_| Restriction::BlocksEachCombat),
        // [blocks-this-turn]: "blocks this turn if able", "blocks this
        // creature this turn if able".
        |p| {
            p.verb("block")?;
            let whom = if p.next_words_are(&["this", "turn"]) { None } else { Some(objects(p)?) };
            p.words("this turn if able")?;
            Some(Restriction::BlocksThisTurn(whom))
        },
        // [this-combat-if-able]: "attacks this combat if able", "blocks it
        // this combat if able".
        |p| {
            p.verb("attack")?;
            let whom = if p.next_words_are(&["this", "combat"]) { None } else { Some(player_simple(p)?) };
            p.words("this combat if able")?;
            Some(Restriction::AttacksThisCombat(whom))
        },
        |p| {
            p.verb("block")?;
            let whom = if p.next_words_are(&["this", "combat"]) { None } else { Some(objects(p)?) };
            p.words("this combat if able")?;
            Some(Restriction::BlocksThisCombat(whom))
        },
        |p| p.one_of(&["doesn't untap during your untap step", "don't untap during your untap step"]).map(|_| Restriction::DoesntUntap(Player::You)),
        |p| p.words("doesn't untap during its controller 's untap step").map(|_| Restriction::DoesntUntap(Player::ControllerOf(Box::new(antecedent())))),
        // "Lands don't untap during their controllers' untap steps": each
        // object in its own controller's ([doesnt-untap-their-controllers]).
        |p| p.words("don't untap during their controllers ' untap steps").map(|_| Restriction::DoesntUntap(Player::ControllerOf(Box::new(antecedent())))),
        |p| p.one_of(&["doesn't untap during its controller 's next untap step", "don't untap during their controllers ' next untap steps", "don't untap during their controller 's next untap step"]).map(|_| Restriction::DoesntUntapNext),
        // "doesn't untap during your next untap step", "… during that
        // player's next untap step" ([doesnt-untap-next-of]).
        |p| {
            p.one_of(&["doesn't untap during", "don't untap during"])?;
            let who = alt!(p;
                |p| p.word("your").map(|_| Player::You),
                |p| { let who = player(p)?; p.tok(&Tok::Possessive)?; Some(who) },
            )?;
            p.words("next untap step")?;
            Some(Restriction::DoesntUntapNextOf(who))
        },
    )
}

pub(super) fn effect(p: &mut P) -> Option<Effect> {
    if let Some(e) = p.attempt(effect_first) {
        return Some(e);
    }
    if let Some(e) = p.attempt(effect_main) {
        return Some(e);
    }
    p.attempt(effect_more)
}

/// "a card name", "a nonartifact, nonland card name": the filter of the
/// card the chosen name is a name of (CR 201.4a). Only types and their
/// negations describe it; a name is not an object, so it has no posts.
fn chosen_card_name(p: &mut P) -> Option<Filter> {
    // "choose any card name" (Sorcerous Spyglass) is "a card name": any
    // card's name may be chosen either way ([any-card-name]).
    if p.words("any card name").is_some() {
        return Some(Filter {
            kind: Some(Noun::Card),
            ..Filter::default()
        });
    }
    p.one_of(&["a", "an"])?;
    if p.words("card name").is_some() {
        return Some(Filter {
            kind: Some(Noun::Card),
            ..Filter::default()
        });
    }
    let f = super::objects::filter(p)?;
    p.word("name")?;
    let typed = |a: &Adj| {
        matches!(
            a,
            Adj::Type(_) | Adj::Subtype(_) | Adj::Supertype(_) | Adj::Non(_)
        )
    };
    (f.kind == Some(Noun::Card)
        && f.posts.is_empty()
        && f.or.is_none()
        && f.alts.len() == 1
        && f.alts[0].iter().all(typed))
    .then_some(f)
}

/// Templates an older rule would read a shorter part of and commit to:
/// bare "shuffle" before "shuffle this artifact and your graveyard into
/// …", "gain control of target opponent" before "during that player's next
/// turn", a token before "attached to it", "becomes an artifact creature"
/// before "with power and toughness each equal to …", a player exiling the
/// top cards before "until …".
fn effect_first(p: &mut P) -> Option<Effect> {
    alt!(p;
        // "exiles cards from the top of their library until that player has
        // exiled cards with total mana value 20 or greater".
        |p| {
            let who = subject_player(p);
            let verb = dig_verb(p)?;
            p.words("cards from the top of")?;
            let whose = whose(p)?;
            p.words("library until")?;
            let again = player(p)?;
            if again != who && !(again == Player::That && who != Player::You) { return None; }
            p.words("has exiled cards with total")?;
            let total = compare(p)?;
            Some(Effect::DigUntilTotal { who, verb, zone: Zone::TopOfLibrary(whose), total })
        },
        // "reveals cards from the top of their library until an artifact or
        // creature card is revealed": the passive of "until they reveal".
        |p| {
            let who = subject_player(p);
            let verb = dig_verb(p)?;
            p.words("cards from the top of")?;
            let whose = whose(p)?;
            p.words("library until")?;
            let until = objects(p)?;
            p.word("is")?;
            let said = match verb { DigVerb::Exile => "exiled", DigVerb::Reveal => "revealed" };
            p.word(said)?;
            Some(Effect::UntilFound { who, verb, zone: Zone::TopOfLibrary(whose), until })
        },
        // "Shuffle this artifact and your graveyard into their owner's
        // library": objects and whole zones, one shuffle.
        |p| {
            let who = subject_player(p);
            p.verb("shuffle")?;
            let mut what = Vec::new();
            let mut zones = Vec::new();
            loop {
                if let Some(z) = p.attempt(|p| { let w = whose(p)?; zone_word(p, &w) }) {
                    zones.push(z);
                } else {
                    what.push(objects(p)?);
                }
                if p.attempt(|p| p.word("and")).is_none() { break; }
            }
            if what.is_empty() || what.len() + zones.len() < 2 { return None; }
            p.word("into")?;
            p.one_of(&["their owner 's library", "their owners ' libraries", "your library"])?;
            Some(Effect::ShuffleAllInto { who, what, zones })
        },
        // "gain control of target opponent during that player's next turn",
        // "You control target player during that player's next turn"
        // (Mindslaver), "… target opponent during their next turn"
        // ([control-player-turn]).
        |p| {
            p.attempt(|p| p.word("you"));
            p.one_of(&["gain control of", "control"])?;
            let who = player_simple(p)?;
            p.one_of(&["during that player 's next turn", "during their next turn"])?;
            Some(Effect::ControlPlayerNextTurn(who))
        },
        // "becomes an artifact creature with power and toughness each equal
        // to its mana value".
        |p| {
            let what = objects(p)?;
            p.verb("become")?;
            p.one_of(&["a", "an"])?;
            let types = group(p)?;
            p.words("with power and toughness each equal to")?;
            let each_equal_to = measure(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            let keeps = Keeps::implied_by(&types);
            Some(Effect::BecomesSized { what, types, keeps, each_equal_to, dur })
        },
        // "Create a Monster Role token attached to it."
        |p| {
            let who = subject_player(p);
            p.verb("create")?;
            let (n, token, name) = token_named(p)?;
            p.words("attached to")?;
            let to = objects(p)?;
            Some(Effect::CreateAttached { who, n, token, to, name })
        },
        // "double the value of X" (Unbound Flourishing): the spell's X.
        |p| {
            p.words("double the value of x")?;
            Some(Effect::DoubleX(antecedent()))
        },
        // "this creature becomes prepared", before "becomes" would read
        // "prepared" as a type it takes on.
        |p| {
            let what = objects(p)?;
            p.verb("become")?;
            p.word("prepared")?;
            Some(Effect::BecomesPrepared(what))
        },
        // "target creature becomes unprepared" (CR 723.3b).
        |p| {
            let what = objects(p)?;
            p.verb("become")?;
            p.word("unprepared")?;
            Some(Effect::BecomesUnprepared(what))
        },
        // "it becomes plotted" (CR 702.170c).
        |p| {
            let what = objects(p)?;
            p.verb("become")?;
            p.word("plotted")?;
            Some(Effect::BecomesPlotted(what))
        },
        // "target Mount you control becomes saddled until end of turn" (CR
        // 702.171b): it lasts the turn, which the text says.
        |p| {
            let what = objects(p)?;
            p.verb("become")?;
            p.words("saddled until end of turn")?;
            Some(Effect::BecomesSaddled(what))
        },
    )
}

fn effect_main(p: &mut P) -> Option<Effect> {
    alt!(p;
        // "If you cast a spell this way, pay life equal to its mana value
        // rather than pay its mana cost" after a lasting permission (Inside
        // Information): an alternative cost of the spells it lets you cast
        // (CR 118.9), as the static's `PaysRather` is.
        |p| {
            if !p.ahead("rather than") { return None; }
            let cost = costs(p)?;
            p.words("rather than")?;
            p.one_of(&["pay", "paying"])?;
            p.words("its mana cost")?;
            Some(Effect::PaysRather { what: antecedent(), cost })
        },
        // draw
        // "draws X cards plus an additional card for each time they've cast
        // a commander from the command zone this game" (Commander's Insight).
        |p| {
            let who = subject_player(p);
            p.verb("draw")?;
            let n = cards(p)?;
            p.words("plus an additional card for each")?;
            let each = super::amounts::each_time(p)?;
            Some(Effect::Draw { who, n: Amount::PlusEach(Box::new(n), Box::new(each)) })
        },
        |p| { let who = subject_player(p); p.verb("draw")?; let n = cards(p)?; Some(Effect::Draw { who, n }) },
        |p| { let who = subject_player(p); p.verb("draw")?; p.words("cards equal to")?; let n = measure(p)?; Some(Effect::Draw { who, n }) },
        // discard
        |p| { let who = subject_player(p); p.verb("discard")?; p.one_of(&["their hand", "your hand"])?; Some(Effect::DiscardHand(who)) },
        |p| {
            let who = subject_player(p);
            p.verb("discard")?;
            let what = objects(p)?;
            Some(Effect::Discard { who, what })
        },
        // damage
        // "Up to two target creatures you control each deal damage equal
        // to their power to target creature an opponent controls" (Allies
        // at Last): each target deals damage equal to its own power, as
        // Lukka's "Each creature you control deals damage equal to its
        // power" reads ([each-deal-their-power]).
        |p| {
            let source = objects(p)?;
            if !matches!(&source.quant, Quant::Target { n, .. } if *n != Amount::N(1)) {
                return None;
            }
            p.words("each deal damage equal to their power to")?;
            let to = recipients(p)?;
            Some(Effect::Damage {
                source: Some(source),
                n: Amount::PowerOf(Box::new(Objects { quant: Quant::Itself, filter: Filter::default() })),
                to,
                unpreventable: false,
                excess_to: None,
            })
        },
        |p| {
            let source = p.attempt(objects);
            // "If the gift was promised, ~ also deals 3 damage to that
            // creature's controller" (Blooming Blast): "also" says only
            // that a damage came before ([also-deals]). Not after a bare
            // "it": "If this spell was kicked, it also deals 4 damage"
            // (Goblin Barrage) is the spell, which the nearest-fit binder
            // would take for the creature the first damage was dealt to.
            if let Some(s) = &source {
                if p.peek_word() == Some("also") {
                    let it = Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: Filter::default() };
                    if *s == it {
                        return None;
                    }
                    p.bump();
                }
            }
            p.verb("deal")?;
            let (n, to) = alt!(p;
                |p| { let n = amount(p)?; p.word("damage")?; p.word("to")?; Some((n, recipients(p)?)) },
                // "~ deals 4 damage instead if …": to whatever the damage it
                // replaces was dealt to.
                |p| { let n = amount(p)?; p.word("damage")?; (p.peek_word() == Some("instead")).then(|| (n, vec![Recipient::Same])) },
                |p| { p.words("damage equal to")?; let n = measure(p)?; p.word("to")?; Some((n, recipients(p)?)) },
                |p| { p.words("damage to")?; let r = recipients(p)?; p.words("equal to")?; Some((measure(p)?, r)) },
            )?;
            let to = damage_to_itself(source.as_ref(), to)?;
            Some(Effect::Damage { source, n, to, unpreventable: false, excess_to: None })
        },
        // destroy / exile
        |p| {
            p.word("destroy")?;
            let what = objects(p)?;
            let no_regen = cant_be_regenerated(p, std::slice::from_ref(&what));
            Some(Effect::Destroy { what, no_regen })
        },
        |p| {
            p.words("change the target of")?;
            let what = objects(p)?;
            p.word("to")?;
            let to = objects(p)?;
            Some(Effect::ChangeTargetTo { what, to })
        },
        // "Change a target of target spell or ability to this creature"
        // (Spellskite): only one of its targets ([change-a-target]).
        |p| {
            p.words("change a target of")?;
            let what = objects(p)?;
            p.word("to")?;
            let to = objects(p)?;
            Some(Effect::ChangeATargetTo { what, to })
        },
        |p| { p.words("change the target of")?; objects(p).map(Effect::ChangeTarget) },
        // "you untap all lands you control": an imperative said with its
        // subject, which is the "you" it implies anyway.
        |p| {
            p.word("you")?;
            if !p.peek_word().is_some_and(|w| matches!(w, "untap" | "tap" | "exile" | "destroy" | "return" | "put" | "attach" | "choose")) { return None; }
            effect(p)
        },
        // "you may have this land deal 3 damage to any target": after "may",
        // an object's verb is said with "have".
        |p| {
            p.word("have")?;
            let e = effect(p)?;
            // "you may have it become a 0/0 Elemental creature until end of
            // turn" (Crawling Barrens).
            // "you may have target creature get -1/-1 until end of turn".
            // "you may have it connive" (Baron Strucker): an object's
            // keyword action ([have-it-act]).
            matches!(e, Effect::Damage { source: Some(_), .. } | Effect::Fight { .. } | Effect::Becomes { .. } | Effect::Modify { .. } | Effect::LoseKeywords { .. } | Effect::Performed { .. } | Effect::Action { by: Some(_), .. }).then_some(e)
        },
        |p| { p.words("damage can't be prevented")?; duration(p).map(Effect::DamageCantBePrevented) },
        // "The damage can't be prevented." (Combust): said of the damage
        // before it, which `sentences::unpreventable_after` folds it into
        // as that Damage's `unpreventable`; the line is refused where no
        // damage takes it ([damage-cant-be-prevented]). Never a lasting
        // rule: a bare "Damage can't be prevented" with no duration is a
        // static's.
        |p| { p.words("the damage can't be prevented")?; Some(Effect::DamageCantBePrevented(Duration::Permanent)) },
        // "Excess damage is dealt to that creature's controller instead."
        // (Flame Spill): said of the damage before it, which
        // `sentences::excess_after` folds it into as that Damage's
        // `excess_to`; the line is refused where no damage takes it
        // ([excess-dealt-instead]).
        |p| {
            p.words("excess damage is dealt to")?;
            let to = recipients(p)?;
            p.word("instead")?;
            Some(Effect::RedirectDamage(to))
        },
        |p| {
            let (who, floor) = damage_life_floor(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::DamageLifeFloor { who, floor, dur })
        },
        |p| { let who = subject_player(p); p.verb("lose")?; p.words("the game")?; Some(Effect::LoseGame(who)) },
        |p| { let who = subject_player(p); p.verb("lose")?; p.words("all unspent mana")?; Some(Effect::LosesUnspentMana(who)) },
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            let keywords = keyword_list(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::LoseKeywords { what, keywords, dur })
        },
        |p| { p.word("exile")?; zone(p).map(Effect::ExileZone) },
        // "Exile ~ or up to one target creature" (Kaya, Ghost Assassin):
        // the target is chosen as the ability is activated, and which of
        // the two is exiled as it resolves ([exile-self-or-target]).
        |p| {
            p.word("exile")?;
            let me = objects(p)?;
            (me.quant == Quant::SelfRef).then_some(())?;
            p.word("or")?;
            let other = objects(p)?;
            matches!(other.quant, Quant::Target { .. }).then_some(())?;
            Some(Effect::Or(vec![Effect::Exile(me), Effect::Exile(other)]))
        },
        |p| {
            p.word("exile")?;
            let what = objects(p)?;
            // "You may exile a nonland card from their hand or the chosen
            // creature until Cloak and Dagger leave the battlefield": which
            // of the two is exiled is chosen as it resolves, each until the
            // same object leaves ([exile-self-or-target]).
            let other = p.attempt(|p| { p.word("or")?; objects(p) });
            p.word("until")?;
            let until = objects(p)?;
            // A name that reads as several ("Cloak and Dagger") takes the
            // plural verb.
            p.verb("leave")?;
            p.words("the battlefield")?;
            Some(match other {
                Some(other) => Effect::Or(vec![
                    Effect::ExileUntilLeaves { what, until: until.clone() },
                    Effect::ExileUntilLeaves { what: other, until },
                ]),
                None => Effect::ExileUntilLeaves { what, until },
            })
        },
        // "exile target creature an opponent controls until an opponent
        // becomes the monarch" (Palace Jailer, CR 610.3).
        |p| {
            p.word("exile")?;
            let what = objects(p)?;
            p.word("until")?;
            let who = player(p)?;
            p.verb("become")?;
            p.words("the monarch")?;
            Some(Effect::ExileUntil { what, until: Event::BecomesMonarch(who) })
        },
        |p| {
            p.word("exile")?;
            let what = exiled_pronoun(p)?;
            p.word("with")?;
            let n = amount_a(p)?;
            let kind = counter_kind(p)?;
            p.one_of(&["counter on it", "counters on it", "counter on them", "counters on them"])?;
            Some(Effect::ExileWithCounters { what, n, kind })
        },
        |p| { p.word("exile")?; let what = objects(p)?; p.words("face down")?; Some(Effect::ExileFaceDown(what)) },
        // "Exile cards from the top of your library until you exile a
        // nonland card" is the dig below, not "exile cards".
        |p| {
            p.word("exile")?;
            let dig = p.at("cards") && matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if w == "from") && p.ahead("library until");
            if dig { return None; }
            exiled_pronoun(p).map(Effect::Exile)
        },
        |p| {
            let who = subject_player(p);
            p.verb("pay")?;
            let cost = alt!(p;
                |p| { let n = amount(p)?; p.word("life")?; Some(vec![Cost::PayLife(n)]) },
                |p| p.words("any amount of life").map(|_| vec![Cost::PayLife(Amount::AnyAmount)]),
                // "you may pay life equal to its power".
                |p| { p.words("life equal to")?; measure(p).map(|n| vec![Cost::PayLife(n)]) },
                |p| { p.words("any amount of")?; sym(p, "E")?; Some(vec![Cost::PayEnergy(Amount::AnyAmount)]) },
                |p| p.words("any amount of mana").map(|_| vec![Cost::AmountOfMana(Amount::AnyAmount)]),
                // "pay {1} and 3 life".
                |p| { let m = mana(p)?; p.word("and")?; let n = amount(p)?; p.word("life")?; Some(vec![Cost::Mana(m), Cost::PayLife(n)]) },
                // "pay {2} for each creature chosen this way" (Mudslide): one
                // payment, made all at once ([pay-per]).
                |p| { let c = costs(p)?; Some(per_costs(p, c)) },
            )?;
            Some(Effect::Pay { who, cost })
        },
        prevent,
        // "The next 1 damage that would be dealt to this creature this turn
        // is dealt to target creature you control instead" (Nomads en-Kor)
        // ([redirect-next]).
        |p| {
            p.words("the next")?;
            let n = amount(p)?;
            p.words("damage that would be dealt to")?;
            let from = recipients(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            p.words("is dealt to")?;
            let to = recipients(p)?;
            p.word("instead")?;
            Some(Effect::RedirectNext { n, from, dur, to })
        },
        // "All damage that would be dealt to target creature this turn is
        // dealt to you instead" (Sivvi's Valor), "All combat damage that
        // would be dealt to you by unblocked creatures this turn is dealt
        // to this creature instead" (Kjeldoran Royal Guard): a one-shot
        // effect that makes [damage-redirected]'s replacement for the
        // turn ([redirect-this-turn]). Only with the duration; without one
        // it is the static.
        |p| {
            p.word("all")?;
            let combat = p.attempt(|p| p.word("combat")).is_some();
            p.words("damage that would be dealt")?;
            // "dealt this turn to target creature you control" (Kor Chant).
            let first = p.attempt(duration);
            p.word("to")?;
            let from = recipients(p)?;
            // "all damage that would be dealt to it this turn" (Karona's
            // Zealot): a replacement binds the objects its own event says
            // ([replacement-binds-event]), so a bare "it" there would point
            // at the event's source, not at the creature; left unread.
            if from.iter().any(|r| matches!(r.objects(), Some(o) if matches!(o.quant, Quant::Unresolved(_)))) {
                return None;
            }
            let early = if first.is_none() { p.attempt(duration) } else { None };
            let by = p.attempt(|p| { p.word("by")?; objects(p) });
            let late = if first.is_none() && early.is_none() && by.is_some() { p.attempt(duration) } else { None };
            let dur = first.or(early).or(late)?;
            if dur != Duration::ThisTurn {
                return None;
            }
            p.words("is dealt to")?;
            let new = recipients(p)?;
            p.word("instead")?;
            let what = by.unwrap_or_else(|| Objects { quant: Quant::One, filter: Filter { kind: Some(Noun::Source), ..Filter::default() } });
            let event = if combat {
                let [to] = <[Recipient; 1]>::try_from(from).ok()?;
                Event::DealsCombatDamageTo { what, to }
            } else {
                Event::DealsDamageTo { what, to: from }
            };
            Some(Effect::During {
                dur,
                then: vec![Effect::Replacement { event: Box::new(event), instead: vec![Effect::RedirectDamage(new)] }],
            })
        },
        |p| {
            let what = objects(p)?;
            p.verb("become")?;
            p.words("a copy of")?;
            let of = objects(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            let except = p.attempt(exceptions).unwrap_or_default();
            Some(Effect::BecomesCopy { what, of, dur, except })
        },
        // "Target creature with flying has base power 0 until end of turn"
        // (Island of Wak-Wak), "this creature has base power 8 until end of
        // turn" (Crater Elemental): the base power alone set, as "its base
        // power becomes 0" ([has-base-power]).
        |p| {
            let what = objects(p)?;
            p.verb("have")?;
            p.words("base power")?;
            let Tok::Num(n) = p.peek()? else { return None };
            let n = *n;
            p.bump();
            // "base power 1 or base toughness 1" (Vhati il-Dal) is a choice.
            if p.peek_word() == Some("or") {
                return None;
            }
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::BaseBecomes { what, power: Some(Amount::N(n)), toughness: None, dur })
        },
        // "this creature's base power and toughness become 4/2 until end of
        // turn", "you may have this creature's base power become equal to
        // that creature's power" (CR 613.4b).
        |p| {
            let have = p.attempt(|p| p.word("have")).is_some();
            // "the base power and toughness of other creatures you control"
            // (Tanazir Quandrix): the same, said of a group.
            let of = p.attempt(|p| { p.words("the base power and toughness of")?; objects(p) });
            let (what, both) = match of {
                Some(o) => (o, true),
                None => {
                    let what = alt!(p;
                        |p| p.word("its").map(|_| antecedent()),
                        |p| { let o = objects(p)?; p.tok(&Tok::Possessive)?; Some(o) },
                    )?;
                    p.word("base")?;
                    let both = alt!(p;
                        |p| p.words("power and toughness").map(|_| true),
                        |p| p.word("power").map(|_| false),
                    )?;
                    (what, both)
                }
            };
            match (have, both) {
                (true, _) => p.word("become")?,
                (false, true) => p.word("become")?,
                (false, false) => p.word("becomes")?,
            }
            let (power, toughness) = alt!(p;
                |p| match p.peek()? {
                    Tok::Pt(Pt { power: PtPart::N(a), toughness: PtPart::N(b), signed: false }) if both => {
                        let (a, b) = (*a, *b);
                        p.bump();
                        Some((Some(Amount::N(u32::try_from(a).ok()?)), Some(Amount::N(u32::try_from(b).ok()?))))
                    }
                    _ => None,
                },
                // "become equal to Sita Varma's power": both stats, one number.
                |p| {
                    if !both { return None; }
                    p.words("equal to")?;
                    let o = objects(p)?;
                    p.tok(&Tok::Possessive)?;
                    p.word("power")?;
                    if p.peek_word() == Some("and") { return None; }
                    let n = Amount::PowerOf(Box::new(o));
                    Some((Some(n.clone()), Some(n)))
                },
                |p| {
                    if !both { return None; }
                    p.words("equal to")?;
                    let of = alt!(p;
                        |p| { let o = objects(p)?; p.tok(&Tok::Possessive)?; p.words("power and toughness")?; Some(o) },
                        |p| { p.words("the power and toughness of")?; objects(p) },
                    )?;
                    Some((Some(Amount::PowerOf(Box::new(of.clone()))), Some(Amount::ToughnessOf(Box::new(of)))))
                },
                |p| {
                    if both { return None; }
                    p.words("equal to")?;
                    Some((Some(measure(p)?), None))
                },
            )?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::BaseBecomes { what, power, toughness, dur })
        },
        // "you may have it become a copy of any creature on the battlefield".
        |p| {
            p.word("have")?;
            let what = objects(p)?;
            p.words("become a copy of")?;
            let of = objects(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            let except = p.attempt(exceptions).unwrap_or_default();
            Some(Effect::BecomesCopy { what, of, dur, except })
        },
        |p| {
            let what = objects(p)?;
            becomes(p, what)
        },
        |p| { let who = subject_player(p); p.verb("win")?; p.words("the game")?; Some(Effect::WinGame(who)) },
        // "your life total becomes 15", "target player's life total becomes 10".
        |p| {
            let who = whose(p)?;
            p.words("life total becomes")?;
            let n = alt!(p;
                |p| { p.words("equal to")?; measure(p) },
                measure,
                amount,
            )?;
            Some(Effect::LifeTotalBecomes { who, n })
        },
        // "Double your life total" (Live Long and Prosper): the player
        // gains or loses life until it is twice what it was (CR 701.10d)
        // ([double-life-total]).
        |p| {
            p.word("double")?;
            let who = whose(p)?;
            p.words("life total")?;
            // The target is chosen once; its life total is "that player's".
            let whose_total = match who {
                Player::Target | Player::TargetOpponent => Player::That,
                ref w => w.clone(),
            };
            let n = Amount::Twice(Box::new(Amount::LifeTotal(whose_total)));
            Some(Effect::LifeTotalBecomes { who, n })
        },
        |p| {
            p.words("roll a")?;
            // "Roll a six-sided die" is a d6 ([six-sided-die]).
            let six = p.attempt(|p| p.words("six-sided die")).is_some();
            match if six { Ok(6) } else { p.peek_word()?.strip_prefix('d')?.parse() } {
                Ok(sides) => {
                    if !six {
                        p.bump();
                    }
                    // "and add that spell's mana value" (Gale's Redirection).
                    let add = p.attempt(|p| { p.words("and add")?; measure(p) });
                    Some(Effect::RollDie { sides, add })
                }
                Err(_) => None,
            }
        },
        // "roll X six-sided dice", "roll two d6".
        |p| {
            p.verb("roll")?;
            let n = amount(p)?;
            let sides = match p.peek_word()? {
                "six-sided" => { p.bump(); p.word("dice")?; 6 }
                w => { let s = w.strip_prefix('d')?.parse().ok()?; p.bump(); s }
            };
            Some(Effect::RollDice { n, sides })
        },
        |p| {
            let who = subject_player(p);
            p.one_of(&["don't lose", "doesn't lose"])?;
            let mana = alt!(p;
                |p| p.words("this mana").map(|_| KeptMana::This),
                |p| {
                    p.word("unspent")?;
                    let c = p.attempt(|p| { let c = color_word(p.peek_word()?)?; p.bump(); Some(c) });
                    p.word("mana")?;
                    Some(KeptMana::Unspent(c))
                },
            )?;
            p.words("as steps and phases end")?;
            Some(Effect::KeepsMana { who, mana })
        },
        // [spend-not]: "This mana can't be spent to cast nonartifact
        // spells"; a rule on the mana, an effect of the ability that made it
        // ([spend-this-mana]).
        // Both end their sentence: "Spend this mana only to activate an
        // ability or cast an artifact spell" is one rule with two uses, never
        // a rule "or" a cast.
        |p| {
            p.words("this mana can't be spent")?;
            let uses = super::spend_uses(p)?;
            matches!(p.peek(), None | Some(Tok::Period | Tok::Quote)).then_some(Effect::SpendNot(uses))
        },
        |p| {
            p.words("spend this mana only")?;
            let uses = super::spend_uses(p)?;
            // "…, and that spell can't be countered": a rule for what the mana paid for.
            let then = p.attempt(|p| {
                p.words(", and")?;
                let what = super::pronoun(p)?;
                let rule = restriction(p)?;
                Some((what, rule))
            });
            matches!(p.peek(), None | Some(Tok::Period | Tok::Quote)).then_some(Effect::SpendOnly { uses, then })
        },
        // "Double the amount of each type of unspent mana you have"
        // (Doubling Cube) ([double-unspent-mana]).
        |p| p.words("double the amount of each type of unspent mana you have").map(|_| Effect::AddMana(ManaAdd::EachTypeUnspent)),
        |p| {
            p.words("double the")?;
            let stats = alt!(p;
                |p| p.words("power and toughness").map(|_| vec![Stat::Power, Stat::Toughness]),
                |p| stat(p).map(|s| vec![s]),
            )?;
            p.word("of")?;
            let of = objects(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::Double { stats, of, dur })
        },
        // "Double target creature's power until end of turn".
        // "double its power until end of turn" (Embercleave's kin: the
        // trigger's creature, [double-its-power]).
        |p| {
            p.word("double")?;
            let of = alt!(p;
                |p| p.word("its").map(|_| antecedent()),
                |p| { let o = objects(p)?; p.tok(&Tok::Possessive)?; Some(o) },
            )?;
            let stats = alt!(p;
                |p| p.words("power and toughness").map(|_| vec![Stat::Power, Stat::Toughness]),
                |p| stat(p).map(|s| vec![s]),
            )?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::Double { stats, of, dur })
        },
        |p| {
            p.word("move")?;
            let counters = objects(p)?;
            if !matches!(counters.filter.kind, Some(Noun::Counter(_))) { return None; }
            p.word("from")?;
            let from = objects(p)?;
            p.word("onto")?;
            let to = objects(p)?;
            Some(Effect::MoveCounters { counters, from, to })
        },
        // "put those counters on ~": the object's own "on" reads where.
        |p| {
            p.word("put")?;
            let mut those = objects(p)?;
            if those.quant != Quant::Unresolved(Hint::Antecedent) || !matches!(those.filter.kind, Some(Noun::Counter(_))) { return None; }
            let on = match those.filter.posts.pop() { Some(Post::On(o)) => *o, _ => return None };
            Some(Effect::PutThoseCounters { those, on })
        },
        // "if it had counters on it, put those counters on up to one target
        // creature" (Scolding Administrator, Iron Apprentice): the object's
        // "on" post takes no target, so the target is read here; the
        // trigger's condition says whose counters ([those-counters-had]).
        |p| {
            if !p.said_before(&["had", "counters", "on", "it"]) { return None; }
            p.words("put those counters on")?;
            let on = objects(p)?;
            let those = Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: Filter { kind: Some(Noun::Counter(None)), ..Filter::default() } };
            Some(Effect::PutThoseCounters { those, on })
        },
        // "Each player exiles all creature cards from their graveyard, then
        // sacrifices all creatures they control": read by "A verb that takes
        // no player" below.
        // "It's an enchantment.": what it is as it enters, which "becomes"
        // would make it only afterwards (CR 611.2e).
        // "That creature is a black Zombie in addition to its other colors
        // and types": the same of a named earlier object.
        // "They're an artifact." (Tom, Bert, and William): a card named in
        // the plural ([plural-self-name]).
        // "They're black Zombies in addition to their other colors and
        // types" (Grimoire of the Dead), "Those creatures are Vampires …"
        // (Shilgengar): several objects, said with no article
        // ([they-are-in-addition]).
        |p| {
            let (what, plural) = alt!(p;
                |p| p.word("it's").map(|_| (antecedent(), false)),
                |p| p.one_of(&["they're", "they are"]).map(|_| (antecedent(), true)),
                |p| {
                    let w = objects(p)?;
                    if w.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
                    let plural = p.one_of(&["is", "are"])? == "are";
                    Some((w, plural))
                },
            )?;
            // "That creature is black and is a Nightmare …" (Chainer): the
            // color said first, its own predicate.
            let colored = p
                .attempt(|p| {
                    let g = group(p)?;
                    if g.is_empty() || !g.iter().all(|a| matches!(a, Adj::Color(_))) { return None; }
                    p.words("and is")?;
                    Some(g)
                })
                .unwrap_or_default();
            // "They're an artifact." (Tom, Bert, and William) keeps its
            // article; a plural noun after "they're" has none.
            if p.attempt(|p| p.one_of(&["a", "an"])).is_none() && !plural {
                return None;
            }
            // "Each of them is a 1/1 Spirit with flying in addition to its
            // other types" (Storm of Souls): the size and keywords it has.
            let pt = p.attempt(|p| match p.peek()? { Tok::Pt(pt) if !pt.signed => { let pt = *pt; p.bump(); Some(pt) } _ => None });
            let mut types = group(p)?;
            if !colored.is_empty() && types.iter().any(|a| matches!(a, Adj::Color(_))) { return None; }
            // "It's a green Mutant with base power and toughness 3/3" (The
            // Master, Transcendent): the size said after what it is, the
            // same base size as Storm of Souls' "a 1/1 Spirit"
            // ([as-it-enters]).
            let pt = match pt {
                Some(pt) => Some(pt),
                None => p.attempt(|p| {
                    p.words("with base power and toughness")?;
                    match p.peek()? { Tok::Pt(pt) if !pt.signed => { let pt = *pt; p.bump(); Some(pt) } _ => None }
                }),
            };
            let (gains, abilities) = match pt {
                Some(_) => (p.attempt(|p| { p.word("with")?; keyword_list(p) }).unwrap_or_default(), vec![]),
                // "It's an Aura enchantment with enchant Forest you control
                // and "Enchanted Forest has …"" (Old-Growth Troll): what it
                // has as it enters, a quoted ability among them.
                None => p.attempt(|p| { p.word("with")?; keywords_then_quoted(p) }).unwrap_or_default(),
            };
            let keeps = p.attempt(keeps).unwrap_or_else(|| Keeps::implied_by(&types));
            types.splice(0..0, colored);
            Some(Effect::IsNow { what, types, keeps, pt, gains, abilities, loses: vec![] })
        },
        // "It has flying and is an Angel in addition to its other types"
        // (Valkyrie's Call): the keywords it has, said before what it is
        // ([has-and-is]).
        |p| {
            p.words("it has")?;
            let gains = keyword_list(p)?;
            p.words("and is")?;
            p.one_of(&["a", "an"])?;
            let types = group(p)?;
            let keeps = keeps(p)?;
            Some(Effect::IsNow { what: antecedent(), types, keeps, pt: None, gains, abilities: vec![], loses: vec![] })
        },
        // "it deals that much damage plus 2 instead".
        |p| {
            let source = objects(p)?;
            p.verb("deal")?;
            p.words("that much damage plus")?;
            let that = Box::new(Amount::ThatDamage);
            // "plus X" (Taii Wakeen, Hawkeye) and "plus an amount of damage
            // equal to the number of fire counters on this enchantment"
            // (Fated Firepower): the added damage is an amount, not a
            // number ([damage-plus-amount]).
            let n = alt!(p;
                |p| number(p).map(|k| Amount::Plus(that.clone(), k)),
                |p| p.word("x").map(|_| Amount::Sum(that.clone(), Box::new(Amount::X))),
                |p| {
                    p.words("an amount of damage equal to")?;
                    Some(Amount::Sum(that.clone(), Box::new(measure(p)?)))
                },
            )?;
            let to = p.attempt(|p| { p.word("to")?; recipients(p) });
            Some(Effect::ThatDamage { source, n, to })
        },
        // "it deals double that damage instead": a replacement's new amount.
        |p| {
            let source = objects(p)?;
            p.verb("deal")?;
            let n = alt!(p;
                |p| p.word("double").map(|_| Amount::Twice(Box::new(Amount::ThatDamage))),
                |p| p.word("triple").map(|_| Amount::Thrice(Box::new(Amount::ThatDamage))),
            )?;
            p.words("that damage")?;
            let to = p.attempt(|p| { p.word("to")?; recipients(p) });
            Some(Effect::ThatDamage { source, n, to })
        },
        |p| {
            p.words("double the number of")?;
            let kind = alt!(p;
                |p| { let k = counter_kind(p)?; p.word("counters")?; Some(Some(k)) },
                |p| p.words("each kind of counter").map(|_| None),
            )?;
            p.word("on")?;
            let on = objects(p)?;
            Some(Effect::DoubleCounters { kind, on })
        },
        |p| {
            p.word("distribute")?;
            let n = amount_a(p)?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            p.word("among")?;
            let among = objects(p)?;
            Some(Effect::DistributeCounters { n, kind, among })
        },
        |p| { p.word("remove")?; let what = objects(p)?; p.words("from combat")?; Some(Effect::RemoveFromCombat(what)) },
        |p| {
            let who = subject_player(p);
            p.verb("separate")?;
            let what = objects(p)?;
            p.word("into")?;
            let (n, faces) = alt!(p;
                |p| { let n = number(p)?; p.word("piles")?; Some((n, PileFaces::Up)) },
                |p| p.words("a face-down pile and a face-up pile").map(|_| (2, PileFaces::OneDown)),
            )?;
            Some(Effect::SeparatePiles { who, what, n, faces })
        },
        // "they get that many poison counters": counters on a player.
        |p| {
            let who = player(p)?;
            p.verb("get")?;
            let n = amount_a(p)?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            Some(Effect::GetCounters { who, n, kind })
        },
        // "each player exiles cards from the top of their library until they
        // exile a nonland card".
        |p| {
            let who = subject_player(p);
            let verb = dig_verb(p)?;
            p.words("cards from the top of")?;
            let whose = whose(p)?;
            p.word("library")?;
            p.word("until")?;
            // "until they exile": the same player again, so nothing new to keep.
            let again = player(p)?;
            if again != who && !(again == Player::That && who != Player::You) { return None; }
            if dig_verb(p)? != verb { return None; }
            let until = objects(p)?;
            Some(Effect::UntilFound { who, verb, zone: Zone::TopOfLibrary(whose), until })
        },
        |p| {
            let who = subject_player(p);
            p.verb("shuffle")?;
            let w = whose(p)?;
            let mut zones = vec![zone_word(p, &w)?];
            while let Some(z) = p.attempt(|p| { p.one_of(&[", and", "and", ","])?; zone_word(p, &w) }) {
                zones.push(z);
            }
            p.word("into")?;
            if whose(p)? != w { return None; }
            p.word("library")?;
            Some(Effect::ShuffleZones { who, zones })
        },
        |p| {
            let who = subject_player(p);
            p.one_of(&["have no maximum hand size", "has no maximum hand size"])?;
            let dur = duration(p)?;
            Some(Effect::NoMaxHandSize { who, dur })
        },
        // "it enters with a number of additional +1/+1 counters on it equal to …".
        |p| {
            let what = objects(p)?;
            // "This creature enters with …" is the card's own static.
            if what.quant == Quant::SelfRef { return None; }
            p.verb("enter")?;
            p.word("with")?;
            let counted = p.attempt(|p| p.words("a number of")).is_some();
            let n = if counted { None } else { Some(amount_a(p)?) };
            let additional = p.attempt(|p| p.word("additional")).is_some();
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            p.one_of(&["on it", "on them"])?;
            let n = match n {
                Some(n) => n,
                None => { p.words("equal to")?; measure(p)? }
            };
            let n = if additional { Amount::Additional(Box::new(n)) } else { n };
            // "It enters with three +1/+1 counters on it for each creature
            // card exiled this way" (Mimeoplasm, Revered One): the count is
            // the amount, one event, never a loop over what it counts
            // ([counters-for-each]).
            let n = if counted { n } else { super::statics::counters_for_each(p, n)? };
            Some(Effect::EntersWithCounters { what, n, kind })
        },
        // "you get that many additional upkeep steps after this phase"
        // (Obeka), "there is an additional end step after this step"
        // ([additional-steps], CR 500.9, 500.10).
        added_steps,
        |p| {
            let (after, phases) = alt!(p;
                |p| {
                    let after = this_phase(p)?;
                    p.tok(&Tok::Comma)?;
                    p.one_of(&["there is", "there's", "there are"])?;
                    Some((after, extra_phases(p)?))
                },
                |p| {
                    p.one_of(&["there is", "there's", "there are"])?;
                    let mut phases = extra_phases(p)?;
                    let after = this_phase(p)?;
                    // "an additional combat phase after this phase, followed
                    // by an additional main phase" (Overpowering Attack):
                    // the same list, its point said after the first
                    // ([phase-point-after-first]).
                    if phases.len() == 1 {
                        if let Some(more) = p.attempt(|p| {
                            p.attempt(|p| p.tok(&Tok::Comma));
                            p.words("followed by")?;
                            extra_phases(p)
                        }) {
                            phases.extend(more);
                        }
                    }
                    Some((after, phases))
                },
            )?;
            Some(Effect::AdditionalPhases { after, phases })
        },
        |p| { let who = player(p)?; p.one_of(&["does the same", "do the same"])?; Some(Effect::DoesTheSame(who)) },
        |p| { let who = subject_player(p); p.verb("skip")?; p.words("that turn")?; Some(Effect::Skip { who, what: Skipped::ThatTurn }) },
        // "You skip your next turn", "you skip your next two turns" (Eater
        // of Days), "target player skips their next untap step" (Yosei)
        // ([skip-next-turn]).
        |p| {
            let who = subject_player(p);
            p.verb("skip")?;
            let w = whose(p)?;
            (w == who || w == Player::That && who != Player::You).then_some(())?;
            p.word("next")?;
            let (n, of) = alt!(p;
                |p| p.word("turn").map(|_| (1, Occurrence::Turn)),
                |p| { let n = number(p)?; (n >= 2).then_some(())?; p.word("turns")?; Some((n, Occurrence::Turn)) },
                |p| p.words("untap step").map(|_| (1, Occurrence::UntapStep)),
                |p| p.words("upkeep step").map(|_| (1, Occurrence::UpkeepStep)),
                |p| p.words("draw step").map(|_| (1, Occurrence::DrawStep)),
                |p| p.words("combat phase").map(|_| (1, Occurrence::CombatPhase)),
            )?;
            Some(Effect::Skip { who, what: Skipped::Next { n, of } })
        },
        // "If it would leave the battlefield, exile it instead of putting it
        // anywhere else": a replacement effect an effect creates.
        |p| {
            p.word("if")?;
            let what = objects(p)?;
            // "If ~ would be put into a graveyard …" on an instant is the
            // card's own static, which works from any zone.
            if what.quant == Quant::SelfRef { return None; }
            p.word("would")?;
            let event = would(p, &what)?;
            // "If that creature would die this turn, exile it instead": the
            // replacement lasts the turn.
            let this_turn = p.attempt(|p| p.words("this turn")).is_some();
            p.tok(&Tok::Comma)?;
            let instead = clauses(p)?;
            p.attempt(|p| p.word("instead"));
            let e = Effect::Replacement { event: Box::new(event), instead };
            Some(if this_turn { Effect::During { dur: Duration::ThisTurn, then: vec![e] } } else { e })
        },
        // "Until end of turn, if you tap a land you control for mana, it
        // produces {U} instead of any other type" (Deep Water): the same
        // replacement as the static's, made by an effect ([produces-instead]).
        |p| {
            p.word("if")?;
            let event = alt!(p;
                |p| {
                    let who = player(p)?;
                    p.verb("tap")?;
                    let what = objects(p)?;
                    p.words("for mana")?;
                    Some(Event::TapsForMana { who, what })
                },
                |p| { let what = objects(p)?; p.words("is tapped for mana")?; Some(Event::TappedForMana(what)) },
            )?;
            p.tok(&Tok::Comma)?;
            let instead = clauses(p)?;
            matches!(&instead[..], [Effect::ProducesInstead { .. }]).then_some(())?;
            Some(Effect::Replacement { event: Box::new(event), instead })
        },
        // "Until end of turn, if one or more tokens would be created under
        // your control, twice that many of those tokens are created instead"
        // (Kaya, Geist Hunter): under a leading duration, any replacement a
        // static can state, made by the effect for that long
        // ([effect-replacement-for-a-while]).
        |p| {
            if !p.during { return None; }
            match &mut super::statics::replacement(p)?[..] {
                [Static::Replacement { event, instead }] => Some(Effect::Replacement { event: event.clone(), instead: std::mem::take(instead) }),
                _ => None,
            }
        },
        // "Those tokens plus an additional Food token are created instead".
        |p| {
            let those = pronoun(p)?;
            if those.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
            p.word("plus")?;
            let (n, token) = extra_token(p)?;
            p.words("are created")?;
            Some(Effect::CreateThosePlus { by: Actor::Passive, those, n, token })
        },
        |p| {
            let who = subject_player(p);
            p.verb("create")?;
            let those = pronoun(p)?;
            if those.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
            p.word("plus")?;
            let (n, token) = extra_token(p)?;
            Some(Effect::CreateThosePlus { by: Actor::Player(who), those, n, token })
        },
        // "create five of those tokens": more of the tokens an earlier
        // effect made.
        |p| {
            let who = subject_player(p);
            p.verb("create")?;
            let n = amount(p)?;
            p.word("of")?;
            let those = pronoun(p)?;
            if those.quant != Quant::Unresolved(Hint::Antecedent) { return None; }
            Some(Effect::CreateThose { by: Actor::Player(who), n, those })
        },
        // "He gains hexproof and becomes colorless until end of turn"
        // (Miles Morales): one `Becomes` whose keywords are said first,
        // only before colors ([gains-and-becomes]).
        |p| {
            let what = objects(p)?;
            p.verb("gain")?;
            let k = keyword_list(p)?;
            p.word("and")?;
            match becomes(p, what)? {
                Effect::Becomes { what, pt: None, types, gains, keeps, dur }
                    if gains.is_empty() && !types.is_empty() && types.iter().all(|a| matches!(a, Adj::Color(_))) =>
                {
                    Some(Effect::Becomes { what, pt: None, types, gains: k, keeps, dur })
                }
                _ => None,
            }
        },
        |p| {
            let what = objects(p)?;
            p.verb("gain")?;
            // "Lands you control gain all basic land types until end of
            // turn" (Energybending): added to their types, as "are every
            // basic land type in addition to their other types" is
            // ([all-creature-types]).
            let types = alt!(p;
                |p| p.words("all creature types").map(|_| TypeSet::EveryCreatureType),
                |p| p.words("all basic land types").map(|_| TypeSet::EveryBasicLandType),
            )?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::AlsoIs { what, types, dur })
        },
        |p| {
            let (mana, uses) = spend_as_any_color(p)?;
            Some(Effect::SpendAsAnyColor { mana, uses, dur: Duration::Permanent })
        },
        |p| {
            p.words("spend mana as though it were mana of any type")?;
            spend_uses(p).map(|uses| Effect::SpendAsAnyType { uses, dur: Duration::Permanent })
        },
        // "Mana of any type can be spent to cast a spell this way" (Gonti,
        // Night Minister): "If you cast a spell this way, mana of any type
        // can be spent to cast it", which `permission_rules` folds into the
        // play permission before it ([spent-this-way]).
        |p| {
            p.words("mana of any type can be spent to cast")?;
            let spell = objects(p)?;
            p.words("this way")?;
            let it = Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: Filter::default() };
            Some(Effect::If {
                order: ClauseOrder::Leading,
                cond: Condition::ThisWay(Box::new(Event::Casts { who: Player::You, what: spell })),
                then: vec![Effect::SpendAsAnyType { uses: vec![SpendUse::Cast(it)], dur: Duration::Permanent }],
            })
        },
        // "and mana of any type can be spent to cast that spell": the same
        // permission (CR 609.4b), said in the passive.
        |p| {
            p.words("mana of any type can be spent")?;
            spend_uses(p).map(|uses| Effect::SpendAsAnyType { uses, dur: Duration::Permanent })
        },
        // "you may have that player lose 2 life": a verb you make another do.
        |p| {
            p.word("have")?;
            let who = player(p)?;
            let outer = p.implied.replace(who.clone());
            let e = p.attempt(effect);
            p.implied = outer;
            // The verb must be the named player's, not one with a subject of its own.
            e.filter(|e| subject_of(e) == Some(who))
        },
        |p| p.words("you become the monarch").map(|_| Effect::Designation { who: Player::You, what: PlayerDesignation::Monarch }),
        // "target opponent becomes the monarch" (Garland), "that player
        // becomes the monarch" (Starscream): another player takes it
        // (CR 726.1) ([becomes-the-monarch]).
        |p| {
            let who = player(p)?;
            if who == Player::You { return None; }
            p.words("becomes the monarch")?;
            Some(Effect::Designation { who, what: PlayerDesignation::Monarch })
        },
        // [day-night]
        |p| p.words("it becomes day").map(|_| Effect::ItBecomes(DayNight::Day)),
        |p| p.words("it becomes night").map(|_| Effect::ItBecomes(DayNight::Night)),
        |p| p.words("you take the initiative").map(|_| Effect::Designation { who: Player::You, what: PlayerDesignation::Initiative }),
        |p| p.words("the ring tempts you").map(|_| Effect::Designation { who: Player::You, what: PlayerDesignation::RingTempts }),
        |p| {
            // "Choose two target players. Each of them searches …" (Scheming
            // Symmetry) is the next sentence's subject, which `player` reads
            // ([choose-target-players-each]).
            let at = p.i;
            let subject = p
                .attempt(|p| {
                    p.word("choose")?;
                    super::amounts::number(p)?;
                    p.words("target players")?;
                    p.tok(&Tok::Period)?;
                    p.words("each of them")
                })
                .is_some();
            p.i = at;
            if subject {
                return None;
            }
            p.word("choose")?;
            let c = alt!(p;
                // "choose a color other than blue" (Thriving Isle), "a
                // creature type other than Wall" (Mistform Mutant), "a card
                // type other than creature or land" (Stenn): before the bare
                // choice takes its first words ([choice-except]).
                |p| {
                    let of = alt!(p;
                        |p| p.words("a color").map(|_| Choice::Color),
                        |p| p.words("a creature type").map(|_| Choice::CreatureType),
                        |p| p.words("a card type").map(|_| Choice::CardType),
                    )?;
                    p.words("other than")?;
                    let value = |p: &mut P| {
                        let w = p.peek_word()?.to_string();
                        let ok = match of {
                            Choice::Color => ["white", "blue", "black", "red", "green"].contains(&w.as_str()),
                            Choice::CreatureType => vocab().creature_types.contains(&w),
                            _ => vocab().card_types.contains(&w),
                        };
                        ok.then(|| p.bump())?;
                        Some(w)
                    };
                    let mut but = vec![value(p)?];
                    while let Some(w) = p.attempt(|p| { p.word("or")?; value(p) }) { but.push(w); }
                    Some(Choice::Except { of: Box::new(of), but })
                },
                // "choose two basic land types", "choose a land type and a
                // basic land type" (Vision Charm) ([nth-chosen-type]).
                |p| {
                    p.word("two")?;
                    let c = alt!(p;
                        |p| p.words("basic land types").map(|_| Choice::BasicLandType),
                        |p| p.words("land types").map(|_| Choice::LandType),
                        |p| p.words("creature types").map(|_| Choice::CreatureType),
                    )?;
                    Some(Choice::Two(Box::new(c.clone()), Box::new(c)))
                },
                |p| {
                    let one = |p: &mut P| alt!(p;
                        |p| p.words("a creature type").map(|_| Choice::CreatureType),
                        |p| p.words("a land type").map(|_| Choice::LandType),
                        |p| p.words("a basic land type").map(|_| Choice::BasicLandType),
                    );
                    let a = one(p)?;
                    p.word("and")?;
                    let b = one(p)?;
                    Some(Choice::Two(Box::new(a), Box::new(b)))
                },
                |p| p.words("a color").map(|_| Choice::Color),
                |p| { p.words("a counter on")?; objects(p).map(Choice::CounterOn) },
                |p| p.words("odd or even").map(|_| Choice::OddOrEven),
                |p| p.words("a creature type").map(|_| Choice::CreatureType),
                |p| p.words("a land type").map(|_| Choice::LandType),
                |p| p.words("a basic land type").map(|_| Choice::BasicLandType),
                |p| p.words("a nonbasic land type").map(|_| Choice::NonbasicLandType),
                |p| p.words("a planeswalker type").map(|_| Choice::PlaneswalkerType),
                |p| p.words("a card type").map(|_| Choice::CardType),
                // "Choose land or nonland." ([land-or-nonland]).
                |p| p.words("land or nonland").map(|_| Choice::LandOrNonland),
                |p| p.words("a permanent type").map(|_| Choice::PermanentType),
                |p| chosen_card_name(p).map(Choice::CardName),
                |p| p.words("a number").map(|_| Choice::Number),
                // "Choose 1, 2, or 3 at random." ([number-among]): the list
                // ends the clause, so "choose two abilities from among" is
                // not one.
                |p| {
                    let mut v = vec![number(p)?];
                    while let Some(n) = p.attempt(|p| { p.tok(&Tok::Comma)?; number(p) }) { v.push(n); }
                    p.attempt(|p| p.tok(&Tok::Comma));
                    p.word("or")?;
                    v.push(number(p)?);
                    let pick = at_random(p);
                    matches!(p.peek(), None | Some(Tok::Period)).then_some(Choice::NumberAmong(v, pick))
                },
                |p| { let n = number(p)?; p.one_of(&["abilities", "ability"])?; p.words("from among")?; let among = keyword_list(p)?; Some(Choice::KeywordsAmong { n, among }) },
                // "choose artifact, creature, enchantment, instant, or
                // sorcery", "Choose creature or land.": a card type, from
                // those listed ([card-type-among]). The list ends the
                // clause: "choose artifact or creature you control" is
                // objects.
                |p| {
                    let ty = |p: &mut P| { let w = p.peek_word().filter(|w| vocab().card_types.contains(*w))?.to_string(); p.bump(); Some(w) };
                    let mut v = vec![ty(p)?];
                    while let Some(t) = p.attempt(|p| { p.one_of(&[", or", ",", "or"])?; ty(p) }) { v.push(t); }
                    let ends = matches!(p.peek(), None | Some(Tok::Period | Tok::Comma));
                    (v.len() > 1 && ends).then_some(Choice::CardTypeAmong(v))
                },
                // "choose target opponent" targets; "choose an opponent" does not.
                // "choose an opponent at random" (Vial Smasher): chance
                // picks ([at-random]).
                |p| { p.words("an opponent")?; Some(Choice::Opponent(at_random(p))) },
                |p| p.words("target opponent").map(|_| Choice::TargetOpponent),
                |p| { p.words("a player")?; Some(Choice::Player(at_random(p))) },
                |p| p.words("target player").map(|_| Choice::TargetPlayer),
                // "choose target artifact a player controls and target
                // artifact card in that player's graveyard" ([choose-targets]).
                |p| {
                    let target = |o: &Objects| matches!(o.quant, Quant::Target { .. });
                    let first = objects(p).filter(target)?;
                    p.word("and")?;
                    let second = objects(p).filter(target)?;
                    Some(Choice::Targets(vec![first, second]))
                },
                |p| objects(p).map(Choice::Objects),
            )?;
            Some(Effect::Choose(c))
        },
        |p| {
            p.words("you get")?;
            let mut n = 0;
            while sym(p, "E").is_some() { n += 1; }
            (n > 0).then_some(Effect::GetEnergy(Amount::N(n)))
        },
        // "Each opponent loses half their life, rounded up", "Target
        // opponent mills half their library, rounded down": half of a
        // count, rounded as said (CR 107.1a).
        |p| {
            let who = subject_player(p);
            p.verb("lose")?;
            p.word("half")?;
            let w = whose(p)?;
            p.word("life")?;
            let round_up = rounded(p)?;
            Some(Effect::LoseLife { who, n: Amount::Half { of: Box::new(Amount::LifeTotal(w)), round_up } })
        },
        // "each player loses a third of their life, rounded up".
        |p| {
            let who = subject_player(p);
            p.verb("lose")?;
            p.words("a third of")?;
            let w = whose(p)?;
            p.word("life")?;
            let round_up = rounded(p)?;
            Some(Effect::LoseLife { who, n: Amount::Third { of: Box::new(Amount::LifeTotal(w)), round_up } })
        },
        |p| {
            let who = subject_player(p);
            p.verb("mill")?;
            p.word("half")?;
            let w = whose(p)?;
            p.word("library")?;
            let round_up = rounded(p)?;
            let cards = Objects { quant: Quant::Plural, filter: Filter { kind: Some(Noun::Card), posts: vec![Post::In(Zone::Library(w))], ..Filter::default() } };
            Some(Effect::Mill { who, n: Amount::Half { of: Box::new(Amount::CountOf(Box::new(cards))), round_up } })
        },
        |p| {
            p.words("you get an emblem with")?;
            let mut v = vec![quoted(p)?];
            while let Some(a) = p.attempt(|p| { p.word("and")?; quoted(p) }) { v.push(a); }
            Some(Effect::Emblem { who: Player::You, abilities: v })
        },
        |p| { let what = objects(p)?; p.verb("enter")?; p.word("tapped")?; Some(Effect::EntersTapped(what)) },
        // "… into your hand and the rest on the bottom of your library": the
        // verb was said once for both.
        |p| {
            let what = objects(p)?;
            // A bare "on" here would start "on the battlefield" as a post.
            if p.peek_word() == Some("on") && !matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if w == "top" || w == "the") { return None; }
            let to = put_to(p)?;
            let order = p.attempt(order);
            Some(to.moving(what, None, order))
        },
        // moves
        |p| {
            p.word("return")?;
            let what = objects(p)?;
            let from = p.attempt(|p| { p.word("from")?; zone(p) });
            p.word("to")?;
            let to = destination(p)?;
            Some(entering_with(p, to.moving(what, from, None)))
        },
        // "Return to your hand target artifact card …": where first, then what.
        |p| {
            p.word("return")?;
            let from = p.attempt(|p| { p.word("from")?; zone(p) });
            p.word("to")?;
            let to = destination(p)?;
            let what = objects(p)?;
            Some(to.moving(what, from, None))
        },
        |p| { p.word("put")?; put_rest(p) },
        // counter
        |p| {
            p.word("counter")?;
            let what = objects(p)?;
            let unless = p.attempt(|p| {
                p.word("unless")?;
                let who = player(p)?;
                p.verb("pay")?;
                // "unless that player pays 4 life" (Parnesse, the Subtle
                // Brush): the life a ward of life is paid with ([counter-unless-life]).
                if let Some(n) = p.attempt(|p| { let n = amount(p)?; p.word("life")?; Some(n) }) {
                    return Some((who, vec![Cost::PayLife(n)]));
                }
                let c = costs(p)?;
                Some((who, per_costs(p, c)))
            });
            Some(Effect::Counter { what, unless })
        },
        // "switch target creature's power and toughness until end of turn",
        // "switch the power and toughness of each of up to two target
        // creatures until end of turn" ([switch-pt]).
        |p| {
            p.word("switch")?;
            let what = alt!(p;
                |p| { p.words("the power and toughness of")?; objects(p) },
                |p| { p.word("its")?; p.words("power and toughness")?; Some(antecedent()) },
                |p| { let o = objects(p)?; p.tok(&Tok::Possessive)?; p.words("power and toughness")?; Some(o) },
            )?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::SwitchPt { what, dur })
        },
        // "turn a face-down creature you control face up".
        |p| {
            p.word("turn")?;
            let what = objects(p)?;
            p.words("face up")?;
            Some(Effect::TurnFaceUp(what))
        },
        // tokens. "You create a token that's a copy of that creature"
        // (Supplant Form) says the creator a bare "create" leaves to you.
        |p| { p.attempt(|p| p.word("you")); p.word("create")?; create_copy(p) },
        // "create Primo, the Indivisible, a legendary 0/0 green and blue
        // Fractal creature token": the name first, then the one legendary
        // token it names ([legendary-token-name]).
        |p| {
            let who = subject_player(p);
            p.verb("create")?;
            let name = card_name(p, &["a", "an"])?;
            p.tok(&Tok::Comma)?;
            let (n, token, None) = token_named(p)? else { return None };
            (n == Amount::N(1) && token.types.first().is_some_and(|t| t == "legendary")).then_some(())?;
            Some(Effect::CreateNamed { who, n, token, name })
        },
        |p| {
            let who = subject_player(p);
            p.verb("create")?;
            let (n, token, name) = token_named(p)?;
            Some(Effect::CreateNamed { who, n, token, name: name? })
        },
        |p| {
            let who = subject_player(p);
            p.verb("create")?;
            let (n, made) = token(p)?;
            let first = Effect::Create { who: who.clone(), n, token: made };
            // "create a Food token or a Treasure token".
            let mut v = vec![first.clone()];
            while let Some((n, made)) = p.attempt(|p| { p.word("or")?; token(p) }) {
                v.push(Effect::Create { who: who.clone(), n, token: made });
            }
            Some(if v.len() == 1 { first } else { Effect::Or(v) })
        },
        // "put a number of +1/+1 counters on ~ equal to that creature's
        // power", the amount before or after the object.
        |p| { p.word("put")?; number_of_counters(p) },
        // "put another of those counters on it" after "choose a counter on
        // target permanent" (Clockspinning): one more of the chosen kind.
        |p| {
            p.word("put")?;
            p.one_of(&["another of those counters", "an additional counter of that kind", "another counter of that kind", "a counter of that kind"])?;
            p.word("on")?;
            let on = objects(p)?;
            Some(Effect::PutCounters { n: Amount::N(1), kind: CounterKind::Chosen, on })
        },
        // "give that permanent or player another counter of that kind"
        // (Animation Module, Powerful Broker): "give" says "put … on" of
        // an object that may be a player ([for-each-counter-kind]).
        // Only after the line has said the kind: "choose a counter" or
        // "for each kind of counter".
        |p| {
            let said = p.t[..p.i].windows(3).any(|w| {
                matches!(w, [Tok::Word(a), Tok::Word(b), Tok::Word(c)]
                    if (a == "kind" && b == "of" && c == "counter") || (a == "choose" && b == "a" && c == "counter"))
            });
            p.verb("give")?;
            let on = objects(p)?;
            p.words("another counter of that kind")?;
            said.then_some(Effect::PutCounters { n: Amount::N(1), kind: CounterKind::Chosen, on })
        },
        |p| {
            p.words("remove that counter from")?;
            let from = objects(p)?;
            Some(Effect::RemoveCounters { n: Amount::N(1), kind: CounterKind::Chosen, from })
        },
        // counters
        |p| {
            p.word("put")?;
            let (n, kind) = match p.attempt(counter_choice) {
                Some(k) => (Amount::N(1), k),
                None => (amount_a(p)?, counter_kind(p)?),
            };
            p.one_of(&["counters", "counter"])?;
            p.word("on")?;
            let on = objects(p)?;
            Some(Effect::PutCounters { n, kind, on })
        },
        |p| {
            p.word("remove")?;
            let n = amount_a(p)?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            p.word("from")?;
            let from = objects(p)?;
            Some(Effect::RemoveCounters { n, kind, from })
        },
        // life
        |p| {
            let who = subject_player(p);
            p.verb("gain")?;
            let n = alt!(p;
                // "gain half X life, rounded down".
                |p| {
                    p.word("half")?;
                    let of = amount(p)?;
                    p.word("life")?;
                    Some(Amount::Half { of: Box::new(of), round_up: rounded(p)? })
                },
                // "you gain that much life plus 1 instead": the number added
                // after the noun.
                |p| { p.words("that much life plus")?; let k = number(p)?; Some(Amount::Plus(Box::new(Amount::ThatMany), k)) },
                |p| { let n = amount(p)?; p.word("life")?; Some(n) },
                |p| { p.words("life equal to")?; measure(p) },
                // "that player gains no life instead" (Sulfuric Vortex).
                |p| p.words("no life").map(|_| Amount::N(0)),
            )?;
            Some(Effect::GainLife { who, n })
        },
        |p| {
            let who = subject_player(p);
            p.verb("lose")?;
            let n = alt!(p;
                |p| { let n = amount(p)?; p.word("life")?; Some(n) },
                |p| { p.words("life equal to")?; measure(p) },
            )?;
            Some(Effect::LoseLife { who, n })
        },
        // mana
        // "You add {B}{B} and draw a card": "you" said before the instruction.
        |p| { p.attempt(|p| p.word("you")); p.word("add")?; mana_add(p).map(Effect::AddMana) },
        // library
        |p| {
            let who = subject_player(p);
            p.verb("search")?;
            let whose = whose(p)?;
            // "Search target opponent's graveyard, hand, and library"
            // (Memoricide): the player is said once and targeted once, so
            // the zones after the first are that player's
            // ([target-opponent-choice]).
            let then = super::sentences::continued_player(whose.clone());
            // [search-zones]: "library and/or graveyard", "graveyard, hand,
            // and library" (Memoricide), "library, graveyard, and/or outside
            // the game" (Invasion of Arcavios): the first zone is the
            // player's said, the rest are that player's too.
            let (zones, any_zone) = alt!(p;
                |p| {
                    let mut zones = vec![searched_zone(p, &whose)?];
                    while let Some(z) = p.attempt(|p| { p.tok(&Tok::Comma)?; searched_zone(p, &then) }) { zones.push(z); }
                    // A list of three or more has its serial comma, as Oracle
                    // writes all but one ("graveyard, hand and/or library",
                    // Magnifying Glass's searcher, would render with one).
                    if zones.len() > 1 { p.tok(&Tok::Comma)?; }
                    let either = p.one_of(&["and/or", "and"])? == "and/or";
                    zones.push(searched_zone(p, &then)?);
                    Some((zones, either))
                },
                |p| p.word("library").map(|_| (vec![Zone::Library(whose.clone())], false)),
            )?;
            p.word("for")?;
            let mut what = objects(p)?;
            let mut either = false;
            // "for a white card, a blue card, …, and a green card" (Conflux):
            // each is found in the one search, as "A and B" is
            // ([search-list]). Only a whole list joined by ", and" counts, so
            // "for a creature card, reveal it" stays one object.
            let listed = p.attempt(|p| {
                let mut v = vec![];
                while let Some(o) = p.attempt(|p| {
                    p.tok(&Tok::Comma)?;
                    if matches!(p.peek_word(), Some("and" | "or" | "and/or")) { return None; }
                    objects(p)
                }) {
                    v.push(o);
                }
                if v.is_empty() { return None; }
                p.tok(&Tok::Comma)?;
                p.word("and")?;
                v.push(objects(p)?);
                Some(v)
            });
            let was_list = listed.is_some();
            let mut and = listed.unwrap_or_default();
            while let Some((j, more)) = p.attempt(|p| {
                if was_list { return None; }
                let j = p.one_of(&["and/or", "and"])?;
                Some((j, objects(p)?))
            }) {
                either |= j == "and/or";
                and.push(more);
            }
            // "a card named Alpine Watchdog and/or a card named Igneous Cur"
            // (Alpine Houndmaster): either card or both, so each is up to
            // one ([search-and-or]).
            if either {
                for x in std::iter::once(&mut what).chain(and.iter_mut()) {
                    if x.quant != Quant::One { return None; }
                    x.quant = Quant::UpTo(Amount::N(1));
                }
            }
            Some(Effect::Search { who, zones, either: any_zone, what, and })
        },
        |p| {
            let who = subject_player(p);
            p.verb("shuffle")?;
            let what = objects(p)?;
            p.word("into")?;
            p.one_of(&["their library", "its owner 's library", "your library", "their owners ' libraries"])?;
            let mut what = what;
            // "shuffle it into your library from your graveyard" (Yidaro): where
            // the card is, said after the library.
            if let Some(z) = p.attempt(|p| { p.word("from")?; zone(p) }) {
                if !what.filter.posts.is_empty() || !matches!(what.quant, Quant::SelfRef | Quant::Unresolved(Hint::Antecedent)) { return None; }
                what.filter.posts.push(Post::In(z));
            }
            // "that creature's owner shuffles it into their library" (Weeping
            // Angel): "it" is the object its subject was named by, the
            // nearest said ([owner-shuffles-it]).
            if let Player::OwnerOf(x) = &who {
                if what == antecedent() && x.quant == Quant::Unresolved(Hint::Antecedent) {
                    what = (**x).clone();
                }
            }
            Some(Effect::ShuffleInto { who, what })
        },
        |p| { let who = subject_player(p); p.verb("shuffle")?; p.attempt(|p| p.one_of(&["your library", "their library"])); Some(Effect::Shuffle(who)) },
        |p| { p.word("scry")?; amount(p).map(Effect::Scry) },
        // "Then you scry 2" (Overwhelmed Apprentice): the controller, as
        // the bare imperative says ([you-scry]).
        |p| { p.words("you scry")?; amount(p).map(Effect::Scry) },
        |p| { p.word("surveil")?; amount(p).map(Effect::Surveil) },
        |p| { p.words("you surveil")?; amount(p).map(Effect::Surveil) },
        |p| { let who = subject_player(p); p.verb("mill")?; let n = cards(p)?; Some(Effect::Mill { who, n }) },
        |p| { let who = subject_player(p); p.verb("mill")?; p.words("cards equal to")?; let n = measure(p)?; Some(Effect::Mill { who, n }) },
        |p| { let who = subject_player(p); p.verb("look at")?; let (n, whose) = top_of_library(p)?; Some(Effect::LookAtTop { who, whose, n }) },
        |p| { let who = subject_player(p); p.verb("look at")?; let whose = whose(p)?; p.word("hand")?; Some(Effect::LookAtHand { who, whose }) },
        |p| {
            p.verb("exchange")?;
            p.words("control of")?;
            let mut v = vec![objects(p)?];
            if let Some(b) = p.attempt(|p| { p.word("and")?; objects(p) }) { v.push(b); }
            Some(Effect::ExchangeControl(v))
        },
        |p| { let who = subject_player(p); p.verb("exchange")?; p.words("life totals with")?; let with = player(p)?; Some(Effect::ExchangeLifeTotals { who, with }) },
        // "Exchange your life total with this creature's toughness" (Tree of
        // Redemption).
        |p| {
            p.word("exchange")?;
            let who = whose(p)?;
            p.words("life total with")?;
            let what = objects(p)?;
            p.tok(&Tok::Possessive)?;
            let stat = stat(p)?;
            if stat == Stat::ManaValue { return None; }
            Some(Effect::ExchangeLifeWithStat { who, what, stat })
        },
        |p| {
            let who = subject_player(p);
            p.verb("look at")?;
            let what = objects(p)?;
            // "the creature cards in target opponent's hand" is every one
            // there, not a reference back, which `objects` would make it.
            let zoned = what.filter.posts.iter().any(|q| matches!(q, Post::In(_)));
            if what.quant == Quant::Unresolved(Hint::Antecedent) && zoned {
                return None;
            }
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::LookAt { who, what, dur })
        },
        |p| { let who = subject_player(p); p.verb("reveal")?; let (n, whose) = top_of_library(p)?; Some(Effect::RevealTop { who, whose, n }) },
        |p| { let who = subject_player(p); p.verb("reveal")?; let what = objects(p)?; Some(Effect::Reveal { who, what }) },
        // permanents
        |p| { p.word("tap")?; objects(p).map(Effect::Tap) },
        |p| { p.word("untap")?; objects(p).map(Effect::Untap) },
        |p| { p.words("tap or untap")?; objects(p).map(Effect::TapOrUntap) },
        |p| { let who = subject_player(p); p.verb("sacrifice")?; let what = objects(p)?; Some(Effect::Sacrifice { who, what }) },
        |p| { let a = objects(p)?; p.verb("fight")?; p.words("each other")?; Some(Effect::FightEachOther(a)) },
        |p| { let a = objects(p)?; p.verb("fight")?; let b = objects(p)?; Some(Effect::Fight { a, b }) },
        |p| { p.words("gain control of")?; let what = objects(p)?; let dur = p.attempt(duration).unwrap_or(Duration::Permanent); Some(Effect::GainControl { what, dur }) },
        // "convert ~" (Goldbug): the same action as transform, under the
        // same rules (CR 701.28a, [convert-is-transform]).
        |p| { p.one_of(&["transform", "convert"])?; objects(p).map(Effect::Transform) },
        |p| { p.word("regenerate")?; objects(p).map(Effect::Regenerate) },
        |p| {
            p.word("attach")?;
            let what = objects(p)?;
            p.word("to")?;
            // "attach this Aura to that player" (Archnemesis), "attach it
            // to a player" (Curse of Leeches): a player, which an Aura with
            // enchant player can be attached to (CR 303.4b). Only a player
            // that ends the clause, not one that starts an object phrase.
            let player = p.attempt(|p| {
                let pl = super::objects::player_simple(p)?;
                matches!(p.peek(), Some(Tok::Period) | None).then_some(pl)
            });
            let to = match player {
                Some(pl) => Recipient::Player(pl),
                None => Recipient::Objects(objects(p)?),
            };
            Some(Effect::Attach { what, to })
        },
        |p| {
            p.word("copy")?;
            let what = objects(p)?;
            // "copy it, except the copy isn't legendary" ([spell-copy-except]).
            let except = p.attempt(exceptions).unwrap_or_default();
            // "except it isn't legendary if the spell is legendary" (Double
            // Major): the condition is the exception's alone, never the
            // copy's; not read.
            if !except.is_empty() && p.peek_word() == Some("if") {
                return None;
            }
            let may_choose_new_targets = p.attempt(|p| {
                p.one_of(&["and may choose a new target for", "and may choose new targets for"])?;
                p.one_of(&["the copy", "that copy"])
            }).is_some();
            Some(Effect::Copy { what, may_choose_new_targets, except })
        },
        // "choose new targets for the copy", "You may choose a new target
        // for it" (Lightning Storm): as many as the spell has, which the
        // number of the noun only agrees with (`syn::new_targets`).
        |p| { p.word("choose")?; p.one_of(&["new targets for", "a new target for"])?; objects(p).map(Effect::ChooseNewTargets) },
        |p| {
            p.word("play")?;
            let n = amount_a(p)?;
            p.word("additional")?;
            p.one_of(&["lands", "land"])?;
            let dur = duration(p)?;
            Some(Effect::ExtraLandPlays { n, dur })
        },
        |p| {
            p.word("cast")?;
            let what = objects(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            p.words("as though they had flash")?;
            Some(Effect::CastAsThoughFlash { what, dur })
        },
        // "The next creature spell you cast this turn can be cast as though
        // it had flash" (Quicken): you may cast that spell so
        // ([next-spell-flash]).
        |p| {
            if p.peek_word() != Some("the") {
                return None;
            }
            let what = objects(p)?;
            if what.quant != Quant::Next {
                return None;
            }
            // "… can be cast without paying its mana cost" (World War
            // Hulk): the same permission, to cast it for free.
            let then = alt!(p;
                |p| p.words("can be cast as though it had flash").map(|_| Effect::CastAsThoughFlash { what: what.clone(), dur: Duration::Permanent }),
                |p| p.words("can be cast without paying its mana cost").map(|_| Effect::Cast { verb: CastVerb::Cast, what: what.clone(), payment: Payment::Free, dur: Duration::Permanent }),
            )?;
            Some(Effect::May { who: Player::You, then: vec![then] })
        },
        // "you may cast it by paying {1} rather than paying its mana cost".
        |p| {
            p.word("cast")?;
            let what = objects(p)?;
            if what.quant == Quant::SelfRef { return None; }
            let (cost, rather) = paying(p)?;
            Some(Effect::CastPaying { what, cost, rather })
        },
        |p| {
            let verb = alt!(p;
                |p| p.word("play").map(|_| CastVerb::Play),
                |p| p.word("cast").map(|_| CastVerb::Cast),
            )?;
            let mut what = objects(p)?;
            // "you may cast it from your graveyard" (Oskar): the zone it is
            // cast from, as "cast spells from your graveyard" says it
            // ([cast-it-from]).
            if matches!(what.quant, Quant::Unresolved(_)) && what.filter.posts.is_empty() {
                if let Some(z) = p.attempt(|p| { p.word("from")?; zone(p) }) {
                    what.filter.posts.push(Post::CastFrom(z));
                }
            }
            let verb = match verb {
                CastVerb::Cast if p.attempt(|p| p.words("as an adventure")).is_some() => CastVerb::CastAsAdventure,
                v => v,
            };
            let free = |p: &mut P| p.one_of(&["without paying its mana cost", "without paying their mana costs"]).map(|_| Payment::Free);
            let payment = p.attempt(free);
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            // "You may cast this card from your graveyard" is the card's own
            // rule about being cast, a static ability, never its effect; "You
            // may cast this card for as long as it remains exiled" after an
            // ability exiled it is that ability's permission.
            if what.quant == Quant::SelfRef && !matches!(dur, Duration::ForAsLongAs(_)) { return None; }
            // "play it this turn without paying its mana cost".
            let payment = payment.or_else(|| p.attempt(free)).unwrap_or(Payment::ManaCost);
            Some(Effect::Cast { verb, what, payment, dur })
        },
        |p| {
            // "they gain indestructible" is said of creatures as often as of
            // players, so a player gaining a keyword is named outright.
            if p.peek_word() == Some("they") { return None; }
            let who = player(p)?;
            p.verb("gain")?;
            let keywords = keyword_list(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::PlayerGains { who, keywords, dur })
        },
        |p| {
            let who = player(p)?;
            let rule = player_rule(p)?;
            // "Until your next turn, target player can't cast noncreature
            // spells" (Hope of Ghirapur): the duration said first.
            let dur = match p.attempt(duration) {
                Some(d) => d,
                None if p.during => Duration::Permanent,
                None => return None,
            };
            Some(Effect::PlayerRestrict { who, rule, dur })
        },
        |p| {
            let who = whose(p)?;
            p.words("life total can't change")?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::PlayerRestrict { who, rule: PlayerRule::LifeTotalCantChange, dur })
        },
        |p| { let what = objects(p)?; p.verb("phase out")?; Some(Effect::PhaseOut(what)) },
        // Replacement effects' own verbs: "it creates twice that many of those tokens".
        |p| {
            let by = actor(p)?;
            p.verb("create")?;
            let n = amount(p)?;
            p.word("of")?;
            let those = objects(p)?;
            Some(Effect::CreateThose { by, n, those })
        },
        |p| {
            let by = actor(p)?;
            p.verb("put")?;
            let n = amount(p)?;
            p.word("of")?;
            let mut those = objects(p)?;
            // "those counters on that permanent": the object's own "on" got
            // there first, and it is where they go.
            let on = match those.filter.posts.last() {
                Some(Post::On(o)) => { let o = (**o).clone(); those.filter.posts.pop(); o }
                _ => { p.word("on")?; objects(p)? }
            };
            Some(Effect::PutThose { by, n, those, on })
        },
        // "put twice that many of each of those kinds of counters on that
        // permanent or player instead", said as an imperative.
        |p| {
            let who = subject_player(p);
            p.verb("put")?;
            let n = amount(p)?;
            p.word("of")?;
            let those = pronoun(p)?;
            if those.quant != Quant::Unresolved(Hint::Antecedent) || !matches!(those.filter.kind, Some(Noun::Counter(_))) { return None; }
            p.word("on")?;
            let on = objects(p)?;
            Some(Effect::PutThose { by: Actor::Player(who), n, those, on })
        },
        // "twice that many of those tokens are created instead".
        |p| {
            let n = amount(p)?;
            p.word("of")?;
            let those = objects(p)?;
            p.words("are created")?;
            Some(Effect::CreateThose { by: Actor::Passive, n, those })
        },
        // "that many 4/4 white Angel creature tokens with flying and
        // vigilance are created instead" (Divine Visitation): the replaced
        // tokens, each created as this one ([tokens-created-as]). Only
        // "that many", the number the event would create.
        |p| {
            let (n, token) = token(p)?;
            (n == Amount::ThatMany).then_some(())?;
            p.words("are created")?;
            Some(Effect::CreateThoseAs { by: Actor::Passive, n, token })
        },
        // Winding Constrictor's "that many plus one of each of those kinds
        // of counters are put on that permanent instead": the replaced
        // event said in the passive, as its "would be put on" was.
        |p| {
            let n = amount(p)?;
            p.word("of")?;
            let those = objects(p)?;
            if those.quant != Quant::Unresolved(Hint::Antecedent) || !matches!(those.filter.kind, Some(Noun::Counter(_))) { return None; }
            p.words("are put on")?;
            let on = objects(p)?;
            Some(Effect::PutThose { by: Actor::Passive, n, those, on })
        },
        // "that many plus one +1/+1 counters are put on it", "that many
        // -1/-1 counters minus one are put on it".
        |p| {
            let n = amount(p)?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            let n = match p.attempt(|p| { p.word("minus")?; number(p) }) {
                Some(k) => Amount::Minus(Box::new(n), Box::new(Amount::N(k))),
                None => n,
            };
            p.one_of(&["are put on", "is put on"])?;
            let on = objects(p)?;
            Some(Effect::CountersArePut { n, kind, on })
        },
        // A verb that takes no player, with one doing it.
        |p| {
            let by = match p.attempt(player) {
                Some(by) => by,
                // "that player reveals …, then puts it into their hand".
                None if matches!(p.peek_word(), Some("puts" | "adds" | "exiles" | "returns")) => p.implied.clone()?,
                None => return None,
            };
            if by == Player::You { return None; }
            let owner = matches!(by, Player::OwnerOf(_));
            let e = alt!(p;
                // "The owner of target nonland permanent puts it into their
                // library second from the top or on the bottom" (Temporal
                // Cleansing): one place or the other, as the owner picks
                // ([nth-from-top-or-bottom]).
                |p| {
                    if !owner { return None; }
                    p.verb("put")?;
                    let what = objects(p)?;
                    p.words("into their library")?;
                    let n = ordinal(p)?;
                    p.words("from the top or on the bottom")?;
                    let to = |zone| Effect::Move { what: what.clone(), from: None, to: zone, tapped: false, transformed: false, under: None, order: None };
                    Some(Effect::Or(vec![to(Zone::OwnersLibraryNthFromTop(n)), to(Zone::OwnersLibraryBottom)]))
                },
                |p| { p.verb("put")?; put_rest(p) },
                // "target opponent creates a token that's a copy of it"
                // (Wedding Ring): that player creates it, so owns and
                // controls it (CR 111.2) ([player-creates-copy]).
                |p| { p.verb("create")?; create_copy(p) },
                // "votes for death or taxes" (CR 701.38).
                |p| {
                    p.verb("vote")?;
                    p.word("for")?;
                    let a = super::conditions::vote_option(p, "or")?;
                    p.word("or")?;
                    let b = super::conditions::vote_option(p, ".")?;
                    if !matches!(p.peek(), Some(Tok::Period)) { return None; }
                    Some(Effect::Vote(vec![a, b]))
                },
                // "that player … returns the artifact card to the battlefield"
                // (Goblin Welder).
                |p| {
                    p.verb("return")?;
                    let what = objects(p)?;
                    // Traveling Plague's "this Aura from its owner's graveyard":
                    // "its" is the Aura, which the reference rule can't tell.
                    if what.filter.posts.iter().any(|q| matches!(q, Post::In(Zone::Graveyard(Player::OwnerOf(_))))) { return None; }
                    let from = p.attempt(|p| { p.word("from")?; zone(p) });
                    p.word("to")?;
                    let to = destination(p)?;
                    Some(to.moving(what, from, None))
                },
                // "each player returns to the battlefield all cards they own
                // exiled with it" (Parallax Tide): where first, then what.
                |p| {
                    p.verb("return")?;
                    p.word("to")?;
                    let to = destination(p)?;
                    let what = objects(p)?;
                    Some(to.moving(what, None, None))
                },
                // "that player untaps a land they control" (Hokori, Dust
                // Drinker), "Target player untaps all basic lands they
                // control" (Early Harvest): the player taps or untaps, as
                // they would sacrifice ([player-taps]).
                |p| { p.verb("untap")?; objects(p).map(Effect::Untap) },
                |p| { p.verb("tap")?; objects(p).map(Effect::Tap) },
                // "puts a number of +1/+1 counters on it equal to …" (Oversimplify).
                |p| { p.verb("put")?; number_of_counters(p) },
                |p| {
                    p.verb("put")?;
                    let n = amount_a(p)?;
                    let kind = counter_kind(p)?;
                    p.one_of(&["counters", "counter"])?;
                    p.word("on")?;
                    let on = objects(p)?;
                    Some(Effect::PutCounters { n, kind, on })
                },
                // "chooses an artifact, a creature, an enchantment, and a
                // planeswalker from among the nonland permanents they control".
                |p| {
                    p.verb("choose")?;
                    let one = |p: &mut P| { p.one_of(&["a", "an"])?; filter(p) };
                    let mut picks = vec![one(p)?];
                    while let Some(f) = p.attempt(|p| { p.one_of(&[", and", ","])?; one(p) }) { picks.push(f); }
                    // The last pick's own post read the "from among" said
                    // once for all of them.
                    let among = match picks.last_mut()?.posts.pop()? {
                        // "from among them" names no pool of its own.
                        p if p.is_pool() => return None,
                        Post::FromAmong(o) => *o,
                        _ => return None,
                    };
                    if picks.len() < 2 || picks.iter().any(|f| !f.posts.is_empty()) { return None; }
                    Some(Effect::Choose(Choice::OneOfEach { picks, among }))
                },
                // "Each player chooses a number of lands they control equal
                // to …" (Balance).
                |p| {
                    p.verb("choose")?;
                    p.words("a number of")?;
                    let filter = filter(p)?;
                    p.words("equal to")?;
                    let n = measure(p)?;
                    Some(Effect::Choose(Choice::Objects(Objects { quant: Quant::N(n), filter })))
                },
                // "each player chooses a creature type", "that player chooses a
                // color", "target player chooses a card name".
                |p| {
                    p.verb("choose")?;
                    let c = alt!(p;
                        |p| p.words("a color").map(|_| Choice::Color),
                        |p| p.words("a creature type").map(|_| Choice::CreatureType),
                        |p| p.words("a card type").map(|_| Choice::CardType),
                        |p| chosen_card_name(p).map(Choice::CardName),
                        |p| p.words("a number").map(|_| Choice::Number),
                    )?;
                    Some(Effect::Choose(c))
                },
                // "each opponent chooses money, friends, or secrets" (Master of
                // Ceremonies): one of these words, which have no rules
                // meaning, as a vote's (CR 701.38b).
                |p| {
                    p.verb("choose")?;
                    let mut v = vec![];
                    // Look before reading, so a line that is no list keeps its
                    // break point.
                    if !matches!(p.t.get(p.i + 1), Some(Tok::Comma)) { return None; }
                    loop {
                        let w = p.peek_word()?.to_string();
                        if ["a", "an", "the", "one", "two", "up", "any", "target"].contains(&w.as_str()) { return None; }
                        p.bump();
                        v.push(w);
                        if matches!(p.peek(), Some(Tok::Period)) { break; }
                        p.tok(&Tok::Comma)?;
                        if p.attempt(|p| p.word("or")).is_some() {
                            let w = p.peek_word()?.to_string();
                            p.bump();
                            v.push(w);
                            break;
                        }
                    }
                    (v.len() > 2 && matches!(p.peek(), Some(Tok::Period))).then_some(Effect::Choose(Choice::Words(v)))
                },
                |p| { p.verb("choose")?; objects(p).map(|o| Effect::Choose(Choice::Objects(o))) },
                |p| { p.verb("add")?; mana_add(p).map(Effect::AddMana) },
                |p| { p.verb("scry")?; amount(p).map(Effect::Scry) },
                |p| { p.verb("surveil")?; amount(p).map(Effect::Surveil) },
                // "Its controller investigates": a keyword action the
                // player performs (CR 701), with no object of its own.
                |p| {
                    let w = p.peek_word()?;
                    let name = w.strip_suffix("es").filter(|b| vocab().keyword_actions.contains(*b))
                        .or_else(|| w.strip_suffix('s').filter(|b| vocab().keyword_actions.contains(*b)))?
                        .to_string();
                    p.bump();
                    // "Its controller manifests dread" (Unwanted Remake): an
                    // action of two words.
                    let mut name = name;
                    if let Some(Tok::Word(next)) = p.peek() {
                        let two = format!("{name} {next}");
                        if vocab().keyword_actions.contains(&two) {
                            p.bump();
                            name = two;
                        }
                    }
                    let n = p.attempt(amount);
                    p.end_of_clause().then_some(Effect::Action { by: None, name, n })
                },
                // "Each player exiles the top card of their library face down".
                |p| { p.verb("exile")?; let what = objects(p)?; p.words("face down")?; Some(Effect::ExileFaceDown(what)) },
                |p| { p.verb("exile")?; objects(p).map(Effect::Exile) },
                // "Each player turns face up all cards they own exiled with
                // this artifact" (Pyxis of Pandemonium).
                |p| { p.verb("turn")?; p.words("face up")?; objects(p).map(Effect::TurnFaceUp) },
                |p| {
                    p.verb("gain")?;
                    p.words("control of")?;
                    let what = objects(p)?;
                    let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
                    Some(Effect::GainControl { what, dur })
                },
            )?;
            Some(Effect::Performed { by, effect: Box::new(e) })
        },
        // "Take an extra turn after this one", "Target player takes two
        // extra turns after this one" (Time Stretch).
        |p| {
            let who = subject_player(p);
            p.verb("take")?;
            let n = amount_a(p)?;
            p.word("extra")?;
            p.one_of(&["turns", "turn"])?;
            p.words("after this one")?;
            Some(Effect::ExtraTurn { who, n, after: TurnRef::ThisOne })
        },
        // "The next spell you cast this turn has improvise": said of a spell
        // not yet cast, so "has" and not "gains", and no duration.
        |p| {
            let what = objects(p)?;
            if what.quant != Quant::Next { return None; }
            p.verb("have")?;
            let gains = keyword_list(p)?;
            Some(Effect::Modify { what, pt: None, gains, dur: Duration::Permanent })
        },
        // modify
        |p| {
            let what = objects(p)?;
            // "permanents you control also gain indestructible": "also" adds
            // to what came before, as a later effect does anyway.
            p.attempt(|p| p.word("also"));
            // "One or two target creatures each get +2/+2": "each" restates
            // what a bonus to them gives each.
            p.attempt(|p| p.word("each"));
            let (pt, gains) = alt!(p;
                |p| {
                    p.verb("get")?;
                    // "get an additional -2/-2": on top of the earlier bonus,
                    // as a later one is anyway.
                    p.attempt(|p| p.words("an additional"));
                    let pt = pt_signed(p)?;
                    let gains = p.attempt(|p| { p.word("and")?; p.verb("gain")?; keyword_list(p) }).unwrap_or_default();
                    Some((Some(pt), gains))
                },
                // "gain trample and get +X/+X".
                |p| {
                    p.verb("gain")?;
                    let gains = keyword_list(p)?;
                    p.word("and")?;
                    p.verb("get")?;
                    Some((Some(pt_signed(p)?), gains))
                },
                |p| { p.verb("gain")?; Some((None, keyword_list(p)?)) },
            )?;
            // "That token gains haste.": a keyword with no duration stays. A
            // bonus with none needs "Until end of turn, …" before it, or
            // "+2/+0 and … +0/+2 until end of turn" would give the first forever.
            let dur = match p.attempt(duration) {
                Some(d) => d,
                None if pt.is_none() || p.during => Duration::Permanent,
                None => return None,
            };
            Some(Effect::Modify { what, pt, gains, dur })
        },
        // "This creature gets +1/-1 or -1/+1 until end of turn" (Wall of
        // Kelp's kin): one of the two bonuses, picked as it resolves
        // ([pt-or-pt]).
        |p| {
            let what = objects(p)?;
            p.verb("get")?;
            let x = pt_signed(p)?;
            p.word("or")?;
            let y = pt_signed(p)?;
            let dur = duration(p)?;
            // A target is chosen once (CR 601.2c), and two `Modify`s would
            // each choose one: refused until a reference here binds right.
            if matches!(what.quant, Quant::Target { .. }) {
                return None;
            }
            let one = |pt| Effect::Modify { what: what.clone(), pt: Some(pt), gains: vec![], dur: dur.clone() };
            Some(Effect::Or(vec![one(x), one(y)]))
        },
        |p| {
            let what = objects(p)?;
            p.verb("gain")?;
            let ability = quoted(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::GrantAbility { what, ability: Box::new(ability), dur })
        },
        // "All creatures able to block target creature this turn do so"
        // ([all-able-block]).
        |p| {
            let (what, rule, this_turn) = all_able_block(p)?;
            this_turn.then_some(Effect::Restrict { what, rule, dur: Duration::ThisTurn })
        },
        // "can attack this turn as though it didn't have defender": the
        // duration inside.
        |p| {
            let what = objects(p)?;
            p.words("can attack this turn as though")?;
            p.one_of(&["it", "they"])?;
            p.words("didn't have defender")?;
            Some(Effect::Restrict { what, rule: Restriction::AttacksDespiteDefender, dur: Duration::ThisTurn })
        },
        // "Target creature must be blocked this turn if able" (Irresistible
        // Prey): the duration inside, as after "and" ([must-be-blocked-this-turn]).
        |p| {
            let what = objects(p)?;
            p.one_of(&["must be blocked this turn if able", "must be blocked each combat this turn if able"])?;
            Some(Effect::Restrict { what, rule: Restriction::MustBeBlocked, dur: Duration::ThisTurn })
        },
        // "Its activated abilities can't be activated this turn" (Deadlock
        // Trap), "That permanent's activated abilities can't be activated
        // this turn" (Interdict): the rule for a while
        // ([possessive-activated-abilities]). "those permanents can't
        // attack or block and their activated abilities can't be
        // activated" (Mythos of Vadrok): "their" for a plural.
        |p| {
            let what = alt!(p;
                |p| p.one_of(&["its", "their"]).map(|_| antecedent()),
                |p| { let o = objects(p)?; p.tok(&Tok::Possessive)?; Some(o) },
            )?;
            p.words("activated abilities can't be activated")?;
            let rule = match p.attempt(|p| p.words("unless they're mana abilities")) {
                Some(_) => Restriction::NoNonManaActivatedAbilities,
                None => Restriction::NoActivatedAbilities,
            };
            // None said (Xathrid Gorgon): for as long as the object stays,
            // as `restriction_lasting` reads it.
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::Restrict { what, rule, dur })
        },
        |p| {
            let what = objects(p)?;
            let (rule, dur) = restriction_lasting(p)?;
            Some(Effect::Restrict { what, rule, dur })
        },
        // keyword actions: "proliferate", "investigate", "~ explores", "amass Zombies 2"
        // "manifest dread", "empower Jace 5": an action of two words.
        |p| {
            let w = p.peek_word()?;
            let next = match p.t.get(p.i + 1) { Some(Tok::Word(n)) => n, _ => return None };
            let name = format!("{w} {next}");
            if !vocab().keyword_actions.contains(&name) { return None; }
            p.bump();
            p.bump();
            if let Some(n) = p.attempt(amount) {
                return Some(Effect::Action { by: None, name, n: Some(n) });
            }
            p.end_of_clause().then_some(Effect::Action { by: None, name, n: None })
        },
        // "Proliferate X times": the action, that many times over. "You
        // investigate X times" (Wernog, Rider's Chaplain) is the same, the
        // controller's ([you-scry]).
        |p| {
            p.attempt(|p| p.word("you"));
            let name = p.peek_word()?.to_string();
            if !vocab().keyword_actions.contains(&name) { return None; }
            p.bump();
            let times = alt!(p;
                |p| p.word("twice").map(|_| Amount::N(2)),
                |p| { let t = amount(p)?; p.word("times")?; Some(t) },
            )?;
            Some(Effect::Repeat { times, then: vec![Effect::Action { by: None, name, n: None }] })
        },
        // "Whenever you investigate for the first time each turn,
        // investigate an additional time" (Erdwal Illuminator): the action
        // once more, said plainly ([an-additional-time]).
        |p| {
            let name = p.peek_word()?.to_string();
            if !vocab().keyword_actions.contains(&name) { return None; }
            p.bump();
            p.words("an additional time")?;
            Some(Effect::Action { by: None, name, n: None })
        },
        |p| {
            let by = p.attempt(objects);
            // "you recruit" (The Queen of Dale): the imperative's own
            // player said, as "you scry 2" is ([you-scry]).
            let you = by.is_none() && p.attempt(|p| p.word("you")).is_some();
            let w = p.peek_word()?;
            let base = w.strip_suffix("es").filter(|b| vocab().keyword_actions.contains(*b))
                .or_else(|| w.strip_suffix('s').filter(|b| vocab().keyword_actions.contains(*b)))
                .unwrap_or(w);
            // Scry and surveil have their own nodes, "you" said or not.
            if !vocab().keyword_actions.contains(base) || (you && (base != w || matches!(base, "scry" | "surveil"))) { return None; }
            // Tapping and untapping always act on something: a bare "Tap"
            // tapped nothing ([tap-and-act]).
            if matches!(base, "tap" | "untap") { return None; }
            let base = base.to_string();
            p.bump();
            if let Some(n) = p.attempt(amount) {
                return Some(Effect::Action { by, name: base, n: Some(n) });
            }
            p.end_of_clause().then_some(Effect::Action { by, name: base, n: None })
        },
        |p| p.words("venture into the dungeon").map(|_| Effect::Action { by: None, name: "venture into the dungeon".into(), n: None }),
        |p| {
            p.word("amass")?;
            let of = match type_word(p.peek_word()?)? { Adj::Subtype(s) => s, _ => return None };
            p.bump();
            let n = amount(p)?;
            Some(Effect::Amass { of, n })
        },
        // "Its controller manifests the top card of their library", "goad
        // target creature": a keyword action done by a player to objects.
        |p| {
            let who = subject_player(p);
            let name = keyword_action_verb(p)?;
            let what = objects(p)?;
            Some(Effect::ActionOn { who, name, what })
        },
    )
}

/// Templates no older rule reads any part of, tried only when those fail.
fn effect_more(p: &mut P) -> Option<Effect> {
    alt!(p;
        // "Target player reveals their hand": their own.
        |p| {
            let who = subject_player(p);
            p.verb("reveal")?;
            p.one_of(&["their hand", "your hand"])?;
            Some(Effect::RevealHand(who))
        },
        // "up to one other target creature loses all abilities".
        |p| {
            let what = objects(p)?;
            p.verb("lose")?;
            if p.peek_word() != Some("all") || p.t.get(p.i + 1) == Some(&Tok::Word("counters".into())) { return None; }
            let lost = lost(p)?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::Loses { what, lost, dur })
        },
        // "gains your choice of double strike or lifelink until end of turn".
        |p| {
            let what = objects(p)?;
            p.verb("gain")?;
            p.words("your choice of")?;
            let mut keywords = vec![keyword(p)?];
            while let Some(k) = p.attempt(|p| { p.one_of(&[", or", "or", ","])?; keyword(p) }) { keywords.push(k); }
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::GainsChoiceOf { what, keywords, dur })
        },
        // "you gain 1 life and get {E}": "you" said once for both.
        |p| {
            if subject_player(p) != Player::You { return None; }
            p.verb("get")?;
            let mut n = 0;
            while sym(p, "E").is_some() { n += 1; }
            (n > 0).then_some(Effect::GetEnergy(Amount::N(n)))
        },
        |p| { p.words("you get")?; let n = amount(p)?; sym(p, "E")?; Some(Effect::GetEnergy(n)) },
        // "you get an amount of {E} equal to the number of artifact
        // creatures you control" ([energy-equal-to]).
        |p| {
            p.words("you get an amount of")?;
            sym(p, "E")?;
            p.words("equal to")?;
            measure(p).map(Effect::GetEnergy)
        },
        |p| { p.words("repeat this process")?; (p.peek_word() != Some("until")).then_some(Effect::RepeatProcess) },
        |p| {
            p.words("after that turn ,")?;
            let who = player(p)?;
            p.verb("take")?;
            p.words("an extra turn")?;
            Some(Effect::ExtraTurn { who, n: Amount::N(1), after: TurnRef::That })
        },
        // "The flashback cost is equal to its mana cost."
        // "Its harmonize cost …" (Songcrafter Mage) is the same cost
        // ([keyword-cost-its]); "… plus exile three other cards from your
        // graveyard" (Confession Dial) adds to it.
        |p| {
            p.one_of(&["the", "its"])?;
            let keyword = keyword_name(p)?;
            p.words("cost is equal to its mana cost")?;
            let mut cost = vec![mana_cost_less(p, antecedent())];
            if p.attempt(|p| p.word("plus")).is_some() {
                cost.extend(costs(p)?);
            }
            Some(Effect::KeywordCostIs { keyword, cost })
        },
        // "Each opponent gets an emblem with …"; "you get an emblem" is
        // the rule above's.
        |p| {
            let who = player(p)?;
            if who == Player::You { return None; }
            p.verb("get")?;
            p.words("an emblem with")?;
            let mut v = vec![quoted(p)?];
            while let Some(a) = p.attempt(|p| { p.word("and")?; quoted(p) }) { v.push(a); }
            Some(Effect::Emblem { who, abilities: v })
        },
        |p| p.words("flip a coin").map(|_| Effect::FlipCoin),
        |p| { p.words("clash with")?; player(p).map(Effect::Clash) },
        |p| p.words("end the turn").map(|_| Effect::EndTheTurn),
        // "Each nontoken permanent with … is sacrificed by its controller"
        // (Golgothian Sylex): each player sacrifices those they control
        // (CR 701.21a) ([sacrificed-by-controller]).
        |p| {
            let mut what = objects(p)?;
            if what.quant != Quant::Each { return None; }
            p.words("is sacrificed by its controller")?;
            what.quant = Quant::All;
            what.filter.posts.push(Post::Controller(Player::That));
            Some(Effect::Sacrifice { who: Player::Each, what })
        },
        // "Restart the game, leaving in exile all non-Aura permanent cards
        // exiled with ~" ([restart-the-game]).
        |p| {
            p.words("restart the game")?;
            p.tok(&Tok::Comma)?;
            p.words("leaving in exile")?;
            let exempt = objects(p)?;
            Some(Effect::RestartGame { exempt })
        },
        // "instant and sorcery spells you cast cost {1} less to cast", for a
        // while. "This spell costs …" is the card's own static, which works
        // while it is cast.
        |p| {
            let what = objects(p)?;
            if what.quant == Quant::SelfRef { return None; }
            p.verb("cost")?;
            let by = mana(p)?;
            let less = p.one_of(&["less", "more"])? == "less";
            p.words("to cast")?;
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::CostChange { what, by, less, dur })
        },
        // "deals 2 damage divided as you choose among one or two targets".
        |p| {
            let source = p.attempt(objects);
            p.verb("deal")?;
            let n = amount(p)?;
            p.words("damage divided as you choose among")?;
            let among = objects(p)?;
            Some(Effect::DamageDivided { source, n, among })
        },
        // "Put a flying counter, a first strike counter, and a lifelink
        // counter on that creature": several kinds, one object.
        |p| {
            p.word("put")?;
            let one = |p: &mut P| {
                let n = amount_a(p)?;
                let kind = alt!(p; |p| keyword_name(p).map(CounterKind::Named), counter_kind)?;
                p.one_of(&["counters", "counter"])?;
                Some((n, kind))
            };
            let mut counters = vec![one(p)?];
            while let Some(c) = p.attempt(|p| { p.one_of(&[", and", "and", ","])?; one(p) }) { counters.push(c); }
            if counters.len() < 2 { return None; }
            p.word("on")?;
            let on = objects(p)?;
            Some(Effect::PutCountersEach { counters, on })
        },
        |p| { p.words("remove all counters from")?; objects(p).map(Effect::RemoveAllCounters) },
        // "Then if there are three or more ribbon counters on this creature,
        // remove those counters" (Prize Pig): every counter of the kind the
        // condition counted, on what it counted them on
        // ([remove-those-counters]).
        // "Then if it has three or more ritual counters on it, remove them"
        // (Heirloom Mirror), "… remove them all" (Strixhaven Stadium),
        // "… remove all of them [from it]" (Lightning Coils, Replicating
        // Ring, Sarulf).
        |p| {
            let said = alt!(p;
                |p| p.words("remove all of them from it").map(|_| 6),
                |p| p.words("remove all of them").map(|_| 4),
                |p| p.words("remove those counters").map(|_| 3),
                |p| p.words("remove them all").map(|_| 3),
                |p| p.words("remove them").map(|_| 2),
            )?;
            let (kind, from) = counted_counters(p, said)?;
            Some(Effect::RemoveAllCountersOf { kind, from })
        },
        // "then remove all fate counters from all permanents" (Oblivion Stone).
        |p| {
            p.words("remove all")?;
            let kind = counter_kind(p)?;
            p.words("counters from")?;
            let from = objects(p)?;
            Some(Effect::RemoveAllCountersOf { kind, from })
        },
        // "remove up to three counters from target creature", "remove a
        // counter from her": of any kinds.
        |p| {
            p.word("remove")?;
            let n = alt!(p;
                |p| p.words("any number of").map(|_| Amount::AnyAmount),
                |p| { p.words("up to")?; amount(p).map(|n| Amount::UpTo(Box::new(n))) },
                amount_a,
            )?;
            p.one_of(&["counters", "counter"])?;
            p.word("from")?;
            let from = objects(p)?;
            Some(Effect::RemoveAnyCounters { n, from })
        },
        // "put its counters on target creature you control": every counter
        // the object had, kind by kind.
        |p| {
            p.word("put")?;
            p.word("its")?;
            let kind = p.attempt(|p| {
                let k = counter_kind(p)?;
                (p.peek_word() == Some("counters")).then_some(k)
            });
            p.word("counters")?;
            p.word("on")?;
            let on = objects(p)?;
            let filter = Filter { kind: Some(Noun::Counter(kind)), posts: vec![Post::On(Box::new(antecedent()))], ..Filter::default() };
            Some(Effect::PutThoseCounters { those: Objects { quant: Quant::All, filter }, on })
        },
        |p| { let who = player(p)?; p.verb("lose")?; p.words("all counters")?; Some(Effect::LosesAllCounters(who)) },
        // "The next time a source of your choice would deal damage to you
        // this turn, prevent that damage."
        |p| {
            p.words("the next time")?;
            let event = alt!(p;
                // "The next time you would draw a card this turn, you gain 5
                // life instead" (Words of Worship) ([next-time-draw]).
                |p| { p.word("you")?; p.words("would draw a card")?; Some(Event::Draws(Player::You)) },
                // "The next time damage would be dealt to this creature
                // this turn" (Mirrorwood Treefolk): damage from any source
                // (CR 120.1), as a static's "If damage would be dealt to"
                // reads ([damage-would-be-dealt]).
                |p| {
                    p.words("damage would be dealt to")?;
                    let to = recipients(p)?;
                    Some(Event::DealsDamageTo { what: Objects { quant: Quant::One, filter: Filter { kind: Some(Noun::Source), ..Filter::default() } }, to })
                },
                |p| { let what = objects(p)?; p.word("would")?; would(p, &what) },
            )?;
            let dur = duration(p)?;
            p.tok(&Tok::Comma)?;
            let draw = matches!(event, Event::Draws(_));
            // A leading "instead" is left unread: what follows it there is
            // a longer replacement not yet read whole.
            if draw && p.peek_word() == Some("instead") {
                return None;
            }
            let then = clauses(p)?;
            // What replaces a draw says "instead"; a prevention never does.
            // "the next time that creature would deal combat damage this
            // turn, it deals double that damage instead" (Impulsive
            // Maneuvers): a damage replaced says it too
            // ([combat-damage-would]).
            if draw || matches!(then.first(), Some(Effect::ThatDamage { .. } | Effect::RedirectDamage(_))) {
                p.word("instead")?;
            }
            Some(Effect::NextTime { event: Box::new(event), dur, then })
        },
        |p| p.words("prevent that damage").map(|_| Effect::PreventThatDamage),
        // "The next time a source of your choice would deal damage to you
        // this turn, that damage is dealt to this creature instead" (Beacon
        // of Destiny): the damage the replaced event would deal goes to
        // another recipient (CR 614.1a), as a static's "all damage … is
        // dealt to … instead" does ([next-time-redirect]). Only right after
        // the "next time" event that names the damage: the clause comes
        // first in its sentence's replacement.
        |p| {
            let after_next_time = p.t[..p.i].windows(3).any(|w| {
                matches!(w, [Tok::Word(a), Tok::Word(b), Tok::Word(c)] if a == "the" && b == "next" && c == "time")
            }) && p.t.get(p.i.wrapping_sub(1)) == Some(&Tok::Comma);
            p.words("that damage is dealt to")?;
            let new = recipients(p)?;
            (after_next_time && p.peek_word() == Some("instead")).then_some(Effect::RedirectDamage(new))
        },
        // "that source deals that damage to you instead" (Jade Monolith),
        // "it deals that damage to target creature instead" (Soltari
        // Guerrillas): the same redirect said from the source's side. The
        // replaced damage keeps its source (CR 614.9), so the subject, a
        // reference back to the replaced event's source, adds nothing
        // ([source-deals-that-damage]). Only a back-reference, and only
        // before "instead".
        |p| {
            p.one_of(&["it", "that source", "that spell", "that creature"])?;
            p.verb("deal")?;
            p.words("that damage to")?;
            let new = recipients(p)?;
            (p.peek_word() == Some("instead")).then_some(Effect::RedirectDamage(new))
        },
        // [prevent-some-of-that-damage].
        |p| { p.word("prevent")?; let n = amount(p)?; p.words("of that damage")?; Some(Effect::PreventOfThatDamage(n)) },
        // "prevent half that damage, rounded up" (Gisela): half of the
        // damage the replacement watches, that many of it prevented
        // ([prevent-some-of-that-damage]).
        |p| {
            p.words("prevent half that damage")?;
            let round_up = super::amounts::rounded(p)?;
            Some(Effect::PreventOfThatDamage(Amount::Half { of: Box::new(Amount::ThatMany), round_up }))
        },
        // "prevent all but 1 of that damage" (Hyperion): that damage less
        // the number kept.
        |p| {
            p.words("prevent all but")?;
            let n = amount(p)?;
            p.words("of that damage")?;
            Some(Effect::PreventOfThatDamage(Amount::Minus(Box::new(Amount::ThatMany), Box::new(n))))
        },
        // "meld them into Hanweir, the Writhing Township": the name, to the
        // sentence's end.
        |p| {
            p.word("meld")?;
            let what = objects(p)?;
            p.word("into")?;
            // "meld them into ~, Gaea Incarnate": the melded card shares the
            // short name the lexer marked (Titania, Voice of Gaea).
            let into = if p.attempt(|p| p.tok(&Tok::SelfRef)).is_some() {
                p.tok(&Tok::Comma)?;
                MeldInto::ShortNameAnd(card_name(p, &[])?)
            } else {
                MeldInto::Named(card_name(p, &[])?)
            };
            Some(Effect::Meld { what, into, tapped_and_attacking: false })
        },
        // "it produces {C} instead of any other type and amount", "it
        // produces three times as much of that mana instead"
        // ([produces-instead]).
        |p| {
            let what = pronoun(p)?;
            p.verb("produce")?;
            let mana = alt!(p;
                |p| {
                    let n = alt!(p;
                        |p| p.word("twice").map(|_| 2),
                        |p| { let n = number(p)?; p.word("times")?; Some(n) },
                    )?;
                    p.words("as much of that mana instead")?;
                    Some(Produced::TimesAsMuch(n))
                },
                |p| { let m = super::mana::mana_add(p)?; p.words("instead of any other type and amount")?; Some(Produced::Exactly(m)) },
                |p| { let t = mana_type(p)?; p.words("instead of any other type")?; Some(Produced::AllOfType(t)) },
            )?;
            Some(Effect::ProducesInstead { what, mana })
        },
        // "Prevent all damage that black and/or red sources would deal to
        // creatures you control this turn": the prevention said actively.
        // "Prevent all damage target creature would deal this turn" (Chain
        // of Silence, Gideon of the Trials): the source alone, the relative
        // "that" left out ([prevent-source-active]).
        |p| {
            p.words("prevent all")?;
            let combat_only = p.attempt(|p| p.word("combat")).is_some();
            p.word("damage")?;
            p.attempt(|p| p.word("that"));
            let by = objects(p)?;
            p.words("would deal")?;
            let to = p.attempt(|p| {
                p.word("to")?;
                recipients(p)
            });
            let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
            Some(Effect::Prevent { combat_only, n: None, to, by: Some(by), dur, then: vec![] })
        },
    )
}

/// The name a legendary card's text calls it by: "Koma" for "Koma, Cosmos
/// Serpent" (CR 201.5c), as `lex::mark_self` finds it; the full name when
/// it has no comma.
fn short_name(name: &str) -> &str {
    name.split_once(',').map_or(name, |(short, _)| short)
}

/// A card's name, read to the first of `stops` or the sentence's end: the
/// lexer folds case, so the name's own words cannot say where it ends.
pub(super) fn card_name(p: &mut P, stops: &[&str]) -> Option<String> {
    let mut words: Vec<String> = Vec::new();
    loop {
        match p.peek() {
            // "a creature named Phyrexian Dragon Engine are attacking"
            // (Mishra, Claimed by Gix): the verb after the name. "are" alone
            // can be in one (You Are Already Dead).
            Some(Tok::Word(w))
                if w == "are"
                    && matches!(p.t.get(p.i + 1), Some(Tok::Word(a)) if a == "attacking") =>
            {
                break
            }
            Some(Tok::Word(w)) if !stops.contains(&w.as_str()) => {
                words.push(w.clone());
                p.bump();
            }
            // "a 3/3 blue Serpent creature token named Koma's Coil" (Koma,
            // Cosmos Serpent): a token's name is the string the ability
            // sets (CR 111.4), so the card's name the lexer marked is
            // written out as printed, its short name (CR 201.5c), and
            // reads as Ajani Resolute's literal "Ajani's Pridemate" does
            // ([token-named-after-self]). Only before a possessive: "named
            // ~" alone is a card named this, read by `Post::Named`.
            Some(Tok::SelfRef)
                if words.is_empty() && matches!(p.t.get(p.i + 1), Some(Tok::Possessive)) =>
            {
                words.push(short_name(p.name).to_lowercase());
                p.bump();
            }
            // "a card named Chandra, Flame's Catalyst", "named Nissa's
            // Chosen": a possessive inside the name, which a word must
            // follow (the lexer split "flame's" in two).
            Some(Tok::Possessive)
                if words.last().is_some_and(|w| w != ",")
                    && matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if !stops.contains(&w.as_str())) =>
            {
                words.last_mut().expect("a word").push_str("'s");
                p.bump();
            }
            // "named Cadet, where X is …": a comma before a stop word ends
            // the name as the word would.
            Some(Tok::Comma)
                if !stops.contains(&",")
                    && !words.is_empty()
                    && !matches!(p.t.get(p.i + 1), Some(Tok::Word(w)) if stops.contains(&w.as_str())) =>
            {
                words.push(",".into());
                p.bump();
            }
            _ => break,
        }
    }
    (!words.is_empty() && words.last().map(String::as_str) != Some(","))
        .then(|| words.join(" ").replace(" ,", ","))
}

/// "a number of +1/+1 counters on ~ equal to that creature's power", after
/// "put" or "puts": the amount before or after the object.
fn number_of_counters(p: &mut P) -> Option<Effect> {
    p.words("a number of")?;
    let kind = counter_kind(p)?;
    p.word("counters")?;
    let (n, on) = alt!(p;
        |p| { p.word("on")?; let on = objects(p)?; p.words("equal to")?; Some((measure(p)?, on)) },
        |p| { p.words("equal to")?; let n = measure(p)?; p.word("on")?; Some((n, objects(p)?)) },
    )?;
    Some(Effect::PutCounters { n, kind, on })
}

/// The name after "a creature named": to a comma, "with" or "and", unless
/// the name itself goes on past one. "a creature named Bruna, the Fading
/// Light, exile them" and "an artifact named The Mightstone and Weakstone,
/// exile them": a run of words after the stop that ends at a comma before an
/// effect's first word belongs to the name (the lexer folds case, so the
/// capitals that would say so are gone).
pub(super) fn named_card(p: &mut P) -> Option<String> {
    const STOPS: [&str; 4] = [",", "with", "and", "and/or"];
    const EFFECT_STARTS: [&str; 10] = [
        "exile",
        "you",
        "then",
        "put",
        "reveal",
        "create",
        "draw",
        "return",
        "sacrifice",
        "search",
    ];
    // "an artifact named …" is one card, so an "and" may be inside its name;
    // "creatures named Power Plant Worker and Tower Worker" are two.
    let one = p.i >= 3 && matches!(p.t.get(p.i - 3), Some(Tok::Word(w)) if w == "a" || w == "an");
    let mut name = card_name(p, &STOPS)?;
    loop {
        let start = p.i;
        let joint = match p.peek() {
            Some(Tok::Comma) => ",",
            Some(Tok::Word(w)) if w == "and" && one => "and",
            _ => break,
        };
        let mut run: Vec<String> = Vec::new();
        let mut j = start + 1;
        loop {
            match p.t.get(j) {
                Some(Tok::Word(w)) if !(w == "and" && joint == ",") => run.push(w.clone()),
                // "Chandra, Flame's Catalyst": a possessive between words.
                Some(Tok::Possessive)
                    if !run.is_empty() && matches!(p.t.get(j + 1), Some(Tok::Word(_))) =>
                {
                    run.last_mut().expect("a word").push_str("'s")
                }
                _ => break,
            }
            j += 1;
        }
        let ends = matches!(p.t.get(j), Some(Tok::Comma))
            && matches!(p.t.get(j + 1), Some(Tok::Word(w)) if EFFECT_STARTS.contains(&w.as_str()));
        let refused = ["a", "an", "named", "this", "that", "target"];
        if run.is_empty()
            || run.len() > 4
            || !ends
            || EFFECT_STARTS.contains(&run[0].as_str())
            || run.iter().any(|w| refused.contains(&w.as_str()))
        {
            break;
        }
        for _ in start..j {
            p.bump();
        }
        name = if joint == "," {
            format!("{name}, {}", run.join(" "))
        } else {
            format!("{name} and {}", run.join(" "))
        };
    }
    Some(name)
}

fn dig_verb(p: &mut P) -> Option<DigVerb> {
    alt!(p;
        |p| p.verb("exile").map(|_| DigVerb::Exile),
        |p| p.verb("reveal").map(|_| DigVerb::Reveal),
    )
}

/// "hand", "graveyard" after a possessive said once for both.
fn zone_word(p: &mut P, w: &Player) -> Option<Zone> {
    alt!(p;
        |p| p.word("hand").map(|_| Zone::Hand(w.clone())),
        |p| p.word("graveyard").map(|_| Zone::Graveyard(w.clone())),
    )
}

/// "after this main phase", "after this phase": `None` when any phase.
fn this_phase(p: &mut P) -> Option<Option<PhaseKind>> {
    p.words("after this")?;
    let kind = p.attempt(phase_kind);
    p.word("phase")?;
    Some(kind)
}

fn phase_kind(p: &mut P) -> Option<PhaseKind> {
    alt!(p;
        |p| p.word("combat").map(|_| PhaseKind::Combat),
        |p| p.word("main").map(|_| PhaseKind::Main),
        |p| p.word("beginning").map(|_| PhaseKind::Beginning),
    )
}

/// "you get an additional upkeep step after this step", "you get that
/// many additional upkeep steps after this phase", "there is an
/// additional end step after this step".
fn added_steps(p: &mut P) -> Option<Effect> {
    let who = p.attempt(|p| {
        let w = player(p)?;
        p.verb("get")?;
        Some(w)
    });
    if who.is_none() {
        p.one_of(&["there is", "there's", "there are"])?;
    }
    let n = amount_a(p)?;
    p.word("additional")?;
    let step = alt!(p;
        |p| p.word("upkeep").map(|_| AddedStep::Upkeep),
        |p| p.word("end").map(|_| AddedStep::End),
    )?;
    p.one_of(&["steps", "step"])?;
    p.words("after this")?;
    let after = alt!(p;
        |p| p.word("step").map(|_| AfterPart::ThisStep),
        |p| p.word("phase").map(|_| AfterPart::ThisPhase),
    )?;
    Some(Effect::AdditionalSteps {
        who,
        n,
        step,
        after,
    })
}

/// "an additional combat phase followed by an additional main phase".
fn extra_phases(p: &mut P) -> Option<Vec<PhaseKind>> {
    // "two additional combat phases" (Full Throttle): that many of one
    // kind, in a row.
    if let Some(v) = p.attempt(|p| {
        let n = number(p)?;
        (n > 1).then_some(())?;
        p.word("additional")?;
        let k = phase_kind(p)?;
        p.word("phases")?;
        Some(vec![k; n as usize])
    }) {
        return Some(v);
    }
    let one = |p: &mut P| {
        p.words("an additional")?;
        let k = phase_kind(p)?;
        p.word("phase")?;
        Some(k)
    };
    let mut v = vec![one(p)?];
    while let Some(k) = p.attempt(|p| {
        p.words("followed by")?;
        one(p)
    }) {
        v.push(k);
    }
    Some(v)
}

/// "an additional Food token": one more, on top of the tokens named.
fn extra_token(p: &mut P) -> Option<(Amount, Token)> {
    let (n, t) = token(p)?;
    match n {
        Amount::Additional(_) => Some((n, t)),
        // "those tokens plus a Clue token are created instead" (Case of
        // the Pilfered Proof), "plus that many 1/1 green Squirrel creature
        // tokens" (Chatterfang): tokens on top of those, the additional
        // ones the rulings name ([those-tokens-plus]).
        Amount::N(_) | Amount::ThatMany => Some((Amount::Additional(Box::new(n)), t)),
        _ => None,
    }
}

/// Keyword actions whose object is an object phrase and that no rule of
/// their own reads. "Exile", "destroy" and the rest have rules that read
/// what follows them; letting this one take them too would let a line those
/// rules refuse slip through as a bare action.
const ACTIONS_ON_OBJECTS: &[&str] = &[
    "goad", "manifest", "detain", "cloak", "suspect", "exert", "airbend", "harness", "behold",
];

/// One of those in either number: "manifest", "manifests".
pub(super) fn keyword_action_verb(p: &mut P) -> Option<String> {
    let w = p.peek_word()?;
    let base = [w.strip_suffix("es"), w.strip_suffix('s'), Some(w)]
        .into_iter()
        .flatten()
        .find(|b| ACTIONS_ON_OBJECTS.contains(b))?
        .to_string();
    p.bump();
    Some(base)
}

/// ", except it's an artifact in addition to its other types", the values a
/// copy has that its original does not.
pub(super) fn exceptions(p: &mut P) -> Option<Vec<Exception>> {
    p.words(", except")?;
    let mut v = Vec::new();
    let mut first = true;
    while let Some(e) = p.attempt(|p| {
        if !first {
            p.one_of(&[", and", ",", "and"])?;
            // "except it isn't legendary and is a Mutant in addition to its
            // other types" (The Cloning of Shredder): the copy said once
            // ([copy-also-is-again]).
            if let Some(e) = p.attempt(|p| {
                p.one_of(&["is", "are"])?;
                p.one_of(&["a", "an"])?;
                let types = group(p)?;
                p.one_of(&[
                    "in addition to its other types",
                    "in addition to their other types",
                ])?;
                Some(Exception::AlsoIs(types))
            }) {
                return Some(e);
            }
        }
        exception(p)
    }) {
        first = false;
        let is = matches!(e, Exception::Is { .. });
        let typed = matches!(&e, Exception::Is { adjs, .. } if adjs.iter().any(|a| matches!(a, Adj::Type(_))));
        v.push(e);
        // "except it's a 6/6 green Dinosaur creature with trample" (Dino
        // DNA): what the copy is, and the keywords it has ([copy-is-with]).
        let with = is
            .then(|| {
                p.attempt(|p| {
                    p.word("with")?;
                    keyword_list(p)
                })
            })
            .flatten();
        if let Some(keywords) = with {
            v.push(Exception::Has {
                keywords,
                abilities: vec![],
            });
            // "except it's a Vehicle artifact with crew 3 and it loses all
            // other card types" (Imposter Mech): part of the `Is`, as
            // without the keywords ([copy-exception-is]).
            if typed {
                p.attempt(|p| {
                    p.one_of(&[
                        "and it loses all other card types",
                        "and loses all other card types",
                    ])
                });
            }
        }
    }
    (!v.is_empty()).then_some(v)
}

/// "it's", "the copy is", "they're": the copy or copies an exception is
/// said of.
const COPY_IS: &[&str] = &[
    "it's",
    "it is",
    "the token is",
    "that token is",
    "the copy is",
    "they're",
    "they are",
    "the tokens are",
    "those tokens are",
    "the copies are",
];
/// "it isn't", "the copy isn't", "they're not".
const COPY_ISNT: &[&str] = &[
    "it isn't",
    "it's not",
    "it is not",
    "the token isn't",
    "the token is not",
    "that token isn't",
    "the copy isn't",
    "the copy is not",
    "they're not",
    "they aren't",
    "the tokens aren't",
    "those tokens aren't",
    "those creatures aren't",
    "the copies aren't",
];

fn exception(p: &mut P) -> Option<Exception> {
    alt!(p;
        |p| {
            p.word("its")?;
            let stat = alt!(p; |p| p.word("power").map(|_| Stat::Power), |p| p.word("toughness").map(|_| Stat::Toughness))?;
            p.words("is equal to")?;
            let equal_to = measure(p)?;
            Some(Exception::StatIs { stat, equal_to })
        },
        |p| {
            p.one_of(COPY_IS)?;
            p.one_of(&["a", "an"])?;
            let types = group(p)?;
            p.one_of(&["in addition to its other types", "in addition to their other types"])?;
            Some(Exception::AlsoIs(types))
        },
        |p| { p.one_of(COPY_ISNT)?; group(p).map(Exception::IsNot) },
        // "except it's a 4/4 black Zombie", "except it's legendary", "except
        // the token is 1/1" (CR 707.9b).
        |p| {
            p.one_of(COPY_IS)?;
            p.attempt(|p| p.one_of(&["a", "an"]));
            let pt = p.attempt(|p| match p.peek()? {
                Tok::Pt(pt) if !pt.signed => { let pt = *pt; p.bump(); Some(pt) }
                _ => None,
            });
            let mut adjs = p.attempt(group).unwrap_or_default();
            // "a 1/1 black and green Insect" (Grist): two colors joined by
            // "and" are both the copy's.
            while matches!(adjs.last(), Some(Adj::Color(_))) {
                let Some(more) = p.attempt(|p| {
                    p.word("and")?;
                    group(p).filter(|g| matches!(g.first(), Some(Adj::Color(_))))
                }) else { break };
                adjs.extend(more);
            }
            if pt.is_none() && adjs.is_empty() { return None; }
            if p.peek_word() == Some("in") { return None; }
            // "except it's an artifact and it loses all other card types":
            // setting a card type already replaces the others (CR 205.1a).
            if adjs.iter().any(|a| matches!(a, Adj::Type(_))) {
                p.attempt(|p| p.one_of(&[
                    "and it loses all other card types",
                    "and loses all other card types",
                    "and they lose all other card types",
                    "and lose all other card types",
                ]));
            }
            Some(Exception::Is { pt, adjs })
        },
        |p| p.words("it has this ability").map(|_| Exception::HasThisAbility),
        |p| p.one_of(&["his name is ~", "her name is ~", "its name is ~"]).map(|_| Exception::NameIsSelf),
        // "he's a 4/4 Spider Human Hero in addition to his other types".
        // "it's a 2/2 black Zombie in addition to its other colors and types"
        // (Ratadrabik): a color added too.
        |p| {
            alt!(p;
                |p| { p.one_of(&["he", "she", "it"])?; p.tok(&Tok::Possessive) },
                |p| p.word("it's"),
            )?;
            p.one_of(&["a", "an"])?;
            let pt = match p.peek()? { Tok::Pt(pt) if !pt.signed => *pt, _ => return None };
            p.bump();
            let types = group(p)?;
            let colors = types.iter().any(|a| matches!(a, Adj::Color(_)));
            p.words("in addition to")?;
            p.one_of(&["his", "her", "its"])?;
            if colors { p.words("other colors and types")?; } else { p.words("other types")?; }
            Some(Exception::AlsoIsSized { pt, types })
        },
        |p| {
            p.one_of(&["it has", "the token has"])?;
            let (keywords, abilities) = alt!(p;
                keywords_then_quoted,
                |p| keyword_list(p).map(|k| (k, vec![])),
            )?;
            Some(Exception::Has { keywords, abilities })
        },
        |p| {
            p.words("it enters with")?;
            let n = amount_a(p)?;
            let n = match p.attempt(|p| p.word("additional")) {
                Some(_) => Amount::Additional(Box::new(n)),
                None => n,
            };
            let kind = counter_kind(p)?;
            p.one_of(&["counter on it", "counters on it"])?;
            let cond = p.attempt(|p| { p.word("if")?; condition(p) }).map(Box::new);
            Some(Exception::EntersWithCounters { n, kind, cond })
        },
    )
}

/// "put" after its verb: what, from where, to where.
pub(super) fn put_rest(p: &mut P) -> Option<Effect> {
    let what = objects(p)?;
    let from = p.attempt(|p| {
        p.word("from")?;
        zone(p)
    });
    // "put them back": where they were looked at, the top.
    let to = alt!(p;
        // "put one of those cards back on top of your library".
        |p| { p.word("back")?; put_to(p).filter(|d| matches!(d.zone_ref(), Zone::TopOfLibrary(_))) },
        |p| p.word("back").map(|_| Dest::to(Zone::OwnersLibraryTop)),
        put_to,
    )?;
    // "reveal it, put it into your hand or graveyard" (Dina's Guidance):
    // one zone or the other, as the player picks ([hand-or-graveyard]).
    if let Zone::Hand(who) = to.zone_ref() {
        let who = who.clone();
        if p.attempt(|p| p.words("or graveyard")).is_some() {
            let order = p.attempt(order);
            let to = |z| Dest::to(z).moving(what.clone(), from.clone(), order);
            return Some(Effect::Or(vec![
                to(Zone::Hand(who.clone())),
                to(Zone::Graveyard(who)),
            ]));
        }
    }
    // "Put your commander into your hand from the command zone."
    let from = match from {
        Some(z) => Some(z),
        None => p.attempt(|p| {
            p.word("from")?;
            zone(p)
        }),
    };
    let order = p.attempt(order);
    Some(entering_with(p, to.moving(what, from, order)))
}

/// "… onto the battlefield with a stun counter on it": a move to the
/// battlefield whose permanent enters with counters.
fn entering_with(p: &mut P, e: Effect) -> Effect {
    if !matches!(
        e,
        Effect::Move {
            to: Zone::Battlefield,
            ..
        }
    ) {
        return e;
    }
    // "to the battlefield tapped and attacking" (CR 508.4).
    let tapped = matches!(e, Effect::Move { tapped: true, .. });
    if p.attempt(|p| {
        if tapped {
            p.word("and")?;
        }
        p.word("attacking")
    })
    .is_some()
    {
        // "tapped and attacking that opponent" (Kaalia of the Vast): the one
        // the text names ([enters-tapped-and-attacking]).
        let at = attacked(p);
        return Effect::EntersAttacking {
            effect: Box::new(e),
            at,
        };
    }
    // "to the battlefield attached to that creature" (CR 303.4f).
    if let Some(to) = p.attempt(|p| {
        p.words("attached to")?;
        objects(p)
    }) {
        return Effect::EntersAttached {
            effect: Box::new(e),
            to,
        };
    }
    match p.attempt(|p| {
        p.word("with")?;
        let n = amount_a(p)?;
        let n = match p.attempt(|p| p.word("additional")) {
            Some(_) => Amount::Additional(Box::new(n)),
            None => n,
        };
        let kind = counter_kind(p)?;
        p.one_of(&["counters", "counter"])?;
        // "with a hexproof counter and an indestructible counter on it"
        // (Perennation): each kind its own `EntersWith`, the second around
        // the first ([enters-with-two-kinds]). Counts only, no "additional".
        let second = p.attempt(|p| {
            p.word("and")?;
            let n = amount_a(p).filter(|n| matches!(n, Amount::N(_)))?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            Some((n, kind))
        });
        if second.is_some() && !matches!(n, Amount::N(_)) {
            return None;
        }
        p.one_of(&["on it", "on them"])?;
        Some((n, kind, second))
    }) {
        Some((n, kind, second)) => {
            let first = Effect::EntersWith {
                effect: Box::new(e),
                n,
                kind,
            };
            match second {
                Some((n, kind)) => Effect::EntersWith {
                    effect: Box::new(first),
                    n,
                    kind,
                },
                None => first,
            }
        }
        None => e,
    }
}

/// Who does what a replacement effect watches for.
pub(super) fn actor(p: &mut P) -> Option<Actor> {
    alt!(p;
        |p| p.words("an effect").map(|_| Actor::AnEffect),
        |p| p.word("it").map(|_| Actor::ThatEffect),
    )
}

/// One player or object an effect is done to.
pub(super) fn recipient(p: &mut P) -> Option<Recipient> {
    alt!(p;
        |p| {
            p.words("the player or planeswalker")?;
            let by = alt!(p;
                |p| p.word("it's").map(|_| antecedent()),
                |p| { let o = objects(p)?; p.word("is")?; Some(o) },
            )?;
            p.word("attacking")?;
            Some(Recipient::AttackedBy(by))
        },
        |p| {
            // "target player or planeswalker": one target of either kind.
            let pl = player_simple(p)?;
            // "a player or battle": the article said once for both.
            let quant = match pl {
                Player::Target | Player::TargetOpponent => Quant::Target { n: Amount::N(1), up_to: false },
                // "an opponent or battle" (Bloodfeather Phoenix) the same way.
                Player::APlayer | Player::AnOpponent => Quant::One,
                _ => return None,
            };
            p.word("or")?;
            let f = filter(p)?;
            Some(Recipient::Or(vec![Recipient::Player(pl), Recipient::Objects(Objects { quant, filter: f })]))
        },
        // "that player or permanent": "that" said once for both.
        |p| {
            if player_simple(p)? != Player::That { return None; }
            p.word("or")?;
            let f = filter(p)?;
            Some(Recipient::Or(vec![Recipient::Player(Player::That), Recipient::Objects(Objects { quant: Quant::Unresolved(Hint::Antecedent), filter: f })]))
        },
        // "that player or a planeswalker they control".
        |p| {
            let pl = player_simple(p)?;
            p.word("or")?;
            let o = objects(p)?;
            if o.quant == Quant::Plural { return None; }
            Some(Recipient::Or(vec![Recipient::Player(pl), Recipient::Objects(o)]))
        },
        // [most-life]
        |p| super::objects::most_life(p).map(Recipient::Player),
        |p| player_simple(p).or_else(|| p.words("each player").map(|_| Player::Each)).or_else(|| p.words("each opponent").map(|_| Player::EachOpponent)).or_else(|| p.words("each of your opponents").map(|_| Player::EachOpponent)).or_else(|| p.word("you").map(|_| Player::You)).map(Recipient::Player),
        // "that artifact's controller", "that source's controller".
        |p| {
            let o = objects_no_player(p)?;
            p.tok(&Tok::Possessive)?;
            alt!(p;
                |p| p.word("controller").map(|_| Player::ControllerOf(Box::new(o.clone()))),
                |p| p.word("owner").map(|_| Player::OwnerOf(Box::new(o.clone()))),
            ).map(Recipient::Player)
        },
        // "this enchantment deals 1 damage to them": damage to a bare "them"
        // is always a player in Oracle text, the singular "they"; objects
        // are "each of them".
        |p| p.word("them").map(|_| Recipient::Player(Player::That)),
        // "this enchantment deals X damage to the player" (Monsoon, Angel's
        // Trumpet): the player named before, as "that player" and as a
        // subject's "the player" reads ([that-player]); "the player who …"
        // describes one instead.
        |p| {
            p.words("the player")?;
            (!matches!(p.peek_word(), Some("who" | "with" | "of" | "to" | "that" | "or"))).then_some(Recipient::Player(Player::That))
        },
        // The damage's own source ([damage-to-itself]).
        |p| p.word("itself").map(|_| Recipient::Itself),
        // "deals noncombat damage to one or more of your opponents" (Molten
        // Lavamancer) ([players-dealt-damage]). "would deal combat damage to
        // one or more players" (Ria Ivor) is the trigger's "one or more
        // players": both `AtLeast(N(1))` ([one-or-more]).
        |p| {
            let kind = match p.one_of(&["one or more of your opponents", "one or more opponents", "one or more players"])? {
                "one or more players" => Noun::Player,
                _ => Noun::Opponent,
            };
            // "one or more players and/or permanents" (The Red Terror's
            // shape) is a mixed set, `objects`' to read.
            if p.peek_word() == Some("and") || p.peek_word() == Some("or") { return None; }
            Some(Recipient::Objects(Objects { quant: Quant::AtLeast(Amount::N(1)), filter: Filter { kind: Some(kind), ..Filter::default() } }))
        },
        |p| objects(p).map(Recipient::Objects),
    )
}

/// "Target creature deals damage to itself equal to its power" (Justice
/// Strike), "Each creature deals damage to itself equal to its power"
/// (Wave of Reckoning): the source is its own recipient,
/// `Recipient::Itself` ([damage-to-itself]). With no source said, nothing
/// is "itself", and the clause is refused.
pub(super) fn damage_to_itself(
    source: Option<&Objects>,
    to: Vec<Recipient>,
) -> Option<Vec<Recipient>> {
    (source.is_some() || !to.contains(&Recipient::Itself)).then_some(to)
}

pub(super) fn recipients(p: &mut P) -> Option<Vec<Recipient>> {
    let one = recipient;
    let mut v = vec![one(p)?];
    while let Some(r) = p.attempt(|p| {
        p.attempt(|p| p.tok(&Tok::Comma));
        p.word("and")?;
        let r = one(p)?;
        // "any target and you gain 3 life": a recipient followed by a verb was
        // the subject of the next clause, not one more recipient.
        let ok = match p.peek_word() {
            None => true,
            Some(w) => matches!(
                w,
                "and" | "then" | "equal" | "where" | "for" | "this" | "instead" | "unless" | "if"
                    // "All damage that would be dealt to you and other
                    // permanents you control is dealt to this creature
                    // instead" (Ancient Adamantoise): the passive's verb
                    // after the whole list ([redirect-this-turn]).
                    | "is"
            ),
        };
        ok.then_some(r)
    }) {
        v.push(r);
    }
    Some(v)
}

/// "Prevent all combat damage that would be dealt to this creature", "…
/// the next 3 damage that would be dealt to any target this turn".
pub(super) fn prevent(p: &mut P) -> Option<Effect> {
    p.word("prevent")?;
    let n = alt!(p;
        |p| p.word("all").map(|_| None),
        |p| { p.words("the next")?; amount(p).map(Some) },
    )?;
    let combat_only = p.attempt(|p| p.word("combat")).is_some();
    p.words("damage that would be dealt")?;
    // "dealt to and dealt by that creature": one object, both ways.
    if let Some(o) = p.attempt(|p| {
        p.words("to and dealt by")?;
        objects(p)
    }) {
        let dur = p.attempt(duration).unwrap_or(Duration::Permanent);
        return Some(Effect::Prevent {
            combat_only,
            n,
            to: Some(vec![Recipient::Objects(o.clone())]),
            // A target is chosen once: the second "dealt" refers back to it
            // ([continued-subject]).
            by: Some(match o.quant {
                Quant::Target { .. } => Objects {
                    quant: Quant::Unresolved(Hint::Antecedent),
                    ..o
                },
                _ => o,
            }),
            dur,
            then: vec![],
        });
    }
    // "that would be dealt this turn to Dogs you control": the duration
    // said before the recipient ([prevent-duration-first]).
    let lead = p.attempt(duration);
    let to = p.attempt(|p| {
        p.word("to")?;
        recipients(p)
    });
    let by = p.attempt(|p| {
        p.word("by")?;
        objects(p)
    });
    let dur = lead
        .or_else(|| p.attempt(duration))
        .unwrap_or(Duration::Permanent);
    // "dealt to you this turn by attacking creatures" (Holy Day's kin):
    // the duration between recipient and source ([prevent-duration-first]).
    let by = match by {
        None if to.is_some() && dur != Duration::Permanent => p.attempt(|p| {
            p.word("by")?;
            objects(p)
        }),
        by => by,
    };
    Some(Effect::Prevent {
        combat_only,
        n,
        to,
        by,
        dur,
        then: vec![],
    })
}

/// "Destroy that creature. The creature can't be regenerated.", "Destroy
/// target nonblack creature and target land. They can't be regenerated.":
/// the sentence after a destroy that says what it destroyed can't be
/// regenerated, which is the destroy's own: a regeneration shield replaces
/// that destruction (CR 701.19a), and the sentence stops it (CR 701.19c). It names the
/// destroyed objects by pronoun, by a definite noun of their type, or as
/// what was "destroyed this way" ([no-regen-after]).
pub(super) fn cant_be_regenerated(p: &mut P, what: &[Objects]) -> bool {
    let types: Vec<String> = what
        .iter()
        .flat_map(|o| {
            o.filter.alts.iter().filter_map(|g| match g.last() {
                Some(Adj::Type(t)) => Some(t.clone()),
                _ => None,
            })
        })
        .chain(["permanent".to_string()])
        .collect();
    let noun = |p: &mut P| {
        let w = p.peek_word()?.to_string();
        let sg = w.strip_suffix('s').unwrap_or(&w).to_string();
        types.contains(&sg).then(|| p.bump())
    };
    p.attempt(|p| {
        p.tok(&Tok::Period)?;
        alt!(p;
            |p| p.one_of(&["it", "they"]).map(|_| ()),
            |p| { p.one_of(&["that", "the", "those"])?; noun(p) },
            |p| { p.attempt(|p| p.one_of(&["a", "an"])); noun(p)?; p.words("destroyed this way") },
        )?;
        p.words("can't be regenerated")
    })
    .is_some()
}

/// One zone of a search's list ([search-zones]): a library, graveyard or
/// hand of `whose`, said by its noun alone, or outside the game (CR 400.11).
fn searched_zone(p: &mut P, whose: &Player) -> Option<Zone> {
    alt!(p;
        |p| p.word("library").map(|_| Zone::Library(whose.clone())),
        |p| p.word("graveyard").map(|_| Zone::Graveyard(whose.clone())),
        |p| p.word("hand").map(|_| Zone::Hand(whose.clone())),
        |p| p.words("outside the game").map(|_| Zone::OutsideTheGame),
    )
}

/// "at random" after a player chosen: chance picks, not the chooser.
fn at_random(p: &mut P) -> PlayerPick {
    match p.attempt(|p| p.words("at random")) {
        Some(_) => PlayerPick::AtRandom,
        None => PlayerPick::Chosen,
    }
}

/// "{B}", "colorless mana", "mana of a color of your choice": one type of
/// mana ([produces-instead]).
fn mana_type(p: &mut P) -> Option<ManaType> {
    alt!(p;
        |p| p.words("colorless mana").map(|_| ManaType::Colorless),
        |p| p.words("mana of a color of your choice").map(|_| ManaType::ColorOfChoice),
        |p| {
            let m = mana(p)?;
            match &m.0[..] {
                [s] => Some(match s.as_str() {
                    "W" => ManaType::Color(Color::White),
                    "U" => ManaType::Color(Color::Blue),
                    "B" => ManaType::Color(Color::Black),
                    "R" => ManaType::Color(Color::Red),
                    "G" => ManaType::Color(Color::Green),
                    "C" => ManaType::Colorless,
                    _ => return None,
                }),
                _ => None,
            }
        },
    )
}

/// "… mana cost reduced by {2}": the mana cost of `of`, less that much
/// generic mana ([keyword-cost-reduced]). Only generic mana: a reduction
/// by a colored symbol (CR 118.7c) is in no card of the corpus.
pub(super) fn mana_cost_less(p: &mut P, of: Objects) -> Cost {
    let less = p.attempt(|p| {
        p.words("reduced by")?;
        let m = mana(p)?;
        m.0.iter()
            .all(|s| s.chars().all(|c| c.is_ascii_digit()))
            .then_some(m)
    });
    match less {
        Some(less) => Cost::ManaCostLess { of, less },
        None => Cost::ManaCostOf(of),
    }
}
