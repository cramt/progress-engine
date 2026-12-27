//! Mana symbols, costs, and the mana an ability adds.

use super::*;

pub(super) fn mana(p: &mut P) -> Option<Mana> {
    let mut syms = Vec::new();
    while let Some(Tok::Sym(s)) = p.peek() {
        if matches!(s.as_str(), "T" | "Q" | "E") {
            break;
        }
        syms.push(s.clone());
        p.bump();
    }
    (!syms.is_empty()).then_some(Mana(syms))
}

/// One colored mana symbol read as its color: "{R}" is red.
fn symbol_color(p: &mut P) -> Option<Color> {
    let c = match p.peek()? {
        Tok::Sym(s) => match s.as_str() {
            "W" => Color::White,
            "U" => Color::Blue,
            "B" => Color::Black,
            "R" => Color::Red,
            "G" => Color::Green,
            _ => return None,
        },
        _ => return None,
    };
    p.bump();
    Some(c)
}

pub(super) fn sym(p: &mut P, s: &str) -> Option<()> {
    match p.peek()? {
        Tok::Sym(x) if x == s => {
            p.bump();
            Some(())
        }
        _ => None,
    }
}

pub(super) fn cost(p: &mut P) -> Option<Cost> {
    alt!(p;
        |p| mana(p).map(Cost::Mana),
        // "unless its controller pays twice {X}" (Thassa's Intervention): {X}{X}
        // ([twice-mana]).
        |p| { p.word("twice")?; let Mana(s) = mana(p)?; (s.len() == 1).then(|| Cost::Mana(Mana([s.clone(), s].concat()))) },
        |p| sym(p, "T").map(|_| Cost::Tap),
        |p| sym(p, "Q").map(|_| Cost::Untap),
        |p| {
            let mut n = 0;
            while sym(p, "E").is_some() { n += 1; }
            (n > 0).then_some(Cost::Energy(n))
        },
        |p| { p.word("sacrifice")?; objects(p).map(Cost::Sacrifice) },
        |p| p.words("discard your hand").map(|_| Cost::DiscardHand),
        |p| { p.word("discard")?; objects(p).map(Cost::Discard) },
        |p| { p.word("pay")?; let n = amount(p)?; p.word("life")?; Some(Cost::PayLife(n)) },
        |p| { p.words("pay any amount of life")?; Some(Cost::PayLife(Amount::AnyAmount)) },
        // "Pay X {E}", "pay any amount of {E}".
        |p| {
            p.word("pay")?;
            let n = alt!(p; |p| p.words("any amount of").map(|_| Amount::AnyAmount), amount)?;
            sym(p, "E")?;
            Some(Cost::PayEnergy(n))
        },
        // "Pay six {C}".
        |p| { p.word("pay")?; let n = amount(p)?; let m = mana(p)?; Some(Cost::ManaTimes { n, mana: m }) },
        |p| { p.word("remove")?; removed_counters(p) },
        |p| { p.words("pay life equal to")?; measure(p).map(Cost::PayLife) },
        |p| { p.word("pay")?; mana(p).map(Cost::Mana) },
        // "Replicate—Pay {E}{E}{E}": paying {E} is removing an energy
        // counter (CR 107.14), the cost "{E}{E}{E}" says before a colon.
        |p| {
            p.word("pay")?;
            let mut n = 0;
            while sym(p, "E").is_some() { n += 1; }
            (n > 0).then_some(Cost::Energy(n))
        },
        |p| { p.word("exile")?; objects(p).map(Cost::Exile) },
        // "behold a Goblin": reveal one from hand or choose one you control
        // (CR 701.4a).
        |p| { p.word("behold")?; objects(p).map(|what| Cost::ActionOn { name: "behold".into(), what }) },
        // [choose-as-cost]: only a creature type, the one choice a cost names.
        |p| p.words("choose a creature type").map(|_| Cost::Choose(Choice::CreatureType)),
        |p| {
            p.words("remove all")?;
            let kind = counter_kind(p)?;
            p.words("counters from")?;
            let from = objects(p)?;
            Some(Cost::RemoveAllCountersOf { kind, from })
        },
        |p| {
            p.word("remove")?;
            // "Remove any number of storage counters from this land": as
            // many as the payer chooses, zero too (CR 107.1c).
            let n = alt!(p;
                |p| p.words("any number of").map(|_| Amount::AnyAmount),
                amount_a,
            )?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            p.word("from")?;
            let from = objects(p)?;
            Some(Cost::RemoveCounters { n, kind, from })
        },
        |p| {
            p.word("put")?;
            let n = amount_a(p)?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            p.word("on")?;
            let on = objects(p)?;
            Some(Cost::PutCounters { n, kind, on })
        },
        // "Ward—Get five poison counters" ([cost-get-counters]).
        |p| {
            p.word("get")?;
            let n = amount_a(p)?;
            let kind = counter_kind(p)?;
            p.one_of(&["counters", "counter"])?;
            Some(Cost::GetCounters { n, kind })
        },
        |p| { p.word("tap")?; objects(p).map(Cost::TapUntapped) },
        |p| { p.word("return")?; let o = objects(p)?; p.word("to")?; owners_hand(p)?; Some(Cost::ReturnToHand(o)) },
        |p| { p.word("reveal")?; objects(p).map(Cost::Reveal) },
        |p| { p.word("exert")?; objects(p).map(Cost::Exert) },
        |p| { p.word("mill")?; let n = amount_a(p)?; p.one_of(&["cards", "card"])?; Some(Cost::Mill(n)) },
        // "Collect evidence 6", "blight 1", "Waterbend {8}": a keyword action
        // paid as a cost. Last, and not for the verbs the rules above read,
        // which say more after their number.
        |p| {
            if matches!(p.peek_word()?, "mill" | "exile" | "sacrifice" | "discard" | "tap" | "untap" | "reveal" | "exert" | "remove" | "put" | "return" | "pay") { return None; }
            let name = keyword_action_phrase(p)?;
            alt!(p;
                |p| amount(p).map(|n| Cost::Action { name: name.clone(), n }),
                |p| mana(p).map(|m| Cost::ActionMana { name: name.clone(), mana: m }),
                |p| { p.end_of_clause().then_some(())?; Some(Cost::ActionAlone(name.clone())) },
            )
        },
    )
}

