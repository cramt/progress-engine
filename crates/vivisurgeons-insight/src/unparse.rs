//! Trees back into Oracle text: the grammar run backwards.
//!
//! A tree that parsed completely can still have lost a word the text said (a
//! dropped "bottom" of a library, a subject read as "you"). Such a tree cannot
//! say the word again, so rendering every tree and comparing it with the line
//! it came from catches the loss mechanically, where reading by eye caught it
//! by luck. Every word is rendered from a typed node; nothing here holds the
//! source text.
//!
//! A rendering is a sequence of tokens with a few places where English, not
//! the tree, picks the form. Those places are all built in `syn`, each with
//! the reason the forms mean the same, so the list of what the comparison
//! forgives is one module long.

use crate::ast::*;
use crate::lex::{self, Pt, Signed, Tok};
use crate::parse::third_person;
use crate::vocab::{is_self_descriptor, singulars};

/// Whether a noun or verb is singular, plural, or decided by an antecedent
/// the tree holds by position only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Num {
    Sg,
    Pl,
    Any,
}

#[derive(Clone, Debug)]
enum Piece {
    Toks(Vec<Tok>),
    /// A noun given in the singular, inflected for `Num`.
    Noun(String, Num),
    /// A verb given in its base form; `Sg` is the third person singular,
    /// `Pl` the base form (plural, imperative, after "may").
    Verb(String, Num),
    /// Built only by `syn`.
    Alt(Vec<Vec<Piece>>),
    /// One noun that names the card after "this" (`syn::this_card`),
    /// shown as "card". Built only by `syn`.
    Descriptor,
}

#[derive(Clone, Debug, Default)]
pub struct Out(Vec<Piece>);

impl Out {
    fn w(&mut self, s: &str) {
        let toks = lex::lex(&s.replace('~', "\u{E000}"));
        if !toks.is_empty() {
            self.0.push(Piece::Toks(toks));
        }
    }

    fn tok(&mut self, t: Tok) {
        self.0.push(Piece::Toks(vec![t]));
    }

    fn noun(&mut self, sg: &str, n: Num) {
        // A noun of two words inflects its last: "spell or ability" is
        // rendered by the caller; "time lord" inflects "lord".
        match sg.rsplit_once(' ') {
            Some((head, last)) => {
                self.w(head);
                self.0.push(Piece::Noun(last.into(), n));
            }
            None => self.0.push(Piece::Noun(sg.into(), n)),
        }
    }

    fn verb(&mut self, base: &str, n: Num) {
        let (first, rest) = base.split_once(' ').unwrap_or((base, ""));
        self.0.push(Piece::Verb(first.into(), n));
        self.w(rest);
    }

    fn add(&mut self, o: Out) {
        self.0.extend(o.0);
    }

    /// A sentence's period. After a quoted ability that ended in its own,
    /// Oracle text leaves it out, as `end_sentence` reads. Where the text
    /// ends in a choice, each form ends its own way.
    fn period(&mut self) {
        add_period(&mut self.0);
    }

    /// The first form of every choice, as display text.
    pub fn text(&self) -> String {
        let mut toks = Vec::new();
        flatten(&self.0, &mut toks);
        let mut s = String::new();
        // An opening quote glues to what follows it, a closing one to what
        // precedes it.
        let mut quote_open = false;
        let mut after_open = false;
        for t in &toks {
            let closing = t == "\"" && quote_open;
            let glue = matches!(t.as_str(), "," | "." | ":" | ";" | "'s" | "'" | "\n•") || closing;
            if !s.is_empty() && !glue && !after_open {
                s.push(' ');
            }
            after_open = t == "\"" && !quote_open;
            if t == "\"" {
                quote_open = !quote_open;
            }
            s.push_str(t);
        }
        s
    }
}

fn add_period(ps: &mut Vec<Piece>) {
    if let Some(Piece::Alt(alts)) = ps.last_mut() {
        for a in alts {
            add_period(a);
        }
        return;
    }
    let mut tail: Vec<&Tok> = Vec::new();
    for p in ps.iter().rev() {
        match p {
            Piece::Toks(ts) => tail.splice(0..0, ts.iter()),
            _ => break,
        };
    }
    // A closing quote whose ability may end in its own period, which
    // `quoted` leaves optional, so the sentence's own is optional too.
    let closes_quote = tail.last() == Some(&&Tok::Quote);
    let mut o = Out(std::mem::take(ps));
    if closes_quote {
        syn::quoted_period(&mut o);
    } else {
        o.tok(Tok::Period);
    }
    *ps = o.0;
}

fn flatten(ps: &[Piece], out: &mut Vec<String>) {
    for p in ps {
        match p {
            Piece::Toks(ts) => out.extend(ts.iter().map(show)),
            Piece::Noun(sg, n) => out.push(match n {
                Num::Pl => plural(sg),
                _ => sg.clone(),
            }),
            // An `Any` subject is nearly always one object said either way
            // ("this card", "it"), so it reads "this card enters", not "enter".
            Piece::Verb(b, n) => out.push(match n {
                Num::Sg | Num::Any => third(b),
                Num::Pl => b.clone(),
            }),
            Piece::Alt(alts) => flatten(&alts[0], out),
            Piece::Descriptor => out.push("card".into()),
        }
    }
}

fn show(t: &Tok) -> String {
    match t {
        Tok::Signed(Signed::N(n)) if *n < 0 => format!("−{}", -n),
        Tok::Signed(Signed::N(n)) => format!("+{n}"),
        Tok::Signed(Signed::PlusX) => "+X".into(),
        Tok::Signed(Signed::MinusX) => "−X".into(),
        Tok::Pt(pt) => pt_text(pt),
        Tok::Bullet => "\n•".into(),
        t => crate::show(t),
    }
}

/// Nouns whose plural is the singular: "seven or more Plains", "untapped
/// Myr", "Equipment you control". The creature types from "samurai" on are
/// never said with an "s" in Oracle text ("all Samurai you control",
/// "other Kavu", "Exile all creatures and Spacecraft").
const SAME_PLURAL: &[&str] = &[
    "plains",
    "myr",
    "equipment",
    "kor",
    "merfolk",
    "kithkin",
    "treefolk",
    "moonfolk",
    "fish",
    "sheep",
    "starfish",
    "djinn",
    "elk",
    "zubera",
    "arcane",
    "eldrazi",
    "samurai",
    "kavu",
    "aetherborn",
    "spacecraft",
    "nephilim",
    "spawn",
];

/// Nouns whose plural Oracle text says both ways: Hand of Emrakul's "four
/// Eldrazi Spawn" (2010) against "Scions and Spawns you control". `plural`
/// gives the "s"; either is the plural when a text is read back.
const EITHER_PLURAL: &[&str] = &["spawn"];

fn plural(sg: &str) -> String {
    if SAME_PLURAL.contains(&sg) {
        return sg.to_string();
    }
    for (pl, s) in [("mice", "mouse"), ("men", "man"), ("teeth", "tooth")] {
        if let Some(stem) = sg.strip_suffix(s) {
            return format!("{stem}{pl}");
        }
    }
    if let Some(stem) = sg.strip_suffix('f') {
        if ["elf", "wolf", "dwarf"].iter().any(|w| sg.ends_with(w)) {
            return format!("{stem}ves");
        }
    }
    if let Some(stem) = sg
        .strip_suffix('y')
        .filter(|s| !s.ends_with(['a', 'e', 'o', 'u']))
    {
        return format!("{stem}ies");
    }
    if sg.ends_with('s') || sg.ends_with("sh") || sg.ends_with("ch") || sg.ends_with('x') {
        return format!("{sg}es");
    }
    format!("{sg}s")
}

fn third(base: &str) -> String {
    match base {
        "have" => "has".into(),
        "do" => "does".into(),
        "can't" | "can" | "may" | "doesn't" | "isn't" | "is" | "was" => base.into(),
        "don't" => "doesn't".into(),
        "aren't" => "isn't".into(),
        "are" => "is".into(),
        "were" => "was".into(),
        "weren't" => "wasn't".into(),
        _ => plural(base),
    }
}

// ---------------------------------------------------------------- matching

/// Where a rendering and its line first part: the tokens read, what the
/// rendering wanted next, and what the line had.
pub struct Diff {
    pub at: usize,
    pub want: Vec<String>,
    pub found: String,
}

struct Far {
    at: usize,
    want: Vec<String>,
}

impl Far {
    fn miss(&mut self, at: usize, want: String) {
        if at > self.at {
            self.at = at;
            self.want.clear();
        }
        if at == self.at && !self.want.contains(&want) {
            self.want.push(want);
        }
    }
}

fn noun_eq(t: &str, sg: &str, n: Num) -> bool {
    let is_pl = plural(sg) == t
        || (t != sg && singulars(t).iter().any(|s| s == sg))
        || (t == sg && EITHER_PLURAL.contains(&sg));
    match n {
        Num::Sg => t == sg,
        Num::Pl => is_pl,
        Num::Any => t == sg || is_pl,
    }
}

fn verb_eq(t: &str, base: &str, n: Num) -> bool {
    let sg = t == third(base) || third_person(base, t);
    match n {
        Num::Sg => sg,
        Num::Pl => t == base,
        Num::Any => t == base || sg,
    }
}

/// "a" and "an" are one article: which one is said follows the sound of the
/// next word, which no tree records.
fn tok_eq(a: &Tok, b: &Tok) -> bool {
    match (a, b) {
        (Tok::Word(x), Tok::Word(y)) => x == y || (is_article(x) && is_article(y)),
        _ => a == b,
    }
}

fn is_article(w: &str) -> bool {
    w == "a" || w == "an"
}

fn m(
    ps: &[Piece],
    j: usize,
    toks: &[Tok],
    far: &mut Far,
    k: &mut dyn FnMut(usize, &mut Far) -> bool,
) -> bool {
    let Some((first, rest)) = ps.split_first() else {
        return k(j, far);
    };
    match first {
        Piece::Toks(ts) => {
            let mut jj = j;
            for t in ts {
                match toks.get(jj) {
                    Some(x) if tok_eq(x, t) => jj += 1,
                    _ => {
                        far.miss(jj, show(t));
                        return false;
                    }
                }
            }
            m(rest, jj, toks, far, k)
        }
        Piece::Noun(sg, n) => match toks.get(j) {
            Some(Tok::Word(w)) if noun_eq(w, sg, *n) => m(rest, j + 1, toks, far, k),
            _ => {
                far.miss(
                    j,
                    if *n == Num::Pl {
                        plural(sg)
                    } else {
                        sg.clone()
                    },
                );
                false
            }
        },
        Piece::Verb(b, n) => match toks.get(j) {
            Some(Tok::Word(w)) if verb_eq(w, b, *n) => m(rest, j + 1, toks, far, k),
            _ => {
                far.miss(j, if *n == Num::Sg { third(b) } else { b.clone() });
                false
            }
        },
        Piece::Alt(alts) => alts
            .iter()
            .any(|a| m(a, j, toks, far, &mut |j2, far| m(rest, j2, toks, far, k))),
        Piece::Descriptor => match toks.get(j) {
            Some(Tok::Word(w)) if is_self_descriptor(w) => m(rest, j + 1, toks, far, k),
            _ => {
                far.miss(j, "card".into());
                false
            }
        },
    }
}

/// Whether the rendering can be read as exactly these tokens.
pub fn compare(out: &Out, toks: &[Tok]) -> Result<(), Diff> {
    let mut far = Far {
        at: 0,
        want: Vec::new(),
    };
    let n = toks.len();
    let ok = m(&out.0, 0, toks, &mut far, &mut |j, far| {
        if j == n {
            true
        } else {
            far.miss(j, "<end>".into());
            false
        }
    });
    if ok {
        return Ok(());
    }
    Err(Diff {
        at: far.at,
        want: far.want,
        found: toks.get(far.at).map(show).unwrap_or_else(|| "<end>".into()),
    })
}

/// The line's own text, read the way the lexer reads it: reminder text
/// dropped, case folded, whitespace ignored, the card's name as `~`.
pub fn line_tokens(text: &str) -> Vec<Tok> {
    lex::lex(&text.replace('~', "\u{E000}"))
}

// ---------------------------------------------------------------- synonyms

mod syn;

// ---------------------------------------------------------------- context

/// What the clauses being rendered inherit, as the parser's `implied` and
/// `during` do.
#[derive(Clone, Default)]
struct Cx {
    /// The subject a verb inherits when it says none.
    implied: Option<Player>,
    /// The last clause's subject, which a verb in the third person may
    /// continue: "Each player discards their hand, then draws seven cards".
    continues: Option<Player>,
    /// After "may": the verb is in its base form whoever does it.
    modal: bool,
    /// The next clause moves what this one chooses, so its zone is said
    /// "from" as a move's is: "choose a creature card at random from target
    /// opponent's graveyard. Put that card onto the battlefield" (Tariel).
    chosen_to_move: bool,
    /// The list is being said as written, not as "repeat this process
    /// for …" ([repeat-process-for]).
    spelled: bool,
    /// The moves are being said one by one, not with [return-both]'s one
    /// "return"; any other reading of them, as [put-one-of-each]'s, still
    /// applies.
    apart: bool,
}

/// One object phrase as text, for a reader that annotates a tree
/// (`src/bin/backref.rs`).
pub fn objects_text(x: &Objects) -> String {
    out(|o| objects(o, x)).text()
}

fn out(f: impl FnOnce(&mut Out)) -> Out {
    let mut o = Out::default();
    f(&mut o);
    o
}

// ---------------------------------------------------------------- abilities

pub fn ability(a: &Ability) -> Out {
    let a = &crate::binders::inline(a);
    // The trigger's own object is only ever said by referring back to it:
    // "it", "its", "that card", "with lesser mana value". So is a reference
    // said before a trailing "for each", which only that position tells
    // from the loop's own object. "This ability" is said by its own
    // entry (`syn::this_ability`).
    /// The last object entered, as its tree had it.
    struct Said(Option<Quant>);
    impl crate::walk::Visitor for Said {
        fn enter(&mut self, o: &mut Objects) -> bool {
            // "Return the other to the battlefield. It gains haste": the
            // rest said again right after itself is "it"
            // ([it-after-the-other]).
            let again = matches!(o.quant, Quant::Rest { .. })
                && o.filter == Filter::default()
                && self.0.as_ref() == Some(&o.quant);
            self.0 = Some(o.quant.clone());
            if again {
                o.quant = Quant::Unresolved(Hint::Antecedent);
            }
            // "from among them": a pool said by pronoun ([backref]), in each
            // kind of object the filter allows.
            let mut f = Some(&mut o.filter);
            while let Some(filter) = f {
                for p in &mut filter.posts {
                    if let Post::FromAmong(x) = p {
                        if x.filter == Filter::default()
                            && matches!(
                                x.quant,
                                Quant::BackRef { .. }
                                    | Quant::LinkedBackRef { .. }
                                    | Quant::BackRefs(_)
                                    | Quant::Unresolved(_)
                                    | Quant::Bound(_)
                                    | Quant::LinkedBound { .. }
                                    | Quant::Bounds(_)
                            )
                        {
                            *p = Post::pool();
                        }
                    }
                }
                f = filter.or.as_deref_mut();
            }
            // What a linked ability exiled is "exiled with ~" as well as
            // "the exiled card" (CR 607.2a).
            if matches!(
                o.quant,
                Quant::LinkedBackRef { .. } | Quant::LinkedBound { .. }
            ) {
                for p in &mut o.filter.posts {
                    if *p == Post::Marked(Marked::Exiled) {
                        *p = Post::ExiledWith(Box::new(self_ref()));
                    }
                }
            }
            // "the exiled cards used to craft it" names all of them (CR
            // 702.167c), by a definite article.
            if o.quant == Quant::All
                && o.filter
                    .posts
                    .iter()
                    .any(|p| matches!(p, Post::UsedToCraft(_)))
            {
                o.quant = Quant::Unresolved(Hint::Antecedent);
            }
            // A pointer is said as the reference it is: "it", "that
            // creature", "the rest", "both cards" ([backref]).
            match o.quant {
                Quant::Unresolved(Hint::Rest) => o.quant = Quant::Rest { of: 0 },
                // "from among them" keeps its pool, which `posts` says.
                Quant::Unresolved(Hint::Pool) => {}
                Quant::Unresolved(Hint::Both) => {}
                Quant::BackRef { .. }
                | Quant::LinkedBackRef { .. }
                | Quant::Unresolved(_)
                | Quant::Bound(_)
                | Quant::LinkedBound { .. } => o.quant = Quant::Unresolved(Hint::Antecedent),
                _ => {}
            }
            if matches!(
                o.quant,
                Quant::Unresolved(Hint::Triggering)
                    | Quant::Unresolved(Hint::BeforeEach)
                    | Quant::Unresolved(Hint::ClauseObject)
                    | Quant::Unresolved(Hint::Listed)
                    | Quant::Itself
                    | Quant::Unresolved(Hint::Created)
                    | Quant::SourceOf(_)
                    | Quant::Unresolved(Hint::Linked)
                    | Quant::Unresolved(Hint::OriginalAndCopies)
            ) {
                o.quant = Quant::Unresolved(Hint::Antecedent);
            }
            // "the top card of each player's library" says the count once,
            // the possessive making it one per library.
            if let Quant::NFromEach(n) = &o.quant {
                o.quant = Quant::N(n.clone());
            }
            if let Quant::UpToFromEach(n) = &o.quant {
                o.quant = Quant::UpTo(n.clone());
            }
            if o.quant == Quant::AnyNumberFromEach {
                o.quant = Quant::AnyNumber;
            }
            true
        }
        fn ability(&mut self, _: &mut Ability) -> bool {
            true
        }
        // "the number of creatures that entered the battlefield under your
        // control this turn" counts entries ([entries-this-turn]), and is
        // said with the words of the permanents it would otherwise name.
        fn amount(&mut self, a: &mut Amount) {
            if let Amount::EntriesThisTurn { what, under } = a {
                *a = Amount::CountOf(Box::new(entered_under(what, under)));
            }
        }
        fn effect(&mut self, e: &mut Effect) {
            // Another branch says its rest anew: "put the rest into your
            // hand. Otherwise, put the rest on the bottom" (Nine-Fingers
            // Keene).
            if matches!(
                e,
                Effect::Otherwise(_) | Effect::IfYouDont(_) | Effect::Or(_) | Effect::Modal { .. }
            ) {
                self.0 = None;
            }
            if let Some(each) = searched_by_names(e) {
                *e = Effect::ForEach {
                    order: ClauseOrder::Leading,
                    each,
                    then: vec![std::mem::replace(e, Effect::Shuffle(Player::You))],
                };
                return;
            }
            if let Effect::Repeat {
                times: Amount::EntriesThisTurn { what, under },
                then,
            } = e
            {
                *e = Effect::ForEach {
                    order: ClauseOrder::Trailing,
                    each: entered_under(what, under),
                    then: std::mem::take(then),
                };
            }
        }
    }
    // "For each creature you control, you may search your library for a
    // creature card with the same name as that creature": the one search
    // said as the loop it was read from ([search-by-names]), its set the
    // loop's and each card named as "that creature".
    fn searched_by_names(e: &mut Effect) -> Option<Objects> {
        let search = match e {
            Effect::May { then, .. } if then.len() == 1 => &mut then[0],
            e => e,
        };
        let Effect::Search { what, .. } = search else {
            return None;
        };
        let Quant::OneNamedAsEach(each) = &what.quant else {
            return None;
        };
        let each = (**each).clone();
        let noun = match each.filter.kind {
            Some(_) => Filter {
                kind: each.filter.kind.clone(),
                ..Filter::default()
            },
            None => Filter {
                alts: each
                    .filter
                    .alts
                    .first()
                    .map(|a| {
                        vec![a
                            .iter()
                            .filter(|x| matches!(x, Adj::Type(_) | Adj::Subtype(_)))
                            .cloned()
                            .collect()]
                    })
                    .unwrap_or_default(),
                ..Filter::default()
            },
        };
        what.quant = Quant::One;
        what.filter.posts.push(Post::SameNameAs(Box::new(Objects {
            quant: Quant::Unresolved(Hint::Antecedent),
            filter: noun,
        })));
        Some(each)
    }
    fn entered_under(what: &Objects, under: &Player) -> Objects {
        let mut o = what.clone();
        o.filter
            .posts
            .push(Post::EnteredUnderThisTurn(under.clone()));
        o
    }
    let mut a = a.clone();
    crate::walk::Walk::walk(&mut a, &mut Said(None));
    if let Some(es) = a.effects_mut() {
        crate::ast::each_player_creates_said(es);
    }
    out(|o| ability_into(o, &a))
}

/// One line of a card: its ability, and whether the line continues a
/// spell's instructions from the paragraph before it, which licenses an
/// opening "Then" ([then-paragraph]).
pub fn paragraph(a: &Ability, continues: bool) -> Out {
    // Each binder said where the text first says it ([binders]).
    let a = &crate::binders::inline(a);
    match a {
        Ability::Spell(_) if continues => out(|o| {
            syn::then_paragraph(o);
            o.add(ability(a));
        }),
        Ability::Labelled {
            label,
            ability: inner,
        } if continues && matches!(**inner, Ability::Spell(_)) => out(|o| {
            o.w(label);
            o.tok(Tok::Dash);
            syn::then_paragraph(o);
            o.add(ability(inner));
        }),
        _ => ability(a),
    }
}

fn ability_into(o: &mut Out, a: &Ability) {
    let cx = Cx::default();
    match a {
        // `ability` said its binders where the text first says them.
        Ability::Let { ability, .. } => ability_into(o, ability),
        Ability::Where { x, ability } => ability_into(o, &crate::ast::where_inside(x, ability)),
        Ability::KeywordLimits {
            keyword: k,
            limits: ls,
        } => {
            keyword(o, k);
            o.tok(Tok::Period);
            limits(o, ls, false);
        }
        Ability::Keywords(ks) => {
            for (i, k) in ks.iter().enumerate() {
                let protection_objects = |k: &Keyword| {
                    k.name == "protection" && matches!(k.param, Some(KeywordParam::Objects(_)))
                };
                match (i, &k.param) {
                    (0, _) => keyword(o, k),
                    // "protection from spells and from permanents …": two
                    // protection abilities said as one (CR 702.16g).
                    (_, Some(KeywordParam::Objects(x)))
                        if protection_objects(k) && protection_objects(&ks[i - 1]) =>
                    {
                        let listed = out(|o| {
                            o.w(",");
                            keyword(o, k);
                        });
                        let and_from = out(|o| {
                            o.w("and from");
                            objects(o, x);
                        });
                        syn::and_from(o, listed, and_from);
                    }
                    _ => {
                        syn::keyword_separator(o);
                        keyword(o, k);
                    }
                }
            }
            syn::keyword_period(o);
        }
        Ability::Activated {
            cost,
            effect,
            limits: ls,
        } => {
            costs(o, cost);
            o.w(":");
            if let [Effect::ClassLevel(n)] = &effect[..] {
                o.w("level");
                syn::number(o, *n);
            } else {
                sentences(o, effect, &cx);
            }
            limits(o, ls, false);
        }
        Ability::Loyalty { change, effect } => {
            let cost = match change {
                Signed::N(0) => Tok::Num(0),
                s => Tok::Signed(*s),
            };
            let plain = out(|o| o.tok(cost.clone()));
            let bracketed = out(|o| {
                o.tok(Tok::Other('['));
                o.tok(cost.clone());
                o.tok(Tok::Other(']'));
            });
            syn::loyalty_cost(o, plain, bracketed);
            o.w(":");
            sentences(o, effect, &cx);
        }
        Ability::Triggered {
            trigger: t,
            effect,
            limits: ls,
        } => {
            trigger(o, t);
            o.w(",");
            match again(t, effect) {
                Some(name) => {
                    o.w(name);
                    syn::an_additional_time(o);
                    o.tok(Tok::Period);
                }
                None => sentences(o, effect, &cx),
            }
            limits(o, ls, true);
        }
        Ability::Static(ss) => statics(o, ss),
        Ability::OpeningHandAction(OpeningHandAction::AnyTimeCouldMulligan(then)) => {
            o.w("any time you could mulligan and");
            syn::this_card(o, out(|o| o.w("it")));
            o.w("is in your hand, you may");
            clauses(o, then, &Cx::default());
            o.tok(Tok::Period);
        }
        Ability::OpeningHandAction(OpeningHandAction::Reveal(then)) => {
            o.w("you may reveal");
            syn::this_card(o, out(|o| o.w("it")));
            o.w("from your opening hand. if you do,");
            clauses(o, then, &Cx::default());
            o.tok(Tok::Period);
        }
        Ability::OpeningHandAction(OpeningHandAction::BeginOnBattlefield {
            not_starting_player,
            counters,
            if_you_do,
        }) => {
            o.w("if");
            syn::this_card(o, out(|o| o.w("it")));
            o.w("is in your opening hand");
            if *not_starting_player {
                o.w("and you're not the starting player");
            }
            o.w(", you may begin the game with");
            syn::this_card(o, out(|o| o.w("it")));
            o.w("on the battlefield");
            if let Some((n, kind)) = counters {
                o.w("with");
                amount_a(o, n);
                counter_noun(o, kind, amount_num(n));
                o.w("on it");
            }
            o.tok(Tok::Period);
            if !if_you_do.is_empty() {
                o.w("if you do,");
                clauses(o, if_you_do, &Cx::default());
                o.tok(Tok::Period);
            }
        }
        Ability::Spell(es) => sentences(o, es, &cx),
        Ability::Spree { cost, effect } => {
            o.tok(Tok::Other('+'));
            mana(o, cost);
            o.tok(Tok::Dash);
            sentences(o, effect, &cx);
        }
        Ability::PawprintWorth(worth) => {
            o.w("choose up to");
            syn::number(o, *worth);
            o.tok(Tok::Sym("P".into()));
            o.w("worth of modes. you may choose the same mode more than once.");
        }
        Ability::PawprintMode { pawprints, effect } => {
            for _ in 0..*pawprints {
                o.tok(Tok::Sym("P".into()));
            }
            o.tok(Tok::Dash);
            sentences(o, effect, &cx);
        }
        Ability::LevelHeader { from, to } => {
            o.w("level");
            o.tok(Tok::Num(*from));
            match to {
                Some(t) => o.tok(Tok::Signed(Signed::N(-(*t as i32)))),
                None => o.tok(Tok::Other('+')),
            }
        }
        Ability::LevelPt(pt) => o.tok(Tok::Pt(*pt)),
        Ability::Chapter { chapters, effect } => {
            for (i, c) in chapters.iter().enumerate() {
                if i > 0 {
                    o.w(",");
                }
                o.w(["i", "ii", "iii", "iv", "v", "vi"][*c as usize - 1]);
            }
            o.tok(Tok::Dash);
            sentences_in_mode(o, effect, &cx);
        }
        Ability::Station { at_least, ability } => {
            o.tok(Tok::Num(*at_least));
            o.tok(Tok::Other('+'));
            o.tok(Tok::Other('|'));
            ability_into(o, ability);
        }
        Ability::DieRow { from, to, effect } => {
            o.tok(Tok::Num(*from));
            match to {
                None => o.tok(Tok::Other('+')),
                Some(t) if t == from => {}
                Some(t) => {
                    o.tok(Tok::Dash);
                    o.tok(Tok::Num(*t));
                }
            }
            o.tok(Tok::Other('|'));
            sentences_in_mode(o, effect, &Cx::default());
        }
        Ability::Harnessed(a) => {
            o.tok(Tok::Other('∞'));
            o.tok(Tok::Dash);
            ability_into(o, a);
        }
        Ability::KeywordOn {
            keyword,
            ability: a,
        } => {
            o.w(match keyword {
                Prefix::MaxSpeed => "max speed",
                Prefix::PowerUp => "power-up",
                Prefix::Exhaust => "exhaust",
                Prefix::Boast => "boast",
                Prefix::Forecast => "forecast",
                Prefix::Solved => "solved",
            });
            o.tok(Tok::Dash);
            ability_into(o, a);
        }
        Ability::ToSolve(c) => {
            o.w("to solve");
            o.tok(Tok::Dash);
            condition(o, c);
            o.tok(Tok::Period);
        }
        Ability::Labelled { label, ability } => {
            o.w(label);
            o.tok(Tok::Dash);
            ability_into(o, ability);
        }
        Ability::Anchored { what, options } => {
            o.w("as");
            objects(o, what);
            o.w("enters, choose");
            for (i, a) in options.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                o.w(&a.word);
            }
            o.tok(Tok::Period);
            for a in options {
                o.tok(Tok::Bullet);
                o.w(&a.word);
                o.tok(Tok::Dash);
                ability_into(o, &a.ability);
            }
        }
        Ability::Tiered(modes) => {
            o.w("tiered");
            for m in modes {
                o.tok(Tok::Bullet);
                o.w(&m.label);
                o.tok(Tok::Dash);
                mana(o, &m.cost);
                o.tok(Tok::Dash);
                sentences(o, &m.effect, &cx);
            }
        }
    }
}

/// "but only during their turn" after "Any player may activate this
/// ability": the activator's own turn or step, which the tree holds as the
/// ability controller's, "your" ([any-player-activates]).
fn activator_window(l: &Limit) -> Option<Out> {
    let said = match l {
        Limit::OnlyDuringYourTurn => "during their turn",
        Limit::OnlyDuringYourUpkeep => "during their upkeep",
        Limit::OnlyIf(Condition::InStep(Step::DrawStep(Whose::Yours))) => "during their draw step",
        Limit::OnlyIf(Condition::InStep(Step::Upkeep(Whose::EachTurns))) => {
            "during any upkeep step"
        }
        _ => return None,
    };
    Some(out(|o| o.w(said)))
}

fn limits(o: &mut Out, ls: &[Limit], triggered: bool) {
    let mut i = 0;
    while i < ls.len() {
        let l = &ls[i];
        i += 1;
        // "Any player may activate this ability but only as a sorcery.": the
        // activation limits after it said in its sentence.
        if *l == Limit::AnyPlayerMayActivate {
            o.w("any player may activate this ability");
            if let Some(first) = ls
                .get(i)
                .and_then(|l| activator_window(l).or_else(|| activate_only(l, triggered)))
            {
                o.w("but only");
                o.add(first);
                i += 1;
                while let Some(next) = ls.get(i).and_then(|l| activate_only(l, triggered)) {
                    syn::only_again(o, next);
                    i += 1;
                }
            }
            o.tok(Tok::Period);
            continue;
        }
        // "Activate only if … and only once each turn.": "activate only"
        // said once for the limits after it.
        if let Some(first) = activate_only(l, triggered) {
            if matches!(l, Limit::TimesPerTurn(_))
                && ls
                    .get(i)
                    .and_then(|l| activate_only(l, triggered))
                    .is_none()
            {
                syn::activate_only_or_no_more_than(o);
            } else {
                o.w("activate only");
            }
            o.add(first);
            while let Some(next) = ls.get(i).and_then(|l| activate_only(l, triggered)) {
                syn::only_again(o, next);
                i += 1;
            }
            o.tok(Tok::Period);
            continue;
        }
        match l {
            Limit::SorcerySpeed
            | Limit::InstantSpeed
            | Limit::Once
            | Limit::OnlyDuringYourTurn
            | Limit::OnlyDuringYourUpkeep
            | Limit::OnlyIf(_)
            | Limit::AnyPlayerMayActivate => unreachable!("an activation limit"),
            Limit::TimesPerTurn(n) => {
                o.w("this ability triggers only");
                syn::times(o, *n);
                o.w("each turn");
            }
            Limit::CostChange {
                by,
                less,
                per,
                cond,
            } => {
                o.w("this ability costs");
                mana(o, by);
                o.w(if *less { "less" } else { "more" });
                o.w("to activate");
                match per {
                    Some(x) if *by == Mana(vec!["X".into()]) => {
                        o.w(", where x is");
                        measure(o, x);
                    }
                    Some(Amount::CountOf(x)) => {
                        o.w("for each");
                        each_objects(o, x);
                    }
                    Some(Amount::NumberOfBasicLandTypes(x)) => {
                        o.w("for each basic land type among");
                        objects(o, x);
                    }
                    Some(Amount::NumberOfCardTypes(x)) => {
                        o.w("for each card type among");
                        objects(o, x);
                    }
                    Some(Amount::NumberOfCreatureTypes(x)) => {
                        o.w("for each creature type among");
                        objects(o, x);
                    }
                    Some(Amount::NumberOfColors(p)) => {
                        o.w("for each color of");
                        if let Palette::ColorsOf(x) = &**p {
                            objects(o, x);
                        }
                    }
                    Some(a) => {
                        o.w("for each");
                        measure(o, a);
                    }
                    None => {}
                }
                if let Some(c) = cond {
                    o.w("if");
                    condition(o, c);
                }
            }
            Limit::SpendOnlyManaOf(pal) => {
                o.w("spend only mana of");
                palette_named(o, pal);
                o.w("to activate this ability");
            }
            Limit::DoOnlyOncePerTurn => o.w("do this only once each turn"),
            Limit::X(x) => x_limit(o, x),
            Limit::CantBeCopied => {
                o.w("this ability can't be copied");
                // "This ability can't be copied and X can't be 0.": one sentence.
                if let Some(Limit::X(x)) = ls.get(i) {
                    o.w("and");
                    x_limit(o, x);
                    i += 1;
                }
            }
        }
        o.tok(Tok::Period);
    }
}

/// "X can't be 0", "X can't be greater than …".
fn x_limit(o: &mut Out, x: &XLimit) {
    o.w("x can't be");
    match x {
        XLimit::NotZero => syn::number(o, 0),
        XLimit::AtMost(n) => {
            o.w("greater than");
            measure(o, n);
        }
    }
}

/// What a limit says after "activate only", if it is one.
fn activate_only(l: &Limit, triggered: bool) -> Option<Out> {
    Some(out(|o| match l {
        Limit::SorcerySpeed => o.w("as a sorcery"),
        Limit::InstantSpeed => o.w("as an instant"),
        Limit::TimesPerTurn(n) if !triggered => {
            syn::times(o, *n);
            o.w("each turn");
        }
        Limit::Once => o.w("once"),
        Limit::OnlyDuringYourTurn => o.w("during your turn"),
        Limit::OnlyDuringYourUpkeep => o.w("during your upkeep"),
        // A window ("during combat") is said by the guard itself; any
        // other condition after "if".
        Limit::OnlyIf(c) if !window(o, c, true) => {
            o.w("if");
            condition(o, c);
        }
        _ => {}
    }))
    .filter(|x| !x.0.is_empty())
}

/// The words for a point within a combat are a turn point's.
fn combat_turn_point(t: &CombatPoint) -> TurnPoint {
    match t {
        CombatPoint::AttackersDeclared => TurnPoint::AttackersDeclared,
        CombatPoint::BlockersDeclared => TurnPoint::BlockersDeclared,
        CombatPoint::CombatDamageStep => TurnPoint::CombatDamageStep,
    }
}

/// A window of the turn after "only": "during combat before blockers are
/// declared" ([cast-only]). False, saying nothing, for any other
/// condition.
fn window(o: &mut Out, c: &Condition, first: bool) -> bool {
    let point = |o: &mut Out, t: &TurnPoint| match t {
        TurnPoint::Combat => o.w("combat"),
        TurnPoint::AttackersDeclared => o.w("attackers are declared"),
        TurnPoint::BlockersDeclared => o.w("blockers are declared"),
        TurnPoint::CombatDamageStep => o.w("the combat damage step"),
    };
    let lead = if first { "during" } else { "on" };
    match c {
        Condition::ItsYourTurn => o.w(&format!("{lead} your turn")),
        Condition::OpponentsTurn => o.w(&format!("{lead} an opponent's turn")),
        Condition::DuringCombat if first => o.w("during combat"),
        Condition::InStep(
            s @ (Step::Upkeep(Whose::Yours)
            | Step::EndStep(Whose::Yours)
            | Step::DeclareAttackers(Whose::The | Whose::Yours)
            | Step::DeclareBlockers(Whose::The | Whose::Yours)),
        ) if first => {
            o.w("during");
            step(o, s);
        }
        Condition::Before(t) => {
            o.w("before");
            point(o, t);
        }
        Condition::After(t) => {
            o.w("after");
            point(o, t);
        }
        Condition::BeforeThisCombat(t) => {
            o.w("before");
            point(o, &combat_turn_point(t));
        }
        Condition::AfterThisCombat(t) => {
            o.w("after");
            point(o, &combat_turn_point(t));
        }
        Condition::And(parts) if first && parts.len() > 1 => {
            let mut said = Out::default();
            for (i, part) in parts.iter().enumerate() {
                // "during your turn, before attackers are declared".
                if i == 1
                    && matches!(
                        part,
                        Condition::Before(_)
                            | Condition::After(_)
                            | Condition::BeforeThisCombat(_)
                            | Condition::AfterThisCombat(_)
                    )
                    && matches!(
                        parts[i - 1],
                        Condition::ItsYourTurn | Condition::OpponentsTurn
                    )
                {
                    said.w(",");
                }
                if !window(&mut said, part, i == 0) {
                    return false;
                }
            }
            o.add(said);
        }
        Condition::Or(parts) if first && parts.len() == 2 => {
            let mut said = Out::default();
            for (i, part) in parts.iter().enumerate() {
                if i > 0 {
                    said.w("or");
                }
                if !window(&mut said, part, true) {
                    return false;
                }
            }
            o.add(said);
        }
        _ => return false,
    }
    true
}

/// "spend [colorless] mana as though it were mana of any color [to …]"
/// ([spend-mana-of-type]).
fn spend_as_any_color(o: &mut Out, mana: Option<Color>, uses: &[SpendUse]) {
    o.w("spend");
    if let Some(c) = mana {
        o.w(color_name(c));
    }
    o.w("mana as though it were mana of any color");
    spend_uses(o, uses);
}

fn spend_uses(o: &mut Out, uses: &[SpendUse]) {
    for (i, u) in uses.iter().enumerate() {
        if let [SpendUse::Cast(_), SpendUse::ActivateAbilityOf(_)] = uses {
            if i == 1 {
                syn::spend_cast_and_activate(o);
            }
        } else if i > 0 {
            o.w("or");
        }
        if let SpendUse::CastOrActivate(_) = u {
            o.w("to cast a spell or activate an ability");
            continue;
        }
        if *u == SpendUse::GenericCosts {
            o.w("to pay generic mana costs");
            continue;
        }
        if *u == SpendUse::CostsWithX {
            o.w("on costs that contain");
            o.tok(Tok::Sym("X".into()));
            continue;
        }
        // [spend-special-uses]: "to" said once after "or".
        let special = |o: &mut Out| match u {
            SpendUse::ActivateKeyword(k) => {
                o.w("activate");
                syn::an_ability_named(o, ability_kind_word(*k));
            }
            SpendUse::CumulativeUpkeep => o.w("pay cumulative upkeep costs"),
            SpendUse::TurnFaceUp(x) => {
                o.w("turn");
                objects(o, x);
                o.w("face up");
            }
            // Foretelling exiles the card from where it is (CR 702.143a).
            SpendUse::Foretell(x) => {
                o.w("foretell");
                zone_from(true, || objects(o, x));
            }
            _ => {}
        };
        if matches!(
            u,
            SpendUse::ActivateKeyword(_)
                | SpendUse::CumulativeUpkeep
                | SpendUse::TurnFaceUp(_)
                | SpendUse::Foretell(_)
        ) {
            let with_to = out(|o| {
                o.w("to");
                special(o);
            });
            if i > 0 {
                syn::gapped(o, with_to, out(special));
            } else {
                o.add(with_to);
            }
            continue;
        }
        // "to cast creature spells or activate abilities of creatures":
        // "to" said once for both.
        let verb = match u {
            SpendUse::Cast(_) => "cast",
            SpendUse::ActivateAbilityOf(_)
            | SpendUse::ActivateAny
            | SpendUse::CostsWithX
            | SpendUse::GenericCosts
            | SpendUse::CastOrActivate(_)
            | SpendUse::ActivateKeyword(_)
            | SpendUse::CumulativeUpkeep
            | SpendUse::TurnFaceUp(_)
            | SpendUse::Foretell(_) => "activate",
        };
        if let (0, SpendUse::ActivateAbilityOf(x)) = (i, u) {
            let activate = out(|o| {
                o.w("to activate");
                syn::an_ability_of(o);
                objects(o, x);
            });
            let pay = out(|o| {
                o.w("to pay the activation costs of");
                possessive_of(o, x);
                o.w("abilities");
            });
            syn::activation_costs(o, activate, pay);
            continue;
        }
        let with_to = out(|o| o.w(&format!("to {verb}")));
        if i > 0 {
            syn::gapped(o, with_to, out(|o| o.w(verb)));
        } else {
            o.add(with_to);
        }
        match u {
            SpendUse::Cast(x) => objects(o, x),
            SpendUse::ActivateAbilityOf(x) => {
                syn::an_ability_of(o);
                objects(o, x);
            }
            SpendUse::ActivateAny => syn::an_ability(o),
            SpendUse::CostsWithX
            | SpendUse::GenericCosts
            | SpendUse::CastOrActivate(_)
            | SpendUse::ActivateKeyword(_)
            | SpendUse::CumulativeUpkeep
            | SpendUse::TurnFaceUp(_)
            | SpendUse::Foretell(_) => {}
        }
    }
}

// ---------------------------------------------------------------- keywords

fn keyword(o: &mut Out, k: &Keyword) {
    match &k.param {
        Some(KeywordParam::Colors(cs))
            if (k.name == "protection" || k.name == "hexproof")
                && cs[..]
                    == [
                        Color::White,
                        Color::Blue,
                        Color::Black,
                        Color::Red,
                        Color::Green,
                    ] =>
        {
            let each = out(|o| {
                o.w(&k.name);
                o.w("from each color");
            });
            let listed = out(|o| {
                o.w(&k.name);
                o.w("from");
                for (i, c) in cs.iter().enumerate() {
                    if i > 0 {
                        o.w(if i + 1 == cs.len() {
                            "and from"
                        } else {
                            ", from"
                        });
                    }
                    o.w(color_name(*c));
                }
            });
            syn::each_color(o, each, listed);
        }
        Some(KeywordParam::Colors(cs)) if k.name == "protection" || k.name == "hexproof" => {
            o.w(&k.name);
            o.w("from");
            for (i, c) in cs.iter().enumerate() {
                if i > 0 {
                    o.w(if i + 1 == cs.len() {
                        "and from"
                    } else {
                        ", from"
                    });
                }
                o.w(color_name(*c));
            }
        }
        Some(KeywordParam::PartnerWith(name)) => {
            o.w("partner with");
            o.w(name);
        }
        Some(KeywordParam::PartnerText(t)) => {
            o.w("partner");
            o.tok(Tok::Dash);
            o.w(t.text());
        }
        Some(KeywordParam::Prototype { cost, pt }) => {
            o.w(&k.name);
            mana(o, cost);
            o.tok(Tok::Dash);
            o.tok(Tok::Pt(*pt));
        }
        Some(KeywordParam::ColorsNotIn(_)) => {
            o.w("protection from each color that's not in your commander's color identity")
        }
        // "protection from the chosen color", "hexproof from that color".
        // [colors-among]: "protection from each color among permanents you
        // control".
        Some(KeywordParam::Color(Palette::ColorsOf(x))) if x.quant == Quant::Plural => {
            o.w(&k.name);
            o.w("from each color among");
            objects(o, x);
        }
        Some(KeywordParam::Color(pal)) => {
            o.w(&k.name);
            o.w(match pal {
                Palette::Chosen => "from the chosen color",
                Palette::That => "from that color",
                Palette::ColorsOf(_) => "from each of its colors",
                _ => "from the color of your choice",
            });
        }
        Some(KeywordParam::Player(who)) => {
            o.w(&k.name);
            o.w("from");
            match who {
                Player::Chosen => o.w("the chosen player"),
                Player::EachOpponent => o.w("each of your opponents"),
                _ => player(o, who),
            }
        }
        // "hexproof from instants" (CR 702.11d) ([hexproof-from-quality]).
        Some(KeywordParam::Objects(x)) if k.name == "hexproof" => {
            o.w("hexproof from");
            objects(o, x);
        }
        Some(KeywordParam::Objects(x)) if k.name == "protection" => {
            o.w("protection from");
            let chosen = |post: Post| Filter {
                posts: vec![post],
                ..Filter::default()
            };
            if x.quant == Quant::All && x.filter == Filter::default() {
                o.w("everything");
            } else if x.quant == Quant::All && x.filter == chosen(Post::WithChosenName) {
                o.w("the chosen card name");
            } else if x.quant == Quant::All && x.filter == chosen(Post::OfChosenType) {
                o.w("the chosen card type");
            } else if x.quant == Quant::All
                && x.filter
                    == chosen(Post::OfTypeOfChoice {
                        set: TypeChoice::Card,
                        who: Player::You,
                    })
            {
                o.w("the card type of your choice");
            } else {
                objects(o, x);
            }
        }
        Some(KeywordParam::NCost { n, cost: c }) => {
            o.w(&k.name);
            amount(o, n);
            o.tok(Tok::Dash);
            costs(o, c);
        }
        Some(KeywordParam::EitherOrBoth(v)) => {
            o.w(&k.name);
            for (i, m) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and/or");
                }
                mana(o, m);
            }
        }
        Some(KeywordParam::Condition(c)) => {
            o.w(&k.name);
            o.tok(Tok::Dash);
            condition(o, c);
        }
        Some(KeywordParam::Gift(g)) => {
            o.w("gift");
            match g {
                Gift::Card => o.w("a card"),
                Gift::ExtraTurn => o.w("an extra turn"),
                Gift::Token { tapped, named } => {
                    o.w("a");
                    if *tapped {
                        o.w("tapped");
                    }
                    o.w(named);
                }
            }
        }
        Some(KeywordParam::Splice { onto, cost }) => {
            o.w(&k.name);
            o.w("onto");
            filter(o, onto, Num::Sg);
            keyword_cost(o, cost);
        }
        Some(KeywordParam::QualityN { quality, n }) => {
            o.w(&k.name);
            filter(o, quality, Num::Sg);
            amount(o, n);
        }
        Some(KeywordParam::CostFor { what, cost }) => {
            o.w(&k.name);
            if k.name == "craft" {
                o.w("with");
                if what.quant == Quant::One {
                    filter(o, &what.filter, Num::Sg);
                } else {
                    each_objects(o, what);
                }
            } else {
                each_objects(o, what);
            }
            keyword_cost(o, cost);
        }
        Some(KeywordParam::Cost(c)) => {
            o.w(&k.name);
            keyword_cost(o, c);
        }
        // "Firebending X, where X is this creature's power".
        Some(KeywordParam::N(n)) if is_measure(n) => {
            o.w(&k.name);
            o.w("x, where x is");
            measure(o, n);
        }
        Some(KeywordParam::N(n)) => {
            o.w(&k.name);
            amount(o, n);
        }
        Some(KeywordParam::Objects(x)) => {
            o.w(&k.name);
            match k.name.as_str() {
                "affinity" => o.w("for"),
                "enchant" | "equip" => {
                    each_objects(o, x);
                    return;
                }
                // "bands with other legendary creatures" ([bands-with-other]).
                "champion" | "bands with other" => {}
                _ => o.w("from"),
            }
            objects(o, x);
        }

        Some(KeywordParam::Colors(_)) | None => o.w(&k.name),
    }
}

/// A keyword's cost: mana alone follows the name, anything else a dash.
fn keyword_cost(o: &mut Out, c: &[Cost]) {
    match c {
        [Cost::Mana(m)] => mana(o, m),
        _ => {
            o.tok(Tok::Dash);
            costs(o, c);
            syn::keyword_period(o);
        }
    }
}

fn keyword_list(o: &mut Out, ks: &[Keyword]) {
    for (i, k) in ks.iter().enumerate() {
        if i > 0 {
            o.w(match (i + 1 == ks.len(), ks.len()) {
                (true, 2) => "and",
                (true, _) => ", and",
                _ => ",",
            });
        }
        keyword(o, k);
    }
}

fn quoted(o: &mut Out, a: &Ability) {
    o.tok(Tok::Quote);
    let mut inner = ability(a);
    // `with "{T}: Add {C}" and loses …`: a quoted ability's last sentence
    // may end at its closing quote, as `end_sentence` reads.
    optional_final_period(&mut inner.0);
    o.add(inner);
    o.tok(Tok::Quote);
}

/// A quoted ability that ends a list's item with the list's comma inside
/// its closing quote: `indestructible, "…," and equip {0}`.
fn quoted_with_comma(o: &mut Out, a: &Ability) {
    fn to_comma(ps: &mut [Piece]) {
        match ps.last_mut() {
            Some(Piece::Alt(alts)) => alts.iter_mut().for_each(|a| to_comma(a)),
            Some(Piece::Toks(ts)) if ts.last() == Some(&Tok::Period) => {
                *ts.last_mut().expect("checked") = Tok::Comma;
            }
            _ => {}
        }
    }
    o.tok(Tok::Quote);
    let mut inner = ability(a);
    to_comma(&mut inner.0);
    o.add(inner);
    o.tok(Tok::Quote);
}

fn optional_final_period(ps: &mut Vec<Piece>) {
    match ps.last_mut() {
        Some(Piece::Alt(alts)) => {
            for a in alts {
                optional_final_period(a);
            }
        }
        Some(Piece::Toks(ts)) if ts.last() == Some(&Tok::Period) => {
            ts.pop();
            if ts.is_empty() {
                ps.pop();
            }
            let mut o = Out(std::mem::take(ps));
            syn::quoted_last_stop(&mut o);
            *ps = o.0;
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- costs

fn mana(o: &mut Out, m: &Mana) {
    for s in &m.0 {
        o.tok(Tok::Sym(s.clone()));
    }
}

fn costs(o: &mut Out, cs: &[Cost]) {
    let mut i = 0;
    while i < cs.len() {
        if i > 0 {
            syn::cost_sep(o);
        }
        // "Exile this Vehicle and four other artifact creatures you
        // control": one verb for the card and the others.
        match (&cs[i], cs.get(i + 1)) {
            (Cost::Exile(a), Some(Cost::Exile(b)))
            | (Cost::Sacrifice(a), Some(Cost::Sacrifice(b)))
                if a.quant == Quant::SelfRef =>
            {
                let both = out(|o| {
                    cost(o, &cs[i]);
                    o.w("and");
                    objects(o, b);
                });
                let each = out(|o| {
                    cost(o, &cs[i]);
                    syn::cost_sep(o);
                    cost(o, &cs[i + 1]);
                });
                syn::gapped(o, each, both);
                i += 2;
            }
            (c, _) => {
                cost(o, c);
                i += 1;
            }
        }
    }
}

/// A cost said in a sentence, where mana takes the verb a cost before a
/// colon leaves out: "you may pay {B} rather than pay …", "pay 5 life or
/// pay {2}".
fn costs_said(o: &mut Out, cs: &[Cost]) {
    let mut i = 0;
    while i < cs.len() {
        if i > 0 {
            syn::cost_sep(o);
        }
        // "discard an Island card and another card": one verb over a
        // discard and a second of a card other than the first
        // ([discard-and-another]).
        if let (Cost::Discard(a), Some(Cost::Discard(b))) = (&cs[i], cs.get(i + 1)) {
            if a.quant == Quant::One
                && b.quant == Quant::One
                && b.filter
                    .alts
                    .iter()
                    .any(|g| matches!(g.first(), Some(Adj::OtherThan(_))))
            {
                o.w("discard");
                objects(o, a);
                o.w("and");
                objects(o, b);
                i += 2;
                continue;
            }
        }
        cost_said(o, &cs[i]);
        i += 1;
    }
}

/// "by paying {3}{R} and exiling four other cards from your graveyard
/// rather than paying its mana cost": a cast's costs said with gerunds.
fn by_paying(o: &mut Out, cs: &[Cost], rather: bool) {
    o.w("by");
    for (i, c) in cs.iter().enumerate() {
        if i > 0 {
            syn::cost_sep(o);
        }
        if matches!(c, Cost::Energy(_)) {
            o.w("paying");
            cost(o, c);
            continue;
        }
        let mut said = out(|o| cost_said(o, c));
        if let Some(Piece::Toks(t)) = said.0.first_mut() {
            if let Some(Tok::Word(w)) = t.first_mut() {
                let ing = match w.as_str() {
                    "pay" => "paying",
                    "exile" => "exiling",
                    "sacrifice" => "sacrificing",
                    "discard" => "discarding",
                    "tap" => "tapping",
                    "remove" => "removing",
                    _ => "",
                };
                if !ing.is_empty() {
                    *w = ing.to_string();
                }
            }
        }
        o.add(said);
    }
    syn::paying_tail(o, rather);
}

/// [pay-repeatedly]: "any number of times", "up to three times".
fn times_paid(o: &mut Out, max: Option<u32>) {
    match max {
        None => o.w("any number of times"),
        Some(n) => {
            o.w("up to");
            syn::number(o, n);
            o.w("times");
        }
    }
}

/// "You may pay {G} up to three times": the may and its repeated payment,
/// which a following "when you do" names ([paid-one-or-more-times]).
fn pays_repeatedly(e: &Effect) -> bool {
    matches!(e, Effect::May { then, .. }
        if matches!(&then[..], [Effect::Pay { cost, .. }] if matches!(&cost[..], [Cost::Repeatedly { .. }])))
}

fn cost_said(o: &mut Out, c: &Cost) {
    match c {
        Cost::Mana(m) => {
            o.w("pay");
            mana(o, m);
        }
        Cost::OneOf(v) => {
            for (i, c) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                cost_said(o, c);
            }
        }
        c => cost(o, c),
    }
}

fn cost(o: &mut Out, c: &Cost) {
    // "Exile this card from your graveyard", "reveal a Dinosaur card from
    // your hand": a cost that takes its objects out of a zone.
    let moves = match c {
        Cost::Reveal(x) => reveals_from(x),
        c => matches!(c, Cost::Exile(_) | Cost::ReturnToHand(_)),
    };
    zone_from(moves, || cost_one(o, c))
}

fn cost_one(o: &mut Out, c: &Cost) {
    match c {
        Cost::Mana(m) if m.0.len() == 2 && m.0[0] == m.0[1] => syn::twice_mana(o, m),
        Cost::Mana(m) => mana(o, m),
        Cost::Tap => o.tok(Tok::Sym("T".into())),
        Cost::Untap => o.tok(Tok::Sym("Q".into())),
        Cost::Sacrifice(x) => {
            o.w("sacrifice");
            objects(o, x);
        }
        Cost::Discard(x) => {
            o.w("discard");
            objects(o, x);
        }
        Cost::PayLife(n) if is_measure(n) => {
            o.w("pay life equal to");
            measure(o, n);
        }
        Cost::PayLife(n) => {
            o.w("pay");
            amount(o, n);
            o.w("life");
        }
        Cost::Exile(x) => {
            o.w("exile");
            objects(o, x);
        }
        Cost::RemoveCounters { n, kind, from } => {
            o.w("remove");
            match n {
                Amount::AnyAmount => o.w("any number of"),
                n => amount_a(o, n),
            }
            counter_noun(o, kind, amount_num(n));
            o.w("from");
            objects(o, from);
        }
        Cost::RemoveAllCountersOf { kind, from } => {
            o.w("remove all");
            counter_kind(o, kind);
            o.w("counters from");
            objects(o, from);
        }
        Cost::PutCounters { n, kind, on } => {
            o.w("put");
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
            o.w("on");
            objects(o, on);
        }
        // [cost-get-counters]
        Cost::GetCounters { n, kind } => {
            o.w("get");
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
        }
        Cost::TapUntapped(x) => {
            o.w("tap");
            objects(o, x);
        }
        Cost::ReturnToHand(x) => {
            o.w("return");
            objects(o, x);
            o.w("to");
            zone(o, &Zone::OwnersHand);
        }
        Cost::Energy(n) => {
            let bare = out(|o| {
                for _ in 0..*n {
                    o.tok(Tok::Sym("E".into()));
                }
            });
            let said = out(|o| {
                o.w("pay");
                o.add(bare.clone());
            });
            syn::pay(o, bare, said);
        }
        Cost::Reveal(x) => {
            o.w("reveal");
            objects(o, x);
        }
        Cost::Mill(n) => {
            o.w("mill");
            amount_a(o, n);
            o.noun("card", amount_num(n));
        }
        Cost::Exert(x) => {
            o.w("exert");
            objects(o, x);
        }
        Cost::ManaCostOf(x) => {
            possessive_of(o, x);
            o.w("mana cost");
        }
        Cost::ManaCostLess { of, less } => {
            possessive_of(o, of);
            o.w("mana cost reduced by");
            mana(o, less);
        }
        // "Equip—Pay {3} or discard a card.": a mana alternative is said
        // with its verb beside another cost's ([keyword-cost-or]).
        Cost::OneOf(v) => {
            for (i, c) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                match c {
                    Cost::Mana(_) => cost_said(o, c),
                    c => cost(o, c),
                }
            }
        }
        Cost::DiscardHand => o.w("discard your hand"),
        Cost::AmountOfMana(n) => {
            o.w("pay");
            amount(o, n);
            o.w("mana");
        }
        Cost::PayEnergy(n) => {
            o.w("pay");
            amount(o, n);
            o.tok(Tok::Sym("E".into()));
        }
        Cost::Repeatedly { cost, max } => {
            costs_said(o, cost);
            times_paid(o, *max);
        }
        Cost::Choose(c) => {
            o.w("choose");
            choice(o, c);
        }
        Cost::ManaTimes { n, mana: m } => {
            o.w("pay");
            amount(o, n);
            mana(o, m);
        }
        Cost::ManaPer { mana: m, per } => {
            mana(o, m);
            o.w("for each");
            each_objects(o, per);
        }
        Cost::Action { name, n } => {
            o.w(name);
            amount(o, n);
        }
        Cost::ActionMana { name, mana: m } => {
            o.w(name);
            mana(o, m);
        }
        Cost::RemoveCountersAmong { n, kind, among } => {
            o.w("remove");
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
            o.w("from among");
            objects(o, among);
        }
        Cost::ActionAlone(name) => o.w(name),
        Cost::PlayerGainsLife { who, n } => {
            subj(o, who, "gain", &Cx::default());
            life(o, n);
        }
        Cost::RemoveAnyCounters { n, from } => {
            o.w("remove");
            amount_a(o, n);
            o.noun("counter", amount_num(n));
            o.w("from");
            objects(o, from);
        }
        Cost::RemoveAnyCountersAmong { n, among } => {
            o.w("remove");
            amount_a(o, n);
            o.noun("counter", amount_num(n));
            o.w("from among");
            objects(o, among);
        }
        Cost::ActionOn { name, what } => {
            o.w(name);
            objects(o, what);
        }
    }
}

/// A counter's kind, a word or a printed `+1/+1`, then the noun.
fn counter_noun(o: &mut Out, kind: &CounterKind, n: Num) {
    if *kind == CounterKind::Chosen {
        o.noun("counter", n);
        o.w("of that kind");
        return;
    }
    if let CounterKind::OneOf(v) = kind {
        // "a +1/+1, first strike, or trample counter": three or more say
        // the noun once.
        if v.len() > 2 {
            for (i, k) in v.iter().enumerate() {
                if i > 0 {
                    o.tok(Tok::Comma);
                }
                if i + 1 == v.len() {
                    o.w("or");
                }
                counter_kind(o, k);
            }
            o.noun("counter", n);
            return;
        }
        // One counter: the article is already said before the first.
        for (i, k) in v.iter().enumerate() {
            if i > 0 {
                o.w("or");
                syn::one(o);
            }
            counter_kind(o, k);
            o.noun("counter", n);
        }
        return;
    }
    counter_kind(o, kind);
    o.noun("counter", n);
}

/// "poison counters", what a player holds ([player-has-counters]).
fn counters_held(o: &mut Out, kind: &CounterKind) {
    counter_kind(o, kind);
    o.w("counters");
}

fn counter_kind(o: &mut Out, kind: &CounterKind) {
    match kind {
        CounterKind::Pt(pt) => o.tok(Tok::Pt(*pt)),
        CounterKind::Named(w) => o.w(w),
        CounterKind::Chosen => o.w("of that kind"),
        CounterKind::OneOf(v) => {
            for (i, k) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                counter_kind(o, k);
            }
        }
    }
}

fn pt_text(pt: &Pt) -> String {
    CounterKind::Pt(*pt).text()
}

// ---------------------------------------------------------------- amounts

/// Amounts said before a noun: a number, X, "that many".
fn is_measure(a: &Amount) -> bool {
    match a {
        Amount::N(_)
        | Amount::AnyOf(_)
        | Amount::X
        | Amount::XOf(_)
        | Amount::ThatMany
        | Amount::Between(..)
        | Amount::AnyAmount => false,
        Amount::UpTo(a) | Amount::Twice(a) | Amount::Thrice(a) | Amount::Additional(a) => {
            is_measure(a)
        }
        Amount::Plus(a, _) => is_measure(a),
        _ => true,
    }
}

fn amount_num(a: &Amount) -> Num {
    match a {
        Amount::N(1) => Num::Sg,
        Amount::UpTo(a) | Amount::Additional(a) => amount_num(a),
        _ => Num::Pl,
    }
}

/// An amount names its objects where they are: "the number of cards in
/// your hand", even inside a zone-moving effect.
fn amount(o: &mut Out, a: &Amount) {
    zone_from(false, || amount_said(o, a))
}

fn amount_said(o: &mut Out, a: &Amount) {
    match a {
        Amount::AnyOf(v) => {
            for (i, x) in v.iter().enumerate() {
                if i > 0 && v.len() > 2 {
                    o.w(",");
                }
                if i + 1 == v.len() {
                    o.w("or");
                }
                amount(o, x);
            }
        }
        Amount::N(n) => syn::number(o, *n),
        Amount::X | Amount::XOf(_) => o.w("X"),
        Amount::XTurnedFaceUp => o.w("the value of X paid to turn this card face up"),
        Amount::ThatMany => syn::that_many(o),
        Amount::UpTo(a) => {
            o.w("up to");
            amount(o, a);
        }
        Amount::Twice(a) => {
            o.w("twice");
            amount(o, a);
        }
        Amount::Thrice(a) => {
            o.w("three times");
            amount(o, a);
        }
        Amount::Plus(a, k) => {
            amount(o, a);
            o.w("plus");
            syn::number(o, *k);
        }
        // "one or two", "one, two, or three".
        Amount::Between(a, b) => {
            for k in *a..=*b {
                if k > *a {
                    o.w(if k == *b {
                        if b - a > 1 {
                            ", or"
                        } else {
                            "or"
                        }
                    } else {
                        ","
                    });
                }
                syn::number(o, k);
            }
        }
        Amount::Additional(a) => {
            amount(o, a);
            o.w("additional");
        }
        Amount::AnyAmount => o.w("any amount of"),
        _ => measure(o, a),
    }
}

/// An amount where "a" means one.
fn amount_a(o: &mut Out, a: &Amount) {
    match a {
        Amount::N(1) => syn::one(o),
        Amount::Additional(n) if **n == Amount::N(1) => {
            syn::one(o);
            o.w("additional");
        }
        _ => amount(o, a),
    }
}

fn stat_name(s: Stat) -> &'static str {
    match s {
        Stat::Power => "power",
        Stat::Toughness => "toughness",
        Stat::ManaValue => "mana value",
        Stat::ManaSymbols(c) => mana_symbols_name(c),
        Stat::Life => "life",
    }
}

fn mana_symbols_name(c: Color) -> &'static str {
    match c {
        Color::White => "white mana symbols",
        Color::Blue => "blue mana symbols",
        Color::Black => "black mana symbols",
        Color::Red => "red mana symbols",
        Color::Green => "green mana symbols",
        Color::Colorless => "colorless mana symbols",
        Color::Multicolored => "multicolored mana symbols",
        Color::Monocolored => "monocolored mana symbols",
    }
}

/// What follows "equal to".
/// An amount said as a measure names its objects where they are, as
/// `amount` does.
/// "unspent green mana you have": the mana in a player's pool.
fn unspent_mana(o: &mut Out, who: &Player, color: &Option<Color>) {
    o.w("unspent");
    if let Some(c) = color {
        o.w(color_name(*c));
    }
    o.w("mana");
    player(o, who);
    o.verb("have", player_num(who));
}

fn measure(o: &mut Out, a: &Amount) {
    zone_from(false, || measure_said(o, a))
}

fn measure_said(o: &mut Out, a: &Amount) {
    match a {
        Amount::N(_)
        | Amount::AnyOf(_)
        | Amount::X
        | Amount::XOf(_)
        | Amount::XTurnedFaceUp
        | Amount::ThatMany
        | Amount::UpTo(_)
        | Amount::Twice(_)
        | Amount::Thrice(_)
        | Amount::Between(..)
        | Amount::Additional(_) => amount(o, a),
        Amount::DamagePrevented => o.w("the damage prevented this way"),
        // Said as `CountOf` by `ability`'s `Said`; here only when rendered
        // without it.
        Amount::EntriesThisTurn { what, under } => {
            let mut x = (**what).clone();
            x.filter
                .posts
                .push(Post::EnteredUnderThisTurn(under.clone()));
            measure(o, &Amount::CountOf(Box::new(x)));
        }
        Amount::Plus(m, k) => {
            let a = out(|o| measure(o, m));
            let b = out(|o| syn::number(o, *k));
            syn::sum(o, a, b);
        }
        // Read only after "draws"; said here as a sum for completeness.
        Amount::PlusEach(m, each) => {
            measure(o, m);
            o.w("plus one for each");
            each_time(o, each, false);
        }
        Amount::CountOf(x) => {
            o.w("the number of");
            objects(o, x);
            // Every player: "the number of players in the game".
            if x.quant == Quant::Plural
                && x.filter
                    == (Filter {
                        kind: Some(Noun::Player),
                        ..Filter::default()
                    })
            {
                o.w("in the game");
            }
        }
        Amount::PowerOf(x) | Amount::ToughnessOf(x) | Amount::ManaValueOf(x) => {
            let s = match a {
                Amount::PowerOf(_) => Stat::Power,
                Amount::ToughnessOf(_) => Stat::Toughness,
                _ => Stat::ManaValue,
            };
            if is_bare_antecedent(x) {
                possessive_of(o, x);
                o.w(stat_name(s));
            } else {
                // "the mana value of the exiled card", "the exiled card's
                // mana value".
                let of_form = out(|o| {
                    o.w("the");
                    o.w(stat_name(s));
                    o.w("of");
                    objects(o, x);
                });
                let s_form = out(|o| {
                    possessive_of(o, x);
                    o.w(stat_name(s));
                });
                syn::genitive(o, of_form, s_form);
            }
        }
        Amount::LifeTotal(p) => {
            whose(o, p);
            o.w("life total");
        }
        Amount::StartingLifeTotal(p) => {
            whose(o, p);
            o.w("starting life total");
        }
        Amount::MinimumDeckSize => o.w("the minimum deck size"),
        Amount::PartySize(p) => {
            o.w("the number of creatures in");
            whose(o, p);
            o.w("party");
        }
        Amount::NumberOfBasicLandTypes(x) => {
            o.w("the number of basic land types among");
            objects(o, x);
        }
        Amount::ColorsOfManaSpentToCast(x) => {
            o.w("the number of colors of mana spent to cast");
            objects(o, x);
        }
        Amount::LifeLost => o.w("the life lost this way"),
        Amount::Damage => o.w("the damage dealt this way"),
        Amount::ExcessDamage(to) => {
            let dealt = out(|o| {
                o.w("excess damage dealt");
                if let Some(x) = to {
                    o.w("to");
                    objects(o, x);
                }
                o.w("this way");
            });
            syn::excess_damage(o, dealt, to.is_none());
        }
        Amount::ManaSpentToCast(x) => {
            o.w("the amount of mana spent to cast");
            objects(o, x);
        }
        Amount::SnowManaSpentToCast(x) => {
            o.w("the amount of");
            o.tok(Tok::Sym("S".into()));
            o.w("spent to cast");
            objects(o, x);
        }
        Amount::MovedThisTurn(e) => {
            if let Event::PutInto { what, to, from } = &**e {
                o.w("the number of");
                objects(o, what);
                syn::that_were(o);
                o.w("put into");
                zone(o, to);
                o.w("from");
                zone(o, from);
                o.w("this turn");
            }
        }
        Amount::TimesThisGame(e) => {
            o.w("the number of times");
            done_this_game(o, e);
            o.w("this game");
        }
        Amount::TimesCastFrom { what, zone: z } => {
            o.w("the number of times");
            pronoun_or(
                o,
                what,
                |o| o.w("it's"),
                |o| {
                    objects(o, what);
                    o.w("has");
                },
            );
            o.w("been cast from");
            zone(o, z);
            o.w("this game");
        }
        // The grammar reads these only in a condition, which says them its
        // own way ("an opponent lost 2 or more life this turn").
        Amount::DifferentlyNamed(x) => {
            o.w("the number of differently named");
            objects(o, x);
        }
        Amount::CardsDrawnThisTurn(p) => {
            o.w("the number of cards");
            match p {
                Player::You => o.w("you've"),
                p => {
                    player(o, p);
                    o.w("has");
                }
            }
            o.w("drawn this turn");
        }
        Amount::LifeGainedThisTurn(p) | Amount::LifeLostThisTurn(p) => {
            let verb = if matches!(a, Amount::LifeGainedThisTurn(_)) {
                "gained"
            } else {
                "lost"
            };
            let theirs = out(|o| {
                syn::the_life(o);
                life_subject(o, p, verb);
                o.w("this turn");
            });
            // "the total life lost by all players this turn".
            let by = match p {
                Player::Each => Some("all players"),
                Player::EachOpponent => Some("your opponents"),
                _ => None,
            };
            match by {
                Some(by) => {
                    let total = out(|o| {
                        o.w("the total life");
                        o.w(verb);
                        o.w("by");
                        o.w(by);
                        o.w("this turn");
                    });
                    syn::total_life(o, theirs, total);
                }
                None => o.add(theirs),
            }
        }
        Amount::DamageDealtThisTurn(p) => {
            o.w("the damage");
            player(o, p);
            o.w("was dealt this turn");
        }
        Amount::RolledResults(Parity::Odd) => o.w("odd result"),
        Amount::RolledResults(Parity::Even) => o.w("even result"),
        Amount::Votes(w) => {
            o.w(w);
            o.w("vote");
        }
        // "the amount of unspent mana you have" ([unspent-mana-becomes]).
        Amount::UnspentMana { who, color } => {
            o.w("the amount of");
            unspent_mana(o, who, color);
        }
        Amount::TimesAttackedThisTurn(x) => {
            o.w("time");
            pronoun_or(o, x, syn::it_has, |o| {
                objects(o, x);
                o.w("has");
            });
            o.w("attacked this turn");
        }
        Amount::Greatest { stat, among } => {
            o.w("the greatest");
            o.w(stat_name(*stat));
            o.w("among");
            objects(o, among);
        }
        Amount::Least { stat, among } => {
            o.w("the least");
            o.w(stat_name(*stat));
            o.w("among");
            objects(o, among);
        }
        Amount::FewestOfAnyPlayer(x) => {
            o.w("the number of");
            let mut bare = (**x).clone();
            match bare.filter.posts.pop() {
                Some(Post::Controller(Player::That)) => {
                    objects(o, &bare);
                    o.w("controlled by the player who controls the fewest");
                }
                Some(Post::In(Zone::Hand(Player::That))) => {
                    objects(o, &bare);
                    o.w("in the hand of the player who has the fewest");
                }
                _ => objects(o, x),
            }
        }
        Amount::Devotion { who, to } => {
            whose(o, who);
            o.w("devotion to");
            palette_named(o, to);
        }
        Amount::NumberOfColors(pal) => {
            o.w("the number of colors");
            match &**pal {
                Palette::CommanderIdentity => {
                    o.w("in");
                    commander_identity(o);
                }
                Palette::ColorsOf(x) => {
                    o.w("among");
                    objects(o, x);
                }
                p => palette_named(o, p),
            }
        }
        Amount::GreatestDiscardedThisWay => {
            o.w("the greatest number of cards a player discarded this way")
        }
        Amount::TimesKicked => o.w("time it was kicked"),
        Amount::TimesCast { .. } => {
            o.w("the number of");
            each_time(o, a, true);
        }
        Amount::Total { stat, of } => {
            o.w("the total");
            o.w(stat_name(*stat));
            o.w("of");
            objects(o, of);
        }
        Amount::BasePowerOf(_) => {
            syn::its(o);
            o.w("base power");
        }
        Amount::NumberOfCardTypes(x) => {
            o.w("the number of card types among");
            objects(o, x);
        }
        Amount::NumberOfCreatureTypes(x) => {
            o.w("the number of creature types among");
            objects(o, x);
        }
        Amount::DifferentValuesAmong { stat, among } => {
            o.w("the number of different");
            o.w(match stat {
                Stat::ManaValue => "mana values",
                Stat::Power => "powers",
                Stat::Toughness => "toughnesses",
                Stat::ManaSymbols(c) => mana_symbols_name(*c),
                Stat::Life => "life totals",
            });
            o.w("among");
            objects(o, among);
        }
        Amount::DifferentNamesAmong(among) => {
            o.w("the number of different names among");
            objects(o, among);
        }
        Amount::DieResult => o.w("the result"),
        Amount::ThatDamage => syn::that_damage(o),
        Amount::Half { of, round_up } => {
            o.w("half");
            measure(o, of);
            rounded(o, *round_up);
        }
        Amount::Third { of, round_up } => {
            o.w("a third of");
            measure(o, of);
            rounded(o, *round_up);
        }
        Amount::HalfUnrounded(of) => {
            o.w("half");
            measure(o, of);
        }
        Amount::AnyAmount => o.w("any amount of"),
        Amount::EnergyPaidThisWay => {
            o.w("the amount of");
            o.tok(Tok::Sym("E".into()));
            o.w("paid this way");
        }
        Amount::ThatNumber => o.w("that number"),
        Amount::TheDifference => o.w("the difference"),
        Amount::Minus(a, b) => {
            measure(o, a);
            o.w("minus");
            measure(o, b);
        }
        Amount::Sum(a, b) => {
            measure(o, a);
            o.w("plus");
            measure(o, b);
        }
        Amount::Difference(a, b) => {
            o.w("the difference between");
            measure(o, a);
            o.w("and");
            let second = match &**b {
                Amount::PowerOf(_) => Some(Stat::Power),
                Amount::ToughnessOf(_) => Some(Stat::Toughness),
                Amount::ManaValueOf(_) => Some(Stat::ManaValue),
                _ => None,
            };
            let same = matches!(
                (&**a, &**b),
                (
                    Amount::PowerOf(x) | Amount::ToughnessOf(x) | Amount::ManaValueOf(x),
                    Amount::PowerOf(y) | Amount::ToughnessOf(y) | Amount::ManaValueOf(y),
                ) if x == y
            );
            match second {
                Some(s) if same => {
                    let bare = out(|o| o.w(stat_name(s)));
                    let its = out(|o| {
                        o.w("its");
                        o.w(stat_name(s));
                    });
                    syn::difference_same_object(o, bare, its);
                }
                _ => measure(o, b),
            }
        }
        Amount::NumberOfTargets(x) => {
            o.w("the number of targets");
            objects(o, x);
            o.w("has");
        }
        Amount::Every { n, of } => {
            syn::number(o, *n);
            objects(o, of);
        }
        Amount::Speed(p) => {
            whose(o, p);
            o.w("speed");
        }
    }
}

thread_local! {
    /// Set while an effect that takes its objects out of a zone says them,
    /// so a zone they are in is said "from" ("return target creature card
    /// from your graveyard"); anywhere else "in" ("the number of cards in
    /// your graveyard"). The tree holds the zone alone.
    static ZONE_FROM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set while `sentences` renders the form that says the rounding once
    /// at the end ("Round down each time."), so each half says none.
    static ROUND_LATER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The preposition before a zone an object is in, picked from what the
/// sentence does with the object, never a choice the round trip accepts
/// either way (supervisor, 2026-10-17): "from" for the object of a
/// zone-moving verb ("return target card from your graveyard", `ZONE_FROM`),
/// "in" otherwise ("the number of cards in your graveyard"). The tree holds
/// the zone alone, `Post::In`. Nothing is "in" outside the game or the
/// command zone.
fn in_or_from(o: &mut Out, z: &Zone) {
    let from = matches!(z, Zone::OutsideTheGame | Zone::CommandZone) || ZONE_FROM.with(|z| z.get());
    o.w(if from { "from" } else { "in" });
}

/// Runs `f` with `ZONE_FROM` set to `on`, then puts it back.
fn zone_from<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let was = ZONE_FROM.with(|z| z.replace(on));
    let r = f();
    ZONE_FROM.with(|z| z.set(was));
    r
}

/// The effects whose objects leave the zone they are named in: what they
/// exile, return, put, shuffle, cast or reveal is said "from" that zone.
fn moves_from_a_zone(e: &Effect) -> bool {
    // "exile a nonland card from their hand or the chosen creature until
    // …" (Cloak and Dagger): one verb for every option.
    if let Effect::Or(v) = e {
        return v.iter().all(moves_from_a_zone);
    }
    matches!(
        e,
        Effect::Exile(_)
            | Effect::ExileFaceDown(_)
            | Effect::ExileUntilLeaves { .. }
            | Effect::ExileUntil { .. }
            | Effect::ExileWithCounters { .. }
            | Effect::Move { .. }
            | Effect::ShuffleInto { .. }
            | Effect::ShuffleAllInto { .. }
            | Effect::ActionOn { .. }
            | Effect::Cast { .. }
            | Effect::CastPaying { .. }
            | Effect::Reveal { .. }
    ) && match e {
        Effect::Reveal { what, .. } => reveals_from(what),
        // "put the cards in your hand on the bottom of your library"
        // (Mindmoil), but "return that card from your graveyard" (Stitch
        // Together).
        Effect::Move { what, .. } => {
            !matches!(
                what.quant,
                Quant::Bound(_)
                    | Quant::Bounds(_)
                    | Quant::LinkedBound { .. }
                    | Quant::Unresolved(_)
            ) || !matches!(&what.filter.posts[..], [Post::In(Zone::Hand(_))])
        }
        // "manifest a card from your hand", "cloak a card from your hand".
        Effect::ActionOn { name, .. } => matches!(name.as_str(), "manifest" | "cloak"),
        _ => true,
    }
}

/// "reveal a Dragon card from your hand", "reveal any number of Dragon
/// cards from your hand", but "reveal any number of green cards in your
/// hand" (Scent of Ivy) and "reveal a white card in your hand" (Morph,
/// Watcher of the Roost): Oracle says a reveal of a card or any number of
/// cards described by their color alone "in" the hand, and so "any number
/// of cards in your hand" with no description at all (Phosphorescent
/// Feast; no card says it "from").
fn reveals_from(x: &Objects) -> bool {
    let by_color = !x.filter.alts.is_empty()
        && x.filter
            .alts
            .iter()
            .all(|a| matches!(&a[..], [Adj::Color(_)]));
    let undescribed = x.filter.alts.is_empty() && x.quant == Quant::AnyNumber;
    !(by_color && matches!(x.quant, Quant::AnyNumber | Quant::One) || undescribed)
}

/// ", rounded up", ", rounded down".
fn rounded(o: &mut Out, up: bool) {
    if ROUND_LATER.with(|r| r.get()) {
        return;
    }
    o.w(if up { ", rounded up" } else { ", rounded down" });
}

/// The rounding of every half the effects hold, in order.
fn halves(es: &[Effect]) -> Vec<bool> {
    struct H(Vec<bool>);
    impl crate::walk::Visitor for H {
        fn enter(&mut self, _o: &mut Objects) -> bool {
            true
        }
        fn amount(&mut self, a: &mut Amount) {
            if let Amount::Half { round_up, .. } | Amount::Third { round_up, .. } = a {
                self.0.push(*round_up);
            }
        }
    }
    use crate::walk::Walk;
    let mut h = H(Vec::new());
    for mut e in es.iter().cloned() {
        e.walk(&mut h);
    }
    h.0
}

/// What follows "for each": "time you've cast your commander from the
/// command zone this game", "time it's been cast from …", "time it was
/// kicked"; and after "the number of", the plural.
fn each_time(o: &mut Out, a: &Amount, plural: bool) {
    let time = if plural { "times" } else { "time" };
    match a {
        Amount::TimesCast { who, what, zone: z } => {
            o.w(time);
            o.w(match who {
                Player::You => "you've",
                _ => "they've",
            });
            o.w("cast");
            objects(o, what);
            o.w("from");
            zone(o, z);
            o.w("this game");
        }
        Amount::TimesCastFrom { zone: z, .. } => {
            o.w(time);
            o.w("it's been cast from");
            zone(o, z);
            o.w("this game");
        }
        _ => amount(o, a),
    }
}

/// "~'s", "target creature's", or "its" for an earlier noun.
fn possessive_of(o: &mut Out, x: &Objects) {
    pronoun_or(o, x, syn::its, |o| {
        objects(o, x);
        o.tok(Tok::Possessive);
    });
}

fn is_bare_antecedent(x: &Objects) -> bool {
    // A bare `Bounds` is whichever of its objects there is, said "it" as
    // `objects_plain` says it ([or-either-object]: "its controller" after
    // "Whenever enchanted creature attacks or blocks").
    matches!(
        x.quant,
        Quant::Unresolved(Hint::Antecedent) | Quant::Bounds(_)
    ) && x.filter == Filter::default()
}

/// The card itself with nothing more said, which the text may name or
/// refer back to.
fn is_bare_self(x: &Objects) -> bool {
    x.quant == Quant::SelfRef && x.filter == Filter::default()
}

/// Where English has a pronoun form: an earlier noun by pronoun, the card
/// itself by name or pronoun (`syn::the_card`), anything else by name.
fn pronoun_or(
    o: &mut Out,
    x: &Objects,
    pronoun: impl FnOnce(&mut Out),
    named: impl FnOnce(&mut Out),
) {
    if is_bare_antecedent(x) {
        pronoun(o);
    } else if is_bare_self(x) {
        let named = out(named);
        let pronoun = out(pronoun);
        syn::the_card(o, named, pronoun);
    } else {
        named(o);
    }
}

/// "from among the nonland permanents they control": a set its description
/// names in full, said with "the" or "all".
fn from_among(o: &mut Out, x: &Objects) {
    o.w("from among");
    if x.quant == Quant::All {
        let all = out(|o| objects(o, x));
        let the = out(|o| {
            o.w("the");
            filter(o, &x.filter, obj_num(x));
        });
        syn::all_or_the(o, all, the);
    } else {
        objects(o, x);
    }
}

// ---------------------------------------------------------------- players

fn damage_kind(o: &mut Out, d: DamageKind) {
    match d {
        DamageKind::Any => {}
        DamageKind::Combat => o.w("combat"),
        DamageKind::Noncombat => o.w("noncombat"),
    }
    o.w("damage");
}

fn player_num(p: &Player) -> Num {
    match p {
        Player::You => Num::Pl,
        Player::That | Player::EachOpponent => Num::Any,
        Player::EachOf(_)
        | Player::Those(_)
        | Player::NTarget { .. }
        | Player::AnyNumberOfTarget
        | Player::AnyNumberOfTargetOpponents => Num::Pl,
        _ => Num::Sg,
    }
}

fn player(o: &mut Out, p: &Player) {
    match p {
        Player::You => o.w("you"),
        Player::Target => o.w("target player"),
        Player::TargetOpponent => o.w("target opponent"),
        Player::UpToOneTarget => o.w("up to one target player"),
        Player::AnyNumberOfTarget => o.w("any number of target players"),
        Player::NTarget { n, up_to } => {
            if *up_to {
                o.w("up to");
            }
            syn::number(o, *n);
            o.w("target players");
        }
        Player::AnyNumberOfTargetOpponents => o.w("any number of target opponents"),
        Player::Each => syn::each_player(o),
        Player::EachOpponent => syn::each_opponent(o),
        Player::EachOtherPlayer => o.w("each other player"),
        Player::AnOpponent => syn::an_opponent(o),
        Player::APlayer => o.w("a player"),
        Player::Another => o.w("another player"),
        Player::AnotherOpponentThan(_) => o.w("another of your opponents"),
        Player::EachOpponentOf(who) => {
            o.w("each of");
            whose(o, who);
            o.w("opponents");
        }
        Player::That => syn::that_player(o),
        Player::AttackingPlayer => o.w("that attacking player"),
        Player::DefendingPlayer => o.w("defending player"),
        Player::ControllerOf(x) => pronoun_or(
            o,
            x,
            |o| {
                syn::its(o);
                o.w("controller");
            },
            |o| genitive(o, "controller", x),
        ),
        Player::OwnerOf(x) => pronoun_or(
            o,
            x,
            |o| {
                syn::its(o);
                o.w("owner");
            },
            |o| genitive(o, "owner", x),
        ),
        Player::Chosen => o.w("the chosen player"),
        Player::Active => o.w("the active player"),
        Player::EachOf(v) => {
            for (i, q) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                player(o, q);
            }
            o.w("each");
        }
        Player::Enchanted => o.w("enchanted player"),
        Player::Attacking { who, attacked } => {
            player(o, who);
            o.w("attacking");
            player(o, attacked);
        }
        Player::OneOf(v) => {
            for (i, q) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                player(o, q);
            }
        }
        Player::Those(_) => o.w("those players"),
        // "the player with the most life": the one or ones it is, said
        // with "the" ([most-life]).
        Player::Who { who, posts: ps }
            if **who == Player::APlayer
                && matches!(
                    ps.as_slice(),
                    [Post::Greatest {
                        stat: Stat::Life,
                        ..
                    }]
                ) =>
        {
            o.w("the player");
            posts(o, ps, Num::Sg);
        }
        Player::Who { who, posts: ps } => {
            player(o, who);
            posts(o, ps, Num::Sg);
        }
    }
}

/// "the controller of that creature", "that creature's controller".
fn genitive(o: &mut Out, noun: &str, x: &Objects) {
    let of_form = out(|o| {
        o.w(&format!("the {noun} of"));
        objects(o, x);
    });
    let s_form = out(|o| {
        objects(o, x);
        o.tok(Tok::Possessive);
        o.w(noun);
    });
    syn::genitive(o, of_form, s_form);
}

/// A player as a possessive: "your", "their", "target player's".
/// "their library"; "that library" too, the library named before
/// ([that-library]).
fn library_of(o: &mut Out, w: &Player) {
    if *w == Player::That {
        syn::that_library(o);
    } else {
        whose(o, w);
        o.w("library");
    }
}

fn whose(o: &mut Out, p: &Player) {
    match p {
        Player::You => o.w("your"),
        Player::That => syn::their(o),
        Player::OwnerOf(x) => pronoun_or(o, x, syn::its_owners, |o| {
            player(o, p);
            o.tok(Tok::Possessive);
        }),
        p => {
            player(o, p);
            o.tok(Tok::Possessive);
        }
    }
}

fn did(o: &mut Out, e: &Event) {
    match e {
        Event::Draws(_) => {
            syn::did_tense(o, "drew", out(|o| o.verb("draw", Num::Any)));
            o.w("a card");
        }
        Event::Searches { zone: z, .. } => {
            syn::did_tense(o, "searched", out(|o| o.verb("search", Num::Any)));
            zone(o, z);
        }
        Event::Performs { action, .. } if action.ends_with('e') => o.w(&format!("{action}d")),
        Event::Discards { what, .. } => {
            o.w("discarded");
            objects(o, what);
        }
        e => event(o, e),
    }
}

/// A subject and its verb. Where the subject is the one the clause
/// inherits, it may go unsaid.
fn subj(o: &mut Out, who: &Player, verb: &str, cx: &Cx) {
    let inherited = cx.implied.clone().unwrap_or(Player::You);
    let n = if cx.modal { Num::Pl } else { player_num(who) };
    let said = out(|o| {
        player(o, who);
        // "Any number of target players each mill two cards".
        if matches!(
            who,
            Player::AnyNumberOfTarget | Player::AnyNumberOfTargetOpponents | Player::NTarget { .. }
        ) {
            syn::each_after(o);
        }
    });
    let after = out(|o| o.verb(verb, n));
    // Named rewrite [choose-target-players-each]: "two target players each
    // search …" is "choose two target players. each of them searches …"
    // (Scheming Symmetry).
    let chosen_k = match who {
        Player::NTarget { n: k, up_to: false }
            if !cx.modal && *who != inherited && !continues_player(cx, who) =>
        {
            Some(*k)
        }
        _ => None,
    };
    if let Some(k) = chosen_k {
        let chosen = out(|o| {
            o.w("choose");
            syn::number(o, k);
            o.w("target players");
            o.w(".");
            o.w("each of them");
            o.verb(verb, Num::Sg);
        });
        let plain = out(|o| {
            o.add(said);
            o.add(after);
        });
        syn::choose_target_players_each(o, plain, chosen);
        return;
    }
    // "you may have that player lose 2 life": after "may", another
    // player's verb is said with "have".
    if cx.modal && *who != inherited {
        o.w("have");
        o.add(said);
        o.add(after);
        return;
    }
    // "that attacking player may discard a card. If the player does, they
    // draw a card" (Curse of Chaos): said again, the attacker is a pronoun.
    if *who == Player::AttackingPlayer
        && !cx.modal
        && (*who == inherited || continues_player(cx, who))
    {
        let full = out(|o| {
            o.add(said);
            o.add(after);
        });
        let pronoun = out(|o| {
            syn::that_player(o);
            o.verb(verb, Num::Any);
        });
        let alone = out(|o| o.verb(verb, n));
        syn::anaphor_player(o, pronoun, out(|o| syn::anaphor_player(o, full, alone)));
        return;
    }
    if *who == inherited {
        let alone_n = if cx.modal || cx.implied.is_none() {
            Num::Pl
        } else if matches!(who, Player::NTarget { up_to: false, .. }) {
            // "each of them searches …, then shuffles" ([choose-target-players-each]).
            Num::Any
        } else {
            n
        };
        let alone = out(|o| o.verb(verb, alone_n));
        syn::subject(o, said, alone, after);
    } else if continues_player(cx, who) && (n != Num::Pl || *who != Player::You) {
        // "that player shuffles", "those players …, then shuffle": the
        // verb agrees with however the subject was said.
        let n = if matches!(who, Player::NTarget { up_to: false, .. }) {
            Num::Any
        } else {
            n
        };
        let alone = out(|o| o.verb(verb, n));
        syn::subject(o, said, alone, after);
    } else {
        o.add(said);
        o.add(after);
    }
}

/// "each opponent exiles a card from their hand and may play that card"
/// (Lightstall Inquisitor): a "may" continuing the clause before it leaves
/// its subject unsaid, as a third-person verb does ([continued-subject]).
fn may_subject(o: &mut Out, who: &Player, cx: &Cx) {
    let said = out(|o| player(o, who));
    // "Then that player or that permanent's controller may pay {R}{R}. If
    // the player does, they may copy this spell" (Chain Lightning): said
    // again, whichever of the two it was is "they".
    let said = if that_or_controller(who) && continues_player(cx, who) {
        out(|o| syn::anaphor_player(o, out(syn::that_player), said))
    } else {
        said
    };
    // "any opponent may" is "each opponent may" ([any-player-may]).
    let said = match any_player(who) {
        Some(any) => out(|o| syn::any_player_may(o, said, any)),
        None => said,
    };
    let after = out(|o| o.w("may"));
    if *who != Player::You && continues_player(cx, who) {
        syn::subject_first(o, said, out(|o| o.w("may")), after);
    } else {
        o.add(said);
        o.add(after);
    }
}

// ---------------------------------------------------------------- objects

fn obj_num(x: &Objects) -> Num {
    match &x.quant {
        Quant::Target { n, .. }
        | Quant::OtherTarget { n, .. }
        | Quant::N(n)
        | Quant::NFromEach(n)
        | Quant::UpTo(n)
        | Quant::UpToFromEach(n)
        | Quant::AnyTarget { n, .. }
        | Quant::AnyOtherTarget { n, .. } => amount_num(n),
        // "one or more creatures … deals": the verb may agree with "one".
        Quant::AtLeast(Amount::N(1)) => Num::Any,
        // "each permanent chosen this way becomes" or "the chosen
        // permanents become" (Kitesail Larcenist): one subject said either
        // way ([each-player-chose]).
        Quant::Each if x.filter.posts == [Post::Marked(Marked::Chosen)] => Num::Any,
        Quant::Each
        | Quant::One
        | Quant::Another
        | Quant::SelfOrAnother(_)
        | Quant::SelfOrA(_)
        | Quant::NthEachTurn { .. }
        | Quant::NthDuringTurns { .. }
        | Quant::NthOfGame { .. }
        | Quant::Unresolved(Hint::Triggering)
        | Quant::Last
        | Quant::Next => Num::Sg,
        Quant::WithAllOthers(_) | Quant::Unresolved(Hint::Both) => Num::Pl,
        // "your commander", "your commanders": a partner pair is two.
        Quant::Possessive(_) => Num::Any,
        Quant::All
        | Quant::Plural
        | Quant::PrimeNumber
        | Quant::AnyNumber
        | Quant::AnyNumberFromEach
        | Quant::AnyNumberOfTarget
        | Quant::AnyNumberOfOtherTarget
        | Quant::AtLeast(_)
        | Quant::AtMost(_)
        | Quant::Rest { .. }
        | Quant::RestOfEither(_)
        | Quant::Additional
        | Quant::WithOthers(_)
        | Quant::SelfAnd(_)
        | Quant::SelfAndAtLeast { .. }
        | Quant::OneNamedAsEach(_)
        | Quant::Unresolved(Hint::OriginalAndCopies) => Num::Pl,
        // "one or more creatures … deals": the verb may agree with "one".
        Quant::Unresolved(Hint::Antecedent)
        | Quant::Unresolved(Hint::BeforeEach)
        | Quant::Unresolved(Hint::ClauseObject)
        | Quant::Unresolved(Hint::Listed)
        | Quant::Itself
        | Quant::Unresolved(Hint::Created)
        | Quant::ThisAbility
        | Quant::SourceOf(_)
        | Quant::TargetOf(_)
        | Quant::Unresolved(Hint::Linked)
        | Quant::Other
        // Prototype pointers: said as the reference they replace.
        | Quant::BackRef { .. }
        | Quant::LinkedBackRef { .. }
        | Quant::BackRefs(_)
        | Quant::Unresolved(_)
        | Quant::Bound(_)
        | Quant::Introduced(_)
        | Quant::LinkedBound { .. }
        | Quant::Bounds(_)
        | Quant::Made => Num::Any,
        // "Krang & Shredder enter", "equipped creatures you control": a
        // name or an attached-to creature may be one or several. The tree
        // holds no word for the card ([self-reference]), so "this creature"
        // agrees as the name does.
        Quant::SelfRef => Num::Any,
        // "both creatures have", "each of those creatures has".
        Quant::PairedPair => Num::Any,
        Quant::Enchanted | Quant::Equipped | Quant::Haunted => Num::Any,
        Quant::Granter => Num::Sg,
    }
}

/// "two or more of those creatures": some of an earlier noun, else the
/// filter as usual.
fn of_those(o: &mut Out, f: &Filter, n: Num) {
    if let ([], None, [Post::FromAmong(among)], None) = (&f.alts[..], &f.kind, &f.posts[..], &f.or)
    {
        // "one of the exiled cards" (Kotose): a pool several binders
        // make up is said as one reference ([marked-pool]).
        if among.quant == Quant::Unresolved(Hint::Antecedent)
            || matches!(among.quant, Quant::Bounds(_))
            || (among.quant == Quant::Each && among.filter.posts == [Post::Marked(Marked::Chosen)])
        {
            o.w("of");
            objects(o, among);
            return;
        }
    }
    filter(o, f, n);
}

/// An object phrase after "each" or a keyword that takes one, where a bare
/// noun is singular: "for each creature you control", "enchant creature",
/// "for each of those creatures".
fn each_objects(o: &mut Out, x: &Objects) {
    let bare_card = Filter {
        kind: Some(Noun::Card),
        ..Filter::default()
    };
    match x.quant {
        Quant::Plural => filter(o, &x.filter, Num::Sg),
        Quant::Bound(_) | Quant::Unresolved(Hint::Antecedent) if x.filter == bare_card => {
            let those = out(|o| {
                o.w("of");
                objects(o, x);
            });
            syn::each_card_of_those(o, those);
        }
        Quant::Unresolved(Hint::Antecedent) => {
            o.w("of");
            objects(o, x);
        }
        _ => objects(o, x),
    }
}

fn objects(o: &mut Out, x: &Objects) {
    let f = &x.filter;
    // "puts those cards into their graveyard" after revealing until
    // ([revealed-until]).
    if x.quant == Quant::All
        && f.alts.is_empty()
        && f.kind == Some(Noun::Card)
        && f.posts == [Post::Marked(Marked::Revealed)]
    {
        let spelled = out(|o| objects_plain(o, x));
        syn::revealed_until(o, spelled);
        return;
    }
    // "Exile those permanents" after each player chose them
    // ([each-player-chose]).
    if x.quant == Quant::Each && f.posts == [Post::Marked(Marked::Chosen)] {
        let spelled = out(|o| objects_plain(o, x));
        let those = out(|o| {
            objects_plain(
                o,
                &Objects {
                    quant: Quant::Unresolved(Hint::Antecedent),
                    filter: Filter {
                        posts: vec![],
                        ..f.clone()
                    },
                },
            )
        });
        let the_chosen = out(|o| {
            objects_plain(
                o,
                &Objects {
                    quant: Quant::Unresolved(Hint::Antecedent),
                    filter: f.clone(),
                },
            )
        });
        syn::each_player_chose(o, spelled, those, the_chosen);
        return;
    }
    // "copy each of those spells twice" after "a spell cast this way"
    // ([those-spells-cast]).
    if x.quant == Quant::Each
        && f.alts.is_empty()
        && f.kind == Some(Noun::Spell)
        && f.posts == [Post::Marked(Marked::Cast)]
    {
        let spelled = out(|o| objects_plain(o, x));
        syn::those_spells_cast(o, spelled);
        return;
    }
    // "an exiled card": a card in exile, said by an adjective.
    let quant_word_only = matches!(
        x.quant,
        Quant::One
            | Quant::Plural
            | Quant::Each
            | Quant::All
            | Quant::Another
            | Quant::AnyNumber
            | Quant::Target { .. }
    );
    if quant_word_only && f.posts.first() == Some(&Post::In(Zone::Exile)) {
        let rest = Objects {
            quant: x.quant.clone(),
            filter: Filter {
                posts: f.posts[1..].to_vec(),
                ..f.clone()
            },
        };
        let bare = Objects {
            quant: x.quant.clone(),
            filter: Filter::default(),
        };
        let q = out(|o| objects_plain(o, &bare)).0.len();
        let mut adjective = out(|o| objects_plain(o, &rest));
        adjective.0.insert(q, Piece::Toks(lex::lex("exiled")));
        let phrase = out(|o| objects_plain(o, x));
        syn::exiled(o, adjective, phrase);
        return;
    }
    objects_plain(o, x);
}

fn objects_plain(o: &mut Out, x: &Objects) {
    let n = obj_num(x);
    let f = &x.filter;
    match &x.quant {
        // Prototype (insight-backref): a pointer reads as "it" until the
        // round trip learns to say what it points at.
        Quant::BackRefs(ps) | Quant::Bounds(ps) => {
            let said = Objects {
                quant: Quant::Unresolved(Hint::Antecedent),
                filter: f.clone(),
            };
            let those = out(|o| objects_plain(o, &said));
            if ps.len() == 2 && *f != Filter::default() {
                let both = out(|o| {
                    o.w("both");
                    filter(o, f, Num::Pl);
                });
                syn::both_or_those(o, both, those);
            } else {
                o.0.extend(those.0);
            }
        }
        Quant::BackRef { .. }
        | Quant::LinkedBackRef { .. }
        | Quant::Bound(_)
        | Quant::Introduced(_)
        | Quant::LinkedBound { .. }
        | Quant::Made => {
            let said = Objects {
                quant: Quant::Unresolved(Hint::Antecedent),
                filter: f.clone(),
            };
            objects_plain(o, &said);
        }
        Quant::Last => {
            o.w("the last");
            filter(o, f, n);
        }
        // Said as the loop it was read from where it is a search's
        // (`Said`); anywhere else, the one search's words.
        Quant::OneNamedAsEach(each) => {
            o.w("a");
            filter(o, f, Num::Sg);
            o.w("with the same name as each of");
            objects(o, each);
        }
        // Colfenor's "up to one other target creature card", other than the
        // dead creature's card ([other-target-than-the-dead]); The Lord of
        // Pain's "another target player", other than the caster
        // ([other-target-player]).
        Quant::Target { n: k, up_to }
            if !f.alts.is_empty()
                && f.alts.iter().all(|g| {
                    matches!(g.first(), Some(Adj::OtherThan(_) | Adj::OtherThanPlayer(_)))
                }) =>
        {
            let rest = Filter {
                alts: f
                    .alts
                    .iter()
                    .map(|g| g[1..].to_vec())
                    .filter(|g| !g.is_empty())
                    .collect(),
                ..f.clone()
            };
            if (k, up_to) == (&Amount::N(1), &false) {
                o.w("another target");
            } else {
                if *k != Amount::N(1) {
                    syn::each_of(o);
                }
                if *up_to {
                    o.w("up to");
                }
                amount(o, k);
                o.w("other target");
            }
            filter(o, &rest, n);
        }
        Quant::Target { n: k, up_to } => {
            if *k != Amount::N(1) {
                syn::each_of(o);
            }
            match (k, up_to) {
                (Amount::N(1), false) => {}
                (k @ Amount::Between(..), false) => amount(o, k),
                (k, true) => {
                    o.w("up to");
                    amount(o, k);
                }
                (k, false) => amount(o, k),
            }
            o.w("target");
            filter(o, f, n);
        }
        Quant::AnyNumberOfTarget => {
            syn::each_of(o);
            o.w("any number of target");
            filter(o, f, n);
        }
        Quant::AnyNumberOfOtherTarget => {
            syn::each_of(o);
            o.w("any number of other target");
            filter(o, f, n);
        }
        Quant::AnyTarget { up_to: true, n: k } => {
            syn::each_of(o);
            o.w("up to");
            amount(o, k);
            o.w("targets");
        }
        // Pain for All: other than the creature dealing the damage.
        Quant::AnyTarget {
            n: Amount::N(1),
            up_to: false,
        } if f
            .alts
            .iter()
            .flatten()
            .any(|a| matches!(a, Adj::OtherThan(_))) =>
        {
            o.w("any other target")
        }
        Quant::AnyTarget {
            n: Amount::N(1), ..
        } => o.w("any target"),
        Quant::AnyTarget {
            n: Amount::AnyAmount,
            ..
        } => o.w("any number of targets"),
        Quant::AnyOtherTarget {
            n: Amount::N(1),
            up_to: false,
            ..
        } => o.w("any other target"),
        Quant::AnyOtherTarget { n: k, up_to, .. } => {
            syn::each_of(o);
            if *up_to {
                o.w("up to");
            }
            amount(o, k);
            o.w("other targets");
        }
        Quant::AnyTarget {
            n: k @ Amount::Between(..),
            ..
        } => {
            syn::each_of(o);
            amount(o, k);
            o.w("targets");
        }
        Quant::AnyTarget { n: k, .. } => {
            syn::each_of(o);
            amount(o, k);
            o.w("targets");
        }
        Quant::Each => {
            o.w("each");
            filter(o, f, n);
        }
        Quant::All
            if f.kind == Some(Noun::Card)
                && f.alts.is_empty()
                && matches!(&f.posts[..], [Post::In(Zone::Hand(_))]) =>
        {
            let cards = out(|o| filter(o, f, n));
            syn::cards_in_hand(o, cards);
        }
        Quant::All
            if f.kind == Some(Noun::Card)
                && f.posts
                    .iter()
                    .any(|p| matches!(p, Post::ExiledWith(x) if x.quant == Quant::SelfRef)) =>
        {
            syn::cards_exiled_with(o);
            filter(o, f, n);
        }
        Quant::All => {
            syn::all_the(o);
            filter(o, f, n);
        }
        Quant::OtherTarget {
            n: Amount::N(1),
            up_to: false,
            than,
        } => {
            if *than == OtherThan::EarlierTargets {
                syn::another_target_after_one(o);
            } else {
                o.w("another target");
            }
            filter(o, f, n);
        }
        Quant::OtherTarget { n: k, up_to, .. } => {
            if *k != Amount::N(1) {
                syn::each_of(o);
            }
            if *up_to {
                o.w("up to");
            }
            amount(o, k);
            o.w("other target");
            filter(o, f, n);
        }
        // "another creature you control" said against an object the
        // sentence named: one, other than it.
        Quant::One
            if !f.alts.is_empty()
                && f.alts
                    .iter()
                    .all(|g| matches!(g.first(), Some(Adj::OtherThan(_)))) =>
        {
            o.w("another");
            let rest = Filter {
                alts: f
                    .alts
                    .iter()
                    .map(|g| g[1..].to_vec())
                    .filter(|g| !g.is_empty())
                    .collect(),
                ..f.clone()
            };
            filter(o, &rest, n);
        }
        Quant::One => {
            // "the artifact with the greatest mana value": one, picked out.
            let greatest = f
                .posts
                .iter()
                .any(|q| matches!(q, Post::Greatest { .. } | Post::Least(_)));
            // "another creature you control or a land you control" (Long
            // Feng): each filter with its own article and its posts
            // ([one-or-another-subject]).
            if let Some(x) = f.or.as_deref() {
                // A card list's shared zone ("a red creature card or an
                // artifact creature card from your hand") is said once; a
                // permanent's controller is said with each.
                if !greatest
                    && f.kind.is_none()
                    && x.or.is_none()
                    && !f.posts.is_empty()
                    && !x.posts.is_empty()
                {
                    let head = Filter {
                        or: None,
                        ..f.clone()
                    };
                    let other = head.alts.len() == 1
                        && head.alts[0].first() == Some(&Adj::State(State::Other));
                    if other {
                        let mut h = head;
                        h.alts[0].remove(0);
                        o.w("another");
                        filter(o, &h, n);
                    } else {
                        syn::a_any(o);
                        filter_q(o, &head, n, true);
                    }
                    o.w("or");
                    syn::a_any(o);
                    filter_q(o, x, n, true);
                    return;
                }
            }
            if greatest {
                syn::the_greatest(o);
            } else {
                syn::a_any(o);
            }
            filter_q(o, f, n, true);
        }
        // [fewest-of-any-player]: "a number of lands they control equal to
        // the number of lands controlled by the player who controls the
        // fewest" (Balance).
        Quant::N(k) | Quant::NFromEach(k) if matches!(k, Amount::FewestOfAnyPlayer(_)) => {
            o.w("a number of");
            filter(o, f, Num::Pl);
            o.w("equal to");
            measure(o, k);
        }
        Quant::N(k) => {
            if f.kind.is_none() && f.alts.is_empty() && matches!(&f.posts[..], [p] if p.is_pool()) {
                amount(o, k);
                syn::one_of_them(o);
                return;
            }
            // "put one onto the battlefield": a bare number names the cards
            // just found.
            if *f == Filter::default() {
                amount(o, k);
                return;
            }
            // "the top half of their library, rounded up".
            if let (Amount::Half { round_up, .. }, [Post::In(Zone::TopOfLibrary(w))]) =
                (k, &f.posts[..])
            {
                o.w("the top half of");
                whose(o, w);
                o.w("library");
                rounded(o, *round_up);
                return;
            }
            // "half the cards in their hand, rounded up" ([half-the-objects]).
            if let Amount::Half { of, round_up } = k {
                if let Amount::CountOf(c) = &**of {
                    let mut counted = f.clone();
                    counted.posts.retain(|q| !matches!(q, Post::ChosenBy(_)));
                    if c.quant == Quant::Plural && c.filter == counted {
                        o.w("half the");
                        filter(o, f, Num::Pl);
                        rounded(o, *round_up);
                        return;
                    }
                }
            }
            // "the bottom card of target player's graveyard".
            if f.kind == Some(Noun::Card) && f.alts.is_empty() && f.or.is_none() {
                let end = match &f.posts[..] {
                    [Post::In(Zone::BottomOfLibrary(w))] => Some(("the bottom", w, "library")),
                    [Post::In(Zone::TopOfGraveyard(w))] => Some(("the top", w, "graveyard")),
                    [Post::In(Zone::BottomOfGraveyard(w))] => Some(("the bottom", w, "graveyard")),
                    _ => None,
                };
                if let Some((end, w, pile)) = end {
                    o.w(end);
                    if *k != Amount::N(1) {
                        amount(o, k);
                    }
                    o.noun("card", n);
                    o.w("of");
                    whose(o, w);
                    o.w(pile);
                    return;
                }
            }
            // "the top three cards of your library", "the top card".
            if f.kind == Some(Noun::Card) && f.alts.is_empty() && f.or.is_none() {
                let whose_library = match &f.posts[..] {
                    [Post::In(Zone::TopOfLibrary(w))] => Some(Some(w)),
                    [Post::In(Zone::OwnersLibraryTop)] => Some(None),
                    _ => None,
                };
                if let Some(w) = whose_library {
                    let the_top = out(|o| {
                        o.w("the top");
                        if *k != Amount::N(1) {
                            amount(o, k);
                        }
                        o.noun("card", n);
                        if let Some(w) = w {
                            o.w("of");
                            whose(o, w);
                            o.w("library");
                        }
                    });
                    match w {
                        // "exile that many cards from the top of your library".
                        Some(w) => {
                            let from_the_top = out(|o| {
                                amount_a(o, k);
                                o.noun("card", n);
                                o.w("from the top of");
                                whose(o, w);
                                o.w("library");
                            });
                            syn::top_cards(o, the_top, from_the_top);
                        }
                        None => o.add(the_top),
                    }
                    return;
                }
            }
            // "one of those creatures", never "a of".
            if matches!(
                (&f.alts[..], &f.kind, &f.posts[..]),
                ([], None, [p @ Post::FromAmong(_)]) if !p.is_pool()
            ) {
                amount(o, k);
            } else {
                amount_a(o, k);
            }
            of_those(o, f, n);
        }
        // "deal combat damage to one or more of your opponents"
        // ([players-dealt-damage]).
        Quant::AtLeast(Amount::N(1))
            if *f
                == (Filter {
                    kind: Some(Noun::Opponent),
                    ..Filter::default()
                }) =>
        {
            syn::one_or_more_opponents(o)
        }
        Quant::AnyNumber | Quant::AnyNumberFromEach => {
            o.w("any number of");
            filter(o, f, n);
        }
        Quant::PrimeNumber => {
            o.w("a prime number of");
            filter(o, f, n);
        }
        Quant::UpTo(k) => {
            // "each of up to two Soldiers you control": as many as the
            // player picks, each acted on ([each-of-chosen]).
            if *k != Amount::N(1) && f.posts.iter().all(|p| !p.is_pool()) {
                syn::each_of(o);
            }
            o.w("up to");
            amount(o, k);
            if f.kind.is_none() && f.alts.is_empty() && matches!(&f.posts[..], [p] if p.is_pool()) {
                o.w("of them");
                return;
            }
            // "up to three of the copies".
            if let (None, true, [Post::FromAmong(x)]) = (&f.kind, f.alts.is_empty(), &f.posts[..]) {
                if !matches!(x.quant, Quant::Unresolved(Hint::Pool)) {
                    o.w("of");
                    objects(o, x);
                    return;
                }
            }
            filter(o, f, n);
        }
        Quant::Another => {
            o.w("another");
            filter(o, f, n);
        }
        // Said only in a comparison ("lesser mana value") or as "other",
        // which render no object; elsewhere it is "that one".
        Quant::Unresolved(Hint::Triggering) => {
            syn::that(o);
            filter(o, f, n);
        }
        // The granting card is said by its name alone (CR 201.5a).
        Quant::Granter => o.tok(Tok::SelfRef),
        // Etrata's "exile it, then you may cast the exiled card": this card,
        // as the ability exiled it ([marked-self]).
        Quant::SelfRef if matches!(f.posts.first(), Some(Post::Marked(_))) => objects_plain(
            o,
            &Objects {
                quant: Quant::Unresolved(Hint::Antecedent),
                filter: Filter {
                    kind: Some(Noun::Card),
                    ..f.clone()
                },
            },
        ),
        Quant::SelfRef => {
            let pronoun = out(syn::it);
            syn::this_card(o, pronoun);
            // "this card from your graveyard" ([self-reference]).
            posts(o, &f.posts, n);
        }
        Quant::ThisAbility if *f == Filter::default() => syn::this_ability(o),
        Quant::TargetOf(of) => {
            o.w("the");
            filter(o, f, n);
            objects(o, of);
            o.w("targets");
        }
        Quant::Unresolved(Hint::Rest) => {
            syn::the_rest(o);
            filter(o, f, n);
        }
        // A pool alone: "them" ([backref]).
        Quant::Unresolved(Hint::Pool) => syn::it(o),
        Quant::Unresolved(Hint::Both) => {
            o.w("both");
            filter(o, f, Num::Pl);
        }
        Quant::NFromEach(k) => objects_plain(
            o,
            &Objects {
                quant: Quant::N(k.clone()),
                filter: f.clone(),
            },
        ),
        Quant::UpToFromEach(k) => objects_plain(
            o,
            &Objects {
                quant: Quant::UpTo(k.clone()),
                filter: f.clone(),
            },
        ),
        // Said as any reference back is.
        Quant::Unresolved(Hint::BeforeEach)
        | Quant::Unresolved(Hint::ClauseObject)
        | Quant::Unresolved(Hint::Listed)
        | Quant::Itself
        | Quant::Unresolved(Hint::Created)
        | Quant::ThisAbility
        | Quant::SourceOf(_)
        | Quant::Unresolved(Hint::Linked)
        | Quant::Unresolved(Hint::OriginalAndCopies)
        | Quant::Unresolved(Hint::Pile) => objects_plain(
            o,
            &Objects {
                quant: Quant::Unresolved(Hint::Antecedent),
                filter: f.clone(),
            },
        ),
        Quant::Unresolved(Hint::Antecedent) if *f == Filter::default() => {
            syn::each_of(o);
            syn::it(o);
        }
        Quant::Unresolved(Hint::Antecedent)
            if *f
                == (Filter {
                    kind: Some(Noun::Counter(None)),
                    ..Filter::default()
                }) =>
        {
            syn::those_counters(o)
        }
        Quant::Unresolved(Hint::Antecedent) => match f.posts.first() {
            // "the exiled card", "the nonland cards exiled this way".
            Some(Post::Marked(m)) => {
                let before = out(|o| {
                    syn::that(o);
                    o.w(marked_word(*m));
                    let rest = Filter {
                        posts: f.posts[1..].to_vec(),
                        ..f.clone()
                    };
                    filter(o, &rest, n);
                });
                let after = out(|o| {
                    syn::that(o);
                    filter(o, f, n);
                });
                syn::position(o, before, after);
            }
            // Dance of Many's "the token": the one its linked ability
            // created.
            Some(Post::CreatedWith(x)) if x.quant == Quant::SelfRef => {
                let rest = Filter {
                    posts: f.posts[1..].to_vec(),
                    ..f.clone()
                };
                syn::that(o);
                filter(o, &rest, n);
            }
            // Isochron Scepter's "the exiled card": the card its linked
            // ability exiled with it.
            Some(Post::ExiledWith(x)) if x.quant == Quant::SelfRef => {
                let rest = Filter {
                    posts: f.posts[1..].to_vec(),
                    ..f.clone()
                };
                let adjective = out(|o| {
                    syn::that(o);
                    o.w("exiled");
                    filter(o, &rest, n);
                });
                let phrase = out(|o| {
                    syn::that(o);
                    filter(o, f, n);
                });
                syn::exiled(o, adjective, phrase);
            }
            // "exile it from their graveyard" (Tinybones): a pronoun and
            // where its card is, with no noun ([exile-it-from]).
            Some(Post::In(_))
                if f.kind.is_none()
                    && f.alts.is_empty()
                    && f.posts.len() == 1
                    && f.or.is_none() =>
            {
                syn::it(o);
                filter(o, f, n);
            }
            _ => {
                syn::each_of(o);
                syn::that(o);
                filter(o, f, n);
            }
        },
        Quant::PairedPair => syn::paired_pair(o),
        Quant::Enchanted => {
            o.w("enchanted");
            filter(o, f, n);
        }
        Quant::Equipped => {
            o.w("equipped");
            filter(o, f, n);
        }
        Quant::Haunted => syn::the_creature_it_haunts(o),
        Quant::Plural => filter(o, f, n),
        Quant::Other => {
            o.w("other");
            filter(o, f, n);
        }
        Quant::AtLeast(k) => {
            let or_more = out(|o| {
                amount(o, k);
                o.w("or more");
            });
            let at_least = out(|o| {
                o.w("at least");
                amount(o, k);
            });
            syn::at_least(o, or_more, at_least);
            of_those(o, f, n);
        }
        Quant::AtMost(k) => {
            amount(o, k);
            o.w("or fewer");
            of_those(o, f, n);
        }
        // "the rest of the exiled cards".
        Quant::Rest { .. } | Quant::RestOfEither(_)
            if matches!(
                (&f.alts[..], &f.kind, &f.posts[..]),
                ([], None, [p @ Post::FromAmong(_)]) if !p.is_pool()
            ) =>
        {
            if let [Post::FromAmong(x)] = &f.posts[..] {
                o.w("the rest of");
                objects(o, x);
            }
        }
        Quant::Rest { .. } | Quant::RestOfEither(_) => {
            syn::the_rest(o);
            filter(o, f, n);
        }
        Quant::SelfOrAnother(me) => {
            objects(o, me);
            o.w("or another");
            filter(o, f, Num::Sg);
        }
        Quant::WithOthers(one) => {
            objects(o, one);
            o.w("and other");
            filter(o, f, Num::Pl);
        }
        Quant::SelfOrA(me) => {
            objects(o, me);
            o.w("or a");
            filter(o, f, Num::Sg);
        }
        Quant::SelfAndAtLeast {
            me,
            n: Amount::N(1),
        } => {
            objects(o, me);
            o.w("and");
            let another = out(|o| o.w("another"));
            let at_least_one = out(|o| {
                o.w("at least one");
                syn::implied_other(o);
            });
            syn::one_other(o, another, at_least_one);
            filter(o, f, Num::Sg);
        }
        Quant::SelfAndAtLeast { me, n: k } => {
            objects(o, me);
            o.w("and at least");
            amount(o, k);
            syn::implied_other(o);
            filter(o, f, Num::Pl);
        }
        Quant::SelfAnd(me) => {
            objects(o, me);
            o.w("and");
            filter(o, f, Num::Pl);
        }
        Quant::Possessive(p) => {
            whose(o, p);
            filter(o, f, n);
        }
        Quant::NthEachTurn { n: k, of } => {
            let nth = ["first", "second", "third"][*k as usize - 1];
            let yours = out(|o| {
                whose(o, of);
                o.w(nth);
                filter(o, f, Num::Sg);
                o.w("each turn");
            });
            // "the first creature spell you cast each turn".
            let cast = |last: bool| {
                out(|o| {
                    o.w("the");
                    o.w(nth);
                    let mut g = f.clone();
                    let at = if last { g.posts.len() } else { 0 };
                    g.posts.insert(at, Post::Cast(of.clone()));
                    filter(o, &g, Num::Sg);
                    o.w("each turn");
                })
            };
            if f.kind == Some(Noun::Spell) {
                syn::nth_spell(o, yours, cast(false), cast(true));
            } else {
                o.add(yours);
            }
        }
        Quant::NthDuringTurns { n: k, of, turns } => {
            let nth = ["first", "second", "third"][*k as usize - 1];
            let during = if *turns == Player::You {
                "during each of your turns"
            } else {
                "during each opponent's turn"
            };
            let yours = out(|o| {
                whose(o, of);
                o.w(nth);
                filter(o, f, Num::Sg);
                o.w(during);
            });
            // "the first creature spell you cast during each of your turns".
            let cast = |last: bool| {
                out(|o| {
                    o.w("the");
                    o.w(nth);
                    let mut g = f.clone();
                    let at = if last { g.posts.len() } else { 0 };
                    g.posts.insert(at, Post::Cast(of.clone()));
                    filter(o, &g, Num::Sg);
                    o.w(during);
                })
            };
            if f.kind == Some(Noun::Spell) {
                syn::nth_spell(o, yours, cast(false), cast(true));
            } else {
                o.add(yours);
            }
        }

        Quant::NthOfGame { n: k, of } => {
            whose(o, of);
            o.w(ordinal_word(*k));
            filter(o, f, Num::Sg);
            o.w("of the game");
        }
        Quant::WithAllOthers(one) => {
            // The zone said once after the rest holds of the head too.
            let mut one = (**one).clone();
            one.filter
                .posts
                .retain(|q| !(matches!(q, Post::In(_)) && f.posts.contains(q)));
            objects(o, &one);
            o.w("and all other");
            filter(o, f, Num::Pl);
        }
        Quant::Next => {
            o.w("the next");
            filter(o, f, n);
        }
        Quant::Additional => {
            o.w("additional");
            filter(o, f, n);
        }
    }
}

fn marked_word(m: Marked) -> &'static str {
    match m {
        Marked::Exiled => "exiled",
        Marked::Chosen => "chosen",
        Marked::Revealed => "revealed",
        Marked::Sacrificed => "sacrificed",
        Marked::Copied => "copied",
        Marked::Returned => "returned",
        Marked::Destroyed => "destroyed",
        Marked::Found => "found",
        Marked::Tapped => "tapped",
        Marked::Milled => "milled",
        Marked::Discarded => "discarded",
        Marked::Removed => "removed",
        Marked::PutOntoBattlefield => "put onto the battlefield",
        Marked::Manifested => "manifested",
        Marked::Drawn => "drawn",
        Marked::Countered => "countered",
        Marked::Cast => "cast",
        Marked::Played => "played",
        Marked::Cycled => "cycled",
    }
}

fn is_typed(a: &Adj) -> bool {
    matches!(a, Adj::Type(_) | Adj::Subtype(_))
}

/// The colours and the card types of alternatives that are each colour
/// with each type, colour by colour ("white or blue instant or sorcery":
/// white instant, white sorcery, blue instant, blue sorcery), two or more
/// of each ([colours-by-types]).
fn colours_by_types(alts: &[Vec<Adj>]) -> Option<(Vec<Adj>, Vec<Adj>)> {
    let mut cs: Vec<Adj> = Vec::new();
    let mut ts: Vec<Adj> = Vec::new();
    for g in alts {
        let [c @ Adj::Color(_), t @ Adj::Type(_)] = g.as_slice() else {
            return None;
        };
        if !cs.contains(c) {
            cs.push(c.clone());
        }
        if !ts.contains(t) {
            ts.push(t.clone());
        }
    }
    let product: Vec<Vec<Adj>> = cs
        .iter()
        .flat_map(|c| ts.iter().map(move |t| vec![c.clone(), t.clone()]))
        .collect();
    (cs.len() >= 2 && ts.len() >= 2 && product == alts).then_some((cs, ts))
}

/// The groups as printed: undoes the sharing `filter` did, where "red
/// instant or sorcery" gave "red" to both and "white or black creature"
/// gave "creature" to both.
fn printed_groups(alts: &[Vec<Adj>]) -> Vec<Vec<Adj>> {
    let mut g: Vec<Vec<Adj>> = alts.to_vec();
    if colours_by_types(alts).is_some() {
        return g;
    }
    // "a Faerie or Wizard permanent spell": "permanent" said once, last.
    if g.len() > 1 && g.iter().all(|x| x.last() == Some(&Adj::Permanent)) {
        let n = g.len();
        for x in g.iter_mut().take(n - 1) {
            x.pop();
        }
    }
    // "other activated and triggered abilities", as `filter` reads it.
    let ability = |x: &[Adj]| matches!(x.last(), Some(Adj::Ability(_)));
    if g.len() > 1 && g.iter().all(|x| ability(x)) {
        let lead = &g[0][..g[0].len() - 1];
        if g[1..]
            .iter()
            .all(|x| x.len() == lead.len() + 1 && x.starts_with(lead))
        {
            let lead = lead.len();
            for x in g.iter_mut().skip(1) {
                x.drain(..lead);
            }
        }
    }
    // "Adventure instant or sorcery", as `filter` reads it: subtypes before
    // the first card type, shared by later bare card types.
    if g.len() > 1 {
        if let Some((Adj::Type(_), init)) = g[0].split_last() {
            let init = init.to_vec();
            if init.iter().any(|a| matches!(a, Adj::Subtype(_)))
                && init
                    .iter()
                    .skip_while(|a| !is_typed(a))
                    .all(|a| matches!(a, Adj::Subtype(_)))
                && g[1..].iter().all(|x| {
                    x.len() == init.len() + 1
                        && x.starts_with(&init)
                        && matches!(x.last(), Some(Adj::Type(_)))
                })
            {
                for x in g.iter_mut().skip(1) {
                    x.drain(..init.len());
                }
            }
        }
    }
    if g.len() > 1 && g[0].iter().any(is_typed) {
        let lead: Vec<Adj> = g[0].iter().take_while(|a| !is_typed(a)).cloned().collect();
        if !lead.is_empty()
            && g[1..].iter().all(|x| {
                x.starts_with(&lead) && x[lead.len()..].iter().all(is_typed) && x.len() > lead.len()
            })
        {
            for x in g.iter_mut().skip(1) {
                x.drain(..lead.len());
            }
        }
    }
    // "Other snow and Zombie creatures": "other" said once leads the list
    // ([or-type-own]).
    if g.len() > 1
        && g.iter()
            .all(|x| x.first() == Some(&Adj::State(State::Other)))
    {
        for x in g.iter_mut().skip(1) {
            x.remove(0);
        }
    }
    if let Some(last) = g.last().cloned() {
        // A last group that opens on a type keeps it ([or-type-own]).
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
        let n = g.len();
        if !shared.is_empty() {
            for x in g.iter_mut().take(n - 1) {
                if x.len() > shared.len()
                    && x.ends_with(&shared)
                    && !x[..x.len() - shared.len()].iter().any(is_typed)
                {
                    x.truncate(x.len() - shared.len());
                }
            }
        }
        // "blue or black noncreature permanent": the excluded types after
        // the last group's colours, given to each group of colours alone
        // ([colour-or-colour-non]).
        if matches!(last.first(), Some(Adj::Color(_))) {
            let excluded: Vec<Adj> = last
                .iter()
                .skip_while(|a| matches!(a, Adj::Color(_)))
                .take_while(|a| matches!(a, Adj::Non(_)))
                .cloned()
                .collect();
            let colours_then = |x: &[Adj]| {
                x.len() > excluded.len()
                    && x.ends_with(&excluded)
                    && x[..x.len() - excluded.len()]
                        .iter()
                        .all(|a| matches!(a, Adj::Color(_)))
            };
            if !excluded.is_empty() {
                for x in g.iter_mut().take(n - 1) {
                    if colours_then(x) {
                        x.truncate(x.len() - excluded.len());
                    }
                }
            }
        }
        // "Beast, Camel, Horse, Elephant, and Wolf creature": the card types
        // after the last group's subtypes were given to each group of
        // subtypes alone.
        let lead = last
            .iter()
            .take_while(|a| matches!(a, Adj::Subtype(_)))
            .count();
        let types = &last[lead..];
        // The first group keeps the words said before the list ("tapped
        // Merfolk or Kithkin creature"), given back to it above.
        let subtypes_then = |x: &[Adj]| {
            let untyped = x.iter().take_while(|a| !is_typed(a)).count();
            x.len() > types.len() + untyped
                && x.ends_with(types)
                && x[untyped..x.len() - types.len()]
                    .iter()
                    .all(|a| matches!(a, Adj::Subtype(_)))
        };
        if lead > 0
            && !types.is_empty()
            && types.iter().all(|a| matches!(a, Adj::Type(_)))
            && g[..n - 1].iter().any(|x| subtypes_then(x))
            // "a basic, Sphere, or Locus land card": a group of no type
            // gave its card type back above.
            && g[..n - 1]
                .iter()
                .all(|x| subtypes_then(x) || !x.iter().any(is_typed))
        {
            for x in g.iter_mut().take(n - 1) {
                if subtypes_then(x) {
                    x.truncate(x.len() - types.len());
                }
            }
        }
    }
    g
}

fn adj(o: &mut Out, a: &Adj, noun: Option<Num>) {
    if let Adj::ChosenType(n) = a {
        return syn::nth_chosen_type(o, *n);
    }
    let word = match a {
        Adj::Color(c) => color_name(*c).to_string(),
        Adj::ColorFrom(p) => out(|o| palette_named(o, p)).text(),
        Adj::SubtypeOfChoice { set, .. } => match set {
            SubtypeSet::BasicLand => "the basic land type of your choice",
            SubtypeSet::Creature => "the creature type of your choice",
        }
        .into(),
        Adj::Permanent => "permanent".into(),
        Adj::Non(s) if crate::vocab::vocab().subtypes.contains(s) => format!("non-{s}"),
        Adj::Non(s) => format!("non{s}"),
        Adj::NonColor(c) => format!("non{}", color_name(*c)),
        Adj::Type(s) | Adj::Supertype(s) | Adj::Subtype(s) => s.clone(),
        Adj::State(s) => state_word(*s).to_string(),
        Adj::Ability(k) => ability_kind_word(*k).into(),
        Adj::OtherThan(_) | Adj::OtherThanPlayer(_) => "other".into(),
        Adj::ChosenType(_) => unreachable!("said above"),
    };
    match noun {
        Some(n) => o.noun(&word, n),
        None => o.w(&word),
    }
}

fn ability_kind_word(k: AbilityKind) -> &'static str {
    match k {
        AbilityKind::Activated => "activated",
        AbilityKind::Triggered => "triggered",
        AbilityKind::Loyalty => "loyalty",
        AbilityKind::Exhaust => "exhaust",
        AbilityKind::Cycling => "cycling",
        AbilityKind::Mana => "mana",
        AbilityKind::Equip => "equip",
        AbilityKind::Ninjutsu => "ninjutsu",
        AbilityKind::PowerUp => "power-up",
    }
}

fn state_word(s: State) -> &'static str {
    match s {
        State::Tapped => "tapped",
        State::Untapped => "untapped",
        State::Attacking => "attacking",
        State::Blocking => "blocking",
        State::AttackingOrBlocking => "attacking or blocking",
        State::AttackingAlone => "attacking alone",
        State::Blocked => "blocked",
        State::Unblocked => "unblocked",
        State::Token => "token",
        State::Nontoken => "nontoken",
        State::Nonattacking => "nonattacking",
        State::Nonblocking => "nonblocking",
        State::FaceDown => "face-down",
        State::Other => "other",
        State::Modified => "modified",
        State::Historic => "historic",
        State::DoubleFaced => "double-faced",
        State::Transformed => "transformed",
        State::Suspended => "suspended",
        State::Commander => "commander",
        State::FaceUp => "face-up",
        State::Prepared => "prepared",
        State::Saddled => "saddled",
        State::Kicked => "kicked",
        State::Designated(Designation::Monstrous) => "monstrous",
        State::Designated(Designation::Renowned) => "renowned",
        State::Enchanted => "enchanted",
        State::Equipped => "equipped",
    }
}

fn color_symbol(c: Color) -> &'static str {
    match c {
        Color::White => "W",
        Color::Blue => "U",
        Color::Black => "B",
        Color::Red => "R",
        Color::Green => "G",
        Color::Colorless => "C",
        Color::Multicolored | Color::Monocolored => "?",
    }
}

fn color_name(c: Color) -> &'static str {
    match c {
        Color::White => "white",
        Color::Blue => "blue",
        Color::Black => "black",
        Color::Red => "red",
        Color::Green => "green",
        Color::Colorless => "colorless",
        Color::Multicolored => "multicolored",
        Color::Monocolored => "monocolored",
    }
}

fn kind_noun(o: &mut Out, k: &Noun, n: Num) {
    match k {
        Noun::SpellOrAbility => {
            o.noun("spell", n);
            syn::list_conj(o, false);
            o.noun("ability", n);
        }
        Noun::PermanentCard => o.noun("permanent card", n),
        Noun::Permanent => o.noun("permanent", n),
        Noun::Spell => o.noun("spell", n),
        Noun::Card => o.noun("card", n),
        Noun::Token => o.noun("token", n),
        Noun::Player => o.noun("player", n),
        Noun::Opponent => syn::opponents_you_have(o, n),
        Noun::Ability => o.noun("ability", n),
        Noun::Source => o.noun("source", n),
        Noun::Commander => o.noun("commander", n),
        Noun::Copy => o.noun("copy", n),
        Noun::Counter(None) => o.noun("counter", n),
        Noun::Counter(Some(kind)) => counter_noun(o, kind, n),
        Noun::Pile => o.noun("pile", n),
        Noun::ManaSymbol => o.noun("mana symbol", n),
    }
}

/// A list's separators: "a or b", "a, b, or c".
fn list_sep(o: &mut Out, i: usize, len: usize, conj: &str) {
    if i == 0 {
        return;
    }
    if i + 1 < len {
        o.w(",");
    } else if len > 2 {
        o.w(&format!(", {conj}"));
    } else {
        o.w(conj);
    }
}

/// The separators of a filter's list of kinds, which is a union whatever
/// joins it.
fn kinds_sep(o: &mut Out, i: usize, len: usize) {
    if i == 0 {
        return;
    }
    if i + 1 < len {
        o.w(",");
    } else {
        syn::list_conj(o, len > 2);
    }
}

fn filter(o: &mut Out, f: &Filter, n: Num) {
    filter_q(o, f, n, false);
}

/// A filter, where `another` says its quantifier was "a", so a later
/// alternative with "other" reads "or another": "a Shaman or another
/// Wizard you control".
fn filter_q(o: &mut Out, f: &Filter, n: Num, another: bool) {
    // [groups-and-groups]: "Goblins you control and Elementals you
    // control", the posts each group shares said with each of them too.
    // "nongreen spells your opponents control or abilities from nongreen
    // sources your opponents control" (Thrun): the second's own post
    // before the shared one ([cant-be-target-of]).
    if let Some(x) = f.or.as_deref() {
        if x.or.is_none() && !f.posts.is_empty() && x.posts.ends_with(&f.posts) {
            let once = out(|o| filter_q_plain(o, f, n, another));
            let each = out(|o| {
                filter_q(
                    o,
                    &Filter {
                        or: None,
                        ..f.clone()
                    },
                    n,
                    another,
                );
                syn::list_conj(o, false);
                filter_q(o, x, n, another);
            });
            syn::groups_each(o, once, each);
            return;
        }
    }
    filter_q_plain(o, f, n, another);
}

fn filter_q_plain(o: &mut Out, f: &Filter, n: Num, another: bool) {
    // [kinds-and-or]: "artifact tokens and/or creature tokens you control
    // with different names" (Battle for Bretagard): the set's post, on the
    // head alone, said once after the whole list.
    if f.or.is_some() && f.posts.last() == Some(&Post::DifferentNames) {
        let mut rest = f.clone();
        rest.posts.pop();
        filter_q(o, &rest, n, another);
        posts(o, &[Post::DifferentNames], n);
        return;
    }
    // [named-or]: "a card named Festering Newt or Bubbling Cauldron", the
    // two names of one slot said once.
    if let Some(x) = f.or.as_deref() {
        let named = |g: &Filter| g.posts.iter().position(|q| matches!(q, Post::NamedCard(_)));
        if let (Some(i), Some(j)) = (named(f), named(x)) {
            let mut same = x.clone();
            same.posts[j] = f.posts[i].clone();
            if i == j
                && same.or.is_none()
                && same
                    == (Filter {
                        or: None,
                        ..f.clone()
                    })
            {
                let (Post::NamedCard(a), Post::NamedCard(b)) = (&f.posts[i], &x.posts[j]) else {
                    unreachable!("found above");
                };
                let mut one = same;
                one.posts[i] = Post::NamedCard(format!("{a} or {b}"));
                return filter_q(o, &one, n, another);
            }
        }
    }
    // "player with seven or more cards in their graveyard", said by the
    // Oracle as "graveyard with seven or more cards in it".
    if let (
        Some(Noun::Player),
        [Post::HasAtLeast {
            n: k,
            what: Holding::CardsInGraveyard,
        }],
        true,
    ) = (&f.kind, &f.posts[..], f.alts.is_empty() && f.or.is_none())
    {
        syn::graveyard_with(o, *k, n);
        return;
    }
    // "an artifact, enchantment, or token you control": the kind is the
    // list's last alternative, and the posts hold of all of it.
    let or_kind = f.kind.is_none()
        && f.or.as_ref().is_some_and(|x| {
            x.alts.is_empty() && x.kind.is_some() && x.or.is_none() && x.posts == f.posts
        });
    let printed = printed_groups(&f.alts);
    // "artifact, enchantment, or creature with flying": the last kind holds
    // its keyword alone (`keyword_on_last_kind`), and the list is still one.
    let kinds_after = f.kind.is_none()
        && !f.alts.is_empty()
        && f.or
            .as_ref()
            .is_some_and(|x| x.kind.is_none() && x.alts.len() == 1 && x.or.is_none());
    let extra = usize::from(or_kind) + usize::from(kinds_after);
    let render = |o: &mut Out, groups: &[Vec<Adj>]| {
        groups_words(o, groups, f.kind.is_none(), n, extra, another);
        if or_kind {
            kinds_sep(o, groups.len(), groups.len() + extra);
            kind_noun(o, f.or.as_ref().unwrap().kind.as_ref().unwrap(), n);
        }
    };
    // "Kithkin spells and Soldier spells" (Ballyrush Banneret): two groups
    // of spells, each said with its noun ([spells-and-spells]).
    let spells_each = matches!(f.kind, Some(Noun::Spell | Noun::Card | Noun::Token))
        && !matches!(n, Num::Sg)
        && f.alts.len() == 2
        && f.or.is_none()
        && extra == 0;
    if spells_each {
        let once = out(|o| {
            if printed == f.alts {
                render(o, &printed);
            } else {
                let once = out(|o| render(o, &printed));
                let again = out(|o| render(o, &f.alts));
                syn::distributed(o, once, again);
            }
            kind_noun(o, f.kind.as_ref().unwrap(), n);
        });
        let each = |join: &str| {
            out(|o| {
                for (i, g) in f.alts.iter().enumerate() {
                    if i > 0 {
                        o.w(join);
                    }
                    groups_words(o, std::slice::from_ref(g), false, n, 0, another);
                    kind_noun(o, f.kind.as_ref().unwrap(), n);
                }
            })
        };
        syn::spells_and_spells(o, once, each("and"), each("and/or"));
    } else if printed == f.alts {
        render(o, &printed);
    } else {
        let once = out(|o| render(o, &printed));
        let again = out(|o| render(o, &f.alts));
        syn::distributed(o, once, again);
    }
    if let (Some(k), false) = (&f.kind, spells_each) {
        kind_noun(o, k, n);
    }
    let mut chain = Vec::new();
    if let (Some(_), false) = (&f.or, or_kind) {
        let mut next = f.or.as_deref();
        while let Some(x) = next {
            chain.push(x);
            next = x.or.as_deref();
        }
    }
    // "a creature card or a planeswalker card from your graveyard", "target
    // spell or nonland permanent an opponent controls": what holds of each
    // kind, said once after the last (as `filter` shares it).
    // "… or another colorless permanent you control" says its own.
    let another = chain
        .iter()
        .any(|x| x.posts.first() == Some(&Post::OtherThanSelf));
    let shared: &[Post] = match chain.last() {
        _ if another => &[],
        Some(l) if !l.posts.is_empty() && f.posts.ends_with(&l.posts) => &l.posts,
        Some(l) => match l.posts.last() {
            Some(q) if f.posts.last() == Some(q) => std::slice::from_ref(q),
            _ => &[],
        },
        None => &[],
    };
    let without_zone = |ps: &[Post]| -> Vec<Post> {
        match ps.strip_suffix(shared) {
            Some(rest) if !shared.is_empty() => rest.to_vec(),
            _ => ps.to_vec(),
        }
    };
    let mut said = without_zone(&f.posts);
    // "target creature you cast this turn" (Cycle of Life): only a spell
    // is still to be cast, so Oracle says a permanent's past casting in
    // the present ([cast-this-turn-permanent]).
    if f.kind != Some(Noun::Spell) {
        for q in &mut said {
            if let Post::CastThisTurn(w) = q {
                *q = Post::WillCastThisTurn(w.clone());
            }
        }
    }
    posts(o, &said, n);
    // "instant spell, sorcery spell, activated ability, or triggered
    // ability": a chain of kinds, listed.
    let len = chain.len() + 1;
    for (i, x) in chain.iter().enumerate() {
        if kinds_after {
            kinds_sep(o, f.alts.len(), f.alts.len() + 1);
        } else {
            kinds_sep(o, i + 1, len);
        }
        let last = i + 1 == chain.len();
        let alone = Filter {
            or: None,
            posts: if last {
                x.posts.clone()
            } else {
                without_zone(&x.posts)
            },
            ..(*x).clone()
        };
        // "a colorless spell you control or another colorless permanent you
        // control" (Echoes of Eternity).
        let mut alone = alone;
        if alone.posts.first() == Some(&Post::OtherThanSelf) {
            alone.posts.remove(0);
            o.w("another");
        }
        // "a black or red permanent, spell, or card": the colors the first
        // kind was said with belong to each kind after it.
        if !f.alts.is_empty() && alone.alts == f.alts {
            let once = Filter {
                alts: vec![],
                ..alone.clone()
            };
            let once = out(|o| filter(o, &once, n));
            let again = out(|o| filter(o, &alone, n));
            syn::distributed(o, once, again);
        } else {
            filter(o, &alone, n);
        }
    }
}

fn groups_words(
    o: &mut Out,
    groups: &[Vec<Adj>],
    nouns: bool,
    n: Num,
    extra: usize,
    another: bool,
) {
    // "white or blue instant or sorcery" (Mindsparker): each colour with
    // each type, said as the colours and then the types ([colours-by-types]).
    if let (Some((cs, ts)), 0) = (colours_by_types(groups), extra) {
        for (i, c) in cs.iter().enumerate() {
            kinds_sep(o, i, cs.len());
            adj(o, c, None);
        }
        for (j, t) in ts.iter().enumerate() {
            kinds_sep(o, j, ts.len());
            adj(o, t, (nouns && j + 1 == ts.len()).then_some(n));
        }
        return;
    }
    let len = groups.len() + extra;
    // "the basic, Sphere, and Locus lands": in a list with a group of no
    // type at all, a group of subtypes before a last group that ends in a
    // card type shares that type, so it is no noun. Elsewhere Oracle
    // pluralizes each ("Officers, Artificers, … and Spacecraft creatures").
    let shared_type = groups
        .last()
        .is_some_and(|l| matches!(l.last(), Some(Adj::Type(_))))
        && groups.iter().any(|g| !g.iter().any(is_typed));
    for (i, g) in groups.iter().enumerate() {
        let attributive =
            shared_type && i + 1 < groups.len() && !g.iter().any(|a| matches!(a, Adj::Type(_)));
        let mut g = &g[..];
        if another && i > 0 && g.first() == Some(&Adj::State(State::Other)) {
            o.w("or another");
            g = &g[1..];
        } else {
            kinds_sep(o, i, len);
        }
        for (j, a) in g.iter().enumerate() {
            if j > 0 && is_non(&g[j - 1]) && is_non(a) {
                syn::adj_comma(o);
            }
            // "four or more nonlands": a lone "non-" type is the noun.
            let lone_non = g.len() == 1 && matches!(a, Adj::Non(_));
            let is_noun = nouns && !attributive && j + 1 == g.len() && (is_typed(a) || lone_non);
            adj(o, a, is_noun.then_some(n));
        }
    }
}

fn is_non(a: &Adj) -> bool {
    matches!(
        a,
        Adj::Non(_)
            | Adj::NonColor(_)
            | Adj::State(State::Nontoken | State::Nonattacking | State::Nonblocking)
    )
}

/// "cards you own in exile", "creature cards in your graveyard that were
/// put there from the battlefield this turn": with an owner who is you or
/// that player, or with where they came from, Oracle says the zone "in"
/// whatever the verb. An opponent's cards are put "from exile" (Ruin
/// Processor), and nothing is "in" outside the game.
fn posts(o: &mut Out, ps: &[Post], n: Num) {
    let outside = ps.contains(&Post::In(Zone::OutsideTheGame));
    // "a card you own in exile with a study counter on it" (Kianne), but
    // "a card you own with a silver counter on it from exile" (Karn) and
    // "target card with flashback you own from exile" (Rootcoil Creeper).
    let more_after_zone = ps
        .iter()
        .position(|p| matches!(p, Post::In(_)))
        .is_some_and(|k| k + 1 < ps.len());
    let said_in = ps.iter().any(|p| match p {
        // "exile target creature card from an opponent's graveyard that
        // was put there from the battlefield this turn" (Lobelia
        // Sackville-Baggins): an opponent's graveyard follows the verb.
        Post::PutThereThisTurn {
            from: Some(Zone::Battlefield),
        } => !ps.contains(&Post::In(Zone::Graveyard(Player::AnOpponent))),
        // "Exile target creature card from a graveyard that was put there
        // this turn" (Abyssal Harvester): with no origin, the verb's word.
        Post::PutThereThisTurn { from: None } => false,
        // "choose target artifact or creature card in an opponent's
        // graveyard that was put there from their library this turn"
        // (Captain N'ghathrod), "in a graveyard that was put there from
        // anywhere this turn" (Reenact the Crime).
        Post::PutThereThisTurn { from: Some(_) } => true,
        // "Put target land card in a graveyard that was milled this turn
        // onto the battlefield" (Tato Farmer).
        Post::MilledThisTurn => true,
        // "return all cards in your graveyard destroyed this way"
        // (Cleansing Meditation), but "the chosen card from your graveyard".
        Post::Marked(_) => more_after_zone,
        Post::Owner(Player::AnOpponent | Player::EachOpponent) => false,
        Post::Owner(_) => !outside && more_after_zone,
        _ => false,
    });
    if said_in {
        zone_from(false, || posts_said(o, ps, n))
    } else {
        posts_said(o, ps, n)
    }
}

fn posts_said(o: &mut Out, ps: &[Post], n: Num) {
    let mut i = 0;
    while i < ps.len() {
        // "a creature you own but don't control".
        if let (Post::Owner(Player::You), Some(Post::NotControlledBy(Player::You))) =
            (&ps[i], ps.get(i + 1))
        {
            post(o, &ps[i], n);
            o.w("but don't control");
            i += 2;
            continue;
        }
        // "nonland permanents you own and control".
        if let (Post::Owner(Player::You), Some(Post::Controller(Player::You))) =
            (&ps[i], ps.get(i + 1))
        {
            post(o, &ps[i], n);
            o.w("and control");
            i += 2;
            continue;
        }
        // "creatures you control but don't own", "spells you cast but don't own".
        if let (
            Post::Controller(Player::You) | Post::Cast(Player::You),
            Some(Post::NotOwnedBy(Player::You)),
        ) = (&ps[i], ps.get(i + 1))
        {
            post(o, &ps[i], n);
            o.w("but don't own");
            i += 2;
            continue;
        }
        // "creatures other than ~ and the chosen creature" (Zenos yae
        // Galvus): "other than" said once ([other-than-self-and]).
        if let (Post::OtherThanSelf, Some(Post::OtherThanObject(x))) = (&ps[i], ps.get(i + 1)) {
            post(o, &ps[i], n);
            o.w("and");
            objects(o, x);
            i += 2;
            continue;
        }
        // "that each have a different mana value 3 or less": the bound
        // follows the post that says the values differ.
        if let (Post::DifferentValues(s), Some(Post::With(c))) = (&ps[i], ps.get(i + 1)) {
            if c.stat == *s {
                o.w("that each have a different");
                o.w(stat_name(*s));
                comparison(o, c.op, &c.value);
                i += 2;
                continue;
            }
        }
        // "permanent of that player's choice that one of your opponents
        // controls" (Bladegriff Prototype), "permanents you own that your
        // opponents control" (Zedruu): a controller after another clause
        // is said with "that".
        if i > 0
            && match (&ps[i - 1], &ps[i]) {
                // "of an opponent's choice they control" (Arena): the chooser
                // again needs no "that".
                (Post::ChosenBy(_), Post::Controller(Player::That)) => false,
                (Post::ChosenBy(_) | Post::Owner(_), Post::Controller(_)) => true,
                _ => false,
            }
        {
            o.w("that");
        }
        post(o, &ps[i], n);
        i += 1;
    }
}

fn that_is(o: &mut Out, n: Num) {
    match n {
        Num::Sg => o.w("that's"),
        Num::Pl => o.w("that are"),
        Num::Any => syn::that_is(o),
    }
}

/// "exactly two colors".
fn exactly_colors(o: &mut Out, k: u32) {
    o.w("exactly");
    syn::number(o, k);
    o.w(if k == 1 { "color" } else { "colors" });
}

fn post(o: &mut Out, q: &Post, n: Num) {
    match q {
        Post::FromSource(g) => {
            let one = out(|o| {
                o.w("from a");
                for a in g {
                    adj(o, a, None);
                }
                o.w("source");
            });
            // "abilities from black sources" ([cant-be-target-of]).
            let several = out(|o| {
                o.w("from");
                for a in g {
                    adj(o, a, None);
                }
                o.w("sources");
            });
            syn::one_or_several(o, one, several);
        }
        Post::Controller(Player::You) => syn::already_control(o),
        Post::Controller(p) => {
            player(o, p);
            o.verb("control", player_num(p));
        }
        Post::NotDuringControllersTurn => {
            o.w("whose controller isn't taking this turn");
        }
        Post::NotControlledBy(Player::You) => o.w("you don't control"),
        Post::NotControlledBy(p) => {
            player(o, p);
            o.verb("don't control", player_num(p));
        }
        Post::Owner(Player::You) => o.w("you own"),
        Post::NotOwnedBy(p) => {
            player(o, p);
            o.verb("don't own", player_num(p));
        }
        Post::NamedCard(name) => {
            o.w("named");
            o.w(name);
        }
        Post::Owner(p) => {
            player(o, p);
            o.verb("own", player_num(p));
        }
        Post::In(Zone::Battlefield) => {
            syn::on_from(o);
            o.w("the battlefield");
        }
        Post::In(z @ Zone::AnyOf(v)) => {
            let each = out(|o| {
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        o.w("or");
                    }
                    in_or_from(o, x);
                    zone(o, &Zone::AnyOf(vec![x.clone()]));
                }
            });
            let once = out(|o| {
                in_or_from(o, z);
                zone(o, z);
            });
            syn::zone_each_from(o, each, once);
        }
        Post::In(z) => {
            in_or_from(o, z);
            zone(o, z);
        }
        Post::CastFrom(z) => from_zone(o, z),
        // [with-its-stat]: "with that spell's mana value".
        Post::With(
            c @ Compare {
                stat: Stat::ManaValue,
                op: Op::Eq,
                value: Amount::ManaValueOf(x),
            },
        ) if x.quant != Quant::SelfRef => {
            let spelled = out(|o| {
                syn::each_with(o);
                compare_words(o, c);
            });
            let short = out(|o| {
                o.w("with");
                objects(o, x);
                o.tok(Tok::Possessive);
                o.w("mana value");
            });
            syn::with_its_stat(o, spelled, short);
        }
        Post::With(c) => {
            syn::each_with(o);
            compare_words(o, c);
        }
        Post::EnchantedBy(by) => {
            syn::enchanted_by(o);
            objects(o, by);
        }
        Post::Base(c) => {
            o.w("with base");
            compare_words(o, c);
        }
        Post::BasePt(pt) => {
            o.w("with base power and toughness");
            o.tok(Tok::Pt(*pt));
        }
        // "with fifteen or more black mana symbols among their mana costs".
        Post::Total(Compare {
            stat: s @ Stat::ManaSymbols(_),
            op: Op::Ge,
            value: Amount::N(k),
        }) => {
            o.w("with");
            syn::number(o, *k);
            o.w("or more");
            o.w(stat_name(*s));
            o.w("among their mana costs");
        }
        Post::Total(c) => {
            o.w("with total");
            compare_words(o, c);
        }
        Post::WithKeyword(k) => {
            o.w("with");
            o.w(k);
        }
        Post::WithoutKeyword(k) => {
            o.w("without");
            o.w(k);
        }
        Post::WithCounter(kind) => {
            syn::with_counter(o);
            if let Some(k) = kind {
                counter_kind(o, k);
            }
            o.noun("counter", Num::Any);
            o.w("on");
            syn::it(o);
        }
        // The printed name is the card's own, which the text says as ~.
        Post::Named(_) => {
            o.w("named");
            o.tok(Tok::SelfRef);
        }
        Post::Targets(x) => {
            o.w("that");
            o.verb("target", n);
            objects(o, x);
        }
        Post::TargetsRecipient(r) => {
            o.w("that");
            o.verb("target", n);
            recipient(o, r);
        }
        Post::TargetsOnly(x) => {
            o.w("that");
            o.verb("target", n);
            o.w("only");
            if x.quant == Quant::One {
                o.w("a single");
                filter(o, &x.filter, Num::Sg);
            } else {
                objects(o, x);
            }
        }
        // "that's a land card", "that are black or red": the verb agrees
        // with the objects.
        Post::ThatIs(f) if n == Num::Pl => {
            o.w("that are");
            filter(o, f, Num::Pl);
        }
        // [ability-of]
        Post::AbilityOf(source) => {
            o.w("of");
            objects(o, source);
        }
        // "a spell that's both red and white" ([both-colors]).
        Post::ThatIs(Filter {
            alts,
            kind: None,
            posts,
            or: None,
        }) if posts.is_empty()
            && matches!(&alts[..], [a] if a.len() == 2 && a.iter().all(|x| matches!(x, Adj::Color(_)))) =>
        {
            o.w("that's both");
            for (i, c) in alts[0].iter().enumerate() {
                if i == 1 {
                    o.w("and");
                }
                adj(o, c, None);
            }
        }
        Post::ThatIs(f) => {
            o.w("that's");
            if has_noun(f) {
                o.w("a");
            }
            filter(o, f, Num::Sg);
        }
        Post::Attacking => {
            that_is(o, n);
            o.w("attacking");
        }
        Post::Blocking => {
            that_is(o, n);
            o.w("blocking");
        }
        Post::AttachedToIt => o.w("attached to it"),
        Post::WithAttached(x) => {
            o.w("with");
            objects(o, x);
            o.w("attached to it");
        }
        Post::WasAttachedToIt => {
            o.w("that");
            syn::was_or_were(o);
            o.w("attached to it");
        }
        Post::ControlledThen(w) => {
            player(o, w);
            o.w("controlled");
        }
        Post::Parity { stat, parity } => {
            o.w("with");
            let word = match parity {
                Parity::Odd => "odd",
                Parity::Even => "even",
            };
            match (stat, n) {
                (Stat::ManaValue, Num::Pl) => o.w(&format!("{word} mana values")),
                _ => {
                    if n == Num::Sg {
                        o.w("an");
                    }
                    o.w(word);
                    o.w(stat_name(*stat));
                }
            }
        }
        Post::OfChosenParity(s) => {
            o.w("with");
            o.w(stat_name(*s));
            syn::chosen_quality(o);
        }
        Post::AttachedTo(x) | Post::WasAttachedTo(x) => {
            let full = out(|o| that_is(o, n));
            syn::relative_left_out(o, full);
            o.w("attached to");
            objects(o, x);
        }
        Post::OtherThanObject(x) => {
            o.w("other than");
            objects(o, x);
        }
        Post::Except(f) => {
            syn::except_for(o);
            filter(o, f, Num::Pl);
        }
        Post::OfChosenType => o.w("of the chosen type"),
        // Only "your choice" is read, as for a color.
        Post::OfTypeOfChoice { set, .. } => o.w(match set {
            TypeChoice::Card => "of the card type of your choice",
            TypeChoice::Creature => "of the creature type of your choice",
        }),
        Post::OfNthChosenType(n) => {
            o.w("of");
            syn::nth_chosen_type(o, Some(*n));
        }
        Post::OfChosenKind => o.w("of the chosen kind"),
        Post::OfChosenColor => o.w("of the chosen color"),
        Post::OfThatType => o.w("of that type"),
        Post::OfThatColor => o.w("of that color"),
        Post::Not(q) if matches!(&**q, Post::Marked(_)) => {
            if let Post::Marked(m) = &**q {
                let that = out(|o| {
                    o.w(if n == Num::Sg {
                        "that wasn't"
                    } else {
                        "that weren't"
                    });
                    o.w(marked_word(*m));
                    o.w("this way");
                });
                let not = out(|o| {
                    o.w("not");
                    o.w(marked_word(*m));
                    o.w("this way");
                });
                if *m == Marked::PutOntoBattlefield {
                    let left_out = out(|o| {
                        o.w(if n == Num::Sg {
                            "that wasn't"
                        } else {
                            "that weren't"
                        });
                        o.w(marked_word(*m));
                    });
                    syn::put_this_way_left_out(o, that, not, left_out);
                } else {
                    syn::not_marked_this_way(o, that, not);
                }
            }
        }
        Post::Not(q) if matches!(&**q, Post::ThatIs(_)) => {
            if n == Num::Sg {
                syn::that_isnt(o);
            } else {
                o.w("that aren't");
            }
            if let Post::ThatIs(f) = &**q {
                // "that isn't a Dragon", "that aren't enchanted".
                let state = f.alts.iter().flatten().all(|a| matches!(a, Adj::State(_)));
                if !state {
                    o.w("a");
                }
                filter(o, f, if state { n } else { Num::Sg });
            }
        }
        // "each permanent unless it's colorless or it's only the color its
        // controller chose": what each must not be, one "it's" per kind.
        Post::Not(q) if matches!(&**q, Post::Either(v) if v.iter().any(|q| matches!(q, Post::OnlyColorChosenBy(_)))) => {
            if let Post::Either(v) = &**q {
                o.w("unless");
                for (i, q) in v.iter().enumerate() {
                    if i > 0 {
                        o.w("or");
                    }
                    o.w("it's");
                    match q {
                        Post::ThatIs(f) => filter(o, f, Num::Sg),
                        Post::OnlyColorChosenBy(w) => only_color_chosen_by(o, w),
                        q => post(o, q, n),
                    }
                }
            }
        }
        Post::ChoseWord(w) => {
            o.w("who chose");
            o.w(w);
        }
        Post::OnlyColorChosenBy(w) => {
            that_is(o, n);
            only_color_chosen_by(o, w);
        }
        // "with no counters on it".
        // "not named ~".
        Post::Not(q) if matches!(&**q, Post::Named(_)) => {
            o.w("not named");
            o.tok(Tok::SelfRef);
        }
        Post::Not(q) if matches!(&**q, Post::WithCounter(None)) => {
            o.w("with no counters on");
            syn::it(o);
        }
        Post::Not(q) if matches!(&**q, Post::WithAbilities) => o.w("with no abilities"),
        // "without a fate counter on it".
        Post::Not(q) if matches!(&**q, Post::WithCounter(Some(_))) => {
            if let Post::WithCounter(Some(k)) = &**q {
                // "creatures with no +1/+1 counters on them" (Hindervines):
                // the plural's own wording.
                if n == Num::Pl {
                    o.w("with no");
                    counter_kind(o, k);
                    o.w("counters on them");
                } else {
                    o.w("without a");
                    counter_kind(o, k);
                    o.w("counter on");
                    syn::it(o);
                }
            }
        }
        // "each opponent who didn't discard a nonland card this way"
        // (Kroxa, Titan of Death's Hunger).
        Post::Not(q) if matches!(&**q, Post::DidThisWay(e) if matches!(&**e, Event::Discards { .. })) => {
            if let Post::DidThisWay(e) = &**q {
                if let Event::Discards { what, .. } = &**e {
                    o.w("who didn't discard");
                    objects(o, what);
                    o.w("this way");
                }
            }
        }
        // "that didn't attack this turn" ([didnt-attack]).
        Post::Not(q) if matches!(&**q, Post::Attacked { .. }) => {
            if let Post::Attacked { this_combat } = &**q {
                o.w("that didn't attack");
                o.w(if *this_combat {
                    "this combat"
                } else {
                    "this turn"
                });
            }
        }
        Post::Not(q) => {
            o.w(if n == Num::Sg {
                "that isn't"
            } else {
                "that aren't"
            });
            match &**q {
                Post::ExactlyColors(k) => exactly_colors(o, *k),
                q => post(o, q, n),
            }
        }
        Post::ExactlyColors(k) => {
            that_is(o, n);
            exactly_colors(o, *k);
        }
        Post::EnteredThisTurn => o.w("that entered this turn"),
        Post::EnteredUnderThisTurn(p) => {
            let that = out(|o| {
                o.w("that entered");
                syn::the_battlefield(o);
                o.w("under");
                whose(o, p);
                o.w("control this turn");
            });
            match p {
                Player::You => syn::you_had_enter(o, that),
                _ => o.add(that),
            }
        }
        p if p.is_pool() => syn::from_among_them(o),
        // "from among cards in exile with page counters on them" (Tasha).
        // but "from among face-up cards your opponents own from exile"
        // (Ashiok).
        Post::FromAmong(x) => {
            let theirs = x
                .filter
                .posts
                .iter()
                .any(|p| matches!(p, Post::Owner(Player::AnOpponent | Player::EachOpponent)));
            zone_from(theirs, || from_among(o, x))
        }
        // [most-life]
        Post::Greatest {
            stat: Stat::Life,
            or_tied,
        } => {
            o.w("with the most life");
            if *or_tied {
                o.w("or tied for most life");
            }
        }
        Post::Greatest { stat, or_tied } => {
            o.w("with the greatest");
            o.w(stat_name(*stat));
            if *or_tied {
                o.w("or tied for the greatest");
                o.w(stat_name(*stat));
            }
        }
        Post::DidThisWay(e) => match &**e {
            Event::CountersPut { .. } => {
                o.w("that had a counter put on");
                syn::it(o);
                o.w("this way");
            }
            e => {
                o.w("who");
                did(o, e);
                o.w("this way");
            }
        },
        Post::SameName => syn::same_name(o),
        Post::DifferentValues(s) => syn::different_values(o, *s),
        Post::OneOrMoreColors => {
            that_is(o, n);
            o.w("one or more colors");
        }
        Post::AttackingAnyOf(v) => {
            that_is(o, n);
            o.w("attacking");
            for (i, r) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and/or");
                }
                recipient(o, r);
            }
        }
        Post::WithChosenName => o.w("with the chosen name"),
        Post::OfEachPermanentType => o.w("of each permanent type"),
        Post::OtherThanSelf => syn::other_than_self(o, out(|o| objects(o, &self_ref()))),
        Post::Cast(Player::You) => o.w("you cast"),
        Post::Cast(p) => {
            player(o, p);
            o.verb("cast", player_num(p));
        }
        Post::ExiledWith(x) if x.quant == Quant::SelfRef => {
            o.w("exiled with");
            let named = out(|o| objects(o, x));
            syn::exiled_with_it(o, named);
        }
        Post::ExiledWith(x) => {
            o.w("exiled with");
            objects(o, x);
        }
        Post::UsedToCraft(x) => {
            o.w("used to craft");
            objects(o, x);
        }
        Post::Convoked(x) => {
            o.w("that convoked");
            objects(o, x);
        }
        Post::Devoured(x) if x.quant == Quant::SelfRef => o.w("it devoured"),
        Post::Devoured(x) => {
            objects(o, x);
            o.w("devoured");
        }
        Post::SharesType { card_type, with } => {
            o.w("that");
            o.verb("share", n);
            syn::shares_a(o);
            o.w(card_type);
            o.w("type");
            if let Some(x) = with {
                o.w("with");
                objects(o, x);
            }
        }
        Post::SharesColor(with) => {
            o.w("that");
            o.verb("share", n);
            o.w("a color");
            if let Some(x) = with {
                o.w("with");
                objects(o, x);
            }
        }
        // Only said as "the token" (`objects`), where it is the first post.
        Post::CreatedWith(x) => {
            o.w("created with");
            objects(o, x);
        }
        Post::WithBasicLandType => o.w("with a basic land type"),
        Post::WithSingleTarget => o.w("with a single target"),
        Post::WithOneOrMoreTargets => o.w("with one or more targets"),
        Post::WithAbilities => o.w("with abilities"),
        Post::ChosenBy(Player::You) => o.w("of your choice"),
        // "that attacking player may tap or untap target permanent of their
        // choice" (Curse of Inertia): only ever said after that player.
        Post::ChosenBy(Player::That | Player::AttackingPlayer) => {
            o.w("of");
            syn::their(o);
            o.w("choice");
        }
        // "That player or that planeswalker's controller … sacrifices seven
        // permanents of their choice" (Nicol Bolas, Planeswalker): whichever
        // of the two was named ([that-player-or-controller]).
        Post::ChosenBy(p) if that_or_controller(p) => {
            o.w("of");
            syn::their(o);
            o.w("choice");
        }
        Post::AtRandom => o.w("at random"),
        Post::ChosenBy(p) => {
            o.w("of");
            whose(o, p);
            o.w("choice");
        }
        Post::PowerOrToughness { op, value } => {
            o.w("with power or toughness");
            comparison(o, *op, value);
        }
        Post::DiedThisTurn => o.w("that died this turn"),
        Post::DiedUnderControlThisTurn(who) => {
            let under = out(|o| {
                o.w("that died under");
                whose(o, who);
                o.w("control this turn");
            });
            let controlled = out(|o| {
                player(o, who);
                o.w("controlled that died this turn");
            });
            syn::you_controlled_died(o, under, controlled);
        }
        Post::CrewedThisTurn { what, saddle } => {
            o.w(if *saddle {
                "that saddled"
            } else {
                "that crewed"
            });
            objects(o, what);
            o.w("this turn");
        }
        Post::MilledThisTurn => {
            o.w("that");
            match n {
                Num::Sg => o.w("was"),
                Num::Pl => o.w("were"),
                Num::Any => syn::was_or_were(o),
            }
            o.w("milled this turn");
        }
        Post::PutThereThisTurn { from } => {
            o.w("that");
            match n {
                Num::Sg => o.w("was"),
                Num::Pl => o.w("were"),
                Num::Any => syn::was_or_were(o),
            }
            o.w("put there");
            if let Some(z) = from {
                from_zone(o, z);
            }
            o.w("this turn");
        }
        Post::From(x) => {
            o.w("from");
            objects(o, x);
        }
        Post::InPile(x) => {
            o.w("in");
            objects(o, x);
        }
        Post::InManaCostOf(x) => {
            o.w("in");
            let of = out(|o| {
                o.w("the mana costs of");
                objects(o, x);
            });
            let possessive = out(|o| {
                possessive_of(o, x);
                syn::mana_cost_or_costs(o);
            });
            syn::mana_costs_of(o, of, possessive);
        }
        Post::FromHand(_) => syn::from_hand(o),
        Post::GreatestAmong { stat, among } => {
            o.w("with the greatest");
            o.w(stat_name(*stat));
            o.w("among");
            objects(o, among);
        }
        Post::Least(stat) => {
            o.w("with the least");
            o.w(stat_name(*stat));
        }
        Post::LeastAmong { stat, among } => {
            o.w("with the least");
            o.w(stat_name(*stat));
            o.w("among");
            objects(o, among);
        }
        Post::DealtDamageThisWay => o.w("dealt damage this way"),
        Post::WasDealtDamageThisTurn { by, combat } => {
            let rest = out(|o| {
                o.w("dealt");
                if *combat {
                    o.w("combat");
                }
                o.w("damage");
                if let Some(by) = by {
                    o.w("by");
                    objects(o, by);
                }
                o.w("this turn");
            });
            syn::dealt_relative(o, rest);
        }
        Post::DealtDamageThisTurn(to) => {
            o.w("that dealt damage");
            if let Some(to) = to {
                o.w("to");
                player(o, to);
            }
            o.w("this turn");
        }
        Post::ControllerIs(of) => {
            o.w("whose controller");
            if matches!(**of, Post::WasDealtDamageThisTurn { .. }) {
                o.w("was");
            }
            post(o, of, Num::Sg);
        }
        Post::WasCastThisTurn => {
            syn::relative_left_out(o, out(|o| o.w("that were")));
            o.w("cast this turn");
        }
        Post::LostLifeThisTurn => o.w("who lost life this turn"),
        Post::ControlsMoreThan { what, than } | Post::ControlsFewerThan { what, than } => {
            o.w("who");
            o.verb("control", n);
            o.w(if matches!(q, Post::ControlsMoreThan { .. }) {
                "more"
            } else {
                "fewer"
            });
            filter(o, what, Num::Pl);
            o.w("than");
            match than {
                Player::That => o.w("they do"),
                Player::You => syn::you_do(o),
                p => player(o, p),
            }
        }
        Post::HasMoreThan { what, than } => {
            o.w("who has more");
            match what {
                Holding::Life => o.w("life"),
                Holding::CardsInHand => {
                    o.w("cards in");
                    syn::own(o, &Player::That);
                    o.w("hand");
                }
                Holding::CardsInGraveyard => o.w("cards in their graveyard"),
                Holding::Opponents => o.w("opponents"),
                Holding::Counters(k) => counters_held(o, k),
            }
            o.w("than");
            match than {
                Player::That => o.w("they do"),
                Player::You => syn::you_do(o),
                p => player(o, p),
            }
        }
        Post::OpponentOf(of) => {
            o.w("and is");
            match of {
                Player::That => o.w("their"),
                p => whose(o, p),
            }
            o.w("opponent");
        }
        Post::HasAtLeast { n: k, what } => {
            o.w("with");
            syn::number(o, *k);
            o.w("or more");
            match what {
                Holding::Life => o.w("life"),
                Holding::CardsInHand => o.w("cards in their hand"),
                Holding::CardsInGraveyard => o.w("cards in their graveyard"),
                Holding::Opponents => o.w("opponents"),
                Holding::Counters(k) => counters_held(o, k),
            }
        }
        Post::Attacked { this_combat } => {
            o.w("that attacked");
            o.w(if *this_combat {
                "this combat"
            } else {
                "this turn"
            });
        }
        Post::WereAttackedBy(who) => {
            player(o, who);
            o.w("attacked this turn");
        }
        Post::AttackedThisTurn(v) => {
            o.w("who attacked");
            attacked_list(o, v);
            o.w("this turn");
        }
        Post::WhoControls(x) => {
            o.w("who");
            o.verb("control", n);
            objects(o, x);
        }
        Post::WhoOwns(x) => {
            o.w("who");
            o.verb("own", n);
            o.w("one or more of");
            objects(o, x);
        }
        Post::CouldProduce(m) => {
            o.w("that could produce");
            mana(o, m);
        }
        // "with flying or reach" ([with-keyword-or]).
        Post::Either(v) if v.iter().all(|q| matches!(q, Post::WithKeyword(_))) => {
            o.w("with");
            for (i, q) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                if let Post::WithKeyword(k) = q {
                    o.w(k);
                }
            }
        }
        Post::Either(v) => {
            o.w("that is");
            for (i, q) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                match q {
                    Post::ThatIs(f) => filter(o, f, Num::Sg),
                    Post::CouldProduce(m) => {
                        o.w("could produce");
                        mana(o, m);
                    }
                    q => post(o, q, n),
                }
            }
        }
        Post::CardTypesAmongAtLeast(k) => {
            o.w("with");
            syn::number(o, *k);
            o.w("or more card types among them");
        }
        Post::SameNameAs(x) if is_bare_antecedent(x) => {
            let said = out(|o| {
                o.w("with the same name as");
                objects(o, x);
            });
            syn::same_name_as_it(o, said);
        }
        Post::SameNameAs(x) => {
            o.w("with the same name as");
            objects(o, x);
        }
        Post::PutIntoThisWay(to) => {
            syn::that_was(o);
            o.w("put into");
            zone(o, to);
            o.w("this way");
        }
        Post::MarkedFrom { how, from } => {
            o.w(marked_word(*how));
            o.w("from");
            zone(o, from);
            o.w("this way");
        }
        Post::WithThatName => o.w("with that name"),
        Post::Cleave(v) => {
            o.tok(Tok::Other('['));
            posts(o, v, n);
            o.tok(Tok::Other(']'));
        }
        Post::OtherThan(f) => {
            o.w("other than a");
            filter(o, f, Num::Sg);
        }
        // "each permanent sacrificed this turn": by any player.
        Post::DoneThisTurn {
            who: Player::APlayer,
            verbs,
        } if verbs == &[PastVerb::Sacrificed] => o.w("sacrificed this turn"),
        Post::DoneThisTurn { who, verbs } => {
            match who {
                Player::You => o.w("you've"),
                p => {
                    player(o, p);
                    o.w("has");
                }
            }
            for (i, v) in verbs.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                o.w(match v {
                    PastVerb::Cycled => "cycled",
                    PastVerb::Discarded => "discarded",
                    PastVerb::Sacrificed => "sacrificed",
                });
            }
            o.w("this turn");
        }
        Post::CastThisTurn(Player::That) => {
            syn::they_have(o);
            o.w("cast this turn");
        }
        Post::CastThisTurn(_) => o.w("you've cast this turn"),
        Post::WillCastThisTurn(Player::That) => {
            syn::they_cast(o);
            o.w("this turn");
        }
        Post::WillCastThisTurn(_) => o.w("you cast this turn"),
        Post::WithAbilityOf(k) => {
            let kind = out(|o| adj(o, &Adj::Ability(*k), None));
            syn::with_ability(o, kind, n);
        }
        Post::WithNonManaAbilityOf(k) => {
            let kind = out(|o| adj(o, &Adj::Ability(*k), None));
            syn::with_ability(o, kind, n);
            syn::not_mana_ability(o);
        }
        Post::XInManaCost | Post::NoXInManaCost => {
            let in_cost = out(|o| {
                o.w(if *q == Post::XInManaCost {
                    "with"
                } else {
                    "without"
                });
                o.w("{X} in");
                syn::its(o);
                o.w("mana");
                // "cards with {X} in their mana cost" (Rosheen, Roaring
                // Prophet): each card has one.
                let agreeing = out(|o| o.noun("cost", n));
                syn::cost_or_costs(o, agreeing);
            });
            if *q == Post::XInManaCost {
                syn::cost_contains_x(o, in_cost);
            } else {
                o.add(in_cost);
            }
        }
        Post::RepeatedManaSymbol => {
            o.w("with more than one of the same mana symbol in");
            syn::its(o);
            o.w("mana cost");
        }
        Post::ManaCost(v) => {
            o.w("with mana cost");
            for (i, m) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                mana(o, m);
            }
        }
        Post::AttackingPlayer(p) => {
            let mut long = Out::default();
            that_is(&mut long, n);
            long.w("attacking");
            player(&mut long, p);
            let mut short = Out::default();
            short.w("attacking");
            player(&mut short, p);
            syn::that_is_attacking(o, long, short);
        }
        Post::BlockWith { other: x, how } => {
            let side = |o: &mut Out| match how {
                BlockHow::Blocks => o.w("blocking"),
                BlockHow::BlockedBy => o.w("blocked by"),
                BlockHow::Either => o.w("blocking or blocked by"),
            };
            let mut long = Out::default();
            that_is(&mut long, n);
            side(&mut long);
            objects(&mut long, x);
            let mut short = Out::default();
            side(&mut short);
            objects(&mut short, x);
            syn::that_is_blocking(o, long, short);
        }
        Post::On(x) if x.quant == Quant::Plural => {
            syn::counters_among(o);
            objects(o, x);
        }
        Post::On(x) => {
            o.w("on");
            objects(o, x);
        }
        Post::OnPlayer(who) => {
            player(o, who);
            o.verb("have", player_num(who));
        }
        Post::Marked(Marked::Exiled) => {
            let this_way = out(|o| {
                syn::that_was(o);
                o.w(marked_word(Marked::Exiled));
                o.w("this way");
            });
            syn::card_you_exiled(o, this_way);
        }
        Post::Marked(m) => {
            syn::that_was(o);
            o.w(marked_word(*m));
            o.w("this way");
        }
        Post::PutOntoBattlefieldWith(x) => {
            o.w("put onto the battlefield with");
            objects(o, x);
        }
        Post::MarkedBy {
            how: Marked::Found,
            by,
        } => {
            player(o, by);
            o.verb("find", player_num(by));
        }
        Post::MarkedBy { how, by } => {
            player(o, by);
            o.w(marked_word(*how));
            o.w("this way");
        }
        Post::DrawnThisTurn => o.w("drawn this turn"),
        Post::WhoDoesnt => {
            o.w("who");
            o.verb("don't", n);
        }
        Post::WhoDoes => {
            o.w("who");
            o.verb("do", n);
        }
        Post::WhoCant => o.w("who can't"),
        Post::NotIn(z) => {
            let prep = if *z == Zone::Battlefield { "on" } else { "in" };
            let that_isnt = out(|o| {
                o.w(if n == Num::Sg {
                    "that isn't"
                } else {
                    "that aren't"
                });
                o.w(prep);
                zone(o, z);
            });
            let not = out(|o| {
                o.w("not");
                o.w(prep);
                zone(o, z);
            });
            syn::not_in(o, that_isnt, not);
        }
        Post::DifferentNames => o.w("with different names"),
        Post::DifferentControllers => o.w("controlled by different players"),
        Post::NameOriginallyPrintedIn(set) => {
            o.w("with a name originally printed in the");
            o.w(match set {
                OriginalSet::ArabianNights => "arabian nights",
                OriginalSet::Antiquities => "antiquities",
                OriginalSet::Homelands => "homelands",
            });
            o.w("expansion");
        }
        Post::DifferentNameThan(x) => {
            o.w("with a different name than");
            objects(o, x);
        }
    }
}

fn compare_words(o: &mut Out, c: &Compare) {
    // "with lesser mana value": than the object the ability is about.
    let of = match (&c.value, c.stat) {
        (Amount::PowerOf(x), Stat::Power)
        | (Amount::ToughnessOf(x), Stat::Toughness)
        | (Amount::ManaValueOf(x), Stat::ManaValue) => Some(x),
        _ => None,
    };
    let relative = |o: &mut Out| {
        o.w(match c.op {
            Op::Le => "equal or lesser",
            Op::Lt => "lesser",
            Op::Ge => "equal or greater",
            Op::Gt => "greater",
            Op::Eq => "equal",
        });
        o.w(stat_name(c.stat));
    };
    let stated = |o: &mut Out| {
        o.w(stat_name(c.stat));
        comparison(o, c.op, &c.value);
    };
    match of {
        // "the same mana value as the revealed card".
        Some(x) if c.op == Op::Eq => {
            let a = out(|o| pronoun_or(o, x, relative, stated));
            let b = out(|o| {
                o.w("the same");
                o.w(stat_name(c.stat));
                o.w("as");
                objects(o, x);
            });
            syn::same_stat_as(o, a, b);
        }
        Some(x) => pronoun_or(o, x, relative, stated),
        None => stated(o),
    }
}

fn comparison(o: &mut Out, op: Op, value: &Amount) {
    if !is_measure(value) && !matches!(op, Op::Lt | Op::Gt) {
        if op == Op::Eq {
            syn::exactly(o);
        }
        amount(o, value);
        match op {
            Op::Le => o.w("or less"),
            Op::Ge => syn::or_more(o),
            _ => {}
        }
        return;
    }
    o.w(match op {
        Op::Le => "less than or equal to",
        Op::Ge => "greater than or equal to",
        Op::Lt => "less than",
        Op::Gt => "greater than",
        Op::Eq => "equal to",
    });
    measure(o, value);
}

// ---------------------------------------------------------------- zones

fn zone(o: &mut Out, z: &Zone) {
    match z {
        Zone::Hand(w) => {
            whose(o, w);
            o.noun("hand", possessor_num(w));
        }
        Zone::Graveyard(Player::Each) => syn::all_graveyards(o),
        Zone::Graveyard(w) => {
            whose(o, w);
            o.noun("graveyard", possessor_num(w));
        }
        Zone::AGraveyard => syn::a_graveyard(o),
        Zone::SingleGraveyard => o.w("a single graveyard"),
        Zone::ALibrary => syn::a_library(o),
        Zone::Library(w) => {
            whose(o, w);
            o.noun("library", possessor_num(w));
        }
        Zone::TopOfLibrary(w) => {
            o.w("the top of");
            library_of(o, w);
        }
        Zone::BottomOfLibrary(w) => {
            o.w("the bottom of");
            library_of(o, w);
        }
        Zone::TopOfGraveyard(w) | Zone::BottomOfGraveyard(w) => {
            o.w(if matches!(z, Zone::TopOfGraveyard(_)) {
                "the top of"
            } else {
                "the bottom of"
            });
            whose(o, w);
            o.noun("graveyard", possessor_num(w));
        }
        Zone::OwnersHand | Zone::OwnersGraveyard => {
            syn::its(o);
            o.noun("owner", Num::Any);
            o.tok(Tok::Possessive);
            o.noun(
                if *z == Zone::OwnersHand {
                    "hand"
                } else {
                    "graveyard"
                },
                Num::Any,
            );
        }
        Zone::OwnersLibraryTop => o.w("the top of its owner's library"),
        Zone::OwnersLibraryBottom => o.w("the bottom of its owner's library"),
        Zone::OwnersLibraryNthFromTop(n) => {
            o.w("its owner's library");
            o.w(ordinal_word(*n));
            o.w("from the top");
        }
        Zone::Battlefield => o.w("the battlefield"),
        Zone::Exile => o.w("exile"),
        Zone::Stack => o.w("the stack"),
        Zone::CommandZone => o.w("the command zone"),
        Zone::Anywhere => o.w("anywhere"),
        Zone::AnywhereOtherThan(z) => {
            o.w("anywhere other than");
            zone(o, z);
        }
        Zone::OutsideTheGame => o.w("outside the game"),
        // "your hand or graveyard": the possessive said once
        // ([hand-or-graveyard]).
        Zone::AnyOf(v)
            if v.len() >= 2
                && v.iter().all(|z| {
                    matches!(
                        (z, &v[0]),
                        (Zone::Hand(a) | Zone::Graveyard(a) | Zone::Library(a),
                         Zone::Hand(b) | Zone::Graveyard(b) | Zone::Library(b)) if a == b
                    )
                }) =>
        {
            let once = out(|o| {
                if let Zone::Hand(w) | Zone::Graveyard(w) | Zone::Library(w) = &v[0] {
                    whose(o, w);
                }
                for (i, z) in v.iter().enumerate() {
                    if i > 0 {
                        syn::list_conj(o, false);
                    }
                    o.w(match z {
                        Zone::Hand(_) => "hand",
                        Zone::Graveyard(_) => "graveyard",
                        _ => "library",
                    });
                }
            });
            let each = out(|o| {
                for (i, z) in v.iter().enumerate() {
                    if i > 0 {
                        syn::list_conj(o, false);
                    }
                    zone(o, z);
                }
            });
            syn::possessive_once(o, once, each);
        }
        Zone::AnyOf(v) => {
            for (i, z) in v.iter().enumerate() {
                if i > 0 {
                    syn::list_conj(o, false);
                }
                match z {
                    Zone::AGraveyard => o.w("graveyards"),
                    Zone::ALibrary => o.w("libraries"),
                    z => zone(o, z),
                }
            }
        }
        Zone::TopOrBottomOfLibrary(w) => {
            o.w("their choice of the top or bottom of");
            whose(o, w);
            o.w("library");
        }
        Zone::StartingDeck(w) => {
            whose(o, w);
            o.w("starting deck");
        }
    }
}

/// "their hands": a zone of several players is plural.
fn possessor_num(w: &Player) -> Num {
    match w {
        Player::That
        | Player::EachOpponent
        | Player::Each
        | Player::NTarget { .. }
        | Player::AnyNumberOfTarget
        | Player::AnyNumberOfTargetOpponents => Num::Any,
        _ => Num::Sg,
    }
}

fn ordinal_word(n: u32) -> &'static str {
    [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth", "eleventh", "twelfth",
    ][n as usize - 1]
}

/// Where "put" sends something: "onto the battlefield", "into your hand",
/// "on top of your library".
/// `yours`: you put it, so a choice of where is "your choice".
fn put_to(
    o: &mut Out,
    z: &Zone,
    tapped: bool,
    transformed: bool,
    under: &Option<Player>,
    yours: bool,
) {
    match z {
        Zone::TopOfLibrary(w) => {
            syn::back(o);
            o.w("on top of");
            library_of(o, w);
        }
        Zone::TopOrBottomOfLibrary(w) if yours => {
            o.w("on your choice of the top or bottom of");
            whose(o, w);
            o.w("library");
        }
        Zone::TopOrBottomOfLibrary(_) => {
            o.w("on");
            zone(o, z);
        }
        Zone::BottomOfLibrary(w) => {
            o.w("on the bottom of");
            library_of(o, w);
        }
        Zone::OwnersLibraryTop | Zone::OwnersLibraryBottom => {
            o.w(if *z == Zone::OwnersLibraryTop {
                "on top"
            } else {
                "on the bottom"
            });
            let said = out(|o| {
                o.w("of");
                syn::its(o);
                o.noun("owner", Num::Any);
                o.tok(Tok::Possessive);
                o.noun("library", Num::Any);
            });
            syn::of_library(o, said);
        }
        Zone::Battlefield => {
            o.w("onto");
            battlefield(o, tapped, transformed, under);
        }
        z => {
            o.w("into");
            zone(o, z);
        }
    }
}

fn battlefield(o: &mut Out, tapped: bool, transformed: bool, under: &Option<Player>) {
    o.w("the battlefield");
    match (tapped, transformed) {
        (true, true) => o.w("tapped and transformed"),
        (true, false) => o.w("tapped"),
        (false, true) => o.w("transformed"),
        _ => {}
    }
    match under {
        Some(Player::You) => o.w("under your control"),
        Some(_) => {
            o.w("under");
            syn::its(o);
            o.noun("owner", Num::Any);
            o.tok(Tok::Possessive);
            o.w("control");
        }
        None => {}
    }
}

/// Where "return … to" sends something.
fn destination(o: &mut Out, z: &Zone, tapped: bool, transformed: bool, under: &Option<Player>) {
    match z {
        Zone::Battlefield => battlefield(o, tapped, transformed, under),
        Zone::OwnersLibraryTop => o.w("the top of its owner's library"),
        z => zone(o, z),
    }
}

// ---------------------------------------------------------------- effects

/// Clauses in order, each joined to the last, ending in a period.
/// The sentence after a destroy: "They can't be regenerated."
fn cant_be_regenerated(o: &mut Out, what: &[&Objects]) {
    let types: Vec<String> = what
        .iter()
        .flat_map(|x| {
            x.filter.alts.iter().filter_map(|g| match g.last() {
                Some(Adj::Type(t)) => Some(t.clone()),
                _ => None,
            })
        })
        .collect();
    syn::regen_join(o);
    syn::destroyed(o, &types);
    o.w("can't be regenerated");
}

/// The zone a play or cast permission's objects are in or cast from.
fn zone_post(q: &Post) -> Option<Post> {
    match q {
        Post::In(z) | Post::CastFrom(z) => Some(Post::In(z.clone())),
        // "from among them" names no zone.
        p if p.is_pool() => None,
        Post::FromAmong(_) => Some(q.clone()),
        _ => None,
    }
}

/// Whether two permissions' objects come from the same zone.
fn same_zone(a: &Objects, b: &Objects) -> bool {
    let za: Vec<Post> = a.filter.posts.iter().filter_map(zone_post).collect();
    let zb: Vec<Post> = b.filter.posts.iter().filter_map(zone_post).collect();
    !za.is_empty() && za == zb
}

/// The destroys inside a branch ("if", "where", "instead", an option) that
/// stop regeneration, cleared in a copy of the branch, and the objects they
/// destroy: the sentence is said once after the branch ([no-regen-after]).
fn regen_in_branch(e: &Effect) -> Option<(Effect, Vec<Objects>)> {
    fn clear(e: &mut Effect, found: &mut Vec<Objects>) {
        match e {
            Effect::Destroy { what, no_regen } if *no_regen => {
                *no_regen = false;
                found.push(what.clone());
            }
            Effect::If { then, .. }
            | Effect::Instead { then, .. }
            | Effect::Where { then, .. }
            | Effect::May { then, .. }
            | Effect::IfYouDo(then)
            | Effect::IfYouDont(then)
            | Effect::Otherwise(then) => {
                for t in then.iter_mut() {
                    clear(t, found);
                }
            }
            _ => {}
        }
    }
    if matches!(e, Effect::Destroy { .. }) {
        return None;
    }
    let mut plain = e.clone();
    let mut found = Vec::new();
    clear(&mut plain, &mut found);
    (!found.is_empty()).then_some((plain, found))
}

/// The keyword action a trigger on its own first time each turn does once
/// more ([an-additional-time]): Erdwal Illuminator's "investigate".
fn again<'a>(t: &Trigger, effect: &'a [Effect]) -> Option<&'a str> {
    let Trigger::When(w) = t else { return None };
    let Event::FirstTimeEachTurn(e) = w.as_ref() else {
        return None;
    };
    let Event::Performs { action, .. } = e.as_ref() else {
        return None;
    };
    match effect {
        [Effect::Action {
            by: None,
            name,
            n: None,
        }] if name == action => Some(name),
        _ => None,
    }
}

fn sentences(o: &mut Out, es: &[Effect], cx: &Cx) {
    // "you gain half X life and draw half X cards. Round down each time.":
    // two or more halves rounded alike may say it once, after them.
    let hs = if es.len() > 1 && !ROUND_LATER.with(|r| r.get()) {
        halves(es)
    } else {
        Vec::new()
    };
    if hs.len() > 1 && hs.iter().all(|h| *h == hs[0]) {
        let each = out(|o| clauses_in(o, es, cx, true));
        ROUND_LATER.with(|r| r.set(true));
        let once = out(|o| {
            clauses_in(o, es, cx, true);
            o.period();
            o.w(if hs[0] {
                "round up each time"
            } else {
                "round down each time"
            });
        });
        ROUND_LATER.with(|r| r.set(false));
        syn::round_each_time(o, each, once);
        o.period();
        return;
    }
    clauses_in(o, es, cx, true);
    // A modal effect's modes end their own sentences, after "you may" too.
    let modal = |e: &Effect| match e {
        Effect::Modal { .. } => true,
        Effect::May { then, .. } | Effect::WhenYouDo(then) => {
            matches!(then.as_slice(), [Effect::Modal { .. }])
        }
        _ => false,
    };
    if !es.last().is_some_and(modal) {
        o.period();
    }
    // "You may pay {G} to end this effect." (the Licids): the duration of
    // the effects before it, said once after them ([pay-to-end-effect]).
    let paid = es.iter().find_map(|e| match e.clone().dur_mut() {
        Some(Duration::UntilPaidToEnd { who, cost }) => Some((who.clone(), cost.clone())),
        _ => None,
    });
    if let Some((who, cost)) = paid {
        player(o, &who);
        o.w("may");
        costs_said(o, &cost);
        o.w("to end this effect");
        o.period();
    }
    // "If two or more creatures are tied for least power, you choose one of
    // them.": what the one object already says ([tied-you-choose]).
    if let Some((f, least, stat)) = picked_by_extreme(es) {
        let noun = match (&f.kind, f.alts.first().and_then(|g| g.last())) {
            (Some(Noun::Card), _) => Some("card".to_string()),
            (_, Some(Adj::Type(t))) => Some(t.clone()),
            _ => None,
        };
        if let Some(noun) = noun {
            let said = out(|o| {
                o.w("if two or more");
                o.noun(&noun, Num::Pl);
                o.w("are tied for");
                o.w(if least { "least" } else { "greatest" });
                o.w(stat_name(stat));
                o.tok(Tok::Comma);
                o.w("you choose one of them");
                o.period();
            });
            syn::tied_you_choose(o, said);
        }
    }
}

/// "Copy target instant spell. You may choose new targets for the copy.",
/// "copy it for each time …. You may choose new targets for the copies.",
/// "copy that spell and you may choose new targets for the copy": the
/// choice a `Copy` carries, said after the clause that holds it. `Some`
/// when `e` ends in such a copy outside a "may" (which says it itself),
/// holding whether the copy is made more than once.
fn copy_said_after(e: &Effect) -> Option<bool> {
    match e {
        Effect::Copy {
            may_choose_new_targets: true,
            ..
        } => Some(false),
        Effect::Repeat { then, .. } | Effect::ForEach { then, .. } => {
            then.last().and_then(copy_said_after).map(|_| true)
        }
        Effect::DelayedNext { then, .. }
        | Effect::DelayedWhen { then, .. }
        | Effect::DelayedWhenever { then, .. }
        | Effect::During { then, .. }
        | Effect::IfYouDont(then)
        | Effect::If { then, .. }
        | Effect::Instead { then, .. }
        | Effect::Where { then, .. }
        | Effect::IfYouDo(then)
        | Effect::WhenYouDo(then) => then.last().and_then(copy_said_after),
        _ => None,
    }
}

fn new_targets_sentence(o: &mut Out, many: bool) {
    syn::joiner(o, false);
    o.w("you may choose");
    syn::new_targets(o);
    o.w("for");
    syn::that(o);
    syn::copies(o, many);
}

/// Clauses joined, with no period after the last.
/// [same-way]: each player's pick by the fewest any player has of a kind,
/// then the sacrifice or discard of the rest (the `With` around them
/// already inlined): the verb said of the rest, and the kind's noun.
fn fewest_pair(es: &[Effect]) -> Option<(&'static str, &'static str)> {
    let [Effect::Performed { effect: chose, .. }, rest, ..] = es else {
        return None;
    };
    let Effect::Choose(Choice::Objects(Objects {
        quant:
            Quant::N(Amount::FewestOfAnyPlayer(_)) | Quant::NFromEach(Amount::FewestOfAnyPlayer(_)),
        filter: f,
    })) = &**chose
    else {
        return None;
    };
    let the_rest =
        |o: &Objects| matches!(o.quant, Quant::Rest { .. } | Quant::Unresolved(Hint::Rest));
    let verb = match rest {
        Effect::Sacrifice { what, .. } if the_rest(what) => "sacrifice",
        Effect::Discard { what, .. } if the_rest(what) => "discard",
        _ => return None,
    };
    let noun = match (&f.alts[..], f.kind.as_ref(), &f.posts[..]) {
        ([a], None, [Post::Controller(Player::That)])
            if a[..] == [Adj::Type("creature".into())] =>
        {
            "creatures"
        }
        ([], Some(Noun::Card), [Post::In(Zone::Hand(Player::That))]) => "cards",
        _ => return None,
    };
    Some((verb, noun))
}

/// [same-way]: the kinds `es` says again after its first fewest pair, when
/// nothing else follows them.
/// The instructions `es` start with, and the kinds they are said again
/// for after them ([repeat-process-for]).
fn process_again(es: &[Effect]) -> Option<(usize, Vec<Vec<Vec<Adj>>>)> {
    (1..=es.len() / 2).find_map(|k| {
        if !es.len().is_multiple_of(k) {
            return None;
        }
        let kinds: Vec<Vec<Vec<Adj>>> = es[k..]
            .chunks(k)
            .map(|chunk| {
                let alts = crate::ast::first_one_alts(chunk)?;
                (crate::ast::process_for(&es[..k], &alts)? == chunk).then_some(alts)
            })
            .collect::<Option<_>>()?;
        Some((k, kinds))
    })
}

fn same_way_kinds(es: &[Effect]) -> Option<Vec<(&'static str, &'static str)>> {
    let mut kinds = vec![];
    let mut rest = es;
    while !rest.is_empty() {
        kinds.push(fewest_pair(rest)?);
        rest = &rest[2..];
    }
    (!kinds.is_empty()).then_some(kinds)
}

fn clauses(o: &mut Out, es: &[Effect], cx: &Cx) {
    clauses_in(o, es, cx, false);
}

/// "Until end of turn, target creature gains "…"": an effect's own
/// duration said leading its sentence ([lead-permission-duration]).
fn lead_duration(e: &Effect, cx: &Cx) -> Option<Out> {
    // "Until end of turn, you may have this artifact become …, where X is
    // the result" (Ebony Fly): the duration of the one effect inside a lone
    // "may" or "where".
    fn lone(e: &mut Effect) -> &mut Effect {
        if !matches!(e, Effect::May { then, .. } | Effect::Where { then, .. } if then.len() == 1) {
            return e;
        }
        match e {
            Effect::May { then, .. } | Effect::Where { then, .. } => lone(&mut then[0]),
            e => e,
        }
    }
    let mut bare = e.clone();
    let d = lone(&mut bare).dur_mut()?;
    if matches!(d, Duration::Permanent) {
        return None;
    }
    let d = std::mem::replace(d, Duration::Permanent);
    Some(out(|o| {
        dur(o, &d);
        o.w(",");
        clauses(o, &[bare], cx);
    }))
}

/// [simultaneously]: "simultaneously" leads the clauses, or follows the
/// subject they share ("that player simultaneously sacrifices … and
/// returns …").
fn simultaneously(o: &mut Out, then: &[Effect], cx: &Cx) {
    match then.first().and_then(subject_of) {
        Some(who) if who != Player::You => {
            player(o, &who);
            o.w("simultaneously");
            let cx = Cx {
                continues: Some(who),
                ..cx.clone()
            };
            clauses(o, then, &cx);
        }
        _ => {
            o.w("simultaneously");
            clauses(o, then, cx);
        }
    }
}

/// The clause [target-before-delayed] split, said with its target again:
/// `Choose(target)` then a step's `Delayed` acting on it by reference.
/// Mirrorweave's copy with the target said back in place and "other" said
/// bare ([target-before-copy]).
fn target_in_copy(t: &Objects, next: &Effect) -> Option<Effect> {
    let Effect::BecomesCopy {
        what,
        of,
        dur,
        except,
    } = next
    else {
        return None;
    };
    if !matches!(t.quant, Quant::Target { .. })
        || of.quant != Quant::Unresolved(Hint::Antecedent)
        || what.quant != Quant::Each
    {
        return None;
    }
    let mut what = what.clone();
    let mut other = false;
    for g in &mut what.filter.alts {
        for a in g.iter_mut() {
            if matches!(a, Adj::OtherThan(x) if x.quant == Quant::Unresolved(Hint::Antecedent)) {
                *a = Adj::State(State::Other);
                other = true;
            }
        }
    }
    other.then(|| Effect::BecomesCopy {
        what,
        of: t.clone(),
        dur: dur.clone(),
        except: except.clone(),
    })
}

fn target_in_delayed(c: &Choice, s: &Step, then: &[Effect]) -> Option<Effect> {
    let [inner] = then else { return None };
    let mut inner = inner.clone();
    match c {
        Choice::Objects(t)
            if matches!(t.quant, Quant::Target { .. } | Quant::OtherTarget { .. }) =>
        {
            let x = match &mut inner {
                Effect::Destroy { what, .. } => what,
                e => e.sole_object_mut()?,
            };
            if x.quant != Quant::Unresolved(Hint::Antecedent) {
                return None;
            }
            *x = t.clone();
        }
        Choice::TargetPlayer => match &mut inner {
            Effect::Draw {
                who: who @ Player::That,
                ..
            } => *who = Player::Target,
            _ => return None,
        },
        _ => return None,
    }
    Some(Effect::Delayed {
        step: s.clone(),
        then: vec![inner],
    })
}

/// `top`: the clauses are an ability's or a mode's sentences, after which a
/// copy's choice of new targets is said.
/// A keyword grant and then a loop around a pump of the same objects for
/// as long ([grant-outside-loop]), with what says the loop's count.
#[allow(clippy::type_complexity)]
fn grant_then_loop<'a>(
    e: &'a Effect,
    next: Option<&'a Effect>,
) -> Option<(
    &'a Objects,
    &'a [Keyword],
    &'a Duration,
    &'a Pt,
    Box<dyn Fn(&mut Out) + 'a>,
)> {
    let Effect::Modify {
        what,
        pt: None,
        gains,
        dur: d,
    } = e
    else {
        return None;
    };
    let (body, per): (&[Effect], Box<dyn Fn(&mut Out)>) = match next? {
        Effect::ForEach {
            order: ClauseOrder::Trailing,
            each,
            then,
        } => (
            then,
            Box::new(move |o: &mut Out| {
                o.w("for each");
                each_objects(o, each);
            }),
        ),
        Effect::Repeat {
            times: Amount::NumberOfBasicLandTypes(among),
            then,
        } => (
            then,
            Box::new(move |o: &mut Out| {
                o.w("for each basic land type among");
                objects(o, among);
            }),
        ),
        Effect::Repeat {
            times: Amount::NumberOfCardTypes(among),
            then,
        } => (
            then,
            Box::new(move |o: &mut Out| {
                o.w("for each card type among");
                objects(o, among);
            }),
        ),
        Effect::Repeat {
            times: Amount::NumberOfCreatureTypes(among),
            then,
        } => (
            then,
            Box::new(move |o: &mut Out| {
                o.w("for each creature type among");
                objects(o, among);
            }),
        ),
        // Fists of Flame ([for-each-card-drawn]).
        Effect::Repeat {
            times: Amount::CardsDrawnThisTurn(Player::You),
            then,
        } => (
            then,
            Box::new(move |o: &mut Out| o.w("for each card you've drawn this turn")),
        ),
        _ => return None,
    };
    match body {
        [Effect::Modify {
            what: w2,
            pt: Some(pt),
            gains: g2,
            dur: d2,
        }] if !gains.is_empty() && g2.is_empty() && w2 == what && d2 == d => {
            Some((what, &gains[..], d, pt, per))
        }
        _ => None,
    }
}

fn clauses_in(o: &mut Out, es: &[Effect], cx: &Cx, top: bool) {
    // [as-it-enters]: what a returned permanent lacks as it enters is said
    // as the loss after what it is, and its size alone as "it has base
    // power and toughness", the clauses Oracle prints.
    if let Some(at) = es.iter().position(|e| match e {
        Effect::IsNow { loses, .. } if !loses.is_empty() => true,
        Effect::IsNow {
            types,
            pt: Some(_),
            gains,
            abilities,
            ..
        } => types.is_empty() && gains.is_empty() && abilities.is_empty(),
        _ => false,
    }) {
        let Effect::IsNow {
            what,
            types,
            keeps,
            pt,
            gains,
            abilities,
            loses,
        } = es[at].clone()
        else {
            unreachable!("matched above");
        };
        let mut v = es[..at].to_vec();
        if types.is_empty() && pt.is_none() && gains.is_empty() && abilities.is_empty() {
            // Retched Wretch: a loss alone, said after the return.
            v.push(Effect::Loses {
                what,
                lost: loses,
                dur: Duration::Permanent,
            });
        } else if types.is_empty() && gains.is_empty() && abilities.is_empty() && loses.is_empty() {
            v.push(Effect::Becomes {
                what,
                pt,
                types,
                gains,
                keeps,
                dur: Duration::Permanent,
            });
        } else {
            v.push(Effect::IsNow {
                what: what.clone(),
                types,
                keeps,
                pt,
                gains,
                abilities,
                loses: vec![],
            });
            v.push(Effect::Loses {
                what,
                lost: loses,
                dur: Duration::Permanent,
            });
        }
        v.extend_from_slice(&es[at + 1..]);
        return clauses_in(o, &v, cx, top);
    }
    // [instead-base-pt]: the types and the base size of one `Becomes`,
    // split so an `Instead` replaces the size alone (Behind the Mask), are
    // said as the one clause Oracle prints.
    if let Some(at) = (1..es.len()).find(|&i| {
        matches!(
            (&es[i - 1], &es[i]),
            (
                Effect::Becomes { pt: None, types, dur: a, .. },
                Effect::Becomes { pt: Some(_), types: t2, gains, dur: b, .. },
            ) if !types.is_empty() && t2.is_empty() && gains.is_empty() && a == b
        )
    }) {
        let mut one = es[at - 1].clone();
        if let (Effect::Becomes { pt, .. }, Effect::Becomes { pt: size, .. }) = (&mut one, &es[at])
        {
            *pt = *size;
        }
        let mut v = es[..at - 1].to_vec();
        v.push(one);
        v.extend_from_slice(&es[at + 1..]);
        return clauses_in(o, &v, cx, top);
    }
    // [same-way]: Balance's first choice by the fewest, then the same
    // choice of each other kind, which Oracle says "the same way". The
    // first pair's own words may be anything, so only its shape is asked.
    if let Some(at) = (0..es.len()).find(|&i| {
        matches!(
            &es[i],
            Effect::Performed { effect, .. } if matches!(&**effect, Effect::Choose(Choice::Objects(Objects { quant: Quant::N(Amount::FewestOfAnyPlayer(_)) | Quant::NFromEach(Amount::FewestOfAnyPlayer(_)), .. })))
        )
    }) {
        if let Some(kinds) = es.get(at + 2..).and_then(same_way_kinds) {
            clauses_in(o, &es[..at + 2], cx, top);
            syn::joiner(o, false);
            let spelled = out(|o| clauses_in(o, &es[at + 2..], cx, false));
            syn::same_way(o, spelled, &kinds);
            return;
        }
    }
    // [for-each-is-the-amount]: "For each card exiled this way, that
    // player loses 1 life and you gain 1 life" (Suffer the Past) is one
    // loss and one gain of that many, and "For each artifact or creature
    // card …, add {C} and you gain 1 life" (Spoils of Evil) a loop of the
    // mana beside one gain: said once, with the count first.
    if let Some((at, len)) = counted_run(es) {
        if at > 0 {
            clauses_in(o, &es[..at], cx, top);
            syn::joiner(o, false);
        }
        let run = &es[at..at + len];
        let each = run
            .iter()
            .find_map(run_each)
            .expect("a run has its objects");
        let units: Vec<Effect> = run.iter().flat_map(run_units).collect();
        let apart = out(|o| {
            for (k, e) in run.iter().enumerate() {
                if k > 0 {
                    syn::joiner(o, false);
                }
                clauses_in(o, std::slice::from_ref(e), cx, false);
            }
        });
        let once = out(|o| {
            o.w("for each");
            each_objects(o, each);
            o.w(",");
            clauses(o, &units, cx);
        });
        syn::for_each_is_the_amount(o, apart, once);
        if at + len < es.len() {
            syn::joiner(o, false);
            clauses_in(o, &es[at + len..], cx, false);
        }
        return;
    }
    // [return-both]: "Return target creature and target land to their
    // owners' hands" (Churning Eddy), two moves to one place, said once.
    if let Some(at) = (1..es.len())
        .find(|&i| !cx.spelled && !cx.apart && same_move_place(&es[i - 1], &es[i]))
        .map(|i| i - 1)
    {
        let len = 2 + es[at + 2..]
            .iter()
            .take_while(|e| same_move_place(&es[at], e))
            .count();
        if at > 0 {
            clauses_in(o, &es[..at], cx, top);
            syn::joiner(o, false);
        }
        let as_written = Cx {
            apart: true,
            ..cx.clone()
        };
        let run = &es[at..at + len];
        let apart = out(|o| clauses_in(o, run, &as_written, top && at == 0));
        let once = out(|o| {
            let Some(Effect::Move { what: last, .. }) = run.last() else {
                unreachable!("moves");
            };
            let shared = last
                .filter
                .posts
                .last()
                .filter(|z| matches!(z, Post::In(_)));
            o.w("return");
            // "all creatures on the battlefield and all creature cards in
            // graveyards" (Soulquake): after one object said where it is,
            // the next zone is said "in" beside it, not "from".
            let mut from = true;
            for (k, e) in run[..len - 1].iter().enumerate() {
                let Effect::Move { what, .. } = e else {
                    unreachable!("moves");
                };
                // "this card and target land card from your graveyard":
                // the shared zone is said once, after the last.
                let mut what = what.clone();
                if shared.is_some() && what.filter.posts.last() == shared {
                    what.filter.posts.pop();
                }
                zone_from(from, || objects(o, &what));
                from &= !what.filter.posts.contains(&Post::In(Zone::Battlefield));
                if len > 2 {
                    o.w(",");
                }
                if k + 2 == len {
                    o.w("and");
                }
            }
            zone_from(from, || move_return_rest(o, &run[len - 1]));
        });
        syn::return_both(o, apart, once);
        if at + len < es.len() {
            syn::joiner(o, false);
            clauses_in(o, &es[at + len..], cx, top);
        }
        return;
    }
    // [put-one-of-each]: "put a creature card and/or a land card from among
    // them into your hand" (Kiora), one move of up to one card per kind.
    if let Some((at, len)) = one_of_each_run(es).filter(|_| !cx.spelled) {
        if at > 0 {
            clauses_in(o, &es[..at], cx, top);
            syn::joiner(o, false);
        }
        let run = &es[at..at + len];
        let as_written = Cx {
            spelled: true,
            ..cx.clone()
        };
        let apart = out(|o| clauses_in(o, run, &as_written, top && at == 0));
        let once = out(|o| {
            o.w("put");
            for (k, e) in run.iter().enumerate() {
                let mut one = e.clone();
                if let Effect::Move { what: w, .. } = &mut one {
                    w.quant = Quant::One;
                    if k + 1 < len {
                        w.filter.posts.clear();
                    }
                }
                if k + 1 < len {
                    let Effect::Move { what: w, .. } = &one else {
                        unreachable!("a move");
                    };
                    objects(o, w);
                    if len > 2 {
                        o.w(",");
                    }
                    if k + 2 == len {
                        o.w("and/or");
                    }
                } else {
                    zone_from(true, || move_put_rest(o, &one, false));
                }
            }
        });
        syn::put_one_of_each(o, apart, once);
        if at + len < es.len() {
            syn::joiner(o, false);
            clauses_in(o, &es[at + len..], cx, top);
        }
        return;
    }
    // [cast-either-target]: Finale of Promise's two options, each a cast of
    // an up-to-one target, said as one "you may cast A and/or B".
    if let Some(at) = (0..es.len().saturating_sub(1))
        .find(|&i| !cx.spelled && cast_either(&es[i], &es[i + 1]).is_some())
    {
        let (a, b) = cast_either(&es[at], &es[at + 1]).expect("found above");
        if at > 0 {
            clauses_in(o, &es[..at], cx, top);
            syn::joiner(o, false);
        }
        let as_written = Cx {
            spelled: true,
            ..cx.clone()
        };
        let apart = out(|o| clauses_in(o, &es[at..at + 2], &as_written, top && at == 0));
        let once = out(|o| {
            o.w("you may cast");
            objects(
                o,
                &Objects {
                    quant: a.quant.clone(),
                    filter: Filter {
                        posts: Vec::new(),
                        ..a.filter.clone()
                    },
                },
            );
            o.w("and/or");
            zone_from(true, || objects(o, b));
            o.w("without paying their mana costs");
        });
        syn::cast_either_target(o, apart, once);
        if at + 2 < es.len() {
            syn::joiner(o, false);
            clauses_in(o, &es[at + 2..], cx, top);
        }
        return;
    }
    // [repeat-process-for]: Invoke Despair's instructions said again for an
    // enchantment and a planeswalker.
    if let Some((k, kinds)) = process_again(es).filter(|_| !cx.spelled) {
        // Said as written, the list is its own clauses: "each opponent
        // sacrifices a nontoken enchantment …, then sacrifices a nontoken
        // creature …" (Vile Mutilator) continues its subject.
        let as_written = Cx {
            spelled: true,
            ..cx.clone()
        };
        let spelled = out(|o| clauses_in(o, es, &as_written, top));
        let again = out(|o| {
            clauses_in(o, &es[..k], cx, top);
            syn::joiner(o, false);
        });
        let names: Vec<Out> = kinds
            .iter()
            .map(|alts| {
                out(|o| {
                    objects(
                        o,
                        &Objects {
                            quant: Quant::One,
                            filter: Filter {
                                alts: alts.clone(),
                                ..Filter::default()
                            },
                        },
                    )
                })
            })
            .collect();
        syn::repeat_process_for(o, spelled, again, names);
        return;
    }
    let mut implied = cx.continues.clone();
    let mut i = 0;
    let mut last = Out::default();
    while i < es.len() {
        let e = &es[i];
        let cx = Cx {
            continues: implied.clone(),
            chosen_to_move: matches!(
                es.get(i + 1),
                Some(Effect::Move { what, .. }) if matches!(what.quant, Quant::Bound(0) | Quant::Unresolved(Hint::Antecedent))
            ),
            ..cx.clone()
        };
        let full = match e {
            // "… onto the battlefield, then do the same for Aura cards"
            // ([do-the-same-for]): this move is the one before it, of
            // another kind of card.
            Effect::Move { what, .. }
                if i > 0
                    && what.filter.kind == Some(Noun::Card)
                    && matches!(&es[i - 1], Effect::Move { what: w0, .. }
                        if w0.quant == Quant::All
                            && w0.filter.posts == what.filter.posts
                            && w0.filter.or.is_none() && what.filter.or.is_none()
                            && matches!(w0.filter.kind, Some(Noun::Card | Noun::PermanentCard))
                            && { let mut again = es[i - 1].clone();
                                 if let Effect::Move { what: w, .. } = &mut again {
                                     w.filter.alts = what.filter.alts.clone();
                                     w.filter.kind = what.filter.kind.clone();
                                 }
                                 again == *e }) =>
            {
                let spelled = out(|o| effect(o, e, &cx));
                let printed = out(|o| {
                    o.w("do the same for");
                    let bare = Filter {
                        posts: vec![],
                        ..what.filter.clone()
                    };
                    filter(o, &bare, Num::Pl);
                });
                out(|o| syn::do_the_same_for(o, spelled, printed))
            }
            // "Destroy target nonblack creature and target land. They can't
            // be regenerated.": one sentence after the last destroy of the
            // list says it of each.
            Effect::Destroy {
                what,
                no_regen: true,
            } => {
                let run: Vec<&Objects> = es[..=i]
                    .iter()
                    .rev()
                    .map_while(|x| match x {
                        Effect::Destroy {
                            what,
                            no_regen: true,
                        } => Some(what),
                        _ => None,
                    })
                    .collect();
                let more = matches!(es.get(i + 1), Some(Effect::Destroy { no_regen: true, .. }));
                out(|o| {
                    let bare = Effect::Destroy {
                        what: what.clone(),
                        no_regen: false,
                    };
                    effect(o, &bare, &cx);
                    if !more {
                        cant_be_regenerated(o, &run);
                    }
                })
            }
            Effect::Cast { what, dur: d, .. }
                if matches!(es.get(i + 1), Some(Effect::Cast { what: w2, dur: d2, .. })
                    if d2 == d && same_zone(what, w2)) =>
            {
                let mut bare = e.clone();
                if let Effect::Cast { what, dur, .. } = &mut bare {
                    what.filter.posts.retain(|q| zone_post(q).is_none());
                    *dur = Duration::Permanent;
                }
                let again = out(|o| effect(o, e, &cx));
                let once = out(|o| effect(o, &bare, &cx));
                out(|o| syn::zone_said_once(o, again, once))
            }
            _ => match regen_in_branch(e) {
                // "Destroy target creature if it's white. A creature
                // destroyed this way can't be regenerated."
                Some((plain, run)) => {
                    let inside = out(|o| effect(o, e, &cx));
                    let after = out(|o| {
                        effect(o, &plain, &cx);
                        cant_be_regenerated(o, &run.iter().collect::<Vec<_>>());
                    });
                    out(|o| syn::regen_after_branch(o, inside, after))
                }
                None => match e {
                    Effect::WhenYouDo(v) if i > 0 && pays_repeatedly(&es[i - 1]) => out(|o| {
                        let said = out(|o| o.w("when you pay this cost one or more times,"));
                        let done = out(|o| o.w("when you do,"));
                        syn::paid_one_or_more_times(o, said, done);
                        clauses(o, v, &cx);
                    }),
                    _ => out(|o| effect(o, e, &cx)),
                },
            },
        };
        let prev = i.checked_sub(1).map(|j| &es[j]);
        // "Tyvar gains indestructible until end of turn. Tap it.": the card,
        // named just before as the only object, again by pronoun.
        let named_or_it = match (prev.cloned(), e.clone()) {
            (Some(p), mut it)
                if p.sole_object().is_some_and(|x| x.quant == Quant::SelfRef)
                    && p.sole_object() == it.sole_object() =>
            {
                if let Some(x) = it.sole_object_mut() {
                    *x = Objects {
                        quant: Quant::Unresolved(Hint::Antecedent),
                        filter: Filter::default(),
                    };
                }
                let pronoun = out(|o| effect(o, &it, &cx));
                out(|o| syn::it_self(o, full.clone(), pronoun))
            }
            _ => full.clone(),
        };
        // "that creature's controller may play that card and they may spend
        // mana …" (Curse of Hospitality): the same player again, by pronoun.
        let mut again = e.clone();
        let may_who = match &mut again {
            Effect::May { who, .. } => Some(who),
            Effect::PermissionRules { permission, .. } => match &mut **permission {
                Effect::May { who, .. } => Some(who),
                _ => None,
            },
            _ => None,
        };
        let named_or_it = match (prev.and_then(subject_of), may_who) {
            (Some(w), Some(who))
                if w == *who && matches!(who, Player::ControllerOf(_) | Player::OwnerOf(_)) =>
            {
                *who = Player::That;
                let they = out(|o| effect(o, &again, &cx));
                out(|o| syn::they_continues(o, named_or_it.clone(), they))
            }
            _ => named_or_it,
        };
        if i > 0 {
            syn::joiner(o, ends_in_quote(&last));
        }
        let start = o.0.len();
        // "other Elves you control gain vigilance and get +1/+1 for each
        // +1/+1 counter on ~" (Haldir): the grant outside the loop and the
        // pump inside it, one subject ([grant-outside-loop]).
        if let Some((what, gains, d, pt, per)) = grant_then_loop(e, es.get(i + 1)) {
            objects(o, what);
            let n = obj_num(what);
            o.verb("gain", n);
            for (j, k) in gains.iter().enumerate() {
                list_sep(o, j, gains.len(), "and");
                keyword(o, k);
            }
            o.w("and");
            o.verb("get", n);
            o.tok(Tok::Pt(*pt));
            per(o);
            dur(o, d);
            last = Out(o.0[start..].to_vec());
            i += 2;
            continue;
        }
        // "instead that card is revealed and put on the bottom of that
        // player's library" (Wheel of Sun and Moon, [passive-reveal-put]).
        if let (
            Effect::Reveal {
                who: Player::You,
                what,
            },
            Some(Effect::Move {
                what: w2,
                from: None,
                to,
                tapped,
                transformed,
                under,
                order: None,
            }),
        ) = (e, es.get(i + 1))
        {
            // Only a list that is the two of them: a search's "reveal it,
            // put it into your hand" keeps its own joins.
            if es.len() == 2 && same_subject(what, w2) {
                let active = out(|o| {
                    effect(o, e, &cx);
                    o.w("and put it");
                    put_to(o, to, *tapped, *transformed, under, false);
                });
                let passive = out(|o| {
                    objects(o, what);
                    o.w("is revealed and put");
                    put_to(o, to, *tapped, *transformed, under, false);
                });
                syn::passive_reveal_put(o, active, passive);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "put a +1/+1 counter on target creature you control and a plan
        // counter on this enchantment": one verb for two puts
        // ([put-and-put]).
        if let (
            Effect::PutCounters { n, kind, .. },
            Some(Effect::PutCounters {
                n: n2,
                kind: k2,
                on: on2,
            }),
        ) = (e, es.get(i + 1))
        {
            let plain = |n: &Amount, k: &CounterKind| {
                !is_measure(n) && !matches!(k, CounterKind::OneOf(_) | CounterKind::Chosen)
            };
            if plain(n, kind) && plain(n2, k2) {
                let next = out(|o| effect(o, &es[i + 1], &cx));
                let apart = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(next);
                });
                let joined = out(|o| {
                    o.add(full.clone());
                    o.w("and");
                    amount_a(o, n2);
                    counter_noun(o, k2, amount_num(n2));
                    o.w("on");
                    objects(o, on2);
                });
                syn::gapped(o, apart, joined);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "choose target opponent and up to one target creature they
        // control": one verb for a target player and a target object
        // ([choose-player-and-target]).
        if let (
            Effect::Choose(Choice::TargetOpponent),
            Some(Effect::Choose(Choice::Objects(what))),
        ) = (e, es.get(i + 1))
        {
            if matches!(what.quant, Quant::Target { .. }) {
                let next = out(|o| effect(o, &es[i + 1], &cx));
                let apart = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(next);
                });
                let joined = out(|o| {
                    o.w("choose target opponent and");
                    objects(o, what);
                });
                syn::gapped(o, apart, joined);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "You and permanents you control gain hexproof until end of turn":
        // one verb for a player and for objects, two clauses in the tree.
        if let (
            Effect::PlayerGains {
                who: Player::You,
                keywords,
                dur: d1,
            },
            Some(Effect::Modify {
                what,
                pt: None,
                gains,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if keywords == gains && d1 == d2 {
                let next = out(|o| effect(o, &es[i + 1], &cx));
                let apart = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(next);
                });
                let joined = out(|o| {
                    o.w("you and");
                    objects(o, what);
                    o.w("gain");
                    keyword_list(o, gains);
                    dur(o, d2);
                });
                syn::gapped(o, apart, joined);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "You may look at and play those cards for as long as they remain
        // exiled": two permissions, one verb phrase ([look-at-and-play]).
        if let (
            Effect::LookAt {
                who,
                what: w1,
                dur: d1,
            },
            Some(Effect::Cast {
                verb: CastVerb::Play,
                what: w2,
                payment: Payment::ManaCost,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if w1 == w2 && d1 == d2 && cx.implied.as_ref() == Some(who) {
                let next = out(|o| effect(o, &es[i + 1], &cx));
                let apart = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(next);
                });
                let joined = out(|o| {
                    o.w("look at and play");
                    objects(o, w1);
                    dur(o, d1);
                });
                syn::look_at_and_play(o, apart, joined);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "Choose target blocking creature. At the beginning of the end of
        // combat step, destroy it.": Oracle's "Destroy target blocking
        // creature at end of combat" through one named rewrite
        // ([target-before-delayed]).
        if let (Effect::Choose(c), Some(Effect::Delayed { step: s, then })) = (e, es.get(i + 1)) {
            if let Some(joined) = target_in_delayed(c, s, then) {
                let next = out(|o| effect(o, &es[i + 1], &cx));
                let apart = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(next);
                });
                let joined = out(|o| effect(o, &joined, &cx));
                syn::target_before_delayed(o, apart, joined);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "Choose target nonlegendary creature. Each creature other than it
        // becomes a copy of it": Oracle's "Each other creature becomes a copy
        // of target nonlegendary creature" (Mirrorweave) through one named
        // rewrite ([target-before-copy]).
        if let (Effect::Choose(Choice::Objects(t)), Some(next)) = (e, es.get(i + 1)) {
            if let Some(joined) = target_in_copy(t, next) {
                let next = out(|o| effect(o, &es[i + 1], &cx));
                let apart = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(next);
                });
                let joined = out(|o| effect(o, &joined, &cx));
                syn::target_before_copy(o, apart, joined);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "An opponent chooses one of those piles. Exile that pile": Oracle's
        // "Exile the pile of an opponent's choice" (Death or Glory) through
        // one named rewrite ([pile-of-choice]).
        if let (
            Effect::Performed { by, effect: chosen },
            Some(next @ (Effect::Exile(w) | Effect::Move { what: w, .. })),
        ) = (e, es.get(i + 1))
        {
            let one_pile = matches!(&**chosen, Effect::Choose(Choice::Objects(c))
                if c.quant == Quant::N(Amount::N(1))
                    && matches!(c.filter.posts.as_slice(), [Post::FromAmong(f)] if f.filter.kind == Some(Noun::Pile)));
            if one_pile && w.filter.kind == Some(Noun::Pile) && w.filter.posts.is_empty() {
                let said = out(|o| effect(o, next, &cx));
                let apart = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(said);
                });
                let mut of_choice = next.clone();
                if let Effect::Exile(w) | Effect::Move { what: w, .. } = &mut of_choice {
                    w.quant = Quant::Unresolved(Hint::Antecedent);
                    w.filter.posts = vec![Post::ChosenBy(by.clone())];
                }
                let joined = out(|o| effect(o, &of_choice, &cx));
                syn::pile_of_choice(o, apart, joined);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "you gain life and draw cards equal to its power": one amount
        // said for both clauses.
        let life_or_cards = |e: &Effect| match e {
            Effect::GainLife { who, n } => Some((who.clone(), n.clone(), "gain", "life")),
            Effect::LoseLife { who, n } => Some((who.clone(), n.clone(), "lose", "life")),
            Effect::Draw { who, n } => Some((who.clone(), n.clone(), "draw", "cards")),
            _ => None,
        };
        if let (Some((w1, n1, v1, s1)), Some((w2, n2, v2, s2))) =
            (life_or_cards(e), es.get(i + 1).and_then(life_or_cards))
        {
            if same_player(&w1, &w2) && n1 == n2 && is_measure(&n1) {
                let next = out(|o| effect(o, &es[i + 1], &cx));
                let each = out(|o| {
                    o.add(full.clone());
                    syn::joiner(o, false);
                    o.add(next);
                });
                let once = out(|o| {
                    subj(o, &w1, v1, &cx);
                    o.w(s1);
                    o.w("and");
                    let cx2 = Cx {
                        implied: Some(w1.clone()),
                        continues: Some(w1.clone()),
                        ..cx.clone()
                    };
                    subj(o, &w1, v2, &cx2);
                    o.w(s2);
                    o.w("equal to");
                    measure(o, &n1);
                });
                syn::shared_amount(o, each, once);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "gets +1/+0 and gains reach, hexproof, and "Whenever …" until end
        // of turn": one "gains" and one duration for the keywords and the
        // abilities, each ability its own effect in the tree.
        let head = match e {
            Effect::Modify {
                what,
                pt,
                gains,
                dur,
            } if what.quant != Quant::Next => Some((what, pt, &gains[..], dur, 1)),
            Effect::GrantAbility { what, dur, .. } => Some((what, &None, &[][..], dur, 0)),
            _ => None,
        };
        let granted: Vec<&Ability> = match head {
            Some((what, _, _, d, skip)) => es[i + skip..]
                .iter()
                .map_while(|x| match x {
                    Effect::GrantAbility {
                        what: w,
                        ability,
                        dur: d2,
                    } if same_subject(what, w) && d2 == d => Some(&**ability),
                    _ => None,
                })
                .collect(),
            None => vec![],
        };
        if let Some((what, pt, gains, d, skip)) = head.filter(|h| granted.len() + h.4 > 1) {
            let taken = granted.len() + skip;
            let apart = out(|o| {
                for (j, x) in es[i..i + taken].iter().enumerate() {
                    if j > 0 {
                        syn::joiner(o, true);
                    }
                    effect(o, x, &cx);
                }
            });
            let joined = out(|o| {
                objects(o, what);
                let n = obj_num(what);
                if n != Num::Sg {
                    syn::each_after(o);
                }
                if let Some(pt) = pt {
                    o.verb("get", n);
                    o.tok(Tok::Pt(*pt));
                    o.w("and");
                }
                o.verb("gain", n);
                let len = gains.len() + granted.len();
                for (j, k) in gains.iter().enumerate() {
                    list_sep(o, j, len, "and");
                    keyword(o, k);
                }
                for (j, a) in granted.iter().enumerate() {
                    let at = gains.len() + j;
                    syn::quote_list_sep(o, at, len, j > 0);
                    quoted(o, a);
                }
                dur(o, d);
            });
            syn::gapped(o, apart, joined);
            last = Out(o.0[start..].to_vec());
            i += taken;
            continue;
        }
        // "another target creature gets +2/+2 and loses all abilities until
        // end of turn" (Invasion of Muraganda): one subject, one duration.
        if let (
            Effect::Modify {
                what,
                pt: Some(pt),
                gains,
                dur: d,
            },
            Some(Effect::Loses {
                what: w2,
                lost,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if same_subject(what, w2) && d == d2 && gains.is_empty() && *d != Duration::Permanent {
                obj_subj(o, what, "get");
                o.tok(Tok::Pt(*pt));
                o.w("and");
                o.verb("lose", obj_num(what));
                lost_words(o, lost);
                dur(o, d);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "this creature loses defender and gains flying" (Gargoyle
        // Sentinel), "gains flying and loses trample" (Canopy Dragon): one
        // subject, one duration, in the order written ([loses-and-gains]).
        if let Some((what, d, first, second)) = match (e, es.get(i + 1)) {
            (
                Effect::LoseKeywords {
                    what,
                    keywords,
                    dur: d,
                },
                Some(Effect::Modify {
                    what: w2,
                    pt: None,
                    gains,
                    dur: d2,
                }),
            ) if same_subject(what, w2) && d == d2 && !gains.is_empty() => {
                Some((what, d, ("lose", keywords), ("gain", gains)))
            }
            (
                Effect::Modify {
                    what,
                    pt: None,
                    gains,
                    dur: d,
                },
                Some(Effect::LoseKeywords {
                    what: w2,
                    keywords,
                    dur: d2,
                }),
            ) if same_subject(what, w2) && d == d2 && !gains.is_empty() => {
                Some((what, d, ("gain", gains), ("lose", keywords)))
            }
            _ => None,
        } {
            for (n, (verb, ks)) in [first, second].into_iter().enumerate() {
                if n == 0 {
                    obj_subj(o, what, verb);
                } else {
                    o.w("and");
                    o.verb(verb, obj_num(what));
                }
                for (j, k) in ks.iter().enumerate() {
                    list_sep(o, j, ks.len(), "and");
                    keyword(o, k);
                }
            }
            dur(o, d);
            last = Out(o.0[start..].to_vec());
            i += 2;
            continue;
        }
        // "She loses all abilities and gains haste" (Hellcat, Undying
        // Vigilante): one subject, one duration ([loses-and-gains]).
        if let (
            Effect::Loses { what, lost, dur: d },
            Some(Effect::Modify {
                what: w2,
                pt: None,
                gains,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if same_subject(what, w2)
                && d == d2
                && !gains.is_empty()
                && matches!(
                    &lost[..],
                    [Lost::All {
                        other: false,
                        of: Characteristic::Abilities
                    }]
                )
            {
                obj_subj(o, what, "lose");
                lost_words(o, lost);
                o.w("and");
                o.verb("gain", obj_num(what));
                for (j, k) in gains.iter().enumerate() {
                    list_sep(o, j, gains.len(), "and");
                    keyword(o, k);
                }
                dur(o, d);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "Up to two target creatures each get +2/+0 and gain all creature
        // types until end of turn" (Blades of Velis Vel) ([all-creature-types]).
        if let (
            Effect::Modify {
                what,
                pt: Some(pt),
                gains,
                dur: d,
            },
            Some(Effect::AlsoIs {
                what: w2,
                types: TypeSet::EveryCreatureType,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if same_subject(what, w2) && d == d2 && gains.is_empty() {
                let n = obj_num(what);
                objects(o, what);
                if n != Num::Sg {
                    syn::each_after(o);
                }
                o.verb("get", n);
                o.tok(Tok::Pt(*pt));
                o.w("and");
                o.verb("gain", n);
                o.w("all creature types");
                dur(o, d);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "This creature gets +1/+1 and becomes the color of your choice
        // until end of turn" (Wild Mongrel): one subject, one duration
        // ([gets-and-becomes]).
        if let (
            Effect::Modify {
                what,
                pt: Some(pt),
                gains,
                dur: d,
            },
            Some(Effect::Becomes {
                what: w2,
                pt: None,
                types,
                gains: g2,
                keeps: k,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if same_subject(what, w2)
                && d == d2
                && gains.is_empty()
                && g2.is_empty()
                && !types.is_empty()
            {
                let n = obj_num(what);
                obj_subj(o, what, "get");
                o.tok(Tok::Pt(*pt));
                o.w("and");
                o.verb("become", n);
                let noun = types.last().is_some_and(is_typed);
                if noun && n != Num::Pl {
                    o.w("a");
                }
                for (j, a) in types.iter().enumerate() {
                    let last = j + 1 == types.len();
                    adj(o, a, (last && noun && n == Num::Pl).then_some(Num::Pl));
                }
                keeps_then_dur(o, k, types, d, Num::Sg);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "creatures target player controls lose all abilities and have base
        // power and toughness 0/2": one subject, one duration.
        if let (
            Effect::Loses { what, lost, dur: d },
            Some(Effect::Becomes {
                what: w2,
                pt: Some(pt),
                types,
                gains,
                dur: d2,
                ..
            }),
        ) = (e, es.get(i + 1))
        {
            if same_subject(what, w2) && d == d2 && types.is_empty() && gains.is_empty() {
                obj_subj(o, what, "lose");
                lost_words(o, lost);
                o.w("and");
                o.verb("have", obj_num(what));
                o.w("base power and toughness");
                o.tok(Tok::Pt(*pt));
                dur(o, d);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "This artifact becomes a 9/9 Phyrexian Construct artifact
        // creature, loses all abilities, and gains indestructible and toxic
        // 9" ([becomes-loses-gains]).
        if let (
            Effect::Becomes {
                what,
                pt,
                types,
                gains,
                keeps: k,
                dur: d,
            },
            Some(Effect::Loses {
                what: w2,
                lost,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            let all = matches!(
                lost.as_slice(),
                [Lost::All {
                    other: false,
                    of: Characteristic::Abilities
                }]
            );
            let gained = match es.get(i + 2) {
                Some(Effect::Modify {
                    what: w3,
                    pt: None,
                    gains: g3,
                    dur: d3,
                }) if same_subject(what, w3) && d3 == d && !g3.is_empty() => Some(g3),
                _ => None,
            };
            if same_subject(what, w2) && d == d2 && all && gains.is_empty() && !types.is_empty() {
                let n = obj_num(what);
                obj_subj(o, what, "become");
                becomes_rest(o, n, pt, types, gains, k, &Duration::Permanent);
                match gained {
                    Some(g3) => {
                        o.w(",");
                        o.verb("lose", n);
                        lost_words(o, lost);
                        o.w(", and");
                        o.verb("gain", n);
                        for (j, kw) in g3.iter().enumerate() {
                            list_sep(o, j, g3.len(), "and");
                            keyword(o, kw);
                        }
                    }
                    None => {
                        o.w("and");
                        o.verb("lose", n);
                        lost_words(o, lost);
                    }
                }
                dur(o, d);
                last = Out(o.0[start..].to_vec());
                i += if gained.is_some() { 3 } else { 2 };
                continue;
            }
        }
        // "target creature loses all abilities and becomes a blue Frog with
        // base power and toughness 1/1" ([loses-and-becomes]).
        if let (
            Effect::Loses { what, lost, dur: d },
            Some(Effect::Becomes {
                what: w2,
                pt: pt @ Some(_),
                types,
                gains,
                keeps: k,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if same_subject(what, w2)
                && d == d2
                && !types.is_empty()
                && matches!(
                    lost.as_slice(),
                    [Lost::All {
                        other: false,
                        of: Characteristic::Abilities
                    }]
                )
            {
                let n = obj_num(what);
                let inline = out(|o| {
                    obj_subj(o, what, "lose");
                    lost_words(o, lost);
                    o.w("and");
                    o.verb("become", n);
                    becomes_rest(o, n, pt, types, gains, k, d);
                });
                // "loses all abilities, becomes a Coward in addition to its
                // other types, and has base power and toughness 1/1"
                // (Curious Colossus).
                let last_said = out(|o| {
                    obj_subj(o, what, "lose");
                    lost_words(o, lost);
                    o.w(",");
                    o.verb("become", n);
                    becomes_rest(o, n, &None, types, gains, k, &Duration::Permanent);
                    o.w(",");
                    o.w("and");
                    o.verb("have", n);
                    o.w("base power and toughness");
                    if let Some(pt) = pt {
                        o.tok(Tok::Pt(*pt));
                    }
                    dur(o, d);
                });
                if gains.is_empty() {
                    syn::size_said_last(o, inline, last_said);
                } else {
                    o.add(inline);
                }
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "it loses all land types and abilities and has "{T}: Add {C}.""
        // (Ultima): one subject, one duration, the abilities it has after
        // what it loses.
        if let Effect::Loses { what, lost, dur: d } = e {
            let granted: Vec<&Ability> = es[i + 1..]
                .iter()
                .map_while(|x| match x {
                    Effect::GrantAbility {
                        what: w,
                        ability,
                        dur: d2,
                    } if same_subject(what, w) && d2 == d => Some(&**ability),
                    _ => None,
                })
                .collect();
            if !granted.is_empty() {
                let said = out(|o| {
                    obj_subj(o, what, "lose");
                    lost_words(o, lost);
                    o.w("and");
                    o.verb("have", obj_num(what));
                    for (j, a) in granted.iter().enumerate() {
                        syn::quote_list_sep(o, j, granted.len(), j > 0);
                        quoted(o, a);
                    }
                });
                let trail = out(|o| {
                    o.add(said.clone());
                    dur(o, d);
                });
                if matches!(d, Duration::Permanent) {
                    o.add(trail);
                } else {
                    // "For as long as …, it loses …" ([lead-permission-duration]).
                    let lead = out(|o| {
                        dur(o, d);
                        o.w(",");
                        o.add(said);
                    });
                    syn::position(o, trail, lead);
                }
                last = Out(o.0[start..].to_vec());
                i += 1 + granted.len();
                continue;
            }
        }
        // "this land becomes a 3/2 red Goblin creature with "Whenever …"":
        // the quoted abilities granted with the new types, one "with".
        if let Effect::Becomes {
            what,
            pt,
            types,
            gains,
            keeps: k,
            dur: d,
        } = e
        {
            let granted: Vec<&Ability> = es[i + 1..]
                .iter()
                .map_while(|x| match x {
                    Effect::GrantAbility {
                        what: w,
                        ability,
                        dur: d2,
                    } if same_subject(what, w) && d2 == d => Some(&**ability),
                    _ => None,
                })
                .collect();
            if !granted.is_empty() && !types.is_empty() {
                obj_subj(o, what, "become");
                let n = obj_num(what);
                let noun = types.last().is_some_and(is_typed);
                let head = |o: &mut Out, n: Num| {
                    if (pt.is_some() || noun) && n != Num::Pl {
                        o.w("a");
                    }
                    if let Some(pt) = pt {
                        o.tok(Tok::Pt(*pt));
                    }
                    for (j, a) in types.iter().enumerate() {
                        if j > 0
                            && matches!(a, Adj::Color(_))
                            && matches!(types[j - 1], Adj::Color(_))
                        {
                            o.w("and");
                        }
                        let last = j + 1 == types.len();
                        adj(o, a, (last && noun && n == Num::Pl).then_some(Num::Pl));
                    }
                };
                if n == Num::Any && noun {
                    let one = out(|o| head(o, Num::Sg));
                    let several = out(|o| head(o, Num::Pl));
                    syn::reference_number(o, one, several);
                } else {
                    head(o, n);
                }
                let len = gains.len() + granted.len();
                // "… with "…" and loses all other card types and abilities"
                // ([becomes-with-loses]).
                let loses = match es.get(i + 1 + granted.len()) {
                    Some(Effect::Loses {
                        what: w,
                        lost,
                        dur: d2,
                    }) if same_subject(what, w) && d2 == d => Some(lost),
                    _ => None,
                };
                let body = out(|o| {
                    for (j, kw) in gains.iter().enumerate() {
                        list_sep(o, j, len, "and");
                        keyword(o, kw);
                    }
                    for (j, a) in granted.iter().enumerate() {
                        let at = gains.len() + j;
                        syn::quote_list_sep(o, at, len, j > 0);
                        quoted(o, a);
                    }
                    if let Some(lost) = loses {
                        o.w("and");
                        o.verb("lose", n);
                        lost_words(o, lost);
                    }
                });
                let with = out(|o| {
                    o.w("with");
                    o.add(body.clone());
                    // Nothing said after a closing quote: the quote ends the
                    // sentence, and "It's still a land." starts the next.
                    match k {
                        Keeps::Listed(v) if *d == Duration::Permanent => {
                            o.w("it's still a");
                            for a in v {
                                adj(o, a, None);
                            }
                        }
                        _ if *k != Keeps::implied_by(types) || *d != Duration::Permanent => {
                            keeps_then_dur(o, k, types, d, Num::Sg);
                        }
                        _ => {}
                    }
                });
                // "… becomes a Bear creature in addition to its other types
                // and gains "…"" (Beorn's Hospitality, Kellan): the same
                // grant as a second verb ([becomes-and-gains]).
                let and_gains = out(|o| {
                    if !matches!(k, Keeps::Listed(_)) {
                        keeps_then_dur(o, k, types, &Duration::Permanent, Num::Sg);
                    }
                    o.w("and");
                    o.verb("gain", n);
                    o.add(body);
                    dur(o, d);
                });
                if matches!(k, Keeps::Listed(_)) {
                    o.add(with);
                } else {
                    syn::becomes_with(o, with, and_gains);
                }
                last = Out(o.0[start..].to_vec());
                i += 1 + granted.len() + usize::from(loses.is_some());
                continue;
            }
        }
        // "This land becomes a 2/2 creature with all creature types until end
        // of turn": the new types and all creature types, one clause.
        if let (
            Effect::Becomes {
                what,
                pt,
                types,
                gains,
                keeps: k,
                dur: d,
            },
            Some(Effect::AlsoIs {
                what: w2,
                types: TypeSet::EveryCreatureType,
                dur: d2,
            }),
        ) = (e, es.get(i + 1))
        {
            if same_subject(what, w2) && d == d2 && !types.is_empty() {
                obj_subj(o, what, "become");
                o.w("a");
                if let Some(pt) = pt {
                    o.tok(Tok::Pt(*pt));
                }
                for a in types {
                    adj(o, a, None);
                }
                o.w("with");
                // "with vigilance and all creature types" (Faceless Haven).
                if !gains.is_empty() {
                    keyword_list(o, gains);
                    o.w("and");
                }
                o.w("all creature types");
                keeps_then_dur(o, k, types, d, Num::Sg);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        // "Tap and goad the chosen creatures": two verbs, one object, said
        // once ([tap-and-act]).
        if let (
            Effect::Tap(x) | Effect::Untap(x),
            Some(Effect::ActionOn {
                who: Player::You,
                name,
                what,
            }),
        ) = (e, es.get(i + 1))
        {
            if x == what {
                let verb = if matches!(e, Effect::Tap(_)) {
                    "tap"
                } else {
                    "untap"
                };
                let once = out(|o| {
                    o.w(verb);
                    o.w("and");
                    o.w(name);
                    objects(o, x);
                });
                // "untap ~, goad it" (Slicer, Hired Muscle).
                let each = out(|o| {
                    o.w(verb);
                    objects(o, x);
                    o.w(",");
                    o.w(name);
                    o.w("it");
                });
                syn::verbs_share_object(o, once, each);
                last = Out(o.0[start..].to_vec());
                i += 2;
                continue;
            }
        }
        match (prev, e) {
            // "~ deals 1 damage to target player and 1 damage to target
            // creature": one source, its verb said once.
            (
                Some(Effect::Damage {
                    source: Some(s1), ..
                }),
                Effect::Damage {
                    source: Some(s2), ..
                },
            ) if same_subject(s1, s2) => {
                let subject = out(|o| objects(o, s2));
                let n = subject.0.len();
                // The subject, `damage`'s optional "also" ([also-deals])
                // and the verb.
                let head = out(|o| {
                    objects(o, s2);
                    syn::also(o);
                    o.verb("deal", obj_num(s2));
                });
                let pred = out(|o| o.0.extend(full.0.iter().skip(n).cloned()));
                let no_verb = out(|o| o.0.extend(full.0.iter().skip(head.0.len()).cloned()));
                let alone = out(|o| syn::gapped(o, pred.clone(), no_verb));
                syn::subject(o, subject, alone, pred);
            }
            // "gets +2/+2 and gains trample and "Whenever …"": "gains" said
            // once for the keyword and the ability.
            (
                Some(Effect::Modify { what: w1, .. } | Effect::GrantAbility { what: w1, .. }),
                Effect::GrantAbility { what: w2, .. },
            ) if same_subject(w1, w2)
                && !matches!(prev, Some(Effect::Modify { gains, .. }) if gains.is_empty()) =>
            {
                let subject = out(|o| objects(o, w2));
                let n = subject.0.len();
                let pred = out(|o| o.0.extend(full.0.iter().skip(n).cloned()));
                let no_verb = out(|o| o.0.extend(full.0.iter().skip(n + 1).cloned()));
                let alone = out(|o| syn::gapped(o, pred.clone(), no_verb));
                syn::subject(o, subject, alone, pred);
            }
            // "They put that card onto the battlefield and the rest on the
            // bottom of their library" (Wild Magic Surge, Proteus Staff): the
            // same player puts both, the verb said once ([continued-subject]).
            (
                Some(Effect::Performed { by: b1, effect: pm }),
                Effect::Performed {
                    by: b2,
                    effect: second,
                },
                // "that player puts that card onto the battlefield and all other
                // cards revealed this way into their graveyard" (Oath of
                // Druids): the rest said as all the others.
            ) if b1 == b2
                && matches!(**pm, Effect::Move { .. })
                && matches!(&**second, Effect::Move { what: rest, .. }
                    if matches!(rest.quant, Quant::Rest { .. })
                        || rest.quant == Quant::All
                            && rest.filter.alts.iter().flatten().any(|a| matches!(a, Adj::OtherThan(_)))) =>
            {
                let without = out(|o| move_put_rest(o, second, false));
                syn::gapped(o, full, without);
            }
            // "put two into your hand and the rest on the bottom".
            (Some(Effect::Move { .. } | Effect::EntersAttacking { .. }), Effect::Move { .. })
            | (Some(Effect::Destroy { .. }), Effect::Destroy { .. })
            | (Some(Effect::Exile(_)), Effect::Exile(_))
            | (Some(Effect::Counter { unless: None, .. }), Effect::Counter { unless: None, .. })
            | (Some(Effect::Tap(_)), Effect::Tap(_))
            | (Some(Effect::Untap(_)), Effect::Untap(_))
            | (
                Some(Effect::Create {
                    who: Player::You, ..
                }),
                Effect::Create {
                    who: Player::You, ..
                },
            ) => {
                let without = match e {
                    Effect::Move { .. } => out(|o| move_put_rest(o, e, false)),
                    _ => out(|o| o.0.extend(full.0.iter().skip(1).cloned())),
                };
                syn::gapped(o, full, without);
            }
            // "That creature can't be blocked this turn and has base power
            // and toughness 1/1 until end of turn" (Atomic Microsizer): the
            // size said after the rule, with its subject once
            // ([restrict-then-base-pt]). The size's own rendering is a choice
            // of forms, so it can't be cut after its subject.
            (
                Some(Effect::Restrict { what: w1, .. }),
                Effect::Becomes {
                    what,
                    pt: Some(pt),
                    types,
                    gains,
                    keeps: k,
                    dur: d,
                },
            ) if same_subject(w1, what)
                && types.is_empty()
                && gains.is_empty()
                && *k == Keeps::implied_by(&[]) =>
            {
                let subject = out(|o| objects(o, what));
                let pred = out(|o| {
                    o.verb("have", obj_num(what));
                    o.w("base power and toughness");
                    o.tok(Tok::Pt(*pt));
                    dur(o, d);
                });
                syn::subject(o, subject, pred.clone(), pred);
            }
            // "It's a Skeleton in addition to its other types and has no
            // abilities" (Xu-Ifit, [has-no-abilities]).
            (
                Some(Effect::IsNow { what: w1, .. }),
                Effect::Loses {
                    what,
                    lost,
                    dur: Duration::Permanent,
                },
            ) if same_subject(w1, what)
                && matches!(
                    lost.as_slice(),
                    [Lost::All {
                        other: false,
                        of: Characteristic::Abilities
                    }]
                ) =>
            {
                let subject = out(|o| objects(o, what));
                let pred = out(|o| {
                    let loses = out(|o| {
                        o.verb("lose", obj_num(what));
                        lost_words(o, lost);
                    });
                    let none = out(|o| {
                        o.verb("have", obj_num(what));
                        o.w("no abilities");
                    });
                    syn::has_no_abilities(o, loses, none);
                });
                syn::subject(o, subject, pred.clone(), pred);
            }
            // "This creature gets +1/+0 until end of turn and deals 1 damage
            // to you": one object subject for both clauses.
            (Some(p), e)
                if obj_subject(p)
                    .zip(obj_subject(e))
                    .is_some_and(|(a, b)| same_subject(a, b)) =>
            {
                let subject = out(|o| objects(o, obj_subject(e).unwrap()));
                let n = subject.0.len();
                let pred = out(|o| o.0.extend(full.0.iter().skip(n).cloned()));
                let joined = out(|o| syn::subject(o, subject, pred.clone(), pred));
                if obj_subject(prev.unwrap()) == obj_subject(e) {
                    o.add(joined);
                } else {
                    // A target referred back to may also be its own
                    // sentence ("X target creatures can't be blocked this
                    // turn. Until end of turn, those creatures gain …").
                    let alone = out(|o| match lead_duration(e, &cx) {
                        Some(lead) => syn::position(o, named_or_it.clone(), lead),
                        None => o.add(named_or_it.clone()),
                    });
                    syn::position(o, joined, alone);
                }
            }
            // "and you untap all lands you control": an instruction with
            // its "you" said.
            (_, e) if says_no_player(e) => {
                let you = out(|o| o.w("you"));
                syn::subject(o, you, named_or_it.clone(), named_or_it);
            }
            _ => match lead_duration(e, &cx) {
                Some(lead) => syn::position(o, named_or_it, lead),
                None => o.add(named_or_it),
            },
        }
        // Said once after a run of such copies ("copy it if …, then copy
        // it if …. You may choose new targets for the copies").
        // "Copy target instant or sorcery spell, then return it to its
        // owner's hand. You may choose new targets for the copy." (Narset's
        // Reversal): said after the move of the original that follows.
        let moved = top && !cx.modal && i > 0 && e.moves_the_original();
        let copy_at = if moved { i - 1 } else { i };
        let after = copy_said_after(&es[copy_at]).filter(|_| {
            top && !cx.modal
                && es.get(copy_at + 1).and_then(copy_said_after).is_none()
                && (moved || !es.get(i + 1).is_some_and(Effect::moves_the_original))
        });
        // "If you do, copy that spell and you may choose new targets for the
        // copy. If the copy is …" (Mizzix): a copy inside a branch that goes
        // on past it says its choice where it is, as the branch's last
        // effect is not a copy for the ability to say it after.
        let after = after.or_else(|| {
            (!top
                && !cx.modal
                && i + 1 < es.len()
                && es[i + 1..].iter().all(|e| copy_said_after(e).is_none())
                && matches!(
                    e,
                    Effect::Copy {
                        may_choose_new_targets: true,
                        ..
                    }
                ))
            .then_some(false)
        });
        if let Some(many) = after {
            let run = es[..copy_at]
                .iter()
                .rev()
                .take_while(|e| copy_said_after(e).is_some())
                .count();
            new_targets_sentence(o, many || run > 0);
        }
        last = Out(o.0[start..].to_vec());
        if let Some(s) = subject_of(e) {
            implied = Some(s);
        }
        i += 1;
    }
}

/// Whether rendered words end at a closing quote.
fn ends_in_quote(o: &Out) -> bool {
    fn ends(ps: &[Piece]) -> bool {
        match ps.last() {
            Some(Piece::Toks(ts)) => ts.last() == Some(&Tok::Quote),
            Some(Piece::Alt(alts)) => alts.iter().any(|a| ends(a)),
            _ => false,
        }
    }
    ends(&o.0)
}

/// Instructions whose verb takes no player, which a "you" may still lead.
fn says_no_player(e: &Effect) -> bool {
    // "You return that card to the battlefield with an additional +1/+1
    // counter on it" (Drana, the Last Bloodchief).
    if let Effect::EntersWith { effect, .. } | Effect::EntersAttacking { effect, .. } = e {
        return says_no_player(effect);
    }
    matches!(
        e,
        Effect::Untap(_)
            | Effect::TapOrUntap(_)
            | Effect::AddMana(_)
            | Effect::Tap(_)
            | Effect::Exile(_)
            | Effect::Destroy { .. }
            | Effect::Attach { .. }
            | Effect::Move { .. }
            | Effect::Choose(_)
            | Effect::PutCounters { .. }
    )
}

/// "only the color its controller chose".
fn only_color_chosen_by(o: &mut Out, w: &Player) {
    o.w("only the color");
    player(o, w);
    o.w("chose");
}

/// Whether `b` is the subject `a` said again: the same words, or the one
/// target `a` chose, referred back to ([continued-subject]).
fn same_subject(a: &Objects, b: &Objects) -> bool {
    a == b
        || b.quant == Quant::Unresolved(Hint::Antecedent)
            && matches!(
                a.quant,
                Quant::Target { .. }
                    | Quant::OtherTarget { .. }
                    | Quant::AnyNumberOfTarget
                    | Quant::AnyNumberOfOtherTarget
            )
            && a.filter == b.filter
        || a.quant == b.quant && player_continued_in(&a.filter, &b.filter)
}

/// "each creature target player controls loses all abilities and becomes
/// …": the group said again with its target player (or target opponent,
/// Curious Colossus) as `That`.
fn player_continued_in(a: &Filter, b: &Filter) -> bool {
    let continued = |p: &Post| match p {
        Post::Controller(Player::Target | Player::TargetOpponent) => Post::Controller(Player::That),
        Post::Owner(Player::Target | Player::TargetOpponent) => Post::Owner(Player::That),
        p => p.clone(),
    };
    a.posts.iter().any(|p| {
        matches!(
            p,
            Post::Controller(Player::Target | Player::TargetOpponent)
                | Post::Owner(Player::Target | Player::TargetOpponent)
        )
    }) && a.alts == b.alts
        && a.kind == b.kind
        && a.or == b.or
        && a.posts.len() == b.posts.len()
        && a.posts.iter().map(continued).eq(b.posts.iter().cloned())
}

/// `same_subject` for players: "target player draws two cards and loses 2
/// life" continues the target as `That`.
fn same_player(a: &Player, b: &Player) -> bool {
    a == b
        || *b == Player::That
            && match a {
                Player::Target
                | Player::TargetOpponent
                | Player::NTarget { .. }
                | Player::AnyNumberOfTarget
                | Player::AnyNumberOfTargetOpponents => true,
                Player::OwnerOf(o) | Player::ControllerOf(o) => {
                    matches!(o.quant, Quant::Target { .. })
                }
                _ => false,
            }
}

/// "that player or that permanent's controller" ([that-player-or-controller]).
fn that_or_controller(p: &Player) -> bool {
    matches!(p, Player::OneOf(v) if matches!(v.as_slice(), [Player::That, Player::ControllerOf(_)]))
}

/// Whether `who` continues the last clause's subject.
fn continues_player(cx: &Cx, who: &Player) -> bool {
    cx.continues.as_ref().is_some_and(|c| same_player(c, who))
}

/// The object an effect's verb is said of, rendered first.
fn obj_subject(e: &Effect) -> Option<&Objects> {
    match e {
        Effect::Modify { what, .. } if what.quant != Quant::Next => Some(what),
        // "its activated abilities can't be activated": the object is the
        // abilities' owner, never a subject to say once for both clauses
        // ([possessive-activated-abilities]).
        Effect::Restrict {
            rule: Restriction::NoActivatedAbilities | Restriction::NoNonManaActivatedAbilities,
            ..
        } => None,
        Effect::GrantAbility { what, .. }
        | Effect::LoseAbility { what, .. }
        | Effect::LoseThisAbility { what, .. }
        | Effect::LoseKeywords { what, .. }
        | Effect::Restrict { what, .. }
        | Effect::Becomes { what, .. }
        | Effect::AlsoIs { what, .. } => Some(what),
        // "this creature has base power 4 and gains trample" (Turtle-Duck):
        // only the "has base power N" form names its subject first; "~'s base
        // power and toughness become 6/6 and they gain trample" (Moon Girl)
        // says the subject again.
        Effect::BaseBecomes {
            what,
            power: Some(Amount::N(_)),
            toughness: None,
            ..
        } => Some(what),
        Effect::Damage { source, .. } => source.as_ref(),
        _ => None,
    }
}

fn subject_of(e: &Effect) -> Option<Player> {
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
        | Effect::Sacrifice { who, .. }
        | Effect::Create { who, .. }
        | Effect::Pay { who, .. }
        | Effect::May { who, .. }
        | Effect::RevealHand(who)
        | Effect::UntilFound { who, .. }
        | Effect::DigUntilTotal { who, .. }
        | Effect::Performed { by: who, .. } => who.clone(),
        // "Counter target spell unless its controller pays {2}. If they do,
        // …": the "do" is the paying, so "they" is the payer.
        Effect::Unless { who, .. }
        | Effect::Counter {
            unless: Some((who, _)),
            ..
        } => who.clone(),
        _ => return None,
    })
}

/// "a number of +1/+1 counters on it equal to its power" after "put", the
/// amount before or after the object.
fn number_of_counters(o: &mut Out, n: &Amount, kind: &CounterKind, on: &Objects) {
    o.w("a number of");
    counter_noun(o, kind, Num::Pl);
    let on_first = out(|o| {
        o.w("on");
        objects(o, on);
        o.w("equal to");
        measure(o, n);
    });
    let equal_first = out(|o| {
        o.w("equal to");
        measure(o, n);
        o.w("on");
        objects(o, on);
    });
    syn::position(o, on_first, equal_first);
}

fn dur(o: &mut Out, d: &Duration) {
    match d {
        Duration::UntilEndOfTurn => o.w("until end of turn"),
        Duration::ThisTurn => o.w("this turn"),
        Duration::ThisCombat => o.w("this combat"),
        Duration::UntilEndOfCombat => o.w("until end of combat"),
        Duration::UntilYourNextTurn => o.w("until your next turn"),
        Duration::WhileSelfOnBattlefield => o.w("until ~ leaves the battlefield"),
        Duration::Permanent => {}
        Duration::RestOfGame => o.w("for the rest of the game"),
        Duration::ForAsLongAs(c) => {
            o.w("for as long as");
            condition(o, c);
        }
        Duration::UntilEndOfYourNextTurn => o.w("until the end of your next turn"),
        Duration::UntilYourNextEndStep => o.w("until your next end step"),
        Duration::UntilYourNextUpkeep => o.w("until your next upkeep"),
        Duration::UntilEvent(e) => {
            o.w("until");
            event(o, e);
        }
        // Said once, as its own sentence after the effects
        // ([pay-to-end-effect]).
        Duration::UntilPaidToEnd { .. } => {}
    }
}

/// "draw two cards", "draw cards equal to …".
fn cards(o: &mut Out, n: &Amount) {
    match n {
        Amount::PlusEach(a, each) => {
            cards(o, a);
            o.w("plus an additional card for each");
            each_time(o, each, false);
        }
        // "mills half their library, rounded down".
        Amount::Half { of, round_up } if matches!(&**of, Amount::CountOf(x) if matches!(&x.filter.posts[..], [Post::In(Zone::Library(_))])) =>
        {
            let Amount::CountOf(x) = &**of else {
                unreachable!()
            };
            let [Post::In(Zone::Library(w))] = &x.filter.posts[..] else {
                unreachable!()
            };
            let short = out(|o| {
                o.w("half");
                whose(o, w);
                o.w("library");
                rounded(o, *round_up);
            });
            let long = out(|o| {
                o.w("cards equal to");
                measure(o, n);
            });
            syn::half_library(o, short, long);
        }
        // "draw half X cards, rounded down".
        Amount::Half { of, round_up } if !is_measure(of) => {
            o.w("half");
            amount(o, of);
            o.noun("card", Num::Pl);
            rounded(o, *round_up);
        }
        n if is_measure(n) => {
            o.w("cards equal to");
            measure(o, n);
        }
        Amount::Plus(a, k) => {
            amount_a(o, a);
            o.noun("card", Num::Pl);
            o.w("plus");
            syn::number(o, *k);
        }
        Amount::UpTo(a) => {
            o.w("up to");
            amount(o, a);
            o.noun("card", amount_num(a));
        }
        Amount::Additional(a) if **a == Amount::N(1) => {
            let additional = out(|o| {
                amount_a(o, n);
                o.noun("card", Num::Sg);
            });
            syn::another_card(o, additional);
        }
        n => {
            amount_a(o, n);
            o.noun("card", amount_num(n));
        }
    }
}

/// "you or planeswalkers you control": what an attack went to, any of them.
fn attacked_list(o: &mut Out, rs: &[Recipient]) {
    for (i, r) in rs.iter().enumerate() {
        if i > 0 {
            o.w("or");
        }
        recipient(o, r);
    }
}

fn recipients(o: &mut Out, rs: &[Recipient]) {
    for (i, r) in rs.iter().enumerate() {
        list_sep(o, i, rs.len(), "and");
        recipient(o, r);
    }
}

fn recipient(o: &mut Out, r: &Recipient) {
    match r {
        Recipient::Objects(x) => objects(o, x),
        Recipient::Player(Player::That) => syn::them(o),
        Recipient::Player(p) => player(o, p),
        Recipient::Or(v) => match &v[..] {
            [Recipient::Player(p @ (Player::Target | Player::TargetOpponent)), Recipient::Objects(x)]
                if matches!(x.quant, Quant::Target { .. }) =>
            {
                player(o, p);
                o.w("or");
                filter(o, &x.filter, Num::Sg);
            }
            [Recipient::Player(Player::That), Recipient::Objects(x)]
                if x.quant == Quant::Unresolved(Hint::Antecedent) =>
            {
                o.w("that player or");
                filter(o, &x.filter, Num::Sg);
            }
            // "a player or planeswalker": "a" said once for both.
            [Recipient::Player(Player::APlayer), Recipient::Objects(x)]
                if x.quant == Quant::One =>
            {
                o.w("a player or");
                filter(o, &x.filter, Num::Sg);
            }
            // "an opponent or battle" (Bloodfeather Phoenix) is "an
            // opponent or a battle" with the article said once
            // ([article-said-once]).
            [Recipient::Player(Player::AnOpponent), Recipient::Objects(x)]
                if x.quant == Quant::One =>
            {
                let opponent = Recipient::Player(Player::AnOpponent);
                let mut full = Out::default();
                recipient(&mut full, &opponent);
                full.w("or");
                objects(&mut full, x);
                let mut once = Out::default();
                recipient(&mut once, &opponent);
                once.w("or");
                filter(&mut once, &x.filter, Num::Sg);
                syn::article_said_once(o, full, once);
            }
            v => {
                for (i, r) in v.iter().enumerate() {
                    if i > 0 {
                        o.w("or");
                    }
                    recipient(o, r);
                }
            }
        },
        Recipient::Same | Recipient::ControllerChooses => {}
        Recipient::Itself => o.w("itself"),
        Recipient::AttackedBy(x) => {
            o.w("the player or planeswalker");
            pronoun_or(
                o,
                x,
                |o| o.w("it's"),
                |o| {
                    objects(o, x);
                    o.w("is");
                },
            );
            o.w("attacking");
        }
    }
}

fn token(o: &mut Out, n: &Amount, t: &Token) {
    // "create half X Food tokens, rounded up".
    let half = match n {
        Amount::Half { of, round_up } if !is_measure(of) => Some((&**of, *round_up)),
        _ => None,
    };
    let counted = half.is_none() && (is_measure(n) || matches!(n, Amount::DieResult));
    if let Some((of, _)) = half {
        o.w("half");
        amount(o, of);
    } else if counted {
        o.w("a number of");
    } else {
        amount_a(o, n);
    }
    // "a tapped 2/1 … token … that's attacking that opponent" and "a 2/1 …
    // token … that's tapped and attacking that opponent" (Combat
    // Calligrapher): the same token.
    if t.tapped && t.attacking.is_some() {
        let lead = out(|o| token_body(o, n, t, half, counted, Lead::Tapped));
        let late = out(|o| token_body(o, n, t, half, counted, Lead::No));
        // "a tapped and attacking 4/3 … token" (U.S.S. Stargazer): only
        // when no player is named, which Oracle says after the token.
        if t.attacking == Some(Recipient::ControllerChooses) {
            let both = out(|o| token_body(o, n, t, half, counted, Lead::TappedAttacking));
            return syn::tapped_and_attacking_first(o, lead, late, both);
        }
        return syn::tapped_first(o, lead, late);
    }
    token_body(o, n, t, half, counted, t.tapped.into());
}

/// What a token's description says before its size: nothing, "tapped", or
/// "tapped and attacking".
#[derive(Clone, Copy, PartialEq)]
enum Lead {
    No,
    Tapped,
    TappedAttacking,
}

impl From<bool> for Lead {
    fn from(tapped: bool) -> Self {
        if tapped {
            Lead::Tapped
        } else {
            Lead::No
        }
    }
}

fn token_body(
    o: &mut Out,
    n: &Amount,
    t: &Token,
    half: Option<(&Amount, bool)>,
    counted: bool,
    lead_tapped: Lead,
) {
    // "a 1/1 Fish creature token that's all colors": the five colors said
    // out, or "all colors" after what the token has ([all-colors]).
    if t.colors
        == [
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ]
    {
        let spelled = out(|o| token_body_as(o, n, t, half, counted, lead_tapped, false));
        let all = out(|o| token_body_as(o, n, t, half, counted, lead_tapped, true));
        return syn::all_colors(o, spelled, all);
    }
    token_body_as(o, n, t, half, counted, lead_tapped, false);
}

#[allow(clippy::too_many_arguments)]
fn token_body_as(
    o: &mut Out,
    n: &Amount,
    t: &Token,
    half: Option<(&Amount, bool)>,
    counted: bool,
    lead_tapped: Lead,
    all_colors: bool,
) {
    if lead_tapped != Lead::No {
        o.w("tapped");
    }
    if lead_tapped == Lead::TappedAttacking {
        o.w("and attacking");
    }
    // "a legendary 0/0 green and blue Fractal creature token": the supertype
    // before the size and colors.
    let legendary = t.types.first().is_some_and(|x| x == "legendary");
    if legendary {
        o.w("legendary");
    }
    if let Some(pt) = &t.pt {
        o.tok(Tok::Pt(*pt));
    }
    for (i, c) in t.colors.iter().enumerate().filter(|_| !all_colors) {
        if i > 0 && i + 1 == t.colors.len() {
            o.w("and");
        }
        o.w(color_name(*c));
    }
    match (&t.named, &t.types[..]) {
        // "a Monster Role token": the Role's name says its subtype.
        (Some(name), [ty]) if ty == "role" => o.w(name),
        _ => {
            for ty in t.types.iter().skip(usize::from(legendary)) {
                o.w(ty);
            }
        }
    }
    o.noun("token", amount_num(n));
    if let Some((_, up)) = half {
        rounded(o, up);
    }
    token_has(o, t);
    if counted {
        o.w("equal to");
        measure(o, n);
    }
    if all_colors {
        that_is(o, amount_num(n));
        o.w("all colors");
    }
    if lead_tapped != Lead::TappedAttacking {
        token_attacking(o, n, t, lead_tapped == Lead::No);
    }
}

/// "that's tapped and attacking": said after everything else the token is.
fn token_attacking(o: &mut Out, n: &Amount, t: &Token, say_tapped: bool) {
    if let Some(r) = &t.attacking {
        that_is(o, amount_num(n));
        if t.tapped && say_tapped {
            o.w("tapped and");
        }
        o.w("attacking");
        recipient(o, r);
    }
}

/// "with flying and "…"": what a token has, keywords and quoted abilities
/// in either order, since the tree keeps them apart.
fn token_has(o: &mut Out, t: &Token) {
    if t.keywords.is_empty() && t.abilities.is_empty() {
        return;
    }
    o.w("with");
    token_list(o, t);
}

/// ". It has trample, haste, and "…"": what a token was created with, said
/// as a sentence of its own after the clause that creates it
/// ([token-has-quoted]).
fn token_it_has(o: &mut Out, num: Num, t: &Token) {
    o.tok(Tok::Period);
    syn::the_token(o, num);
    o.verb("have", num);
    token_list(o, t);
}

/// "flying and "…"": a token's keywords and quoted abilities in any order
/// that keeps each kind's own, since the tree keeps them apart: the quoted
/// abilities said after the first `j` keywords ("indestructible, "…," and
/// equip {0}", Nahiri, the Lithomancer).
fn token_list(o: &mut Out, t: &Token) {
    let items = t.keywords.len() + t.abilities.len();
    if items == 0 {
        return;
    }
    // Each item then the separator after it, so a quoted ability can take
    // the list's comma inside its closing quote: "…," and equip {0}.
    let sep = |o: &mut Out, i: usize| {
        if i < items {
            list_sep(o, i, items, "and");
        }
    };
    let list = |o: &mut Out, j: usize| {
        let mut i = 0;
        let ks = |o: &mut Out, i: &mut usize, ks: &[Keyword]| {
            for k in ks {
                keyword(o, k);
                *i += 1;
                sep(o, *i);
            }
        };
        ks(o, &mut i, &t.keywords[..j]);
        for a in &t.abilities {
            i += 1;
            if i < items && items > 2 {
                let outside = out(|o| {
                    quoted(o, a);
                    sep(o, i);
                });
                let inside = out(|o| {
                    quoted_with_comma(o, a);
                    if i + 1 == items {
                        o.w("and");
                    }
                });
                syn::comma_in_quote(o, outside, inside);
            } else {
                quoted(o, a);
                sep(o, i);
            }
        }
        ks(o, &mut i, &t.keywords[j..]);
    };
    if t.keywords.is_empty() || t.abilities.is_empty() {
        list(o, t.keywords.len());
    } else {
        let keywords_first = out(|o| list(o, t.keywords.len()));
        let abilities_first = out(|o| list(o, 0));
        let between = (1..t.keywords.len()).map(|j| out(|o| list(o, j))).collect();
        syn::token_list_order(o, keywords_first, abilities_first, between);
    }
}

fn restriction(o: &mut Out, r: &Restriction, n: Num) {
    match r {
        Restriction::AttacksDespiteDefender => {
            o.w("can attack as though");
            syn::it(o);
            o.w("didn't have defender");
        }
        Restriction::BlockedDespite(k) => {
            o.w("can be blocked as though");
            syn::it(o);
            o.w("didn't have");
            o.w(k);
        }
        Restriction::CantBlock => o.w("can't block"),
        Restriction::CantAttack => o.w("can't attack"),
        Restriction::CantAttackOrBlock => o.w("can't attack or block"),
        Restriction::CantBeBlocked => o.w("can't be blocked"),
        Restriction::CantBeAttacked => o.w("can't be attacked"),
        Restriction::CantBeBlockedExceptBy(f) => {
            o.w("can't be blocked except by");
            filter(o, f, Num::Pl);
        }
        Restriction::CantBeCountered => o.w("can't be countered"),
        Restriction::CantBeSacrificed => o.w("can't be sacrificed"),
        Restriction::CantBecomeUntapped => o.w("can't become untapped"),
        Restriction::CantBeCopied => o.w("can't be copied"),
        Restriction::CantBeTargetOf(by) => {
            o.w("can't be the");
            o.noun("target", n);
            o.w("of");
            filter(o, by, Num::Pl);
        }
        Restriction::DoesntUntap(p) => {
            o.verb("don't", n);
            o.w("untap during");
            if let Player::ControllerOf(_) = p {
                // Each object's own controller, said of one or of each
                // ([doesnt-untap-their-controllers]).
                let one = out(|o| {
                    player(o, p);
                    o.tok(Tok::Possessive);
                    o.w("untap step");
                });
                syn::their_controllers_untap_steps(o, one);
                return;
            }
            if *p == Player::You {
                o.w("your");
            } else {
                player(o, p);
                o.tok(Tok::Possessive);
            }
            o.w("untap step");
        }
        Restriction::AttacksEachCombat => {
            o.verb("attack", n);
            o.w("each combat if able");
        }
        Restriction::AttacksThisTurn => {
            o.verb("attack", n);
            o.w("this turn if able");
        }
        Restriction::AttacksNextTurn(whom) => {
            o.verb("attack", n);
            objects(o, whom);
            o.w("during its controller");
            o.tok(Tok::Possessive);
            o.w("next turn if able");
        }
        Restriction::BlocksEachCombat => {
            o.verb("block", n);
            o.w("each combat if able");
        }
        Restriction::BlocksThisTurn(whom) => {
            o.verb("block", n);
            if let Some(whom) = whom {
                objects(o, whom);
            }
            o.w("this turn if able");
        }
        Restriction::AttacksThisCombat(whom) => {
            o.verb("attack", n);
            if let Some(whom) = whom {
                player(o, whom);
            }
            o.w("this combat if able");
        }
        Restriction::BlocksThisCombat(whom) => {
            o.verb("block", n);
            if let Some(whom) = whom {
                objects(o, whom);
            }
            o.w("this combat if able");
        }
        Restriction::CantBeRegenerated => o.w("can't be regenerated"),
        Restriction::CanBlockOnly(f) => {
            o.w("can block only");
            filter(o, f, Num::Pl);
        }
        Restriction::CantBeBlockedBy(f) => {
            o.w("can't be blocked by");
            filter(o, f, Num::Pl);
        }
        Restriction::CantBeBlockedByMoreThanOne => {
            o.w("can't be blocked by more than one creature")
        }
        // Said with the blockers as the subject where the restriction is
        // rendered whole ([all-able-block]); this is the rule alone.
        Restriction::MustBeBlockedByAll(by) => {
            o.w("must be blocked by all");
            filter(o, by, Num::Pl);
            o.w("able to block it");
        }
        Restriction::AssignsDamageByToughness => {
            o.verb("assign", n);
            let its = if n == Num::Pl { "their" } else { "its" };
            o.w("combat damage equal to");
            o.w(its);
            o.w("toughness rather than");
            o.w(its);
            o.w("power");
        }
        Restriction::AssignsNoCombatDamage => {
            o.verb("assign", n);
            o.w("no combat damage");
        }
        Restriction::CantAttackAlone => o.w("can't attack alone"),
        Restriction::CantBlockAlone => o.w("can't block alone"),
        Restriction::CantAttackOrBlockAlone => o.w("can't attack or block alone"),
        Restriction::CantBeBlockedByFewerThan(k) => {
            o.w("can't be blocked except by");
            syn::number(o, *k);
            o.w("or more creatures");
        }
        Restriction::CanBlockAnyNumber => o.w("can block any number of creatures"),
        Restriction::CanBlockAdditional(_) => o.w("can block an additional creature each combat"),
        // "can't attack if defending player controls an untapped land",
        // "can't be blocked as long as defending player controls an
        // artifact" ([defending-player-restriction]).
        Restriction::Unless(r, Condition::Not(c)) => {
            restriction(o, r, n);
            syn::while_holds(o);
            condition(o, c);
        }
        Restriction::Unless(r, c) => {
            restriction(o, r, n);
            o.w("unless");
            condition(o, c);
        }
        Restriction::UnlessPays {
            rule,
            who,
            cost: c,
            per,
        } => {
            restriction(o, rule, n);
            o.w("unless");
            player(o, who);
            o.verb("pay", player_num(who));
            costs(o, c);
            if let Some(per) = per {
                o.w("for each");
                each_objects(o, per);
            }
        }
        Restriction::CantAttackPlayer(p) => {
            o.w("can't attack");
            player(o, p);
        }
        Restriction::CantAttackPlayerAttackedThisTurn => {
            o.w("can't attack a player it has already attacked this turn")
        }
        Restriction::NoActivatedAbilities => o.w("its activated abilities can't be activated"),
        Restriction::MayNotUntap => o.w("may not untap"),
        Restriction::DoesntUntapNextOf(who) => {
            o.verb("don't", n);
            o.w("untap during");
            whose(o, who);
            o.w("next untap step");
        }
        Restriction::DoesntUntapNext => {
            o.verb("don't", n);
            o.w("untap during");
            syn::its(o);
            o.noun("controller", Num::Any);
            o.tok(Tok::Possessive);
            o.w("next untap");
            o.noun("step", Num::Any);
        }
        Restriction::CantBlockAny(f) => {
            o.w("can't block");
            filter(o, f, Num::Pl);
        }
        Restriction::CantBlockObject(x) => {
            o.w("can't block");
            objects(o, x);
        }
        Restriction::CantAttackAnyOf(v) => {
            o.w("can't attack");
            for (i, r) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                recipient(o, r);
            }
        }
        Restriction::AttacksPlayerOtherThan(p) => {
            o.verb("attack", n);
            o.w("a player other than");
            player(o, p);
            o.w("if able");
        }
        Restriction::NoNonManaActivatedAbilities => {
            o.w("its activated abilities can't be activated unless they're mana abilities")
        }
        Restriction::CantEnterBattlefield => o.w("can't enter the battlefield"),
        Restriction::CantBeTurnedFaceUp => o.w("can't be turned face up"),
        Restriction::CantHaveCountersPut => o.w("can't have counters put on it"),
        Restriction::CantHave(ks) => {
            o.w("can't have");
            syn::or_gain(o);
            for (i, k) in ks.iter().enumerate() {
                if i > 0 {
                    syn::or_sep(o, i, ks.len());
                }
                keyword(o, k);
            }
        }
        Restriction::MustBeBlocked => o.w("must be blocked if able"),
    }
}

fn player_rule(o: &mut Out, r: &PlayerRule) {
    match r {
        // Said after "can't"; the grammar reads it only as "your life total
        // can't change", which `Effect::PlayerRestrict` renders.
        PlayerRule::LifeTotalCantChange => o.w("have their life total change"),
        PlayerRule::CantCast(x) => {
            o.w("cast");
            objects(o, x);
        }
        PlayerRule::CantSacrifice(x) => {
            o.w("sacrifice");
            objects(o, x);
        }
        // A land played leaves the zone it is named in.
        PlayerRule::CantPlayLands(x) => {
            o.w("play");
            zone_from(true, || objects(o, x));
        }
        PlayerRule::CantActivateAbilitiesOf(x) => {
            o.w("activate abilities of");
            objects(o, x);
        }
        PlayerRule::CantActivateAbilitiesExcept(v) => {
            o.w("activate abilities that aren't");
            for (i, k) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                adj(o, &Adj::Ability(*k), None);
                o.w("abilities");
            }
        }
        PlayerRule::CantDrawMoreThanEachTurn(n) => {
            o.w("draw more than");
            syn::number(o, *n);
            o.noun("card", if *n == 1 { Num::Sg } else { Num::Pl });
            o.w("each turn");
        }
        PlayerRule::CantCastMoreThanEachTurn { n, what } => {
            o.w("cast more than");
            syn::number(o, *n);
            filter(o, what, if *n == 1 { Num::Sg } else { Num::Pl });
            o.w("each turn");
        }
        PlayerRule::CantUntapMoreThan { n, what } => {
            o.w("untap more than");
            syn::number(o, *n);
            filter(o, what, if *n == 1 { Num::Sg } else { Num::Pl });
            o.w("during their untap steps");
        }
        PlayerRule::CantGainLife => o.w("gain life"),
        PlayerRule::CantDrawCards => o.w("draw cards"),
        PlayerRule::CantLoseLife => o.w("lose life"),
        PlayerRule::CantLoseGame => o.w("lose the game"),
        PlayerRule::NoLossForZeroLife => {
            o.w("lose the game for having");
            syn::number(o, 0);
            o.w("or less life");
        }
        PlayerRule::CantWinGame => o.w("win the game"),
        PlayerRule::CantSearchLibraries => o.w("search libraries"),
        PlayerRule::CantGetCounters => o.w("get counters"),
        PlayerRule::CantAttack(v) => {
            o.w("attack");
            attacked_list(o, v);
        }
    }
}

/// An effect's verb with an object subject: "~ deals", "target creature gets".
fn obj_subj(o: &mut Out, x: &Objects, verb: &str) {
    objects(o, x);
    o.verb(verb, obj_num(x));
}

/// "prevent all combat damage that would be dealt to you this turn": the
/// prevention, without what it does after it prevents damage.
/// [damage-life-floor]: "damage that would reduce your life total to less
/// than 1 reduces it to 1 instead".
fn damage_life_floor(o: &mut Out, who: &Player, floor: u32) {
    o.w("damage that would reduce");
    whose(o, who);
    o.w("life total to less than");
    syn::number(o, floor);
    o.w("reduces it to");
    syn::number(o, floor);
    o.w("instead");
}

fn prevent(
    o: &mut Out,
    combat_only: bool,
    n: &Option<Amount>,
    to: Option<&[Recipient]>,
    by: Option<&Objects>,
    d: &Duration,
) {
    o.w("prevent");
    match n {
        None => o.w("all"),
        Some(n) => {
            o.w("the next");
            amount(o, n);
        }
    }
    if combat_only {
        o.w("combat");
    }
    // "damage that black and/or red sources would deal to creatures
    // you control": the same damage, said actively.
    // "dealt to and dealt by target creature": one object, both ways.
    let both = |t: &[Recipient], b: &Objects| match t {
        [Recipient::Objects(a)] => same_subject(a, b).then(|| a.clone()),
        _ => None,
    };
    // "damage that would be dealt by target creature" and "damage target
    // creature would deal": the same source, said actively, the relative
    // "that" said or left out ([prevent-source-active]).
    if let Some(b) = by {
        if to.is_none_or(|t| both(t, b).is_none()) {
            let passive = out(|o| prevent_dealt(o, to, by, d, &both));
            let active = out(|o| {
                o.w("damage");
                syn::relative_that(o);
                objects(o, b);
                o.w("would deal");
                if let Some(t) = to {
                    o.w("to");
                    recipients(o, t);
                }
                dur(o, d);
            });
            syn::voice(o, passive, active);
            return;
        }
    }
    prevent_dealt(o, to, by, d, &both);
}

/// The rest of a prevention said passively: "damage that would be dealt to
/// … by … this turn".
fn prevent_dealt(
    o: &mut Out,
    to: Option<&[Recipient]>,
    by: Option<&Objects>,
    d: &Duration,
    both: &dyn Fn(&[Recipient], &Objects) -> Option<Objects>,
) {
    if let (Some(t), Some(b)) = (to, by) {
        if both(t, b).is_none() {
            o.w("damage that would be dealt to");
            recipients(o, t);
            let spelled = out(|o| {
                o.w("by");
                objects(o, b);
                dur(o, d);
            });
            if *d == Duration::Permanent {
                o.add(spelled);
            } else {
                let between = out(|o| {
                    dur(o, d);
                    o.w("by");
                    objects(o, b);
                });
                syn::prevent_duration_first(o, spelled, between);
            }
            return;
        }
    }
    o.w("damage that would be dealt");
    match (to, by) {
        (Some(t), Some(b)) if both(t, b).is_some() => {
            o.w("to and dealt by");
            objects(o, &both(t, b).unwrap_or_else(|| b.clone()));
        }
        _ => {
            let tail = out(|o| {
                if let Some(t) = to {
                    o.w("to");
                    recipients(o, t);
                }
                if let Some(b) = by {
                    o.w("by");
                    objects(o, b);
                }
            });
            let spelled = out(|o| {
                o.add(tail.clone());
                dur(o, d);
            });
            if (to.is_some() || by.is_some()) && *d != Duration::Permanent {
                let first = out(|o| {
                    dur(o, d);
                    o.add(tail.clone());
                });
                syn::prevent_duration_first(o, spelled, first);
            } else {
                o.add(spelled);
            }
            return;
        }
    }
    dur(o, d);
}

fn effect(o: &mut Out, e: &Effect, cx: &Cx) {
    let Some((unit, per)) = per_count(e) else {
        return effect_plain(o, e, cx);
    };
    let counted = out(|o| effect_plain(o, e, cx));
    let trailing = |o: &mut Out, count: &dyn Fn(&mut Out)| match &unit {
        // "create a … token for each nontoken creature that died …. Those
        // tokens have "…"" (Vile Redeemer): what the tokens have said
        // after the count ([token-has-quoted]).
        Effect::Create { who, n, token: t }
            if (!t.keywords.is_empty() || !t.abilities.is_empty()) && t.attacking.is_none() =>
        {
            let inline = out(|o| {
                effect(o, &unit, cx);
                o.w("for each");
                count(o);
            });
            let it_has = out(|o| {
                let bare = Effect::Create {
                    who: who.clone(),
                    n: n.clone(),
                    token: Token {
                        keywords: vec![],
                        abilities: vec![],
                        ..t.clone()
                    },
                };
                effect(o, &bare, cx);
                o.w("for each");
                count(o);
                token_it_has(o, Num::Pl, t);
            });
            syn::token_has(o, inline, it_has, None);
        }
        _ => {
            effect(o, &unit, cx);
            o.w("for each");
            count(o);
        }
    };
    let per_each = match per {
        Amount::NumberOfBasicLandTypes(among) => out(|o| {
            trailing(o, &|o| {
                o.w("basic land type among");
                objects(o, among);
            })
        }),
        Amount::NumberOfCardTypes(among) => out(|o| {
            trailing(o, &|o| {
                o.w("card type among");
                objects(o, among);
            })
        }),
        Amount::DifferentValuesAmong {
            stat: s @ (Stat::ManaValue | Stat::Power | Stat::Toughness),
            among,
        } => out(|o| {
            trailing(o, &|o| {
                o.w("different");
                o.w(stat_one(*s));
                o.w("among");
                objects(o, among);
            })
        }),
        Amount::NumberOfCreatureTypes(among) => out(|o| {
            trailing(o, &|o| {
                o.w("creature type among");
                objects(o, among);
            })
        }),
        Amount::PartySize(p) => out(|o| {
            trailing(o, &|o| {
                o.w("creature in");
                whose(o, p);
                o.w("party");
            })
        }),
        // "deals 2 damage … for each card you've drawn this turn"
        // ([for-each-card-drawn]).
        Amount::CardsDrawnThisTurn(_) => {
            out(|o| trailing(o, &|o| o.w("card you've drawn this turn")))
        }
        // "You gain 1 life for each of its colors" ([per-its-colors]).
        Amount::NumberOfColors(p) => {
            let x = one_objects_colors(p).expect("per_count counts one object's colors");
            out(|o| trailing(o, &|o| of_its_colors(o, x)))
        }
        // "For each land you control, create a Treasure token" said with
        // the count first, as a loop is ([for-each-is-the-amount]).
        Amount::CountOf(each) => {
            let lead = out(|o| {
                o.w("for each");
                each_objects(o, each);
                o.w(",");
                effect(o, &unit, cx);
            });
            let trail = out(|o| trailing(o, &|o| each_objects(o, each)));
            out(|o| syn::position(o, lead, trail))
        }
        t @ (Amount::TimesCast { .. } | Amount::TimesCastFrom { .. } | Amount::TimesKicked) => {
            out(|o| trailing(o, &|o| each_time(o, t, false)))
        }
        // "Put a -1/-1 counter on this creature for each 1 damage prevented
        // this way", or with the count first.
        Amount::DamagePrevented => {
            let lead = out(|o| {
                o.w("for each 1 damage prevented this way,");
                effect(o, &unit, cx);
            });
            let trail = out(|o| trailing(o, &|o| o.w("1 damage prevented this way")));
            out(|o| syn::each_point_prevented(o, lead, trail))
        }
        // "For each odd result, create …", "For each bribery vote, create …".
        Amount::RolledResults(_) | Amount::Votes(_) => out(|o| {
            o.w("for each");
            amount(o, per);
            o.w(",");
            effect(o, &unit, cx);
        }),
        _ => unreachable!("per_count counts only these"),
    };
    syn::for_each_is_the_amount(o, counted, per_each);
}

/// What a clause of a counted run counts: a counted clause's objects, or
/// a leading loop's.
fn run_each(e: &Effect) -> Option<&Objects> {
    match e {
        Effect::ForEach {
            order: ClauseOrder::Leading,
            each,
            ..
        } => Some(each),
        _ => match per_count(e) {
            Some((_, Amount::CountOf(each))) => Some(each),
            _ => None,
        },
    }
}

/// A clause of a counted run as said once per object.
fn run_units(e: &Effect) -> Vec<Effect> {
    match e {
        Effect::ForEach { then, .. } => then.clone(),
        _ => vec![per_count(e).expect("a counted clause").0],
    }
}

/// Two or more clauses in a row counting the same objects, one of them a
/// counted clause: where they start and how many.
/// A run of two or more moves of up to one card each, alike but for the
/// card's kind, with the same posts ([put-one-of-each]): where it starts
/// and how long it is.
fn one_of_each_run(es: &[Effect]) -> Option<(usize, usize)> {
    let card = |e: &Effect| match e {
        Effect::Move { what, .. }
            if what.quant == Quant::UpTo(Amount::N(1))
                && what.filter.kind == Some(Noun::Card)
                && what.filter.or.is_none()
                && !what.filter.alts.is_empty() =>
        {
            let mut bare = e.clone();
            if let Effect::Move { what, .. } = &mut bare {
                what.filter.alts.clear();
            }
            Some(bare)
        }
        _ => None,
    };
    let mut i = 0;
    while i < es.len() {
        if let Some(first) = card(&es[i]) {
            let len = es[i..]
                .iter()
                .take_while(|e| card(e).as_ref() == Some(&first))
                .count();
            if len >= 2 {
                return Some((i, len));
            }
        }
        i += 1;
    }
    None
}

/// Two options in a row, "you may cast" an up-to-one target for free, the
/// first's objects with the second's zone and properties
/// ([cast-either-target]): the two targets.
fn cast_either<'a>(x: &'a Effect, y: &'a Effect) -> Option<(&'a Objects, &'a Objects)> {
    let cast = |e: &'a Effect| match e {
        Effect::May {
            who: Player::You,
            then,
        } => match &then[..] {
            [Effect::Cast {
                verb: CastVerb::Cast,
                what,
                payment: Payment::Free,
                dur: Duration::Permanent,
            }] if matches!(
                what.quant,
                Quant::Target {
                    n: Amount::N(1),
                    up_to: true
                }
            ) =>
            {
                Some(what)
            }
            _ => None,
        },
        _ => None,
    };
    let (a, b) = (cast(x)?, cast(y)?);
    (!b.filter.posts.is_empty() && a.filter.posts == b.filter.posts).then_some((a, b))
}

fn counted_run(es: &[Effect]) -> Option<(usize, usize)> {
    let counted = |e: &Effect| matches!(per_count(e), Some((_, Amount::CountOf(_))));
    let mut i = 0;
    while i < es.len() {
        let Some(each) = run_each(&es[i]) else {
            i += 1;
            continue;
        };
        // Later clauses name a target of the first as `That`.
        let again = crate::ast::targeted_again(each);
        let len = 1 + es[i + 1..]
            .iter()
            .take_while(|e| run_each(e).is_some_and(|o| *o == again || o == each))
            .count();
        if len >= 2 && es[i..i + len].iter().any(counted) {
            return Some((i, len));
        }
        i += len;
    }
    None
}

fn effect_plain(o: &mut Out, e: &Effect, cx: &Cx) {
    let chosen_to_move = cx.chosen_to_move && matches!(e, Effect::Choose(Choice::Objects(_)));
    zone_from(chosen_to_move || moves_from_a_zone(e), || {
        created_attacking(o, e, cx)
    })
}

/// "its colors", "that spell's colors": one object's colors, counted
/// ([per-its-colors]); a set's ("colors among permanents you control") is
/// none.
fn one_objects_colors(p: &Palette) -> Option<&Objects> {
    match p {
        Palette::ColorsOf(x)
            if !matches!(
                x.quant,
                Quant::Plural | Quant::All | Quant::Each | Quant::One
            ) =>
        {
            Some(x)
        }
        _ => None,
    }
}

/// "of its colors", "of that spell's colors".
fn of_its_colors(o: &mut Out, x: &Objects) {
    o.w("of");
    possessive_of(o, x);
    o.w("colors");
}

/// A life gain, token creation, counter placement, life loss, damage, mill
/// or discard whose amount is a count, or two, three or four times one, as the
/// verb's one event of a unit and what it counts ([for-each-is-the-amount],
/// [for-each-basic-land-type]).
fn per_count(e: &Effect) -> Option<(Effect, &Amount)> {
    fn per(n: &Amount) -> Option<(u32, &Amount)> {
        let counted = |a: &Amount| {
            matches!(
                a,
                Amount::NumberOfBasicLandTypes(_)
                    | Amount::NumberOfCardTypes(_)
                    | Amount::NumberOfCreatureTypes(_)
                    | Amount::DifferentValuesAmong { .. }
                    | Amount::PartySize(_)
                    | Amount::CountOf(_)
                    | Amount::TimesCast { .. }
                    | Amount::TimesCastFrom { .. }
                    | Amount::TimesKicked
                    | Amount::DamagePrevented
                    | Amount::RolledResults(_)
                    | Amount::Votes(_)
                    | Amount::CardsDrawnThisTurn(Player::You)
            ) || matches!(a, Amount::NumberOfColors(p) if one_objects_colors(p).is_some())
        };
        match n {
            a if counted(a) => Some((1, a)),
            Amount::Twice(a) if counted(a) => Some((2, &**a)),
            Amount::Twice(a) => match &**a {
                Amount::Twice(a) if counted(a) => Some((4, &**a)),
                _ => None,
            },
            Amount::Thrice(a) if counted(a) => Some((3, &**a)),
            _ => None,
        }
    }
    let unit = |k: u32| Amount::N(k);
    match e {
        Effect::GainLife { who, n } => per(n).map(|(k, a)| {
            (
                Effect::GainLife {
                    who: who.clone(),
                    n: unit(k),
                },
                a,
            )
        }),
        Effect::LoseLife { who, n } => per(n).map(|(k, a)| {
            (
                Effect::LoseLife {
                    who: who.clone(),
                    n: unit(k),
                },
                a,
            )
        }),
        Effect::Create { who, n, token } => per(n).map(|(k, a)| {
            (
                Effect::Create {
                    who: who.clone(),
                    n: unit(k),
                    token: token.clone(),
                },
                a,
            )
        }),
        Effect::CreateNamed {
            who,
            n,
            token,
            name,
        } => per(n).map(|(k, a)| {
            (
                Effect::CreateNamed {
                    who: who.clone(),
                    n: unit(k),
                    token: token.clone(),
                    name: name.clone(),
                },
                a,
            )
        }),
        Effect::RemoveCounters { n, kind, from } => per(n).map(|(k, a)| {
            (
                Effect::RemoveCounters {
                    n: unit(k),
                    kind: kind.clone(),
                    from: from.clone(),
                },
                a,
            )
        }),
        Effect::PutCounters { n, kind, on } => per(n).map(|(k, a)| {
            (
                Effect::PutCounters {
                    n: unit(k),
                    kind: kind.clone(),
                    on: on.clone(),
                },
                a,
            )
        }),
        Effect::Damage {
            source,
            n,
            to,
            unpreventable,
            excess_to,
        } => per(n).map(|(k, a)| {
            (
                Effect::Damage {
                    source: source.clone(),
                    n: unit(k),
                    to: to.clone(),
                    unpreventable: *unpreventable,
                    excess_to: excess_to.clone(),
                },
                a,
            )
        }),
        Effect::Mill { who, n } => per(n).map(|(k, a)| {
            (
                Effect::Mill {
                    who: who.clone(),
                    n: unit(k),
                },
                a,
            )
        }),
        Effect::Discard {
            who,
            what:
                Objects {
                    quant: Quant::N(n),
                    filter,
                },
        } => per(n).filter(|(k, _)| *k == 1).map(|(_, a)| {
            (
                Effect::Discard {
                    who: who.clone(),
                    what: Objects {
                        quant: Quant::One,
                        filter: filter.clone(),
                    },
                },
                a,
            )
        }),
        _ => None,
    }
}

/// A token created tapped and attacking, said in the clause or as a
/// sentence of its own ([enters-tapped-and-attacking]).
fn created_attacking(o: &mut Out, e: &Effect, cx: &Cx) {
    // "put it onto the battlefield. It enters tapped and attacking that
    // player" (Shark Shredder): a card put tapped and attacking, said the
    // same two ways.
    if let Effect::EntersAttacking { effect: inner, at } = e {
        if let Effect::Move {
            what, tapped: true, ..
        } = &**inner
        {
            let num = obj_num(what);
            let (bare, _) = untapped(inner);
            let clause = out(|o| effect_said(o, e, cx));
            let sentence = out(|o| {
                zone_from(true, || effect_said(o, &bare, cx));
                o.tok(Tok::Period);
                o.w(if num == Num::Pl { "they" } else { "it" });
                o.verb("enter", num);
                o.w("tapped and attacking");
                recipient(o, at);
            });
            return syn::enters_tapped_and_attacking(o, clause, sentence);
        }
    }
    let mut bare = e.clone();
    let (n, r, name) = match &mut bare {
        Effect::Create { n, token, .. } | Effect::CreateNamed { n, token, .. }
            if token.tapped && token.attacking.is_some() =>
        {
            token.tapped = false;
            let r = token.attacking.take();
            let name = match e {
                Effect::CreateNamed { name, .. } => Some(name.clone()),
                _ => None,
            };
            (n.clone(), r, name)
        }
        Effect::CreateCopy {
            n,
            tapped,
            attacking,
            ..
        } if *tapped && attacking.is_some() => {
            *tapped = false;
            (n.clone(), attacking.take(), None)
        }
        _ => return effect_said(o, e, cx),
    };
    let Some(r) = r else {
        return effect_said(o, e, cx);
    };
    let clause = out(|o| effect_said(o, e, cx));
    let sentence = out(|o| {
        effect_said(o, &bare, cx);
        o.tok(Tok::Period);
        let num = amount_num(&n);
        syn::the_created_token(o, num, name.as_deref());
        o.verb("enter", num);
        o.w("tapped and attacking");
        recipient(o, &r);
    });
    syn::enters_tapped_and_attacking(o, clause, sentence);
}

/// "~ deals 3 damage to any target", "deals damage equal to …".
fn damage(o: &mut Out, source: &Option<Objects>, n: &Amount, to: &[Recipient], cx: &Cx) {
    // "Up to two target creatures you control each deal damage equal to
    // their power to …" ([each-deal-their-power]).
    if let (Some(s), Amount::PowerOf(x)) = (source, n) {
        // The `Said` visitor hands `Itself` over as an Antecedent.
        let itself = matches!(x.quant, Quant::Itself | Quant::Unresolved(Hint::Antecedent))
            && x.filter == Filter::default();
        let plural_targets = matches!(&s.quant, Quant::Target { n, .. } if *n != Amount::N(1));
        if itself && plural_targets && !cx.modal {
            objects(o, s);
            o.w("each deal damage equal to their power to");
            recipients(o, to);
            return;
        }
    }
    match source {
        // "you may have this land deal 3 damage": after "may", an
        // object's verb is said with "have".
        Some(s) if cx.modal => {
            o.w("have");
            objects(o, s);
            o.verb("deal", Num::Pl);
        }
        Some(s) => {
            objects(o, s);
            syn::also(o);
            o.verb("deal", obj_num(s));
        }
        None => o.verb("deal", Num::Any),
    }
    if to[..] == [Recipient::Same] {
        amount(o, n);
        o.w("damage");
    } else if is_measure(n) {
        // "deals damage to any target equal to …": either order.
        let amount_first = out(|o| {
            o.w("damage equal to");
            measure(o, n);
            o.w("to");
            recipients(o, to);
        });
        let target_first = out(|o| {
            o.w("damage to");
            recipients(o, to);
            o.w("equal to");
            measure(o, n);
        });
        syn::position(o, amount_first, target_first);
    } else {
        amount(o, n);
        o.w("damage to");
        recipients(o, to);
    }
}

fn effect_said(o: &mut Out, e: &Effect, cx: &Cx) {
    match e {
        Effect::With { then, .. } | Effect::Run(then) => clauses(o, then, cx),
        Effect::Draw { who, n } => {
            subj(o, who, "draw", cx);
            cards(o, n);
        }
        Effect::Discard { who, what } => {
            subj(o, who, "discard", cx);
            objects(o, what);
        }
        Effect::DiscardHand(who) => {
            subj(o, who, "discard", cx);
            o.w(if *who == Player::You {
                "your hand"
            } else {
                "their hand"
            });
        }
        // "If damage is prevented this way, this creature deals that much
        // damage to target player" (Vengeful Archon): in a shield's rest,
        // damage was always prevented when the rest is done.
        Effect::Damage { source, n, to, .. } if *n == Amount::DamagePrevented => {
            let equal = out(|o| damage(o, source, n, to, cx));
            let that_much = out(|o| {
                o.w("if damage is prevented this way,");
                damage(o, source, &Amount::ThatMany, to, cx);
            });
            syn::damage_prevented_that_much(o, equal, that_much);
        }
        Effect::Damage {
            source,
            n,
            to,
            unpreventable,
            excess_to,
        } => {
            damage(o, source, n, to, cx);
            if *unpreventable {
                syn::damage_unpreventable(o);
            }
            // [excess-dealt-instead]: its own sentence after the damage.
            if let Some(t) = excess_to {
                o.w(". excess damage is dealt to");
                recipients(o, t);
                o.w("instead");
            }
        }
        Effect::Destroy { what, no_regen } => {
            o.w("destroy");
            objects(o, what);
            if *no_regen {
                cant_be_regenerated(o, &[what]);
            }
        }
        Effect::Exile(x) => {
            o.w("exile");
            objects(o, x);
        }
        Effect::Move { .. } => move_effect(o, e, Num::Pl),
        Effect::Counter { what, unless } => {
            o.w("counter");
            objects(o, what);
            if let Some((who, c)) = unless {
                o.w("unless");
                player(o, who);
                if let [Cost::Mana(_), Cost::ManaPer { .. }] = c.as_slice() {
                    unless_costs(o, c, player_num(who));
                } else if let [Cost::PayLife(n)] = c.as_slice() {
                    o.verb("pay", player_num(who));
                    life(o, n);
                } else {
                    o.verb("pay", player_num(who));
                    costs(o, c);
                }
            }
        }
        Effect::Create { who, n, token: t } => {
            subj(o, who, "create", cx);
            // "Create a … token. It has "Sacrifice this token: Add {C}."".
            if (!t.keywords.is_empty() || !t.abilities.is_empty()) && t.attacking.is_none() {
                let with = out(|o| token(o, n, t));
                let it_has = out(|o| {
                    let bare = Token {
                        keywords: vec![],
                        abilities: vec![],
                        ..t.clone()
                    };
                    token(o, n, &bare);
                    token_it_has(o, amount_num(n), t);
                });
                // "a … token with flying. It has "…"" (Triskelion).
                let split = (!t.keywords.is_empty() && !t.abilities.is_empty()).then(|| {
                    out(|o| {
                        let keywords = Token {
                            abilities: vec![],
                            ..t.clone()
                        };
                        token(o, n, &keywords);
                        let abilities = Token {
                            keywords: vec![],
                            ..t.clone()
                        };
                        token_it_has(o, amount_num(n), &abilities);
                    })
                });
                syn::token_has(o, with, it_has, split);
            } else {
                token(o, n, t)
            }
        }
        // "put a number of +1/+1 counters on it equal to its power", the
        // amount before or after the object.
        Effect::PutCounters { n, kind, on } if is_measure(n) => {
            o.w("put");
            number_of_counters(o, n, kind, on);
        }
        Effect::PutCounters {
            n: Amount::N(1),
            kind: CounterKind::Chosen,
            on,
        } => {
            let put = out(|o| {
                o.w("put");
                syn::chosen_counter(o, true);
                o.w("on");
                objects(o, on);
            });
            let give = out(|o| {
                o.w("give");
                objects(o, on);
                o.w("another counter of that kind");
            });
            syn::put_or_give_counter(o, put, give);
        }
        Effect::PutCounters { n, kind, on } => {
            o.w("put");
            if matches!(kind, CounterKind::OneOf(_)) {
                syn::your_choice_of(o);
            }
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
            o.w("on");
            objects(o, on);
        }
        Effect::RemoveAnyCounters { n, from } => {
            o.w("remove");
            match n {
                Amount::AnyAmount => o.w("any number of"),
                n => amount_a(o, n),
            }
            o.noun("counter", amount_num(n));
            o.w("from");
            objects(o, from);
        }
        Effect::RemoveCounters {
            n: Amount::N(1),
            kind: CounterKind::Chosen,
            from,
        } => {
            o.w("remove");
            syn::chosen_counter(o, false);
            o.w("from");
            objects(o, from);
        }
        Effect::RemoveCounters { n, kind, from } => {
            o.w("remove");
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
            o.w("from");
            // "from each of any number of Sagas you control" (Garnet)
            // ([each-of-chosen]).
            if matches!(&from.quant, Quant::AnyNumber)
                || matches!(&from.quant, Quant::N(k) if *k != Amount::N(1))
            {
                syn::each_of(o);
            }
            objects(o, from);
        }
        Effect::Modify {
            what,
            pt,
            gains,
            dur: d,
        } => {
            if what.quant == Quant::Next {
                obj_subj(o, what, "have");
                keyword_list(o, gains);
                return;
            }
            // "you may have target creature get -1/-1": after "may", an
            // object's verb is said with "have", in the plain form.
            let n = if cx.modal {
                let have = out(|o| {
                    o.w("have");
                    objects(o, what);
                });
                let plain = out(|o| objects(o, what));
                syn::have_or_not(o, have, plain);
                Num::Any
            } else {
                objects(o, what);
                obj_num(what)
            };
            syn::also(o);
            if n != Num::Sg {
                syn::each_after(o);
            }
            let get = |o: &mut Out, pt: &Pt| {
                o.verb("get", n);
                syn::additional(o);
                o.tok(Tok::Pt(*pt));
            };
            let gain = |o: &mut Out| {
                o.verb("gain", n);
                keyword_list(o, gains);
            };
            match pt {
                Some(pt) if !gains.is_empty() => {
                    // "get +X/+X and gain trample", "gain trample and get
                    // +X/+X": two predicates in either order.
                    let get_first = out(|o| {
                        get(o, pt);
                        o.w("and");
                        gain(o);
                    });
                    let gain_first = out(|o| {
                        gain(o);
                        o.w("and");
                        get(o, pt);
                    });
                    syn::position(o, get_first, gain_first);
                }
                Some(pt) => get(o, pt),
                None => gain(o),
            }
            dur(o, d);
        }
        Effect::GainLife { who, n } => {
            subj(o, who, "gain", cx);
            life(o, n);
        }
        Effect::LoseLife { who, n } => {
            subj(o, who, "lose", cx);
            life(o, n);
        }
        Effect::AddMana(ManaAdd::EachTypeUnspent) => {
            o.w("double the amount of each type of unspent mana you have")
        }
        Effect::AddMana(m) => {
            o.w("add");
            mana_add(o, m);
        }
        Effect::Search {
            who,
            zones,
            either: any_zone,
            what,
            and,
        } => {
            subj(o, who, "search", cx);
            // [search-zones]: the first zone's owner, then each zone by its
            // noun, the last after "and" or "and/or".
            let noun = |z: &Zone| match z {
                Zone::Library(_) => Some("library"),
                Zone::Graveyard(_) => Some("graveyard"),
                Zone::Hand(_) => Some("hand"),
                Zone::OutsideTheGame => Some("outside the game"),
                _ => None,
            };
            let owner = match zones.first() {
                Some(Zone::Library(w) | Zone::Graveyard(w) | Zone::Hand(w)) => Some(w),
                _ => None,
            };
            match (owner, zones.iter().map(noun).collect::<Option<Vec<_>>>()) {
                (Some(w), Some(nouns)) if nouns.len() > 1 || zones.len() == 1 => {
                    whose(o, w);
                    let last = nouns.len() - 1;
                    for (k, n) in nouns.iter().enumerate() {
                        if k == last && k > 0 {
                            o.w(if *any_zone { "and/or" } else { "and" });
                        }
                        o.w(n);
                        if last > 1 && k < last {
                            o.w(",");
                        }
                    }
                }
                _ => {
                    for z in zones {
                        zone(o, z);
                    }
                }
            }
            o.w("for");
            // [search-and-or]: "up to one X and up to one Y" is said "an X
            // and/or a Y".
            let one = |x: &Objects| x.quant == Quant::UpTo(Amount::N(1));
            let either = !and.is_empty() && one(what) && and.iter().all(one);
            let said = |x: &Objects| {
                let mut x = x.clone();
                if either {
                    x.quant = Quant::One;
                }
                x
            };
            objects(o, &said(what));
            // [search-list]: three or more are "A, B, and C".
            let list = and.len() > 1;
            for (k, x) in and.iter().enumerate() {
                if list {
                    o.w(",");
                }
                if !list || k + 1 == and.len() {
                    o.w(if either { "and/or" } else { "and" });
                }
                objects(o, &said(x));
            }
        }
        Effect::Scry(n) => {
            syn::you_scry(o);
            amount(o, n);
        }
        Effect::Surveil(n) => {
            syn::you_act(o, "surveil");
            amount(o, n);
        }
        Effect::Mill { who, n } => {
            subj(o, who, "mill", cx);
            cards(o, n);
        }
        Effect::Action { by, name, n } => {
            match by {
                // "you may have it connive" ([have-it-act]).
                Some(x) if cx.modal => {
                    o.w("have");
                    objects(o, x);
                    o.verb(name, Num::Pl);
                }
                Some(x) => obj_subj(o, x, name),
                None => syn::you_act(o, name),
            }
            if let Some(n) = n {
                amount(o, n);
            }
        }
        Effect::Tap(x) => {
            o.w("tap");
            objects(o, x);
        }
        Effect::Untap(x) => {
            o.w("untap");
            objects(o, x);
        }
        Effect::TapOrUntap(x) => {
            o.w("tap or untap");
            objects(o, x);
        }
        Effect::Sacrifice {
            who: Player::Each,
            what,
        } if what.quant == Quant::All
            && what.filter.posts.last() == Some(&Post::Controller(Player::That)) =>
        {
            let active = out(|o| {
                subj(o, &Player::Each, "sacrifice", cx);
                objects(o, what);
            });
            let mut each = what.clone();
            each.quant = Quant::Each;
            each.filter.posts.pop();
            let passive = out(|o| {
                objects(o, &each);
                o.w("is sacrificed by its controller");
            });
            syn::sacrificed_by_controller(o, active, passive);
        }
        Effect::Sacrifice { who, what } => {
            subj(o, who, "sacrifice", cx);
            match who {
                Player::ControllerOf(x) | Player::OwnerOf(x)
                    if **x == *what && x.quant == Quant::Unresolved(Hint::Antecedent) =>
                {
                    let named = out(|o| objects(o, what));
                    syn::again_it(o, named);
                }
                _ => objects(o, what),
            }
        }
        Effect::FightEachOther(a) => {
            objects(o, a);
            o.verb("fight each other", Num::Pl);
        }
        Effect::Fight { a, b } => {
            if cx.modal {
                o.w("have");
                objects(o, a);
                o.verb("fight", Num::Pl);
            } else {
                obj_subj(o, a, "fight");
            }
            objects(o, b);
        }
        Effect::Shuffle(who) => {
            subj(o, who, "shuffle", cx);
            syn::shuffle_library(o);
        }
        Effect::Reveal { who, what } => {
            subj(o, who, "reveal", cx);
            objects(o, what);
        }
        Effect::LookAtTop { who, whose: w, n } => {
            subj(o, who, "look at", cx);
            top_of(o, n, w);
        }
        // "must be blocked this turn if able": the duration before "if able".
        Effect::Restrict {
            what,
            rule: Restriction::AttacksDespiteDefender,
            dur: Duration::ThisTurn,
        } => {
            objects(o, what);
            o.w("can attack this turn as though");
            syn::it(o);
            o.w("didn't have defender");
        }
        // "All creatures able to block target creature this turn do so"
        // ([all-able-block]).
        Effect::Restrict {
            what,
            rule: Restriction::MustBeBlockedByAll(by),
            dur: Duration::ThisTurn,
        } => {
            all_able_block(o, what, by);
            o.w("this turn do so");
        }
        Effect::Restrict {
            what,
            rule: Restriction::MustBeBlocked,
            dur: Duration::ThisTurn,
        } => {
            objects(o, what);
            syn::must_be_blocked_this_turn(o);
        }
        // "can't be blocked this turn except by creatures with haste"
        // ([blocked-this-turn-except]).
        Effect::Restrict {
            what,
            rule: Restriction::CantBeBlockedExceptBy(f),
            dur: Duration::ThisTurn,
        } => {
            objects(o, what);
            o.w("can't be blocked this turn except by");
            filter(o, f, Num::Pl);
        }
        // "Its activated abilities can't be activated this turn"
        // ([possessive-activated-abilities]).
        Effect::Restrict {
            what,
            rule:
                rule @ (Restriction::NoActivatedAbilities | Restriction::NoNonManaActivatedAbilities),
            dur: d,
        } => {
            pronoun_or(
                o,
                what,
                |o| {
                    syn::its(o);
                    o.w("activated abilities");
                },
                |o| {
                    objects(o, what);
                    o.tok(Tok::Possessive);
                    o.w("activated abilities");
                },
            );
            o.w("can't be activated");
            if *rule == Restriction::NoNonManaActivatedAbilities {
                o.w("unless they're mana abilities");
            }
            dur(o, d);
        }
        Effect::Restrict { what, rule, dur: d } => {
            objects(o, what);
            restriction(o, rule, obj_num(what));
            dur(o, d);
        }
        Effect::GainControl { what, dur: d } => {
            o.w("gain control of");
            objects(o, what);
            dur(o, d);
        }
        Effect::Transform(x) => {
            syn::transform(o);
            objects(o, x);
        }
        Effect::Regenerate(x) => {
            o.w("regenerate");
            objects(o, x);
        }
        Effect::Attach { what, to } => {
            o.w("attach");
            objects(o, what);
            o.w("to");
            match to {
                Recipient::Objects(t) => objects(o, t),
                r => recipient(o, r),
            }
        }
        Effect::Copy {
            what,
            may_choose_new_targets,
            except,
        } => {
            o.w("copy");
            objects(o, what);
            exceptions(o, except);
            // "you may copy this spell and may choose a new target for the
            // copy"; otherwise the choice is its own sentence, said after
            // the clause that holds the copy (`new_targets_sentence`).
            // "you may copy it. You may choose new targets for the copy.":
            // the same choice, in a sentence of its own.
            if *may_choose_new_targets && cx.modal {
                let and = out(|o| {
                    o.w("and may choose");
                    syn::new_targets(o);
                    o.w("for");
                    syn::that(o);
                    o.w("copy");
                });
                let sentence = out(|o| new_targets_sentence(o, false));
                syn::may_copy_new_targets(o, and, sentence);
            }
        }
        Effect::ExtraTurn {
            who,
            n,
            after: TurnRef::ThisOne,
        } => {
            subj(o, who, "take", cx);
            amount_a(o, n);
            o.w("extra");
            o.noun("turn", amount_num(n));
            o.w("after this one");
        }
        Effect::RevealTop { who, whose: w, n } => {
            subj(o, who, "reveal", cx);
            top_of(o, n, w);
        }
        // A bare copy is the implied player's: "Each opponent may create a
        // token that's a copy" (Tempt with Reflections) is theirs, never
        // "you" said again.
        Effect::CreateCopy { .. } if cx.implied.as_ref().is_some_and(|p| *p != Player::You) => {
            o.w("create");
            create_copy(o, e);
        }
        Effect::CreateCopy { .. } => {
            subj(o, &Player::You, "create", cx);
            create_copy(o, e);
        }
        Effect::TurnFaceUp(x) => {
            o.w("turn");
            objects(o, x);
            o.w("face up");
        }
        Effect::SwitchPt { what, dur: d } => {
            o.w("switch");
            if !matches!(obj_num(what), Num::Pl) {
                possessive_of(o, what);
                o.w("power and toughness");
            } else {
                o.w("the power and toughness of");
                objects(o, what);
            }
            dur(o, d);
        }
        Effect::ChooseNewTargets(x) => {
            o.w("choose");
            syn::new_targets(o);
            o.w("for");
            objects(o, x);
        }
        Effect::ClassLevel(n) => {
            o.w("level");
            syn::number(o, *n);
        }
        Effect::May {
            who: Player::You,
            then,
        } if matches!(then.as_slice(), [Effect::RepeatProcess]) => {
            o.w("you may repeat this process any number of times")
        }
        // "If damage is prevented this way, you may have ~ deal that much
        // damage to target creature" (Channel Harm): an option in a
        // shield's rest, said as printed ([shield-rest]).
        Effect::May { who, then }
            if matches!(
                then.as_slice(),
                [Effect::Damage {
                    n: Amount::DamagePrevented,
                    ..
                }]
            ) =>
        {
            let [Effect::Damage { source, to, .. }] = then.as_slice() else {
                unreachable!()
            };
            let that_much = Effect::May {
                who: who.clone(),
                then: vec![Effect::Damage {
                    source: source.clone(),
                    n: Amount::ThatMany,
                    to: to.clone(),
                    unpreventable: false,
                    excess_to: None,
                }],
            };
            o.w("if damage is prevented this way,");
            effect(o, &that_much, cx);
        }
        // "The next creature spell you cast this turn can be cast as though
        // it had flash" ([next-spell-flash]).
        Effect::May {
            who: Player::You,
            then,
        } if matches!(
            then.as_slice(),
            [Effect::CastAsThoughFlash { what, dur: Duration::Permanent }] if what.quant == Quant::Next
        ) =>
        {
            let [Effect::CastAsThoughFlash { what, .. }] = then.as_slice() else {
                unreachable!()
            };
            let may = out(|o| {
                o.w("you may cast");
                objects(o, what);
                o.w("as though it had flash");
            });
            let can_be = out(|o| {
                objects(o, what);
                o.w("can be cast as though it had flash");
            });
            syn::can_be_cast(o, may, can_be);
        }
        // [next-spell-flash]'s free-cast sibling (World War Hulk).
        Effect::May {
            who: Player::You,
            then,
        } if matches!(
            then.as_slice(),
            [Effect::Cast { verb: CastVerb::Cast, what, payment: Payment::Free, dur: Duration::Permanent }]
                if what.quant == Quant::Next
        ) =>
        {
            let [Effect::Cast { what, .. }] = then.as_slice() else {
                unreachable!()
            };
            let may = out(|o| {
                o.w("you may cast");
                objects(o, what);
                o.w("without paying its mana cost");
            });
            let can_be = out(|o| {
                objects(o, what);
                o.w("can be cast without paying its mana cost");
            });
            syn::can_be_cast(o, may, can_be);
        }
        Effect::May { who, then } => {
            let inner = Cx {
                implied: Some(match who {
                    Player::Target | Player::TargetOpponent => Player::That,
                    w => w.clone(),
                }),
                continues: None,
                modal: true,
                chosen_to_move: false,
                spelled: cx.spelled,
                apart: cx.apart,
            };
            // "Until end of turn, you may play that card": the permission's
            // duration said first. "… If that spell would be put into your
            // graveyard, exile it instead" (Sins of the Past): what the
            // option holds after the cast, in sentences of its own.
            if let [Effect::Cast { dur: d, .. }, rest @ ..] = &then[..] {
                // Elder Brain's "play lands and cast spells" is two casts.
                if !matches!(d, Duration::Permanent | Duration::ThisTurn)
                    && !rest.iter().any(|e| matches!(e, Effect::Cast { .. }))
                {
                    let mut bare = then[0].clone();
                    if let Effect::Cast { dur, .. } = &mut bare {
                        *dur = Duration::Permanent;
                    }
                    let after = |o: &mut Out| {
                        if !rest.is_empty() {
                            o.w(".");
                            clauses(o, rest, cx);
                        }
                    };
                    let trail = out(|o| {
                        may_subject(o, who, cx);
                        clauses(o, &then[..1], &inner);
                        after(o);
                    });
                    let lead = out(|o| {
                        dur(o, d);
                        o.w(",");
                        player(o, who);
                        o.w("may");
                        clauses(o, &[bare], &inner);
                        after(o);
                    });
                    syn::position(o, trail, lead);
                    return;
                }
            }
            may_subject(o, who, cx);
            // "You may put a creature card … onto the battlefield. That
            // creature gains haste.": the steps after the option, said in
            // its sentence or in sentences of their own.
            let forms = (1..=then.len())
                .map(|k| {
                    out(|o| {
                        clauses(o, &then[..k], &inner);
                        if k < then.len() {
                            o.w(".");
                            clauses(o, &then[k..], cx);
                        }
                    })
                })
                .collect();
            syn::option_steps(o, forms);
        }
        Effect::IfYouDont(v) => {
            o.w("if");
            did_option(o, cx, "don't");
            o.w(",");
            clauses(o, v, cx);
        }
        Effect::Pay { who, cost: c } => {
            subj(o, who, "pay", cx);
            match &c[..] {
                [Cost::PayLife(n)] => life(o, n),
                [Cost::AmountOfMana(n)] => {
                    amount(o, n);
                    o.w("mana");
                }
                [Cost::PayEnergy(n)] => {
                    amount(o, n);
                    o.tok(Tok::Sym("E".into()));
                }
                [Cost::Mana(m), Cost::PayLife(n)] => {
                    mana(o, m);
                    o.w("and");
                    life(o, n);
                }
                [Cost::Repeatedly { cost, max }] => {
                    costs(o, cost);
                    times_paid(o, *max);
                }
                c => costs(o, c),
            }
        }
        // "Whenever you attack this turn, …", "When that creature dies this
        // turn, …", "If that creature would die this turn, …": a delayed
        // trigger or replacement that lasts the turn says so after its event.
        // "At the beginning of each combat this turn, …" (Full Throttle)
        // ([each-step-this-turn]).
        Effect::During {
            dur: td @ Duration::ThisTurn,
            then,
        } if matches!(&then[..], [Effect::Delayed { .. }]) => {
            if let [Effect::Delayed { step: s, then }] = &then[..] {
                at_step(o, s, false);
                dur(o, td);
                o.w(",");
                clauses(o, then, cx);
            }
        }
        // [redirect-this-turn]: "All damage that would be dealt to target
        // creature this turn is dealt to you instead" (Sivvi's Valor), and
        // with a leading duration, "Until end of turn, all damage that would
        // be dealt to you and creatures you control is dealt to the chosen
        // creature instead" (Heroic Sacrifice).
        Effect::During { dur: td, then }
            if matches!(
                &then[..],
                [Effect::Replacement { event, instead }]
                    if matches!(**event, Event::DealsDamageTo { .. } | Event::DealsCombatDamageTo { .. })
                        && matches!(&instead[..], [Effect::RedirectDamage(_)])
            ) =>
        {
            if let [Effect::Replacement { event, instead }] = &then[..] {
                let (what, combat, from) = match &**event {
                    Event::DealsDamageTo { what, to } => (what, false, out(|o| recipients(o, to))),
                    Event::DealsCombatDamageTo { what, to } => {
                        (what, true, out(|o| recipients(o, std::slice::from_ref(to))))
                    }
                    _ => unreachable!(),
                };
                let [Effect::RedirectDamage(new)] = &instead[..] else {
                    unreachable!()
                };
                let leads = *td != Duration::ThisTurn;
                if leads {
                    dur(o, td);
                    o.w(",");
                }
                o.w("all");
                if combat {
                    o.w("combat");
                }
                o.w("damage that would be dealt");
                let to = out(|o| {
                    o.w("to");
                    o.add(from);
                });
                let d = if leads {
                    Out::default()
                } else {
                    out(|o| dur(o, td))
                };
                let by = (*what != a_source()).then(|| {
                    out(|o| {
                        o.w("by");
                        objects(o, what);
                    })
                });
                syn::duration_around_by(o, d, to, by);
                o.w("is dealt to");
                recipients(o, new);
                o.w("instead");
            }
        }
        Effect::During {
            dur: td @ (Duration::ThisTurn | Duration::ThisCombat),
            then,
        } if matches!(
            &then[..],
            [Effect::DelayedWhen { .. }
                | Effect::DelayedWhenever { .. }
                | Effect::Replacement { .. }]
        ) =>
        {
            match &then[0] {
                d @ (Effect::DelayedWhen { event: ev, then }
                | Effect::DelayedWhenever { event: ev, then }) => {
                    let when = if matches!(d, Effect::DelayedWhen { .. }) {
                        "when"
                    } else {
                        "whenever"
                    };
                    match ev {
                        Event::InterveningIf { event: e, cond } => {
                            o.w(when);
                            event(o, e);
                            dur(o, td);
                            o.w(", if");
                            condition(o, cond);
                            o.w(",");
                        }
                        // "This turn, when target creature you control
                        // attacks and isn't blocked, …" (Delif's Cube): the
                        // duration said first.
                        _ => {
                            let after = out(|o| {
                                o.w(when);
                                event(o, ev);
                                dur(o, td);
                                o.w(",");
                            });
                            let before = out(|o| {
                                dur(o, td);
                                o.w(",");
                                o.w(when);
                                event(o, ev);
                                o.w(",");
                            });
                            syn::position(o, after, before);
                        }
                    }
                    clauses(o, then, cx);
                }
                Effect::Replacement { event: ev, instead } => {
                    let w = out(|o| {
                        would(o, ev);
                        dur(o, td);
                    });
                    replacement(o, w, instead, cx);
                }
                _ => {}
            }
        }
        Effect::During { dur: d, then } => {
            dur(o, d);
            o.w(",");
            clauses(o, then, cx);
        }
        Effect::ExileUntil { what, until } => {
            o.w("exile");
            objects(o, what);
            o.w("until");
            event(o, until);
        }
        Effect::ExileUntilLeaves { what, until } => {
            o.w("exile");
            objects(o, what);
            o.w("until");
            obj_subj(o, until, "leave");
            o.w("the battlefield");
        }
        Effect::Prevent {
            combat_only,
            n,
            to,
            by,
            dur: d,
            then,
        } => {
            prevent(o, *combat_only, n, to.as_deref(), by.as_ref(), d);
            // The shield's additional effect, done each time it prevents
            // damage (CR 615.5), is said in the sentences after it.
            if !then.is_empty() {
                o.tok(Tok::Period);
                clauses(o, then, cx);
            }
        }
        Effect::Becomes {
            what,
            pt,
            types,
            gains,
            keeps: k,
            dur: d,
        } => {
            let becomes = out(|o| {
                // "you may have it become …": after "may", an object's verb
                // is said with "have".
                if cx.modal {
                    let have = out(|o| {
                        o.w("have");
                        objects(o, what);
                        o.verb("become", Num::Pl);
                    });
                    let plain = out(|o| obj_subj(o, what, "become"));
                    syn::have_or_not(o, have, plain);
                } else {
                    obj_subj(o, what, "become");
                }
                becomes_rest(o, obj_num(what), pt, types, gains, k, d);
            });
            match pt {
                // "creatures you control have base power and toughness X/X".
                // "… has base power and toughness 10/10 and gains trample"
                // (Flayer of Loyalties).
                Some(pt) if types.is_empty() && *k == Keeps::implied_by(&[]) => {
                    let base_with = |twice: bool| {
                        out(|o| {
                            obj_subj(o, what, "have");
                            o.w("base power and toughness");
                            o.tok(Tok::Pt(*pt));
                            if !gains.is_empty() {
                                if twice {
                                    dur(o, d);
                                }
                                o.w("and");
                                o.verb("gain", obj_num(what));
                                keyword_list(o, gains);
                            }
                            dur(o, d);
                        })
                    };
                    let base = base_with(false);
                    if gains.is_empty() || *d == Duration::Permanent {
                        syn::base_pt(o, becomes, base);
                    } else {
                        let twice = base_with(true);
                        syn::base_pt(
                            o,
                            becomes,
                            out(|o| syn::twice_said_duration(o, base, twice)),
                        );
                    }
                }
                // "He gains hexproof and becomes colorless until end of
                // turn" (Miles Morales): the keywords said first
                // ([gains-and-becomes]).
                None if !gains.is_empty()
                    && !cx.modal
                    && types.iter().all(|a| matches!(a, Adj::Color(_))) =>
                {
                    let first = out(|o| {
                        obj_subj(o, what, "gain");
                        keyword_list(o, gains);
                        o.w("and");
                        o.verb("become", obj_num(what));
                        becomes_rest(o, obj_num(what), pt, types, &[], k, d);
                    });
                    syn::gains_and_becomes(o, becomes, first);
                }
                _ => o.add(becomes),
            }
        }
        Effect::BecomesCopy {
            what,
            of,
            dur: d,
            except,
        } => {
            // "you may have it become a copy of …".
            if cx.modal {
                o.w("have");
                objects(o, what);
                o.verb("become", Num::Pl);
            } else {
                obj_subj(o, what, "become");
            }
            o.w("a copy of");
            objects(o, of);
            dur(o, d);
            exceptions(o, except);
        }
        Effect::ItBecomes(DayNight::Day) => o.w("it becomes day"),
        Effect::ItBecomes(DayNight::Night) => o.w("it becomes night"),
        Effect::Designation { who, what } => match what {
            PlayerDesignation::Monarch => {
                subj(o, who, "become", cx);
                o.w("the monarch");
            }
            PlayerDesignation::Initiative => {
                subj(o, who, "take", cx);
                o.w("the initiative");
            }
            PlayerDesignation::RingTempts => {
                o.w("the ring tempts");
                player(o, who);
            }
        },
        Effect::Delayed { step: s, then } => {
            let before = out(|o| {
                at_step(o, s, false);
                o.w(",");
                clauses(o, then, cx);
            });
            if then.len() == 1 {
                let after = out(|o| {
                    clauses(o, then, cx);
                    at_step(o, s, false);
                });
                syn::position(o, before, after);
            } else {
                // "return it … at the beginning of the next end step. That
                // creature is a black Zombie …" (Grave Betrayal): the step
                // said after the first clause, the rest its own sentences.
                // "… sacrifices it at end of combat. If the player does":
                // the rest continues the first clause's player.
                let rest_cx = Cx {
                    continues: subject_of(&then[0]).or_else(|| cx.continues.clone()),
                    ..cx.clone()
                };
                let after = out(|o| {
                    clauses(o, &then[..1], cx);
                    at_step(o, s, false);
                    o.tok(Tok::Period);
                    clauses(o, &then[1..], &rest_cx);
                });
                let joined = out(|o| {
                    clauses(o, &then[..1], cx);
                    at_step(o, s, false);
                    o.w(", then");
                    clauses(o, &then[1..], &rest_cx);
                });
                syn::position_then(o, before, after, joined);
            }
        }
        Effect::EntersTapped(x) => {
            obj_subj(o, x, "enter");
            o.w("tapped");
        }
        Effect::Choose(c) => {
            o.w("choose");
            choice(o, c);
        }
        Effect::GetEnergy(Amount::N(n)) => {
            subj(o, &Player::You, "get", cx);
            syn::energy(o, *n);
        }
        Effect::Vote(_) => performed(o, e, Num::Pl),
        Effect::Simultaneously(then) => simultaneously(o, then, cx),
        Effect::StartingWith { first, then } => {
            o.w("starting with");
            player(o, first);
            o.w(",");
            clauses(o, then, cx);
        }
        Effect::AnyTime {
            who,
            window,
            cost,
            then,
            dur: d,
        } => {
            dur(o, d);
            o.w(",");
            let when = out(|o| {
                o.w("any time you could");
                o.w(match window {
                    AnyTimeWindow::ManaAbility => "activate a mana ability",
                    AnyTimeWindow::Instant => "cast an instant",
                });
            });
            let pay = out(|o| {
                player(o, who);
                o.w("may");
                costs_said(o, cost);
            });
            let lead = out(|o| {
                o.add(when.clone());
                o.w(",");
                o.add(pay.clone());
            });
            let trail = out(|o| {
                o.add(pay);
                o.add(when);
            });
            syn::position(o, lead, trail);
            o.w(". if you do,");
            clauses(o, then, &Cx::default());
        }
        // Named rewrite [x-turned-face-up]: "When this creature is turned
        // face up, all creatures get -X/-X" says the X of the cost paid to
        // turn it face up without saying "where X is".
        Effect::Where {
            then,
            x: Amount::XTurnedFaceUp,
        } => {
            let said = out(|o| {
                clauses(o, then, cx);
                o.w(", where X is");
                measure(o, &Amount::XTurnedFaceUp);
            });
            let bare = out(|o| clauses(o, then, cx));
            syn::x_turned_face_up(o, said, bare);
        }
        Effect::Where { then, x } => {
            // A binder X chooses by is bound inside the `Where`
            // ([where-x-binds]), so its list is where the definition falls.
            let (wrap, items): (Option<&Vec<Objects>>, &[Effect]) = match &then[..] {
                [Effect::With { bind, then: inner }] => (Some(bind), inner),
                _ => (None, then),
            };
            let part = |es: &[Effect]| -> Vec<Effect> {
                match wrap {
                    Some(bind) => vec![Effect::With {
                        bind: bind.clone(),
                        then: es.to_vec(),
                    }],
                    None => es.to_vec(),
                }
            };
            let mut forms: Vec<Out> = (1..=items.len())
                .map(|k| {
                    out(|o| {
                        clauses(o, &part(&items[..k]), cx);
                        o.w(", where X is");
                        measure(o, x);
                        if k < items.len() {
                            syn::joiner(o, false);
                            clauses(o, &part(&items[k..]), cx);
                        }
                    })
                })
                .collect();
            // "Prevent the next X damage …, where X is your devotion to
            // white. If damage is prevented this way, …" (Acolyte's
            // Reward): X defined in the shield's own sentence, before its
            // rest ([shield-rest]).
            if let [Effect::Prevent { then: rest, .. }] = &then[..] {
                if !rest.is_empty() {
                    let mut head = then[0].clone();
                    if let Effect::Prevent { then, .. } = &mut head {
                        then.clear();
                    }
                    forms.push(out(|o| {
                        clauses(o, &[head], cx);
                        o.w(", where X is");
                        measure(o, x);
                        o.tok(Tok::Period);
                        clauses(o, rest, cx);
                    }));
                }
            }
            // "… until end of turn, where X is …. It's still a land."
            // (Destiny Spinner): the kept types' sentence after X's
            // definition ([still-a-land]).
            if let [Effect::Becomes {
                types,
                keeps: Keeps::Listed(v),
                ..
            }] = &then[..]
            {
                let mut head = then[0].clone();
                if let Effect::Becomes { keeps, .. } = &mut head {
                    *keeps = Keeps::implied_by(types);
                }
                forms.push(out(|o| {
                    clauses(o, &[head], cx);
                    o.w(", where X is");
                    measure(o, x);
                    o.w(". it's still a");
                    for a in v {
                        adj(o, a, None);
                    }
                }));
            }
            syn::where_x_after(o, forms);
        }
        Effect::IfYouDo(v) => {
            o.w("if");
            did_option(o, cx, "do");
            o.w(",");
            clauses(o, v, cx);
        }
        Effect::DoubleX(_) => o.w("double the value of X"),
        Effect::BecomesPrepared(what) => {
            obj_subj(o, what, "become");
            o.w("prepared");
        }
        Effect::BecomesUnprepared(what) => {
            obj_subj(o, what, "become");
            o.w("unprepared");
        }
        Effect::BecomesPlotted(what) => {
            obj_subj(o, what, "become");
            o.w("plotted");
        }
        Effect::BecomesSaddled(what) => {
            obj_subj(o, what, "become");
            o.w("saddled until end of turn");
        }
        Effect::OnSpend { of, on, then } => {
            match of {
                SpentOf::Any => o.w("if any of that mana is spent on"),
                SpentOf::All => syn::spend_all(o),
            }
            objects(o, on);
            o.w(",");
            clauses(o, then, cx);
        }
        // [until-no-one]: "If a card is put onto the battlefield this way,
        // repeat this process", printed "Repeat this process until no one
        // puts a card onto the battlefield" (Hypergenesis).
        Effect::If {
            cond:
                c @ Condition::DoneThisWay {
                    what,
                    how: Marked::PutOntoBattlefield,
                },
            then,
            ..
        } if matches!(then.as_slice(), [Effect::RepeatProcess]) => {
            let spelled = out(|o| {
                o.w("if");
                condition(o, c);
                o.w(",");
                o.w("repeat this process");
            });
            let printed = out(|o| {
                o.w("repeat this process until no one puts");
                objects(o, what);
                o.w("onto the battlefield");
            });
            syn::until_no_one(o, spelled, printed);
        }
        Effect::If { cond, then, .. } => {
            let before = out(|o| {
                o.w("if");
                condition(o, cond);
                o.w(",");
                // "If this spell was cast from a graveyard, also put …"
                // (Moment of Glory) ([also-imperative]).
                syn::also(o);
                clauses(o, then, cx);
            });
            if then.len() == 1 {
                let after = out(|o| {
                    clauses(o, then, cx);
                    o.w("if");
                    condition(o, cond);
                });
                let if_forms = match &then[..] {
                    // "you may exile target creature if it attacked or
                    // blocked this turn. Return that card …" (Vizier of
                    // Deferment): the "if" after the may's first clause.
                    [Effect::May { who, then: inner }] if inner.len() > 1 => {
                        let first = Effect::May {
                            who: who.clone(),
                            then: inner[..1].to_vec(),
                        };
                        let inside = out(|o| {
                            effect(o, &first, cx);
                            o.w("if");
                            condition(o, cond);
                            o.tok(Tok::Period);
                            clauses(o, &inner[1..], cx);
                        });
                        out(|o| syn::position_then(o, before, after, inside))
                    }
                    _ => out(|o| syn::position(o, before, after)),
                };
                match cond {
                    // "put that card into your hand unless it has the same
                    // name as another card exiled this way".
                    Condition::Not(c) => {
                        let unless = out(|o| {
                            clauses(o, then, cx);
                            o.w("unless");
                            condition(o, c);
                        });
                        syn::unless(o, if_forms, unless);
                    }
                    _ => o.add(if_forms),
                }
            } else {
                // "exile it if it's an instant or sorcery card. You may cast
                // that card …": the sentences after the first are the
                // branch's too (SEMANTICS [branch-owns-new-object]), and the
                // "if" goes after the first as it may after a lone clause.
                let after = out(|o| {
                    clauses(o, &then[..1], cx);
                    o.w("if");
                    condition(o, cond);
                    syn::joiner(o, false);
                    clauses(o, &then[1..], cx);
                });
                syn::position(o, before, after);
            }
        }
        // The rules are said as an "if" after the permission.
        Effect::PermissionRules {
            permission,
            spell,
            rules,
        } => {
            effect(o, permission, cx);
            syn::joiner(o, false);
            let cond = Condition::ThisWay(Box::new(Event::Casts {
                who: Player::You,
                what: spell.clone(),
            }));
            let iff = out(|o| {
                effect(
                    o,
                    &Effect::If {
                        order: ClauseOrder::Leading,
                        cond,
                        then: rules.clone(),
                    },
                    cx,
                )
            });
            match &rules[..] {
                [Effect::SpendAsAnyType { uses, .. }]
                    if matches!(&uses[..], [SpendUse::Cast(_)]) =>
                {
                    let passive = out(|o| {
                        o.w("mana of any type can be spent to cast");
                        objects(o, spell);
                        o.w("this way");
                    });
                    syn::spent_this_way(o, iff, passive);
                }
                _ => o.add(iff),
            }
        }
        Effect::Unless {
            effect: inner,
            who,
            cost: c,
        } => {
            effect(o, inner, cx);
            o.w("unless");
            match who {
                Player::APlayer => o.w("any player"),
                w => player(o, w),
            }
            unless_costs(o, c, player_num(who));
        }
        // "when each opponent casts their first spell of the game, …": one
        // delayed trigger per opponent, "each" said inside its event.
        Effect::ForEach { each, then, .. }
            if each.filter.kind == Some(Noun::Opponent)
                && matches!(
                    &then[..],
                    [Effect::DelayedWhen {
                        event: Event::Casts {
                            who: Player::That,
                            ..
                        },
                        ..
                    }]
                ) =>
        {
            let [Effect::DelayedWhen {
                event: Event::Casts { what, .. },
                then: body,
            }] = &then[..]
            else {
                return;
            };
            let per = out(|o| {
                o.w("for each");
                each_objects(o, each);
                o.w(",");
                clauses(o, then, cx);
            });
            let inside = out(|o| {
                o.w("when");
                event(
                    o,
                    &Event::Casts {
                        who: Player::EachOpponent,
                        what: what.clone(),
                    },
                );
                o.w(",");
                clauses(o, body, cx);
            });
            syn::each_in_trigger(o, per, inside);
        }
        Effect::ForEach { each, then, .. } => {
            let before = out(|o| {
                o.w("for each");
                each_objects(o, each);
                o.w(",");
                clauses(o, then, cx);
            });
            let normal = if then.len() == 1 {
                let after = out(|o| {
                    clauses(o, then, cx);
                    o.w("for each");
                    each_objects(o, each);
                });
                out(|o| syn::position(o, before, after))
            } else {
                before
            };
            // [owner-of-each]: "the owner of each card exiled with this
            // Saga puts that card …" (Trial of a Time Lord) is "for each
            // card exiled with this Saga, its owner puts that card …". The
            // other forms stay: Elvish Guidance's trailing "its controller
            // adds … for each Elf" is the enchanted land's controller.
            let loop_object = |x: &Objects| is_bare_antecedent(x);
            let who = then.first().and_then(subject_of);
            let whose = match &who {
                Some(Player::OwnerOf(x)) if loop_object(x) => Some("owner"),
                Some(Player::ControllerOf(x)) if loop_object(x) => Some("controller"),
                _ => None,
            };
            match whose {
                Some(whose) => {
                    let said = out(|o| {
                        o.w("the");
                        o.w(whose);
                        o.w("of each");
                        each_objects(o, each);
                        let cx = Cx {
                            continues: who.clone(),
                            ..cx.clone()
                        };
                        clauses(o, then, &cx);
                    });
                    syn::owner_of_each(o, normal, said);
                }
                None => o.add(normal),
            }
        }
        Effect::ForEachColor { among, then } => {
            let colors = |o: &mut Out| {
                o.w("for each color among");
                if let Palette::ColorsOf(x) = among {
                    objects(o, x);
                }
            };
            let before = out(|o| {
                colors(o);
                o.w(",");
                clauses(o, then, cx);
            });
            // "draw a card for each color among permanents you control".
            if then.len() == 1 {
                let after = out(|o| {
                    clauses(o, then, cx);
                    colors(o);
                });
                syn::position(o, before, after);
            } else {
                o.add(before);
            }
        }
        // Each mode is sentences of its own: "you may choose two. • Target
        // player draws a card" (Shadrix) inherits nothing from the "may".
        Effect::Modal { choose, modes } => modal(o, choose, modes, &Cx::default()),
        Effect::GrantAbility {
            what,
            ability,
            dur: d,
        } => {
            obj_subj(o, what, "gain");
            quoted(o, ability);
            dur(o, d);
        }
        Effect::LoseAbility {
            what,
            ability,
            dur: d,
        } => {
            obj_subj(o, what, "lose");
            quoted(o, ability);
            dur(o, d);
        }
        Effect::LoseThisAbility { what, dur: d } => {
            obj_subj(o, what, "lose");
            o.w("this ability");
            dur(o, d);
        }
        Effect::ShuffleInto { who, what } => {
            subj(o, who, "shuffle", cx);
            if let ([Post::In(z)], Quant::SelfRef) = (&what.filter.posts[..], &what.quant) {
                let mut bare = what.clone();
                bare.filter.posts.clear();
                objects(o, &bare);
                o.w("into");
                syn::owners_library(o);
                o.w("from");
                zone(o, z);
            } else {
                // [owner-shuffles-it]: "that creature's owner shuffles it".
                match who {
                    Player::OwnerOf(x) if **x == *what => {
                        let spelled = out(|o| objects(o, what));
                        syn::owner_shuffles_it(o, spelled);
                    }
                    _ => objects(o, what),
                }
                o.w("into");
                syn::owners_library(o);
            }
        }
        Effect::Performed { by, effect: inner } => {
            let n = player_num(by);
            let said = out(|o| player(o, by));
            let rest = |n: Num| out(|o| performed(o, inner, n));
            // "you may have that player gain control of equipped creature":
            // after "may", another player's verb is said with "have".
            if cx.modal && cx.implied.as_ref() != Some(by) {
                o.w("have");
                o.add(said);
                o.add(rest(Num::Pl));
            } else if cx.implied.as_ref() == Some(by) || continues_player(cx, by) {
                // "each other player may search … and put that card …"
                // (Hired Giant): after "may" the verb is bare.
                let n = if cx.modal {
                    Num::Pl
                } else if matches!(by, Player::NTarget { up_to: false, .. }) {
                    // [choose-target-players-each]: "each of them … puts".
                    Num::Any
                } else {
                    n
                };
                syn::subject(o, said, rest(n), rest(n));
            } else {
                o.add(said);
                o.add(rest(n));
            }
        }
        Effect::ExileZone(z) => {
            o.w("exile");
            zone(o, z);
        }
        Effect::Cast {
            verb,
            what,
            payment,
            dur: d,
        } => {
            o.w(match verb {
                CastVerb::Play => "play",
                CastVerb::Cast | CastVerb::CastAsAdventure => "cast",
            });
            // "cast it from your graveyard": the reference, then the zone
            // ([cast-it-from]).
            match &what.filter.posts[..] {
                [Post::CastFrom(z)]
                    if matches!(
                        what.quant,
                        Quant::Bound(_) | Quant::LinkedBound { .. } | Quant::Unresolved(_)
                    ) =>
                {
                    let bare = Objects {
                        quant: what.quant.clone(),
                        filter: Filter {
                            posts: Vec::new(),
                            ..what.filter.clone()
                        },
                    };
                    objects(o, &bare);
                    from_zone(o, z);
                }
                _ => objects(o, what),
            }
            if *verb == CastVerb::CastAsAdventure {
                o.w("as an adventure");
            }
            // "play it this turn without paying its mana cost": either
            // order.
            let free = out(|o| {
                if *payment == Payment::Free {
                    o.w("without paying");
                    syn::its(o);
                    o.w("mana");
                    o.noun("cost", Num::Any);
                }
            });
            let how_long = out(|o| dur(o, d));
            let free_first = out(|o| {
                o.add(free.clone());
                o.add(how_long.clone());
            });
            let dur_first = out(|o| {
                o.add(how_long);
                o.add(free);
            });
            syn::position(o, free_first, dur_first);
        }
        Effect::CastPaying {
            what,
            cost: c,
            rather,
        } => {
            o.w("cast");
            objects(o, what);
            by_paying(o, c, *rather);
        }
        Effect::PlayerGains {
            who,
            keywords,
            dur: d,
        } => {
            player(o, who);
            o.verb("gain", player_num(who));
            keyword_list(o, keywords);
            dur(o, d);
        }
        Effect::PlayerRestrict { who, rule, dur: d } => {
            let body = out(|o| {
                if *rule == PlayerRule::LifeTotalCantChange {
                    whose(o, who);
                    o.w("life total can't change");
                } else {
                    player(o, who);
                    o.w("can't");
                    player_rule(o, rule);
                }
            });
            let after = out(|o| {
                o.add(body.clone());
                dur(o, d);
            });
            if *d == Duration::Permanent {
                o.add(after);
            } else {
                // "Until your next turn, target player can't cast …".
                let lead = out(|o| {
                    dur(o, d);
                    o.w(",");
                    o.add(body);
                });
                syn::position(o, after, lead);
            }
        }
        Effect::PhaseOut(x) => obj_subj(o, x, "phase out"),
        Effect::Instead { cond, then } => {
            let head = out(|o| {
                o.w("if");
                condition(o, cond);
                o.w(",");
            });
            let lead = out(|o| {
                o.add(head.clone());
                o.w("instead");
                clauses(o, then, cx);
            });
            let trail = out(|o| {
                o.add(head.clone());
                clauses(o, then, cx);
                o.w("instead");
            });
            let mut forms = vec![lead, trail];
            // "Add {B}{B}{B}{B}{B} instead if there are seven or more cards
            // in your graveyard."
            if then.len() == 1 {
                forms.push(out(|o| {
                    clauses(o, then, cx);
                    o.w("instead if");
                    condition(o, cond);
                }));
            }
            syn::instead(o, forms);
        }
        // "put it into your hand or graveyard" ([hand-or-graveyard]): the
        // verb, the object and the owner of both zones said once.
        Effect::Or(v)
            if matches!(&v[..], [Effect::Move { what: a, from: fa, to: Zone::Hand(p), order: None, .. },
                                 Effect::Move { what: b, from: fb, to: Zone::Graveyard(q), order: None, .. }]
                if a == b && fa == fb && p == q) =>
        {
            let [Effect::Move { what, from, to, .. }, _] = &v[..] else {
                unreachable!()
            };
            o.w("put");
            objects(o, what);
            if let Some(f) = from {
                o.w("from");
                zone(o, f);
            }
            o.w("into");
            zone(o, to);
            o.w("or graveyard");
        }
        // "This creature gets +1/-1 or -1/+1 until end of turn" ([pt-or-pt]).
        Effect::Or(v)
            if matches!(&v[..], [Effect::Modify { what: a, pt: Some(_), gains: ga, dur: da }, Effect::Modify { what: b, pt: Some(_), gains: gb, dur: db }]
                if a == b && da == db && ga.is_empty() && gb.is_empty()) =>
        {
            let [Effect::Modify {
                what,
                pt: Some(x),
                dur: d,
                ..
            }, Effect::Modify { pt: Some(y), .. }] = &v[..]
            else {
                unreachable!()
            };
            objects(o, what);
            o.verb("get", obj_num(what));
            o.tok(Tok::Pt(*x));
            o.w("or");
            o.tok(Tok::Pt(*y));
            dur(o, d);
        }
        Effect::Or(v) => {
            let creates: Option<Vec<(&Player, &Amount, &Token)>> = v
                .iter()
                .map(|e| match e {
                    Effect::Create { who, n, token } => Some((who, n, token)),
                    // Jinnie Fay's "create that many Cats or that many Dogs".
                    Effect::CreateThoseAs {
                        by: Actor::Player(who),
                        n,
                        token,
                    } => Some((who, n, token)),
                    _ => None,
                })
                .collect();
            let exiles: Option<Vec<&Objects>> = v
                .iter()
                .map(|e| match e {
                    Effect::Exile(what) => Some(what),
                    _ => None,
                })
                .collect();
            // "exile a nonland card from their hand or the chosen creature
            // until Cloak and Dagger leave the battlefield": the verb and
            // the duration said once.
            let untils: Option<Vec<(&Objects, &Objects)>> = v
                .iter()
                .map(|e| match e {
                    Effect::ExileUntilLeaves { what, until } => Some((what, until)),
                    _ => None,
                })
                .collect();
            if let Some(us) = untils.filter(|us| us.iter().all(|(_, u)| *u == us[0].1)) {
                o.w("exile");
                for (i, (x, _)) in us.iter().enumerate() {
                    if i > 0 {
                        o.w("or");
                    }
                    objects(o, x);
                }
                o.w("until");
                obj_subj(o, us[0].1, "leave");
                o.w("the battlefield");
                return;
            }
            match (creates, exiles) {
                // "exile ~ or up to one target creature": the verb said
                // once ([exile-self-or-target]).
                (None, Some(xs)) => {
                    o.w("exile");
                    for (i, x) in xs.iter().enumerate() {
                        if i > 0 {
                            o.w("or");
                        }
                        objects(o, x);
                    }
                }
                (Some(cs), _) => {
                    subj(o, cs[0].0, "create", cx);
                    for (i, (_, n, t)) in cs.iter().enumerate() {
                        if i > 0 {
                            o.w("or");
                        }
                        token(o, n, t);
                    }
                }
                (None, None) => {
                    for (i, e) in v.iter().enumerate() {
                        if i > 0 {
                            // "Tap all …, or untap all …" (Turnabout): the
                            // comma is punctuation.
                            syn::adj_comma(o);
                            o.w("or");
                        }
                        effect(o, e, cx);
                    }
                }
            }
        }
        Effect::CreateThose { by, n, those } => match by {
            Actor::Passive => {
                amount(o, n);
                o.w("of");
                objects(o, those);
                o.w("are created");
            }
            by => {
                actor_subj(o, by, "create", cx);
                amount(o, n);
                o.w("of");
                objects(o, those);
            }
        },
        Effect::CreateThoseAs { by, n, token: t } => match by {
            Actor::Passive => {
                token(o, n, t);
                o.w("are created");
            }
            by => {
                actor_subj(o, by, "create", cx);
                token(o, n, t);
            }
        },
        Effect::PutThose {
            by: Actor::Passive,
            n,
            those,
            on,
        } => {
            amount(o, n);
            o.w("of");
            objects(o, those);
            o.w("are put on");
            objects(o, on);
        }
        Effect::PutThose { by, n, those, on } => {
            actor_subj(o, by, "put", cx);
            amount(o, n);
            o.w("of");
            objects(o, those);
            o.w("on");
            objects(o, on);
        }
        Effect::DelayedWhen { event: ev, then } => {
            let before = out(|o| {
                o.w("when");
                event(o, ev);
                o.w(",");
                clauses(o, then, cx);
            });
            // "Exile those tokens when ~ leaves the battlefield"
            // ([trailing-when-leaves]).
            if then.len() == 1
                && matches!(
                    ev,
                    Event::Leaves {
                        from: Zone::Battlefield,
                        ..
                    }
                )
            {
                let after = out(|o| {
                    clauses(o, then, cx);
                    o.w("when");
                    event(o, ev);
                });
                syn::position(o, before, after);
            } else {
                o.add(before);
            }
        }
        Effect::DelayedNext {
            event: ev,
            dur: d,
            then,
        } => {
            o.w("when you next");
            match ev {
                Event::Casts { what, .. } => {
                    o.w("cast");
                    objects(o, what);
                }
                Event::Activates { what, .. } => {
                    o.w("activate");
                    objects(o, what);
                }
                Event::YouAttack => o.w("attack"),
                e => event(o, e),
            }
            dur(o, d);
            o.w(",");
            clauses(o, then, cx);
        }
        Effect::WhenYouDo(v) => {
            o.w("when you do,");
            clauses(o, v, cx);
        }
        Effect::AsYouUntap { whose, then } => {
            o.w("during");
            step(o, &Step::Untap(whose.clone()));
            o.w(", as you untap your permanents,");
            clauses(o, then, cx);
        }
        Effect::Process(v) => clauses(o, v, cx),
        Effect::WhenYouDoIf { cond, then } => {
            o.w("when you do, if");
            condition(o, cond);
            o.w(",");
            clauses(o, then, cx);
        }
        Effect::Labelled { label, then } => {
            o.w(label);
            o.tok(Tok::Dash);
            sentences_in_mode(o, then, cx);
        }
        Effect::ChangeTarget(x) => {
            o.w("change the target of");
            objects(o, x);
        }
        Effect::ChangeTargetTo { what, to } => {
            o.w("change the target of");
            objects(o, what);
            o.w("to");
            objects(o, to);
        }
        Effect::ChangeATargetTo { what, to } => {
            o.w("change a target of");
            objects(o, what);
            o.w("to");
            objects(o, to);
        }
        Effect::ExileFaceDown(x) => {
            o.w("exile");
            objects(o, x);
            o.w("face down");
        }
        Effect::LookAtHand { who, whose: w } => {
            subj(o, who, "look at", cx);
            whose(o, w);
            o.w("hand");
        }
        Effect::ExchangeLifeWithStat { who, what, stat } => {
            o.w("exchange");
            whose(o, who);
            o.w("life total with");
            possessive_of(o, what);
            o.w(stat_name(*stat));
        }
        Effect::ExchangeControl(v) => {
            o.w("exchange control of");
            for (i, x) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                objects(o, x);
            }
        }
        Effect::ExchangeLifeTotals { who, with } => {
            subj(o, who, "exchange", cx);
            o.w("life totals with");
            player(o, with);
        }
        Effect::LookAt { who, what, dur: d } => {
            subj(o, who, "look at", cx);
            objects(o, what);
            dur(o, d);
        }
        Effect::CastAsThoughFlash { what, dur: d } => {
            o.w("cast");
            objects(o, what);
            dur(o, d);
            o.w("as though they had flash");
        }
        Effect::LoseKeywords {
            what,
            keywords,
            dur: d,
        } => {
            if cx.modal {
                let have = out(|o| {
                    o.w("have");
                    objects(o, what);
                    o.verb("lose", Num::Pl);
                });
                let plain = out(|o| obj_subj(o, what, "lose"));
                syn::have_or_not(o, have, plain);
            } else {
                obj_subj(o, what, "lose");
            }
            keyword_list(o, keywords);
            dur(o, d);
        }
        Effect::LoseGame(who) => {
            subj(o, who, "lose", cx);
            o.w("the game");
        }
        Effect::LosesUnspentMana(who) => {
            subj(o, who, "lose", cx);
            o.w("all unspent mana");
        }
        // [unspent-mana-becomes].
        Effect::ManaBecomes(to) => {
            o.w("that mana becomes");
            match to {
                ManaType::Colorless => o.w("colorless"),
                ManaType::Color(c) => o.w(color_name(*c)),
                ManaType::ColorOfChoice => o.w("a color of your choice"),
            }
        }
        Effect::WinGame(who) => {
            subj(o, who, "win", cx);
            o.w("the game");
        }
        Effect::ExtraLandPlays { n, dur: d } => {
            o.w("play");
            amount_a(o, n);
            o.w("additional");
            o.noun("land", amount_num(n));
            dur(o, d);
        }
        Effect::Amass { of, n } => {
            o.w("amass");
            o.noun(of, Num::Pl);
            amount(o, n);
        }
        Effect::LifeTotalBecomes { who, n } => {
            let spelled = out(|o| {
                whose(o, who);
                o.w("life total becomes");
                if is_measure(n) {
                    syn::becomes_equal_to(o);
                    measure(o, n);
                } else {
                    amount(o, n);
                }
            });
            match n {
                Amount::Twice(t) if matches!(**t, Amount::LifeTotal(_)) => {
                    let double = out(|o| {
                        o.w("double");
                        whose(o, who);
                        o.w("life total");
                    });
                    syn::double_life_total(o, spelled, double);
                }
                _ => o.add(spelled),
            }
        }
        Effect::InsteadOf { then, of } => {
            effect(o, then, cx);
            // "instead of into that player's graveyard": the verb and its
            // object said once, for the same object.
            if let (
                Effect::Move { what: w1, .. },
                Effect::Move {
                    what: w2, to: z, ..
                },
            ) = (&**then, &**of)
            {
                if w1 == w2 && !matches!(z, Zone::AnywhereOtherThan(_)) {
                    let full = out(|o| {
                        o.w("instead of putting");
                        move_put_rest(o, of, false);
                    });
                    let elided = out(|o| {
                        o.w("instead of into");
                        zone(o, z);
                    });
                    syn::gapped(o, full, elided);
                    return;
                }
            }
            o.w("instead of putting");
            match &**of {
                Effect::Move {
                    what,
                    to: Zone::AnywhereOtherThan(_),
                    ..
                } => {
                    objects(o, what);
                    o.w("anywhere else");
                }
                m @ Effect::Move { .. } => move_put_rest(o, m, false),
                e => effect(o, e, cx),
            }
        }
        Effect::ActionOn { who, name, what } => {
            subj(o, who, name, cx);
            objects(o, what);
        }
        Effect::MoveCounters { counters, from, to } => {
            o.w("move");
            objects(o, counters);
            o.w("from");
            objects(o, from);
            o.w("onto");
            objects(o, to);
        }
        // "put its counters on target creature you control".
        Effect::PutThoseCounters {
            those:
                Objects {
                    quant: Quant::All,
                    filter:
                        Filter {
                            kind: Some(Noun::Counter(kind)),
                            posts,
                            ..
                        },
                },
            on,
        } if matches!(&posts[..], [Post::On(x)] if is_bare_antecedent(x) || is_bare_self(x)) => {
            o.w("put");
            if let [Post::On(x)] = &posts[..] {
                if is_bare_antecedent(x) {
                    syn::its_counters(o);
                } else {
                    syn::self_counters(o, out(|o| possessive_of(o, x)));
                }
            }
            if let Some(k) = kind {
                counter_kind(o, k);
            }
            o.w("counters on");
            objects(o, on);
        }
        Effect::PutThoseCounters { those, on } => {
            o.w("put");
            objects(o, those);
            o.w("on");
            objects(o, on);
        }
        Effect::ExileWithCounters { what, n, kind } => {
            o.w("exile");
            objects(o, what);
            o.w("with");
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
            o.w("on");
            syn::it(o);
        }
        Effect::Double { stats, of, dur: d } => {
            o.w("double");
            let stat = if stats.len() == 2 {
                "power and toughness"
            } else {
                stat_name(stats[0])
            };
            let of_form = out(|o| {
                o.w("the");
                o.w(stat);
                o.w("of");
                objects(o, of);
            });
            let s_form = out(|o| {
                possessive_of(o, of);
                o.w(stat);
            });
            syn::genitive(o, of_form, s_form);
            dur(o, d);
        }
        Effect::BaseBecomes {
            what,
            power,
            toughness,
            dur: d,
        } => {
            let both = toughness.is_some();
            let size = out(|o| match (power, toughness) {
                (Some(Amount::N(a)), Some(Amount::N(b))) => o.tok(Tok::Pt(Pt {
                    power: lex::PtPart::N(*a as i32),
                    toughness: lex::PtPart::N(*b as i32),
                    signed: false,
                })),
                (Some(Amount::PowerOf(x)), Some(Amount::PowerOf(_))) => {
                    o.w("equal to");
                    objects(o, x);
                    o.tok(Tok::Possessive);
                    o.w("power");
                }
                (Some(Amount::PowerOf(x)), Some(_)) => {
                    o.w("equal to");
                    let s_form = out(|o| {
                        objects(o, x);
                        o.tok(Tok::Possessive);
                        o.w("power and toughness");
                    });
                    let of_form = out(|o| {
                        o.w("the power and toughness of");
                        objects(o, x);
                    });
                    syn::genitive(o, of_form, s_form);
                }
                (Some(a), _) => {
                    o.w("equal to");
                    measure(o, a);
                }
                (None, _) => {}
            });
            let form = |have: bool| {
                out(|o| {
                    if have {
                        o.w("have");
                    }
                    // "the base power and toughness of other creatures you
                    // control": a group is said with "of".
                    if both
                        && !matches!(
                            what.quant,
                            Quant::SelfRef | Quant::Unresolved(Hint::Antecedent)
                        )
                    {
                        o.w("the base power and toughness of");
                        objects(o, what);
                    } else {
                        possessive_of(o, what);
                        o.w("base");
                        o.w(if both { "power and toughness" } else { "power" });
                    }
                    o.w(if have || both { "become" } else { "becomes" });
                    o.0.extend(size.0.iter().cloned());
                })
            };
            match (power, toughness) {
                // "target creature has base power 0" ([has-base-power]).
                (Some(Amount::N(n)), None) if !cx.modal => {
                    let has = out(|o| {
                        obj_subj(o, what, "have");
                        o.w("base power");
                        syn::number(o, *n);
                    });
                    syn::has_base_power(o, form(false), has);
                }
                _ => syn::have_become(o, form(false), form(true)),
            }
            dur(o, d);
        }
        Effect::RollDie { sides, add } => {
            o.w("roll a");
            if *sides == 6 {
                syn::six_sided_die(o);
            } else {
                o.w(&format!("d{sides}"));
            }
            if let Some(a) = add {
                o.w("and add");
                measure(o, a);
            }
        }
        Effect::RollDice { n, sides } => {
            o.w("roll");
            amount(o, n);
            if *sides == 6 {
                o.w("six-sided dice");
            } else {
                o.w(&format!("d{sides}"));
            }
        }
        Effect::KeepsMana { who, mana: m } => {
            player(o, who);
            o.verb("don't lose", player_num(who));
            match m {
                KeptMana::This => o.w("this mana"),
                KeptMana::Unspent(c) => {
                    o.w("unspent");
                    if let Some(c) = c {
                        o.w(color_name(*c));
                    }
                    o.w("mana");
                }
            }
            o.w("as steps and phases end");
        }
        Effect::SpendOnly { uses, then } => {
            o.w("spend this mana only");
            spend_uses(o, uses);
            if let Some((what, rule)) = then {
                o.w(", and");
                objects(o, what);
                restriction(o, rule, obj_num(what));
            }
        }
        Effect::SpendNot(uses) => {
            o.w("this mana can't be spent");
            spend_uses(o, uses);
        }
        Effect::Repeat { times, then } => match times {
            Amount::RolledResults(_) | Amount::Votes(_) => {
                o.w("for each");
                amount(o, times);
                o.w(",");
                clauses(o, then, cx);
            }
            Amount::DamagePrevented => {
                let lead = out(|o| {
                    o.w("for each 1 damage prevented this way,");
                    clauses(o, then, cx);
                });
                let trail = out(|o| {
                    clauses(o, then, cx);
                    o.w("for each 1 damage prevented this way");
                });
                syn::each_point_prevented(o, lead, trail);
            }
            // "add {R} for each 1 life your opponents have lost this turn"
            // ([for-each-life-point]).
            t @ (Amount::LifeLostThisTurn(_) | Amount::LifeGainedThisTurn(_)) => {
                let lead = out(|o| {
                    o.w("for each");
                    one_life_this_turn(o, t);
                    o.w(",");
                    clauses(o, then, cx);
                });
                let trail = out(|o| {
                    clauses(o, then, cx);
                    o.w("for each");
                    one_life_this_turn(o, t);
                });
                syn::position(o, trail, lead);
            }
            // "For each five counters removed this way, …" ([for-each-n]).
            Amount::Every { .. } => {
                o.w("for each");
                amount(o, times);
                o.w(",");
                clauses(o, then, cx);
            }
            // "copy it for each time you've cast your commander from the
            // command zone this game".
            t @ (Amount::TimesCast { .. } | Amount::TimesCastFrom { .. } | Amount::TimesKicked)
                if then.len() == 1 =>
            {
                clauses(o, then, cx);
                o.w("for each");
                each_time(o, t, false);
            }
            Amount::NumberOfBasicLandTypes(x) if then.len() == 1 => {
                clauses(o, then, cx);
                o.w("for each basic land type among");
                objects(o, x);
            }
            Amount::NumberOfCardTypes(x) if then.len() == 1 => {
                clauses(o, then, cx);
                o.w("for each card type among");
                objects(o, x);
            }
            Amount::DifferentValuesAmong {
                stat: s @ (Stat::ManaValue | Stat::Power | Stat::Toughness),
                among: x,
            } if then.len() == 1 => {
                clauses(o, then, cx);
                o.w("for each different");
                o.w(stat_one(*s));
                o.w("among");
                objects(o, x);
            }
            Amount::NumberOfCreatureTypes(x) if then.len() == 1 => {
                clauses(o, then, cx);
                o.w("for each creature type among");
                objects(o, x);
            }
            Amount::PartySize(p) if then.len() == 1 => {
                clauses(o, then, cx);
                o.w("for each creature in");
                whose(o, p);
                o.w("party");
            }
            Amount::CardsDrawnThisTurn(Player::You) if then.len() == 1 => {
                clauses(o, then, cx);
                o.w("for each card you've drawn this turn");
            }
            Amount::NumberOfColors(p) if then.len() == 1 && one_objects_colors(p).is_some() => {
                clauses(o, then, cx);
                o.w("for each");
                of_its_colors(o, one_objects_colors(p).expect("checked"));
            }
            t => {
                let process = out(|o| {
                    o.w("repeat the following process");
                    amount(o, t);
                    o.w("times.");
                    clauses(o, then, cx);
                });
                // "Proliferate X times": one action said with its count.
                let said = out(|o| {
                    clauses(o, then, cx);
                    if *t == Amount::N(2) {
                        o.w("twice");
                    } else {
                        amount(o, t);
                        o.w("times");
                    }
                });
                match &then[..] {
                    [Effect::Action { n: None, .. }] => syn::times_after(o, process, said),
                    [Effect::Copy { .. }] => o.add(said),
                    _ => o.add(process),
                }
            }
        },
        Effect::RepeatUntil(e) => {
            o.w("repeat this process until");
            event(o, e);
            syn::whichever_first(o);
        }
        Effect::ShuffleZones { who, zones } => {
            subj(o, who, "shuffle", cx);
            let w = match &zones[0] {
                Zone::Hand(w) | Zone::Graveyard(w) => w.clone(),
                _ => Player::You,
            };
            whose(o, &w);
            for (i, z) in zones.iter().enumerate() {
                list_sep(o, i, zones.len(), "and");
                o.w(match z {
                    Zone::Hand(_) => "hand",
                    _ => "graveyard",
                });
            }
            o.w("into");
            whose(o, &w);
            o.w("library");
        }
        Effect::NoMaxHandSize { who, dur: d } => {
            subj(o, who, "have", cx);
            o.w("no maximum hand size");
            dur(o, d);
        }
        Effect::EntersWithCounters { what, n, kind } => {
            obj_subj(o, what, "enter");
            o.w("with");
            enters_counters(o, n, kind);
        }
        Effect::DistributeCounters { n, kind, among } => {
            o.w("distribute");
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
            o.w("among");
            objects(o, among);
        }
        Effect::AdditionalPhases { after, phases } => {
            let this = out(|o| {
                o.w("after this");
                if let Some(k) = after {
                    o.w(phase_word(*k));
                }
                o.w("phase");
            });
            let same = phases.len() > 1 && phases.iter().all(|k| *k == phases[0]);
            let extra = out(|o| {
                // "there are two additional combat phases" (Full Throttle).
                if same {
                    o.w("there are");
                    syn::number(o, phases.len() as u32);
                    o.w("additional");
                    o.w(phase_word(phases[0]));
                    o.w("phases");
                    return;
                }
                syn::there_is(o);
                for (i, k) in phases.iter().enumerate() {
                    if i > 0 {
                        o.w("followed by");
                    }
                    o.w("an additional");
                    o.w(phase_word(*k));
                    o.w("phase");
                }
            });
            let before = out(|o| {
                o.add(this.clone());
                o.w(",");
                o.add(extra.clone());
            });
            let after = out(|o| {
                o.add(extra);
                o.add(this.clone());
            });
            if phases.len() > 1 && !same {
                let first = |o: &mut Out| {
                    syn::there_is(o);
                    o.w("an additional");
                    o.w(phase_word(phases[0]));
                    o.w("phase");
                    o.add(this.clone());
                };
                let rest = out(|o| {
                    for k in &phases[1..] {
                        o.w("followed by");
                        o.w("an additional");
                        o.w(phase_word(*k));
                        o.w("phase");
                    }
                });
                let mid = out(|o| {
                    first(o);
                    o.add(rest.clone());
                });
                let mid_comma = out(|o| {
                    first(o);
                    o.w(",");
                    o.add(rest);
                });
                syn::phase_point_after_first(o, before, after, mid, mid_comma);
            } else {
                syn::position(o, before, after);
            }
        }
        Effect::AdditionalSteps {
            who,
            n,
            step,
            after,
        } => {
            match who {
                Some(w) => {
                    player(o, w);
                    o.verb("get", player_num(w));
                }
                None if *n == Amount::N(1) => syn::there_is(o),
                None => o.w("there are"),
            }
            let one = *n == Amount::N(1);
            if one {
                o.w("an");
            } else {
                amount(o, n);
            }
            o.w("additional");
            o.w(match step {
                AddedStep::Upkeep => "upkeep",
                AddedStep::End => "end",
            });
            o.w(if one { "step" } else { "steps" });
            o.w("after this");
            o.w(match after {
                AfterPart::ThisStep => "step",
                AfterPart::ThisPhase => "phase",
            });
        }
        Effect::DoesTheSame(who) => {
            player(o, who);
            o.verb("do the same", player_num(who));
        }
        Effect::SeparatePiles {
            who,
            what,
            n,
            faces,
        } => {
            subj(o, who, "separate", cx);
            objects(o, what);
            o.w("into");
            match faces {
                PileFaces::Up => {
                    syn::number(o, *n);
                    o.w("piles");
                }
                PileFaces::OneDown => o.w("a face-down pile and a face-up pile"),
            }
        }
        Effect::Replacement { event: ev, instead } => {
            let w = out(|o| would(o, ev));
            replacement(o, w, instead, cx);
        }
        Effect::DoubleCounters { kind, on } => {
            o.w("double the number of");
            match kind {
                Some(k) => {
                    counter_kind(o, k);
                    o.w("counters on");
                }
                None => o.w("each kind of counter on"),
            }
            objects(o, on);
        }
        Effect::ThatDamage { source, n, to } => {
            obj_subj(o, source, "deal");
            match n {
                // "that much damage plus 2".
                Amount::Plus(_, k) => {
                    o.w("that much damage plus");
                    syn::number(o, *k);
                }
                Amount::Sum(_, b) if **b == Amount::X => o.w("that much damage plus x"),
                Amount::Sum(_, b) => {
                    o.w("that much damage plus an amount of damage equal to");
                    measure(o, b);
                }
                Amount::Thrice(_) => o.w("triple that damage"),
                _ => o.w("double that damage"),
            }
            if let Some(t) = to {
                o.w("to");
                recipients(o, t);
            }
        }
        Effect::RedirectDamage(to) => {
            let to = out(|o| recipients(o, to));
            syn::source_deals_that_damage(o, to);
        }
        Effect::RedirectNext {
            n,
            from,
            dur: d,
            to,
        } => {
            o.w("the next");
            amount(o, n);
            o.w("damage that would be dealt to");
            recipients(o, from);
            dur(o, d);
            o.w("is dealt to");
            recipients(o, to);
            o.w("instead");
        }
        Effect::UntilFound {
            who,
            verb,
            zone: z,
            until,
        } => {
            let v = match verb {
                DigVerb::Exile => "exile",
                DigVerb::Reveal => "reveal",
            };
            subj(o, who, v, cx);
            o.w("cards from");
            zone(o, z);
            o.w("until");
            let active = out(|o| {
                o.w(if *who == Player::You { "you" } else { "they" });
                o.verb(v, Num::Pl);
                objects(o, until);
            });
            // "until an artifact or creature card is revealed".
            let passive = out(|o| {
                objects(o, until);
                o.w("is");
                o.w(if *verb == DigVerb::Exile {
                    "exiled"
                } else {
                    "revealed"
                });
            });
            syn::voice(o, active, passive);
        }
        Effect::GetCounters { who, n, kind } => {
            player(o, who);
            o.verb("get", player_num(who));
            amount_a(o, n);
            counter_noun(o, kind, amount_num(n));
        }
        Effect::DelayedWhenever { event: ev, then } => {
            o.w("whenever");
            event(o, ev);
            o.w(",");
            clauses(o, then, cx);
        }
        Effect::CreateThosePlus {
            by,
            those,
            n,
            token: t,
        } => {
            let plus = out(|o| {
                let said = out(|o| token(o, n, t));
                match n {
                    Amount::Additional(m) => {
                        let plain = out(|o| token(o, m, t));
                        syn::those_tokens_plus(o, said, plain);
                    }
                    _ => o.add(said),
                }
            });
            match by {
                Actor::Passive => {
                    objects(o, those);
                    o.w("plus");
                    o.add(plus);
                    o.w("are created");
                }
                by => {
                    actor_subj(o, by, "create", cx);
                    objects(o, those);
                    o.w("plus");
                    o.add(plus);
                }
            }
        }
        Effect::RemoveFromCombat(x) => {
            o.w("remove");
            objects(o, x);
            o.w("from combat");
        }
        Effect::Skip { who, what } => {
            subj(o, who, "skip", cx);
            match what {
                Skipped::ThatTurn => o.w("that turn"),
                Skipped::Next { n, of } => {
                    o.w(if *who == Player::You { "your" } else { "their" });
                    o.w("next");
                    if *n > 1 {
                        syn::number(o, *n);
                    }
                    o.w(match (of, *n > 1) {
                        (Occurrence::Turn, false) => "turn",
                        (Occurrence::Turn, true) => "turns",
                        (Occurrence::UntapStep, _) => "untap step",
                        (Occurrence::UpkeepStep, _) => "upkeep step",
                        (Occurrence::DrawStep, _) => "draw step",
                        (Occurrence::CombatPhase, _) => "combat phase",
                    });
                }
            }
        }
        Effect::AlsoIs {
            what,
            types,
            dur: d,
        } => {
            obj_subj(o, what, "gain");
            o.w(match types {
                TypeSet::EveryBasicLandType => "all basic land types",
                _ => "all creature types",
            });
            dur(o, d);
        }
        // Its duration is the play permission's, said with it.
        Effect::SpendAsAnyColor { mana, uses, .. } => spend_as_any_color(o, *mana, uses),
        Effect::SpendAsAnyType { uses, .. } => {
            syn::any_type_spent(o);
            spend_uses(o, uses);
        }
        Effect::PaysRather { cost: c, .. } => {
            costs(o, c);
            syn::rather_than_paying(o);
        }
        Effect::IsNow {
            what,
            types,
            keeps: k,
            pt,
            gains,
            abilities,
            ..
        } if pt.is_none() && abilities.is_empty() && !gains.is_empty() => {
            // [has-and-is]: "it has flying and is an Angel in addition to its
            // other types".
            pronoun_or(
                o,
                what,
                |o| o.w("it has"),
                |o| {
                    objects(o, what);
                    o.verb("have", obj_num(what));
                },
            );
            keyword_list(o, gains);
            o.w("and");
            o.verb("are", obj_num(what));
            type_words(o, types, Num::Sg);
            keeps(o, k);
        }
        Effect::IsNow {
            what,
            types,
            keeps: k,
            pt,
            gains,
            abilities,
            ..
        } => {
            // [they-are-in-addition]: one object is "it's a black Zombie",
            // several "they're black Zombies"; the tree holds no number.
            let said = |o: &mut Out, n: Num| {
                match n {
                    Num::Pl => pronoun_or(o, what, syn::they_are, |o| {
                        objects(o, what);
                        o.w("are");
                    }),
                    _ => pronoun_or(o, what, syn::it_is_or_each, |o| obj_subj(o, what, "are")),
                }
                let colors = types
                    .iter()
                    .take_while(|a| matches!(a, Adj::Color(_)))
                    .count();
                if let Some(pt) = pt {
                    // "a 1/1 Spirit with flying".
                    let front = out(|o| {
                        if n != Num::Pl {
                            o.w("a");
                        }
                        o.tok(Tok::Pt(*pt));
                        for (i, a) in types.iter().enumerate() {
                            if i > 0 && i < colors {
                                o.w("and");
                            }
                            let last = i + 1 == types.len();
                            adj(o, a, (last && n == Num::Pl).then_some(n));
                        }
                        if !gains.is_empty() {
                            o.w("with");
                            keyword_list(o, gains);
                        }
                    });
                    if gains.is_empty() && n != Num::Pl && !types.is_empty() {
                        // "a green Mutant with base power and toughness 3/3"
                        // (The Master, Transcendent) ([as-it-enters]).
                        let after = out(|o| {
                            type_words(o, types, Num::Sg);
                            o.w("with base power and toughness");
                            o.tok(Tok::Pt(*pt));
                        });
                        syn::base_size_said_after(o, front, after);
                    } else {
                        o.0.extend(front.0);
                    }
                } else if colors > 0 && colors < types.len() && n != Num::Pl {
                    // "is black and is a Nightmare" or "is a black Nightmare".
                    let joined = out(|o| type_words(o, types, Num::Sg));
                    let split = out(|o| {
                        for a in &types[..colors] {
                            adj(o, a, None);
                        }
                        o.w("and is");
                        type_words(o, &types[colors..], Num::Sg);
                    });
                    syn::color_predicate(o, joined, split);
                } else {
                    type_words(o, types, n);
                }
            };
            let sg = out(|o| said(o, Num::Sg));
            let pl = out(|o| said(o, Num::Pl));
            syn::one_or_several(o, sg, pl);
            if !abilities.is_empty() {
                // "an Aura enchantment with enchant Forest you control and
                // "Enchanted Forest has …"".
                o.w("with");
                keyword_list(o, gains);
                for (i, a) in abilities.iter().enumerate() {
                    if !gains.is_empty() || i > 0 {
                        list_sep(
                            o,
                            gains.len().min(1) + i,
                            gains.len().min(1) + abilities.len(),
                            "and",
                        );
                    }
                    quoted(o, a);
                }
            }
            keeps(o, k);
        }

        Effect::Otherwise(v) => {
            o.w("otherwise,");
            clauses(o, v, cx);
        }
        // "that many -1/-1 counters minus one are put on it".
        Effect::CountersArePut {
            n: Amount::Minus(a, b),
            kind,
            on,
        } => {
            amount(o, a);
            counter_noun(o, kind, Num::Pl);
            o.w("minus");
            amount(o, b);
            o.w("are put on");
            objects(o, on);
        }
        Effect::CountersArePut { n, kind, on } => {
            amount(o, n);
            counter_noun(o, kind, amount_num(n));
            o.w(if amount_num(n) == Num::Sg {
                "is put on"
            } else {
                "are put on"
            });
            objects(o, on);
        }
        // "with a hexproof counter and an indestructible counter on it"
        // ([enters-with-two-kinds]): both kinds in one list.
        Effect::EntersWith {
            effect: outer,
            n: Amount::N(b),
            kind: kb,
        } if matches!(&**outer, Effect::EntersWith { effect: m, n: Amount::N(_), .. } if matches!(**m, Effect::Move { .. })) =>
        {
            let Effect::EntersWith {
                effect: m,
                n: Amount::N(a),
                kind: ka,
            } = &**outer
            else {
                unreachable!()
            };
            effect(o, m, cx);
            o.w("with");
            for (i, (k, kind)) in [(*a, ka), (*b, kb)].into_iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                if k == 1 {
                    o.w("a");
                    counter_noun(o, kind, Num::Sg);
                } else {
                    syn::number(o, k);
                    counter_noun(o, kind, Num::Pl);
                }
            }
            o.w("on");
            syn::it(o);
        }
        Effect::EntersWith {
            effect: inner,
            n,
            kind,
        } => {
            let with = out(|o| {
                effect(o, inner, cx);
                o.w("with");
                enters_counters(o, n, kind);
            });
            let after = out(|o| {
                effect(o, inner, cx);
                syn::joiner(o, false);
                let what = Objects {
                    quant: Quant::Unresolved(Hint::Antecedent),
                    filter: Filter::default(),
                };
                effect(
                    o,
                    &Effect::EntersWithCounters {
                        what,
                        n: n.clone(),
                        kind: kind.clone(),
                    },
                    cx,
                );
            });
            syn::enters_with_after(o, with, after);
        }
        Effect::EntersAttacking { effect: inner, at } => {
            let (inner, tapped) = untapped(inner);
            effect(o, &inner, cx);
            o.w(if tapped {
                "tapped and attacking"
            } else {
                "attacking"
            });
            recipient(o, at);
        }
        Effect::EntersAttached { effect: inner, to } => {
            effect(o, inner, cx);
            o.w("attached to");
            objects(o, to);
        }
        Effect::DamageCantBePrevented(d) => {
            o.w("damage can't be prevented");
            dur(o, d);
        }
        Effect::DamageLifeFloor { who, floor, dur: d } => {
            damage_life_floor(o, who, *floor);
            dur(o, d);
        }
        Effect::RevealHand(who) => {
            subj(o, who, "reveal", cx);
            o.w(if *who == Player::You {
                "your hand"
            } else {
                "their hand"
            });
        }
        Effect::Loses { what, lost, dur: d } => {
            obj_subj(o, what, "lose");
            lost_words(o, lost);
            dur(o, d);
        }
        Effect::GainsChoiceOf {
            what,
            keywords,
            dur: d,
        } => {
            obj_subj(o, what, "gain");
            o.w("your choice of");
            for (i, k) in keywords.iter().enumerate() {
                list_sep(o, i, keywords.len(), "or");
                keyword(o, k);
            }
            dur(o, d);
        }
        Effect::ShuffleAllInto { who, what, zones } => {
            subj(o, who, "shuffle", cx);
            let mut first = true;
            for x in what {
                if !first {
                    o.w("and");
                }
                first = false;
                objects(o, x);
            }
            for z in zones {
                if !first {
                    o.w("and");
                }
                first = false;
                zone(o, z);
            }
            o.w("into");
            syn::owners_library(o);
        }
        // "you get an amount of {E} equal to its mana value" ([energy-equal-to]).
        Effect::GetEnergy(n) if is_measure(n) || matches!(n, Amount::CountOf(_)) => {
            subj(o, &Player::You, "get", cx);
            o.w("an amount of");
            o.tok(Tok::Sym("E".into()));
            o.w("equal to");
            measure(o, n);
        }
        Effect::GetEnergy(n) => {
            subj(o, &Player::You, "get", cx);
            amount(o, n);
            o.tok(Tok::Sym("E".into()));
        }
        Effect::RepeatProcess => o.w("repeat this process"),
        Effect::ControlPlayerNextTurn(who) => {
            let gain = out(|o| {
                subj(o, &Player::You, "gain", cx);
                o.w("control of");
            });
            let control = out(|o| subj(o, &Player::You, "control", cx));
            syn::control_player_turn(o, gain, control);
            player(o, who);
            o.w("during");
            syn::that_players_or_their(o);
            o.w("next turn");
        }
        Effect::ExtraTurn {
            who,
            n,
            after: TurnRef::That,
        } => {
            o.w("after that turn,");
            player(o, who);
            o.verb("take", player_num(who));
            amount_a(o, n);
            o.w("extra");
            o.noun("turn", amount_num(n));
        }
        Effect::BecomesSized {
            what,
            types,
            keeps: _,
            each_equal_to,
            dur: d,
        } => {
            obj_subj(o, what, "become");
            o.w("a");
            for a in types {
                adj(o, a, None);
            }
            o.w("with power and toughness each equal to");
            measure(o, each_equal_to);
            dur(o, d);
        }
        Effect::KeywordCostIs {
            keyword: k,
            cost: c,
        } => {
            syn::keyword_cost(o, k);
            o.w("is equal to its mana cost");
            if let Some(Cost::ManaCostLess { less, .. }) = c.first() {
                o.w("reduced by");
                mana(o, less);
            }
            if c.len() > 1 {
                o.w("plus");
                costs(o, &c[1..]);
            }
        }
        Effect::CreateNamed {
            who,
            n,
            token: t,
            name,
        } => {
            subj(o, who, "create", cx);
            // The name sits between "token" and the list of what it has.
            let with = Token {
                keywords: vec![],
                abilities: vec![],
                // "named Boulder that's tapped and attacking".
                attacking: None,
                tapped: t.tapped && t.attacking.is_none(),
                ..t.clone()
            };
            // "named Everywhere that is every basic land type": the five
            // basic land types, said after the name.
            let every_basic = BASIC_LAND_TYPES
                .iter()
                .all(|b| t.types.iter().any(|x| x == b));
            let with = Token {
                types: if every_basic {
                    with.types
                        .iter()
                        .filter(|x| !BASIC_LAND_TYPES.contains(&x.as_str()))
                        .cloned()
                        .collect()
                } else {
                    with.types
                },
                ..with
            };
            // "creates a tapped 1/1 … token named Cordyceps Infected that's
            // attacking that opponent" (Ellie), or "that's tapped and attacking".
            let body = |o: &mut Out, lead: bool| {
                let with = Token {
                    tapped: with.tapped || lead,
                    ..with.clone()
                };
                let tok = out(|o| token(o, n, &with));
                let name_first = out(|o| {
                    o.w("named");
                    syn::token_name(o, name);
                    if every_basic {
                        o.w("that is every basic land type");
                    }
                    token_has(o, t);
                });
                // "a 1/2 blue Bird creature token with flying named Storm Crow".
                let name_after = out(|o| {
                    token_has(o, t);
                    o.w("named");
                    syn::token_name(o, name);
                });
                if every_basic || t.keywords.is_empty() && t.abilities.is_empty() {
                    o.add(tok);
                    o.add(name_first);
                    token_attacking(o, n, t, !lead);
                } else {
                    // "… token named Spark Elemental. It has trample, haste,
                    // and "…"": what it has, said as a sentence of its own,
                    // and "named Reliquary Dragon that's all colors. It has
                    // …" says the colors after the name.
                    let it_has_after = |o: &mut Out, all_colors: bool| {
                        o.w("named");
                        syn::token_name(o, name);
                        if all_colors {
                            that_is(o, amount_num(n));
                            o.w("all colors");
                        }
                        token_attacking(o, n, t, !lead);
                        token_it_has(o, amount_num(n), t);
                    };
                    let it_has = if with.colors.len() == 5 && matches!(n, Amount::N(_)) {
                        let spelled = out(|o| {
                            amount_a(o, n);
                            token_body_as(o, n, &with, None, false, with.tapped.into(), false);
                            it_has_after(o, false);
                        });
                        let all = out(|o| {
                            let colorless = Token {
                                colors: vec![],
                                ..with.clone()
                            };
                            amount_a(o, n);
                            token_body_as(o, n, &colorless, None, false, with.tapped.into(), false);
                            it_has_after(o, true);
                        });
                        out(|o| syn::all_colors(o, spelled, all))
                    } else {
                        out(|o| {
                            o.add(tok.clone());
                            it_has_after(o, false);
                        })
                    };
                    let name_first = out(|o| {
                        o.add(tok.clone());
                        o.add(name_first);
                        token_attacking(o, n, t, !lead);
                    });
                    let name_after = out(|o| {
                        o.add(tok);
                        o.add(name_after);
                        token_attacking(o, n, t, !lead);
                    });
                    syn::named_after(o, name_first, name_after, it_has);
                }
            };
            if t.tapped && t.attacking.is_some() {
                let lead = out(|o| body(o, true));
                let late = out(|o| body(o, false));
                syn::tapped_first(o, lead, late);
            } else if *n == Amount::N(1) && t.types.first().is_some_and(|x| x == "legendary") {
                // "create Primo, the Indivisible, a legendary 0/0 …
                // token" ([legendary-token-name]).
                let spelled = out(|o| body(o, false));
                let name_first = out(|o| {
                    syn::token_name(o, name);
                    o.tok(Tok::Comma);
                    token(o, n, t);
                });
                syn::legendary_token_name(o, spelled, name_first);
            } else {
                body(o, false);
            }
        }
        Effect::CreateAttached {
            who,
            n,
            token: t,
            to,
            name,
        } => {
            subj(o, who, "create", cx);
            let bare = Token {
                keywords: vec![],
                abilities: vec![],
                ..t.clone()
            };
            token(o, n, &bare);
            if let Some(name) = name {
                o.w("named");
                o.w(name);
            }
            o.w("attached to");
            objects(o, to);
            // "… attached to target creature an opponent controls. The token
            // has enchant creature and "…"" (Scriv): what it is created
            // with, said after where it is.
            if !t.keywords.is_empty() || !t.abilities.is_empty() {
                o.tok(Tok::Period);
                syn::the_token(o, amount_num(n));
                o.verb("have", amount_num(n));
                let items = t.keywords.len() + t.abilities.len();
                for (i, k) in t.keywords.iter().enumerate() {
                    list_sep(o, i, items, "and");
                    keyword(o, k);
                }
                for (i, a) in t.abilities.iter().enumerate() {
                    list_sep(o, t.keywords.len() + i, items, "and");
                    quoted(o, a);
                }
            }
        }
        Effect::Emblem { who, abilities } => {
            player(o, who);
            o.verb("get", player_num(who));
            o.w("an emblem with");
            for (i, a) in abilities.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                quoted(o, a);
            }
        }
        Effect::ForEachCardType(then) => {
            o.w("for each card type,");
            clauses(o, then, cx);
        }
        Effect::ForEachCounterKind { on, then } => {
            o.w("for each kind of counter on");
            objects(o, on);
            o.w(",");
            clauses(o, then, cx);
        }
        Effect::FlipCoin => o.w("flip a coin"),
        Effect::Clash(w) => {
            o.w("clash with");
            player(o, w);
        }
        Effect::CostChange {
            what,
            by,
            less,
            dur: d,
        } => {
            obj_subj(o, what, "cost");
            mana(o, by);
            o.w(if *less { "less" } else { "more" });
            o.w("to cast");
            dur(o, d);
        }
        Effect::DamageDivided { source, n, among } => {
            match source {
                Some(s) => obj_subj(o, s, "deal"),
                None => o.verb("deal", Num::Any),
            }
            amount(o, n);
            o.w("damage divided as you choose among");
            objects(o, among);
        }
        Effect::EndTheTurn => o.w("end the turn"),
        Effect::RestartGame { exempt } => {
            o.w("restart the game");
            o.w(",");
            o.w("leaving in exile");
            objects(o, exempt);
        }
        Effect::SearchesTopCards(n) => {
            o.w("that player searches the top");
            amount(o, n);
            o.w("cards of that library");
        }
        Effect::DigUntilTotal {
            who,
            verb,
            zone: z,
            total,
        } => {
            let v = match verb {
                DigVerb::Exile => "exile",
                DigVerb::Reveal => "reveal",
            };
            subj(o, who, v, cx);
            o.w("cards from");
            zone(o, z);
            o.w("until");
            if *who == Player::You {
                o.w("you have");
            } else {
                syn::they_have(o);
            }
            o.w(if *verb == DigVerb::Exile {
                "exiled"
            } else {
                "revealed"
            });
            o.w("cards with total");
            compare_words(o, total);
        }
        Effect::PutCountersEach { counters, on } => {
            o.w("put");
            for (i, (n, k)) in counters.iter().enumerate() {
                list_sep(o, i, counters.len(), "and");
                amount_a(o, n);
                counter_noun(o, k, amount_num(n));
            }
            o.w("on");
            objects(o, on);
        }
        Effect::WhenThisWay { event: ev, then } => {
            o.w("when");
            event(o, ev);
            o.w("this way,");
            clauses(o, then, cx);
        }
        Effect::RemoveAllCounters(x) => {
            o.w("remove all counters from");
            objects(o, x);
        }
        Effect::RemoveAllCountersOf { kind, from } => {
            let spelled = out(|o| {
                o.w("remove all");
                counter_kind(o, kind);
                o.w("counters from");
                objects(o, from);
            });
            syn::remove_those_counters(o, spelled);
        }
        Effect::LosesAllCounters(who) => {
            player(o, who);
            o.verb("lose", player_num(who));
            o.w("all counters");
        }
        Effect::NextTime {
            event: ev,
            dur: d,
            then,
        } => {
            o.w("the next time");
            would(o, ev);
            dur(o, d);
            o.w(",");
            clauses(o, then, cx);
            // [next-time-draw]: the replaced draw is said with "instead",
            // and a damage dealt instead ([combat-damage-would]).
            if matches!(**ev, Event::Draws(_))
                || matches!(
                    then.first(),
                    Some(Effect::ThatDamage { .. } | Effect::RedirectDamage(_))
                )
            {
                o.w("instead");
            }
        }
        Effect::PreventThatDamage => o.w("prevent that damage"),
        Effect::PreventOfThatDamage(Amount::Half { of, round_up }) if **of == Amount::ThatMany => {
            o.w("prevent half that damage");
            rounded(o, *round_up);
        }
        Effect::PreventOfThatDamage(Amount::Minus(of, kept)) if **of == Amount::ThatMany => {
            o.w("prevent all but");
            amount(o, kept);
            o.w("of that damage");
        }
        Effect::PreventOfThatDamage(n) => {
            o.w("prevent");
            amount(o, n);
            o.w("of that damage");
        }
        Effect::Meld {
            what,
            into,
            tapped_and_attacking,
        } => {
            o.w("meld");
            objects(o, what);
            o.w("into");
            match into {
                MeldInto::Named(name) => o.w(name),
                MeldInto::ShortNameAnd(rest) => {
                    o.tok(Tok::SelfRef);
                    o.w(",");
                    o.w(rest);
                }
            }
            if *tapped_and_attacking {
                o.tok(Tok::Period);
                o.w("it enters tapped and attacking");
            }
        }
        Effect::ProducesInstead { what, mana: m } => {
            obj_subj(o, what, "produce");
            match m {
                Produced::Exactly(m) => {
                    mana_add(o, m);
                    o.w("instead of any other type and amount");
                }
                Produced::AllOfType(t) => {
                    match t {
                        ManaType::Colorless => o.w("colorless mana"),
                        ManaType::ColorOfChoice => o.w("mana of a color of your choice"),
                        ManaType::Color(c) => {
                            let s = match c {
                                Color::White => "W",
                                Color::Blue => "U",
                                Color::Black => "B",
                                Color::Red => "R",
                                _ => "G",
                            };
                            mana(o, &Mana(vec![s.into()]));
                        }
                    }
                    o.w("instead of any other type");
                }
                Produced::TimesAsMuch(2) => o.w("twice as much of that mana instead"),
                Produced::TimesAsMuch(n) => {
                    syn::number(o, *n);
                    o.w("times as much of that mana instead");
                }
            }
        }
    }
}

/// Two moves of two objects to one place, from the same zone if any: what
/// [return-both] says with one "return".
fn same_move_place(a: &Effect, b: &Effect) -> bool {
    matches!(
        (a, b),
        (
            Effect::Move { what: wa, from: fa, to: ta, tapped: pa, transformed: xa, under: ua, order: None },
            Effect::Move { what: wb, from: fb, to: tb, tapped: pb, transformed: xb, under: ub, order: None },
        ) if fa == fb && ta == tb && pa == pb && xa == xb && ua == ub && wa != wb
    )
}

/// A move between zones, with "put", "return" or "put … back": no rule
/// reads the verb (see `syn::move_verb`).
fn move_effect(o: &mut Out, e: &Effect, n: Num) {
    let Effect::Move {
        what,
        from,
        to,
        order,
        ..
    } = e
    else {
        return;
    };
    let put = out(|o| {
        o.verb("put", n);
        move_put_rest(o, e, n == Num::Pl);
    });
    let ret = out(|o| {
        o.verb("return", n);
        move_return_rest(o, e);
    });
    let mut forms = vec![put, ret];
    // "put them back in any order": to the top of the library they were
    // looked at in.
    if *to == Zone::OwnersLibraryTop && from.is_none() {
        forms.push(out(|o| {
            o.verb("put", n);
            objects(o, what);
            o.w("back");
            order_words(o, order);
        }));
    }
    syn::move_verb(o, forms);
}

/// A move after "put": what, from where, to where.
fn move_put_rest(o: &mut Out, e: &Effect, yours: bool) {
    let Effect::Move {
        what,
        from,
        to,
        tapped,
        transformed,
        under,
        order,
    } = e
    else {
        return;
    };
    objects(o, what);
    // "Put your commander into your hand from the command zone".
    let place = out(|o| put_to(o, to, *tapped, *transformed, under, yours));
    let from_words = out(|o| {
        if let Some(z) = from {
            o.w("from");
            zone(o, z);
        }
    });
    let before = out(|o| {
        o.add(from_words.clone());
        o.add(place.clone());
    });
    let after = out(|o| {
        o.add(place);
        o.add(from_words);
    });
    syn::position(o, before, after);
    order_words(o, order);
}

/// A move after "return": what, from where, and "to" where, the object
/// before or after the place.
fn move_return_rest(o: &mut Out, e: &Effect) {
    let Effect::Move {
        what,
        from,
        to,
        tapped,
        transformed,
        under,
        order,
    } = e
    else {
        return;
    };
    let place = out(|o| {
        if let Some(z) = from {
            o.w("from");
            zone(o, z);
        }
        o.w("to");
        destination(o, to, *tapped, *transformed, under);
    });
    let before = out(|o| {
        objects(o, what);
        o.add(place.clone());
    });
    // "return to your hand target artifact card in your graveyard with
    // lesser mana value" (Scrap Trawler): said after where it goes, the
    // object is "in" its zone.
    let after = out(|o| {
        o.add(place);
        zone_from(false, || objects(o, what));
    });
    syn::position(o, before, after);
    order_words(o, order);
}

/// "any player", "any opponent", "any other player": a group each offered
/// an option, said with "any".
fn any_player(who: &Player) -> Option<Out> {
    let noun = match who {
        Player::Each => "player",
        Player::EachOpponent => "opponent",
        Player::EachOtherPlayer => "other player",
        _ => return None,
    };
    Some(out(|o| {
        o.w("any");
        o.w(noun);
    }))
}

/// "you do", "they do", "that player does": the player an earlier "may"
/// offered the choice to.
fn did_option(o: &mut Out, cx: &Cx, verb: &str) {
    let who = cx.continues.as_ref().or(cx.implied.as_ref());
    // "If a player does", "If no one does": whether any of the group took
    // the option ([any-player-may]).
    if let Some(p) = who.filter(|p| any_player(p).is_some()) {
        let said = out(|o| player(o, p));
        let pronoun = out(syn::that_player);
        let usual = out(|o| {
            syn::anaphor_player(o, said, pronoun);
            o.verb(verb, Num::Any);
        });
        syn::group_did(o, usual, verb == "do");
        return;
    }
    match who {
        Some(Player::You) | None => {
            o.w("you");
            o.verb(verb, Num::Pl);
        }
        // "if they do", "if that player does", "if the player does".
        Some(p) => {
            let said = out(|o| player(o, p));
            let pronoun = out(syn::that_player);
            syn::anaphor_player(o, said, pronoun);
            o.verb(verb, Num::Any);
        }
    }
}

/// "If X would happen, Y instead": "instead" before or after Y, or unsaid
/// where Y says "instead of"; an "If you do" after Y is still Y's.
/// "prevent that damage", "you may prevent X of that damage, where X is …":
/// a prevention, perhaps under a may or a where, says that it replaces the
/// event itself, so the renderer adds no "instead".
fn prevents(e: &Effect) -> bool {
    match e {
        Effect::PreventThatDamage | Effect::PreventOfThatDamage(_) => true,
        Effect::May { then, .. } | Effect::Where { then, .. } => then.first().is_some_and(prevents),
        _ => false,
    }
}

fn replacement(o: &mut Out, would_words: Out, instead: &[Effect], cx: &Cx) {
    let opening = out(|o| {
        o.w("if");
        o.add(would_words);
        o.w(",");
    });
    replacement_opened(o, opening, instead, cx);
}

/// A replacement said after its own opening: "if … would …," or "the first
/// time … would … each turn," ([first-time-would]).
fn replacement_opened(o: &mut Out, opening: Out, instead: &[Effect], cx: &Cx) {
    let split = instead
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, e)| {
            matches!(
                e,
                Effect::IfYouDo(_) | Effect::IfYouDont(_) | Effect::WhenYouDo(_)
            )
        })
        .map_or(instead.len(), |(i, _)| i);
    let (head, tail) = instead.split_at(split);
    let rest = |o: &mut Out| {
        if !tail.is_empty() {
            o.tok(Tok::Period);
            clauses(o, tail, cx);
        }
    };
    let lead = out(|o| {
        o.add(opening.clone());
        o.w("instead");
        clauses(o, head, cx);
        rest(o);
    });
    let trail = out(|o| {
        o.add(opening.clone());
        clauses(o, head, cx);
        o.w("instead");
        rest(o);
    });
    let mut forms = vec![lead, trail];
    // "you may instead choose land or nonland …" ([may-instead]).
    if let [Effect::May {
        who: Player::You,
        then,
    }] = instead
    {
        forms.push(out(|o| {
            o.add(opening.clone());
            o.w("you may instead");
            clauses(o, then, cx);
        }));
    }
    // "prevent that damage and …", "it produces {C} instead of any other
    // type": the clauses say they replace the event themselves.
    if matches!(
        head.last(),
        Some(Effect::InsteadOf { .. }) | Some(Effect::ProducesInstead { .. })
    ) || head.first().is_some_and(prevents)
    {
        // Printed first: the clauses' own "instead" needs no other.
        forms.insert(
            0,
            out(|o| {
                o.add(opening.clone());
                clauses(o, head, cx);
                rest(o);
            }),
        );
    }
    syn::instead(o, forms);
}

/// The verbs a player is said to do for an effect that takes none.
/// A `CreateCopy` after its verb: "a tapped token that's a copy of …".
fn create_copy(o: &mut Out, e: &Effect) {
    let Effect::CreateCopy {
        n,
        tapped,
        attacking,
        of,
        except,
    } = e
    else {
        return;
    };
    amount_a(o, n);
    if *tapped {
        o.w("tapped");
    }
    if attacking.is_some() {
        if *tapped {
            o.w("and");
        }
        o.w("attacking");
    }
    if amount_num(n) == Num::Sg {
        o.w("token that's a copy of");
    } else {
        o.w("tokens that are copies of");
    }
    objects(o, of);
    exceptions(o, except);
}

fn performed(o: &mut Out, e: &Effect, n: Num) {
    zone_from(moves_from_a_zone(e), || performed_said(o, e, n))
}

fn performed_said(o: &mut Out, e: &Effect, n: Num) {
    match e {
        Effect::Vote(options) => {
            o.verb("vote", n);
            o.w("for");
            for (i, w) in options.iter().enumerate() {
                list_sep(o, i, options.len(), "or");
                o.w(w);
            }
        }
        Effect::Move { .. } => move_effect(o, e, n),
        // [player-creates-copy].
        Effect::CreateCopy { .. } => {
            o.verb("create", n);
            create_copy(o, e);
        }
        // "puts it into their library second from the top or on the bottom"
        // ([nth-from-top-or-bottom]).
        Effect::Or(es)
            if matches!(
                &es[..],
                [Effect::Move { what: a, to: Zone::OwnersLibraryNthFromTop(_), .. },
                 Effect::Move { what: b, to: Zone::OwnersLibraryBottom, .. }] if a == b
            ) =>
        {
            let (
                Effect::Move {
                    what,
                    to: Zone::OwnersLibraryNthFromTop(k),
                    ..
                },
                _,
            ) = (&es[0], &es[1])
            else {
                return;
            };
            o.verb("put", n);
            objects(o, what);
            o.w("into their library");
            o.w(ordinal_word(*k));
            o.w("from the top or on the bottom");
        }
        Effect::PutCounters { n: k, kind, on } if is_measure(k) => {
            o.verb("put", n);
            number_of_counters(o, k, kind, on);
        }
        Effect::PutCounters { n: k, kind, on } => {
            o.verb("put", n);
            if matches!(kind, CounterKind::OneOf(_)) {
                syn::your_choice_of(o);
            }
            amount_a(o, k);
            counter_noun(o, kind, amount_num(k));
            o.w("on");
            objects(o, on);
        }
        Effect::Choose(c) => {
            o.verb("choose", n);
            choice(o, c);
        }
        Effect::AddMana(ManaAdd::EachTypeUnspent) => {
            o.verb("double", n);
            o.w("the amount of each type of unspent mana you have");
        }
        Effect::AddMana(m) => {
            o.verb("add", n);
            mana_add(o, m);
        }
        Effect::Exile(x) => {
            o.verb("exile", n);
            objects(o, x);
        }
        Effect::ExileFaceDown(x) => {
            o.verb("exile", n);
            objects(o, x);
            o.w("face down");
        }
        Effect::Tap(x) => {
            o.verb("tap", n);
            objects(o, x);
        }
        Effect::Untap(x) => {
            o.verb("untap", n);
            objects(o, x);
        }
        // "Each player turns face up all cards they own exiled with this
        // artifact": the verb's particle before a long object.
        Effect::TurnFaceUp(x) => {
            o.verb("turn", n);
            let after = out(|o| {
                objects(o, x);
                o.w("face up");
            });
            let before = out(|o| {
                o.w("face up");
                objects(o, x);
            });
            syn::position(o, after, before);
        }
        Effect::GainControl { what, dur: d } => {
            o.verb("gain", n);
            o.w("control of");
            objects(o, what);
            dur(o, d);
        }
        Effect::Action {
            by: None,
            name,
            n: k,
        } => {
            o.verb(name, n);
            if let Some(k) = k {
                amount(o, k);
            }
        }
        Effect::Scry(k) | Effect::Surveil(k) => {
            o.verb(
                if matches!(e, Effect::Scry(_)) {
                    "scry"
                } else {
                    "surveil"
                },
                n,
            );
            amount(o, k);
        }
        Effect::EntersWith {
            effect: inner,
            n: k,
            kind,
        } => {
            performed(o, inner, n);
            o.w("with");
            if matches!(kind, CounterKind::OneOf(_)) {
                o.w("your choice of");
            }
            enters_counters(o, k, kind);
        }
        Effect::EntersAttacking { effect: inner, at } => {
            let (inner, tapped) = untapped(inner);
            performed(o, &inner, n);
            o.w(if tapped {
                "tapped and attacking"
            } else {
                "attacking"
            });
            recipient(o, at);
        }
        Effect::EntersAttached { effect: inner, to } => {
            performed(o, inner, n);
            o.w("attached to");
            objects(o, to);
        }
        e => effect(o, e, &Cx::default()),
    }
}

fn actor_subj(o: &mut Out, a: &Actor, verb: &str, cx: &Cx) {
    match a {
        Actor::Player(p) => subj(o, p, verb, cx),
        Actor::AnEffect => {
            o.w("an effect");
            o.verb(verb, Num::Sg);
        }
        Actor::ThatEffect => {
            o.w("it");
            o.verb(verb, Num::Sg);
        }
        Actor::Passive => o.verb(verb, Num::Pl),
    }
}

fn phase_word(k: PhaseKind) -> &'static str {
    match k {
        PhaseKind::Combat => "combat",
        PhaseKind::Main => "main",
        PhaseKind::Beginning => "beginning",
    }
}

/// "all creatures able to block this creature", before "[this turn] do so"
/// ([all-able-block]).
fn all_able_block(o: &mut Out, what: &Objects, by: &Filter) {
    o.w("all");
    filter(o, by, Num::Pl);
    o.w("able to block");
    objects(o, what);
}

fn enters_counters(o: &mut Out, n: &Amount, kind: &CounterKind) {
    let (base, extra) = match n {
        Amount::Additional(b) => (&**b, true),
        b => (b, false),
    };
    // "two +1/+1 counters on it for each creature that convoked it"
    // ([counters-for-each]).
    if let (Amount::Twice(each) | Amount::Thrice(each), false) = (base, extra) {
        if matches!(
            **each,
            Amount::TimesKicked | Amount::CountOf(_) | Amount::ColorsOfManaSpentToCast(_)
        ) {
            let k = if matches!(base, Amount::Twice(_)) {
                2
            } else {
                3
            };
            let for_each = out(|o| {
                syn::number(o, k);
                counter_noun(o, kind, Num::Pl);
                o.w("on");
                syn::it(o);
                o.w("for each");
                match &**each {
                    Amount::TimesKicked => o.w("time it was kicked"),
                    Amount::CountOf(x) => each_objects(o, x),
                    Amount::ColorsOfManaSpentToCast(x) => {
                        o.w("color of mana spent to cast");
                        objects(o, x);
                    }
                    _ => unreachable!("matched above"),
                }
            });
            // "X +1/+1 counters on it, where X is twice the number of
            // counters removed this way" (Sin, Unending Cataclysm).
            let counted = out(|o| enters_counters_said(o, n, kind));
            syn::for_each_count(o, for_each, counted);
            return;
        }
    }
    enters_counters_said(o, n, kind);
}

/// `enters_counters` as a count or an X, without the "N for each" form.
fn enters_counters_said(o: &mut Out, n: &Amount, kind: &CounterKind) {
    let (base, extra) = match n {
        Amount::Additional(b) => (&**b, true),
        b => (b, false),
    };
    // "a +1/+1 counter on it for each color of mana spent to cast it".
    if let (Amount::ColorsOfManaSpentToCast(x), false) = (base, extra) {
        let for_each = out(|o| {
            o.w("a");
            counter_noun(o, kind, Num::Sg);
            o.w("on");
            syn::it(o);
            o.w("for each color of mana spent to cast");
            objects(o, x);
        });
        let a_number = out(|o| {
            o.w("a number of");
            counter_noun(o, kind, Num::Pl);
            o.w("on");
            syn::it(o);
            o.w("equal to");
            measure(o, base);
        });
        syn::for_each_count(o, for_each, a_number);
        return;
    }
    if is_measure(base) && !matches!(base, Amount::TimesKicked | Amount::CountOf(_)) {
        let a_number = out(|o| {
            o.w("a number of");
            if extra {
                o.w("additional");
            }
            counter_noun(o, kind, Num::Pl);
            o.w("on");
            syn::it(o);
            o.w("equal to");
            measure(o, base);
        });
        if extra {
            o.add(a_number);
            return;
        }
        let where_x = out(|o| {
            o.w("x");
            counter_noun(o, kind, Num::Pl);
            o.w("on");
            syn::it(o);
            o.w(", where x is");
            measure(o, base);
        });
        syn::where_x(o, a_number, where_x);
        return;
    }
    match base {
        Amount::TimesKicked => {
            o.w("a");
            counter_noun(o, kind, Num::Sg);
            o.w("on it for each time it was kicked");
        }
        Amount::CountOf(x) => {
            let for_each = out(|o| {
                o.w("a");
                if extra {
                    o.w("additional");
                }
                counter_noun(o, kind, Num::Sg);
                o.w("on");
                syn::it(o);
                o.w("for each");
                each_objects(o, x);
            });
            let a_number = out(|o| {
                o.w("a number of");
                if extra {
                    o.w("additional");
                }
                counter_noun(o, kind, Num::Pl);
                o.w("on");
                syn::it(o);
                o.w("equal to");
                measure(o, base);
            });
            if extra {
                syn::for_each_count(o, for_each, a_number);
                return;
            }
            let where_x = out(|o| {
                o.w("x");
                counter_noun(o, kind, Num::Pl);
                o.w("on");
                syn::it(o);
                o.w(", where x is");
                measure(o, base);
            });
            let counted = out(|o| syn::where_x(o, a_number, where_x));
            syn::for_each_count(o, for_each, counted);
        }
        b => {
            amount_a(o, b);
            if extra {
                o.w("additional");
            }
            counter_noun(o, kind, amount_num(b));
            o.w("on");
            syn::it(o);
        }
    }
}

fn unless_costs(o: &mut Out, cs: &[Cost], n: Num) {
    match cs {
        // [unless-pay-life]: "unless you pay 1 life".
        [Cost::PayLife(x)] => {
            o.verb("pay", n);
            life(o, x);
        }
        [Cost::Sacrifice(x)] => {
            o.verb("sacrifice", n);
            objects(o, x);
        }
        [Cost::Discard(x)] => {
            o.verb("discard", n);
            objects(o, x);
        }
        [Cost::ReturnToHand(x)] => {
            o.verb("return", n);
            objects(o, x);
            o.w("to");
            zone(o, &Zone::OwnersHand);
        }
        // [unless-tap]: "unless you tap an untapped permanent you control".
        [Cost::TapUntapped(x)] => {
            o.verb("tap", n);
            objects(o, x);
        }
        [Cost::OneOf(v)]
            if v.iter()
                .all(|c| matches!(c, Cost::Sacrifice(_) | Cost::Discard(_))) =>
        {
            for (i, c) in v.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                unless_costs(o, std::slice::from_ref(c), n);
            }
        }
        // "pays {2} plus an additional {2} for each card named ~ in each
        // graveyard" (Rune Snag).
        [Cost::Mana(m), extra @ Cost::ManaPer { .. }] => {
            o.verb("pay", n);
            mana(o, m);
            o.w("plus an additional");
            cost(o, extra);
        }
        cs => {
            o.verb("pay", n);
            costs(o, cs);
        }
    }
}

fn life(o: &mut Out, n: &Amount) {
    // "that player gains no life instead" (Sulfuric Vortex).
    if *n == Amount::N(0) {
        o.w("no life");
        return;
    }
    // "loses a third of their life, rounded up".
    if let Amount::Third { of, round_up } = n {
        if let Amount::LifeTotal(w) = &**of {
            o.w("a third of");
            whose(o, w);
            o.w("life");
            rounded(o, *round_up);
            return;
        }
    }
    // "loses half their life, rounded up".
    if let Amount::Half { of, round_up } = n {
        if let Amount::LifeTotal(w) = &**of {
            o.w("half");
            whose(o, w);
            o.w("life");
            rounded(o, *round_up);
            return;
        }
        // "gain half X life, rounded down".
        if !is_measure(of) {
            o.w("half");
            amount(o, of);
            o.w("life");
            rounded(o, *round_up);
            return;
        }
    }
    // "you gain that much life plus 1".
    if let Amount::Plus(a, k) = n {
        if **a == Amount::ThatMany {
            amount(o, a);
            o.w("life plus");
            syn::number(o, *k);
            return;
        }
    }
    if is_measure(n) {
        o.w("life equal to");
        measure(o, n);
    } else {
        amount(o, n);
        o.w("life");
    }
}

fn top_of(o: &mut Out, n: &Amount, w: &Player) {
    let the_top = out(|o| {
        o.w("the top");
        if *n != Amount::N(1) {
            amount(o, n);
        }
        o.noun("card", amount_num(n));
        o.w("of");
        whose(o, w);
        o.w("library");
    });
    let from_the_top = out(|o| {
        amount_a(o, n);
        o.noun("card", amount_num(n));
        o.w("from the top of");
        whose(o, w);
        o.w("library");
    });
    syn::top_cards(o, the_top, from_the_top);
}

fn order_words(o: &mut Out, order: &Option<Order>) {
    match order {
        Some(Order::Any) => o.w("in any order"),
        Some(Order::Random) => o.w("in a random order"),
        None => {}
    }
}

/// What a "becomes" keeps and how long: "that's still a land until end of
/// turn", or "until end of turn. It's still a land."
/// A `Becomes` after its verb: "a 1/1 blue Frog with flying until end of
/// turn".
fn becomes_rest(
    o: &mut Out,
    n: Num,
    pt: &Option<Pt>,
    types: &[Adj],
    gains: &[Keyword],
    k: &Keeps,
    d: &Duration,
) {
    // "becomes a 2/2 creature", "becomes blue": an article only
    // before a noun, and only for one object: "Artifacts you
    // control become artifact creatures".
    let noun = types.last().is_some_and(is_typed);
    if (pt.is_some() || noun) && n != Num::Pl {
        o.w("a");
    }
    let five = [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ]
    .map(Adj::Color);
    let type_words = |o: &mut Out| {
        // "becomes all colors" (Scrapbasket): the five, said back as
        // Oracle says them ([all-colors]).
        if types == five {
            o.w("all colors");
            return;
        }
        for (i, a) in types.iter().enumerate() {
            let last = i + 1 == types.len();
            // "a 4/4 black and green Horror creature".
            if i > 0 && matches!(a, Adj::Color(_)) && matches!(types[i - 1], Adj::Color(_)) {
                o.w("and");
            }
            adj(o, a, (last && noun && n == Num::Pl).then_some(Num::Pl));
        }
    };
    let inline = out(|o| {
        if let Some(pt) = pt {
            o.tok(Tok::Pt(*pt));
        }
        type_words(o);
    });
    match pt {
        // "becomes a Kithkin Scout with base power and
        // toughness 2/3".
        Some(pt) if !types.is_empty() => {
            let with = out(|o| {
                type_words(o);
                o.w("with base power and toughness");
                o.tok(Tok::Pt(*pt));
            });
            syn::base_pt(o, inline, with);
        }
        _ => o.add(inline),
    }
    let gains_then_keeps = out(|o| {
        if !gains.is_empty() {
            let with = out(|o| {
                o.w("with");
                keyword_list(o, gains);
            });
            let and_gains = out(|o| {
                o.w("and");
                o.verb("gain", n);
                keyword_list(o, gains);
            });
            syn::becomes_with(o, with, and_gains);
        }
        keeps_then_dur(o, k, types, d, n);
    });
    let keeps_said = matches!(
        k,
        Keeps::OtherTypes | Keeps::OtherColorsAndTypes | Keeps::OtherCreatureTypes
    );
    if gains.is_empty() || !keeps_said {
        o.add(gains_then_keeps);
        return;
    }
    let keeps_then_gains = out(|o| {
        keeps(o, k);
        o.w("and");
        o.verb("gain", n);
        keyword_list(o, gains);
        dur(o, d);
    });
    syn::gains_after_keeps(o, gains_then_keeps, keeps_then_gains);
}

fn keeps_then_dur(o: &mut Out, k: &Keeps, types: &[Adj], d: &Duration, n: Num) {
    match k {
        // "becomes an artifact creature": what CR 205.1b keeps whether
        // "in addition to its other types" is said or not.
        k if *k == Keeps::implied_by(types) => {
            let said = out(|o| keeps(o, k));
            syn::keeps_implied(o, said);
            dur(o, d);
        }
        Keeps::Listed(v) => {
            let clause = out(|o| {
                still_listed(o, v, n);
                dur(o, d);
            });
            let sentence = out(|o| {
                dur(o, d);
                // "They're still lands." after several objects become
                // creatures ([still-a-land]).
                if n == Num::Pl {
                    o.w(". they're still");
                    for (i, a) in v.iter().enumerate() {
                        adj(o, a, (i + 1 == v.len()).then_some(Num::Pl));
                    }
                    return;
                }
                o.w(". it's still a");
                for a in v {
                    adj(o, a, None);
                }
            });
            syn::still_a(o, clause, sentence);
        }
        _ => {
            keeps(o, k);
            dur(o, d);
        }
    }
}

fn keeps(o: &mut Out, k: &Keeps) {
    match k {
        Keeps::Supertypes | Keeps::AllButSubtypesOfSet => {}
        Keeps::OtherTypes => {
            o.w("in addition to");
            syn::its(o);
            o.w("other types");
        }
        Keeps::OtherColorsAndTypes => {
            o.w("in addition to");
            syn::its(o);
            o.w("other colors and types");
        }
        Keeps::OtherCreatureTypes => {
            o.w("in addition to");
            syn::its(o);
            o.w("other creature types");
        }
        Keeps::Listed(v) => still_listed(o, v, Num::Sg),
    }
}

/// "that's still a land", and for several objects "that are still lands"
/// (Rude Awakening, Primal Adversary).
fn still_listed(o: &mut Out, v: &[Adj], n: Num) {
    if n == Num::Pl {
        o.w("that are still");
        for (i, a) in v.iter().enumerate() {
            adj(o, a, (i + 1 == v.len()).then_some(Num::Pl));
        }
        return;
    }
    o.w("that's still a");
    for a in v {
        adj(o, a, None);
    }
}

fn exceptions(o: &mut Out, es: &[Exception]) {
    if es.is_empty() {
        return;
    }
    o.w(", except");
    for (i, e) in es.iter().enumerate() {
        // "except it's a 6/6 green Dinosaur creature with trample".
        let after_is = i > 0 && matches!(es[i - 1], Exception::Is { .. });
        match e {
            Exception::Has {
                keywords,
                abilities,
            } if after_is && abilities.is_empty() => {
                let mut full = Out::default();
                list_sep(&mut full, i, es.len(), "and");
                syn::anaphor(&mut full, "token");
                full.w("has");
                keyword_list(&mut full, keywords);
                let typed = matches!(&es[i - 1], Exception::Is { adjs, .. } if adjs.iter().any(|a| matches!(a, Adj::Type(_))));
                syn::copy_is_with(o, full, keywords, typed);
                continue;
            }
            _ => {}
        }
        list_sep(o, i, es.len(), "and");
        match e {
            Exception::StatIs { stat, equal_to } => {
                syn::its(o);
                o.w(if *stat == Stat::Power {
                    "power"
                } else {
                    "toughness"
                });
                o.w("is equal to");
                measure(o, equal_to);
            }
            Exception::AlsoIs(v) => {
                if i > 0 {
                    syn::copy_is_again(o);
                } else {
                    syn::copy_is(o, false);
                }
                o.w("a");
                for a in v {
                    adj(o, a, None);
                }
                o.w("in addition to");
                syn::its(o);
                o.w("other types");
            }
            Exception::IsNot(v) => {
                syn::copy_is(o, true);
                for a in v {
                    adj(o, a, None);
                }
            }
            Exception::Is { pt, adjs } => {
                syn::copy_is(o, false);
                if adjs
                    .iter()
                    .any(|a| matches!(a, Adj::Type(_) | Adj::Subtype(_)))
                {
                    o.w("a");
                }
                if let Some(pt) = pt {
                    o.tok(Tok::Pt(*pt));
                }
                for (j, a) in adjs.iter().enumerate() {
                    // "a 1/1 black and green Insect".
                    if j > 0 && matches!((&adjs[j - 1], a), (Adj::Color(_), Adj::Color(_))) {
                        o.w("and");
                    }
                    adj(o, a, None);
                }
                if adjs.iter().any(|a| matches!(a, Adj::Type(_))) {
                    syn::loses_other_card_types(o);
                }
            }
            Exception::Has {
                keywords,
                abilities,
            } => {
                syn::anaphor(o, "token");
                o.w("has");
                keyword_list(o, keywords);
                for (i, a) in abilities.iter().enumerate() {
                    if !keywords.is_empty() || i > 0 {
                        list_sep(
                            o,
                            keywords.len().min(1) + i,
                            keywords.len().min(1) + abilities.len(),
                            "and",
                        );
                    }
                    quoted(o, a);
                }
            }
            Exception::HasThisAbility => o.w("it has this ability"),
            Exception::EntersWithCounters { n, kind, cond } => {
                o.w("it enters with");
                let (b, extra) = match n {
                    Amount::Additional(b) => (&**b, true),
                    b => (b, false),
                };
                amount_a(o, b);
                if extra {
                    o.w("additional");
                }
                counter_noun(o, kind, amount_num(b));
                o.w("on it");
                if let Some(c) = cond {
                    o.w("if");
                    condition(o, c);
                }
            }
            Exception::NameIsSelf => {
                syn::its(o);
                o.w("name is ~");
            }
            Exception::AlsoIsSized { pt, types } => {
                syn::it_is(o);
                o.w("a");
                o.tok(Tok::Pt(*pt));
                for a in types {
                    adj(o, a, None);
                }
                o.w("in addition to");
                syn::its(o);
                if types.iter().any(|a| matches!(a, Adj::Color(_))) {
                    o.w("other colors and types");
                } else {
                    o.w("other types");
                }
            }
        }
    }
}

fn choice(o: &mut Out, c: &Choice) {
    match c {
        Choice::Words(v) => {
            for (i, w) in v.iter().enumerate() {
                list_sep(o, i, v.len(), "or");
                o.w(w);
            }
        }
        Choice::Color => o.w("a color"),
        Choice::Except { of, but } => {
            choice(o, of);
            o.w("other than");
            for (i, w) in but.iter().enumerate() {
                list_sep(o, i, but.len(), "or");
                o.w(w);
            }
        }
        Choice::CounterOn(x) => {
            o.w("a counter on");
            objects(o, x);
        }
        Choice::OddOrEven => o.w("odd or even"),
        Choice::CreatureType => o.w("a creature type"),
        Choice::LandType => o.w("a land type"),
        Choice::BasicLandType => o.w("a basic land type"),
        Choice::NonbasicLandType => o.w("a nonbasic land type"),
        Choice::PlaneswalkerType => o.w("a planeswalker type"),
        Choice::Two(a, b) => match (&**a, &**b) {
            (Choice::BasicLandType, Choice::BasicLandType) => o.w("two basic land types"),
            (Choice::LandType, Choice::LandType) => o.w("two land types"),
            (Choice::CreatureType, Choice::CreatureType) => o.w("two creature types"),
            (a, b) => {
                choice(o, a);
                o.w("and");
                choice(o, b);
            }
        },
        Choice::CardType => o.w("a card type"),
        Choice::PermanentType => o.w("a permanent type"),
        Choice::CardName(f)
            if *f
                == Filter {
                    kind: Some(Noun::Card),
                    ..Filter::default()
                } =>
        {
            syn::any_card_name(o)
        }
        Choice::CardName(f) => {
            o.w("a");
            filter(o, f, Num::Sg);
            o.w("name");
        }
        Choice::Number => o.w("a number"),
        Choice::NumberAmong(v, pick) => {
            for (i, k) in v.iter().enumerate() {
                if i > 0 {
                    o.w(",");
                }
                if i + 1 == v.len() {
                    o.w("or");
                }
                syn::number(o, *k);
            }
            if *pick == PlayerPick::AtRandom {
                o.w("at random");
            }
        }
        Choice::Player(pick) => {
            o.w("a player");
            if *pick == PlayerPick::AtRandom {
                o.w("at random");
            }
        }
        Choice::Opponent(pick) => {
            o.w("an opponent");
            if *pick == PlayerPick::AtRandom {
                o.w("at random");
            }
        }
        // "choose Island or Swamp", "choose creature or land": a choice
        // between kinds, said by their names alone.
        Choice::Objects(x)
            if x.quant == Quant::Plural
                && x.filter.kind.is_none()
                && x.filter.posts.is_empty()
                && x.filter.or.is_none()
                && !x.filter.alts.is_empty() =>
        {
            filter(o, &x.filter, Num::Sg)
        }
        Choice::Objects(x) => objects(o, x),
        Choice::Targets(v) => {
            for (i, x) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                objects(o, x);
            }
        }
        Choice::KeywordsAmong { n, among } => {
            syn::number(o, *n);
            o.w(if *n == 1 { "ability" } else { "abilities" });
            o.w("from among");
            keyword_list(o, among);
        }
        Choice::CardTypeAmong(v) => {
            for (i, t) in v.iter().enumerate() {
                list_sep(o, i, v.len(), "or");
                o.w(t);
            }
        }
        Choice::LandOrNonland => o.w("land or nonland"),
        Choice::TargetOpponent => o.w("target opponent"),
        Choice::TargetPlayer => o.w("target player"),
        Choice::OneOfEach { picks, among } => {
            for (i, f) in picks.iter().enumerate() {
                list_sep(o, i, picks.len(), "and");
                o.w("a");
                filter(o, f, Num::Sg);
            }
            from_among(o, among);
        }
    }
}

fn modal(o: &mut Out, choose: &Choose, modes: &[Vec<Effect>], cx: &Cx) {
    o.w("choose");
    choose_words(o, choose, modes.len());
    if !matches!(
        choose,
        Choose::Upgrade { .. } | Choose::Repeatable(_) | Choose::DifferentPlayers(_)
    ) {
        o.tok(Tok::Dash);
    }
    for m in modes {
        o.tok(Tok::Bullet);
        sentences_in_mode(o, m, cx);
    }
}

fn sentences_in_mode(o: &mut Out, m: &[Effect], cx: &Cx) {
    if let [Effect::Labelled { label, then }] = m {
        o.w(label);
        o.tok(Tok::Dash);
        sentences(o, then, cx);
    } else {
        sentences(o, m, cx);
    }
}

/// How many modes are chosen; `modes` says how many there are, since
/// "choose both" is two of two and "choose two" two of more.
fn choose_words(o: &mut Out, c: &Choose, modes: usize) {
    match c {
        Choose::One => o.w("one"),
        Choose::N(n) => syn::number(o, *n),
        Choose::OneOrBoth => o.w("one or both"),
        Choose::OneOrMore => o.w("one or more"),
        Choose::AnyNumber => o.w("any number"),
        Choose::UpTo(n) => {
            o.w("up to");
            syn::number(o, *n);
        }
        Choose::UpToAmount(n) => {
            o.w("up to");
            amount(o, n);
        }
        Choose::Upgrade {
            base,
            cond,
            to,
            may,
        } => {
            choose_words(o, base, modes);
            o.w(". if");
            condition(o, cond);
            o.w(",");
            if *may {
                o.w("you may");
            }
            o.w("choose");
            match **to {
                Choose::N(2) if modes == 2 => o.w("both"),
                ref t => choose_words(o, t, modes),
            }
            o.w("instead.");
        }
        Choose::NotChosen(c, since) => {
            choose_words(o, c, modes);
            o.w("that hasn't been chosen");
            if *since == Since::ThisTurn {
                o.w("this turn");
            }
        }
        Choose::Repeatable(c) => {
            choose_words(o, c, modes);
            o.w(". you may choose the same mode more than once.");
        }
        Choose::DifferentPlayers(c) => {
            choose_words(o, c, modes);
            o.w(". each mode must target a different player.");
        }
    }
}

// ---------------------------------------------------------------- mana

fn mana_add(o: &mut Out, m: &ManaAdd) {
    match m {
        ManaAdd::Symbols(m) => mana(o, m),
        ManaAdd::Or(v) => {
            for (i, x) in v.iter().enumerate() {
                list_sep(o, i, v.len(), "or");
                mana_add(o, x);
            }
        }
        ManaAdd::Of { n, pick, within } if is_measure(n) => {
            o.w("an amount of mana");
            mana_pick(o, *pick, within);
            o.w("equal to");
            measure(o, n);
        }
        ManaAdd::Of { n, pick, within } => {
            amount_a(o, n);
            o.w("mana");
            mana_pick(o, *pick, within);
        }
        ManaAdd::AmountOf { mana: m, n } if is_measure(n) => {
            o.w("an amount of");
            mana(o, m);
            o.w("equal to");
            measure(o, n);
        }
        ManaAdd::AmountOf { mana: m, n } => {
            amount(o, n);
            mana(o, m);
        }
        ManaAdd::Additional(m) => {
            o.w("an additional");
            mana_add(o, m);
        }
        ManaAdd::EachTypeUnspent => o.w("as much of each type of unspent mana as you have"),
    }
}

fn mana_pick(o: &mut Out, pick: Pick, within: &Option<Palette>) {
    match (pick, within) {
        (Pick::Stated, Some(p)) => {
            o.w("of");
            palette_named(o, p);
            return;
        }
        (Pick::ThatType, _) => {
            o.w("of that type");
            return;
        }
        (Pick::AnyColor, Some(Palette::ColorsOf(x))) => {
            let possessive = out(|o| {
                o.w("of any of");
                objects(o, x);
                o.w("'s colors");
            });
            let among = out(|o| {
                o.w("of any color among");
                objects(o, x);
            });
            syn::colors_of(o, possessive, among);
            return;
        }
        (Pick::AnyCombination, Some(Palette::Listed(cs))) => {
            o.w("in any combination of");
            for (i, c) in cs.iter().enumerate() {
                if i > 0 && cs.len() > 2 {
                    o.tok(Tok::Comma);
                }
                if i + 1 == cs.len() {
                    o.w("and/or");
                }
                o.tok(Tok::Sym(color_symbol(*c).into()));
            }
            return;
        }
        (Pick::AnyOneColor, _) => o.w("of any one color"),
        (Pick::AnyColor, _) => o.w("of any color"),
        (Pick::AnyType, _) => o.w("of any type"),
        (Pick::AnyCombination, _) => o.w("in any combination of colors"),
        (Pick::Stated, None) => {}
    }
    match within {
        Some(Palette::CommanderIdentity) => {
            o.w("in");
            commander_identity(o);
        }
        Some(Palette::CouldProduce(x)) => {
            o.w("that");
            objects(o, x);
            o.w("could produce");
        }
        Some(Palette::Produced(x)) => {
            objects(o, x);
            o.w("produced");
        }
        Some(Palette::ColorsOf(x)) => {
            o.w("among");
            objects(o, x);
        }
        Some(p) => palette_named(o, p),
        None => {}
    }
}

/// "your commander's color identity"; a partner pair is "your
/// commanders'", which is the same identity said of both.
fn commander_identity(o: &mut Out) {
    o.w("your");
    o.noun("commander", Num::Any);
    o.tok(Tok::Possessive);
    o.w("color identity");
}

fn palette_named(o: &mut Out, p: &Palette) {
    match p {
        Palette::Listed(cs) => {
            for (i, c) in cs.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                o.w(color_name(*c));
            }
        }
        Palette::Chosen => o.w("the chosen color"),
        Palette::That => o.w("that color"),
        Palette::CommanderIdentity => commander_identity(o),
        Palette::ColorsOf(x) => {
            objects(o, x);
            o.w("'s colors");
        }
        Palette::CouldProduce(x) => {
            objects(o, x);
            o.w("could produce");
        }
        Palette::ChoiceOf(_) => o.w("the color of your choice"),
        Palette::Produced(x) => {
            objects(o, x);
            o.w("produced");
        }
    }
}

// ---------------------------------------------------------------- triggers

fn trigger(o: &mut Out, t: &Trigger) {
    match t {
        Trigger::WhenAndAt(e, s) => {
            let event_first = out(|o| {
                syn::when_is_whenever(o);
                event(o, e);
                o.w("and at the beginning of");
                printed_step(o, s);
            });
            // "At the beginning of your upkeep and whenever you cast a white
            // spell" ([when-and-at]).
            let step_first = out(|o| {
                o.w("at the beginning of");
                printed_step(o, s);
                o.w("and");
                syn::when_is_whenever(o);
                event(o, e);
            });
            syn::position(o, event_first, step_first);
        }
        Trigger::At(s) => {
            at_step(o, s, true);
        }
        Trigger::When(e) => {
            let one = out(|o| {
                syn::when_is_whenever(o);
                event(o, e);
            });
            // "When this creature enters and whenever an opponent draws …".
            match &**e {
                Event::Or(v) if v.len() == 2 => {
                    let two = out(|o| {
                        syn::when_is_whenever(o);
                        event(o, &v[0]);
                        o.w("and");
                        syn::when_is_whenever(o);
                        event(o, &v[1]);
                    });
                    syn::trigger_conditions(o, one, two);
                }
                _ => o.add(one),
            }
        }
        Trigger::InterveningIf(t, c) => {
            trigger(o, t);
            o.w(", if");
            condition(o, c);
        }
        Trigger::State(c) => {
            o.w("when");
            condition(o, c);
        }
    }
}

/// "at the beginning of" a step. The end of combat step is said in full,
/// taking Oracle's "at end of combat" through one named rewrite
/// ([at-end-of-combat]).
fn at_step(o: &mut Out, s: &Step, printed: bool) {
    let said = out(|o| {
        o.w("at the beginning of");
        if printed {
            printed_step(o, s);
        } else {
            step(o, s);
        }
    });
    if matches!(s, Step::EndOfCombat(Whose::EachTurns | Whose::The)) {
        syn::at_end_of_combat(o, said);
    } else if matches!(s, Step::EndOfCombat(Whose::Yours)) {
        syn::at_end_of_combat_on_your_turn(o, said);
    } else {
        o.add(said);
    }
}

/// A printed trigger's step: "the end step" there is each end step
/// ([printed-the-step]), so `EndStep(EachTurns)` also renders "the end step".
fn printed_step(o: &mut Out, s: &Step) {
    if matches!(s, Step::EndStep(Whose::EachTurns)) {
        syn::printed_each_step(o);
        o.w("end step");
        return;
    }
    step(o, s);
}

fn step(o: &mut Out, s: &Step) {
    let (w, name) = match s {
        Step::Upkeep(w) => (w, "upkeep"),
        Step::DrawStep(w) => (w, "draw step"),
        Step::PrecombatMain(w) => (w, "precombat main phase"),
        Step::Combat(w) => (w, "combat"),
        Step::EndStep(w) => (w, "end step"),
        Step::EndOfCombat(w) => (w, "end of combat step"),
        Step::SecondMain(w) => (w, "second main phase"),
        Step::PostcombatMain(w) => (w, "postcombat main phase"),
        Step::Main(w) => (w, "main phase"),
        Step::Untap(w) => (w, "untap step"),
        Step::DeclareAttackers(w) => (w, "declare attackers step"),
        Step::DeclareBlockers(w) => (w, "declare blockers step"),
        Step::Cleanup(w) => (w, "cleanup step"),
    };
    if matches!(s, Step::Combat(Whose::Yours)) {
        o.w("combat on your turn");
        return;
    }
    if matches!(s, Step::Combat(Whose::EachOpponent)) {
        o.w("combat on each opponent's turn");
        return;
    }
    if matches!(s, Step::PrecombatMain(Whose::YourFirst)) {
        o.w("your first main phase of the game");
        return;
    }
    if matches!(s, Step::Main(Whose::Yours)) {
        syn::your_main_phase(o);
        return;
    }
    if matches!(s, Step::PostcombatMain(Whose::Yours)) {
        syn::your_postcombat_main_phase(o);
        return;
    }
    if *w == Whose::EachTurns {
        o.w("each");
        if matches!(s, Step::PrecombatMain(_)) {
            syn::precombat_main(o);
        } else {
            o.w(name);
        }
        return;
    }
    if let Whose::ControllersOf(x) = w {
        o.w("the");
        o.w(name);
        o.w("of");
        objects(o, x);
        o.w("'s controller");
        return;
    }
    if *w == Whose::EnchantedPlayers {
        syn::enchanted_players(o);
        if matches!(s, Step::PrecombatMain(_)) {
            syn::precombat_main(o);
        } else {
            o.w(name);
        }
        return;
    }
    o.w(match w {
        Whose::Yours => "your",
        Whose::Each => "each player's",
        Whose::EachTurns => unreachable!("said above"),
        Whose::EachOpponent => "each opponent's",
        Whose::The => "the",
        Whose::Next => "the next",
        Whose::NextTurns => "the next turn's",
        Whose::ThatPlayers => "that player's",
        Whose::YourNext => "your next",
        Whose::YourFirst => "your first",
        Whose::First => "the first",
        Whose::EachOther => "each other player's",
        Whose::EnchantedPlayers => unreachable!("said above"),
        Whose::ChosenPlayers => "the chosen player's",
        Whose::ControllersOf(_) => unreachable!("said above"),

        Whose::That => "that",
    });
    if matches!(s, Step::PrecombatMain(_)) {
        syn::precombat_main(o);
    } else {
        o.w(name);
    }
}

fn event(o: &mut Out, e: &Event) {
    match e {
        Event::CausesTrigger { cause, of, .. } => {
            let (what, gerund) = match &**cause {
                Event::Enters { what, .. } => (what, "entering"),
                Event::Attacks(what) => (what, "attacking"),
                Event::Dies(what) => (what, "dying"),
                Event::DealsCombatDamageToPlayer(what) => {
                    (what, "dealing combat damage to a player")
                }
                Event::IsDealtDamage(what) => (what, "being dealt damage"),
                _ => return,
            };
            objects(o, what);
            o.w(gerund);
            if let Event::Enters { under, state, .. } = &**cause {
                enters_rest(o, under, state);
            }
            o.w("causes a triggered ability");
            if let Some(of) = of {
                o.w("of");
                objects(o, of);
            }
            o.w("to trigger");
        }
        Event::DamageRemovesAllCounters { to, kind } => {
            o.w("damage dealt to");
            objects(o, to);
            o.w("results in all");
            counter_kind(o, kind);
            o.w("counters on it being removed");
        }
        Event::ManaSpent(uses) => {
            syn::when_mana_spent(o);
            spend_uses(o, uses);
        }
        // "When an exiled card enters under your control this way"
        // (Lagrella): a card exiled this way, said as "an exiled card" and
        // "this way" after the event.
        Event::Enters { what, under, state }
            if what.filter.posts.first() == Some(&Post::Marked(Marked::Exiled)) =>
        {
            let mut bare = what.clone();
            bare.filter.posts[0] = Post::In(Zone::Exile);
            obj_subj(o, &bare, "enter");
            syn::the_battlefield(o);
            enters_rest(o, under, state);
            o.w("this way");
        }
        Event::Enters { what, under, state } => {
            obj_subj(o, what, "enter");
            syn::the_battlefield(o);
            enters_rest(o, under, state);
        }
        // "When it dies under your control this turn"
        // ([dies-under-your-control]).
        Event::Dies(x)
            if matches!(
                x.quant,
                Quant::Bound(_) | Quant::LinkedBound { .. } | Quant::Unresolved(_)
            ) && x.filter.posts.last() == Some(&Post::Controller(Player::You)) =>
        {
            let mut without = x.clone();
            without.filter.posts.pop();
            obj_subj(o, &without, "die");
            o.w("under your control");
        }
        Event::Dies(x) => obj_subj(o, x, "die"),
        Event::AttacksAlone { what, at } => {
            obj_subj(o, what, "attack");
            if let Some(r) = at {
                recipient(o, r);
            }
            o.w("alone");
        }
        Event::AttacksUnblocked { what, at } => {
            obj_subj(o, what, "attack");
            if let Some(r) = at {
                recipient(o, r);
            }
            o.w("and isn't blocked");
        }
        Event::TransformsInto { what, into } => {
            obj_subj(o, what, "transform");
            o.w("into");
            objects(o, into);
        }
        Event::Performs { who, action } => {
            player(o, who);
            o.verb(action, player_num(who));
        }
        Event::BecomesMonarch(who) => {
            player(o, who);
            o.verb("become", player_num(who));
            o.w("the monarch");
        }
        Event::LosesGame(who) => {
            player(o, who);
            o.verb("lose", player_num(who));
            o.w("the game");
        }
        Event::CommitsCrime(who) => {
            player(o, who);
            o.verb("commit", player_num(who));
            o.w("a crime");
        }
        Event::FacesDilemma(who) => {
            player(o, who);
            o.verb("face", player_num(who));
            o.w("a dilemma");
        }
        Event::Expends { who, n } => {
            player(o, who);
            o.verb("expend", player_num(who));
            o.tok(Tok::Num(*n));
        }
        Event::Crews { by, what, saddle } => {
            obj_subj(o, by, if *saddle { "saddle" } else { "crew" });
            objects(o, what);
        }
        Event::Exploits { by, what } => {
            obj_subj(o, by, "exploit");
            objects(o, what);
        }
        Event::Championed { what, by } => {
            objects(o, what);
            o.w(if what.quant == Quant::Plural {
                "are championed with"
            } else {
                "is championed with"
            });
            objects(o, by);
        }
        Event::Exerts { who, what } => {
            player(o, who);
            o.verb("exert", player_num(who));
            objects(o, what);
        }
        Event::CastUsing { what, keyword } if keyword == "warp" => {
            objects(o, what);
            o.verb("is", obj_num(what));
            o.w("warped");
        }
        Event::CastUsing { what, keyword } => {
            objects(o, what);
            o.verb("is", obj_num(what));
            o.w("cast using");
            o.w(keyword);
        }
        Event::Leaves { what, from } => {
            obj_subj(o, what, "leave");
            zone(o, from);
        }
        Event::Attacks(x) => obj_subj(o, x, "attack"),
        Event::Blocks(x) => obj_subj(o, x, "block"),
        Event::PermanentActs { what, action } => obj_subj(
            o,
            what,
            match action {
                PermanentAction::Explores => "explore",
                PermanentAction::Connives => "connive",
                PermanentAction::Mutates => "mutate",
            },
        ),
        Event::AttacksOrBlocks(x) => obj_subj(o, x, "attack or block"),
        Event::BecomesBlocked(x) => {
            obj_subj(o, x, "become");
            o.w("blocked");
        }
        Event::BlockedWith { what, other, how } => {
            match how {
                BlockHow::Blocks => obj_subj(o, what, "block"),
                BlockHow::BlockedBy => {
                    obj_subj(o, what, "become");
                    o.w("blocked by");
                }
                BlockHow::Either => {
                    obj_subj(o, what, "block");
                    o.w("or");
                    o.verb("become", obj_num(what));
                    o.w("blocked by");
                }
            }
            objects(o, other);
        }
        Event::DealsCombatDamageToPlayer(x) => {
            obj_subj(o, x, "deal");
            o.w("combat damage to a player");
        }
        Event::DealsCombatDamageTo { what, to } => {
            obj_subj(o, what, "deal");
            o.w("combat damage to");
            recipient(o, to);
        }
        Event::DealsDamage(x) => {
            obj_subj(o, x, "deal");
            o.w("damage");
        }
        Event::IsDealtDamage(x) => {
            obj_subj(o, x, "are");
            o.w("dealt damage");
        }
        Event::IsDealtExcessDamage { what, damage } => {
            let dealt = out(|o| {
                obj_subj(o, what, "are");
                o.w("dealt excess");
                damage_kind(o, *damage);
            });
            let passive = out(|o| {
                o.w("excess");
                damage_kind(o, *damage);
                o.w("is dealt to");
                objects(o, what);
            });
            syn::excess_damage_dealt_to(o, dealt, passive);
        }
        Event::PlayerDealtDamage { who, damage } => {
            if *who == Player::You {
                o.w("you're");
            } else {
                player(o, who);
                o.verb("are", player_num(who));
            }
            o.w("dealt");
            damage_kind(o, *damage);
        }
        // [players-dealt-damage]
        Event::PlayersDealtDamage { who, damage } => {
            match who {
                Player::AnOpponent => syn::one_or_more_opponents(o),
                _ => o.w("one or more players"),
            }
            o.w("are dealt");
            damage_kind(o, *damage);
        }
        // [gains-control-from]
        Event::GainsControl { who, what, from } => {
            player(o, who);
            o.verb("gain", player_num(who));
            o.w("control of");
            objects(o, what);
            o.w("from");
            player(o, from);
        }
        Event::Casts { who, what } => {
            player(o, who);
            o.verb("cast", player_num(who));
            // "When you cast a spell this way": the spell is one cast this
            // way, said after the verb rather than as "a spell cast this way".
            if let [rest @ .., Post::Marked(Marked::Cast)] = &what.filter.posts[..] {
                let mut bare = what.clone();
                bare.filter.posts = rest.to_vec();
                objects(o, &bare);
                o.w("this way");
            } else {
                objects(o, what);
            }
        }
        Event::GainsLife(p) => {
            player(o, p);
            o.verb("gain", player_num(p));
            o.w("life");
        }
        Event::RollsDice { who, each_die } => {
            player(o, who);
            o.verb("roll", player_num(who));
            o.w(if *each_die {
                "a die"
            } else {
                "one or more dice"
            });
        }
        Event::LosesLife(p) => {
            player(o, p);
            o.verb("lose", player_num(p));
            o.w("life");
        }
        Event::LosesUnspentMana(p) => {
            player(o, p);
            o.verb("lose", player_num(p));
            o.w("unspent mana");
        }
        Event::Draws(p) => {
            player(o, p);
            o.verb("draw", player_num(p));
            o.w("a card");
        }
        Event::Discards { who, what } => {
            player(o, who);
            o.verb("discard", player_num(who));
            objects(o, what);
        }
        Event::Sacrifices { who, what } => {
            player(o, who);
            o.verb("sacrifice", player_num(who));
            objects(o, what);
        }
        Event::YouAttack => o.w("you attack"),
        Event::DayNightChanges => o.w("day becomes night or night becomes day"),
        Event::BecomesTapped(x) => {
            obj_subj(o, x, "become");
            o.w("tapped");
        }
        Event::BecomesCrewed(x) => {
            obj_subj(o, x, "become");
            o.w("crewed");
        }
        Event::BecomesDesignated { what, designation } => {
            obj_subj(o, what, "become");
            o.w(state_word(State::Designated(*designation)));
        }
        Event::BecomesUntapped(x) => {
            obj_subj(o, x, "become");
            o.w("untapped");
        }
        Event::TurnedFaceUp(x) => {
            obj_subj(o, x, "are");
            o.w("turned face up");
        }
        Event::BecomesTarget { what, of } => {
            obj_subj(o, what, "become");
            o.w("the target of");
            if let Some(of) = of {
                objects(o, of);
            }
        }
        Event::PlayerBecomesTarget { who, of } => {
            player(o, who);
            o.verb("become", player_num(who));
            o.w("the target of");
            if let Some(of) = of {
                objects(o, of);
            }
        }
        // "enters from your graveyard" ([enters-from]).
        Event::PutInto {
            what,
            to: Zone::Battlefield,
            from,
        } if *from != Zone::Anywhere => {
            obj_subj(o, what, "enter");
            o.w("from");
            zone(o, from);
        }
        Event::PutInto { what, to, from } => {
            obj_subj(o, what, "are");
            o.w("put into");
            zone(o, to);
            let from_words = out(|o| {
                o.w("from");
                zone(o, from);
            });
            if *from == Zone::Anywhere {
                syn::from_anywhere(o, from_words);
            } else {
                o.add(from_words);
            }
        }
        Event::Cycles { who, what } => {
            player(o, who);
            o.verb("cycle", player_num(who));
            if let Some(x) = what {
                objects(o, x);
            }
        }
        Event::CounterPutOn(x) => {
            o.w("a counter is put on");
            objects(o, x);
        }
        Event::PlaysLand { who: p, what } => {
            player(o, p);
            o.verb("play", player_num(p));
            objects(o, what);
        }
        Event::RingTempts(who) => {
            o.w("the Ring tempts");
            player(o, who);
        }
        Event::WinsFlip { who, won } => {
            player(o, who);
            o.verb(if *won { "win" } else { "lose" }, player_num(who));
            o.w("a coin flip");
        }
        Event::LosesControl { who, what } => {
            player(o, who);
            o.verb("lose", player_num(who));
            o.w("control of");
            objects(o, what);
        }
        Event::Unlocks { who, what } => {
            player(o, who);
            match what {
                Unlocked::ThisDoor => {
                    o.verb("unlock", player_num(who));
                    o.w("this door");
                }
                Unlocked::Fully(x) => {
                    o.w("fully");
                    o.verb("unlock", player_num(who));
                    objects(o, x);
                }
            }
        }
        // "you draw your first or second card each turn": one player, two
        // counts, said once ([draws-nth-or]).
        Event::Or(v) if matches!(&v[..], [Event::DrawsNth { who: a, .. }, Event::DrawsNth { who: b, .. }] if a == b) =>
        {
            let [Event::DrawsNth { who, n }, Event::DrawsNth { n: m, .. }] = &v[..] else {
                unreachable!("matched above");
            };
            player(o, who);
            o.verb("draw", player_num(who));
            o.w(if *who == Player::You { "your" } else { "their" });
            o.w(ordinal_word(*n));
            o.w("or");
            o.w(ordinal_word(*m));
            o.w("card");
            syn::each_turn(o);
        }
        // "you or a permanent you control becomes the target of …": two
        // subjects, one predicate ([you-or-permanent-targeted]).
        Event::Or(v) if matches!(&v[..], [Event::PlayerBecomesTarget { of: Some(a), .. }, Event::BecomesTarget { of: Some(b), .. }] if a == b) =>
        {
            let [Event::PlayerBecomesTarget { who, of: Some(of) }, Event::BecomesTarget { what, .. }] =
                &v[..]
            else {
                unreachable!("matched above");
            };
            if matches!(who, Player::APlayer) && matches!(what.quant, Quant::One) {
                // "a player or permanent": one article over both (Loki).
                o.w("a player or");
                filter(o, &what.filter, Num::Sg);
                o.verb("become", Num::Sg);
            } else {
                player(o, who);
                o.w("or");
                obj_subj(o, what, "become");
            }
            o.w("the target of");
            objects(o, of);
        }
        Event::Or(v) => event_list(o, v),
        Event::Copies { who, what } => {
            player(o, who);
            o.verb("copy", player_num(who));
            objects(o, what);
        }
        Event::Creates { by, what, .. } => {
            match by {
                Actor::Player(p) => {
                    player(o, p);
                    o.verb("create", player_num(p));
                }
                Actor::AnEffect => o.w("an effect creates"),
                Actor::ThatEffect => o.w("it creates"),
                Actor::Passive => {
                    objects(o, what);
                    o.w("are created");
                    return;
                }
            }
            objects(o, what);
        }
        Event::CountersPut { by, counters, on } => {
            match by {
                Some(Actor::Player(p)) => {
                    player(o, p);
                    o.verb("put", player_num(p));
                    counters_phrase(o, counters);
                    o.w("on");
                }
                _ => {
                    counters_phrase(o, counters);
                    o.w(if quant_is_one(&counters.quant) {
                        "is put on"
                    } else {
                        "are put on"
                    });
                }
            }
            objects(o, on);
        }
        Event::CountersRemoved { counters, from } => {
            counters_phrase(o, counters);
            o.w(if quant_is_one(&counters.quant) {
                "is removed from"
            } else {
                "are removed from"
            });
            objects(o, from);
        }
        Event::TappedForMana(x) => {
            obj_subj(o, x, "are");
            o.w("tapped for mana");
        }
        Event::DrawsNth { who, n } => {
            player(o, who);
            o.verb("draw", player_num(who));
            o.w(if *who == Player::You { "your" } else { "their" });
            o.w(ordinal_word(*n));
            o.w("card");
            syn::each_turn(o);
        }
        Event::DrawsExceptFirstInDrawStep(p) => {
            player(o, p);
            o.verb("draw", player_num(p));
            o.w("a card except the first one");
            o.w(if *p == Player::You {
                "you draw in each of your draw steps"
            } else {
                "they draw in each of their draw steps"
            });
        }
        Event::Countered(x) => {
            obj_subj(o, x, "are");
            o.w("countered");
        }
        Event::Counters { by, what } => {
            obj_subj(o, by, "counter");
            objects(o, what);
        }
        Event::Searches { who, zone: z } => {
            player(o, who);
            o.verb("search", player_num(who));
            zone(o, z);
        }
        Event::Taps { who, what } => {
            player(o, who);
            o.verb("tap", player_num(who));
            objects(o, what);
        }
        Event::TapsForMana { who, what } => {
            player(o, who);
            o.verb("tap", player_num(who));
            objects(o, what);
            o.w("for mana");
        }
        Event::While { event: e, cond }
            if matches!(&**e, Event::FirstTimeEachTurn(_))
                && matches!(&**cond, Condition::ItsYourTurn | Condition::TheirTurn) =>
        {
            let Event::FirstTimeEachTurn(inner) = &**e else {
                unreachable!()
            };
            event(o, inner);
            syn::first_time_during_each(o, **cond == Condition::ItsYourTurn);
        }
        Event::While { event: e, cond } => {
            event(o, e);
            match &**cond {
                Condition::ItsYourTurn => o.w("during your turn"),
                Condition::OpponentsTurn => o.w("during an opponent's turn"),
                Condition::TheirTurn => o.w("during their turn"),
                Condition::DuringCombat => o.w("during combat"),
                Condition::InStep(s) => {
                    o.w("during");
                    step(o, s);
                }
                // "attacks while saddled": the attacker, said once.
                Condition::Is { what, filter: f }
                    if matches!(&**e, Event::Attacks(x) if x == what)
                        && f.alts == [vec![Adj::State(State::Saddled)]] =>
                {
                    o.w("while saddled")
                }
                c => {
                    o.w("while");
                    condition(o, c);
                }
            }
        }
        Event::DealsDamageTo { what, to } => {
            obj_subj(o, what, "deal");
            o.w("damage to");
            recipients(o, to);
        }
        Event::BecomesLevel { what, n } => {
            obj_subj(o, what, "become");
            o.w("level");
            syn::number(o, *n);
        }
        Event::AttacksWith { who, what, at } => {
            player(o, who);
            o.verb("attack", player_num(who));
            if let Some(a) = at {
                recipient(o, a);
            }
            o.w("with");
            objects(o, what);
        }
        Event::PlayerAttacks { who, at } => {
            player(o, who);
            o.verb("attack", player_num(who));
            for (i, a) in at.iter().enumerate() {
                if i > 0 {
                    syn::list_conj(o, false);
                }
                recipient(o, a);
            }
        }
        Event::BeginsExtraTurn(p) => {
            player(o, p);
            o.verb("begin", player_num(p));
            o.w("an extra turn");
        }
        Event::NthCounterPutOn { n, kind, on } => {
            o.w("the");
            o.w(ordinal_word(*n));
            counter_kind(o, kind);
            o.w("counter is put on");
            objects(o, on);
        }
        Event::IsAttacked(_) => o.w("enchanted player is attacked"),
        Event::PlayersAttacked(who) => {
            match who {
                Player::AnOpponent => syn::one_or_more_opponents(o),
                _ => o.w("one or more players"),
            }
            o.w("are attacked");
        }
        Event::Puts { who, what, to } => {
            player(o, who);
            o.verb("put", player_num(who));
            objects(o, what);
            put_to(o, to, false, false, &None, false);
        }
        Event::Exiles { who, what } => {
            player(o, who);
            o.verb("exile", player_num(who));
            objects(o, what);
        }
        Event::Reveals { who, what } => {
            player(o, who);
            o.verb("reveal", player_num(who));
            objects(o, what);
        }
        Event::DealsNoncombatDamageTo { what, to } => {
            obj_subj(o, what, "deal");
            o.w("noncombat damage to");
            recipients(o, to);
        }
        Event::FirstTimeEachTurn(e) => {
            event(o, e);
            o.w("for the first time each turn");
        }
        // [damage-at-least]
        Event::DamageAtLeast { n, event: e } => match &**e {
            Event::DealsDamage(what) | Event::DealsDamageTo { what, .. } => {
                obj_subj(o, what, "deal");
                syn::number(o, *n);
                o.w("or more damage");
                if let Event::DealsDamageTo { to, .. } = &**e {
                    o.w("to");
                    recipients(o, to);
                }
            }
            Event::IsDealtDamage(what) => {
                obj_subj(o, what, "are");
                o.w("dealt");
                syn::number(o, *n);
                o.w("or more damage");
            }
            e => event(o, e),
        },
        Event::CausedBy { by, event: e } => {
            objects(o, by);
            o.verb("cause", obj_num(by));
            match &**e {
                Event::Discards { who, what } => {
                    player(o, who);
                    o.w("to discard");
                    objects(o, what);
                }
                e => event(o, e),
            }
        }
        Event::TapsFor { who, what, mana: m } => {
            player(o, who);
            o.verb("tap", player_num(who));
            objects(o, what);
            o.w("for");
            mana(o, m);
        }
        Event::AddsMana {
            who,
            by_ability_of,
            of,
        } => {
            objects(o, by_ability_of);
            o.w("'s ability causes");
            player(o, who);
            o.w("to add one or more mana of");
            palette_named(o, of);
        }
        Event::WasCast(x) => {
            objects(o, x);
            o.w("was cast");
        }
        // Read only in "… this turn", so said in the past.
        Event::LeftUnderControlOf { what, who } => {
            objects(o, what);
            o.w("left the battlefield under");
            whose(o, who);
            o.w("control");
        }
        Event::DealsCombatDamage(x) => {
            obj_subj(o, x, "deal");
            o.w("combat damage");
        }
        Event::Exiled(x) => {
            obj_subj(o, x, "are");
            o.w("exiled");
        }
        Event::ReturnedToHand(x) => {
            obj_subj(o, x, "are");
            o.w("returned to hand");
        }
        Event::AttacksAnyOf { what, to } => {
            obj_subj(o, what, "attack");
            for (i, r) in to.iter().enumerate() {
                if i > 0 {
                    syn::list_conj(o, false);
                }
                recipient(o, r);
            }
        }
        Event::Activates { who, what } => {
            player(o, who);
            o.verb("activate", player_num(who));
            objects(o, what);
        }
        Event::TappedForAtLeast { what, n } => {
            obj_subj(o, what, "are");
            o.w("tapped for");
            syn::number(o, *n);
            o.w("or more mana");
        }
        Event::AndIf { event: e, cond } => {
            would(o, e);
            o.w("and");
            condition(o, cond);
        }
        Event::InterveningIf { event: e, cond } => {
            event(o, e);
            o.w(", if");
            condition(o, cond);
        }
        Event::DrawsOneOrMore(p) => {
            player(o, p);
            o.verb("draw", player_num(p));
            o.w("one or more cards");
        }
        Event::MillsOneOrMore(p) => {
            player(o, p);
            o.verb("mill", player_num(p));
            o.w("one or more cards");
        }
        Event::DrawsByCycling { who, of } => {
            o.w("a cycling ability of");
            objects(o, of);
            o.w("causes");
            player(o, who);
            o.w("to draw a card");
        }
        Event::CastFrom { what, zone: z } => {
            obj_subj(o, what, "are");
            o.w("cast from");
            zone(o, z);
        }
    }
}

/// Whom or what an event is about, rendered first.
#[derive(PartialEq)]
enum Subject<'a> {
    Obj(&'a Objects),
    Player(&'a Player),
}

fn event_subject(e: &Event) -> Option<Subject<'_>> {
    Some(match e {
        Event::Enters { what, .. }
        | Event::Leaves { what, .. }
        | Event::BecomesTarget { what, .. }
        | Event::PutInto { what, .. }
        | Event::DealsDamageTo { what, .. }
        | Event::DealsNoncombatDamageTo { what, .. }
        | Event::BecomesLevel { what, .. }
        | Event::AttacksUnblocked { what, .. }
        | Event::TransformsInto { what, .. } => Subject::Obj(what),
        Event::Dies(x)
        | Event::Attacks(x)
        | Event::AttacksAlone { what: x, .. }
        | Event::Blocks(x)
        | Event::AttacksOrBlocks(x)
        | Event::BecomesBlocked(x)
        | Event::DealsCombatDamageToPlayer(x)
        | Event::DealsCombatDamageTo { what: x, .. }
        | Event::DealsDamage(x)
        | Event::IsDealtDamage(x)
        | Event::IsDealtExcessDamage { what: x, .. }
        | Event::BecomesTapped(x)
        | Event::BecomesCrewed(x)
        | Event::BecomesDesignated { what: x, .. }
        | Event::BecomesUntapped(x)
        | Event::TurnedFaceUp(x)
        | Event::TappedForMana(x)
        | Event::Crews { by: x, .. }
        | Event::Exploits { by: x, .. }
        | Event::Championed { what: x, .. }
        | Event::Counters { by: x, .. }
        | Event::Countered(x) => Subject::Obj(x),
        Event::Casts { who, .. }
        | Event::Copies { who, .. }
        | Event::Activates { who, .. }
        | Event::Sacrifices { who, .. }
        | Event::Discards { who, .. }
        | Event::Cycles { who, .. }
        | Event::DrawsNth { who, .. }
        | Event::Searches { who, .. }
        | Event::TapsForMana { who, .. }
        | Event::Taps { who, .. }
        | Event::TapsFor { who, .. }
        | Event::Puts { who, .. }
        | Event::Exiles { who, .. }
        | Event::Reveals { who, .. }
        | Event::AttacksWith { who, .. }
        | Event::Performs { who, .. }
        | Event::Exerts { who, .. }
        | Event::Creates {
            by: Actor::Player(who),
            ..
        }
        | Event::CountersPut {
            by: Some(Actor::Player(who)),
            ..
        } => Subject::Player(who),
        Event::BecomesMonarch(p)
        | Event::LosesGame(p)
        | Event::CommitsCrime(p)
        | Event::FacesDilemma(p)
        | Event::Expends { who: p, .. }
        | Event::GainsLife(p)
        | Event::PlayerDealtDamage { who: p, .. }
        | Event::PlayersDealtDamage { who: p, .. }
        | Event::PlayerBecomesTarget { who: p, .. }
        | Event::RollsDice { who: p, .. }
        | Event::LosesLife(p)
        | Event::LosesUnspentMana(p)
        | Event::Draws(p)
        | Event::PlaysLand { who: p, .. }
        | Event::Unlocks { who: p, .. }
        | Event::WinsFlip { who: p, .. }
        | Event::LosesControl { who: p, .. }
        | Event::GainsControl { who: p, .. }
        | Event::RingTempts(p)
        | Event::DrawsExceptFirstInDrawStep(p) => Subject::Player(p),
        _ => return None,
    })
}

/// A player's verb that takes an object, for "cast or copy an instant or
/// sorcery spell": the verbs listed, the object said once.
fn verb_on(e: &Event) -> Option<(&Player, &'static str, &Objects)> {
    Some(match e {
        Event::Casts { who, what } => (who, "cast", what),
        Event::Copies { who, what } => (who, "copy", what),
        Event::Sacrifices { who, what } => (who, "sacrifice", what),
        Event::Discards { who, what } => (who, "discard", what),
        Event::Cycles {
            who,
            what: Some(what),
        } => (who, "cycle", what),
        Event::Activates { who, what } => (who, "activate", what),
        Event::Creates {
            by: Actor::Player(who),
            what,
            under: None,
        } => (who, "create", what),
        _ => return None,
    })
}

/// "enters or attacks", "attacks you with two or more creatures, draws
/// their second card each turn, or casts their second spell each turn":
/// a subject said once for several verbs, or several events in full.
fn event_list(o: &mut Out, v: &[Event]) {
    let verbs: Option<Vec<_>> = v.iter().map(verb_on).collect();
    if let Some(vs) = verbs {
        if vs.iter().all(|(w, _, x)| *w == vs[0].0 && *x == vs[0].2) {
            let (who, _, what) = vs[0];
            player(o, who);
            for (i, (_, verb, _)) in vs.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                o.verb(verb, player_num(who));
            }
            objects(o, what);
            return;
        }
    }
    let first = event_subject(&v[0]);
    let shared = first.is_some() && v.iter().all(|e| event_subject(e) == first);
    for (i, e) in v.iter().enumerate() {
        if i > 0 {
            syn::or_sep(o, i, v.len());
        }
        let full = out(|o| event(o, e));
        match (shared, i, &first) {
            (true, 1.., Some(s)) => {
                let said = out(|o| match s {
                    Subject::Obj(x) => objects(o, x),
                    Subject::Player(p) => player(o, p),
                });
                let pred = Out(full.0[said.0.len()..].to_vec());
                syn::subject(o, said, pred.clone(), pred);
            }
            _ => o.add(full),
        }
    }
}

fn enters_rest(o: &mut Out, under: &Option<Player>, state: &Option<State>) {
    if let Some(w) = under {
        o.w("under");
        whose(o, w);
        o.w("control");
    }
    match state {
        Some(State::Untapped) => o.w("untapped"),
        Some(State::Tapped) => o.w("tapped"),
        _ => {}
    }
}

fn quant_is_one(q: &Quant) -> bool {
    matches!(q, Quant::One | Quant::N(Amount::N(1)))
}

fn counters_phrase(o: &mut Out, counters: &Objects) {
    let n = &counters.quant;
    let kind = match &counters.filter.kind {
        Some(Noun::Counter(k)) => k,
        _ => &None,
    };
    let x = Objects {
        quant: n.clone(),
        filter: Filter::default(),
    };
    let num = obj_num(&x);
    match n {
        Quant::One => o.w("a"),
        q => objects(
            o,
            &Objects {
                quant: q.clone(),
                filter: Filter::default(),
            },
        ),
    }
    if let Some(k) = kind {
        counter_kind(o, k);
    }
    o.noun("counter", num);
}

/// What a replacement effect watches for, said with "would".
/// "a source": what "damage would be dealt to" leaves unsaid.
fn a_source() -> Objects {
    Objects {
        quant: Quant::One,
        filter: Filter {
            kind: Some(Noun::Source),
            ..Filter::default()
        },
    }
}

/// The player and past tense of "you've scried", "you've scried or
/// surveilled" ([scried-this-turn]).
fn scried_this_turn(e: &Event) -> Option<(&Player, String)> {
    fn past(e: &Event) -> Option<(&Player, &'static str)> {
        match e {
            Event::Performs { who, action } if action == "scry" => Some((who, "scried")),
            Event::Performs { who, action } if action == "surveil" => Some((who, "surveilled")),
            _ => None,
        }
    }
    match e {
        Event::Or(es) => match &es[..] {
            [a, b] => {
                let ((who, a), (w, b)) = (past(a)?, past(b)?);
                (who == w).then(|| (who, format!("{a} or {b}")))
            }
            _ => None,
        },
        e => past(e).map(|(who, a)| (who, a.to_string())),
    }
}

fn would(o: &mut Out, e: &Event) {
    match e {
        Event::DamageRemovesAllCounters { to, kind } => {
            o.w("damage dealt to");
            objects(o, to);
            o.w("would result in all");
            counter_kind(o, kind);
            o.w("counters on it being removed");
        }
        Event::Creates { by, what, under } => {
            match by {
                Actor::Passive => {
                    objects(o, what);
                    o.w("would be created");
                }
                by => {
                    match by {
                        Actor::Player(p) => player(o, p),
                        Actor::AnEffect => o.w("an effect"),
                        _ => o.w("it"),
                    }
                    o.w("would create");
                    objects(o, what);
                }
            }
            if let Some(w) = under {
                o.w("under");
                whose(o, w);
                o.w("control");
            }
        }
        Event::CountersPut { by, counters, on } => match by {
            Some(by) => {
                match by {
                    Actor::Player(p) => player(o, p),
                    Actor::AnEffect => o.w("an effect"),
                    _ => o.w("it"),
                }
                o.w("would put");
                counters_phrase(o, counters);
                o.w("on");
                objects(o, on);
            }
            None => {
                counters_phrase(o, counters);
                o.w("would be put on");
                objects(o, on);
            }
        },
        Event::Draws(p) => {
            player(o, p);
            o.w("would draw a card");
        }
        Event::Performs { who, action } => {
            player(o, who);
            o.w("would");
            o.w(action);
        }
        Event::DrawsByCycling { who, of } => {
            o.w("a cycling ability of");
            objects(o, of);
            o.w("would cause");
            player(o, who);
            o.w("to draw a card");
        }
        Event::DrawsOneOrMore(p) => {
            player(o, p);
            o.w("would draw one or more cards");
        }
        Event::MillsOneOrMore(p) => {
            player(o, p);
            o.w("would mill one or more cards");
        }
        Event::DrawsExceptFirstInDrawStep(p) => {
            player(o, p);
            o.w("would draw a card except the first one");
            o.w(if *p == Player::You {
                "you draw in each of your draw steps"
            } else {
                "they draw in each of their draw steps"
            });
        }
        Event::GainsLife(p) => {
            player(o, p);
            o.w("would gain life");
        }
        Event::LosesLife(p) => {
            player(o, p);
            o.w("would lose life");
        }
        Event::LosesUnspentMana(p) => {
            player(o, p);
            o.w("would lose unspent mana");
        }
        Event::BeginsExtraTurn(p) => {
            player(o, p);
            o.w("would begin an extra turn");
        }
        Event::Searches { who, zone: z } => {
            player(o, who);
            o.w("would search");
            zone(o, z);
        }
        Event::Dies(x) => {
            objects(o, x);
            o.w("would die");
        }
        Event::PutInto { what, to, from } => {
            objects(o, what);
            o.w("would be put into");
            zone(o, to);
            let from_words = out(|o| {
                o.w("from");
                zone(o, from);
            });
            if *from == Zone::Anywhere {
                syn::from_anywhere(o, from_words);
            } else {
                o.add(from_words);
            }
        }
        Event::Leaves { what, .. } => {
            objects(o, what);
            o.w("would leave the battlefield");
        }
        Event::DealsDamageTo { what, to } | Event::DealsNoncombatDamageTo { what, to } => {
            let noncombat = matches!(e, Event::DealsNoncombatDamageTo { .. });
            let active = out(|o| {
                objects(o, what);
                o.w("would deal");
                if noncombat {
                    o.w("noncombat");
                }
                o.w("damage to");
                recipients(o, to);
            });
            if *what == a_source() {
                let passive = out(|o| {
                    if noncombat {
                        o.w("noncombat");
                    }
                    o.w("damage would be dealt to");
                    recipients(o, to);
                });
                syn::damage_would_be_dealt(o, active, passive);
            } else {
                o.add(active);
            }
        }
        Event::DealsDamage(x) => {
            objects(o, x);
            o.w("would deal damage");
        }
        // [damage-at-least]
        Event::DamageAtLeast { n, event: e } => match &**e {
            Event::DealsDamageTo { what, to } => {
                objects(o, what);
                o.w("would deal");
                syn::number(o, *n);
                o.w("or more damage to");
                recipients(o, to);
            }
            e => would(o, e),
        },
        // [combat-damage-would]
        Event::DealsCombatDamage(x) => {
            objects(o, x);
            o.w("would deal combat damage");
        }
        Event::DealsCombatDamageToPlayer(x) => {
            objects(o, x);
            o.w("would deal combat damage to a player");
        }
        Event::DealsCombatDamageTo { what, to } => {
            objects(o, what);
            o.w("would deal combat damage to");
            recipients(o, std::slice::from_ref(to));
        }
        Event::IsDealtDamage(x) => {
            objects(o, x);
            o.w("would be dealt damage");
        }
        Event::Enters { what, .. } => {
            objects(o, what);
            o.w("would enter");
            syn::the_battlefield(o);
        }
        Event::While { event: e, cond } => {
            would(o, e);
            match &**cond {
                Condition::ItsYourTurn => o.w("during your turn"),
                c => {
                    o.w("while");
                    condition(o, c);
                }
            }
        }
        e => event(o, e),
    }
}

// ---------------------------------------------------------------- conditions

/// A condition names its objects where they are: "if there are seven or
/// more cards in your graveyard".
fn condition(o: &mut Out, c: &Condition) {
    zone_from(false, || condition_said(o, c))
}

fn condition_said(o: &mut Out, c: &Condition) {
    match c {
        Condition::GetsMoreVotes(w) => {
            o.w(w);
            o.w("gets more votes");
        }
        Condition::VoteTied => o.w("the vote is tied"),
        Condition::YouControl(x) => {
            o.w("you control");
            // [differently-named-control]: "five or more lands with different
            // names", which Oracle says "five or more differently named
            // lands".
            if let (Quant::AtLeast(n), [Post::DifferentNames]) = (&x.quant, &x.filter.posts[..]) {
                let spelled = out(|o| objects(o, x));
                let named = out(|o| {
                    amount(o, n);
                    o.w("or more differently named");
                    let mut f = x.filter.clone();
                    f.posts.clear();
                    filter(o, &f, Num::Pl);
                });
                syn::differently_named(o, spelled, named);
            } else {
                objects(o, x);
            }
        }
        Condition::CostHasX(x) => {
            if x.filter.kind == Some(Noun::SpellOrAbility) {
                o.w("that spell's mana cost or that ability's activation cost");
            } else {
                possessive_of(o, x);
                o.w("mana cost");
            }
            o.w("contains");
            o.tok(Tok::Sym("X".into()));
        }
        Condition::YouDontControl(x) => {
            let no = out(|o| {
                o.w("you control no");
                objects(
                    o,
                    &Objects {
                        quant: Quant::Plural,
                        ..x.clone()
                    },
                );
            });
            let dont = out(|o| {
                o.w("you don't control");
                objects(o, x);
            });
            syn::control_no(o, no, dont);
        }
        Condition::ItsYourTurn => o.w("it's your turn"),
        Condition::DoneThisWay { what, how } => {
            objects(o, what);
            syn::passive_be(o, obj_num(what));
            o.w(marked_word(*how));
            o.w("this way");
        }
        Condition::FirstCombatPhase { your_turn } => {
            o.w("it's the first combat phase of");
            o.w(if *your_turn { "your turn" } else { "the turn" });
        }
        Condition::NotYourTurn => o.w("it's not your turn"),
        Condition::OpponentsTurn => o.w("it's an opponent's turn"),
        Condition::TheirTurn => o.w("it's their turn"),
        // "this artifact is tapped" and "… remains tapped" ([remains-tapped]).
        Condition::Is { what, filter: f }
            if f.alts == [vec![Adj::State(State::Tapped)]]
                && f.kind.is_none()
                && f.posts.is_empty()
                && f.or.is_none() =>
        {
            pronoun_or(
                o,
                what,
                // "for as long as it remains tapped" (Braided Net).
                |o| syn::remains(o, out(|o| o.w("it's")), out(|o| o.w("it remains"))),
                |o| {
                    objects(o, what);
                    let is = out(|o| o.verb("are", obj_num(what)));
                    let remains = out(|o| o.verb("remain", obj_num(what)));
                    syn::remains(o, is, remains);
                },
            );
            o.w("tapped");
        }
        // "that card has the chosen name" ([has-chosen-name]).
        Condition::Is { what, filter: f }
            if !is_bare_antecedent(what)
                && f.alts.is_empty()
                && f.kind.is_none()
                && f.posts == [Post::WithChosenName]
                && f.or.is_none() =>
        {
            objects(o, what);
            o.verb("have", obj_num(what));
            o.w("the chosen name");
        }
        // "it doesn't have suspend", "that creature has toxic" ([has-keyword]).
        Condition::Is { what, filter: f }
            if f.alts.is_empty()
                && f.kind.is_none()
                && f.or.is_none()
                && matches!(
                    f.posts.as_slice(),
                    [Post::WithKeyword(_) | Post::WithoutKeyword(_)]
                ) =>
        {
            pronoun_or(o, what, |o| o.w("it"), |o| objects(o, what));
            match &f.posts[0] {
                Post::WithKeyword(k) => {
                    o.verb("have", obj_num(what));
                    o.w(k);
                }
                Post::WithoutKeyword(k) => {
                    o.verb("don't have", obj_num(what));
                    o.w(k);
                }
                _ => unreachable!("matched a keyword post"),
            }
        }
        // "it shares a creature type with this creature" ([shares-type-if]).
        Condition::Is { what, filter: f }
            if f.alts.is_empty()
                && f.kind.is_none()
                && f.or.is_none()
                && matches!(f.posts.as_slice(), [Post::SharesType { with: Some(_), .. }]) =>
        {
            let [Post::SharesType {
                card_type,
                with: Some(x),
            }] = f.posts.as_slice()
            else {
                unreachable!("matched a shares post")
            };
            pronoun_or(o, what, |o| o.w("it"), |o| objects(o, what));
            o.verb("share", obj_num(what));
            syn::shares_a(o);
            o.w(card_type);
            o.w("type with");
            objects(o, x);
        }
        // "if it was dealt damage this turn" (Sold Out) ([was-dealt-damage-if]).
        Condition::Is { what, filter: f }
            if f.alts.is_empty()
                && f.kind.is_none()
                && f.or.is_none()
                && matches!(
                    f.posts.as_slice(),
                    [Post::WasDealtDamageThisTurn { by: None, .. }]
                ) =>
        {
            let [Post::WasDealtDamageThisTurn { combat, .. }] = f.posts.as_slice() else {
                unreachable!("matched a dealt-damage post")
            };
            pronoun_or(o, what, |o| o.w("it"), |o| objects(o, what));
            o.verb("were", obj_num(what));
            o.w("dealt");
            if *combat {
                o.w("combat");
            }
            o.w("damage this turn");
        }
        Condition::Is { what, filter: f } => {
            pronoun_or(
                o,
                what,
                |o| o.w("it's"),
                |o| {
                    objects(o, what);
                    o.verb("are", obj_num(what));
                },
            );
            is_predicate_of(o, f, obj_num(what));
        }
        Condition::WasKicked => {
            syn::cast_self(o);
            o.w("was kicked");
        }
        Condition::YouAttackedThisTurn => o.w("you attacked this turn"),
        Condition::Opponent(c) => match &**c {
            Condition::YouControl(x) => {
                o.w("an opponent controls");
                objects(o, x);
            }
            c => condition(o, c),
        },
        Condition::ControlsNone(p, x) => {
            player(o, p);
            o.verb("control", player_num(p));
            o.w("no");
            objects(
                o,
                &Objects {
                    quant: Quant::Plural,
                    ..x.clone()
                },
            );
        }
        Condition::PlayerControls(p, x) => {
            if *p == Player::APlayer {
                syn::any_player(o);
            } else {
                player(o, p);
            }
            o.verb("control", player_num(p));
            objects(o, x);
        }
        Condition::YouCastIt(what) => {
            o.w("you cast");
            pronoun_or(o, what, syn::it, |o| objects(o, what));
        }
        Condition::YouCastItFrom { what, zone: z } => {
            o.w("you cast");
            pronoun_or(o, what, syn::it, |o| objects(o, what));
            o.w("from");
            zone(o, z);
        }
        Condition::Paired(what) => {
            objects(o, what);
            o.w("is paired with another creature");
        }
        Condition::Not(c) => not_condition(o, c),
        Condition::And(v) => {
            // "If you control a Whale and haven't begun an extra turn this
            // game" (H.M.S. Bounty): "you" said once or again
            // ([not-begun-extra-turn]).
            if let [first, Condition::Not(c)] = &v[..] {
                if let Condition::DidThisGame(e) = &**c {
                    if let Event::BeginsExtraTurn(Player::You) = &**e {
                        condition(o, first);
                        o.w("and");
                        let again = out(|o| not_condition(o, c));
                        let once = out(|o| o.w("haven't begun an extra turn this game"));
                        return syn::subject_said_once(o, again, once);
                    }
                }
            }
            // "If ~ and a creature named Phyrexian Dragon Engine are
            // attacking, and you both own and control them" ([meld-attacking]).
            if let [Condition::Is { what: a, filter: f }, Condition::OwnAndControl(both)] = &v[..] {
                let attacking = Adj::State(State::Attacking);
                if let [a2, b] = &both[..] {
                    if a == a2
                        && f.alts == vec![vec![attacking.clone()]]
                        && f.kind.is_none()
                        && f.posts.is_empty()
                        && !b.filter.alts.is_empty()
                        && b.filter.alts.iter().all(|alt| alt.contains(&attacking))
                    {
                        let mut named = b.clone();
                        for alt in &mut named.filter.alts {
                            alt.retain(|j| *j != attacking);
                        }
                        objects(o, a);
                        o.w("and");
                        objects(o, &named);
                        o.w("are attacking");
                        o.w(",");
                        o.w("and you both own and control them");
                        return;
                    }
                }
            }
            // "you've cast both a creature spell and a noncreature spell this
            // turn" ([cast-both]).
            if let [Condition::DidThisTurn(a), Condition::DidThisTurn(b)] = &v[..] {
                if let (Event::Casts { who, what: x }, Event::Casts { who: who2, what: y }) =
                    (&**a, &**b)
                {
                    if who == who2 {
                        if *who == Player::You {
                            syn::you_have_cast(o);
                        } else {
                            player(o, who);
                            syn::has_cast(o);
                        }
                        o.w("both");
                        objects(o, x);
                        o.w("and");
                        objects(o, y);
                        o.w("this turn");
                        return;
                    }
                }
            }
            // "a Pirate and a Vehicle attacked this combat" ([attacked-each]).
            if let [Condition::Attacked {
                what: a,
                this_combat: t1,
            }, Condition::Attacked {
                what: b,
                this_combat: t2,
            }] = &v[..]
            {
                if t1 == t2 {
                    objects(o, a);
                    o.w("and");
                    objects(o, b);
                    o.w("attacked");
                    o.w(if *t1 { "this combat" } else { "this turn" });
                    return;
                }
            }
            // "this card is exiled with an egg counter on it" (Darigaaz
            // Reincarnated): in exile, with the counter ([exiled-with-counter]).
            if let [c @ Condition::In {
                what: a,
                zone: Zone::Exile,
            }, Condition::HasCounter {
                what: b,
                kind: Some(k),
            }] = &v[..]
            {
                if a == b {
                    let with = out(|o| {
                        objects(o, a);
                        o.verb("are exiled", obj_num(a));
                        o.w("with a");
                        counter_kind(o, k);
                        o.w("counter on");
                        syn::it(o);
                    });
                    let full = out(|o| {
                        condition(o, c);
                        o.w("and");
                        condition(o, &v[1]);
                    });
                    syn::exiled_with_counter(o, with, full);
                    return;
                }
            }
            if v.iter().all(|c| matches!(c, Condition::YouControl(_))) {
                o.w("you control");
                for (i, c) in v.iter().enumerate() {
                    if i > 0 {
                        o.w("and");
                    }
                    if let Condition::YouControl(x) = c {
                        objects(o, x);
                    }
                }
                return;
            }
            // "enchanted creature is white and untapped": one subject said
            // once for both predicates.
            if let [Condition::Is { what: a, filter: f }, Condition::Is { what: b, filter: g }] =
                &v[..]
            {
                if a == b {
                    let said = out(|o| {
                        objects(o, a);
                        o.verb("are", obj_num(a));
                        filter(o, f, Num::Sg);
                        o.w("and");
                        filter(o, g, Num::Sg);
                    });
                    let full = out(|o| {
                        condition(o, &v[0]);
                        o.w("and");
                        condition(o, &v[1]);
                    });
                    syn::said_again(o, said, full);
                    return;
                }
            }
            for (i, c) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                condition(o, c);
            }
        }
        Condition::HasCounter { what, kind } => {
            objects(o, what);
            o.verb("have", obj_num(what));
            match kind {
                Some(k) => {
                    // "has a loyalty counter on it", "has one or more
                    // loyalty counters on him".
                    let a = out(|o| {
                        o.w("a");
                        counter_kind(o, k);
                        o.w("counter");
                    });
                    let more = out(|o| {
                        o.w("one or more");
                        counter_kind(o, k);
                        o.w("counters");
                    });
                    syn::a_counter(o, a, more);
                    o.w("on");
                    syn::it(o);
                }
                // "has counters on it", "has a counter on it" (Demon Wall):
                // one of any kind ([has-a-counter]).
                None => {
                    syn::a_counter(o, out(|o| o.w("counters")), out(|o| o.w("a counter")));
                    o.w("on it");
                }
            }
        }
        Condition::In {
            what,
            zone: Zone::Exile,
        } => {
            // "if this card is exiled" (Senu) and "if it remains exiled"
            // say the same: it is in exile now ([is-exiled]). "while it's
            // exiled" (Aeon Chronicler) is the card said again by pronoun.
            let named = |o: &mut Out| {
                objects(o, what);
                let is = out(|o| o.verb("are exiled", obj_num(what)));
                let remains = out(|o| o.verb("remain exiled", obj_num(what)));
                syn::remains(o, remains, is);
            };
            pronoun_or(
                o,
                what,
                |o| {
                    let its = out(|o| o.w("it's exiled"));
                    let said = out(named);
                    syn::remains(o, said, its);
                },
                named,
            );
        }
        Condition::In {
            what,
            zone: Zone::Battlefield,
        } if !is_bare_antecedent(what) => {
            // "this creature remains on the battlefield": a permanent that
            // leaves is a new object (CR 400.7), so being on it is remaining.
            pronoun_or(
                o,
                what,
                |o| o.w("it's"),
                |o| {
                    objects(o, what);
                    let is = out(|o| o.verb("are", obj_num(what)));
                    let remains = out(|o| o.verb("remain", obj_num(what)));
                    syn::remains(o, is, remains);
                },
            );
            o.w("on the battlefield");
        }
        Condition::In { what, zone: z } => {
            pronoun_or(
                o,
                what,
                |o| o.w("it's"),
                |o| {
                    objects(o, what);
                    o.verb("are", obj_num(what));
                },
            );
            // "as long as this card is on the stack" (Kaervek's Torch).
            o.w(if matches!(z, Zone::Battlefield | Zone::Stack) {
                "on"
            } else {
                "in"
            });
            zone(o, z);
        }
        Condition::YouAreStartingPlayer => o.w("you're the starting player"),
        // [first-time-this-turn]
        Condition::FirstTimeThisTurn(e) => {
            o.w("it's the first time");
            match &**e {
                Event::BecomesTapped(what) => obj_subj(o, what, "have become tapped"),
                Event::CountersPut { counters, on, .. } => {
                    if let Some(Noun::Counter(Some(k))) = &counters.filter.kind {
                        counter_kind(o, k);
                    }
                    o.w("counters have been put on");
                    objects(o, on);
                }
                e => event(o, e),
            }
            o.w("this turn");
        }
        Condition::DidThisTurn(e) => match &**e {
            // "if an Assassin crewed it this turn" (Adrestia) ([crewed-it]).
            Event::Crews { by, what, saddle } => {
                objects(o, by);
                o.w(if *saddle { "saddled" } else { "crewed" });
                objects(o, what);
                o.w("this turn");
            }
            // "if you cycled two or more cards this turn".
            Event::Cycles {
                who,
                what: Some(what),
            } => {
                player(o, who);
                syn::did_tense(o, "cycled", out(|o| o.verb("cycle", player_num(who))));
                objects(o, what);
                o.w("this turn");
            }
            Event::Dies(x) => {
                let said = out(|o| {
                    objects(o, x);
                    o.w("died this turn");
                });
                match x.filter.posts.split_last() {
                    Some((Post::Controller(who @ (Player::You | Player::AnOpponent)), rest)) => {
                        let mut without = x.clone();
                        without.filter.posts = rest.to_vec();
                        let under = out(|o| {
                            objects(o, &without);
                            o.w("died under");
                            whose(o, who);
                            o.w("control this turn");
                        });
                        syn::died_under(o, said, under);
                    }
                    _ => o.add(said),
                }
            }
            Event::Leaves {
                what,
                from: Zone::Battlefield,
            } => {
                objects(o, what);
                o.w("left the battlefield this turn");
            }
            // "if you put a counter on a creature this turn", "as long as
            // you've put one or more +1/+1 counters on ~ this turn": "put"
            // is its own past tense ([put-counters-this-turn]).
            Event::CountersPut {
                by: Some(Actor::Player(Player::You)),
                counters,
                on,
            } => {
                syn::did_this_turn(o, true, "put");
                counters_phrase(o, counters);
                o.w("on");
                objects(o, on);
                o.w("this turn");
            }
            e @ Event::CountersPut {
                by: Some(Actor::Player(_)),
                ..
            } => {
                event(o, e);
                o.w("this turn");
            }
            // "you've sacrificed an artifact this turn" ([sacrificed-this-turn]).
            Event::Sacrifices {
                who: Player::You,
                what,
            } => {
                syn::did_this_turn(o, true, "sacrificed");
                objects(o, what);
                o.w("this turn");
            }
            Event::Sacrifices { who, what } => {
                player(o, who);
                syn::did_tense(
                    o,
                    "sacrificed",
                    out(|o| o.verb("sacrifice", player_num(who))),
                );
                objects(o, what);
                o.w("this turn");
            }
            // "you've activated a loyalty ability this turn"
            // ([activated-this-turn]).
            Event::Activates {
                who: Player::You,
                what,
            } => {
                syn::did_this_turn(o, true, "activated");
                objects(o, what);
                o.w("this turn");
            }
            Event::Activates { who, what } => {
                player(o, who);
                syn::did_tense(o, "activated", out(|o| o.verb("activate", player_num(who))));
                objects(o, what);
                o.w("this turn");
            }
            // "you've discarded a card this turn", "an opponent discarded a
            // card this turn" ([discarded-this-turn]).
            Event::Discards {
                who: Player::You,
                what,
            } => {
                syn::did_this_turn(o, true, "discarded");
                objects(o, what);
                o.w("this turn");
            }
            Event::Discards { who, what } => {
                player(o, who);
                syn::did_tense(o, "discarded", out(|o| o.verb("discard", player_num(who))));
                objects(o, what);
                o.w("this turn");
            }
            Event::Leaves { what, from } => {
                objects(o, what);
                o.w("left");
                zone(o, from);
                o.w("this turn");
            }
            // "you descended this turn" ([descended]).
            Event::PutInto {
                what,
                to: Zone::Graveyard(who),
                from: Zone::Anywhere,
            } if **e == descended(who.clone()) => {
                let spelled = out(|o| {
                    objects(o, what);
                    syn::was_or_were(o);
                    o.w("put into");
                    zone(o, &Zone::Graveyard(who.clone()));
                    o.w("from anywhere this turn");
                });
                let said = out(|o| {
                    player(o, who);
                    o.w("descended this turn");
                });
                syn::descended(o, spelled, said);
            }
            // "one or more cards were put into exile this turn".
            Event::PutInto { what, to, from } => {
                objects(o, what);
                syn::was_or_were(o);
                o.w("put into");
                zone(o, to);
                if *from == Zone::Anywhere {
                    syn::from_anywhere(o, out(|o| o.w("from anywhere")));
                } else {
                    o.w("from");
                    zone(o, from);
                }
                o.w("this turn");
            }
            Event::CastUsing { what, keyword } if keyword == "warp" => {
                objects(o, what);
                o.w("was warped this turn");
            }
            Event::Creates { what, .. } => {
                o.w("you created");
                objects(o, what);
                o.w("this turn");
            }
            Event::Casts { who, what } => {
                if *who == Player::You {
                    syn::you_have_cast(o);
                } else {
                    player(o, who);
                    syn::has_cast(o);
                }
                objects(o, what);
                o.w("this turn");
            }
            // "you had a land enter the battlefield under your control this
            // turn".
            Event::Enters {
                what,
                under: Some(Player::You),
                ..
            } => {
                let had = out(|o| {
                    o.w("you had");
                    objects(o, what);
                    o.w("enter the battlefield under your control this turn");
                });
                let entered = out(|o| {
                    objects(o, what);
                    o.w("entered the battlefield under your control this turn");
                });
                syn::had_enter(o, had, entered);
            }
            // "this land entered this turn", "a creature entered the
            // battlefield under an opponent's control this turn".
            Event::Enters { what, under, .. } => {
                objects(o, what);
                o.w("entered");
                match under {
                    Some(w) => {
                        o.w("the battlefield under");
                        whose(o, w);
                        o.w("control");
                    }
                    None => syn::the_battlefield(o),
                }
                o.w("this turn");
            }
            // "you gained life this turn", "an opponent searched their
            // library this turn".
            Event::GainsLife(who) => {
                player(o, who);
                syn::did_tense(o, "gained", out(|o| o.verb("gain", player_num(who))));
                o.w("life this turn");
            }
            // "an opponent was dealt damage this turn", "… has been dealt
            // noncombat damage this turn".
            Event::PlayerDealtDamage { who, damage } => {
                player(o, who);
                let pl = player_num(who) == Num::Pl;
                syn::perfect(
                    o,
                    out(|o| o.w(if pl { "were dealt" } else { "was dealt" })),
                    out(|o| {
                        o.w(if pl {
                            "have been dealt"
                        } else {
                            "has been dealt"
                        })
                    }),
                );
                damage_kind(o, *damage);
                o.w("this turn");
            }
            // "an opponent was dealt combat damage by a legendary creature
            // this turn" ([dealt-combat-damage-by]).
            Event::DealsCombatDamageToPlayer(what)
            | Event::DealsCombatDamageTo {
                what,
                to: Recipient::Player(_),
            } => {
                let who = match &**e {
                    Event::DealsCombatDamageTo {
                        to: Recipient::Player(w),
                        ..
                    } => w.clone(),
                    _ => Player::APlayer,
                };
                player(o, &who);
                o.w(if player_num(&who) == Num::Pl {
                    "were dealt"
                } else {
                    "was dealt"
                });
                o.w("combat damage by");
                objects(o, what);
                o.w("this turn");
            }
            Event::LosesLife(who) => {
                player(o, who);
                syn::did_tense(o, "lost", out(|o| o.verb("lose", player_num(who))));
                o.w("life this turn");
            }
            // "you've faced a dilemma this turn", "you've committed a crime
            // this turn" ([faces-dilemma]).
            Event::FacesDilemma(who) | Event::CommitsCrime(who) => {
                let past = if matches!(&**e, Event::FacesDilemma(_)) {
                    "faced a dilemma"
                } else {
                    "committed a crime"
                };
                let you = *who == Player::You;
                if !you {
                    player(o, who);
                }
                syn::did_this_turn(o, you, past);
                o.w("this turn");
            }
            // "you've scried or surveilled this turn" ([scried-this-turn]).
            e if scried_this_turn(e).is_some() => {
                if let Some((who, past)) = scried_this_turn(e) {
                    let you = *who == Player::You;
                    if !you {
                        player(o, who);
                    }
                    syn::did_this_turn(o, you, &past);
                    o.w("this turn");
                }
            }
            Event::Searches { who, zone: z } => {
                player(o, who);
                syn::did_tense(o, "searched", out(|o| o.verb("search", player_num(who))));
                zone(o, z);
                o.w("this turn");
            }
            Event::PlaysLand { who, what } => {
                let played = out(|o| {
                    player(o, who);
                    syn::did_tense(o, "played", out(|o| o.verb("play", player_num(who))));
                });
                if *who == Player::You {
                    syn::you_have_played(o, played);
                } else {
                    o.add(played);
                }
                objects(o, what);
                o.w("this turn");
            }
            e => {
                event(o, e);
                o.w("this turn");
            }
        },
        // [did-last-turn]
        Condition::DidLastTurn(e) => {
            match &**e {
                Event::GainsLife(who) => {
                    player(o, who);
                    o.w("gained life");
                }
                Event::LosesLife(who) => {
                    player(o, who);
                    o.w("lost life");
                }
                Event::PlayerDealtDamage { who, damage } => {
                    player(o, who);
                    o.w(if player_num(who) == Num::Pl {
                        "were dealt"
                    } else {
                        "was dealt"
                    });
                    damage_kind(o, *damage);
                }
                // "a player cast two or more spells last turn".
                Event::Casts { who, what } => {
                    player(o, who);
                    o.w("cast");
                    objects(o, what);
                }
                // Never built ([did-last-turn]); said as the event's own
                // turn so the round trip fails where it would be.
                other => condition(o, &Condition::DidThisTurn(Box::new(other.clone()))),
            }
            o.w("last turn");
        }
        Condition::Total { what, cmp } => {
            objects(o, what);
            o.w("have total");
            compare_words(o, cmp);
        }
        Condition::ControlsMore { who, what, than } => {
            player(o, who);
            o.verb("control", player_num(who));
            o.w("more");
            filter(o, what, Num::Pl);
            o.w("than");
            player(o, than);
        }
        Condition::AsYouCastIt(c) => {
            // "you revealed a Dragon card or controlled a Dragon as you
            // cast this spell": the cast is the way ([revealed-as-you-cast]).
            if let Condition::Or(v) = &**c {
                if let [Condition::ThisWay(e), Condition::Past(had)] = &v[..] {
                    if let (
                        Event::Reveals {
                            who: Player::You,
                            what,
                        },
                        Condition::YouControl(y),
                    ) = (&**e, &**had)
                    {
                        o.w("you revealed");
                        objects(o, what);
                        o.w("or controlled");
                        objects(o, y);
                        o.w("as you cast this spell");
                        return;
                    }
                }
            }
            condition(o, c);
            o.w("as you cast this spell");
        }
        Condition::Cant(who) => {
            player(o, who);
            o.w("can't");
        }
        Condition::ThisWay(e) => match &**e {
            Event::Draws(Player::You) => o.w("you draw a card this way"),
            Event::WasCast(x) => {
                objects(o, x);
                o.w("was cast this way");
            }
            Event::Sacrifices { who, what } => {
                player(o, who);
                syn::did_tense(
                    o,
                    "sacrificed",
                    out(|o| o.verb("sacrifice", player_num(who))),
                );
                objects(o, what);
                o.w("this way");
            }
            // "If you discarded a card this way" (Fanatic of the Harrowing)
            // ([discarded-this-turn]).
            Event::Discards { who, what } => {
                player(o, who);
                syn::did_tense(o, "discarded", out(|o| o.verb("discard", player_num(who))));
                objects(o, what);
                o.w("this way");
            }
            // "you exiled four or more cards this way".
            Event::Exiles { who, what } => {
                player(o, who);
                syn::did_tense(o, "exiled", out(|o| o.verb("exile", player_num(who))));
                objects(o, what);
                o.w("this way");
            }
            // "you revealed a Soldier card this way".
            Event::Reveals { who, what } => {
                player(o, who);
                syn::did_tense(o, "revealed", out(|o| o.verb("reveal", player_num(who))));
                objects(o, what);
                o.w("this way");
            }
            Event::LosesLife(who) => {
                player(o, who);
                o.w("lost life this way");
            }
            // "You may cast this card from your graveyard. If you do, …"
            // ([if-you-do-cast-this-way]).
            Event::Casts {
                who: Player::You,
                what,
            } if what.quant == Quant::SelfRef => {
                let full = out(|o| {
                    event(o, e);
                    o.w("this way");
                });
                syn::if_you_do_cast_this_way(o, full);
            }
            e => {
                event(o, e);
                o.w("this way");
            }
        },
        // [full-party].
        Condition::AmountIs {
            n: Amount::PartySize(Player::You),
            op: Op::Eq,
            value: Amount::N(4),
        } => {
            let spelled =
                out(|o| amount_is(o, &Amount::PartySize(Player::You), Op::Eq, &Amount::N(4)));
            syn::full_party(o, spelled);
        }
        // "you have six or more unspent mana" ([unspent-mana-becomes]).
        Condition::AmountIs {
            n: Amount::UnspentMana { who, color },
            op: Op::Ge,
            value: Amount::N(k),
        } => {
            player(o, who);
            o.verb("have", player_num(who));
            syn::number(o, *k);
            o.w("or more unspent");
            if let Some(c) = color {
                o.w(color_name(*c));
            }
            o.w("mana");
        }
        Condition::AmountIs { n, op, value } => amount_is(o, n, *op, value),
        // "it has an even number of counters on it" ([amount-parity]).
        Condition::AmountParity { n, parity } => {
            let on = match n {
                Amount::CountOf(c) => c.filter.posts.iter().find_map(|q| match q {
                    Post::On(x) => Some(x),
                    _ => None,
                }),
                _ => None,
            };
            let word = match parity {
                Parity::Odd => "odd",
                Parity::Even => "even",
            };
            if let Some(x) = on {
                pronoun_or(o, x, syn::it, |o| objects(o, x));
                o.verb("have", obj_num(x));
                o.w("an");
                o.w(word);
                o.w("number of counters on");
                syn::it(o);
            } else {
                amount(o, n);
                o.w("is");
                o.w(word);
            }
        }
        Condition::SameName { what, as_any_of } => {
            objects(o, what);
            o.verb("have", obj_num(what));
            o.w("the same name as");
            for (i, x) in as_any_of.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                objects(o, x);
            }
        }
        Condition::CastFrom { what, zone: z } => {
            objects(o, what);
            o.w("was cast from");
            zone(o, z);
        }
        Condition::AttackedWithThisTurn(x) => {
            o.w("you attacked with");
            objects(o, x);
            o.w("this turn");
        }
        Condition::AttackedWithThisCombat(x) => {
            o.w("you attacked with");
            objects(o, x);
            o.w("this combat");
        }
        Condition::GiftPromised => o.w("the gift was promised"),
        Condition::TargetsStillLegal => {
            o.w("both targets are still legal as this ability resolves")
        }
        Condition::CastDuring(s) => {
            o.w("you cast this spell during");
            step(o, s);
        }
        Condition::Searching { who, zone: z } => {
            if *who == Player::That {
                o.w("they're");
            } else {
                player(o, who);
                o.verb("are", player_num(who));
            }
            o.w("searching");
            if let Zone::Library(w) = z {
                whose(o, w);
            }
            o.noun("library", player_num(who));
        }
        Condition::AttachedTo { what, to } => {
            objects(o, what);
            o.verb("are", obj_num(what));
            o.w("attached to");
            objects(o, to);
        }
        Condition::YourNthTurn(v) => {
            o.w("it's your");
            for (i, n) in v.iter().enumerate() {
                list_sep(o, i, v.len(), "or");
                o.w(ordinal_word(*n));
            }
            o.w("turn of the game");
        }
        Condition::DuringCombat => o.w("it's the combat phase"),
        Condition::Before(_)
        | Condition::After(_)
        | Condition::BeforeThisCombat(_)
        | Condition::AfterThisCombat(_) => {
            o.w("it's");
            window(o, c, false);
        }
        Condition::YouWereAttackedThisStep => o.w("you've been attacked this step"),
        Condition::InStep(s) => {
            o.w("it's");
            step(o, s);
        }
        Condition::NoManaSpentToCast(x) => {
            o.w("no mana was spent to cast");
            objects(o, x);
        }
        Condition::ManaFromSpent { from, on } => {
            o.w("mana from");
            objects(o, from);
            o.w("was spent to");
            match on {
                SpentFor::ThisAbility => o.w("activate this ability"),
                SpentFor::Cast(x) => {
                    o.w("cast");
                    objects(o, x);
                }
                SpentFor::CastOrActivate(x) => {
                    o.w("cast");
                    objects(o, x);
                    o.w("or activate");
                    objects(o, x);
                }
            }
        }
        Condition::WasBargained => syn::bargained(o),
        Condition::EvidenceCollected => o.w("evidence was collected"),
        Condition::Past(c) => past(o, c),
        // [no-cards-in-hand]
        Condition::PlayerHas {
            who,
            op: Op::Le,
            n: 0,
            what: Holding::CardsInHand,
        } => {
            player(o, who);
            o.verb("have", player_num(who));
            o.w("no cards in hand");
        }
        Condition::PlayerHas { who, op, n, what } => {
            player(o, who);
            o.verb("have", player_num(who));
            // Life is a mass noun, cards are counted.
            let fewer = if *what == Holding::Life {
                "less"
            } else {
                "fewer"
            };
            match op {
                Op::Ge => syn::number(o, *n),
                Op::Le => syn::number(o, *n),
                Op::Eq => {
                    o.w("exactly");
                    syn::number(o, *n);
                }
                Op::Lt => {
                    o.w(fewer);
                    o.w("than");
                    syn::number(o, *n);
                }
                Op::Gt => {
                    o.w("more than");
                    syn::number(o, *n);
                }
            }
            match op {
                Op::Ge => o.w("or more"),
                Op::Le => {
                    o.w("or");
                    o.w(fewer);
                }
                Op::Eq | Op::Lt | Op::Gt => {}
            }
            // "cards in their graveyard": the zone is the subject's own.
            match what {
                Holding::Life => o.w("life"),
                Holding::CardsInHand => {
                    o.w("cards in");
                    syn::own(o, who);
                    o.w("hand");
                }
                Holding::CardsInGraveyard => {
                    o.w("cards in");
                    o.w(if *who == Player::You { "your" } else { "their" });
                    o.w("graveyard");
                }
                Holding::Opponents => o.w("opponents"),
                Holding::Counters(k) => counters_held(o, k),
            }
        }
        // "the two spells have the same mana value" (Powerbalance).
        Condition::Has { what, cmp }
            if matches!(
                what.quant,
                Quant::Unresolved(Hint::Antecedent) | Quant::Unresolved(Hint::ClauseObject)
            ) && what.filter.kind == Some(Noun::Card)
                && cmp.stat == Stat::ManaValue
                && cmp.op == Op::Eq
                && matches!(&cmp.value, Amount::ManaValueOf(x) if matches!(x.quant, Quant::Unresolved(Hint::Triggering) | Quant::Unresolved(Hint::Antecedent))
                    && x.filter.kind == Some(Noun::Spell)) =>
        {
            o.w("the two spells have the same mana value");
        }
        Condition::Has { what, cmp } => {
            objects(o, what);
            o.verb("have", obj_num(what));
            compare_words(o, cmp);
        }
        Condition::ManaSpent { mana: m, what } => {
            let color = match m.0.first().map(String::as_str) {
                Some("W") => Some("white"),
                Some("U") => Some("blue"),
                Some("B") => Some("black"),
                Some("R") => Some("red"),
                Some("G") => Some("green"),
                Some("C") => Some("colorless"),
                _ => None,
            };
            match color {
                Some(c) if m.0.len() >= 2 && m.0.iter().all(|s| *s == m.0[0]) => {
                    let n = m.0.len() as u32;
                    syn::mana_of_one_color(o, out(|o| mana(o, m)), c, n);
                }
                _ => mana(o, m),
            }
            o.w("was spent to cast");
            objects(o, what);
        }
        Condition::IsMonarch(Player::You) => o.w("you're the monarch"),
        Condition::IsMonarch(p) => {
            player(o, p);
            o.verb("is", player_num(p));
            o.w("the monarch");
        }
        Condition::CompletedDungeon(Player::You) => o.w("you've completed a dungeon"),
        Condition::CompletedDungeon(p) => {
            player(o, p);
            o.verb("have", player_num(p));
            o.w("completed a dungeon");
        }
        Condition::HasInitiative(p) => {
            player(o, p);
            o.verb("have", player_num(p));
            o.w("the initiative");
        }
        Condition::NoMonarch => o.w("there is no monarch"),
        Condition::TimeOfDay(None) => o.w("it's neither day nor night"),
        Condition::TributeNotPaid => o.w("tribute wasn't paid"),
        Condition::TimeOfDay(Some(DayNight::Day)) => o.w("it's day"),
        Condition::TimeOfDay(Some(DayNight::Night)) => o.w("it's night"),
        Condition::CitysBlessing(p) => {
            player(o, p);
            o.verb("have", player_num(p));
            o.w("the city's blessing");
        }
        Condition::Beheld(x) => {
            objects(o, x);
            o.w("was beheld");
        }
        Condition::EnduringStory(p) => {
            player(o, p);
            o.verb("have", player_num(p));
            o.w("an enduring story");
        }
        Condition::CastUsing { what, keyword } => {
            objects(o, what);
            o.w("was cast using");
            o.w(keyword);
        }
        Condition::MaxSpeed(p) => {
            player(o, p);
            o.verb("have", player_num(p));
            o.w("max speed");
        }
        Condition::ZoneHasCards { zone: z, op, n } => {
            zone(o, z);
            o.w("has");
            syn::number(o, *n);
            o.w(if *op == Op::Ge { "or more" } else { "or fewer" });
            o.w("cards in it");
        }
        Condition::NthSpellThisTurn {
            what,
            n,
            spell,
            who,
        } => {
            pronoun_or(o, what, |o| o.w("it's"), |o| obj_subj(o, what, "are"));
            o.w("the");
            o.w(ordinal_word(*n));
            filter(o, spell, Num::Sg);
            player(o, who);
            o.verb("cast", player_num(who));
            o.w("this turn");
        }
        Condition::Targets { what, target } => {
            obj_subj(o, what, "target");
            objects(o, target);
        }
        Condition::NthResolution(n) => {
            let full = out(|o| {
                o.w("this is the");
                o.w(ordinal_word(*n));
                o.w("time this ability has resolved this turn");
            });
            let short = out(|o| {
                o.w("it's the");
                o.w(ordinal_word(*n));
                o.w("time");
            });
            syn::resolved_again(o, full, short);
        }
        Condition::CostPaid(m) => {
            o.w("the");
            mana(o, m);
            o.w("cost was paid");
        }
        Condition::AdditionalCostPaid => o.w("this spell's additional cost was paid"),
        Condition::KeywordCostPaid(k) => {
            syn::this_cards(o);
            o.w(k);
            o.w("cost was paid");
        }
        Condition::FaceDown(x) => {
            obj_subj(o, x, "are");
            o.w("face down");
        }
        Condition::WonClash => o.w("you win"),
        Condition::WonFlip(won) => o.w(if *won {
            "you win the flip"
        } else {
            "you lose the flip"
        }),
        Condition::KickedWith(m) => {
            o.w("it was kicked with its");
            mana(o, m);
            o.w("kicker");
        }
        // Eminence ([in-command-zone-or-battlefield]).
        Condition::Or(v) if matches!(&v[..], [Condition::In { what: a, zone: Zone::CommandZone }, Condition::In { what: b, zone: Zone::Battlefield }] if a == b) => {
            if let [Condition::In { what, .. }, _] = &v[..] {
                objects(o, what);
                o.verb("are", obj_num(what));
                o.w("in the command zone or on the battlefield");
            }
        }
        // [greater-power-or-toughness]
        Condition::Or(v) if greater_power_or_toughness(v).is_some() => {
            let (a, b) = greater_power_or_toughness(v).expect("the guard");
            let full = out(|o| {
                for (i, c) in v.iter().enumerate() {
                    if i > 0 {
                        syn::or_if(o);
                    }
                    condition(o, c);
                }
            });
            let short = out(|o| {
                objects(o, a);
                o.verb("has", obj_num(a));
                o.w("greater power or toughness than");
                objects(o, b);
            });
            syn::greater_power_or_toughness(o, full, short);
        }
        Condition::Or(v) => {
            // "it entered from your library or was cast from your library":
            // one subject, said once.
            for (i, c) in v.iter().enumerate() {
                if i > 0 {
                    syn::or_if(o);
                }
                let full = out(|o| condition(o, c));
                match (i, c) {
                    (1.., Condition::CastFrom { what, zone: z }) => {
                        let said = out(|o| objects(o, what));
                        let pred = out(|o| {
                            o.w("was cast from");
                            zone(o, z);
                        });
                        syn::subject(o, said, pred.clone(), pred);
                    }
                    _ => o.add(full),
                }
            }
        }
        Condition::Entered { what, from, under } => {
            objects(o, what);
            o.w("entered");
            if let Some(z) = from {
                o.w("from");
                zone(o, z);
            }
            if let Some(w) = under {
                o.w("under");
                whose(o, w);
                o.w("control");
            }
        }
        Condition::WasCast(x) => {
            objects(o, x);
            o.w("was cast");
        }
        Condition::Protects { who, what } => {
            player(o, who);
            o.w(if matches!(who, Player::You) {
                "protect"
            } else {
                "protects"
            });
            objects(o, what);
        }
        Condition::WasCycled(x) => {
            objects(o, x);
            o.w("was cycled");
        }
        Condition::Escaped(x) => {
            objects(o, x);
            o.w("escaped");
        }
        Condition::Attacked { what, this_combat } => {
            objects(o, what);
            o.w("attacked");
            o.w(if *this_combat {
                "this combat"
            } else {
                "this turn"
            });
        }
        Condition::AttackedOrBlocked { what, this_combat } => {
            objects(o, what);
            o.w("attacked or blocked");
            o.w(if *this_combat {
                "this combat"
            } else {
                "this turn"
            });
        }
        Condition::ThereAre(v) => {
            // The zone each is in is said once, after the last.
            syn::there_is(o);
            for (i, x) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                if i + 1 < v.len() {
                    let mut bare = x.clone();
                    bare.filter.posts.pop();
                    objects(o, &bare);
                } else {
                    objects(o, x);
                }
            }
        }
        Condition::OwnAndControl(v) => {
            o.w("you both own and control");
            for (i, x) in v.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                objects(o, x);
            }
        }
        Condition::DamagePreventedThisWay => o.w("damage is prevented this way"),
        Condition::ExcessDamageDealt(to) => {
            o.w("excess damage was dealt");
            if let Some(x) = to {
                o.w("to");
                objects(o, x);
            }
            o.w("this way");
        }
        // [most-life]: the parser reads only "you" and life.
        Condition::HasMost { who, what, or_tied } => {
            player(o, who);
            o.verb("have", player_num(who));
            let noun = match what {
                Holding::Life => "life",
                Holding::CardsInHand => "cards in hand",
                Holding::CardsInGraveyard => "cards in their graveyard",
                Holding::Opponents => "opponents",
                Holding::Counters(_) => "counters",
            };
            o.w("the most");
            o.w(noun);
            if *or_tied {
                o.w("or");
                o.verb("are", player_num(who));
                o.w("tied for most");
                o.w(noun);
            }
        }
        Condition::HasMore { who, what, than } => {
            if *who == Player::That && matches!(than, Player::AnotherOpponentThan(_)) {
                syn::that_opponent(o);
            } else {
                player(o, who);
            }
            o.verb("have", player_num(who));
            o.w("more");
            held(o, what);
            o.w("than");
            player(o, than);
        }
        Condition::DidThisGame(e) => {
            if let Event::Casts { what, .. } = &**e {
                o.w("you've cast");
                objects(o, what);
            }
            o.w("this game");
        }
    }
}

/// What follows "is": "a land card", "tapped", "attacking you and/or
/// planeswalkers you control". An article only before a noun.
fn is_predicate(o: &mut Out, f: &Filter) {
    if let ([], None, [Post::AttackingAnyOf(v)]) = (&f.alts[..], &f.kind, &f.posts[..]) {
        o.w("attacking");
        for (i, r) in v.iter().enumerate() {
            if i > 0 {
                o.w("and/or");
            }
            recipient(o, r);
        }
        return;
    }
    if f.alts.is_empty() && f.kind.is_none() {
        // "it wasn't put onto the battlefield with this ability".
        for q in &f.posts {
            match q {
                Post::PutOntoBattlefieldWith(x) => {
                    o.w("put onto the battlefield with");
                    objects(o, x);
                }
                // [is-chosen-type]: "the revealed card is the chosen type".
                Post::OfChosenType => o.w("the chosen type"),
                q => post(o, q, Num::Sg),
            }
        }
        return;
    }
    if has_noun(f) {
        o.w("a");
    }
    filter(o, f, Num::Sg);
}

/// "if all lands on the battlefield are Islands": a plural subject's
/// predicate noun is plural, with no article.
fn is_predicate_of(o: &mut Out, f: &Filter, n: Num) {
    // "if it's attacking one of your opponents": the post said as the
    // predicate.
    if let ([], None, [Post::AttackingPlayer(p)]) = (&f.alts[..], &f.kind, &f.posts[..]) {
        o.w("attacking");
        player(o, p);
        return;
    }
    if n == Num::Pl && has_noun(f) && f.posts.is_empty() {
        filter(o, f, Num::Pl);
    } else {
        is_predicate(o, f);
    }
}

/// Whether a filter ends in a noun, which takes an article: "a land card",
/// not "a tapped".
fn has_noun(f: &Filter) -> bool {
    f.kind.is_some() || f.alts.last().and_then(|g| g.last()).is_some_and(is_typed)
}

/// Types said as a predicate: "a Forest land", "Forest lands", "legendary".
fn type_words(o: &mut Out, types: &[Adj], n: Num) {
    let noun = types.last().is_some_and(is_typed);
    if noun && n != Num::Pl {
        o.w("a");
    }
    for (i, a) in types.iter().enumerate() {
        let last = i + 1 == types.len();
        // "a green and white Citizen creature" (Witness Protection).
        if i == 1 && matches!((&types[0], a), (Adj::Color(_), Adj::Color(_))) {
            o.w("and");
        }
        adj(o, a, (last && noun).then_some(n));
    }
}

/// A condition as it held when its event happened: "if it was a
/// creature", "if it had counters on it".
fn past(o: &mut Out, c: &Condition) {
    match c {
        Condition::Is { what, filter: f } => {
            objects(o, what);
            o.verb("were", obj_num(what));
            is_predicate(o, f);
        }
        Condition::Not(inner) => match &**inner {
            Condition::Is { what, filter: f } => {
                objects(o, what);
                o.verb("weren't", obj_num(what));
                is_predicate(o, f);
            }
            // "if it had no counters on it" (Unstoppable Slasher).
            Condition::HasCounter { what, kind } => {
                objects(o, what);
                o.w("had no");
                if let Some(k) = kind {
                    counter_kind(o, k);
                }
                o.w("counters on it");
            }
            c => condition(o, c),
        },
        Condition::HasCounter { what, kind } => {
            objects(o, what);
            o.w("had");
            match kind {
                Some(k) => {
                    o.w("a");
                    counter_kind(o, k);
                    o.w("counter on it");
                }
                None => {
                    syn::any_counters(o);
                    o.w("on it");
                }
            }
        }
        Condition::YouControl(x) => {
            o.w("you controlled");
            objects(o, x);
        }
        // "if its mana value was 2 or less".
        Condition::AmountIs { n, op, value } => {
            measure(o, n);
            o.w("was");
            comparison(o, *op, value);
        }
        c => condition(o, c),
    }
}

/// What a player has more of in `Condition::HasMore`.
fn held(o: &mut Out, what: &Holding) {
    match what {
        Holding::Life => o.w("life"),
        Holding::CardsInHand => o.w("cards in hand"),
        Holding::CardsInGraveyard => o.w("cards in their graveyard"),
        Holding::Opponents => o.w("opponents"),
        Holding::Counters(k) => counters_held(o, k),
    }
}

fn not_condition(o: &mut Out, c: &Condition) {
    match c {
        // "no spells were cast last turn": no player cast a spell
        // ([did-last-turn]).
        Condition::DidLastTurn(e)
            if matches!(&**e, Event::Casts { who: Player::APlayer, what }
                if what.quant == Quant::One && what.filter == Filter { kind: Some(Noun::Spell), ..Filter::default() }) =>
        {
            o.w("no spells were cast last turn")
        }
        // "no opponent has more life than that player" (Guild Artisan)
        // ([no-opponent-has-more]).
        Condition::HasMore {
            who: Player::AnOpponent,
            what,
            than,
        } => {
            o.w("no opponent has more");
            held(o, what);
            o.w("than");
            player(o, than);
        }
        Condition::TheirTurn => {
            let turn = |o: &mut Out| {
                syn::their(o);
                o.w("turn");
            };
            let isnt = out(|o| {
                o.w("it isn't");
                turn(o);
            });
            let its_not = out(|o| {
                o.w("it's not");
                turn(o);
            });
            syn::its_not(o, isnt, its_not);
        }
        // "if this creature didn't attack this turn" ([didnt-attack]).
        Condition::Attacked { what, this_combat } => {
            objects(o, what);
            o.w("didn't attack");
            o.w(if *this_combat {
                "this combat"
            } else {
                "this turn"
            });
        }
        // "if it isn't your main phase" (Dose of Dawnglow) ([not-in-step]).
        Condition::InStep(s) => {
            let isnt = out(|o| {
                o.w("it isn't");
                step(o, s);
            });
            let its_not = out(|o| {
                o.w("it's not");
                step(o, s);
            });
            syn::its_not(o, isnt, its_not);
        }
        // "none of those creatures attacked you" (Firemane Commando).
        Condition::Is { what, filter }
            if what.quant == Quant::AtLeast(Amount::N(1))
                && matches!(&what.filter.posts[..], [p @ Post::FromAmong(_)] if !p.is_pool())
                && matches!(&filter.posts[..], [Post::AttackingAnyOf(r)]
                    if r[..] == [Recipient::Player(Player::You)]) =>
        {
            let [Post::FromAmong(those)] = &what.filter.posts[..] else {
                return;
            };
            o.w("none of");
            objects(o, those);
            o.w("attacked you");
        }
        // "this enchantment has no charge counters on it", "there are no
        // charge counters on this Vehicle".
        Condition::HasCounter { what, kind } => {
            let kind_word = |o: &mut Out| {
                if let Some(k) = kind {
                    counter_kind(o, k);
                }
            };
            let has = out(|o| {
                objects(o, what);
                o.verb("have", obj_num(what));
                o.w("no");
                kind_word(o);
                o.w("counters on");
                syn::it(o);
            });
            let there = out(|o| {
                o.w("there are no");
                kind_word(o);
                o.w("counters on");
                objects(o, what);
            });
            syn::there_are_on(o, has, there);
        }
        Condition::ThisWay(e) => match &**e {
            Event::Draws(Player::You) => o.w("you don't draw a card this way"),
            Event::WasCast(x) => {
                objects(o, x);
                o.w("wasn't cast this way");
            }
            // "If you don't cast it, put it into your hand": the same cast.
            Event::Casts { who, what } if *who == Player::You => {
                let didnt = out(|o| {
                    o.w("you didn't cast");
                    objects(o, what);
                    o.w("this way");
                });
                let dont = out(|o| {
                    o.w("you don't cast");
                    objects(o, what);
                    syn::this_way_or_not(o);
                });
                syn::didnt_cast(o, didnt, syn::dont_alone(dont));
            }
            Event::Casts { who, what } | Event::Copies { who, what } => {
                player(o, who);
                o.w("didn't");
                o.w(if matches!(**e, Event::Casts { .. }) {
                    "cast"
                } else {
                    "copy"
                });
                objects(o, what);
                o.w("this way");
            }
            Event::Creates {
                by: Actor::Player(p),
                what,
                ..
            } => {
                player(o, p);
                o.w("didn't create");
                objects(o, what);
                o.w("this way");
            }
            Event::Puts { who, what, to } => {
                let full = out(|o| {
                    player(o, who);
                    o.w("don't put");
                    objects(o, what);
                    put_to(o, to, false, false, &None, false);
                    syn::this_way_or_not(o);
                });
                // "If you didn't put a card into your hand this way" (Adventure
                // Awaits), as "you didn't cast it this way" ([didnt-put]).
                let didnt = out(|o| {
                    player(o, who);
                    o.w("didn't put");
                    objects(o, what);
                    put_to(o, to, false, false, &None, false);
                    o.w("this way");
                });
                syn::didnt_cast(o, didnt, syn::dont_alone(full));
            }
            e => {
                o.w("not");
                event(o, e);
            }
        },
        Condition::Is { what, filter: f } => {
            let isnt = out(|o| {
                objects(o, what);
                o.verb("aren't", obj_num(what));
                is_predicate(o, f);
            });
            let pronoun = what.filter == Filter::default()
                && matches!(
                    what.quant,
                    Quant::Unresolved(Hint::Antecedent)
                        | Quant::Unresolved(Hint::Triggering)
                        | Quant::SelfRef
                        | Quant::Unresolved(Hint::ClauseObject)
                        | Quant::Itself
                );
            if pronoun {
                let its_not = out(|o| {
                    o.w("it's not");
                    is_predicate(o, f);
                });
                syn::its_not(o, isnt, its_not);
            } else {
                o.add(isnt);
            }
        }
        Condition::YouAreStartingPlayer => o.w("you're not the starting player"),
        Condition::CastFrom { what, zone: z } => {
            objects(o, what);
            o.w("wasn't cast from");
            zone(o, z);
        }
        Condition::WasCast(x) => {
            objects(o, x);
            o.w("wasn't cast");
        }
        Condition::WasCycled(x) => {
            objects(o, x);
            o.w("wasn't cycled");
        }
        Condition::WasKicked => {
            syn::cast_self(o);
            o.w("wasn't kicked");
        }
        Condition::DidThisGame(e) if matches!(&**e, Event::BeginsExtraTurn(_)) => {
            if let Event::BeginsExtraTurn(who) = &**e {
                player(o, who);
                o.w(if *who == Player::You {
                    "haven't"
                } else {
                    "hasn't"
                });
                o.w("begun an extra turn this game");
            }
        }
        Condition::DidThisGame(e)
            if matches!(&**e, Event::DealsDamage(_) | Event::DealsCombatDamage(_)) =>
        {
            let (Event::DealsDamage(what) | Event::DealsCombatDamage(what)) = &**e else {
                unreachable!()
            };
            objects(o, what);
            syn::hasnt_or_havent(o);
            o.w("dealt");
            if matches!(&**e, Event::DealsCombatDamage(_)) {
                o.w("combat");
            }
            o.w("damage yet");
        }
        Condition::DidThisTurn(e) => {
            if let Event::Casts { who, what } = &**e {
                player(o, who);
                syn::hasnt_cast(o);
                objects(o, what);
                o.w("this turn");
            }
            if let Event::Exerts { what, .. } = &**e {
                objects(o, what);
                o.w("hasn't been exerted this turn");
            }
            // "this creature didn't enter the battlefield this turn"
            // (Cactuar) ([didnt-enter-this-turn]).
            if let Event::Enters {
                what, under: None, ..
            } = &**e
            {
                objects(o, what);
                o.w("didn't enter");
                syn::the_battlefield(o);
                o.w("this turn");
            }
        }
        Condition::SameName { what, as_any_of } => {
            objects(o, what);
            o.w("doesn't have the same name as");
            for (i, x) in as_any_of.iter().enumerate() {
                if i > 0 {
                    o.w("or");
                }
                objects(o, x);
            }
        }
        c => {
            o.w("not");
            condition(o, c);
        }
    }
}

/// "you've cycled a card named ~", said of an event counted this game.
fn done_this_game(o: &mut Out, e: &Event) {
    if let Event::Cycles { who, what } = e {
        if *who == Player::You {
            o.w("you've");
        } else {
            player(o, who);
            o.w("has");
        }
        o.w("cycled");
        if let Some(w) = what {
            objects(o, w);
        }
    }
}

/// The two objects of "a has greater power or toughness than b"
/// ([greater-power-or-toughness]).
fn greater_power_or_toughness(v: &[Condition]) -> Option<(&Objects, &Objects)> {
    match v {
        [Condition::AmountIs {
            n: Amount::PowerOf(a),
            op: Op::Gt,
            value: Amount::PowerOf(b),
        }, Condition::AmountIs {
            n: Amount::ToughnessOf(c),
            op: Op::Gt,
            value: Amount::ToughnessOf(d),
        }] if a == c && b == d => Some((a, b)),
        _ => None,
    }
}

fn amount_is(o: &mut Out, n: &Amount, op: Op, value: &Amount) {
    // "it has the least power or is tied for least power among creatures
    // on the battlefield" ([tied-for-extreme]).
    let own = match n {
        Amount::PowerOf(x) => Some((Stat::Power, x)),
        Amount::ToughnessOf(x) => Some((Stat::Toughness, x)),
        Amount::ManaValueOf(x) => Some((Stat::ManaValue, x)),
        _ => None,
    };
    let extreme = match (op, value) {
        (Op::Ge, Amount::Greatest { stat, among }) => Some(("greatest", *stat, among)),
        (Op::Le, Amount::Least { stat, among }) => Some(("least", *stat, among)),
        _ => None,
    };
    if let (Some((s, x)), Some((end, stat, among))) = (own, extreme) {
        if s == stat {
            pronoun_or(o, x, syn::it, |o| objects(o, x));
            o.w("has");
            o.w("the");
            o.w(end);
            o.w(stat_name(stat));
            o.w("or is tied for");
            o.w(end);
            o.w(stat_name(stat));
            o.w("among");
            objects(o, among);
            return;
        }
    }
    match n {
        // "you've cycled a card named ~ four or more times this game".
        Amount::TimesThisGame(e) if op == Op::Ge => {
            done_this_game(o, e);
            match value {
                Amount::N(k) => syn::number(o, *k),
                v => amount(o, v),
            }
            o.w("or more times this game");
        }
        // "you have at least 10 life more than your starting life total".
        Amount::LifeTotal(Player::You)
            if op == Op::Ge
                && matches!(value, Amount::Plus(b, _) if **b == Amount::StartingLifeTotal(Player::You)) =>
        {
            let Amount::Plus(_, k) = value else { return };
            syn::life_more_than_starting(o, *k);
        }
        // "your starting deck contains at least twenty cards more than the
        // minimum deck size" (Yorion).
        Amount::CountOf(_)
            if op == Op::Ge
                && matches!(value, Amount::Plus(b, _) if **b == Amount::MinimumDeckSize) =>
        {
            let Amount::Plus(_, k) = value else { return };
            o.w("your starting deck contains at least");
            syn::number(o, *k);
            o.w("cards more than the minimum deck size");
        }
        Amount::CardsDrawnThisTurn(Player::You) if op == Op::Ge => {
            o.w("you've drawn");
            amount(o, value);
            o.w("or more cards this turn");
        }
        Amount::LifeLostThisTurn(p)
        | Amount::LifeGainedThisTurn(p)
        | Amount::DamageDealtThisTurn(p) => {
            match n {
                Amount::LifeLostThisTurn(_) => life_subject(o, p, "lost"),
                Amount::LifeGainedThisTurn(_) => life_subject(o, p, "gained"),
                _ => {
                    player(o, p);
                    o.w("was dealt");
                }
            }
            amount(o, value);
            o.w(if op == Op::Ge { "or more" } else { "or less" });
            o.w(if matches!(n, Amount::DamageDealtThisTurn(_)) {
                "damage"
            } else {
                "life"
            });
            o.w("this turn");
        }
        Amount::CountOf(x)
            if op == Op::Eq
                && *value == Amount::N(0)
                && x.filter.posts.last() == Some(&Post::RepeatedManaSymbol) =>
        {
            let mut f = x.filter.clone();
            f.posts.pop();
            o.w("no");
            filter(o, &f, Num::Sg);
            o.w("has more than one of the same mana symbol in its mana cost");
        }
        Amount::CountOf(x) if op == Op::Eq && *value == Amount::N(0) => {
            if let Some(Post::In(Zone::Library(w))) = x.filter.posts.first() {
                whose(o, w);
                o.w("library has no cards in it");
            } else {
                // "there are no Zombies on the battlefield".
                let there = out(|o| {
                    o.w("there are no");
                    filter(o, &x.filter, Num::Pl);
                });
                match x.filter.posts.last() {
                    Some(Post::In(Zone::Battlefield)) => {
                        let mut f = x.filter.clone();
                        f.posts.pop();
                        let are = out(|o| {
                            o.w("no");
                            filter(o, &f, Num::Pl);
                            o.w("are on the battlefield");
                        });
                        syn::no_x_on_battlefield(o, there, are);
                    }
                    _ => o.add(there),
                }
            }
        }
        Amount::CountOf(x) if matches!(x.filter.kind, Some(Noun::Counter(_))) => {
            // "two or fewer oil counters on it" (Evolved Spinoderm) is the
            // same count bounded from above, "fewer than three" (Runaway
            // Steam-Kin) below N, "exactly four" (Ayara's Oathsworn) at it
            // ([fewer-counters-on]).
            let (before, after) = match op {
                Op::Ge => ("", "or more"),
                Op::Le => ("", "or fewer"),
                Op::Lt => ("fewer than", ""),
                Op::Eq => ("exactly", ""),
                Op::Gt => ("more than", ""),
            };
            let bounded = |o: &mut Out| {
                o.w(before);
                amount(o, value);
                o.w(after);
            };
            // "has three or more counters on it" (Warden of the Inner Sky):
            // of every kind, no kind said.
            if let (Some(Post::On(on)), Some(Noun::Counter(k))) =
                (x.filter.posts.first(), &x.filter.kind)
            {
                let has = out(|o| {
                    objects(o, on);
                    o.verb("have", obj_num(on));
                    bounded(o);
                    if let Some(k) = k {
                        counter_kind(o, k);
                    }
                    o.w("counters on it");
                });
                let there_are = out(|o| {
                    o.w("there are");
                    bounded(o);
                    filter(o, &x.filter, Num::Pl);
                });
                syn::counters_on(o, has, there_are);
            } else {
                // "there are twenty or more counters on it": of any kind.
                o.w("there are");
                bounded(o);
                filter(o, &x.filter, Num::Pl);
            }
        }
        Amount::CountOf(x) if op == Op::Ge => {
            o.w("there are");
            amount(o, value);
            o.w("or more");
            filter(o, &x.filter, Num::Pl);
        }
        Amount::NumberOfCardTypes(x) => {
            o.w("there are");
            amount(o, value);
            o.w("or more card types among");
            objects(o, x);
        }
        // [colors-among]: "there are five colors among
        // permanents you control".
        Amount::NumberOfColors(pal) if op == Op::Eq && matches!(**pal, Palette::ColorsOf(_)) => {
            o.w("there are");
            amount(o, value);
            o.w("colors among");
            if let Palette::ColorsOf(x) = &**pal {
                objects(o, x);
            }
        }
        // [different-values-among]: "there are five or more mana values
        // among cards in your graveyard".
        Amount::DifferentValuesAmong {
            stat: Stat::ManaValue,
            among,
        } if op == Op::Ge => {
            o.w("there are");
            amount(o, value);
            o.w("or more mana values among");
            objects(o, among);
        }
        // [different-names-among]
        Amount::DifferentNamesAmong(x) => {
            o.w("there are");
            amount(o, value);
            o.w("or more");
            if let Some(Adj::Type(t)) = x.filter.alts.first().and_then(|a| a.last()) {
                o.w(&format!("{t}s"));
            }
            o.w("with different names among the");
            filter(o, &x.filter, Num::Pl);
        }
        // "five or more mana was spent to cast that spell", "at least four
        // mana was spent to cast it".
        Amount::ManaSpentToCast(x) if op == Op::Ge => {
            let or_more = out(|o| {
                amount(o, value);
                o.w("or more");
            });
            let at_least = out(|o| {
                o.w("at least");
                amount(o, value);
            });
            syn::at_least(o, or_more, at_least);
            o.w("mana was spent to cast");
            objects(o, x);
        }
        n => {
            measure(o, n);
            o.w("is");
            comparison(o, op, value);
        }
    }
}

// ---------------------------------------------------------------- statics

/// The subject a static is said of, where one predicate could follow
/// another's: "Equipped creature has ward {2}, is an Assassin …, and can't
/// be blocked."
fn static_subject(s: &Static) -> Option<&Objects> {
    match s {
        Static::Modify { what, .. }
        | Static::HasAbility { what, .. }
        | Static::HasFullTextOf { what, .. }
        | Static::Restrict { what, .. }
        | Static::EntersTappedUnless { what, .. }
        | Static::EntersWithCounters { what, .. }
        | Static::EscapesWithCounters { what, .. }
        | Static::AlsoIs { what, .. }
        | Static::Is { what, .. }
        | Static::Loses { what, .. }
        | Static::BasePt { what, .. }
        | Static::BasePtEqual { what, .. }
        | Static::IsNamed { what, .. }
        | Static::AdditionalCostFor { what, .. } => Some(what),
        Static::EntersTapped(what)
        | Static::EntersUntapped(what)
        | Static::IsAllColors(what)
        | Static::Goaded(what)
        | Static::EntersPrepared(what) => Some(what),
        Static::HasAbilitiesOf { what, .. } | Static::HasIf { what, .. } => Some(what),
        Static::CostChange { what, .. } | Static::CostChangePer { what, .. } => Some(what),
        // "Equipped creature has menace and gets +X/+0, where X is …".
        Static::Where { inner, .. } => static_subject(inner),
        _ => None,
    }
}

/// `s`'s rules, where `s` holds while the trailing condition of `before`
/// doesn't: what "Otherwise, …" after it says ([static-otherwise]). The
/// conditions are compared as said, since the copy's references may be
/// pointed at the same object by another hint.
fn static_otherwise<'a>(before: &Static, s: &'a Static) -> Option<&'a [Static]> {
    let (c, then) = match (before, s) {
        (
            Static::AsLongAs {
                order: ClauseOrder::Trailing,
                cond: c,
                ..
            },
            Static::AsLongAs {
                order: ClauseOrder::Leading,
                cond: Condition::NotYourTurn,
                then,
            },
        )
        | (
            Static::If {
                order: ClauseOrder::Trailing,
                cond: c,
                ..
            },
            Static::If {
                order: ClauseOrder::Leading,
                cond: Condition::NotYourTurn,
                then,
            },
        ) if *c == Condition::ItsYourTurn => (true, then),
        (
            Static::AsLongAs {
                order: ClauseOrder::Trailing,
                cond: c,
                ..
            },
            Static::AsLongAs {
                order: ClauseOrder::Leading,
                cond: Condition::Not(n),
                then,
            },
        )
        | (
            Static::If {
                order: ClauseOrder::Trailing,
                cond: c,
                ..
            },
            Static::If {
                order: ClauseOrder::Leading,
                cond: Condition::Not(n),
                then,
            },
        ) => (
            out(|o| condition(o, c)).text() == out(|o| condition(o, n)).text(),
            then,
        ),
        _ => return None,
    };
    c.then_some(then.as_slice())
}

fn statics(o: &mut Out, ss: &[Static]) {
    statics_unended(o, ss);
    o.period();
}

/// `statics` without the period that ends them, for a run said inside
/// another sentence's ("Otherwise, …", [static-otherwise]).
fn statics_unended(o: &mut Out, ss: &[Static]) {
    // Permissions with rules for what is cast through them: the
    // permissions, then an "if" about each spell, in the same list.
    if ss
        .iter()
        .any(|s| matches!(s, Static::PermissionRules { .. }))
    {
        let mut said = Vec::new();
        for s in ss {
            match s {
                Static::PermissionRules {
                    permissions,
                    spell,
                    rules,
                } => {
                    said.extend(permissions.iter().cloned());
                    let cond = Condition::ThisWay(Box::new(Event::Casts {
                        who: Player::You,
                        what: spell.clone(),
                    }));
                    said.push(Static::If {
                        order: ClauseOrder::Leading,
                        cond,
                        then: rules.clone(),
                    });
                }
                s => said.push(s.clone()),
            }
        }
        return statics_unended(o, &said);
    }
    let mut i = 0;
    let mut start = 0;
    while i < ss.len() {
        let s = &ss[i];
        // "can't attack or block, and its activated abilities can't be
        // activated": statics with different subjects may share a sentence.
        if i > 0 {
            let last = Out(o.0[start..].to_vec());
            syn::joiner(o, ends_in_quote(&last));
        }
        start = o.0.len();
        // "This creature and enchanted creature each get +X/+X, where X is
        // …": one static said of two subjects, a static each in the tree.
        // "… each get +1/+1 for each creature you control and +1/+1 for each
        // Aura you control" (Eidolon of Countless Battles): a run of bonuses
        // for each subject.
        if let Some(a) = two_subject_static(s) {
            let run = ss[i..]
                .iter()
                .take_while(|t| two_subject_static(t) == Some(a))
                .count();
            let rest = ss.get(i + run..i + 2 * run);
            let b = rest.and_then(|r| two_subject_static(&r[0]));
            if let (Some(rest), Some(b)) = (rest, b) {
                let mine = &ss[i..i + run];
                if a != b
                    && mine
                        .iter()
                        .zip(rest)
                        .all(|(m, r)| with_static_subject(m, b) == *r)
                {
                    let apart = out(|o| {
                        for (k, t) in mine.iter().chain(rest).enumerate() {
                            if k > 0 {
                                syn::joiner(o, false);
                            }
                            static_full(o, t);
                        }
                    });
                    let joined = out(|o| {
                        objects(o, a);
                        o.w("and");
                        objects(o, b);
                        o.w("each");
                        for (k, t) in mine.iter().enumerate() {
                            if k > 0 {
                                o.w("and");
                            }
                            let pred = out(|o| static_predicate(o, t));
                            o.0.extend(pred.0.into_iter().filter_map(|p| match p {
                                Piece::Verb(_, _) if k > 0 => None,
                                Piece::Verb(v, _) => Some(Piece::Verb(v, Num::Pl)),
                                p => Some(p),
                            }));
                        }
                    });
                    syn::gapped(o, apart, joined);
                    i += 2 * run;
                    continue;
                }
            }
        }
        // "Equipped creature has menace, deathtouch, annihilator 1, and
        // "Whenever …"" (Nazgûl Battle-Mace): the quoted ability is the
        // last item of the keyword list.
        if let (
            Static::Modify {
                what,
                pt: None,
                has,
                per: None,
            },
            Some(Static::HasAbility { what: w2, ability }),
        ) = (s, ss.get(i + 1))
        {
            if what == w2 && has.len() >= 2 {
                objects(o, what);
                o.verb("have", obj_num(what));
                for k in has {
                    keyword(o, k);
                    o.w(",");
                }
                o.w("and");
                quoted(o, ability);
                i += 2;
                continue;
            }
        }
        // "… as long as it's a Vampire. Otherwise, it gets -2/-2." (Gift of
        // Fangs): the rule for the condition's negation, right after the
        // rule for the condition ([static-otherwise]).
        if let Some(then) = i.checked_sub(1).and_then(|k| static_otherwise(&ss[k], s)) {
            syn::static_otherwise(o);
            statics_unended(o, then);
            i += 1;
            continue;
        }
        if let Some(j) = play_from_run(o, ss, i) {
            i = j;
            continue;
        }
        if let Some(j) = you_and_have(o, ss, i) {
            i = j;
            continue;
        }
        // "can't block or be blocked by non-Spirit creatures": two rules,
        // one object said once.
        if let (
            Static::Restrict {
                what,
                rule: Restriction::CantBlockAny(f1),
            },
            Some(
                next @ Static::Restrict {
                    what: w2,
                    rule: Restriction::CantBeBlockedBy(f2),
                },
            ),
        ) = (s, ss.get(i + 1))
        {
            if what == w2 && f1 == f2 {
                let apart = out(|o| {
                    static_full(o, s);
                    syn::joiner(o, false);
                    static_full(o, next);
                });
                let joined = out(|o| {
                    objects(o, what);
                    o.w("can't block or be blocked by");
                    filter(o, f1, Num::Pl);
                });
                syn::gapped(o, apart, joined);
                i += 2;
                continue;
            }
        }
        // "can't attack you or block creatures you control" (Storm,
        // Windrider): two rules, one object said once ([cant-attack-or-block]).
        if let (
            Static::Restrict {
                what,
                rule: Restriction::CantAttackPlayer(pl),
            },
            Some(
                next @ Static::Restrict {
                    what: w2,
                    rule: Restriction::CantBlockAny(f),
                },
            ),
        ) = (s, ss.get(i + 1))
        {
            if what == w2 {
                let apart = out(|o| {
                    static_full(o, s);
                    syn::joiner(o, false);
                    static_full(o, next);
                });
                let joined = out(|o| {
                    objects(o, what);
                    o.w("can't attack");
                    player(o, pl);
                    o.w("or block");
                    filter(o, f, Num::Pl);
                });
                syn::gapped(o, apart, joined);
                i += 2;
                continue;
            }
        }
        // An Is followed by what the new object has: "is an Insect artifact
        // creature with base power and toughness 0/1"; the pairs a size
        // said with the types makes are read by `sized`.
        let mut j = i + sized(o, ss, i);
        while let Some(next) = ss.get(j) {
            let same = static_subject(s).is_some() && static_subject(next) == static_subject(s);
            if !same {
                break;
            }
            // "is a Toy artifact creature with base power and toughness 0/2
            // in addition to its other types".
            if let (Static::AlsoIs { types, .. }, Some(Static::BasePt { pt, .. })) =
                (next, ss.get(j + 1))
            {
                let n = static_subject(next).map(obj_num).unwrap_or(Num::Sg);
                syn::joiner(o, false);
                o.verb("are", n);
                type_set(o, types, n);
                o.w("with base power and toughness");
                o.tok(Tok::Pt(*pt));
                o.w("in addition to");
                syn::its(o);
                o.w("other types");
                j += 2;
                continue;
            }
            // "+1/+1 for each land you control and +1/+1 for each land card
            // in your graveyard", which Oracle says "… and each land card in
            // your graveyard" ([each-and-each]).
            if let (
                Static::Modify {
                    pt: Some(p1),
                    per: Some(Amount::CountOf(_)),
                    has: h1,
                    ..
                },
                Static::Modify {
                    pt: Some(p2),
                    per: Some(Amount::CountOf(b)),
                    has: h2,
                    ..
                },
            ) = (&ss[j - 1], next)
            {
                if p1 == p2 && h1.is_empty() && h2.is_empty() {
                    let spelled = out(|o| {
                        o.tok(Tok::Pt(*p2));
                        o.w("for each");
                        each_objects(o, b);
                    });
                    let oracle = out(|o| {
                        o.w("each");
                        each_objects(o, b);
                    });
                    o.w("and");
                    syn::each_and_each(o, spelled, oracle);
                    j += 1;
                    continue;
                }
            }
            // "enters tapped with two charge counters on it"
            // ([enters-tapped-with]).
            if let (Static::EntersTapped(_), Static::EntersWithCounters { n: k, kind, .. }) =
                (&ss[j - 1], next)
            {
                o.w("with");
                enters_counters(o, k, kind);
                j += 1;
                continue;
            }
            // "… with base power and toughness 1/1 named Legitimate
            // Businessperson" ([is-named]).
            if let Static::IsNamed { name, .. } = next {
                if matches!(
                    ss[j - 1],
                    Static::Is { .. } | Static::BasePt { .. } | Static::HasAbility { .. }
                ) {
                    o.w("named");
                    o.w(name);
                    j += 1;
                    continue;
                }
            }
            // "is a Dragon with base power and toughness 4/4, flying, and
            // "{R}: …"" (Goddric), "… 1/1 and "{T}: Add {C}"" (Honest
            // Work): what the new object has, listed after its size
            // ([is-a-with-list]).
            {
                if in_with_list(ss, j) {
                    let item = |o: &mut Out| match next {
                        Static::HasAbility { ability, .. } => quoted(o, ability),
                        Static::Modify { has, .. } => keyword_list(o, has),
                        _ => {}
                    };
                    let once = out(|o| {
                        syn::joiner(o, false);
                        let n = static_subject(next).map(obj_num).unwrap_or(Num::Sg);
                        let with_verb = out(|o| {
                            o.verb("have", n);
                            item(o);
                        });
                        syn::gapped(o, with_verb, out(item));
                    });
                    let again = out(|o| {
                        o.tok(Tok::Period);
                        static_full(o, next);
                    });
                    syn::said_again(o, once, again);
                    j += 1;
                    continue;
                }
            }
            let pred = out(|o| static_predicate(o, next));
            let after_is = sets_types(&ss[j - 1])
                && matches!(
                    next,
                    Static::BasePt { .. } | Static::BasePtEqual { .. } | Static::HasAbility { .. }
                )
                || sets_types(&ss[j - 1])
                    && matches!(next, Static::Modify { pt: None, per: None, has, .. } if !has.is_empty());
            if after_is {
                o.w("with");
                if let Static::BasePt { pt, .. } = next {
                    o.w("base power and toughness");
                    o.tok(Tok::Pt(*pt));
                } else if let Static::BasePtEqual { each_equal_to, .. } = next {
                    o.w("power and toughness each equal to");
                    measure(o, each_equal_to);
                } else if let Static::HasAbility { ability, .. } = next {
                    quoted(o, ability);
                } else if let Static::Modify { has, .. } = next {
                    keyword_list(o, has);
                }
            } else {
                // "gets +1/+1 and has trample and "Whenever …"": "has"
                // said once for both.
                // "have "Equipped creature gets +2/+0" and equip {2}": the
                // keyword after the ability, the same way.
                // "has "{T}: Add {C}" and "{T}, Pay 1 life: …"": one grant per
                // quoted ability, "has" said once.
                let pred = if matches!(ss[j - 1], Static::Modify { .. } | Static::HasAbility { .. })
                    && matches!(next, Static::HasAbility { .. })
                    || matches!(ss[j - 1], Static::HasAbility { .. })
                        && matches!(next, Static::Modify { pt: None, per: None, has, .. } if !has.is_empty())
                {
                    let without = out(|o| o.0.extend(pred.0.iter().skip(1).cloned()));
                    out(|o| syn::gapped(o, pred, without))
                } else {
                    pred
                };
                let once = out(|o| {
                    syn::joiner(o, false);
                    let it = out(syn::it);
                    syn::subject(o, it, pred.clone(), pred);
                });
                let again = out(|o| {
                    o.tok(Tok::Period);
                    static_full(o, next);
                });
                syn::said_again(o, once, again);
            }
            j += 1;
        }
        i = j;
    }
}

/// A static a "with …" of the new object's size or abilities can follow:
/// an `Is`, and the `AlsoIs` of "is an artifact creature", whose "in
/// addition to its other types" goes unsaid (CR 205.1b,
/// [artifact-creature-keeps]).
fn sets_types(s: &Static) -> bool {
    match s {
        Static::Is { .. } => true,
        Static::AlsoIs { types, .. } => artifact_creature_keeps(types),
        _ => false,
    }
}

/// "is an artifact creature": card types whose "in addition to its other
/// types" CR 205.1b implies, so Oracle may leave it unsaid. A supertype
/// alone is also kept, but never says "in addition" at all.
fn artifact_creature_keeps(types: &TypeSet) -> bool {
    matches!(types, TypeSet::Listed(v) if !v.is_empty()
        && v.iter().all(|a| matches!(a, Adj::Type(_)))
        && Keeps::implied_by(v) == Keeps::OtherTypes)
}

/// The static at `i` in full, with the base size after it when the two are
/// said as one: "he's a 3/4 Ninja creature" (a size said before the types
/// sets base power and toughness, CR 613.4b), "is a Toy artifact creature
/// with base power and toughness 0/2 in addition to its other types".
/// Returns how many statics it said.
fn sized(o: &mut Out, ss: &[Static], i: usize) -> usize {
    let s = &ss[i];
    match (s, ss.get(i + 1)) {
        (Static::Is { what, types }, Some(Static::BasePt { what: w2, pt }))
            if what == w2 && (is_bare_antecedent(what) || *what == self_ref()) =>
        {
            let inline = out(|o| {
                syn::it_is(o);
                o.w("a");
                o.tok(Tok::Pt(*pt));
                match types {
                    TypeSet::Listed(v) => {
                        for a in v {
                            adj(o, a, None);
                        }
                    }
                    t => type_set(o, t, Num::Sg),
                }
            });
            let with = out(|o| {
                static_full(o, s);
                o.w("with base power and toughness");
                o.tok(Tok::Pt(*pt));
            });
            syn::base_pt(o, inline, with);
            2
        }
        (Static::AlsoIs { what, types }, Some(Static::BasePt { what: w2, pt })) if what == w2 => {
            let n = obj_num(what);
            objects(o, what);
            o.verb("are", n);
            type_set(o, types, n);
            o.w("with base power and toughness");
            o.tok(Tok::Pt(*pt));
            o.w("in addition to");
            syn::its(o);
            o.w("other types");
            2
        }
        _ => {
            static_full(o, s);
            1
        }
    }
}

/// The subject a static that may be said of two subjects at once is
/// said of: "This creature and enchanted creature each get …".
fn two_subject_static(s: &Static) -> Option<&Objects> {
    match s {
        Static::Modify { what, .. } => Some(what),
        Static::Where { inner, .. } => match &**inner {
            Static::Modify { what, .. } => Some(what),
            _ => None,
        },
        _ => None,
    }
}

/// The same static said of `b`.
fn with_static_subject(s: &Static, b: &Objects) -> Static {
    let mut s = s.clone();
    let what = match &mut s {
        Static::Modify { what, .. } => Some(what),
        Static::Where { inner, .. } => match &mut **inner {
            Static::Modify { what, .. } => Some(what),
            _ => None,
        },
        _ => None,
    };
    if let Some(w) = what {
        *w = b.clone();
    }
    s
}

fn static_full(o: &mut Out, s: &Static) {
    match s {
        // "it's a creature in addition to its other types", "it's a land"
        // (Arixmethes): the pronoun and its verb contracted.
        Static::AlsoIs { what, .. } | Static::Is { what, .. }
            if is_bare_antecedent(what) || is_bare_self(what) =>
        {
            let full = out(|o| {
                objects(o, what);
                static_predicate(o, s);
            });
            let pred = out(|o| static_predicate(o, s));
            let mut contracted = out(syn::it_is);
            contracted.0.extend(pred.0.into_iter().skip(1));
            syn::contraction(o, full, contracted);
            return;
        }
        // "its activated abilities can't be activated": the subject is a
        // possessive inside the rule.
        Static::Restrict {
            rule:
                rule @ (Restriction::NoActivatedAbilities | Restriction::NoNonManaActivatedAbilities),
            what,
        } if is_bare_antecedent(what) || is_bare_self(what) => {
            let unless = *rule == Restriction::NoNonManaActivatedAbilities;
            pronoun_or(
                o,
                what,
                |o| o.w("its activated abilities can't be activated"),
                |o| {
                    o.w("activated abilities of");
                    objects(o, what);
                    o.w("can't be activated");
                },
            );
            if unless {
                o.w("unless they're mana abilities");
            }
            return;
        }
        // "All creatures able to block this creature do so"
        // ([all-able-block]): the blockers are the subject.
        Static::Restrict {
            rule: Restriction::MustBeBlockedByAll(by),
            what,
        } => {
            all_able_block(o, what, by);
            o.w("do so");
            return;
        }
        // "Counters can't be put on artifacts, creatures, enchantments, or
        // lands" ([counters-cant-be-put]): a plural group says it passively.
        Static::Restrict {
            rule: Restriction::CantHaveCountersPut,
            what,
        } if what.quant == Quant::Plural => {
            o.w("counters can't be put on");
            objects(o, what);
            return;
        }
        // "Activated abilities of artifacts can't be activated", perhaps
        // "unless they're mana abilities".
        Static::Restrict {
            rule:
                rule @ (Restriction::NoActivatedAbilities | Restriction::NoNonManaActivatedAbilities),
            what,
        } => {
            let of = out(|o| {
                o.w("activated abilities of");
                objects(o, what);
            });
            let owned = out(|o| {
                objects(o, what);
                o.tok(Tok::Possessive);
                o.w("activated abilities");
            });
            syn::possessive_activated_abilities(o, of, owned);
            o.w("can't be activated");
            if *rule == Restriction::NoNonManaActivatedAbilities {
                o.w("unless they're mana abilities");
            }
            return;
        }
        // "You may choose not to untap this artifact during your untap step."
        Static::Restrict {
            rule: Restriction::MayNotUntap,
            what,
        } => {
            o.w("you may choose not to untap");
            objects(o, what);
            o.w("during your untap step");
            return;
        }
        // "Your opponents can't block with creatures with even mana values"
        // ([cant-block-with]): the creatures that player controls can't block.
        Static::Restrict {
            rule: rule @ (Restriction::CantBlock | Restriction::CantAttack),
            what,
        } if what.quant == Quant::Plural
            && matches!(
                what.filter.posts.last(),
                Some(Post::Controller(
                    Player::You | Player::Each | Player::EachOpponent
                ))
            ) =>
        {
            let mut with = what.clone();
            let Some(Post::Controller(who)) = with.filter.posts.pop() else {
                unreachable!()
            };
            let held = out(|o| {
                objects(o, what);
                static_predicate(o, s);
            });
            let by = out(|o| {
                player(o, &who);
                o.w(if *rule == Restriction::CantBlock {
                    "can't block with"
                } else {
                    "can't attack with"
                });
                objects(o, &with);
            });
            syn::block_with(o, held, by);
            return;
        }
        // "Each spell costs {3} more to cast except during its controller's
        // turn" (Defense Grid, [except-controllers-turn]).
        Static::CostChange { what, .. }
            if what.filter.posts.last() == Some(&Post::NotDuringControllersTurn) =>
        {
            let mut bare = what.clone();
            bare.filter.posts.pop();
            objects(o, &bare);
            static_predicate(o, s);
            o.w("except during its controller's turn");
            return;
        }
        _ => {}
    }
    match static_subject(s) {
        Some(what) => {
            objects(o, what);
            static_predicate(o, s);
        }
        None => static_other(o, s),
    }
}

/// A static's predicate after its subject.
/// "for each different power among": one value of a stat, as a count
/// names it ([different-values-among]).
fn stat_one(s: Stat) -> &'static str {
    match s {
        Stat::Power => "power",
        Stat::Toughness => "toughness",
        _ => "mana value",
    }
}

fn static_predicate(o: &mut Out, s: &Static) {
    let n = static_subject(s).map(obj_num).unwrap_or(Num::Sg);
    match s {
        Static::Modify { pt, has, per, .. } => match pt {
            Some(pt) => {
                o.verb("get", n);
                syn::additional(o);
                o.tok(Tok::Pt(*pt));
                if let Some(per) = per {
                    o.w(if matches!(per, Amount::Every { .. }) {
                        "for every"
                    } else {
                        "for each"
                    });
                    match per {
                        // "gets +1/+1 for each of its colors" ([per-its-colors]):
                        // the `Said` visitor hands `Itself` over as an Antecedent.
                        Amount::NumberOfColors(p)
                            if matches!(&**p, Palette::ColorsOf(x)
                                if matches!(x.quant, Quant::Itself | Quant::Unresolved(Hint::Antecedent))
                                    && x.filter == Filter::default()) =>
                        {
                            o.w("of its colors");
                        }
                        Amount::NumberOfColors(p) => {
                            o.w("color among");
                            if let Palette::ColorsOf(x) = &**p {
                                objects(o, x);
                            }
                        }
                        // Domain: "gets +1/+1 for each basic land type among
                        // lands you control" ([per-its-colors]).
                        Amount::NumberOfBasicLandTypes(x) => {
                            o.w("basic land type among");
                            objects(o, x);
                        }
                        Amount::TimesAttackedThisTurn(_) => measure(o, per),
                        // "for each unspent green mana you have"
                        // ([unspent-mana-becomes]).
                        Amount::UnspentMana { who, color } => unspent_mana(o, who, color),
                        Amount::CountOf(x) => each_objects(o, x),
                        a => measure(o, a),
                    }
                }
                if !has.is_empty() {
                    o.w("and");
                    o.verb("have", n);
                    keyword_list(o, has);
                }
            }
            None => {
                o.verb("have", n);
                keyword_list(o, has);
            }
        },
        Static::HasAbility { ability, .. } => {
            syn::static_gain_is_have(o, n);
            quoted(o, ability);
        }
        Static::HasFullTextOf { of, and_text, .. } => {
            o.verb("have", n);
            o.w("the full text of");
            objects(o, of);
            for a in and_text {
                o.w("and");
                o.verb("have", n);
                o.w("the text");
                quoted(o, a);
            }
        }
        Static::Restrict { rule, .. } => restriction(o, rule, n),
        Static::EntersTappedUnless { unless, .. } => {
            o.verb("enter", n);
            syn::the_battlefield(o);
            o.w("tapped unless");
            condition(o, unless);
        }
        Static::EntersWithCounters { n: k, kind, .. } => {
            o.verb("enter", n);
            syn::the_battlefield(o);
            o.w("with");
            if matches!(kind, CounterKind::OneOf(_)) {
                o.w("your choice of");
            }
            enters_counters(o, k, kind);
        }
        Static::EscapesWithCounters { n: k, kind, .. } => {
            o.verb("escape", n);
            o.w("with");
            if matches!(kind, CounterKind::OneOf(_)) {
                o.w("your choice of");
            }
            enters_counters(o, k, kind);
        }
        Static::AlsoIs { types, .. } => {
            o.verb("are", n);
            type_set(o, types, n);
            let land_types = matches!(types, TypeSet::Listed(v) if v.iter().all(is_land_type))
                || *types == TypeSet::EveryBasicLandType;
            let creature_types = matches!(types, TypeSet::Listed(v) if v.iter().all(|a| matches!(a, Adj::Subtype(_)) && !is_land_type(a)));
            // A supertype alone is always added ([supertype-is-added]), so
            // Oracle never says "in addition" for it.
            let supertypes = matches!(types, TypeSet::Listed(v) if v.iter().all(|a| matches!(a, Adj::Supertype(_))));
            if supertypes {
                return;
            }
            // A color in `AlsoIs` is added to its colors ([also-is-color]).
            let colored =
                matches!(types, TypeSet::Listed(v) if v.iter().any(|a| matches!(a, Adj::Color(_))));
            if colored {
                o.w("in addition to");
                syn::its(o);
                o.w("other colors and types");
            } else if artifact_creature_keeps(types) {
                let said = out(|o| {
                    o.w("in addition to");
                    syn::its(o);
                    o.w("other types");
                });
                syn::keeps_implied(o, said);
            } else if land_types {
                syn::other_land_types(o);
            } else if creature_types {
                syn::other_creature_types(o);
            } else {
                o.w("in addition to");
                syn::its(o);
                o.w("other types");
            }
        }
        Static::Is { types, .. } => {
            o.verb("are", n);
            type_set(o, types, n);
        }
        Static::Loses { lost, .. } => {
            o.verb("lose", n);
            lost_words(o, lost);
        }
        Static::BasePt { pt, .. } => {
            let with = out(|o| {
                o.w("with base power and toughness");
                o.tok(Tok::Pt(*pt));
            });
            let have = out(|o| {
                o.verb("have", n);
                o.w("base power and toughness");
                o.tok(Tok::Pt(*pt));
            });
            syn::with_base_pt(o, with, have);
        }
        Static::BasePtEqual { each_equal_to, .. } => {
            o.verb("have", n);
            o.w("base power and base toughness each equal to");
            measure(o, each_equal_to);
        }
        Static::AdditionalCostFor { cost: c, .. } => {
            o.verb("cost", n);
            o.w("an additional");
            match &c[..] {
                [Cost::PayLife(k)] => {
                    amount(o, k);
                    o.w("life");
                }
                [Cost::Mana(m)] => mana(o, m),
                c => costs(o, c),
            }
            o.w("to cast");
        }
        Static::EntersTapped(_) => {
            o.verb("enter", n);
            syn::the_battlefield(o);
            o.w("tapped");
        }
        Static::EntersUntapped(_) => {
            o.verb("enter", n);
            syn::the_battlefield(o);
            o.w("untapped");
        }
        Static::CostChange { by, less, per, .. } => {
            o.verb("cost", n);
            mana(o, by);
            o.w(if *less { "less" } else { "more" });
            o.w("to cast");
            if let Some(per) = per {
                o.w("for each");
                each_objects(o, per);
            }
        }
        Static::CostChangePer { by, less, per, .. } => {
            o.verb("cost", n);
            mana(o, by);
            o.w(if *less { "less" } else { "more" });
            o.w("to cast for each");
            match per {
                Amount::NumberOfCardTypes(x) => {
                    o.w("card type among");
                    objects(o, x);
                }
                Amount::NumberOfCreatureTypes(x) => {
                    o.w("creature type among");
                    objects(o, x);
                }
                Amount::NumberOfBasicLandTypes(x) => {
                    o.w("basic land type among");
                    objects(o, x);
                }
                Amount::NumberOfColors(pal) if matches!(**pal, Palette::ColorsOf(_)) => {
                    o.w("color among");
                    if let Palette::ColorsOf(x) = &**pal {
                        objects(o, x);
                    }
                }
                Amount::DifferentValuesAmong {
                    stat: s @ (Stat::ManaValue | Stat::Power | Stat::Toughness),
                    among: x,
                } => {
                    o.w("different");
                    o.w(stat_one(*s));
                    o.w("among");
                    objects(o, x);
                }
                Amount::PartySize(p) => {
                    o.w("creature in");
                    whose(o, p);
                    o.w("party");
                }
                // [for-each-card-drawn]
                Amount::CardsDrawnThisTurn(Player::You) => o.w("card you've drawn this turn"),
                // [targets-beyond-the-first]
                Amount::Minus(a, b)
                    if matches!(**a, Amount::NumberOfTargets(_)) && **b == Amount::N(1) =>
                {
                    o.w("target beyond the first");
                }
                Amount::NumberOfTargets(_) => o.w("target"),
                a @ (Amount::LifeLostThisTurn(_) | Amount::LifeGainedThisTurn(_)) => {
                    one_life_this_turn(o, a)
                }
                a => measure(o, a),
            }
        }
        Static::IsAllColors(_) => {
            o.verb("are", n);
            o.w("all colors");
        }
        Static::Goaded(_) => {
            o.verb("are", n);
            o.w("goaded");
        }
        Static::Where { inner, x } if static_subject(inner).is_some() => {
            static_predicate(o, inner);
            o.w(", where X is");
            measure(o, x);
        }
        Static::HasAbilitiesOf { kind, of, .. } => {
            o.verb("have", n);
            let kind = out(|o| adj(o, &Adj::Ability(*kind), None));
            syn::each_ability(o, kind);
            objects(o, of);
        }
        Static::HasIf { pairs, .. } => {
            o.verb("have", n);
            for (i, (ks, c)) in pairs.iter().enumerate() {
                list_sep(o, i, pairs.len(), "and");
                keyword_list(o, ks);
                o.w("if");
                condition(o, c);
            }
        }
        Static::EntersPrepared(_) => {
            o.verb("enter", n);
            o.w("prepared");
        }
        // Every caller asks `static_subject` first, so a static here has a
        // predicate above. Handing it to `static_other` instead, as this arm
        // did, could come back here through `static_full` and never end.
        s => unsaid(o, s),
    }
}

fn is_land_type(a: &Adj) -> bool {
    matches!(a, Adj::Subtype(s) if crate::vocab::vocab().land_types.contains(s))
}

fn type_set(o: &mut Out, t: &TypeSet, n: Num) {
    match t {
        TypeSet::Listed(v) | TypeSet::Subtypes(v) => type_words(o, v, n),
        TypeSet::Chosen => syn::chosen_type(o),
        TypeSet::ChosenColor => o.w("the chosen color"),
        TypeSet::NthChosen(n) => syn::nth_chosen_type(o, Some(*n)),
        TypeSet::EveryBasicLandType => o.w("every basic land type"),
        TypeSet::EveryCreatureType => syn::every_creature_type(o),
        TypeSet::EveryNonbasicLandType => o.w("every nonbasic land type"),
    }
}

fn lost_words(o: &mut Out, lost: &[Lost]) {
    if let [Lost::Keywords(k)] = lost {
        keyword_list(o, k);
        return;
    }
    o.w("all");
    if lost
        .iter()
        .any(|l| matches!(l, Lost::All { other: true, .. }))
    {
        o.w("other");
    }
    for (i, l) in lost.iter().enumerate() {
        list_sep(o, i, lost.len(), "and");
        if let Lost::All { of, .. } = l {
            o.w(match of {
                Characteristic::Abilities => "abilities",
                Characteristic::CardTypes => "card types",
                Characteristic::CreatureTypes => "creature types",
                Characteristic::LandTypes => "land types",
            });
        }
    }
}

fn static_other(o: &mut Out, s: &Static) {
    match s {
        // "each spell that would cost less than three mana to cast costs
        // three mana to cast" (Trinisphere, [cost-floor-total]).
        Static::CostFloor { what, n } => {
            objects(o, what);
            o.w("that would cost less than");
            syn::number(o, *n);
            o.w("mana to cast costs");
            syn::number(o, *n);
            o.w("mana to cast");
        }
        Static::GrantedAbilitiesLimit(l) => {
            o.w("you may activate each of those abilities");
            match l {
                Limit::TimesPerTurn(1) => o.w("only once each turn"),
                _ => o.w("?"),
            }
        }
        Static::PreventDamage {
            combat_only,
            to,
            by,
        } => {
            let as_effect = Effect::Prevent {
                combat_only: *combat_only,
                n: None,
                to: to.clone(),
                by: by.clone(),
                dur: Duration::Permanent,
                then: vec![],
            };
            effect(o, &as_effect, &Cx::default());
        }
        Static::PermissionRules {
            permissions,
            spell,
            rules,
        } => {
            // `statics` says it as its parts; alone, the same.
            statics(
                o,
                &[Static::PermissionRules {
                    permissions: permissions.clone(),
                    spell: spell.clone(),
                    rules: rules.clone(),
                }],
            );
        }
        Static::AbilityCostChange {
            kind,
            of,
            targeting,
            by,
            shift,
        } => {
            adj(o, &Adj::Ability(*kind), None);
            o.w("abilities of");
            objects(o, of);
            if let Some(t) = targeting {
                o.w("that target");
                objects(o, t);
            }
            o.w("cost");
            mana(o, by);
            o.w(match shift {
                CostShift::More => "more",
                CostShift::Less | CostShift::LessToAtLeastOne => "less",
            });
            o.w("to activate");
            if *shift == CostShift::LessToAtLeastOne {
                o.w(". this effect can't reduce the mana in that cost to less than one mana");
            }
        }
        Static::AbilityAdditionalCost { kind, of, cost: c } => {
            adj(o, &Adj::Ability(*kind), None);
            o.w("abilities of");
            objects(o, of);
            o.w("cost an additional");
            match &c[..] {
                [Cost::PayLife(k)] => {
                    amount(o, k);
                    o.w("life");
                }
                c => {
                    o.tok(Tok::Quote);
                    costs(o, c);
                    o.tok(Tok::Quote);
                }
            }
            o.w("to activate");
        }
        Static::ActivatedCostChange {
            kind,
            who,
            targeting,
            by,
            less,
        } => {
            adj(o, &Adj::Ability(*kind), None);
            o.w("abilities");
            player(o, who);
            o.verb("activate", player_num(who));
            if let Some(t) = targeting {
                o.w("that target");
                objects(o, t);
            }
            o.w("cost");
            mana(o, by);
            o.w(if *less { "less" } else { "more" });
            o.w("to activate");
        }
        Static::ExtraLand(n) => {
            o.w("you may play");
            amount_a(o, n);
            o.w("additional");
            o.noun("land", amount_num(n));
            o.w("on each of your turns");
        }
        Static::PlayerRestrict {
            who: Player::Each,
            rules,
        } if matches!(&rules[..], [PlayerRule::CantCast(_)]) => {
            let [PlayerRule::CantCast(x)] = &rules[..] else {
                unreachable!("matched above")
            };
            let active = out(|o| {
                player(o, &Player::Each);
                o.w("can't");
                player_rule(o, &rules[0]);
            });
            let passive = out(|o| {
                objects(o, x);
                o.w("can't be cast");
            });
            syn::cant_be_cast(o, active, passive);
        }
        // "You can't untap more than one land during your untap step"
        // (Mungha Wurm): your own untap steps, said of you.
        Static::PlayerRestrict {
            who: Player::You,
            rules,
        } if matches!(&rules[..], [PlayerRule::CantUntapMoreThan { .. }]) => {
            let [PlayerRule::CantUntapMoreThan { n, what }] = &rules[..] else {
                unreachable!("matched above")
            };
            o.w("you can't untap more than");
            syn::number(o, *n);
            filter(o, what, if *n == 1 { Num::Sg } else { Num::Pl });
            o.w("during your untap step");
        }
        Static::PlayerRestrict { who, rules } if rules[..] == [PlayerRule::NoLossForZeroLife] => {
            player(o, who);
            o.w(if *who == Player::You {
                "don't"
            } else {
                "doesn't"
            });
            player_rule(o, &rules[0]);
        }
        Static::PlayerRestrict { who, rules } => {
            let each = out(|o| {
                player(o, who);
                o.w("can't");
                for (i, r) in rules.iter().enumerate() {
                    if i > 0 {
                        o.w("or");
                    }
                    player_rule(o, r);
                }
            });
            if rules[..] == [PlayerRule::CantGainLife, PlayerRule::CantLoseLife] {
                let total = out(|o| {
                    whose(o, who);
                    o.w("life total can't change");
                });
                syn::life_total_cant_change(o, each, total);
            } else if let (Player::Each, [PlayerRule::CantCastMoreThanEachTurn { n: 1, what }]) =
                (who, &rules[..])
            {
                let additional = out(|o| {
                    o.w("each player who has cast a");
                    filter(o, what, Num::Sg);
                    o.w("this turn can't cast additional");
                    filter(o, what, Num::Pl);
                });
                syn::cast_additional(o, each, additional);
            } else {
                o.add(each);
            }
        }
        Static::UntapDuring { what, step: s } => {
            o.w("untap");
            objects(o, what);
            o.w("during");
            step(o, s);
        }
        Static::AsLongAs { cond, then, order } => {
            if let (
                [Static::ControlPlayer(Player::That)],
                Condition::Searching {
                    who: Player::AnOpponent,
                    zone: Zone::Library(Player::That),
                },
            ) = (&then[..], cond)
            {
                let each = out(|o| {
                    o.w("you control");
                    player(o, &Player::EachOpponent);
                    o.w("while");
                    condition(
                        o,
                        &Condition::Searching {
                            who: Player::That,
                            zone: Zone::Library(Player::That),
                        },
                    );
                });
                let one = out(|o| {
                    o.w("while");
                    condition(o, cond);
                    o.w(", you control");
                    player(o, &Player::That);
                });
                syn::each_while_they(o, each, one);
                return;
            }
            if let [Static::ControlPlayer(p)] = &then[..] {
                o.w("you control");
                player(o, p);
                o.w("while");
                condition(o, cond);
                return;
            }
            let body = |o: &mut Out| statics_joined(o, then);
            if *cond == Condition::ItsYourTurn {
                let before = out(|o| {
                    syn::during_your_turn(o);
                    o.w(",");
                    body(o);
                });
                let after = out(|o| {
                    body(o);
                    syn::during_your_turn(o);
                });
                syn::position(o, before, after);
                return;
            }
            if *cond == Condition::NotYourTurn {
                o.w("during turns other than yours,");
                body(o);
                return;
            }
            // [during-combat-static]
            if *cond == Condition::DuringCombat {
                let before = out(|o| {
                    o.w("during combat,");
                    body(o);
                });
                let after = out(|o| {
                    body(o);
                    o.w("during combat");
                });
                syn::position(o, before, after);
                return;
            }
            // "During your end step, …" ([during-step-static]).
            if let (Condition::InStep(s), ClauseOrder::Leading) = (cond, *order) {
                o.w("during");
                step(o, s);
                o.w(",");
                body(o);
                return;
            }
            let before = out(|o| {
                o.w("as long as");
                condition(o, cond);
                o.w(",");
                body(o);
            });
            let after = out(|o| {
                body(o);
                o.w("as long as");
                condition(o, cond);
            });
            syn::position(o, before, after);
        }
        Static::SetPt {
            what,
            each_equal_to,
        } => {
            possessive_of(o, what);
            o.w("power and toughness are each equal to");
            measure(o, each_equal_to);
        }
        Static::DamageNotRemoved(what) => {
            o.w("damage isn't removed from");
            objects(o, what);
            o.w("during cleanup steps");
        }
        Static::NoMaxHandSize(who) => {
            if *who == Player::Each {
                o.w("players have");
            } else {
                player(o, who);
                o.verb("have", player_num(who));
            }
            o.w("no maximum hand size");
        }
        Static::AdditionalCost(c) => {
            o.w("as an additional cost to cast this spell,");
            costs_said(o, c);
        }
        Static::AlternativeCost(c) => {
            o.w("you may");
            costs_said(o, c);
            o.w("rather than pay this spell's mana cost");
        }
        Static::IgnoreThisEffect { who, cost, dur: d } => {
            let said = out(|o| player(o, who));
            match any_player(who) {
                Some(any) => syn::any_player_may(o, said, any),
                None => o.add(said),
            }
            o.w("may");
            costs_said(o, cost);
            o.w("for that player to ignore this effect");
            dur(o, d);
        }
        Static::CanBeCommander => o.w("~ can be your commander"),
        Static::DamageLifeFloor { who, floor } => damage_life_floor(o, who, *floor),
        Static::DamageAsThoughSourceHad { to, keyword: k } => {
            o.w("all damage is dealt");
            if let Some(to) = to {
                o.w("to");
                player(o, to);
            }
            o.w("as though its source had");
            keyword(o, k);
        }
        Static::AtMostDeclared { n, decl } => {
            o.w("no more than");
            syn::number(o, *n);
            o.noun("creature", if *n == 1 { Num::Sg } else { Num::Pl });
            o.w("can");
            match decl {
                Declaration::Attackers { at } => {
                    o.w("attack");
                    if let Some(r) = at {
                        recipient(o, r);
                    }
                }
                Declaration::Blockers => o.w("block"),
            }
            o.w("each combat");
        }
        Static::LegendRuleDoesntApply(to) => {
            o.w("the");
            o.tok(Tok::Quote);
            o.w("legend rule");
            o.tok(Tok::Quote);
            o.w("doesn't apply");
            if let Some(to) = to {
                o.w("to");
                objects(o, to);
            }
        }
        Static::KeepsMana { who, color } => {
            if *who == Player::Each {
                syn::each_player_verb(o, "doesn't lose", "don't lose");
            } else {
                player(o, who);
                o.verb("don't lose", player_num(who));
            }
            o.w("unspent");
            if let Some(c) = color {
                o.w(color_name(*c));
            }
            o.w("mana as steps and phases end");
        }
        Static::DamageCantBePrevented { combat, by } => {
            if *combat {
                o.w("combat");
            }
            o.w("damage");
            if let Some(by) = by {
                o.w("that would be dealt by");
                objects(o, by);
            }
            o.w("can't be prevented");
        }
        Static::DeckCanHave(n) => {
            o.w("a deck can have");
            match n {
                None => o.w("any number of"),
                Some(n) => {
                    o.w("up to");
                    syn::number(o, *n);
                }
            }
            o.w("cards named ~");
        }
        Static::DeckWith { commander, rules } => deck_with(o, *commander, rules),
        Static::Control(x) => {
            o.w("you control");
            objects(o, x);
        }
        Static::ExertAsAttacks { what, then } => {
            o.w("you may exert");
            objects(o, what);
            syn::as_it_attacks(o);
            if !then.is_empty() {
                o.w(".");
                clauses(o, then, &Cx::default());
            }
        }
        Static::Once { yours, then } => {
            o.w(if *yours {
                "once during each of your turns,"
            } else {
                "once each turn,"
            });
            statics_joined(o, then);
        }
        Static::X(x) => x_limit(o, x),
        Static::IsA {
            what,
            pt,
            types,
            has,
            keeps: k,
        } => {
            let n = obj_num(what);
            let rest = out(|o| {
                o.w("a");
                o.tok(Tok::Pt(*pt));
                for (i, a) in types.iter().enumerate() {
                    // "a 4/4 black and green Horror creature".
                    if i > 0 && matches!(a, Adj::Color(_)) && matches!(types[i - 1], Adj::Color(_))
                    {
                        o.w("and");
                    }
                    adj(o, a, None);
                }
                if !has.is_empty() {
                    o.w("with");
                    keyword_list(o, has);
                }
                keeps_then_dur(o, k, types, &Duration::Permanent, Num::Sg);
            });
            let mut full = out(|o| {
                objects(o, what);
                o.verb("are", n);
            });
            // "it's a 1/1 Insect creature in addition to its other types"
            // (Grist): the pronoun and its verb contracted, as for `AlsoIs`.
            if is_bare_antecedent(what) || is_bare_self(what) {
                let mut contracted = out(syn::it_is);
                contracted.0.extend(rest.0.iter().cloned());
                full.0.extend(rest.0);
                syn::contraction(o, full, contracted);
            } else {
                full.0.extend(rest.0);
                o.0.extend(full.0);
            }
        }
        // "If it's neither day nor night, it becomes day as this creature
        // enters" ([day-night]): the "as … enters" said last.
        Static::AsEnters { what, then } if matches!(&then[..], [Effect::If { cond: Condition::TimeOfDay(_), then: t, .. }] if t.len() == 1) =>
        {
            let [Effect::If { cond, then: t, .. }] = &then[..] else {
                return;
            };
            let before = out(|o| {
                o.w("as");
                obj_subj(o, what, "enter");
                o.w(", if");
                condition(o, cond);
                o.w(",");
                clauses(o, t, &Cx::default());
            });
            let after = out(|o| {
                o.w("if");
                condition(o, cond);
                o.w(",");
                clauses(o, t, &Cx::default());
                o.w("as");
                obj_subj(o, what, "enter");
            });
            syn::position(o, after, before);
        }
        Static::AsEnters { what, then } => {
            o.w("as");
            obj_subj(o, what, "enter");
            syn::the_battlefield(o);
            o.w(",");
            clauses(o, then, &Cx::default());
        }
        Static::LookAtTopAnyTime => o.w("you may look at the top card of your library any time"),
        Static::LookAt { who, what } => {
            player(o, who);
            o.w("may look at");
            objects(o, what);
            // Oracle says "any time" of face-down permanents, never of the
            // cards exiled with it ([look-at-exiled-with]).
            if !what
                .filter
                .posts
                .iter()
                .any(|p| matches!(p, Post::ExiledWith(_)))
            {
                o.w("any time");
            }
        }
        Static::YouHave(k) => {
            o.w("you have");
            keyword_list(o, k);
        }
        Static::SetPower { what, equal_to } => {
            possessive_of(o, what);
            o.w("power is equal to");
            measure(o, equal_to);
        }
        Static::If { cond, then, .. } => {
            let before = out(|o| {
                o.w("if");
                condition(o, cond);
                o.w(",");
                statics_joined(o, then);
            });
            let after = out(|o| {
                statics_joined(o, then);
                o.w("if");
                condition(o, cond);
            });
            syn::position(o, before, after);
        }
        Static::PlayFrom {
            verb,
            what,
            zone: z,
        } => {
            o.w("you may");
            o.w(match verb {
                CastVerb::Play => "play",
                CastVerb::Cast | CastVerb::CastAsAdventure => "cast",
            });
            play_what_from(o, what, z);
        }
        Static::CastPaying {
            what,
            zone: z,
            cost: c,
            rather,
        } => {
            let cast = out(|o| {
                o.w("you may cast");
                objects(o, what);
                if let Some(z) = z {
                    from_zone(o, z);
                }
                if c.is_empty() {
                    o.w("without paying");
                    syn::its(o);
                    o.w("mana");
                    o.noun("cost", obj_num(what));
                } else {
                    by_paying(o, c, *rather);
                }
            });
            if *rather && z.is_none() && !c.is_empty() {
                let pay = out(|o| {
                    o.w("you may");
                    for (i, x) in c.iter().enumerate() {
                        if i > 0 {
                            o.w("and");
                        }
                        cost_said(o, x);
                    }
                    o.w("rather than pay the mana cost for");
                    objects(o, what);
                });
                syn::rather_than_pay(o, cast, pay);
            } else {
                o.add(cast);
            }
        }
        Static::Replacement { event, instead }
            if crate::ast::one_of_each(event, &Player::You).as_ref() == Some(instead) =>
        {
            o.w("if");
            would(o, event);
            o.w(", instead");
            let spelled = out(|o| {
                o.w("create");
                for (i, e) in instead.iter().enumerate() {
                    if i > 0 {
                        o.w(if i + 1 == instead.len() { ", and" } else { "," });
                    }
                    if let Effect::Create { n, token: t, .. } = e {
                        token(o, n, t);
                    }
                }
            });
            syn::one_of_each(o, spelled);
        }
        // [all-counters-removed-by-damage].
        Static::Replacement { event, instead }
            if matches!((&**event, &instead[..]), (Event::DamageRemovesAllCounters { kind, .. }, [Effect::RemoveCounters { n: Amount::Minus(a, b), kind: k, .. }])
                if **a == Amount::ThatMany && **b == Amount::N(1) && k == kind) =>
        {
            o.w("if");
            would(o, event);
            o.w(", instead all but one of those counters are removed");
        }
        // [damage-redirected].
        Static::Replacement { event, instead }
            if matches!(
                (&**event, &instead[..]),
                (Event::DealsDamageTo { .. }, [Effect::RedirectDamage(_)])
            ) =>
        {
            if let (Event::DealsDamageTo { what, to }, [Effect::RedirectDamage(new)]) =
                (&**event, &instead[..])
            {
                let all = out(|o| {
                    o.w("all damage that would be dealt to");
                    recipients(o, to);
                    if *what != a_source() {
                        o.w("by");
                        objects(o, what);
                    }
                    o.w("is dealt to");
                    recipients(o, new);
                    o.w("instead");
                });
                // "If an instant or sorcery spell … would deal damage to
                // you, it deals that damage to its controller instead"
                // (Harsh Judgment): the same replacement said as an "if".
                let if_would = out(|o| {
                    o.w("if");
                    objects(o, what);
                    o.w("would deal damage to");
                    recipients(o, to);
                    o.w(",");
                    let new = out(|o| recipients(o, new));
                    syn::source_deals_that_damage(o, new);
                    o.w("instead");
                });
                syn::redirect_said_as_if(o, all, if_would);
            }
        }
        // [first-time-would]: "the first time you would create one or more
        // tokens each turn, …".
        Static::Replacement { event, instead }
            if matches!(&**event, Event::FirstTimeEachTurn(_)) =>
        {
            if let Event::FirstTimeEachTurn(inner) = &**event {
                let opening = out(|o| {
                    o.w("the first time");
                    would(o, inner);
                    o.w("each turn,");
                });
                replacement_opened(o, opening, instead, &Cx::default());
            }
        }
        Static::Replacement { event, instead } => {
            let w = out(|o| would(o, event));
            // [tokens-created-as]: "that many" of an event that names one
            // token is "a" (Fisher's Talent).
            let one = match &**event {
                Event::Creates { what, .. } if what.quant == Quant::One => {
                    let mut v = instead.clone();
                    for e in &mut v {
                        if let Effect::CreateThoseAs {
                            n,
                            by: Actor::Player(_),
                            ..
                        } = e
                        {
                            *n = Amount::N(1);
                        }
                    }
                    Some(v)
                }
                _ => None,
            };
            replacement(o, w, one.as_ref().unwrap_or(instead), &Cx::default());
        }
        Static::CastWithoutPaying => o.w("you may cast this spell without paying its mana cost"),
        Static::ProtectionDoesntRemove(what) => {
            o.w("this effect doesn't remove");
            objects(o, what);
        }
        Static::AdditionalTrigger { of, cause } => match cause {
            None => {
                o.w("if a triggered ability of");
                objects(o, of);
                o.w("triggers,");
                syn::anaphor(o, "ability");
                o.w("triggers an additional time");
            }
            Some(Event::Enters { what, under, state }) => {
                o.w("if");
                objects(o, what);
                o.w("entering");
                syn::the_battlefield(o);
                enters_rest(o, under, state);
                o.w("causes a triggered ability of");
                objects(o, of);
                o.w("to trigger, that ability triggers an additional time");
            }
            Some(Event::Attacks(what)) => {
                o.w("if");
                objects(o, what);
                o.w("attacking causes a triggered ability of");
                objects(o, of);
                o.w("to trigger, that ability triggers an additional time");
            }
            Some(Event::Draws(who) | Event::GainsLife(who)) => {
                o.w("if");
                player(o, who);
                o.w(if matches!(cause, Some(Event::Draws(_))) {
                    "drawing a card"
                } else {
                    "gaining life"
                });
                o.w("causes a triggered ability of");
                objects(o, of);
                o.w("to trigger, that ability triggers an additional time");
            }
            Some(Event::Dies(what)) => {
                o.w("if");
                objects(o, what);
                o.w("dying causes a triggered ability of");
                objects(o, of);
                o.w("to trigger, that ability triggers an additional time");
            }
            Some(Event::DealsCombatDamageToPlayer(what) | Event::IsDealtDamage(what)) => {
                o.w("if");
                objects(o, what);
                o.w(if matches!(cause, Some(Event::IsDealtDamage(_))) {
                    "being dealt damage"
                } else {
                    "dealing combat damage to a player"
                });
                o.w("causes a triggered ability of");
                objects(o, of);
                o.w("to trigger, that ability triggers an additional time");
            }
            Some(e) => {
                o.w("if");
                let (who, what, verbs) = match e {
                    Event::Casts { who, what } => (who, what, vec!["casting"]),
                    Event::Copies { who, what } => (who, what, vec!["copying"]),
                    Event::Or(v) => match &v[0] {
                        Event::Casts { who, what } | Event::Copies { who, what } => (
                            who,
                            what,
                            v.iter()
                                .map(|e| {
                                    if matches!(e, Event::Casts { .. }) {
                                        "casting"
                                    } else {
                                        "copying"
                                    }
                                })
                                .collect(),
                        ),
                        _ => return,
                    },
                    _ => return,
                };
                player(o, who);
                o.w(&verbs.join(" or "));
                objects(o, what);
                o.w("causes a triggered ability of");
                objects(o, of);
                o.w("to trigger, that ability triggers an additional time");
            }
        },
        Static::Where { inner, x } => {
            static_full(o, inner);
            o.w(", where X is");
            measure(o, x);
        }
        Static::EntersAsCopy {
            may,
            tapped,
            what,
            of,
            except,
        } => {
            if *may {
                o.w("you may have");
                objects(o, what);
                o.verb("enter", Num::Pl);
            } else {
                obj_subj(o, what, "enter");
            }
            if *tapped {
                o.w("tapped");
            }
            o.w("as a copy of");
            objects(o, of);
            exceptions(o, except);
        }
        Static::SameFor(v) => {
            o.w("the same is true for");
            for (i, x) in v.iter().enumerate() {
                list_sep(o, i, v.len(), "and");
                objects(o, x);
            }
        }
        Static::KeywordCost { keyword, cost: c } => {
            syn::keyword_cost(o, keyword);
            o.w("is equal to");
            if let Some(first) = c.first() {
                cost(o, first);
            }
            if c.len() > 1 {
                o.w("plus");
                costs(o, &c[1..]);
            }
        }
        Static::PaysRather { cost: c, .. } => {
            costs(o, c);
            o.w("rather than pay its mana cost");
        }
        // The parser files "Players play with … their libraries" as each
        // player (statics.rs), the owners of those libraries.
        Static::PlayWithTopRevealed(Player::Each) => {
            o.w("players play with the top card of their libraries revealed")
        }
        Static::PlayWithTopRevealed(_) => o.w("play with the top card of your library revealed"),
        Static::PlayWithHandRevealed(who) => match who {
            Player::Each => o.w("players play with their hands revealed"),
            Player::EachOpponent => o.w("your opponents play with their hands revealed"),
            _ => o.w("play with your hand revealed"),
        },
        Static::SkipStep(s) => {
            let skip = out(|o| {
                o.w("skip");
                step(o, s);
            });
            if *s == Step::Untap(Whose::Each) {
                syn::players_skip(o, skip);
            } else {
                o.add(skip);
            }
        }
        Static::ActivationsPerTurn {
            what,
            keyword,
            times,
            during,
        } => {
            objects(o, what);
            o.w("can");
            o.w(keyword);
            if *times == 2 {
                o.w("twice");
            } else {
                syn::number(o, *times);
                o.w("times");
            }
            o.w("during each of");
            o.w(if *during == Whose::Yours {
                "your"
            } else {
                "their"
            });
            o.w("turns rather than once");
        }
        Static::ControlPlayer(p) => {
            o.w("you control");
            player(o, p);
        }
        Static::While { cond, then } => {
            o.w("while");
            condition(o, cond);
            o.w(",");
            clauses(o, then, &Cx::default());
        }
        Static::IsNot { what, types } => {
            objects(o, what);
            o.verb("aren't", obj_num(what));
            type_words(o, types, obj_num(what));
        }
        Static::CastAsThoughFlashFor { what, cost } => {
            o.w("you may cast");
            objects(o, what);
            o.w("as though it had flash if you");
            match &cost[..] {
                [Cost::Mana(m)] => {
                    o.w("pay");
                    mana(o, m);
                    o.w("more to cast it");
                }
                c => {
                    costs(o, c);
                    o.w("as an additional cost to cast it");
                }
            }
        }
        Static::CastAsThoughFlash { who, what: x } => {
            may_subject(o, who, &Cx::default());
            o.w("cast");
            objects(o, x);
            o.w("as though");
            syn::it(o);
            o.w("had flash");
        }
        Static::ActivateAsThoughHaste(x) => {
            o.w("you may activate abilities of");
            objects(o, x);
            o.w("as though those creatures had haste");
        }
        // Said after the size it follows ([is-named]).
        Static::IsNamed { name, .. } => {
            o.w("named");
            o.w(name);
        }
        Static::OwnKeywordCostPaying { keyword, cost: c } => {
            o.w("you may");
            costs(o, c);
            o.w("rather than pay");
            syn::this_card(o, out(syn::it));
            o.tok(Tok::Possessive);
            o.w(keyword);
            o.w("cost");
        }
        Static::KeywordCostPaying {
            keyword,
            cost: c,
            first,
        } => {
            o.w("you may pay");
            costs(o, c);
            o.w("rather than pay");
            match first {
                None => {
                    o.w(keyword);
                    o.w("costs");
                }
                Some(each) => {
                    o.w("the");
                    o.w(keyword);
                    o.w("cost of the first");
                    if keyword == "cycling" {
                        o.w("card you cycle");
                    } else {
                        o.w(keyword);
                        o.w("ability you activate");
                    }
                    o.w(match each {
                        EachTurn::Turn => "each turn",
                        EachTurn::YourTurn => "during each of your turns",
                    });
                }
            }
        }
        Static::HasChosenAbilities(x) => {
            objects(o, x);
            o.verb("have", obj_num(x));
            o.w("each of the chosen abilities");
        }
        Static::LifeForMana { mana: m, life } => {
            o.w("for each");
            mana(o, m);
            o.w("in a cost");
            o.tok(Tok::Comma);
            o.w("you may pay");
            amount(o, life);
            o.w("life rather than pay that mana");
        }
        Static::AssignAsThoughUnblocked(x) => {
            syn::may_have_assign(o, out(|o| objects(o, x)), out(|o| each_objects(o, x)));
            o.w("its combat damage as though it weren't blocked");
        }
        Static::EnteringDoesntTrigger { what, of } => {
            objects(o, what);
            o.w("entering don't cause abilities");
            if let Some(x) = of {
                o.w("of");
                objects(o, x);
            }
            o.w("to trigger");
        }
        Static::CastOnlyAsSorcery { who, what } => {
            player(o, who);
            o.w("can cast");
            objects(o, what);
            o.w("only any time they could cast a sorcery");
        }
        Static::CastOnly(ls) if matches!(ls.as_slice(), [Limit::OnlyIf(_)]) => {
            let [Limit::OnlyIf(c)] = ls.as_slice() else {
                unreachable!()
            };
            let only = out(|o| {
                o.w("cast this spell only");
                o.add(activate_only(&ls[0], false).unwrap_or_default());
            });
            let negated = match c {
                Condition::Not(c) => Some(match &**c {
                    Condition::YourNthTurn(v) => syn::CantCastWhen::During(out(|o| {
                        o.w("during your");
                        for (i, n) in v.iter().enumerate() {
                            list_sep(o, i, v.len(), "or");
                            o.w(ordinal_word(*n));
                        }
                        o.w("turns of the game");
                    })),
                    c => syn::CantCastWhen::If(out(|o| condition(o, c))),
                }),
                _ => None,
            };
            syn::cant_cast_unless(o, only, out(|o| condition(o, c)), negated);
        }
        Static::CastOnly(ls) => {
            o.w("cast this spell only");
            for (i, l) in ls.iter().enumerate() {
                let said = activate_only(l, false).unwrap_or_default();
                if i == 0 {
                    o.add(said);
                } else {
                    syn::only_again(o, said);
                }
            }
        }
        Static::CastSpending(mana) => {
            match mana {
                CastMana::None => o.w("you can't spend mana"),
                CastMana::ProducedBy(by) => {
                    o.w("spend only mana produced by");
                    objects(o, by);
                }
            }
            o.w("to cast this spell");
        }
        Static::SpendAsAnyColor { mana, uses } => {
            o.w("you may");
            spend_as_any_color(o, *mana, uses);
        }
        Static::SpendAsAnyType(uses) => {
            let you_may = out(|o| {
                o.w("you may");
                syn::any_type_spent(o);
            });
            let passive = out(syn::any_type_spent);
            let you_can = out(|o| o.w("you can spend mana of any type"));
            syn::any_type_permission(o, you_may, passive, you_can);
            spend_uses(o, uses);
        }
        Static::PreventNoncombat(to) => {
            o.w("prevent all noncombat damage that would be dealt to");
            recipients(o, to);
        }
        Static::PowerGreaterFor { what, keywords, by } => {
            objects(o, what);
            for (i, (k, x)) in keywords.iter().enumerate() {
                if i > 0 {
                    o.w("and");
                }
                o.verb(k, obj_num(what));
                objects(o, x);
            }
            o.w("as though its power were");
            amount(o, by);
            o.w("greater");
        }
        Static::CantCauseSearch(x) => {
            objects(o, x);
            o.w("can't cause their controller to search their library");
        }
        Static::MaxHandSizeIs { who, n } => {
            whose(o, who);
            o.w("maximum hand size is");
            syn::number(o, *n);
        }
        Static::AsTransforms { what, into, then } => {
            o.w("as");
            obj_subj(o, what, "transform");
            o.w("into");
            objects(o, into);
            o.w(",");
            clauses(o, then, &Cx::default());
        }
        Static::OptionalAdditionalCost(c) => {
            o.w("as an additional cost to cast this spell, you may");
            costs_said(o, c);
        }
        Static::OptionalAdditionalCostWhenPaid { cost, then } => {
            o.w("as an additional cost to cast this spell, you may");
            costs_said(o, cost);
            o.w(". when you do,");
            clauses(o, then, &Cx::default());
        }
        Static::IfCastAtInstantTime { then } => {
            o.w("if you cast it any time a sorcery couldn't have been cast,");
            // The card's own words for the delayed sacrifice: "the
            // permanent it becomes" is the card on the battlefield.
            let card = |x: &Objects| x.quant == Quant::SelfRef;
            match &then[..] {
                [Effect::Delayed {
                    step: s @ Step::Cleanup(Whose::Next),
                    then: inner,
                }] if matches!(&inner[..], [Effect::Sacrifice { who: Player::ControllerOf(c), what }] if card(c) && card(what)) =>
                {
                    o.w("the controller of the permanent it becomes sacrifices it at the beginning of");
                    step(o, s);
                }
                _ => clauses(o, then, &Cx::default()),
            }
        }
        Static::CastFromUsing { zone: z, keyword } => {
            o.w("you may cast this card from");
            zone(o, z);
            o.w("using its");
            o.w(keyword);
            o.w("ability");
        }
        Static::HasValuesOf {
            what,
            values,
            of,
            still,
        } => {
            objects(o, what);
            o.w("has the");
            for (i, v) in values.iter().enumerate() {
                list_sep(o, i, values.len(), "and");
                o.w(match v {
                    CopiedValue::Power => "power",
                    CopiedValue::Toughness => "toughness",
                    CopiedValue::CreatureTypes => "creature types",
                });
            }
            o.w("of");
            objects(o, of);
            if !still.is_empty() {
                o.w(". it's still a");
                for a in still {
                    adj(o, a, None);
                }
            }
        }
        Static::SetToughness { what, equal_to } => {
            possessive_of(o, what);
            o.w("toughness is equal to");
            measure(o, equal_to);
        }
        Static::Reflexive { inner, then } => {
            static_full(o, inner);
            o.w(". when you do,");
            clauses(o, then, &Cx::default());
        }
        // Said as a subject and a predicate. Listed rather than caught by a
        // wildcard that hands the static back to `static_full`: a variant
        // with no subject that reached such a wildcard went round
        // `static_full` and here forever, and a new variant now fails to
        // compile until it is said somewhere. Every other call here is on a
        // strictly smaller static, so rendering a static ends.
        Static::Modify { .. }
        | Static::HasAbility { .. }
        | Static::Restrict { .. }
        | Static::EntersTappedUnless { .. }
        | Static::EntersWithCounters { .. }
        | Static::EscapesWithCounters { .. }
        | Static::AlsoIs { .. }
        | Static::Is { .. }
        | Static::Loses { .. }
        | Static::BasePt { .. }
        | Static::BasePtEqual { .. }
        | Static::AdditionalCostFor { .. }
        | Static::EntersTapped(_)
        | Static::EntersUntapped(_)
        | Static::IsAllColors(_)
        | Static::Goaded(_)
        | Static::EntersPrepared(_)
        | Static::HasAbilitiesOf { .. }
        | Static::HasIf { .. }
        | Static::HasFullTextOf { .. }
        | Static::CostChange { .. }
        | Static::CostChangePer { .. } => match static_subject(s) {
            Some(what) => {
                objects(o, what);
                static_predicate(o, s);
            }
            None => unsaid(o, s),
        },
    }
}

/// A static no render function says, which the round trip reports as a
/// mismatch instead of the renderer recursing on it.
fn unsaid(o: &mut Out, s: &Static) {
    o.w("[unrendered static");
    o.w(&format!("{s:?}"));
    o.w("]");
}

/// Statics inside "as long as …," or "if …,": one sentence, joined.
/// A run of PlayFrom from one zone, as one sentence ("you may play lands and
/// cast spells from the top of your library"), said at `i`; the index after
/// it, or `None` when `ss[i]` is no PlayFrom.
/// "You and creatures you control have …": the player's keywords and the
/// same keywords of the permanents, said once ([you-and-have]). The index
/// after the pair, if `ss[i]` starts one.
fn you_and_have(o: &mut Out, ss: &[Static], i: usize) -> Option<usize> {
    let Static::YouHave(k) = &ss[i] else {
        return None;
    };
    // "You, planeswalkers you control, and other creatures you control
    // have hexproof" (Shalai): every group that follows with the same
    // keywords.
    let whats: Vec<&Objects> = ss[i + 1..]
        .iter()
        .map_while(|s| match s {
            Static::Modify {
                what,
                pt: None,
                has,
                per: None,
            } if has == k => Some(what),
            _ => None,
        })
        .collect();
    match whats[..] {
        [] => return None,
        [what] => {
            o.w("you and");
            objects(o, what);
        }
        _ => {
            o.w("you");
            for (n, what) in whats.iter().enumerate() {
                o.w(",");
                if n + 1 == whats.len() {
                    o.w("and");
                }
                objects(o, what);
            }
        }
    }
    o.w("have");
    keyword_list(o, k);
    Some(i + 1 + whats.len())
}

fn play_from_run(o: &mut Out, ss: &[Static], i: usize) -> Option<usize> {
    let Static::PlayFrom { zone: z, .. } = &ss[i] else {
        return None;
    };
    let mut j = i;
    while matches!(ss.get(j), Some(Static::PlayFrom { zone: z2, .. }) if z2 == z) {
        j += 1;
    }
    o.w("you may");
    let run: Vec<(Option<CastVerb>, &Objects)> = ss[i..j]
        .iter()
        .filter_map(|s| match s {
            Static::PlayFrom { verb, what, .. } => Some((Some(*verb), what)),
            _ => None,
        })
        .collect();
    let whats: Vec<&Objects> = run.iter().map(|(_, w)| *w).collect();
    // "…, and you may play lands and cast spells from among those cards"
    // (Kheru Mind-Eater, [look-at-exiled-with]): every item from among the
    // cards looked at, said once after the last, and the zone is theirs.
    if let [Post::FromAmong(x)] = &whats[0].filter.posts[..] {
        if run.len() > 1
            && *z == Zone::Exile
            && crate::backref::reference(x).is_some()
            && whats
                .iter()
                .all(|w| w.filter.posts == whats[0].filter.posts)
        {
            let shared = whats[0].filter.posts[0].clone();
            let mut last_verb = None;
            for (k, (verb, what)) in run.iter().enumerate() {
                if k > 0 {
                    o.w("and");
                }
                if let Some(verb) = verb {
                    if last_verb != Some(*verb) {
                        o.w(match verb {
                            CastVerb::Play => "play",
                            CastVerb::Cast | CastVerb::CastAsAdventure => "cast",
                        });
                    }
                    last_verb = Some(*verb);
                }
                let mut bare = (*what).clone();
                bare.filter.posts.clear();
                objects(o, &bare);
            }
            post(o, &shared, Num::Pl);
            return Some(j);
        }
    }
    if let Some(post) = exiled_with_post(&whats, z) {
        match run[..] {
            [(Some(verb), what)] => {
                o.w(match verb {
                    CastVerb::Play => "play",
                    CastVerb::Cast | CastVerb::CastAsAdventure => "cast",
                });
                play_exiled_with(o, &[(None, what)], post);
            }
            _ => play_exiled_with(o, &run, post),
        }
        return Some(j);
    }
    let mut last_verb = None;
    for (k, p) in ss[i..j].iter().enumerate() {
        if k > 0 {
            o.w("and");
        }
        if let Static::PlayFrom { verb, what, .. } = p {
            let word = out(|o| {
                o.w(match verb {
                    CastVerb::Play => "play",
                    CastVerb::Cast | CastVerb::CastAsAdventure => "cast",
                })
            });
            // "cast artifact spells and colorless spells".
            if last_verb == Some(*verb) {
                syn::gapped(o, word, Out::default());
            } else {
                o.add(word);
            }
            last_verb = Some(*verb);
            if j - i == 1 {
                play_what_from(o, what, z);
                return Some(j);
            }
            objects(o, what);
        }
    }
    from_zone(o, z);
    Some(j)
}

/// "play the top card of your library" (The Lunar Whale): one card from the
/// top, said with its zone as the parser read it before taking the zone out.
/// "from your graveyard", "from graveyards or from exile"
/// ([zone-each-from]).
fn from_zone(o: &mut Out, z: &Zone) {
    let Zone::AnyOf(v) = z else {
        o.w("from");
        zone(o, z);
        return;
    };
    let each = out(|o| {
        for (i, x) in v.iter().enumerate() {
            if i > 0 {
                o.w("or");
            }
            o.w("from");
            zone(o, &Zone::AnyOf(vec![x.clone()]));
        }
    });
    let once = out(|o| {
        o.w("from");
        zone(o, z);
    });
    syn::zone_each_from(o, each, once);
}

/// "cards exiled with this creature", "spells from among cards exiled
/// with this creature": the linked cards in exile ([play-exiled-with]),
/// said without the zone. The post the items share, if they share one.
fn exiled_with_post<'a>(whats: &[&'a Objects], z: &Zone) -> Option<&'a Post> {
    let first = whats.first()?;
    let post @ Post::ExiledWith(_) = first.filter.posts.first()? else {
        return None;
    };
    (*z == Zone::Exile && whats.iter().all(|w| w.filter.posts == [post.clone()])).then_some(post)
}

/// The items of an exile permission linked to this object, bare, then
/// "from among cards exiled with …"; a lone "cards" says the post itself.
fn play_exiled_with(o: &mut Out, whats: &[(Option<CastVerb>, &Objects)], post: &Post) {
    if let [(_, what)] = whats {
        if what.filter.kind == Some(Noun::Card) && what.filter.alts.is_empty() {
            objects(o, what);
            return;
        }
    }
    let mut last_verb = None;
    for (k, (verb, what)) in whats.iter().enumerate() {
        if k > 0 {
            o.w("and");
        }
        if let Some(verb) = verb {
            let word = out(|o| {
                o.w(match verb {
                    CastVerb::Play => "play",
                    CastVerb::Cast | CastVerb::CastAsAdventure => "cast",
                })
            });
            if last_verb == Some(*verb) {
                syn::gapped(o, word, Out::default());
            } else {
                o.add(word);
            }
            last_verb = Some(*verb);
        }
        let mut bare = (*what).clone();
        bare.filter.posts.clear();
        objects(o, &bare);
    }
    o.w("from among");
    objects(
        o,
        &Objects {
            quant: Quant::Plural,
            filter: Filter {
                kind: Some(Noun::Card),
                posts: vec![post.clone()],
                ..Filter::default()
            },
        },
    );
}

fn play_what_from(o: &mut Out, what: &Objects, z: &Zone) {
    if let Some(post) = exiled_with_post(&[what], z) {
        play_exiled_with(o, &[(None, what)], post);
        return;
    }
    if what.quant == Quant::N(Amount::N(1))
        && what.filter.kind == Some(Noun::Card)
        && what.filter.alts.is_empty()
        && what.filter.posts.is_empty()
        && matches!(z, Zone::TopOfLibrary(_))
    {
        let mut w = what.clone();
        w.filter.posts.push(Post::In(z.clone()));
        objects(o, &w);
        return;
    }
    // "a spell from the top of your library if it shares a card type with
    // a card exiled with this creature" ([play-if-shares]).
    if let Some(Post::SharesType {
        card_type,
        with: Some(with),
    }) = what.filter.posts.last()
    {
        if card_type == "card" {
            let mut bare = what.clone();
            bare.filter.posts.pop();
            objects(o, &bare);
            o.w("from");
            zone(o, z);
            o.w("if it shares a card type with");
            objects(o, with);
            return;
        }
    }
    objects(o, what);
    from_zone(o, z);
}

/// Whether the static at `i` is what the new object has, listed after its
/// base size: "is a Dragon with base power and toughness 4/4, flying, and
/// "{R}: …"" (Goddric) ([is-a-with-list]).
fn in_with_list(ss: &[Static], i: usize) -> bool {
    let with_item = |s: &Static| {
        matches!(s, Static::HasAbility { .. })
            || matches!(s, Static::Modify { pt: None, per: None, has, .. } if !has.is_empty())
    };
    if !with_item(&ss[i]) {
        return false;
    }
    let mut k = i;
    while k > 0 && with_item(&ss[k - 1]) {
        k -= 1;
    }
    k >= 2
        && matches!(ss[k - 1], Static::BasePt { .. })
        && matches!(ss[k - 2], Static::Is { .. })
        && static_subject(&ss[k - 1]) == static_subject(&ss[i])
}

fn statics_joined(o: &mut Out, ss: &[Static]) {
    let mut i = 0;
    while i < ss.len() {
        let s = &ss[i];
        // "it's an artifact creature with power and toughness each equal
        // to its mana value" (Animate Artifact): the size said with the
        // types it follows, as in `statics`.
        if let (
            Some(prev @ (Static::Is { what, .. } | Static::AlsoIs { what, .. })),
            Static::BasePtEqual {
                what: w2,
                each_equal_to,
            },
        ) = (i.checked_sub(1).map(|k| &ss[k]), s)
        {
            if what == w2 && sets_types(prev) {
                o.w("with power and toughness each equal to");
                measure(o, each_equal_to);
                i += 1;
                continue;
            }
        }
        if i > 0 {
            syn::joiner(o, false);
            if static_subject(s).is_some() && static_subject(s) == static_subject(&ss[i - 1]) {
                // "… can attack as though it didn't have defender and it
                // can't be blocked": the subject again by pronoun, or not.
                let pred = out(|o| static_predicate(o, s));
                // "it has vigilance and "{T}: …"" (Honored Hierarch):
                // "has" said once for both, as in `statics`.
                let pred = if matches!(ss[i - 1], Static::Modify { .. } | Static::HasAbility { .. })
                    && matches!(s, Static::HasAbility { .. })
                    || in_with_list(ss, i)
                {
                    let without = out(|o| o.0.extend(pred.0.iter().skip(1).cloned()));
                    out(|o| syn::gapped(o, pred, without))
                } else {
                    pred
                };
                let it = out(syn::it);
                syn::subject(o, it, pred.clone(), pred);
                i += 1;
                continue;
            }
        }
        if let Some(j) = play_from_run(o, ss, i) {
            i = j;
            continue;
        }
        if let Some(j) = you_and_have(o, ss, i) {
            i = j;
            continue;
        }
        i += sized(o, ss, i);
    }
}

/// "you gained", "you've gained", "that player has gained": who gained or
/// lost life this turn, in the past or the present perfect.
/// After "for each": "1 life your opponents have lost this turn"
/// ([for-each-life-point]).
fn one_life_this_turn(o: &mut Out, a: &Amount) {
    let (p, verb) = match a {
        Amount::LifeLostThisTurn(p) => (p, "lost"),
        Amount::LifeGainedThisTurn(p) => (p, "gained"),
        _ => unreachable!("only the turn's life is counted by the point"),
    };
    o.w("1 life");
    life_subject(o, p, verb);
    o.w("this turn");
}

fn life_subject(o: &mut Out, p: &Player, verb: &str) {
    let simple = out(|o| {
        player(o, p);
        o.w(verb);
    });
    let perfect = out(|o| match p {
        Player::You => o.w("you've"),
        p => {
            player(o, p);
            o.verb("have", player_num(p));
        }
    });
    let mut perfect = perfect;
    perfect.w(verb);
    syn::perfect(o, simple, perfect);
}

/// The move inside `EntersAttacking` with its "tapped" taken off, and
/// whether it had one: "under your control tapped and attacking" says
/// "tapped" with "attacking", after where the move says its controller.
fn untapped(e: &Effect) -> (Effect, bool) {
    let mut e = e.clone();
    let tapped = match &mut e {
        Effect::Move { tapped, .. } => std::mem::replace(tapped, false),
        _ => false,
    };
    (e, tapped)
}

/// Rulebreaker's sentence, as `statics::deck_with` reads it.
fn deck_with(o: &mut Out, commander: CommanderSaid, rules: &[DeckRule]) {
    let one = |o: &mut Out, r: &DeckRule, lead: &str| match r {
        DeckRule::AnyIdentity { cards, said } => match said {
            AnyIdentitySaid::Any => {
                o.w(lead);
                o.w("any");
                filter(o, cards, Num::Pl);
            }
            AnyIdentitySaid::OfAnyColorIdentity => {
                o.w(lead);
                filter(o, cards, Num::Pl);
                o.w("of any color identity");
            }
            AnyIdentitySaid::IncludeAll => {
                o.w("you may include all");
                filter(o, cards, Num::Pl);
                o.w("in your deck regardless of color identity");
            }
            AnyIdentitySaid::IncludeOfAnyColor => {
                o.w("you may include");
                filter(o, cards, Num::Pl);
                o.w("of any color in your deck regardless of color identity");
            }
        },
        DeckRule::OneMoreColor { cards } => {
            o.w("the color identity of");
            filter(o, cards, Num::Pl);
            o.w("in your deck can include one color of your choice not in your commander's color identity");
        }
        DeckRule::NoMaximumSize => o.w("has no maximum deck size"),
    };
    match commander {
        CommanderSaid::ThisCommander | CommanderSaid::NameAsCommander => {
            o.w(match commander {
                CommanderSaid::ThisCommander => "a deck with this commander",
                _ => "a deck with ~ as commander",
            });
            for (i, r) in rules.iter().enumerate() {
                let lead = if i == 0 { "can have" } else { "and" };
                if matches!(r, DeckRule::NoMaximumSize) {
                    one(o, r, "");
                } else {
                    one(o, r, lead);
                }
            }
        }
        CommanderSaid::IfNameIsYourCommander => {
            o.w("if ~ is your commander,");
            for (i, r) in rules.iter().enumerate() {
                if i > 0 {
                    o.w(", and");
                }
                one(o, r, "your deck can have");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_face, Face};

    /// The one ability a line reads into, with the text it came from.
    fn read(type_line: &str, text: &str) -> (Ability, String) {
        let face = Face {
            name: "Some Card",
            type_line,
            text,
        };
        let line = read_face(&face, "Some Card").remove(0);
        let a = line
            .parsed
            .unwrap_or_else(|b| panic!("{text}: broke at {}", b.at));
        (a, line.text)
    }

    /// A static with no subject handed to the predicate renderer is
    /// reported, not passed back to `static_full`, which once looped forever.
    #[test]
    fn a_static_with_no_subject_as_a_predicate_ends() {
        let s = Static::NoMaxHandSize(Player::You);
        assert!(static_subject(&s).is_none());
        let said = out(|o| static_predicate(o, &s));
        assert!(format!("{said:?}").contains("unrendered"), "{said:?}");
    }

    fn round_trips(a: &Ability, text: &str) -> bool {
        compare(&ability(a), &line_tokens(text)).is_ok()
    }

    fn spell_effects(a: &mut Ability) -> &mut Vec<Effect> {
        match a {
            Ability::Spell(e) => e,
            a => panic!("{a:?}"),
        }
    }

    #[test]
    fn a_tree_that_parsed_renders_back_into_its_own_words() {
        let (a, text) = read(
            "Sorcery",
            "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in a random order.",
        );
        assert!(round_trips(&a, &text), "{}", ability(&a).text());
    }

    #[test]
    fn the_bottom_of_a_library_said_as_the_top_does_not_round_trip() {
        let (a, text) = read(
            "Sorcery",
            "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in a random order.",
        );
        // The effects as the text lists them, its binders said in place.
        let mut a = crate::binders::inline(&a);
        let Some(Effect::Move { to, .. }) = spell_effects(&mut a).last_mut() else {
            panic!()
        };
        *to = Zone::TopOfLibrary(Player::You);
        assert!(!round_trips(&a, &text));
    }

    #[test]
    fn a_target_player_read_as_you_does_not_round_trip() {
        let (mut a, text) = read("Sorcery", "Target player draws two cards.");
        let Effect::Draw { who, .. } = &mut spell_effects(&mut a)[0] else {
            panic!()
        };
        *who = Player::You;
        assert!(!round_trips(&a, &text));
    }

    #[test]
    fn a_dropped_duration_does_not_round_trip() {
        let (mut a, text) = read("Instant", "Target creature gets +3/+3 until end of turn.");
        let Effect::Modify { dur, .. } = &mut spell_effects(&mut a)[0] else {
            panic!()
        };
        *dur = Duration::Permanent;
        assert!(!round_trips(&a, &text));
    }

    #[test]
    fn a_wrong_number_or_zone_does_not_round_trip() {
        let (a, text) = read(
            "Sorcery",
            "Return target creature card from your graveyard to your hand.",
        );
        let mut fewer = a.clone();
        let Effect::Move { to, .. } = &mut spell_effects(&mut fewer)[0] else {
            panic!()
        };
        *to = Zone::Battlefield;
        assert!(!round_trips(&fewer, &text));
        let (mut b, text) = read("Sorcery", "Draw three cards.");
        let Effect::Draw { n, .. } = &mut spell_effects(&mut b)[0] else {
            panic!()
        };
        *n = Amount::N(2);
        assert!(!round_trips(&b, &text));
    }

    #[test]
    fn a_synonym_is_accepted_only_where_it_is_listed() {
        // "When" and "Whenever" are one trigger word (CR 603.1) …
        let (a, _) = read("Creature — Bear", "When this creature enters, draw a card.");
        assert!(round_trips(
            &a,
            "Whenever this creature enters, draw a card."
        ));
        // … and so are "put" and "return", a wording with no rules meaning
        // (CR 400.6) …
        let (b, _) = read(
            "Sorcery",
            "Return target creature card from your graveyard to your hand.",
        );
        assert!(round_trips(
            &b,
            "Put target creature card from your graveyard into your hand."
        ));
        // … and "a second target" is "another target" after a first one
        // ([second-target], Daghatar the Adamant's ruling) …
        let (c, _) = read(
            "Sorcery",
            "Move a counter from target permanent onto a second target permanent.",
        );
        assert!(round_trips(
            &c,
            "Move a counter from target permanent onto another target permanent."
        ));
        // … but not where "another" is other than the source: with no first
        // target there is no second.
        let (d, _) = read(
            "Creature — Bear",
            "When this creature enters, destroy another target creature.",
        );
        assert!(!round_trips(
            &d,
            "When this creature enters, destroy a second target creature."
        ));
    }
}
