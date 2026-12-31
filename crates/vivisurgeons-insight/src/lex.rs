//! Oracle text to tokens. Reminder text is dropped here, because it restates a
//! keyword the parser already reads, and the card's own name becomes `SelfRef`
//! so that "Llanowar Elves" and "this creature" are the same thing downstream.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    /// Lowercased.
    Word(String),
    Num(u32),
    /// The inside of one `{…}`, as printed: `2`, `G`, `T`, `W/U`, `X`.
    Sym(String),
    /// `+1`, `−2`, `+X` on its own: loyalty costs and the odd `+N` bonus.
    Signed(Signed),
    /// `+1/+1`, `-2/-0`, `2/2`, `*/*`, `X/X`.
    Pt(Pt),
    SelfRef,
    Comma,
    Period,
    Colon,
    Semi,
    Dash,
    Bullet,
    Quote,
    /// A possessive `'s` or a plural possessive's trailing `'`.
    Possessive,
    Other(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signed {
    N(i32),
    PlusX,
    MinusX,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PtPart {
    N(i32),
    X,
    MinusX,
    Star,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pt {
    pub power: PtPart,
    pub toughness: PtPart,
    /// `+1/+1` modifies; `1/1` is a size.
    pub signed: bool,
}

/// Private use, so no printed card can contain it.
const SELF: char = '\u{E000}';

/// Contractions that would otherwise split into a word and a possessive.
const CONTRACTIONS: &[&str] = &["that's", "it's", "there's", "who's", "what's", "let's"];

/// Replaces every way a card names itself with the self marker. A legendary
/// card is also called by the part of its name before the comma ("Emry" for
/// "Emry, Lurker of the Loch").
pub fn mark_self(text: &str, names: &[&str], legendary: bool) -> String {
    let mut out = text.to_string();
    let mut all: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    if legendary {
        for n in names {
            if let Some((short, _)) = n.split_once(',') {
                all.push(short.to_string());
            }
            // "Loran of the Third Path" is "Loran" in its own text, and
            // "Gideon the Oathless" is "Gideon" (CR 201.5c).
            for joint in [" of ", " the "] {
                if let Some((short, _)) = n.split_once(joint) {
                    if !short.contains(' ') && !short.contains(',') {
                        all.push(short.to_string());
                    }
                }
            }
            // "Captain Kathryn Janeway" is "Captain Janeway" and "Dr.
            // Beverly Crusher" "Dr. Crusher": a title and a surname, the
            // first word and the last of a name of three or more words
            // with no comma ([title-surname-short-name]).
            let words: Vec<&str> = n.split(' ').collect();
            if words.len() >= 3 && !n.contains(',') && !["The", "A", "An"].contains(&words[0]) {
                all.push(format!("{} {}", words[0], words[words.len() - 1]));
            }
        }
    }
    // "As long as you control a Gideon planeswalker" (Gideon of the
    // Trials): a short name before "planeswalker" is the planeswalker type
    // (CR 205.3j), which names every Gideon, not this card. Lower case, the
    // case-sensitive replace below leaves it, and the lexer reads it the
    // same ([short-name-planeswalker-type]).
    for short in &all[names.len()..] {
        let typed = format!("{short} planeswalker");
        out = out.replace(&typed, &typed.to_lowercase());
    }
    // Longest first, so the full name is not eaten by its short form.
    all.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in all.iter().filter(|n| !n.is_empty()) {
        out = replace_unless_indefinite(&out, n);
    }
    out
}

/// Every `name` in `text` made `~`, except one after the article "a" or
/// "an": "becomes a Coward in addition to its other types" (Coward //
/// Killer) names the creature type, and "create a Gingerbrute token"
/// (Ginger, Queen of Sweets) another object, since an indefinite article
/// never names this one object ([indefinite-own-name]).
fn replace_unless_indefinite(text: &str, name: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(name) {
        let before = &rest[..i];
        let word = before
            .trim_end_matches(' ')
            .rsplit(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or("");
        let indefinite = before.ends_with(' ') && matches!(word, "a" | "an" | "A" | "An");
        out.push_str(before);
        if indefinite {
            out.push_str(name);
        } else {
            out.push(SELF);
        }
        rest = &rest[i + name.len()..];
    }
    out.push_str(rest);
    out
}

/// "create Zabu, a legendary 2/2 green Cat creature token with "Landfall —
/// Whenever a land you control enters, put a +1/+1 counter on Zabu.""
/// (Ka-Zar of the Savage Land): a token's name in its own quoted ability is
/// that token (CR 201.5), so it reads "this token" there, the token itself
/// (`SelfRef`); `~` in a quote is the granting card (`Granter`, CR 201.5a),
/// which would put Zabu's counter on Ka-Zar ([token-name-in-its-text]).
/// Only inside the quotes of the sentence that creates it, and not where a
/// quote already says this card's name: Jumblebones' "return target card
/// named ~" (Ozox) would then say two objects one way.
pub fn mark_token_names(text: &str) -> String {
    let mut out = text.to_string();
    let mut from = 0;
    while let Some(at) = out[from..].find(", a legendary ").map(|i| i + from) {
        from = at + 1;
        let before = &out[..at];
        let Some(start) = ["create ", "creates ", "Create "]
            .iter()
            .filter_map(|v| before.rfind(v).map(|i| i + v.len()))
            .max()
        else {
            continue;
        };
        let name = &out[start..at];
        let words: Vec<&str> = name.split(' ').collect();
        let named = !name.is_empty()
            && words.len() <= 4
            && words
                .iter()
                .all(|w| w.chars().next().is_some_and(char::is_uppercase))
            && !name.contains(|c: char| matches!(c, SELF | '.' | ',' | '"' | '“' | '”'));
        if !named {
            continue;
        }
        let name = name.to_string();
        // The sentence the token is described in: to its first period
        // outside a quote.
        let rest: Vec<char> = out[at..].chars().collect();
        let mut inside = false;
        let mut end = rest.len();
        let mut quoted: Vec<(usize, usize)> = Vec::new();
        let mut open = 0;
        for (i, c) in rest.iter().enumerate() {
            match c {
                '"' | '“' | '”' => {
                    if inside {
                        quoted.push((open, i));
                    } else {
                        open = i + 1;
                    }
                    inside = !inside;
                }
                '.' | '\n' if !inside => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let quoted: Vec<(usize, usize)> = quoted.into_iter().filter(|(_, b)| *b <= end).collect();
        if quoted.is_empty() || quoted.iter().any(|(a, b)| rest[*a..*b].contains(&SELF)) {
            continue;
        }
        let mut s: String = rest[..quoted[0].0].iter().collect();
        for (k, (a, b)) in quoted.iter().enumerate() {
            let inner: String = rest[*a..*b].iter().collect();
            s.push_str(&mark_name_word(&inner, &name));
            let next = quoted.get(k + 1).map_or(rest.len(), |q| q.0);
            s.extend(&rest[*b..next]);
        }
        out = format!("{}{}", &out[..at], s);
    }
    out
}

/// `name` made "this token" wherever it stands as whole words, its
/// possessive too: "Beau's power" is the token's own.
fn mark_name_word(text: &str, name: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let sc: Vec<char> = name.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        let here = cs[i..].starts_with(&sc);
        let before_ok = i == 0 || !cs[i - 1].is_alphanumeric();
        let after_ok = cs.get(i + sc.len()).is_none_or(|c| !c.is_alphanumeric());
        if here && before_ok && after_ok {
            out.push_str("this token");
            i += sc.len();
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

/// Marks a short name standing alone as a word: not inside another word and
/// not before a possessive, which names some other card ("Nissa's Chosen").
pub fn mark_short_name(text: &str, short: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let sc: Vec<char> = short.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        let here = cs[i..].starts_with(&sc);
        let before_ok = i == 0 || !cs[i - 1].is_alphanumeric();
        let after = cs.get(i + sc.len());
        let after_ok = after.is_none_or(|c| !c.is_alphanumeric() && *c != '\'' && *c != '’');
        if here && before_ok && after_ok {
            out.push(SELF);
            i += sc.len();
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

pub fn lex(text: &str) -> Vec<Tok> {
    let cs: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < cs.len() {
        let c = cs[i];
        match c {
            _ if c.is_whitespace() => i += 1,
            '(' => {
                let mut depth = 0;
                while i < cs.len() {
                    match cs[i] {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            '{' => {
                let start = i + 1;
                while i < cs.len() && cs[i] != '}' {
                    i += 1;
                }
                out.push(Tok::Sym(cs[start..i].iter().collect()));
                i += 1;
            }
            SELF => {
                out.push(Tok::SelfRef);
                i += 1;
            }
            // "~'s": a possessive with no word in front for push_word to split.
            '\'' | '’'
                if cs.get(i + 1) == Some(&'s')
                    && cs.get(i + 2).is_none_or(|c| !c.is_alphanumeric()) =>
            {
                out.push(Tok::Possessive);
                i += 2;
            }
            // A quote inside a quote is a single one: Urza's Saga's token has
            // 'This token gets +1/+1 …'. One inside a word or after an `s`
            // never reaches here, since the word arm reads it as a possessive.
            '"' | '“' | '”' | '\'' | '‘' | '’' => {
                out.push(Tok::Quote);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '.' => {
                out.push(Tok::Period);
                i += 1;
            }
            ':' => {
                out.push(Tok::Colon);
                i += 1;
            }
            ';' => {
                out.push(Tok::Semi);
                i += 1;
            }
            '—' | '–' => {
                out.push(Tok::Dash);
                i += 1;
            }
            '•' => {
                out.push(Tok::Bullet);
                i += 1;
            }
            // "and/or" is one conjunction; the slash would split it.
            'a' if cs[i..].starts_with(&['a', 'n', 'd', '/', 'o', 'r']) => {
                out.push(Tok::Word("and/or".into()));
                i += 6;
            }
            _ => {
                if let Some((tok, next)) = numeric(&cs, i) {
                    out.push(tok);
                    i = next;
                } else if c.is_alphabetic() {
                    let start = i;
                    while i < cs.len()
                        && (cs[i].is_alphanumeric() || matches!(cs[i], '\'' | '’' | '-'))
                    {
                        i += 1;
                    }
                    let raw: String = cs[start..i]
                        .iter()
                        .map(|c| if *c == '’' { '\'' } else { *c })
                        .collect::<String>()
                        .to_lowercase();
                    push_word(&mut out, raw);
                } else {
                    out.push(Tok::Other(c));
                    i += 1;
                }
            }
        }
    }
    out
}

/// "put a +1/+1 counter on him", "his owner's library", "he was kicked"
/// ([gendered-pronoun]): Oracle text gives a gendered pronoun to a
/// character card naming itself, so on a line that names the card (`~` or
/// "this") the pronoun is the card's name: "him", "he", "she" and an
/// object "her" are `~`, "his" and a possessive "her" are `~'s`, "he's"
/// is "it's" and "himself" is "itself". A line that never names the card
/// is left alone: Liliana's Defeat's "her controller" is the destroyed
/// planeswalker's. Not part of `lex`: a line is read this way only where
/// it breaks as printed (`read_face`), since many rules read "him" and
/// "his" themselves.
pub fn gendered(toks: Vec<Tok>) -> Vec<Tok> {
    let names_itself = toks
        .iter()
        .any(|t| *t == Tok::SelfRef || matches!(t, Tok::Word(w) if w == "this"));
    if !names_itself {
        return toks;
    }
    // A word "her" stands before as an object, never as a possessive.
    const AFTER_OBJECT: &[&str] = &[
        "into",
        "onto",
        "to",
        "from",
        "on",
        "and",
        "or",
        "with",
        "under",
        "if",
        "unless",
        "until",
        "as",
        "at",
        "in",
        "for",
        "than",
        "when",
        "whenever",
        "then",
        "this",
        "that",
        "the",
        "a",
        "an",
        "tapped",
        "attacking",
        "face",
        "instead",
        "except",
        "where",
    ];
    let mut out = Vec::with_capacity(toks.len() + 4);
    let mut it = toks.into_iter().peekable();
    while let Some(t) = it.next() {
        let Tok::Word(w) = &t else {
            out.push(t);
            continue;
        };
        // "enters with a +1/+1 counter on him", "has a shield counter on
        // him": the rules for counters on the subject say "on it" of the
        // subject itself, which is the card. Not "put a +1/+1 counter on
        // her" (Irma): there "it" would be the object said last, so the
        // card is said by name.
        let counters_on = matches!(
            &out[out.len().saturating_sub(2)..],
            [Tok::Word(c), Tok::Word(on)] if (c == "counter" || c == "counters") && on == "on"
        ) && !out[out.len().saturating_sub(6)..]
            .iter()
            .any(|t| matches!(t, Tok::Word(p) if p == "put"));
        let object_next =
            !matches!(it.peek(), Some(Tok::Word(n)) if !AFTER_OBJECT.contains(&n.as_str()));
        // "becomes a copy of …, except her name is ~ and she has this
        // ability" (Irma), "under her owner's control" (Hellcat): a copy's
        // exceptions and a control or ownership are said of "it", the
        // object the sentence is about, which is the card.
        let excepting = out
            .iter()
            .rev()
            .take_while(|t| **t != Tok::Period)
            .any(|t| matches!(t, Tok::Word(e) if e == "except"));
        let owner_next =
            matches!(it.peek(), Some(Tok::Word(n)) if n == "owner" || n == "controller");
        match w.as_str() {
            "him" | "her" if counters_on && object_next => out.push(Tok::Word("it".into())),
            "he" | "she" if excepting && it.peek() == Some(&Tok::Possessive) => {
                it.next();
                out.push(Tok::Word("it's".into()));
            }
            "he" | "she" if excepting => out.push(Tok::Word("it".into())),
            "his" | "her" if (excepting && !object_next) || owner_next => {
                out.push(Tok::Word("its".into()))
            }
            "he" | "she" if it.peek() == Some(&Tok::Possessive) => {
                it.next();
                out.push(Tok::Word("it's".into()));
            }
            "he" | "she" | "him" => out.push(Tok::SelfRef),
            "his" => out.extend([Tok::SelfRef, Tok::Possessive]),
            "her" => {
                out.push(Tok::SelfRef);
                if matches!(it.peek(), Some(Tok::Word(n)) if !AFTER_OBJECT.contains(&n.as_str())) {
                    out.push(Tok::Possessive);
                }
            }
            "himself" | "herself" => out.push(Tok::Word("itself".into())),
            _ => out.push(t),
        }
    }
    out
}

fn push_word(out: &mut Vec<Tok>, raw: String) {
    if CONTRACTIONS.contains(&raw.as_str()) {
        out.push(Tok::Word(raw));
    } else if let Some(stem) = raw.strip_suffix("'s") {
        out.push(Tok::Word(stem.to_string()));
        out.push(Tok::Possessive);
    } else if let Some(stem) = raw.strip_suffix('\'') {
        out.push(Tok::Word(stem.to_string()));
        out.push(Tok::Possessive);
    } else {
        out.push(Tok::Word(raw));
    }
}

fn is_minus(c: char) -> bool {
    c == '-' || c == '−'
}

/// One P/T part at `i`: optional sign, then digits, `X` or `*`.
fn pt_part(cs: &[char], mut i: usize) -> Option<(PtPart, bool, usize)> {
    let mut neg = false;
    let mut signed = false;
    if i < cs.len() && (cs[i] == '+' || is_minus(cs[i])) {
        neg = is_minus(cs[i]);
        signed = true;
        i += 1;
    }
    let c = *cs.get(i)?;
    if c == 'X' {
        let part = if neg { PtPart::MinusX } else { PtPart::X };
        return Some((part, signed, i + 1));
    }
    if c == '*' {
        return Some((PtPart::Star, signed, i + 1));
    }
    let start = i;
    while i < cs.len() && cs[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return None;
    }
    let n: i32 = cs[start..i].iter().collect::<String>().parse().ok()?;
    Some((PtPart::N(if neg { -n } else { n }), signed, i))
}

fn numeric(cs: &[char], i: usize) -> Option<(Tok, usize)> {
    let c = cs[i];
    let starts = c.is_ascii_digit() || c == '+' || is_minus(c) || c == '*' || c == 'X';
    if !starts {
        return None;
    }
    let (power, signed, j) = pt_part(cs, i)?;
    if cs.get(j) == Some(&'/') {
        if let Some((toughness, _, k)) = pt_part(cs, j + 1) {
            // "X/X" must not swallow "X" the word followed by something else.
            if k >= cs.len() || !cs[k].is_alphanumeric() {
                return Some((
                    Tok::Pt(Pt {
                        power,
                        toughness,
                        signed,
                    }),
                    k,
                ));
            }
        }
    }
    // A lone X or * is a word or punctuation, not a number.
    if j < cs.len() && cs[j].is_alphanumeric() {
        return None;
    }
    // "10,000 Needles", "1,000 life": a comma between groups of three
    // digits is one number, as printed; "1, 2, or 3" has a space.
    if let (PtPart::N(n), false) = (power, signed) {
        let mut n = n as u32;
        let mut j = j;
        let group = |k: usize| {
            cs.get(k) == Some(&',')
                && (k + 1..k + 4).all(|d| cs.get(d).is_some_and(char::is_ascii_digit))
                && !cs.get(k + 4).is_some_and(|c| c.is_alphanumeric())
        };
        while group(j) {
            let g: u32 = cs[j + 1..j + 4].iter().collect::<String>().parse().ok()?;
            n = n.checked_mul(1000)?.checked_add(g)?;
            j += 4;
        }
        return Some((Tok::Num(n), j));
    }
    match (power, signed) {
        (PtPart::N(n), true) => Some((Tok::Signed(Signed::N(n)), j)),
        (PtPart::X, true) => Some((Tok::Signed(Signed::PlusX), j)),
        (PtPart::MinusX, true) => Some((Tok::Signed(Signed::MinusX), j)),
        (PtPart::N(n), false) => Some((Tok::Num(n as u32), j)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [digit-groups] (b129): "10,000 Needles" (Jumbo Cactuar) is one
    /// number.
    #[test]
    fn a_comma_between_digit_groups_is_one_number() {
        assert_eq!(lex("10,000 needles")[0], Tok::Num(10000));
        assert_eq!(lex("loses 1,000,000 life")[1], Tok::Num(1_000_000));
        // Near misses: a list of numbers, and a comma before other than
        // three digits.
        assert_eq!(
            lex("1,2, or 3")[..3],
            [Tok::Num(1), Tok::Comma, Tok::Num(2)]
        );
        assert_eq!(
            lex("1,0000 life")[..3],
            [Tok::Num(1), Tok::Comma, Tok::Num(0)]
        );
    }

    #[test]
    fn reminder_text_is_dropped_and_the_name_is_self() {
        let text = mark_self(
            "Flying (This creature can't be blocked.)\nWhen Emry enters, mill four cards.",
            &["Emry, Lurker of the Loch"],
            true,
        );
        let toks = lex(&text);
        assert!(toks.contains(&Tok::SelfRef));
        assert!(!toks.contains(&Tok::Word("blocked".into())));
    }

    /// [title-surname-short-name]: "Dr. Crusher" is Dr. Beverly Crusher.
    #[test]
    fn a_title_and_surname_is_the_card() {
        let text = mark_self(
            "Whenever you gain life, put a +1/+1 counter on Dr. Crusher.",
            &["Dr. Beverly Crusher"],
            true,
        );
        assert!(lex(&text).contains(&Tok::SelfRef), "{text}");
        // Near miss: a name that opens with an article is not a title
        // ("The Minstrel" is not The Wandering Minstrel's short name).
        let text = mark_self(
            "Whenever The Minstrel attacks, draw a card.",
            &["The Wandering Minstrel"],
            true,
        );
        assert!(!lex(&text).contains(&Tok::SelfRef), "{text}");
    }

    /// [short-name-planeswalker-type]: "a Gideon planeswalker" is the
    /// type, not the card; "Gideon" alone is still the card.
    #[test]
    fn a_short_name_before_planeswalker_is_the_type() {
        let text = mark_self(
            "As long as you control a Gideon planeswalker, Gideon deals 1 damage.",
            &["Gideon of the Trials"],
            true,
        );
        let toks = lex(&text);
        assert!(toks.contains(&Tok::Word("gideon".into())), "{toks:?}");
        assert_eq!(
            toks.iter().filter(|t| **t == Tok::SelfRef).count(),
            1,
            "{toks:?}"
        );
    }

    #[test]
    fn modifiers_sizes_and_loyalty() {
        assert_eq!(
            lex("+1/+1")[0],
            Tok::Pt(Pt {
                power: PtPart::N(1),
                toughness: PtPart::N(1),
                signed: true
            })
        );
        assert_eq!(
            lex("−3:")[0],
            Tok::Signed(Signed::N(-3)),
            "Scryfall writes loyalty minus as U+2212"
        );
        assert_eq!(lex("X/X")[0].clone(), {
            Tok::Pt(Pt {
                power: PtPart::X,
                toughness: PtPart::X,
                signed: false,
            })
        });
        assert_eq!(lex("owner's")[1], Tok::Possessive);
        assert_eq!(lex("that's")[0], Tok::Word("that's".into()));
    }
}

#[cfg(test)]
mod indefinite_own_name {
    use super::*;

    /// [indefinite-own-name]: "a Coward" is the creature type, not this
    /// card; a name after a word that only ends in "a" is still this card.
    #[test]
    fn a_name_after_an_indefinite_article_is_not_this_card() {
        let s = mark_self(
            "Target creature can't block this turn and becomes a Coward in addition to its other types until end of turn.",
            &["Coward", "Coward // Killer"],
            false,
        );
        assert!(s.contains("becomes a Coward in addition"), "{s}");
        let s = mark_self(
            "Chimera Coward deals 1 damage to any target.",
            &["Coward"],
            false,
        );
        assert!(s.starts_with(&format!("Chimera {SELF} deals")), "{s}");
    }
}