/// A keyword's cost after its dash, which may be something another player
/// does: "Splice onto Arcane—An opponent gains 5 life".
pub(super) fn keyword_costs(p: &mut P) -> Option<Vec<Cost>> {
    alt!(p;
        // "Ward—Discard a card or pay {2}." (Titania, Rugged Rumbler): one
        // of the costs, each alternative a single cost, as an additional
        // cost's "or" reads ([keyword-cost-or]).
        |p| {
            let mut c = costs(p)?;
            let mut alts = Vec::new();
            while let Some(more) = p.attempt(|p| { p.word("or")?; costs(p) }) {
                alts.push(more);
            }
            if alts.is_empty() || c.len() != 1 || alts.iter().any(|a| a.len() != 1) {
                return None;
            }
            c.extend(alts.into_iter().flatten());
            Some(vec![Cost::OneOf(c)])
        },
        costs,
        |p| {
            let who = player(p)?;
            p.verb("gain")?;
            let n = amount(p)?;
            p.word("life")?;
            Some(vec![Cost::PlayerGainsLife { who, n }])
        },
    )
}

/// A keyword action's name, one word or two ("collect evidence", "manifest
/// dread"), the longer tried first.
pub(super) fn keyword_action_phrase(p: &mut P) -> Option<String> {
    let w = p.peek_word()?;
    if let Some(Tok::Word(next)) = p.t.get(p.i + 1) {
        let two = format!("{w} {next}");
        if vocab().keyword_actions.contains(&two) {
            p.bump();
            p.bump();
            return Some(two);
        }
    }
    let one = vocab().keyword_actions.contains(w).then(|| w.to_string())?;
    p.bump();
    Some(one)
}

pub(super) fn costs(p: &mut P) -> Option<Vec<Cost>> {
    let mut v = cost_items(p)?;
    while let Some(c) = p.attempt(|p| {
        p.tok(&Tok::Comma)?;
        p.attempt(|p| p.word("and"));
        cost_items(p)
    }) {
        v.extend(c);
    }
    // "{2} and sacrifice a creature" reads the same as a comma.
    if let Some(c) = p.attempt(|p| {
        p.word("and")?;
        cost(p)
    }) {
        v.push(c);
    }
    // "pay {2}{R} any number of times", "pay {G} up to three times"
    // ([pay-repeatedly]): the whole list again, as often as the payer picks.
    if let Some(max) = p.attempt(|p| {
        alt!(p;
            |p| p.words("any number of times").map(|_| None),
            |p| { p.words("up to")?; let n = number(p)?; p.word("times")?; Some(Some(n)) },
        )
    }) {
        return Some(vec![Cost::Repeatedly { cost: v, max }]);
    }
    Some(v)
}

/// One cost, or "exile this Vehicle and four other artifact creatures you
/// control" (Mechtitan Core): the card and the others, one verb, two
/// costs.
fn cost_items(p: &mut P) -> Option<Vec<Cost>> {
    // "discard an Island card and another card" (Foil): two discards, the
    // second of a card other than the first ([discard-and-another]).
    if let Some(v) = p.attempt(|p| {
        p.word("discard")?;
        let first = objects(p)?;
        if first.quant != Quant::One || first.filter.kind != Some(Noun::Card) {
            return None;
        }
        p.word("and")?;
        let mut other = objects(p)?;
        if other.quant != Quant::Another || other.filter.kind != Some(Noun::Card) {
            return None;
        }
        if !other_than(&mut other, &antecedent(), None) {
            return None;
        }
        Some(vec![Cost::Discard(first), Cost::Discard(other)])
    }) {
        return Some(v);
    }
    if let Some(v) = p.attempt(|p| {
        let make: fn(Objects) -> Cost = match p.peek_word()? {
            "exile" => Cost::Exile,
            "sacrifice" => Cost::Sacrifice,
            _ => return None,
        };
        p.bump();
        let me = objects(p)?;
        if me.quant != Quant::SelfRef {
            return None;
        }
        p.word("and")?;
        let others = objects(p)?;
        Some(vec![make(me), make(others)])
    }) {
        return Some(v);
    }
    cost(p).map(|c| vec![c])
}

/// What "remove" removes as a cost: "ten oil counters from among
/// permanents you control", "three counters from among creatures you
/// control" (Tayam, Luminous Enigma; any kinds, [remove-any-counters-among])
/// and "a counter from this creature" (any kind).
fn removed_counters(p: &mut P) -> Option<Cost> {
    let n = amount_a(p)?;
    let kind = p.attempt(counter_kind);
    p.one_of(&["counters", "counter"])?;
    p.word("from")?;
    let among = p.attempt(|p| p.word("among")).is_some();
    let what = objects(p)?;
    match (kind, among) {
        (Some(kind), true) => Some(Cost::RemoveCountersAmong {
            n,
            kind,
            among: what,
        }),
        (None, true) => Some(Cost::RemoveAnyCountersAmong { n, among: what }),
        (None, false) => Some(Cost::RemoveAnyCounters { n, from: what }),
        (Some(_), false) => None,
    }
}

/// A cost said with a gerund, after "by": "paying {3}{R} and exiling four
/// other cards from your graveyard", "paying life equal to its mana value",
/// "discarding a card".
fn gerund_cost(p: &mut P) -> Option<Cost> {
    alt!(p;
        |p| { p.words("paying life equal to")?; measure(p).map(Cost::PayLife) },
        |p| { p.word("paying")?; let n = amount(p)?; p.word("life")?; Some(Cost::PayLife(n)) },
        |p| {
            p.word("paying")?;
            let mut n = 0;
            while sym(p, "E").is_some() { n += 1; }
            (n > 0).then_some(Cost::Energy(n))
        },
        |p| { p.word("paying")?; mana(p).map(Cost::Mana) },
        |p| { p.word("exiling")?; objects(p).map(Cost::Exile) },
        |p| { p.word("sacrificing")?; objects(p).map(Cost::Sacrifice) },
        |p| { p.word("discarding")?; objects(p).map(Cost::Discard) },
        |p| { p.word("tapping")?; objects(p).map(Cost::TapUntapped) },
        // "by removing six counters from among creatures you control in
        // addition to paying its other costs" (Quilled Greatwurm).
        |p| { p.word("removing")?; removed_counters(p) },
    )
}

/// "by paying {2}{W} rather than paying its mana cost", "by paying 3 life
/// in addition to paying their other costs": the costs and whether they
/// replace the mana cost (CR 118.9) or add to it (CR 118.8).
pub(super) fn paying(p: &mut P) -> Option<(Vec<Cost>, bool)> {
    p.word("by")?;
    let mut v = vec![gerund_cost(p)?];
    while let Some(c) = p.attempt(|p| {
        alt!(p;
            |p| { p.tok(&Tok::Comma)?; p.attempt(|p| p.word("and")); Some(()) },
            |p| p.word("and"),
        )?;
        gerund_cost(p)
    }) {
        v.push(c);
    }
    let rather = alt!(p;
        |p| p.one_of(&["rather than paying its mana cost", "rather than paying their mana costs"]).map(|_| true),
        |p| {
            p.words("in addition to")?;
            p.attempt(|p| p.word("paying"));
            p.one_of(&["its other costs", "their other costs"]).map(|_| false)
        },
    )?;
    Some((v, rather))
}

pub(super) fn counter_kind(p: &mut P) -> Option<CounterKind> {
    match p.peek()? {
        Tok::Pt(pt) if pt.signed => {
            let k = CounterKind::Pt(*pt);
            p.bump();
            Some(k)
        }
        // "no" is a count, never a kind: "with no counters on them" is none
        // of any kind ([has-a-counter]), not a counter named "no".
        Tok::Word(w) if !matches!(w.as_str(), "on" | "from" | "counter" | "counters" | "no") => {
            let w = w.clone();
            p.bump();
            // "first strike", "double strike": a kind of two words
            // ([keyword-counter-two-words]).
            if (w == "first" || w == "double") && p.attempt(|p| p.word("strike")).is_some() {
                return Some(CounterKind::Named(format!("{w} strike")));
            }
            Some(CounterKind::Named(w))
        }
        _ => None,
    }
}

/// "a +1/+1 counter or a loyalty counter", "your choice of a trample
/// counter or a menace counter", up to the last "counter": one counter of
/// a kind picked from these ([counter-choice]).
pub(super) fn counter_choice(p: &mut P) -> Option<CounterKind> {
    let kind = counter_kind;
    p.attempt(|p| p.words("your choice of"));
    p.one_of(&["a", "an"])?;
    let first = kind(p)?;
    let v = alt!(p;
        // "a +1/+1 counter or a loyalty counter".
        |p| {
            p.words("counter or")?;
            p.one_of(&["a", "an"])?;
            Some(vec![first.clone(), kind(p)?])
        },
        // "a +1/+1, first strike, or trample counter": the noun said once.
        |p| {
            let mut v = vec![first.clone()];
            while let Some(k) = p.attempt(|p| {
                p.tok(&Tok::Comma)?;
                if p.attempt(|p| p.word("or")).is_some() {
                    return None;
                }
                kind(p)
            }) {
                v.push(k);
            }
            p.tok(&Tok::Comma)?;
            p.word("or")?;
            v.push(kind(p)?);
            (v.len() > 2).then_some(v)
        },
    )?;
    matches!(p.peek(), Some(Tok::Word(w)) if w == "counter").then_some(CounterKind::OneOf(v))
}

pub(super) fn mana_add(p: &mut P) -> Option<ManaAdd> {
    alt!(p;
        |p| {
            let first = mana(p)?;
            let mut rest = Vec::new();
            while let Some(m) = p.attempt(|p| { p.tok(&Tok::Comma)?; mana(p) }) { rest.push(m); }
            // "{U} or one mana of the chosen color" (Thriving Isle): the
            // last alternative may be mana by its color.
            let last = p.attempt(|p| {
                p.attempt(|p| p.tok(&Tok::Comma));
                p.word("or")?;
                alt!(p;
                    |p| mana(p).map(ManaAdd::Symbols),
                    |p| {
                        p.words("one mana")?;
                        let (pick, within) = mana_pick(p)?;
                        Some(ManaAdd::Of { n: Amount::N(1), pick, within })
                    },
                )
            });
            match last {
                Some(l) => {
                    let mut v: Vec<ManaAdd> = std::iter::once(first).chain(rest).map(ManaAdd::Symbols).collect();
                    v.push(l);
                    Some(ManaAdd::Or(v))
                }
                None if rest.is_empty() => Some(ManaAdd::Symbols(first)),
                None => None,
            }
        },
        |p| {
            let n = amount_a(p)?;
            p.word("mana")?;
            let (pick, within) = mana_pick(p)?;
            Some(ManaAdd::Of { n, pick, within })
        },
        |p| { p.words("an amount of")?; let m = mana(p)?; p.words("equal to")?; let n = measure(p)?; Some(ManaAdd::AmountOf { mana: m, n }) },
        // "Add six {G}".
        |p| {
            let n = amount(p)?;
            let m = mana(p)?;
            let first = ManaAdd::AmountOf { mana: m, n: n.clone() };
            // "Add X {G} or X {W}" (Brigid, Clachan's Heart): the same
            // amount of one symbol or of the other, one chosen as the
            // mana is added ([mana-amount-or]).
            let other = p.attempt(|p| {
                p.word("or")?;
                let again = amount(p)?;
                let m = mana(p)?;
                (again == n).then_some(ManaAdd::AmountOf { mana: m, n: again })
            });
            Some(match other {
                Some(o) => ManaAdd::Or(vec![first, o]),
                None => first,
            })
        },
        |p| {
            p.words("an amount of mana")?;
            let (pick, within) = mana_pick(p)?;
            p.words("equal to")?;
            let n = measure(p)?;
            Some(ManaAdd::Of { n, pick, within })
        },
        |p| {
            p.words("an additional")?;
            alt!(p;
                |p| mana(p).map(ManaAdd::Symbols),
                mana_add,
            ).map(|m| ManaAdd::Additional(Box::new(m)))
        },
    )
}

/// What follows "mana": how its colors are picked, and from what.
pub(super) fn mana_pick(p: &mut P) -> Option<(Pick, Option<Palette>)> {
    alt!(p;
        |p| { p.word("of")?; palette_named(p).map(|c| (Pick::Stated, Some(c))) },
        |p| p.words("of that type").map(|_| (Pick::ThatType, None)),
        // "in any combination of {R} and/or {G}", "{U}, {B}, and/or {R}"
        // ([combination-of-symbols]): the colors it may be, as named.
        |p| {
            p.words("in any combination of")?;
            let mut cs = vec![symbol_color(p)?];
            while let Some(c) = p.attempt(|p| { p.tok(&Tok::Comma)?; symbol_color(p) }) {
                cs.push(c);
            }
            if cs.len() > 1 { p.tok(&Tok::Comma)?; }
            p.word("and/or")?;
            cs.push(symbol_color(p)?);
            Some((Pick::AnyCombination, Some(Palette::Listed(cs))))
        },
        |p| {
            p.words("of any of")?;
            let o = objects_no_player(p)?;
            p.tok(&Tok::Possessive)?;
            p.word("colors")?;
            Some((Pick::AnyColor, Some(Palette::ColorsOf(Box::new(o)))))
        },
        |p| {
            let pick = alt!(p;
                |p| p.words("of any one color").map(|_| Pick::AnyOneColor),
                |p| p.words("of any color").map(|_| Pick::AnyColor),
                |p| p.words("of any type").map(|_| Pick::AnyType),
                |p| p.words("in any combination of colors").map(|_| Pick::AnyCombination),
            )?;
            let within = p.attempt(|p| alt!(p;
                |p| { p.word("in")?; commander_identity(p) },
                |p| { p.word("that")?; let o = objects(p)?; p.words("could produce")?; Some(Palette::CouldProduce(Box::new(o))) },
                // "any type that land produced": "that" is the land's, not
                // a relative pronoun as in "that … could produce".
                |p| { let o = objects(p)?; p.word("produced")?; Some(Palette::Produced(Box::new(o))) },
                |p| { p.word("among")?; objects(p).map(|o| Palette::ColorsOf(Box::new(o))) },
            ));
            Some((pick, within))
        },
    )
}
